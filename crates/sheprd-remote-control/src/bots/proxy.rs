//! Ephemeral loopback auth-injecting proxy for sandboxed bot ACP/CLI turns.
//!
//! Real provider API keys stay in the host process and never enter the
//! sandboxed child's environment or filesystem. The child receives a random
//! one-turn dummy token plus a loopback base URL (`OPENAI_BASE_URL`,
//! `ANTHROPIC_BASE_URL`, or `GOOGLE_GEMINI_BASE_URL`); this proxy verifies the
//! dummy token, injects the real key, and forwards only to fixed official HTTPS
//! endpoints (no redirects, no arbitrary hosts).

use super::{Backend, Error, Result, credentials::Credentials};
use secrecy::{ExposeSecret, SecretString};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use uuid::Uuid;

const MAX_REQ_BODY: usize = 2 * 1024 * 1024;
const MAX_RESP_BODY: usize = 4 * 1024 * 1024;
const MAX_HEADER_LINES: usize = 64;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_CONCURRENT_CONNS: usize = 16;
const MAX_TOTAL_REQUESTS: usize = 64;
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(50);

#[derive(Clone)]
struct Route {
    provider: Backend,
    upstream_base: String,
    expected_scheme: &'static str,
    expected_host: String,
    header_name: &'static str,
    header_prefix: &'static str,
    secret: SecretString,
}

impl Route {
    /// Allows ONLY model inference endpoints for this provider so a compromised
    /// or tool-capable agent holding the dummy proxy token can never read
    /// uploaded provider files, batches, or account metadata.
    fn allows(&self, method: &str, rest: &str) -> bool {
        if method != "POST" {
            return false;
        }
        let path = rest.split('?').next().unwrap_or(rest);
        is_allowed_inference_path(self.provider, path)
    }
}

pub(super) fn is_allowed_inference_path(provider: Backend, path: &str) -> bool {
    match provider {
        Backend::Openai => matches!(path, "/v1/responses" | "/v1/chat/completions"),
        Backend::Anthropic => matches!(path, "/v1/messages" | "/v1/messages/count_tokens"),
        Backend::Gemini => {
            let Some(tail) = path
                .strip_prefix("/v1beta/models/")
                .or_else(|| path.strip_prefix("/v1/models/"))
            else {
                return false;
            };
            let Some((model, action)) = tail.split_once(':') else {
                return false;
            };
            !model.is_empty()
                && model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                && matches!(
                    action,
                    "generateContent" | "streamGenerateContent" | "countTokens"
                )
        }
        _ => false,
    }
}

struct ActiveConn(Arc<AtomicUsize>);

impl Drop for ActiveConn {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) struct AuthProxy {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
    routes: Vec<Backend>,
}

impl AuthProxy {
    /// Starts a loopback proxy for any of `providers` that have credentials
    /// available on this host. Returns `Ok(None)` when none of `providers` have
    /// an API key configured.
    pub(super) fn start(providers: &[Backend], creds: &Credentials) -> Result<Option<Self>> {
        let mut routes = HashMap::new();
        let mut active = Vec::new();
        for &provider in providers {
            let Some(secret) = creds.resolve(provider) else {
                continue;
            };
            let (prefix, upstream, host, header_name, header_prefix) = match provider {
                Backend::Openai => (
                    "/openai",
                    "https://api.openai.com",
                    "api.openai.com",
                    "Authorization",
                    "Bearer ",
                ),
                Backend::Anthropic => (
                    "/anthropic",
                    "https://api.anthropic.com",
                    "api.anthropic.com",
                    "x-api-key",
                    "",
                ),
                Backend::Gemini => (
                    "/gemini",
                    "https://generativelanguage.googleapis.com",
                    "generativelanguage.googleapis.com",
                    "x-goog-api-key",
                    "",
                ),
                _ => continue,
            };
            routes.insert(
                prefix,
                Route {
                    provider,
                    upstream_base: upstream.to_owned(),
                    expected_scheme: "https",
                    expected_host: host.to_owned(),
                    header_name,
                    header_prefix,
                    secret,
                },
            );
            active.push(provider);
        }
        if routes.is_empty() {
            return Ok(None);
        }
        Self::start_with_routes(routes, active).map(Some)
    }

    #[cfg(test)]
    pub(super) fn start_test(
        prefix: &'static str,
        upstream_base: String,
        header_name: &'static str,
        header_prefix: &'static str,
        secret: SecretString,
        provider: Backend,
    ) -> Result<Self> {
        let parsed = url::Url::parse(&upstream_base).map_err(|_| Error::Invalid)?;
        let expected_host = parsed.host_str().ok_or(Error::Invalid)?.to_owned();
        let mut routes = HashMap::new();
        routes.insert(
            prefix,
            Route {
                provider,
                upstream_base,
                expected_scheme: "http",
                expected_host,
                header_name,
                header_prefix,
                secret,
            },
        );
        Self::start_with_routes(routes, vec![provider])
    }

    fn start_with_routes(
        routes: HashMap<&'static str, Route>,
        active: Vec<Backend>,
    ) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| Error::Model)?;
        let addr = listener.local_addr().map_err(|_| Error::Model)?;
        let token = format!("sheprd-bot-{}", Uuid::new_v4().simple());
        let stop = Arc::new(AtomicBool::new(false));
        let bg_stop = Arc::clone(&stop);
        let bg_token = token.clone();
        let routes = Arc::new(routes);
        let active_conns = Arc::new(AtomicUsize::new(0));
        let total_reqs = Arc::new(AtomicUsize::new(0));
        thread::spawn(move || {
            for stream in listener.incoming() {
                if bg_stop.load(Ordering::Acquire) {
                    break;
                }
                let Ok(mut stream) = stream else { break };
                if total_reqs.fetch_add(1, Ordering::AcqRel) >= MAX_TOTAL_REQUESTS {
                    write_error(&mut stream, 429, "Too Many Requests");
                    continue;
                }
                if active_conns.fetch_add(1, Ordering::AcqRel) >= MAX_CONCURRENT_CONNS {
                    active_conns.fetch_sub(1, Ordering::AcqRel);
                    write_error(&mut stream, 503, "Service Unavailable");
                    continue;
                }
                let guard = ActiveConn(Arc::clone(&active_conns));
                let routes = Arc::clone(&routes);
                let token = bg_token.clone();
                let stop = Arc::clone(&bg_stop);
                thread::spawn(move || {
                    let _guard = guard;
                    if !stop.load(Ordering::Acquire) {
                        handle_connection(stream, &routes, &token);
                    }
                });
            }
        });
        Ok(Self {
            addr,
            token,
            stop,
            routes: active,
        })
    }

    /// Environment variables to pass to the sandboxed child (dummy token +
    /// loopback base URLs, never real API keys).
    pub(super) fn env_vars(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for &provider in &self.routes {
            match provider {
                Backend::Openai => {
                    out.push((
                        "OPENAI_BASE_URL".to_owned(),
                        format!("http://{}/openai/v1", self.addr),
                    ));
                    out.push(("OPENAI_API_KEY".to_owned(), self.token.clone()));
                    out.push(("CODEX_API_KEY".to_owned(), self.token.clone()));
                }
                Backend::Anthropic => {
                    out.push((
                        "ANTHROPIC_BASE_URL".to_owned(),
                        format!("http://{}/anthropic", self.addr),
                    ));
                    out.push(("ANTHROPIC_API_KEY".to_owned(), self.token.clone()));
                }
                Backend::Gemini => {
                    out.push((
                        "GOOGLE_GEMINI_BASE_URL".to_owned(),
                        format!("http://{}/gemini", self.addr),
                    ));
                    out.push(("GEMINI_API_KEY".to_owned(), self.token.clone()));
                    out.push(("GOOGLE_API_KEY".to_owned(), self.token.clone()));
                }
                _ => {}
            }
        }
        out
    }

    pub(super) fn addr(&self) -> SocketAddr {
        self.addr
    }

    #[cfg(test)]
    pub(super) fn token(&self) -> &str {
        &self.token
    }
}

impl Drop for AuthProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wake the blocking `accept()` loop so the background thread exits.
        let _ = TcpStream::connect(self.addr);
    }
}

fn handle_connection(mut stream: TcpStream, routes: &HashMap<&'static str, Route>, token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(UPSTREAM_TIMEOUT));
    let Ok(cloned) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(cloned);
    let mut request_line = String::new();
    if reader
        .by_ref()
        .take(MAX_HEADER_BYTES as u64)
        .read_line(&mut request_line)
        .unwrap_or(0)
        == 0
    {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        write_error(&mut stream, 400, "Bad Request");
        return;
    };
    if !matches!(method, "GET" | "POST")
        || !target.starts_with('/')
        || target.contains("..")
        || target
            .bytes()
            .any(|b| b < 0x20 || b == 0x7f || b == b'\\' || b == b'@')
    {
        write_error(&mut stream, 405, "Method Not Allowed");
        return;
    }

    let mut headers = Vec::new();
    let mut content_length: usize = 0;
    let mut chunked = false;
    let mut header_bytes = request_line.len();
    for _ in 0..MAX_HEADER_LINES {
        let mut line = String::new();
        let n = reader
            .by_ref()
            .take(MAX_HEADER_BYTES as u64)
            .read_line(&mut line)
            .unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        header_bytes += n;
        if header_bytes > MAX_HEADER_BYTES {
            write_error(&mut stream, 431, "Headers Too Large");
            return;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            let v = v.trim();
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.parse().unwrap_or(usize::MAX);
            } else if k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
            headers.push((k.to_owned(), v.to_owned()));
        }
    }
    if content_length > MAX_REQ_BODY {
        write_error(&mut stream, 413, "Payload Too Large");
        return;
    }
    if headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("upgrade") && v.eq_ignore_ascii_case("websocket"))
    {
        write_error(&mut stream, 426, "Upgrade Required");
        return;
    }

    let authorized = headers.iter().any(|(k, v)| {
        (k.eq_ignore_ascii_case("authorization")
            && v.strip_prefix("Bearer ").is_some_and(|t| ct_eq(t, token)))
            || (k.eq_ignore_ascii_case("x-api-key") && ct_eq(v, token))
            || (k.eq_ignore_ascii_case("x-goog-api-key") && ct_eq(v, token))
    }) || query_has_key(target, token);
    if !authorized {
        write_error(&mut stream, 401, "Unauthorized");
        return;
    }

    let Some((prefix, route)) = routes.iter().find(|(p, _)| {
        target == **p
            || target
                .strip_prefix(*p)
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?'))
    }) else {
        write_error(&mut stream, 404, "Not Found");
        return;
    };
    let rest = strip_query_key(target.strip_prefix(prefix).unwrap_or(""));
    if !route.allows(method, &rest) {
        write_error(&mut stream, 403, "Forbidden");
        return;
    }
    let upstream_url = format!("{}{rest}", route.upstream_base);
    let Ok(parsed) = url::Url::parse(&upstream_url) else {
        write_error(&mut stream, 400, "Bad Request");
        return;
    };
    if parsed.scheme() != route.expected_scheme
        || parsed.host_str() != Some(route.expected_host.as_str())
        || !route.allows(method, parsed.path())
    {
        write_error(&mut stream, 403, "Forbidden");
        return;
    }

    let body = if chunked {
        match read_chunked_body(&mut reader, MAX_REQ_BODY) {
            Ok(bytes) => bytes,
            Err(status) => {
                write_error(&mut stream, status, "Invalid Body");
                return;
            }
        }
    } else {
        let mut buf = vec![0u8; content_length];
        if content_length > 0 && reader.read_exact(&mut buf).is_err() {
            write_error(&mut stream, 400, "Incomplete Body");
            return;
        }
        buf
    };

    let client: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(UPSTREAM_TIMEOUT))
        .build()
        .into();
    let forwarded_headers = |k: &str| {
        k.eq_ignore_ascii_case("content-type")
            || k.eq_ignore_ascii_case("accept")
            || k.eq_ignore_ascii_case("anthropic-version")
            || k.eq_ignore_ascii_case("anthropic-beta")
            || k.eq_ignore_ascii_case("openai-beta")
            || k.eq_ignore_ascii_case("openai-organization")
            || k.eq_ignore_ascii_case("openai-project")
            || k.eq_ignore_ascii_case("x-goog-api-client")
    };
    let auth_value = format!("{}{}", route.header_prefix, route.secret.expose_secret());
    let mut req = client
        .post(parsed.as_str())
        .header(route.header_name, &auth_value);
    for (k, v) in &headers {
        if forwarded_headers(k) {
            req = req.header(k, v);
        }
    }
    let response = req.send(&body[..]);

    let Ok(mut resp) = response else {
        write_error(&mut stream, 502, "Bad Gateway");
        return;
    };
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.bytes().any(|b| b == b'\r' || b == b'\n'))
        .unwrap_or("application/json")
        .to_owned();
    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut reader = resp.body_mut().as_reader().take(MAX_RESP_BODY as u64);
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if write!(stream, "{n:x}\r\n").is_err()
                    || stream.write_all(&buf[..n]).is_err()
                    || stream.write_all(b"\r\n").is_err()
                {
                    return;
                }
                let _ = stream.flush();
            }
            Err(_) => return,
        }
    }
    let _ = stream.write_all(b"0\r\n\r\n");
    let _ = stream.flush();
}

fn read_chunked_body(
    reader: &mut impl BufRead,
    max_bytes: usize,
) -> std::result::Result<Vec<u8>, u16> {
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        let n = reader
            .by_ref()
            .take(64)
            .read_line(&mut line)
            .map_err(|_| 400u16)?;
        if n == 0 {
            return Err(400);
        }
        let size_hex = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16).map_err(|_| 400u16)?;
        if size == 0 {
            return Ok(out);
        }
        if out.len().saturating_add(size) > max_bytes {
            return Err(413);
        }
        let start = out.len();
        out.resize(start + size, 0);
        reader.read_exact(&mut out[start..]).map_err(|_| 400u16)?;
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).map_err(|_| 400u16)?;
    }
}

fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn query_has_key(target: &str, token: &str) -> bool {
    let Some((_, query)) = target.split_once('?') else {
        return false;
    };
    query
        .split('&')
        .any(|pair| pair.strip_prefix("key=").is_some_and(|v| ct_eq(v, token)))
}

fn strip_query_key(path: &str) -> String {
    let Some((base, query)) = path.split_once('?') else {
        return path.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.starts_with("key="))
        .collect();
    if kept.is_empty() {
        base.to_owned()
    } else {
        format!("{base}?{}", kept.join("&"))
    }
}

fn write_error(stream: &mut TcpStream, status: u16, reason: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.flush();
    // Send a clean TCP FIN and drain any unread request bytes briefly so
    // HTTP/1.1 clients read the error response instead of seeing ECONNRESET.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let mut drain = [0u8; 1024];
    let mut drained = 0usize;
    while drained < 64 * 1024 {
        match stream.read(&mut drain) {
            Ok(0) | Err(_) => break,
            Ok(n) => drained += n,
        }
    }
}

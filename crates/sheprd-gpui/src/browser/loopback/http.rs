//! Strict, bounded HTTP/1.1 parsing, security checks, HTML bridge injection,
//! and response writing for the loopback local-page server.

use crate::browser::annotate::MAX_MESSAGE_BYTES;
use std::io::{BufRead, BufReader, Read, Write};

/// Maximum total size of the request line and headers.
pub(super) const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum number of request headers accepted.
pub(super) const MAX_HEADERS: usize = 64;
/// Maximum `POST` body accepted for `/.sheprd/send` (or `/.herdr/send`).
pub(super) const MAX_POST_BYTES: usize = MAX_MESSAGE_BYTES;

// i18n: data
const BRIDGE_TAG: &str = r#"<script src="/.sheprd/bridge.js"></script>"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Method {
    Get,
    Head,
    Post,
    Other,
}

#[derive(Debug)]
pub(super) struct Request {
    pub(super) method: Method,
    /// Path component only (query string and fragment stripped).
    pub(super) path: String,
    /// Header `(lowercase_name, trimmed_value)` pairs.
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

impl Request {
    pub(super) fn header_values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.headers
            .iter()
            .filter(move |(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Reads a single `\n`-terminated line up to `limit` bytes. Returns `Err(431)`
/// if the line exceeds `limit` or `Err(400)` on EOF/I/O errors.
fn read_bounded_line(reader: &mut impl BufRead, limit: usize) -> Result<String, u16> {
    let mut bytes = Vec::new();
    let mut taken = reader.take((limit + 1) as u64);
    let count = taken.read_until(b'\n', &mut bytes).map_err(|_| 400_u16)?;
    if count == 0 {
        return Err(400);
    }
    if bytes.len() > limit || !bytes.ends_with(b"\n") {
        return Err(431);
    }
    String::from_utf8(bytes).map_err(|_| 400_u16)
}

/// Parses one HTTP/1.x request from `reader` with strict header and body bounds.
pub(super) fn parse_request<R: Read>(reader: &mut BufReader<R>) -> Result<Request, u16> {
    let line = read_bounded_line(reader, MAX_HEADER_BYTES)?;
    let mut total_bytes = line.len();
    let line = line.trim_end_matches(['\r', '\n']);
    let mut parts = line.split(' ');
    let (Some(method_raw), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(400);
    };
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Err(400);
    }
    if !target.starts_with('/') || target.chars().any(char::is_control) {
        return Err(400);
    }
    let path = target
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned();
    let method = match method_raw {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "POST" => Method::Post,
        _ => Method::Other,
    };

    let mut headers = Vec::new();
    loop {
        let remaining = MAX_HEADER_BYTES.saturating_sub(total_bytes);
        if remaining == 0 {
            return Err(431);
        }
        let line = read_bounded_line(reader, remaining)?;
        total_bytes += line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if headers.len() >= MAX_HEADERS {
            return Err(431);
        }
        let Some((name, value)) = trimmed.split_once(':') else {
            return Err(400);
        };
        if name.is_empty() || name.bytes().any(|b| b <= b' ' || b >= 0x7f) {
            return Err(400);
        }
        if value.chars().any(|c| c.is_control() && c != '\t') {
            return Err(400);
        }
        headers.push((name.to_ascii_lowercase(), value.trim().to_owned()));
    }

    // Refuse transfer-encoding to avoid request smuggling and unbounded chunked bodies.
    if headers.iter().any(|(k, _)| k == "transfer-encoding") {
        return Err(400);
    }

    let content_lengths: Vec<&str> = headers
        .iter()
        .filter(|(k, _)| k == "content-length")
        .map(|(_, v)| v.as_str())
        .collect();
    if content_lengths.len() > 1 {
        return Err(400);
    }
    let content_length = match content_lengths.first() {
        Some(raw) => Some(raw.parse::<usize>().map_err(|_| 400_u16)?),
        None => None,
    };

    let body = match method {
        Method::Post => {
            let length = content_length.ok_or(411_u16)?;
            if length > MAX_POST_BYTES {
                return Err(413);
            }
            let mut body = vec![0_u8; length];
            reader.read_exact(&mut body).map_err(|_| 400_u16)?;
            body
        }
        Method::Get | Method::Head => {
            if content_length.is_some_and(|length| length > 0) {
                return Err(400);
            }
            Vec::new()
        }
        Method::Other => Vec::new(),
    };

    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}

/// DNS-rebinding defense: requires exactly one `Host` header equal to the
/// bound `127.0.0.1:<port>` address.
pub(super) fn valid_host(request: &Request, expected_host: &str) -> bool {
    let mut hosts = request.header_values("host");
    matches!((hosts.next(), hosts.next()), (Some(host), None) if host == expected_host)
}

/// Keeps `preview::from_the_web` semantics for `Origin`/`Referer`: refuses any
/// web origin trying to fetch local pages or post results.
///
/// For `POST` (`allow_null_origin = false`), `"null"` origins (such as
/// sandboxed iframes) are also refused.
pub(super) fn from_the_web(
    request: &Request,
    expected_origin: &str,
    allow_null_origin: bool,
) -> bool {
    ["origin", "referer"]
        .into_iter()
        .flat_map(|name| request.header_values(name))
        .filter(|value| !value.is_empty())
        .any(|value| {
            if value == "null" {
                return !allow_null_origin;
            }
            !value
                .strip_prefix(expected_origin)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// Requires `POST` requests to declare `application/json`, preventing simple
/// cross-origin HTML form submissions from reaching `/.sheprd/send`.
pub(super) fn is_json_content_type(request: &Request) -> bool {
    let mut values = request.header_values("content-type");
    let Some(value) = values.next() else {
        return false;
    };
    if values.next().is_some() {
        return false;
    }
    let media_type = value.split(';').next().unwrap_or_default().trim();
    media_type.eq_ignore_ascii_case("application/json")
}

/// Injects `<script src="/.sheprd/bridge.js"></script>` into local HTML files so
/// `window.sheprd` is ready before `/.sheprd/kit.js` and the page's own scripts,
/// matching wry's initialization script on macOS and Windows.
pub(super) fn inject_bridge(html: Vec<u8>) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(&html) else {
        return html;
    };
    if text.contains("/.sheprd/bridge.js") || text.contains("/.herdr/bridge.js") {
        return html;
    }
    let insert_at = find_head_open_end(text)
        .or_else(|| find_doctype_end(text))
        .unwrap_or_else(|| if text.starts_with('\u{feff}') { 3 } else { 0 });
    let mut out = String::with_capacity(text.len() + BRIDGE_TAG.len());
    out.push_str(&text[..insert_at]);
    out.push_str(BRIDGE_TAG);
    out.push_str(&text[insert_at..]);
    out.into_bytes()
}

/// Byte offset immediately after the first `<head>` or `<head ...>` opening tag.
fn find_head_open_end(html: &str) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut i = 0;
    while i + 5 < bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1..i + 5].eq_ignore_ascii_case(b"head")
            && matches!(bytes[i + 5], b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/')
        {
            let close = html[i + 5..].find('>')?;
            return Some(i + 5 + close + 1);
        }
        i += 1;
    }
    None
}

/// Byte offset immediately after a leading `<!doctype ...>` declaration.
fn find_doctype_end(html: &str) -> Option<usize> {
    let start = if html.starts_with('\u{feff}') { 3 } else { 0 };
    let rest = html[start..].trim_start_matches(|c: char| c.is_ascii_whitespace());
    let offset = html.len() - rest.len();
    if rest.len() >= 9 && rest.as_bytes()[..9].eq_ignore_ascii_case(b"<!doctype") {
        let close = rest.find('>')?;
        return Some(offset + close + 1);
    }
    None
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",                              // i18n: data
        202 => "Accepted",                        // i18n: data
        302 => "Found",                           // i18n: data
        400 => "Bad Request",                     // i18n: data
        403 => "Forbidden",                       // i18n: data
        404 => "Not Found",                       // i18n: data
        405 => "Method Not Allowed",              // i18n: data
        411 => "Length Required",                 // i18n: data
        413 => "Payload Too Large",               // i18n: data
        431 => "Request Header Fields Too Large", // i18n: data
        503 => "Service Unavailable",             // i18n: data
        _ => "Error",                             // i18n: data
    }
}

pub(super) fn write_response(
    writer: &mut impl Write,
    status: u16,
    content_type: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    write!(
        writer,
        // i18n: data
        "HTTP/1.1 {status} {}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n",
        reason_phrase(status),
        body.len(),
    )?;
    for (name, value) in extra_headers {
        write!(writer, "{name}: {value}\r\n")?;
    }
    writer.write_all(b"\r\n")?;
    if !head_only && !body.is_empty() {
        writer.write_all(body)?;
    }
    writer.flush()
}

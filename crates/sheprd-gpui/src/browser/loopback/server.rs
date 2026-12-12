//! Background loopback HTTP server (`127.0.0.1:0`) with bounded worker
//! threads and bounded queues. Nothing here touches disk on the UI thread.

use super::{
    IncomingResult, ServedPage,
    http::{
        Method, from_the_web, inject_bridge, is_json_content_type, parse_request, valid_host,
        write_response,
    },
};
use crate::browser::{annotate::Report, kit, local_files};
use std::{
    collections::{HashMap, VecDeque},
    io::{BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const BRIDGE_JS: &str = include_str!("bridge.js");

/// Maximum distinct local pages kept in memory at once; oldest evicted first.
const MAX_PAGES: usize = 64;
/// Bounded socket queue fed to the fixed worker pool; overflow answers 503.
const CONNECTION_QUEUE: usize = 64;
/// Fixed worker threads serving loopback HTTP requests.
const WORKERS: usize = 4;
/// Bounded queue of page results waiting for the UI thread to pull them.
const RESULT_QUEUE: usize = 16;
/// Total deadline for an entire HTTP request/response (blocks slow-drip peers).
const IO_TIMEOUT: Duration = Duration::from_secs(5);
/// Per-I/O poll slice so active workers notice server shutdown promptly.
const IO_POLL_SLICE: Duration = Duration::from_millis(100);

struct PageTable {
    entries: HashMap<String, ServedPage>,
    order: VecDeque<String>,
}

impl PageTable {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// Registers `page`, reusing the existing token when the exact same file
    /// and recipient are already served so refreshing a browser tab keeps
    /// working. Evicts the oldest token past [`MAX_PAGES`].
    fn register(&mut self, page: ServedPage) -> Result<String, std::io::Error> {
        if let Some((token, existing)) = self
            .entries
            .iter_mut()
            .find(|(_, entry)| entry.file == page.file && entry.recipient == page.recipient)
        {
            existing.daemon = page.daemon;
            existing.window = page.window;
            return Ok(token.clone());
        }
        let token = generate_token()?;
        while self.entries.len() >= MAX_PAGES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.entries.insert(token.clone(), page);
        self.order.push_back(token.clone());
        Ok(token)
    }

    fn get(&self, token: &str) -> Option<ServedPage> {
        self.entries.get(token).cloned()
    }
}

fn generate_token() -> Result<String, std::io::Error> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        // i18n: data
        .map_err(|error| std::io::Error::other(format!("random token failed: {error}")))?;
    let mut hex = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

fn is_valid_token(token: &str) -> bool {
    token.len() == 64
        && token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

struct Shared {
    port: u16,
    pages: RwLock<PageTable>,
    theme: RwLock<String>,
    results: SyncSender<IncomingResult>,
    shutdown: AtomicBool,
}

impl Shared {
    fn expected_host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    fn expected_origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn theme_css(&self) -> String {
        self.theme
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    fn page(&self, token: &str) -> Option<ServedPage> {
        if !is_valid_token(token) {
            return None;
        }
        self.pages
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(token)
    }
}

pub(super) struct Server {
    shared: Arc<Shared>,
    results: Receiver<IncomingResult>,
    accept: Option<JoinHandle<()>>,
    workers: Vec<JoinHandle<()>>,
}

impl Server {
    pub(super) fn start(initial_theme: String) -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
        let port = listener.local_addr()?.port();
        let (result_tx, result_rx) = mpsc::sync_channel(RESULT_QUEUE);
        let shared = Arc::new(Shared {
            port,
            pages: RwLock::new(PageTable::new()),
            theme: RwLock::new(initial_theme),
            results: result_tx,
            shutdown: AtomicBool::new(false),
        });
        let (conn_tx, conn_rx) = mpsc::sync_channel::<TcpStream>(CONNECTION_QUEUE);
        let conn_rx = Arc::new(Mutex::new(conn_rx));

        let mut workers = Vec::with_capacity(WORKERS);
        for index in 0..WORKERS {
            let shared = shared.clone();
            let rx = conn_rx.clone();
            let handle = thread::Builder::new()
                .name(format!("browser-loopback-worker-{index}"))
                .spawn(move || worker_loop(&shared, &rx))?;
            workers.push(handle);
        }

        let accept_shared = shared.clone();
        let accept = thread::Builder::new()
            .name("browser-loopback-accept".into())
            .spawn(move || accept_loop(listener, &accept_shared, conn_tx))?;

        Ok(Self {
            shared,
            results: result_rx,
            accept: Some(accept),
            workers,
        })
    }

    #[cfg(test)]
    pub(super) fn port(&self) -> u16 {
        self.shared.port
    }

    pub(super) fn set_theme(&self, css: String) {
        *self
            .shared
            .theme
            .write()
            .unwrap_or_else(|poison| poison.into_inner()) = css;
    }

    pub(super) fn register(&self, page: ServedPage) -> std::io::Result<String> {
        let entry = page.file.encoded_entry();
        let token = self
            .shared
            .pages
            .write()
            .unwrap_or_else(|poison| poison.into_inner())
            .register(page)?;
        Ok(format!(
            "http://127.0.0.1:{}/p/{token}/{entry}",
            self.shared.port
        ))
    }

    pub(super) fn try_recv(&self) -> Option<IncomingResult> {
        self.results.try_recv().ok()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.shared.port)),
            Duration::from_millis(100),
        );
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn accept_loop(listener: TcpListener, shared: &Shared, tx: SyncSender<TcpStream>) {
    for stream in listener.incoming() {
        if shared.shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            continue;
        };
        if let Err(TrySendError::Full(mut stream) | TrySendError::Disconnected(mut stream)) =
            tx.try_send(stream)
        {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
            let _ = write_response(&mut stream, 503, "text/plain", &[], b"", false);
        }
    }
}

fn worker_loop(shared: &Shared, rx: &Mutex<Receiver<TcpStream>>) {
    loop {
        let stream = {
            let guard = rx.lock().unwrap_or_else(|poison| poison.into_inner());
            guard.recv()
        };
        let Ok(mut stream) = stream else {
            break;
        };
        if shared.shutdown.load(Ordering::SeqCst) {
            break;
        }
        handle_connection(&mut stream, shared);
    }
}

/// Wraps a `TcpStream` to enforce a single total deadline across a request and
/// response and abort I/O promptly when `shutdown` is set.
struct DeadlineStream<'a> {
    stream: &'a mut TcpStream,
    shutdown: &'a AtomicBool,
    deadline: Instant,
}

impl DeadlineStream<'_> {
    fn next_slice(&self) -> std::io::Result<Duration> {
        if self.shutdown.load(Ordering::SeqCst) {
            // `ConnectionAborted` (not `Interrupted`) so `read_until`,
            // `read_exact`, and `write_all` stop immediately instead of retrying.
            return Err(std::io::Error::new(
                std::io::ErrorKind::ConnectionAborted,
                // i18n: data
                "loopback server shutting down",
            ));
        }
        let Some(remaining) = self.deadline.checked_duration_since(Instant::now()) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                // i18n: data
                "request deadline exceeded",
            ));
        };
        Ok(remaining.min(IO_POLL_SLICE).max(Duration::from_millis(1)))
    }
}

impl Read for DeadlineStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let slice = self.next_slice()?;
            let _ = self.stream.set_read_timeout(Some(slice));
            match self.stream.read(buf) {
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                other => return other,
            }
        }
    }
}

impl Write for DeadlineStream<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        loop {
            let slice = self.next_slice()?;
            let _ = self.stream.set_write_timeout(Some(slice));
            match self.stream.write(buf) {
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                other => return other,
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

fn handle_connection(stream: &mut TcpStream, shared: &Shared) {
    let mut conn = DeadlineStream {
        stream,
        shutdown: &shared.shutdown,
        deadline: Instant::now() + IO_TIMEOUT,
    };
    let request = {
        let mut reader = BufReader::new(&mut conn);
        match parse_request(&mut reader) {
            Ok(request) => request,
            Err(status) => {
                if !shared.shutdown.load(Ordering::SeqCst) {
                    let _ = write_response(&mut conn, status, "text/plain", &[], b"", false);
                }
                return;
            }
        }
    };
    if shared.shutdown.load(Ordering::SeqCst) {
        return;
    }

    let expected_host = shared.expected_host();
    if !valid_host(&request, &expected_host) {
        let _ = write_response(&mut conn, 403, "text/plain", &[], b"", false);
        return;
    }

    let expected_origin = shared.expected_origin();
    let allow_null_origin = matches!(request.method, Method::Get | Method::Head);
    if from_the_web(&request, &expected_origin, allow_null_origin) {
        let _ = write_response(&mut conn, 403, "text/plain", &[], b"", false);
        return;
    }

    match request.method {
        Method::Get | Method::Head => handle_get(&mut conn, &request.path, request.method, shared),
        Method::Post => handle_post(&mut conn, &request, shared),
        Method::Other => {
            let _ = write_response(
                &mut conn,
                405,
                "text/plain",
                // i18n: data
                &[("Allow", "GET, HEAD, POST")],
                b"",
                false,
            );
        }
    }
}

fn kit_or_bridge_asset(path: &str, shared: &Shared) -> Option<(Vec<u8>, &'static str)> {
    if kit::kit_file(path) == Some("bridge.js") {
        return Some((
            BRIDGE_JS.as_bytes().to_vec(),
            "text/javascript; charset=utf-8",
        ));
    }
    kit::asset(path, &shared.theme_css())
}

fn handle_get(stream: &mut impl Write, path: &str, method: Method, shared: &Shared) {
    let head_only = method == Method::Head;

    // Root-relative kit & bridge paths (`/.sheprd/kit.css`, `kit.js`,
    // `theme.css`, `bridge.js`, also under `/.herdr/`) used by local pages.
    if let Some((body, content_type)) = kit_or_bridge_asset(path, shared) {
        let _ = write_response(stream, 200, content_type, &[], &body, head_only);
        return;
    }

    // Token-scoped routes: `/p/<token>` or `/p/<token>/<rest>`.
    let Some(rest) = path.strip_prefix("/p/") else {
        let _ = write_response(stream, 404, "text/plain", &[], b"", head_only);
        return;
    };
    let (token, subpath) = match rest.split_once('/') {
        Some((token, sub)) => (token, Some(sub)),
        None => (rest, None),
    };
    let Some(page) = shared.page(token) else {
        let _ = write_response(stream, 404, "text/plain", &[], b"", head_only);
        return;
    };
    let Some(subpath) = subpath else {
        let location = format!("/p/{token}/");
        let _ = write_response(
            stream,
            302,
            "text/plain",
            // i18n: data
            &[("Location", &location)],
            b"",
            head_only,
        );
        return;
    };

    let request_path = format!("/{subpath}");
    // Allow token-relative kit/bridge requests too (`/p/<token>/.sheprd/...`).
    if let Some((body, content_type)) = kit_or_bridge_asset(&request_path, shared) {
        let _ = write_response(stream, 200, content_type, &[], &body, head_only);
        return;
    }

    match local_files::read(page.file.root(), &request_path) {
        Ok(served) => {
            let body = if !served.markdown && served.content_type == "text/html; charset=utf-8" {
                inject_bridge(served.bytes)
            } else {
                served.bytes
            };
            let _ = write_response(stream, 200, served.content_type, &[], &body, head_only);
        }
        Err(status) => {
            let _ = write_response(stream, status, "text/plain", &[], b"", head_only);
        }
    }
}

fn handle_post(stream: &mut impl Write, request: &super::http::Request, shared: &Shared) {
    let Some(rest) = request.path.strip_prefix("/p/") else {
        let _ = write_response(stream, 404, "text/plain", &[], b"", false);
        return;
    };
    let Some((token, ".sheprd/send" | ".herdr/send")) = rest.split_once('/') else {
        let _ = write_response(stream, 404, "text/plain", &[], b"", false);
        return;
    };
    let Some(page) = shared.page(token) else {
        let _ = write_response(stream, 404, "text/plain", &[], b"", false);
        return;
    };
    if !is_json_content_type(request) {
        let _ = write_response(stream, 403, "text/plain", &[], b"", false);
        return;
    }
    let expected_referer = format!("{}/p/{token}", shared.expected_origin());
    if request.header_values("referer").any(|referer| {
        !referer
            .strip_prefix(&expected_referer)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with(['/', '?', '#']))
    }) {
        let _ = write_response(stream, 403, "text/plain", &[], b"", false);
        return;
    }
    let Ok(body) = std::str::from_utf8(&request.body) else {
        let _ = write_response(stream, 400, "text/plain", &[], b"", false);
        return;
    };
    let Some(Report::Sent { summary, data }) = Report::parse(body) else {
        let _ = write_response(stream, 400, "text/plain", &[], b"", false);
        return;
    };
    let incoming = IncomingResult {
        token: token.to_owned(),
        page,
        summary,
        data,
    };
    match shared.results.try_send(incoming) {
        Ok(()) => {
            let _ = write_response(
                stream,
                202,
                "application/json",
                &[],
                br#"{"status":"pending_confirmation"}"#,
                false,
            );
        }
        Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
            let _ = write_response(stream, 503, "text/plain", &[], b"", false);
        }
    }
}

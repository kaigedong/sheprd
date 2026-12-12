//! `/api/v2/browser/{tab}/page/…`: a desktop browser tab's page, for a
//! phone to show what the desktop does. A local file's tab serves the files
//! of its folder, as the desktop's own preview does; a tab on this
//! computer's loopback passes the request to that port. Nothing else is
//! reachable: only the tabs Sheprd last sent, never another path or port.

mod loopback_tls;
mod markdown;
mod proxy;

pub(super) use proxy::with_query_and_fragment;

use crate::control::browser_tabs::{TabPage, plain_component};
use crate::web::{Device, Shared};
use axum::{
    body::Body,
    extract::{Path as Route, Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::path::{Path, PathBuf};

/// The largest file served, as the desktop's preview serves.
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

const KIT_CSS: &str = include_str!("../../../sheprd-gpui/src/browser/kit/kit.css");
const KIT_JS: &str = include_str!("../../../sheprd-gpui/src/browser/kit/kit.js");

/// Any method, `/api/v2/browser/{tab}/page` and below.
pub(crate) async fn page(
    State(state): State<Shared>,
    Device(_): Device,
    Route(params): Route<Vec<(String, String)>>,
    request: Request,
) -> Response {
    if state.demo {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(tab) = params
        .iter()
        .find(|(name, _)| name == "tab")
        .and_then(|(_, tab)| tab.parse::<u64>().ok())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let prefix = format!("/api/v2/browser/{tab}/page");
    let path = request
        .uri()
        .path()
        .strip_prefix(&prefix)
        .unwrap_or_default()
        .to_owned();
    let boot = state.hub.layout().boot.clone();
    let (page, theme) = {
        let tabs = state.browser_tabs.borrow();
        // Tabs sent for another boot are gone from every phone's list, so
        // their folders and ports are no longer served either.
        let Some(found) = tabs.get(tab).filter(|_| tabs.boot_id == boot) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        (found.page.clone(), tabs.theme_css.clone())
    };
    let mut response = match page {
        TabPage::File { root, .. } => {
            if !matches!(*request.method(), Method::GET | Method::HEAD) {
                return StatusCode::METHOD_NOT_ALLOWED.into_response();
            }
            file(PathBuf::from(root), path, theme).await
        }
        page @ TabPage::Web { .. } => match page.loopback_port() {
            Some(port) => proxy::forward(tab, &page, port, request).await,
            None => StatusCode::NOT_FOUND.into_response(),
        },
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn file(root: PathBuf, path: String, theme: String) -> Response {
    if let Some((body, kind)) = kit(&path, theme) {
        return ([(header::CONTENT_TYPE, kind)], body).into_response();
    }
    let Some(requested) = requested_file(&root, &path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let read = tokio::task::spawn_blocking(move || read(&root, &requested)).await;
    match read {
        Ok(Some(Served::File(body, kind))) => {
            ([(header::CONTENT_TYPE, kind)], Body::from(body)).into_response()
        }
        Ok(Some(Served::Note(html))) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CONTENT_SECURITY_POLICY, markdown::POLICY),
            ],
            html,
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The explainer kit a mockup links, as the desktop serves it beside the
/// page; files whose names start with a dot are never read from the folder.
/// `/.herdr/` is the folder's name before the Sheprd rename, for pages
/// written for it.
fn kit(path: &str, theme: String) -> Option<(String, &'static str)> {
    let file = ["/.sheprd/", "/.herdr/"]
        .iter()
        .find_map(|folder| path.strip_prefix(folder))?;
    Some(match file {
        "kit.css" => (KIT_CSS.to_owned(), "text/css; charset=utf-8"),
        "kit.js" => (KIT_JS.to_owned(), "text/javascript; charset=utf-8"),
        "theme.css" => (theme, "text/css; charset=utf-8"),
        _ => return None,
    })
}

/// The file a request names under `root`, or `None` when the name is not
/// a plain relative path: no `..`, nothing hidden, nothing empty. A folder
/// serves its `index.html`.
pub(super) fn requested_file(root: &Path, request_path: &str) -> Option<PathBuf> {
    let entry = request_path.trim_start_matches('/');
    let entry = if entry.is_empty() || entry.ends_with('/') {
        format!("{entry}index.html")
    } else {
        entry.to_owned()
    };
    entry.split('/').try_fold(root.to_owned(), |path, part| {
        let part = percent_encoding::percent_decode_str(part)
            .decode_utf8()
            .ok()?;
        plain_component(&part).then(|| path.join(part.as_ref()))
    })
}

/// What a file serves as: its own bytes, or a Markdown note rendered.
#[derive(Debug, PartialEq, Eq)]
enum Served {
    File(Vec<u8>, &'static str),
    Note(String),
}

/// Reads `path` when it is a regular file under `root` once links are
/// resolved, so none leads out of the folder or to a hidden file in it,
/// and is not too large.
fn read(root: &Path, path: &Path) -> Option<Served> {
    let root = std::fs::canonicalize(root).ok()?;
    let path = std::fs::canonicalize(path).ok()?;
    let inside = path.strip_prefix(&root).ok()?;
    let plain = inside.components().all(|part| match part {
        std::path::Component::Normal(name) => name.to_str().is_some_and(plain_component),
        _ => false,
    });
    if !plain {
        return None;
    }
    let metadata = std::fs::metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let body = std::fs::read(&path).ok()?;
    if markdown::is_markdown(&path) {
        let name = path.file_name()?.to_string_lossy();
        return Some(Served::Note(markdown::page(
            &String::from_utf8_lossy(&body),
            &name,
        )));
    }
    Some(Served::File(body, content_type(&path)))
}

fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

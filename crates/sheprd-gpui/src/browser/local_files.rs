//! Reads files from a local page's folder, shared by the native preview scheme
//! (`preview`) and Linux's loopback HTTP server (`loopback`).
//!
//! Refuses anything outside the folder (including symlinks leading out of it),
//! hidden/dot files, non-regular files, and files over [`MAX_FILE_BYTES`].
//! Markdown files render to sanitized HTML with a strict CSP.

use super::{location::requested_file, markdown};
use std::path::Path;

pub(super) const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// A local file read from disk and ready to serve.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ServedFile {
    pub(super) bytes: Vec<u8>,
    pub(super) content_type: &'static str,
    /// Rendered Markdown carries its own strict CSP and must never have
    /// scripts injected into it.
    pub(super) markdown: bool,
}

pub(super) fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("pdf") => "application/pdf",
        Some("xml") => "application/xml",
        Some("xhtml") => "application/xhtml+xml",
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
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Top-level documents, as distinct from assets such as fonts and scripts.
impl crate::browser::LocalFile {
    pub(crate) fn previews(path: &Path, len: u64) -> bool {
        if len > MAX_FILE_BYTES {
            return false;
        }
        let mime = content_type(path);
        markdown::is_markdown(path)
            || matches!(
                mime,
                "text/html; charset=utf-8"
                    | "application/pdf"
                    | "application/xml"
                    | "application/xhtml+xml"
            )
    }
}

/// Reads `request_path` under `root`, refusing anything a link leads out of the
/// folder, anything that is not a regular file, and anything too large.
pub(super) fn read(root: &Path, request_path: &str) -> Result<ServedFile, u16> {
    read_bounded(root, request_path, MAX_FILE_BYTES)
}

pub(super) fn read_bounded(
    root: &Path,
    request_path: &str,
    max_bytes: u64,
) -> Result<ServedFile, u16> {
    let file = requested_file(root, request_path).ok_or(404_u16)?;
    let root = root.canonicalize().map_err(|_| 404_u16)?;
    let resolved = file.canonicalize().map_err(|_| 404_u16)?;
    if !resolved.starts_with(&root) {
        return Err(403);
    }
    let metadata = resolved.metadata().map_err(|_| 404_u16)?;
    if !metadata.is_file() {
        return Err(404);
    }
    if metadata.len() > max_bytes {
        return Err(413);
    }
    let bytes = std::fs::read(&resolved).map_err(|_| 404_u16)?;
    if markdown::is_markdown(&resolved) {
        let name = resolved
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let page = markdown::page(&String::from_utf8_lossy(&bytes), name);
        return Ok(ServedFile {
            bytes: page.into_bytes(),
            content_type: "text/html; charset=utf-8",
            markdown: true,
        });
    }
    Ok(ServedFile {
        bytes,
        content_type: content_type(&resolved),
        markdown: false,
    })
}

#[cfg(test)]
mod tests;

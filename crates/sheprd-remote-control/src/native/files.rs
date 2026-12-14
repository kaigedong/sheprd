//! Paired phone access to one listed Git checkout. File contents and
//! searches stay out of URLs. No shell, terminal or published-share fallback.
mod disk;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

use crate::native::changes::local;
use crate::web::{Device, Shared};
use axum::{
    Json,
    extract::{Path as Param, State},
    response::{IntoResponse as _, Response},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io,
    path::Path,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

const EDIT: usize = 256 * 1024;
const READ: usize = 1024 * 1024;
const PAGE: usize = 100;
const MAX_PATH: usize = 1024;
static READERS: Semaphore = Semaphore::const_new(4);
static WRITER: Semaphore = Semaphore::const_new(1);

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Probe,
    List,
    Name,
    Content,
    Read,
    Video,
    Save,
    Copy,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    action: Action,
    branch: String,
    #[serde(default)]
    checkout: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    query: String,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    ignored: bool,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    revision: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    destination: String,
    #[serde(default)]
    crlf: bool,
    #[serde(default)]
    bom: bool,
}

#[derive(Serialize, Default)]
pub(crate) struct Reply {
    checkout: String,
    entries: Vec<Entry>,
    more: bool,
    partial: bool,
    document: Option<disk::Document>,
    error: Option<&'static str>,
}

#[derive(Serialize)]
struct Entry {
    path: String,
    directory: bool,
    line: Option<usize>,
    snippet: Option<String>,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("The workspace changed. Reopen Files.")]
    Moved,
    #[error("File access is restricted.")]
    Denied,
    #[error("The file changed on the computer.")]
    Conflict,
    #[error("The file was moved or deleted.")]
    Deleted,
    #[error("This file is larger than 1 MiB.")]
    Large,
    #[error("Binary or unsupported encoding.")]
    Binary,
    #[error("This file cannot be edited losslessly.")]
    ReadOnly,
    #[error("A file already exists at that path.")]
    Exists,
    #[error("The host is busy. Try again.")]
    Busy,
    #[error("The host could not finish the file operation.")]
    Io(#[from] io::Error),
    #[error("Failed to access a checkout entry.")]
    Fs(#[from] rustix::io::Errno),
}

impl Error {
    fn reply(&self) -> Reply {
        let code = match self {
            Self::Moved => "moved",
            Self::Denied => "denied",
            Self::Conflict => "conflict",
            Self::Deleted => "deleted",
            Self::Large => "large",
            Self::Binary => "binary",
            Self::ReadOnly => "readonly",
            Self::Exists => "exists",
            Self::Busy => "busy",
            Self::Fs(_) | Self::Io(_) => "io",
        };
        Reply {
            error: Some(code),
            ..Reply::default()
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

pub(crate) async fn request(
    State(state): State<Shared>,
    _: Device,
    Param(workspace): Param<String>,
    Json(req): Json<Request>,
) -> Response {
    let slots = if matches!(req.action, Action::Copy | Action::Save) {
        &WRITER
    } else {
        &READERS
    };
    let Ok(permit) = slots.try_acquire() else {
        return Json(Error::Busy.reply()).into_response();
    };
    match tokio::task::spawn_blocking(move || serve(&state, &workspace, &req, permit)).await {
        Ok(Ok(response)) => response,
        Ok(Err(e)) => Json(e.reply()).into_response(),
        Err(_) => Json(Error::Busy.reply()).into_response(),
    }
}

fn serve(
    state: &Shared,
    workspace: &str,
    req: &Request,
    permit: tokio::sync::SemaphorePermit<'static>,
) -> Result<Response> {
    if state.demo || req.branch.is_empty() || req.branch.len() > MAX_PATH {
        return Err(Error::Denied);
    }
    let listed = || {
        let layout = state.hub.layout();
        let ws = layout.workspace(workspace).ok_or(Error::Moved)?;
        if ws.branch.as_deref() != Some(&req.branch) {
            return Err(Error::Moved);
        }
        let cwd = ws.checkout_folder().ok_or(Error::Moved)?;
        Ok((layout.boot.clone(), cwd.to_owned()))
    };
    let identity = listed()?;
    let cwd = Path::new(&identity.1);
    if !cwd.is_absolute() {
        return Err(Error::Denied);
    }
    let root = local::root(cwd).map_err(|_| Error::Moved)?;
    if !root.is_absolute() || root.parent().is_none() || !cwd.canonicalize()?.starts_with(&root) {
        return Err(Error::Moved);
    }
    let dir = disk::root(&root)?;
    let key = disk::identity(&dir, workspace, &req.branch, &root)?;
    if !matches!(req.action, Action::Probe) && req.checkout != key {
        return Err(Error::Moved);
    }
    let validate = || {
        if listed()? != identity
            || disk::identity(&disk::root(&root)?, workspace, &req.branch, &root)? != key
            || local::git(&root, &["symbolic-ref", "--short", "HEAD"])?.trim_end() != req.branch
        {
            return Err(Error::Moved);
        }
        Ok(())
    };
    validate()?;
    let mut reply = Reply::default();
    match req.action {
        Action::Probe => {}
        Action::List | Action::Name | Action::Content => browse(&root, &dir, req, &mut reply)?,
        Action::Video => {
            let (file, size) = disk::video(&dir, &req.path)?;
            validate()?;
            return Ok(crate::web::attachment(
                tokio::fs::File::from_std(file),
                size,
                permit,
            ));
        }
        Action::Read => reply.document = Some(disk::read(&dir, &req.path, READ)?),
        Action::Save | Action::Copy => reply.document = Some(disk::write(&dir, req, validate)?),
    }
    validate()?;
    reply.checkout = key;
    Ok(Json(reply).into_response())
}

/// A single policy for reads, discovery, search, writes and both ends of copies.
fn allowed(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= MAX_PATH
        && path.split('/').count() <= 64
        && path.split('/').all(|part| {
            let lower = part.to_ascii_lowercase();
            !part.is_empty()
                && !part.contains(['\\', ':'])
                && !part.chars().any(char::is_control)
                && !matches!(
                    lower.as_str(),
                    "." | ".."
                        | ".git"
                        | ".ssh"
                        | ".aws"
                        | ".gnupg"
                        | ".kube"
                        | ".netrc"
                        | ".npmrc"
                        | ".pypirc"
                        | ".docker"
                        | ".config"
                        | ".gitmodules"
                        | ".gitconfig"
                        | ".herdr"
                        | ".sheprd"
                        | ".codex"
                        | ".claude"
                        | "credentials.json"
                        | "secrets.json"
                        | "credentials"
                        | "authorized_keys"
                        | ".git-credentials"
                        | "secrets"
                        | "keychain"
                )
                && !lower.starts_with(".sheprd-file-")
                && !lower.starts_with(".env")
                && !lower.starts_with("id_")
                && !lower.contains("private_key")
                && ![
                    ".pem",
                    ".key",
                    ".p12",
                    ".pfx",
                    ".jks",
                    ".keystore",
                    ".kdbx",
                    ".env",
                ]
                .iter()
                .any(|s| lower.ends_with(s))
        })
}

fn browse(root: &Path, dir: &std::fs::File, req: &Request, reply: &mut Reply) -> Result<()> {
    if !req.path.is_empty() && !allowed(&req.path) || req.query.len() > 256 {
        return Err(Error::Denied);
    }
    let listing = matches!(req.action, Action::List);
    let query = req.query.to_lowercase();
    if !listing && query.trim().is_empty() {
        return Ok(());
    }
    // Git applies nested ignore rules and excludes repository internals.
    // Literal pathspecs and -z keep filenames out of the command language.
    let mut args = vec![
        "-c",
        "core.fsmonitor=false",
        "ls-files",
        "-z",
        "--deduplicate",
        "--cached",
        "--others",
    ];
    if !req.ignored {
        args.push("--exclude-standard")
    }
    if listing && !req.path.is_empty() {
        args.extend(["--", &req.path])
    }
    let paths = local::git_bytes(root, &args)?;
    let mut names = BTreeSet::new();
    let start = Instant::now();
    let mut remaining = 16 * READ;
    let prefix = if req.path.is_empty() {
        String::new()
    } else {
        format!("{}/", req.path)
    };
    for (index, bytes) in paths.split(|b| *b == 0).enumerate() {
        if index >= 100_000 || start.elapsed() > Duration::from_secs(2) {
            reply.partial = true;
            break;
        }
        let Ok(path) = std::str::from_utf8(bytes) else {
            continue;
        };
        if !allowed(path) || (!req.hidden && path.split('/').any(|c| c.starts_with('.'))) {
            continue;
        }
        if listing {
            let Some(rest) = path.strip_prefix(&prefix) else {
                continue;
            };
            if let Some((folder, _)) = rest.split_once('/') {
                names.insert((false, format!("{prefix}{folder}")));
                continue;
            }
        }
        if matches!(req.action, Action::Content) {
            if remaining == 0 || reply.entries.len() >= 50 {
                reply.partial = true;
                break;
            }
            let Ok(doc) = disk::searchable(dir, path, &mut remaining) else {
                continue;
            };

            for (i, line) in doc.text.lines().enumerate() {
                if line.to_lowercase().contains(&query) {
                    reply.entries.push(Entry {
                        path: path.to_owned(),
                        directory: false,
                        line: Some(i + 1),
                        snippet: Some(line.chars().take(160).collect()),
                    });
                    if reply.entries.len() == 50 {
                        reply.partial = true;
                        return Ok(());
                    }
                }
            }
        } else if listing || path.to_lowercase().contains(&query) {
            names.insert((true, path.to_owned()));
        }
    }
    let mut skipped = 0;
    for (file, path) in names {
        if start.elapsed() > Duration::from_secs(2) {
            reply.partial = true;
            break;
        }
        if !disk::visible(dir, &path, file) {
            continue;
        }
        if skipped < req.offset {
            skipped += 1;
            continue;
        }
        if reply.entries.len() == PAGE {
            reply.more = true;
            break;
        }
        reply.entries.push(Entry {
            path,
            directory: !file,
            line: None,
            snippet: None,
        });
    }
    Ok(())
}

fn digest(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(bytes))
}

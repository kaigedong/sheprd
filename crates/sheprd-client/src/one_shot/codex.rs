//! Codex run once on its own. Three guards keep it to the answer, so a
//! Codex that adds a tool later still reads nothing it is not given:
//!
//! - its permission profile ([`PROFILE`]) lets nothing it runs see a file;
//! - the tools known today that run commands are turned off by name;
//! - its event stream is read as it comes, and the run is stopped at the
//!   first event that is anything but its message or reasoning ([`read`]).

use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read},
    sync::atomic::{AtomicBool, Ordering},
};

/// The permission profile Codex runs under: no file at all.
const PROFILE: &str = "sheprd-naming";
/// The most of Codex's event stream read, in bytes: its reasoning comes too.
const MAX_EVENT_BYTES: u64 = 256 * 1024;

/// Codex's arguments for one answer to the prompt on its standard input: no
/// saved session, none of the user's configuration, so no MCP server, no
/// file it may reach, nothing that runs a command, and its events as JSON
/// lines for [`read`]. A Codex too old for one of these refuses to start
/// rather than run without it.
pub fn stdin_args() -> Vec<OsString> {
    let profile = format!("permissions.{PROFILE}.filesystem={{\":root\"=\"none\"}}");
    let default = format!("default_permissions=\"{PROFILE}\"");
    [
        "exec",
        "--ignore-user-config",
        "--ignore-rules",
        "--ephemeral",
        "--model",
        "gpt-6-luna",
        "--skip-git-repo-check",
        "--json",
        "-c",
        &profile,
        "-c",
        &default,
        // Loading AGENTS.md would start a filesystem helper inside the
        // deny-all profile, failing the session before it sees the prompt.
        "-c",
        "project_doc_max_bytes=0",
        "-c",
        "web_search=\"disabled\"",
        "--disable",
        "shell_tool",
        "--disable",
        "unified_exec",
        "--disable",
        "apps",
        "--disable",
        "plugins",
        "--disable",
        "hooks",
        "-",
    ]
    .iter()
    .map(OsString::from)
    .collect()
}

/// What one line of Codex's event stream says.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum Event {
    /// Its finished message: the answer, unless a later one replaces it.
    Message(String),
    /// Anything that neither answers nor acts: the thread or turn starting
    /// or ending, reasoning, a message still being written.
    Quiet,
    /// An item that is not its message or reasoning: it used a tool.
    Acted,
}

/// What `line`, one of Codex's JSON events, says. Only items are judged:
/// everything Codex does with a tool comes as one.
pub(super) fn event(line: &[u8]) -> Event {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(line) else {
        return Event::Quiet;
    };
    let kind = value["type"].as_str().unwrap_or_default();
    if !kind.starts_with("item.") {
        return Event::Quiet;
    }
    let item = &value["item"];
    match item["type"].as_str() {
        Some("reasoning") => Event::Quiet,
        Some("agent_message") if kind == "item.completed" => {
            Event::Message(item["text"].as_str().unwrap_or_default().to_owned())
        }
        Some("agent_message") => Event::Quiet,
        _ => Event::Acted,
    }
}

/// Blocking: Codex's last message on `stdout`, which streams its events.
/// The first event of it acting sets `acted` and ends the reading, so the
/// run is stopped and its answer dropped.
pub(super) fn read(stdout: impl Read, acted: &AtomicBool) -> Vec<u8> {
    let mut reader = BufReader::new(stdout.take(MAX_EVENT_BYTES));
    let mut message = Vec::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        match event(&line) {
            Event::Message(text) => message = text.into_bytes(),
            Event::Quiet => {}
            Event::Acted => {
                acted.store(true, Ordering::Release);
                return Vec::new();
            }
        }
    }
    // The rest is drained so Codex never blocks on a full pipe.
    let _ = std::io::copy(&mut reader.into_inner().into_inner(), &mut std::io::sink());
    message
}

//! Remote Antigravity session & preference transport over Sheprd's existing
//! `sheprd_client::Host` (SSH / Cloud / WSL). Allows a Linux/macOS Sheprd
//! client connected to a remote host to browse, search, organize, and resume
//! that remote host's Antigravity CLI conversations transparently.

use std::{collections::HashSet, path::PathBuf, sync::atomic::AtomicBool, time::Duration};

use serde::Deserialize;
use sheprd_client::{ConnectTarget, ScriptLimits};

use crate::teleport::Host;

use super::store::{
    AntigravitySession, SidebarPrefs, build_fts_query, session_from_row_with_home, sort_sessions,
};

/// Maximum JSON payload returned by a remote SQLite snapshot or FTS query.
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;
/// Idle timeout for remote helper commands.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// Read-only Python snippet executed on the remote host to fetch top-level
/// Antigravity conversations, sidebar preferences, and `$HOME` in one round-trip.
const LOAD_SCRIPT: &str = r#"python3 -c '
import json, os, pathlib, sqlite3, sys, urllib.parse
home = os.path.expanduser("~")
db = pathlib.Path(home) / ".gemini/antigravity-cli/conversation_summaries.db"
sessions = []
if db.exists():
    uri = "file:" + urllib.parse.quote(str(db), safe="/:") + "?mode=ro"
    conn = sqlite3.connect(uri, uri=True, timeout=0.5)
    try:
        cur = conn.execute(
            "SELECT conversation_id, title, workspace_uris, last_modified_time "
            "FROM conversation_summaries "
            "WHERE COALESCE(parent_conversation_id, \"\") = \"\" "
            "  AND (step_count > 0 OR TRIM(title) != \"\") "
            "ORDER BY last_modified_time DESC"
        )
        for cid, title, uris, mod in cur:
            if cid and cid.strip():
                sessions.append([cid, title or "", uris or "", mod or ""])
    finally:
        conn.close()
prefs = None
xdg = os.environ.get("XDG_CONFIG_HOME")
p = (
    pathlib.Path(xdg) / "sheprd/antigravity-sidebar.json"
    if xdg
    else pathlib.Path(home) / ".config/sheprd/antigravity-sidebar.json"
)
if p.exists():
    try:
        prefs = json.loads(p.read_text("utf-8"))
    except Exception:
        prefs = None
json.dump({"home": home, "sessions": sessions, "prefs": prefs}, sys.stdout, ensure_ascii=False)
'"#;

/// Read-only Python snippet that reads a pre-sanitized FTS5 query from stdin
/// and prints matching conversation IDs as a JSON array.
const FTS_SCRIPT: &str = r#"python3 -c '
import json, os, pathlib, sqlite3, sys, urllib.parse
expr = sys.stdin.read().strip()
if not expr:
    sys.stdout.write("[]")
    raise SystemExit(0)
home = os.path.expanduser("~")
db = pathlib.Path(home) / ".gemini/antigravity-cli/conversation_summaries.db"
hits = []
if db.exists():
    uri = "file:" + urllib.parse.quote(str(db), safe="/:") + "?mode=ro"
    conn = sqlite3.connect(uri, uri=True, timeout=0.5)
    try:
        cur = conn.execute(
            "SELECT DISTINCT conversation_id FROM conversations_fts "
            "WHERE conversations_fts MATCH ? LIMIT 200",
            (expr,),
        )
        hits = [row[0] for row in cur if row and row[0]]
    finally:
        conn.close()
json.dump(hits, sys.stdout, ensure_ascii=False)
'"#;

/// Atomic-write Python snippet that persists `SidebarPrefs` JSON received on
/// stdin into the remote host's `antigravity-sidebar.json`.
const SAVE_PREFS_SCRIPT: &str = r#"python3 -c '
import os, pathlib, sys
body = sys.stdin.read()
home = os.path.expanduser("~")
xdg = os.environ.get("XDG_CONFIG_HOME")
p = (
    pathlib.Path(xdg) / "sheprd/antigravity-sidebar.json"
    if xdg
    else pathlib.Path(home) / ".config/sheprd/antigravity-sidebar.json"
)
p.parent.mkdir(parents=True, exist_ok=True)
tmp = p.with_name(f".{p.name}.{os.getpid()}.tmp")
tmp.write_text(body, encoding="utf-8")
os.replace(tmp, p)
'"#;

/// Parsed result of loading Antigravity data from a remote host.
pub(super) struct RemoteSnapshot {
    pub(super) home: Option<PathBuf>,
    pub(super) sessions: Vec<AntigravitySession>,
    pub(super) prefs: Option<SidebarPrefs>,
}

#[derive(Deserialize)]
struct RawRemoteSnapshot {
    #[serde(default)]
    home: String,
    #[serde(default)]
    sessions: Vec<(String, String, String, String)>,
    #[serde(default)]
    prefs: Option<SidebarPrefs>,
}

fn run_remote(
    target: &ConnectTarget,
    script: &str,
    stdin: &[u8],
    cancelled: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let host = Host::new(target).map_err(|err| err.to_string())?;
    let mut output = Vec::new();
    host.stream(
        script,
        stdin,
        &mut output,
        ScriptLimits {
            output: MAX_OUTPUT,
            idle: IDLE_TIMEOUT,
        },
        cancelled,
    )
    .map_err(|err| err.to_string())?;
    Ok(output)
}

/// Fetches Antigravity sessions, preferences, and `$HOME` from a remote host.
pub(super) fn load_remote_snapshot(
    target: &ConnectTarget,
    cancelled: &AtomicBool,
) -> Result<RemoteSnapshot, String> {
    let output = run_remote(target, LOAD_SCRIPT, &[], cancelled)?;
    parse_remote_snapshot(&output)
}

/// Runs an FTS5 search against the remote host's `conversation_summaries.db`.
pub(super) fn search_remote_fts(
    target: &ConnectTarget,
    query: &str,
    cancelled: &AtomicBool,
) -> Result<HashSet<String>, String> {
    let expr = build_fts_query(query);
    if expr.is_empty() {
        return Ok(HashSet::new());
    }
    let output = run_remote(target, FTS_SCRIPT, expr.as_bytes(), cancelled)?;
    parse_remote_fts_hits(&output)
}

/// Persists `prefs` atomically onto the remote host so workspace organization,
/// renames, pins, and archives stay synchronized across machines.
pub(super) fn save_remote_prefs(
    target: &ConnectTarget,
    prefs: &SidebarPrefs,
) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(prefs).map_err(|err| err.to_string())?;
    let cancelled = AtomicBool::new(false);
    let _ = run_remote(target, SAVE_PREFS_SCRIPT, &body, &cancelled)?;
    Ok(())
}

/// Parses the JSON payload produced by [`LOAD_SCRIPT`].
pub(super) fn parse_remote_snapshot(bytes: &[u8]) -> Result<RemoteSnapshot, String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err("远程主机未返回会话数据（请确认已安装 python3）".to_owned());
    }
    let raw: RawRemoteSnapshot =
        serde_json::from_slice(bytes).map_err(|err| format!("解析远程会话 JSON 失败: {err}"))?;
    let home = (!raw.home.trim().is_empty()).then(|| PathBuf::from(raw.home.trim()));
    let mut sessions = Vec::with_capacity(raw.sessions.len());
    for (id, title, uris_raw, modified_raw) in raw.sessions {
        if let Some(session) =
            session_from_row_with_home(id, title, &uris_raw, &modified_raw, home.as_deref())
        {
            sessions.push(session);
        }
    }
    sort_sessions(&mut sessions);
    Ok(RemoteSnapshot {
        home,
        sessions,
        prefs: raw.prefs,
    })
}

/// Parses the JSON array of session IDs produced by [`FTS_SCRIPT`].
pub(super) fn parse_remote_fts_hits(bytes: &[u8]) -> Result<HashSet<String>, String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(HashSet::new());
    }
    let ids: Vec<String> =
        serde_json::from_slice(bytes).map_err(|err| format!("解析远程搜索结果失败: {err}"))?;
    Ok(ids.into_iter().collect())
}

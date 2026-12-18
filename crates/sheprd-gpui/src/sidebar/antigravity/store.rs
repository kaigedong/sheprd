//! Read-only SQLite store and local UI preferences for Antigravity CLI (`agy acp`)
//! conversations. Reads `~/.gemini/antigravity-cli/conversation_summaries.db`
//! without modifying Antigravity's own files, keeping pin/archive/rename/view
//! preferences in `~/.config/sheprd/antigravity-sidebar.json`.

use chrono::DateTime;
use gpui::SharedString;
use percent_encoding::percent_decode_str;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

static SAVE_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) const DEFAULT_WORKSPACE_KEY: &str = "__default__";
pub(crate) const DEFAULT_WORKSPACE_NAME: &str = "默认工作区";
pub(crate) const UNTITLED_SESSION: &str = "未命名";
const FTS_LIMIT: i64 = 200;

/// Filter mode for the Antigravity sessions sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SessionFilter {
    #[default]
    All,
    Open,
    Closed,
    Archived,
}

/// One top-level Antigravity conversation indexed in `conversation_summaries.db`.
/// Lowercase search strings and GPUI `SharedString` labels are precomputed once
/// on load to keep per-frame rendering allocation-free.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AntigravitySession {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) title_shared: SharedString,
    pub(crate) row_group: SharedString,
    pub(crate) workspace_key: String,
    pub(crate) workspace_name: String,
    pub(crate) workspace_path: Option<PathBuf>,
    pub(crate) last_modified_unix: Option<i64>,
    pub(crate) id_lower: String,
    pub(crate) title_lower: String,
    pub(crate) workspace_name_lower: String,
}

impl AntigravitySession {
    /// Constructs a session with precomputed lowercase search fields and GPUI keys.
    #[must_use]
    pub(crate) fn new(
        id: String,
        title: String,
        workspace_key: String,
        workspace_name: String,
        workspace_path: Option<PathBuf>,
        last_modified_unix: Option<i64>,
    ) -> Self {
        let trimmed_title = title.trim();
        let title_shared = if trimmed_title.is_empty() {
            SharedString::new_static(UNTITLED_SESSION)
        } else {
            SharedString::from(trimmed_title.to_owned())
        };
        let row_group = SharedString::from(format!("ag-s-{id}"));
        let id_lower = id.to_lowercase();
        let title_lower = trimmed_title.to_lowercase();
        let workspace_name_lower = workspace_name.to_lowercase();
        Self {
            id,
            title,
            title_shared,
            row_group,
            workspace_key,
            workspace_name,
            workspace_path,
            last_modified_unix,
            id_lower,
            title_lower,
            workspace_name_lower,
        }
    }

    /// Zero-allocation `SharedString` display title when not custom-renamed.
    #[must_use]
    pub(crate) fn display_title_shared(&self, prefs: &SidebarPrefs) -> SharedString {
        if let Some(custom) = prefs.renamed.get(&self.id)
            && !custom.trim().is_empty()
        {
            return SharedString::from(custom.trim().to_owned());
        }
        self.title_shared.clone()
    }
}

/// A workspace folder grouping indices into the window's loaded `sessions` slice
/// without cloning session structs on render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceGroupIdx {
    pub(crate) key: String,
    pub(crate) name: SharedString,
    pub(crate) group_name: SharedString,
    pub(crate) path: Option<PathBuf>,
    pub(crate) session_indices: Vec<usize>,
}

/// Optional user override for which workspace folder a session is grouped under
/// in the sidebar (without altering the session's underlying `agy` database).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct WorkspaceOverride {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) path: Option<PathBuf>,
}

/// A workspace folder explicitly added by the user via the folder picker,
/// kept visible in the sidebar even before it has any Antigravity sessions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AddedWorkspace {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    #[serde(default)]
    pub(crate) added_at: i64,
}

/// User preferences persisted locally by Sheprd for the Antigravity sidebar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SidebarPrefs {
    /// Remember when the user picked the Antigravity Sessions sidebar view.
    pub(crate) active_view: bool,
    pub(crate) pinned: BTreeSet<String>,
    pub(crate) archived: BTreeSet<String>,
    pub(crate) renamed: BTreeMap<String, String>,
    pub(crate) workspace_overrides: BTreeMap<String, WorkspaceOverride>,
    pub(crate) added_workspaces: Vec<AddedWorkspace>,
    pub(crate) collapsed_workspaces: BTreeSet<String>,
}

impl SidebarPrefs {
    /// Loads preferences from `path`, defaulting to the Antigravity Sessions view
    /// on first launch (outside automated tests) so the user lands directly in it.
    #[must_use]
    pub(crate) fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Self {
                active_view: !cfg!(test),
                ..Self::default()
            };
        };
        serde_json::from_slice(&bytes).unwrap_or(Self {
            active_view: !cfg!(test),
            ..Self::default()
        })
    }

    /// Saves preferences atomically using a unique temporary file so concurrent
    /// windows never race on the same `.tmp` path.
    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let body = serde_json::to_vec_pretty(self).map_err(|err| err.to_string())?;
        let seq = SAVE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_name = format!(
            ".{}.{}.{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("antigravity-sidebar"),
            std::process::id(),
            seq
        );
        let tmp = path.with_file_name(tmp_name);
        fs::write(&tmp, body).map_err(|err| err.to_string())?;
        if let Err(err) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(err.to_string());
        }
        Ok(())
    }
}

/// Default location of Antigravity CLI's summary SQLite database.
#[must_use]
pub(crate) fn default_db_path() -> Option<PathBuf> {
    home_dir().map(|home| {
        home.join(".gemini")
            .join("antigravity-cli")
            .join("conversation_summaries.db")
    })
}

/// Default location of Sheprd's Antigravity sidebar preferences file.
#[must_use]
pub(crate) fn default_prefs_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(
            PathBuf::from(xdg)
                .join("sheprd")
                .join("antigravity-sidebar.json"),
        );
    }
    home_dir().map(|home| {
        home.join(".config")
            .join("sheprd")
            .join("antigravity-sidebar.json")
    })
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Modification stamp of the summary DB (including its WAL file if present).
#[must_use]
pub(crate) fn db_mtime(path: &Path) -> Option<SystemTime> {
    let base = fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let wal_path = PathBuf::from(format!("{}-wal", path.display()));
    let wal = fs::metadata(&wal_path).ok().and_then(|m| m.modified().ok());
    match (base, wal) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

fn open_read_only(db_path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(db_path, flags).map_err(|err| err.to_string())?;
    let _ = conn.busy_timeout(Duration::from_millis(200));
    Ok(conn)
}

/// Loads all top-level Antigravity conversations ordered newest first.
pub(crate) fn load_sessions(db_path: &Path) -> Result<Vec<AntigravitySession>, String> {
    if !db_path.exists() {
        return Ok(Vec::new());
    }
    let conn = open_read_only(db_path)?;
    let mut stmt = conn
        .prepare(
            "SELECT conversation_id, title, workspace_uris, last_modified_time
             FROM conversation_summaries
             WHERE COALESCE(parent_conversation_id, '') = ''
               AND (step_count > 0 OR TRIM(title) != '')
             ORDER BY last_modified_time DESC",
        )
        .map_err(|err| err.to_string())?;

    let rows = stmt
        .query_map([], |row| {
            let id: String = row.get(0)?;
            let title: String = row.get(1)?;
            let uris_raw: String = row.get(2)?;
            let modified_raw: String = row.get(3)?;
            Ok((id, title, uris_raw, modified_raw))
        })
        .map_err(|err| err.to_string())?;

    let home = home_dir();
    let mut sessions = Vec::new();
    for entry in rows {
        let Ok((id, title, uris_raw, modified_raw)) = entry else {
            continue;
        };
        if let Some(session) =
            session_from_row_with_home(id, title, &uris_raw, &modified_raw, home.as_deref())
        {
            sessions.push(session);
        }
    }
    sort_sessions(&mut sessions);
    Ok(sessions)
}

/// Converts one SQLite row `(id, title, workspace_uris, last_modified_time)`
/// into an [`AntigravitySession`], mapping `home` itself to `默认工作区` so
/// sessions opened in `$HOME` do not collide with a repo folder of the same
/// basename.
#[must_use]
pub(crate) fn session_from_row_with_home(
    id: String,
    title: String,
    uris_raw: &str,
    modified_raw: &str,
    home: Option<&Path>,
) -> Option<AntigravitySession> {
    if id.trim().is_empty() {
        return None;
    }
    let workspace_path = parse_workspace_uri(uris_raw).filter(|p| home != Some(p.as_path()));
    let (workspace_key, workspace_name) = match &workspace_path {
        Some(path) => {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .map_or_else(|| path.to_string_lossy().into_owned(), str::to_owned);
            (path.to_string_lossy().into_owned(), name)
        }
        None => (
            DEFAULT_WORKSPACE_KEY.to_owned(),
            DEFAULT_WORKSPACE_NAME.to_owned(),
        ),
    };
    Some(AntigravitySession::new(
        id,
        title,
        workspace_key,
        workspace_name,
        workspace_path,
        parse_timestamp(modified_raw),
    ))
}

/// Orders sessions newest-first with deterministic ID tie-breaking.
pub(crate) fn sort_sessions(sessions: &mut [AntigravitySession]) {
    sessions.sort_by(|a, b| {
        b.last_modified_unix
            .unwrap_or(0)
            .cmp(&a.last_modified_unix.unwrap_or(0))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Searches `conversations_fts` for session IDs matching `query`.
pub(crate) fn search_fts(db_path: &Path, query: &str) -> Result<HashSet<String>, String> {
    let fts_expr = build_fts_query(query);
    if fts_expr.is_empty() || !db_path.exists() {
        return Ok(HashSet::new());
    }
    let conn = open_read_only(db_path)?;
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT conversation_id
             FROM conversations_fts
             WHERE conversations_fts MATCH ?1
             LIMIT ?2",
        )
        .map_err(|err| err.to_string())?;
    let rows = stmt
        .query_map((&fts_expr, FTS_LIMIT), |row| row.get::<_, String>(0))
        .map_err(|err| err.to_string())?;
    let mut hits = HashSet::new();
    for id in rows.flatten() {
        hits.insert(id);
    }
    Ok(hits)
}

/// Converts user free-text search into a safe FTS5 prefix-AND query.
#[must_use]
pub(crate) fn build_fts_query(raw: &str) -> String {
    raw.split_whitespace()
        .filter_map(|token| {
            let cleaned: String = token
                .chars()
                .filter(|ch| ch.is_alphanumeric() || *ch == '_' || *ch == '-')
                .collect();
            (!cleaned.is_empty()).then(|| format!("\"{cleaned}\"*"))
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Groups and sorts session indices by workspace folder without cloning session structs.
#[must_use]
pub(crate) fn group_session_indices(
    sessions: &[AntigravitySession],
    prefs: &SidebarPrefs,
    open_ids: &HashSet<&str>,
    filter: SessionFilter,
    query: &str,
    fts_hits: Option<&HashSet<String>>,
) -> Vec<WorkspaceGroupIdx> {
    let q = query.trim().to_lowercase();
    let mut buckets: HashMap<String, WorkspaceGroupIdx> = HashMap::new();

    for (idx, session) in sessions.iter().enumerate() {
        let is_archived = prefs.archived.contains(&session.id);
        let is_open = open_ids.contains(session.id.as_str());

        let passes_filter = match filter {
            SessionFilter::Archived => is_archived,
            SessionFilter::All => !is_archived,
            SessionFilter::Open => !is_archived && is_open,
            SessionFilter::Closed => !is_archived && !is_open,
        };
        if !passes_filter {
            continue;
        }

        let (ws_key, ws_name, ws_path, ws_name_lower) =
            if let Some(ov) = prefs.workspace_overrides.get(&session.id) {
                let key = match &ov.path {
                    Some(path) => path.to_string_lossy().into_owned(),
                    None if ov.name == DEFAULT_WORKSPACE_NAME => DEFAULT_WORKSPACE_KEY.to_owned(),
                    None => format!("custom:{}", ov.name),
                };
                (
                    key,
                    ov.name.as_str(),
                    ov.path.clone(),
                    Some(ov.name.to_lowercase()),
                )
            } else {
                (
                    session.workspace_key.clone(),
                    session.workspace_name.as_str(),
                    session.workspace_path.clone(),
                    None,
                )
            };

        if !q.is_empty() {
            let custom_match = prefs
                .renamed
                .get(&session.id)
                .is_some_and(|custom| custom.to_lowercase().contains(&q));
            let title_match = custom_match || session.title_lower.contains(&q);
            let ws_match = match &ws_name_lower {
                Some(lower) => lower.contains(&q),
                None => session.workspace_name_lower.contains(&q),
            };
            let id_match = session.id_lower.contains(&q);
            let fts_match = fts_hits.is_some_and(|hits| hits.contains(&session.id));
            if !(title_match || ws_match || id_match || fts_match) {
                continue;
            }
        }

        buckets
            .entry(ws_key.clone())
            .or_insert_with(|| WorkspaceGroupIdx {
                group_name: SharedString::from(format!("ag-ws-{ws_key}")),
                key: ws_key,
                name: SharedString::from(ws_name.to_owned()),
                path: ws_path,
                session_indices: Vec::new(),
            })
            .session_indices
            .push(idx);
    }

    if matches!(filter, SessionFilter::All) {
        for ws in &prefs.added_workspaces {
            let ws_key = ws.path.to_string_lossy().into_owned();
            if !q.is_empty()
                && !ws.name.to_lowercase().contains(&q)
                && !ws_key.to_lowercase().contains(&q)
            {
                continue;
            }
            buckets
                .entry(ws_key.clone())
                .or_insert_with(|| WorkspaceGroupIdx {
                    group_name: SharedString::from(format!("ag-ws-{ws_key}")),
                    key: ws_key,
                    name: SharedString::from(ws.name.clone()),
                    path: Some(ws.path.clone()),
                    session_indices: Vec::new(),
                });
        }
    }

    let added_at_by_key: HashMap<String, i64> = prefs
        .added_workspaces
        .iter()
        .map(|ws| (ws.path.to_string_lossy().into_owned(), ws.added_at))
        .collect();

    let mut groups: Vec<WorkspaceGroupIdx> = buckets.into_values().collect();
    for group in &mut groups {
        group.session_indices.sort_by(|&ai, &bi| {
            let a = &sessions[ai];
            let b = &sessions[bi];
            let ap = prefs.pinned.contains(&a.id);
            let bp = prefs.pinned.contains(&b.id);
            bp.cmp(&ap)
                .then_with(|| {
                    b.last_modified_unix
                        .unwrap_or(0)
                        .cmp(&a.last_modified_unix.unwrap_or(0))
                })
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    groups.sort_by(|a, b| {
        let a_default = a.key == DEFAULT_WORKSPACE_KEY;
        let b_default = b.key == DEFAULT_WORKSPACE_KEY;
        a_default.cmp(&b_default).then_with(|| {
            let a_has_open = a
                .session_indices
                .iter()
                .any(|&i| open_ids.contains(sessions[i].id.as_str()));
            let b_has_open = b
                .session_indices
                .iter()
                .any(|&i| open_ids.contains(sessions[i].id.as_str()));
            b_has_open.cmp(&a_has_open).then_with(|| {
                let a_latest = a
                    .session_indices
                    .iter()
                    .filter_map(|&i| sessions[i].last_modified_unix)
                    .max()
                    .or_else(|| added_at_by_key.get(&a.key).copied())
                    .unwrap_or(0);
                let b_latest = b
                    .session_indices
                    .iter()
                    .filter_map(|&i| sessions[i].last_modified_unix)
                    .max()
                    .or_else(|| added_at_by_key.get(&b.key).copied())
                    .unwrap_or(0);
                b_latest.cmp(&a_latest).then_with(|| a.key.cmp(&b.key))
            })
        })
    });

    groups
}

/// Derives `(workspace_key, workspace_name, workspace_path)` from a raw working
/// directory path reported by a live ACP session. Treats `None`, empty strings,
/// and the local home directory as the default workspace.
#[cfg(test)]
#[must_use]
pub(crate) fn workspace_from_cwd(cwd: Option<&str>) -> (String, String, Option<PathBuf>) {
    workspace_from_cwd_with_home(cwd, home_dir().as_deref())
}

/// Like [`workspace_from_cwd`], comparing against an explicit `home` path so
/// remote hosts (e.g. macOS `/Users/...` viewed from Linux) map their home
/// folder cleanly to `默认工作区`.
#[must_use]
pub(crate) fn workspace_from_cwd_with_home(
    cwd: Option<&str>,
    home: Option<&Path>,
) -> (String, String, Option<PathBuf>) {
    let Some(raw) = cwd.map(str::trim).filter(|s| !s.is_empty()) else {
        return (
            DEFAULT_WORKSPACE_KEY.to_owned(),
            DEFAULT_WORKSPACE_NAME.to_owned(),
            None,
        );
    };
    let trimmed = if raw.len() > 1 {
        raw.trim_end_matches(['/', '\\'])
    } else {
        raw
    };
    let path = PathBuf::from(trimmed);
    if home == Some(path.as_path()) {
        return (
            DEFAULT_WORKSPACE_KEY.to_owned(),
            DEFAULT_WORKSPACE_NAME.to_owned(),
            None,
        );
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map_or_else(|| path.to_string_lossy().into_owned(), str::to_owned);
    (path.to_string_lossy().into_owned(), name, Some(path))
}

/// Parses the first `file://` URI from Antigravity's JSON `workspace_uris` column.
#[must_use]
pub(crate) fn parse_workspace_uri(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let uris: Vec<String> = serde_json::from_str(trimmed).ok()?;
    let first = uris.into_iter().find(|uri| !uri.trim().is_empty())?;
    let path_part = first.strip_prefix("file://").unwrap_or(&first);
    let decoded = percent_decode_str(path_part).decode_utf8_lossy();
    let cleaned = decoded.trim_end_matches('/');
    if cleaned.is_empty() {
        None
    } else {
        Some(PathBuf::from(cleaned))
    }
}

/// Parses timestamps stored in `conversation_summaries.last_modified_time`.
#[must_use]
pub(crate) fn parse_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("0001-") {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    // SQLite format often uses a space instead of `T`: `2026-12-16 06:31:44.90381+00:00`
    let normalized = trimmed.replacen(' ', "T", 1);
    DateTime::parse_from_rfc3339(&normalized)
        .ok()
        .map(|dt| dt.timestamp())
}

/// Formats a compact Chinese relative age (`刚刚`, `5分钟`, `2小时`, `6天`).
#[must_use]
pub(crate) fn format_relative_time(unix_secs: Option<i64>, now_unix: i64) -> String {
    let Some(ts) = unix_secs else {
        return String::new();
    };
    let diff = (now_unix - ts).max(0);
    if diff < 60 {
        "刚刚".to_owned()
    } else if diff < 3600 {
        format!("{}分钟", diff / 60)
    } else if diff < 86_400 {
        format!("{}小时", diff / 3600)
    } else if diff < 86_400 * 30 {
        format!("{}天", diff / 86_400)
    } else if diff < 86_400 * 365 {
        format!("{}个月", diff / (86_400 * 30))
    } else {
        format!("{}年", diff / (86_400 * 365))
    }
}

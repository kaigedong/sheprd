//! Project-scoped read-only history. No caller-supplied cwd or session
//! identifier is ever passed directly to a shell.
use super::{ApiError, Shared, context};
use serde::Serialize;
use sheprd_chat_protocol::{Agent, restore};
use sheprd_traces::{Session, Store};
use std::path::{Path, PathBuf};

#[derive(Serialize)]
pub(super) struct Row {
    id: String,
    title: String,
    agent: Agent,
    branch: Option<String>,
    folder: String,
    updated: Option<i64>,
    messages: i64,
    open: Option<String>,
    missing: bool,
}

pub(super) fn running(state: &Shared, session: &str) -> Option<String> {
    state.hub.layout().chats().find_map(|row| {
        state.hub.chat(&row.pane)?.read(|t| {
            (t.session.as_ref().is_some_and(|s| s.id == session)
                || t.thread.as_ref().is_some_and(|t| {
                    t.segments
                        .iter()
                        .any(|s| s.session.as_deref() == Some(session))
                }))
            .then(|| row.pane.clone())
        })
    })
}

fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut roots = vec![dir.to_owned()];
    if let Ok(output) = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["worktree", "list", "--porcelain", "-z"])
        .output()
        && output.status.success()
    {
        for root in String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter_map(|s| s.strip_prefix("worktree "))
            .take(256)
        {
            let path = PathBuf::from(root);
            if path.is_absolute() && !roots.contains(&path) {
                roots.push(path)
            }
        }
    }
    roots
}

fn allowed(session: &Session, host: &str, roots: &[PathBuf]) -> Option<Agent> {
    let agent = session.agent.name().parse().ok()?;
    let cwd = Path::new(session.cwd.as_deref()?);
    (matches!(agent, Agent::Codex | Agent::Claude)
        && session.host_id == host
        && restore::session_id_is_plain(&session.native_id)
        && roots.iter().any(|root| cwd.starts_with(root)))
    .then_some(agent)
}

type Selection = (Vec<Row>, Option<(Session, context::Context)>);

pub(super) fn read(
    state: &Shared,
    dir: &Path,
    selected: Option<&str>,
) -> Result<Selection, ApiError> {
    let failed = || ApiError::Invalid("Session history is unavailable on this computer.");
    let path = sheprd_traces::path().ok_or_else(failed)?;
    let store = Store::open_read_only(&path)
        .map_err(|_| failed())?
        .ok_or_else(failed)?;
    let host = store
        .local_host_id()
        .map_err(|_| failed())?
        .ok_or_else(failed)?;
    let roots = folders(dir);
    let names: Vec<_> = roots.iter().filter_map(|s| s.to_str()).collect();
    let sessions = store
        .sessions_under(&host, &names, sheprd_traces::MAX_LIMIT)
        .map_err(|_| failed())?;
    let mut rows = Vec::new();
    for session in sessions {
        let Some(agent) = allowed(&session, &host, &roots) else {
            continue;
        };
        let Some(cwd) = &session.cwd else { continue };
        if let Some(id) = selected {
            if session.id == id {
                let events = store
                    .events(&session.id, 0, sheprd_traces::MAX_LIMIT)
                    .map_err(|_| failed())?;
                let mut ctx = context::indexed(&events);
                if events.len() == sheprd_traces::MAX_LIMIT {
                    ctx.text.clear();
                    ctx.latest.clear();
                }
                return Ok((rows, Some((session, ctx))));
            }
            continue;
        }
        rows.push(Row {
            open: running(state, &session.native_id),
            id: session.id,
            title: session
                .title
                .unwrap_or_else(|| agent.display_name().into())
                .chars()
                .take(120)
                .collect(),
            agent,
            branch: session.branch,
            folder: Path::new(cwd)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            updated: session.updated_at,
            messages: session.messages,
            missing: !Path::new(cwd).is_dir(),
        });
        if rows.len() == 200 {
            break;
        }
    }
    Ok((rows, None))
}

pub(super) fn verify(dir: &Path, path: &Path, session: &str) -> Result<(), ApiError> {
    let missing =
        || ApiError::Invalid("Original session or folder unavailable. Use a handoff instead.");
    let cwd = path.canonicalize().map_err(|_| missing())?;
    if !cwd.is_dir() || !folders(dir).iter().any(|root| cwd.starts_with(root)) {
        return Err(missing());
    }
    let db = sheprd_traces::path().ok_or_else(missing)?;
    let store = Store::open_read_only(&db)
        .map_err(|_| missing())?
        .ok_or_else(missing)?;
    let host = store
        .local_host_id()
        .map_err(|_| missing())?
        .ok_or_else(missing)?;
    let rows = store
        .sessions_named(&host, session)
        .map_err(|_| missing())?;
    if rows.len() != 1 || rows[0].cwd.as_deref().map(Path::new) != Some(path) {
        return Err(missing());
    }
    Ok(())
}

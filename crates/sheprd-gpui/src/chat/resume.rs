//! Resuming an earlier agent session of a chat's project as a chat, as
//! `/resume` does in an agent's own terminal interface. The sessions come
//! from this computer's traces index (`crate::traces`), queried for the
//! project's folders or the session's id, so an older project's sessions
//! are found however many newer ones other projects have; the project's
//! worktrees are asked of Git, and the index read, off the UI thread.
//! Only agents whose histories the index reads are listed: Claude and
//! Codex today.
//!
//! A session opens in a new chat tab beside the chat it was picked from,
//! running `sheprd-acp --resume` in the session's own folder. A session
//! already open in a chat is never given a second writer: picking it shows
//! that chat instead.

mod window;

pub(crate) use window::{Listed, Picker, Running, traces_pool};

use std::path::{Path, PathBuf};

use sheprd_chat_protocol::{Agent, Transcript, restore};
use sheprd_client::herdr::convert::convertible;
use sheprd_traces::{MAX_LIMIT, Session, StoreReadPool};

/// The built-in slash command that opens the picker.
pub(crate) const COMMAND: &str = "resume";
/// The most sessions the picker lists.
pub(crate) const ROWS: usize = 50;

/// An earlier session a chat can continue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resumable {
    pub(crate) agent: Agent,
    /// The agent's own session id, which `sheprd-acp --resume` takes.
    pub(crate) session: String,
    pub(crate) cwd: String,
    pub(crate) branch: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) messages: i64,
    /// Unix milliseconds.
    pub(crate) updated_at: Option<i64>,
}

/// What a chat starts with to continue a session: `--resume` and the
/// session's folder, which its tab opens in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resume {
    pub(crate) session: String,
    pub(crate) cwd: PathBuf,
}

impl Resume {
    /// The program's arguments, before the agent's name.
    pub(crate) fn args(&self) -> [&str; 2] {
        ["--resume", self.session.as_str()]
    }

    /// Puts [`Self::args`] before the agent's name, the last word of `argv`.
    pub(crate) fn insert_into(&self, argv: &mut Vec<String>) {
        let at = argv.len().saturating_sub(1);
        argv.splice(at..at, self.args().map(str::to_owned));
    }

    /// [`Self::args`] as a typed line words them. The id needs no quoting:
    /// only plain ids are offered.
    pub(crate) fn line_words(&self) -> String {
        format!("--resume {} ", self.session)
    }

    /// Shell-quoted `--resume <id> ` words safe for remote `/bin/sh -c` launches.
    pub(crate) fn remote_words(&self) -> String {
        format!("--resume {} ", sheprd_client::shell_quote(&self.session))
    }
}

/// Whether `text`, a composer's whole draft, asks for the picker.
pub(crate) fn asked(text: &str) -> bool {
    text.trim()
        .strip_prefix('/')
        .is_some_and(|name| name == COMMAND)
}

/// Whether the slash list offers `/resume` for `text`: a lone slash, or
/// one followed by the start of its name.
pub(crate) fn offered(text: &str) -> bool {
    text.strip_prefix('/')
        .is_some_and(|typed| COMMAND.starts_with(typed))
}

/// The sessions of this computer (`local_host`, the index's own host id)
/// that ran in one of `folders`, or anywhere without them, by an agent a
/// chat can continue, newest first as the index keeps them.
pub(crate) fn resumable(
    sessions: &[Session],
    local_host: Option<&str>,
    folders: Option<&[PathBuf]>,
) -> Vec<Resumable> {
    let Some(local_host) = local_host else {
        return Vec::new();
    };
    sessions
        .iter()
        .filter(|session| session.host_id == local_host)
        .filter_map(|session| {
            let agent: Agent = session.agent.name().parse().ok()?;
            let cwd = session.cwd.as_deref()?;
            (convertible(agent)
                && restore::session_id_is_plain(&session.native_id)
                && folders.is_none_or(|folders| within(Path::new(cwd), folders)))
            .then(|| Resumable {
                agent,
                session: session.native_id.clone(),
                cwd: cwd.to_owned(),
                branch: session.branch.clone(),
                title: session.title.clone(),
                messages: session.messages,
                updated_at: session.updated_at,
            })
        })
        .collect()
}

/// Whether `cwd` is one of `folders` or inside one.
fn within(cwd: &Path, folders: &[PathBuf]) -> bool {
    folders.iter().any(|folder| cwd.starts_with(folder))
}

/// The rows the picker shows for `query`: those whose title, branch,
/// agent, folder, or id hold it, ignoring case, at most [`ROWS`].
pub(crate) fn matching<'a>(
    rows: &'a [Resumable],
    query: &'a str,
) -> impl Iterator<Item = &'a Resumable> + 'a {
    let query = query.trim().to_lowercase();
    rows.iter()
        .filter(move |row| {
            query.is_empty()
                || [
                    row.title.as_deref(),
                    row.branch.as_deref(),
                    Some(row.agent.display_name()),
                    Some(row.cwd.as_str()),
                    Some(row.session.as_str()),
                ]
                .into_iter()
                .flatten()
                .any(|field| field.to_lowercase().contains(&query))
        })
        .take(ROWS)
}

/// Which sessions [`lookup`] reads from the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Those of the project the folder is in: its repository's worktrees.
    Project(PathBuf),
    /// Every project's, newest first.
    All,
    /// The one its agent calls this.
    Named(String),
}

/// The sessions of `scope` on this computer that a chat can continue,
/// newest first, read from the index `pool` holds; none before it exists.
/// Blocking: run it off the UI thread.
pub(crate) fn lookup(pool: &StoreReadPool, scope: &Scope) -> Result<Vec<Resumable>, String> {
    let folders = match scope {
        Scope::Project(dir) => Some(project_folders(dir)),
        Scope::All | Scope::Named(_) => None,
    };
    let read = pool
        .with_read_only(|store| {
            let host = store.local_host_id()?;
            let Some(id) = host.as_deref() else {
                return Ok((host, Vec::new()));
            };
            let sessions = match (scope, &folders) {
                (Scope::Named(name), _) => store.sessions_named(id, name)?,
                (_, Some(folders)) => {
                    let folders: Vec<&str> = folders
                        .iter()
                        .filter_map(|folder| folder.to_str())
                        .collect();
                    store.sessions_under(id, &folders, MAX_LIMIT)?
                }
                (_, None) => store.sessions(None, MAX_LIMIT)?,
            };
            Ok((host, sessions))
        })
        .map_err(|error| error.to_string())?;
    let Some((host, sessions)) = read else {
        return Ok(Vec::new());
    };
    Ok(resumable(&sessions, host.as_deref(), folders.as_deref()))
}

/// Whether `transcript` is a chat running `session`.
pub(crate) fn runs(transcript: &Transcript, session: &str) -> bool {
    transcript
        .session
        .as_ref()
        .is_some_and(|info| info.id == session)
}

/// The folders of the project `dir` is in: every worktree of its Git
/// repository, else `dir` alone. Blocking: run it off the UI thread.
pub(crate) fn project_folders(dir: &Path) -> Vec<PathBuf> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["worktree", "list", "--porcelain", "-z"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    let mut folders = match output {
        Ok(output) if output.status.success() => {
            worktrees(&String::from_utf8_lossy(&output.stdout))
        }
        Ok(_) => Vec::new(),
        Err(error) => {
            tracing::debug!(%error, "Could not list the project's worktrees");
            Vec::new()
        }
    };
    if !within(dir, &folders) {
        folders.push(dir.to_owned());
    }
    folders
}

/// The worktree folders of `git worktree list --porcelain -z`.
fn worktrees(porcelain: &str) -> Vec<PathBuf> {
    porcelain
        .split('\0')
        .filter_map(|field| field.strip_prefix("worktree "))
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
mod tests;

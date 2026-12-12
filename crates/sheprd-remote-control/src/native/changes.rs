//! `GET /api/v2/workspaces/{workspace}/changes` and its neighbours: a
//! workspace's changed files, one file's diff, and its pull request's checks,
//! all read-only; its Git writes are in [`write`]. Sheprd works them out while it is open and lists the
//! workspace (`control::changes`); otherwise this daemon asks Git itself
//! ([`local`]), so a Herdr 2 workspace, or one on a host, still answers.

pub(crate) mod checkpoints;
mod error;
pub(crate) mod github;
pub(crate) mod local;
mod mailbox;
pub(crate) mod write;

pub(crate) use error::Error;
pub(crate) use mailbox::Mailbox;

use crate::hub::{Keeper, TabRef};
use crate::{
    control::{
        changes::{Answer, CheckLog, Checks, Failure, FileDiff, FileList, MAX_PATH, Scope, Wanted},
        layout,
    },
    web::{ApiError, Device, Shared},
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use std::time::{Duration, Instant};

/// How long a phone's question waits for Sheprd: a large repository's
/// listing takes a while, and the phone allows a little longer.
const ANSWER_WAIT: Duration = Duration::from_secs(25);

#[derive(Deserialize)]
pub(crate) struct FilesQuery {
    #[serde(default)]
    scope: Scope,
}

#[derive(Deserialize)]
pub(crate) struct DiffQuery {
    #[serde(default)]
    scope: Scope,
    path: String,
}

/// Answers `wanted` about `workspace`: Sheprd's answer while it is open
/// and lists the workspace, else Git's. A workspace this daemon does not
/// list is refused here, so only ones the phone could see are read.
pub(crate) async fn ask(
    state: &Shared,
    workspace: String,
    wanted: Wanted,
) -> Result<Answer, ApiError> {
    let (boot, cwd, branch) = {
        let layout = state.hub.layout();
        let listed = layout.workspace(&workspace).ok_or(ApiError::NotFound)?;
        (
            layout.boot.clone(),
            listed.cwd.clone(),
            listed.branch.clone(),
        )
    };
    if state.changes.open()
        && !(state.github.enabled() && matches!(wanted, Wanted::Checks | Wanted::CheckLog { .. }))
    {
        match ask_sheprd(state, boot.clone(), workspace.clone(), wanted.clone()).await {
            // Closed meanwhile, or a workspace it does not keep.
            Err(Error::NoDesktop | Error::Failed(Failure::Gone)) => {}
            // It quit while the question waited.
            Err(Error::TimedOut) if !state.changes.open() => {}
            answered => return answered.map_err(ApiError::from),
        }
    }
    if cwd.is_empty() {
        return Err(Error::Failed(Failure::NoRepository).into());
    }
    if matches!(wanted, Wanted::Checks | Wanted::CheckLog { .. }) {
        let worker = state.clone();
        let folder = cwd.clone();
        let answer = tokio::task::spawn_blocking(move || worker.github.answer(&folder, &wanted))
            .await
            .map_err(|_| Error::Failed(Failure::Unreadable))?;
        let current = state.hub.layout();
        if current.boot != boot
            || current
                .workspace(&workspace)
                .is_none_or(|now| now.cwd != cwd || now.branch != branch)
        {
            return Err(Error::Failed(Failure::Gone).into());
        }
        return answer.map_err(|failure| Error::Failed(failure).into());
    }
    let answer =
        tokio::task::spawn_blocking(move || local::answer(std::path::Path::new(&cwd), &wanted))
            .await
            .map_err(|_| Error::Failed(Failure::Unreadable))?;
    match answer {
        Answer::Failed(failure) => Err(Error::Failed(failure).into()),
        answer => Ok(answer),
    }
}

/// Puts `wanted` to Sheprd and waits for its answer.
async fn ask_sheprd(
    state: &Shared,
    boot: String,
    workspace: String,
    wanted: Wanted,
) -> Result<Answer, Error> {
    let mut pending = state.changes.ask(boot, workspace, wanted, Instant::now())?;
    match tokio::time::timeout(ANSWER_WAIT, pending.answer()).await {
        Ok(Some(Answer::Failed(failure))) => Err(Error::Failed(failure)),
        Ok(Some(answer)) => Ok(answer),
        Ok(None) | Err(_) => Err(Error::TimedOut),
    }
}

/// How long a phone's change to a Herdr 2 tab waits for Sheprd, which
/// makes it at once.
pub(crate) const LAYOUT_WAIT: Duration = Duration::from_secs(10);
/// A workspace close may have to end many terminals before the desktop
/// answers the phone.
const WORKSPACE_CLOSE_WAIT: Duration = Duration::from_secs(30);
/// Removing a linked checkout can take a while on a large repository.
const WORKTREE_REMOVE_WAIT: Duration = Duration::from_secs(70);

fn layout_wait(op: &layout::Op) -> Duration {
    match op {
        layout::Op::CloseWorkspace { .. } => WORKSPACE_CLOSE_WAIT,
        layout::Op::RemoveWorktree { .. } => WORKTREE_REMOVE_WAIT,
        _ => LAYOUT_WAIT,
    }
}

/// Asks Sheprd to make `op` at the pane of `terminal` in its kept Herdr 2
/// tab `tab`, and waits until it has. A tab of the core's shared document
/// that Sheprd holds no saved tab for is changed in the document instead,
/// which Sheprd then reads.
pub(crate) async fn change_layout(
    state: &Shared,
    tab: TabRef,
    terminal: String,
    op: layout::Op,
) -> Result<Option<String>, ApiError> {
    let Some(desktop_tab) = state.hub.desktop_tab(&tab, &terminal) else {
        return Ok(state.hub.arrange_doc(tab, terminal, op).await?);
    };
    let wait = layout_wait(&op);
    let mut pending = state
        .changes
        .ask_layout(desktop_tab, terminal.clone(), op.clone(), Instant::now())
        .map_err(ApiError::from)?;
    let answer = async {
        loop {
            tokio::select! {
                answer = pending.answer() => return Ok(answer),
                () = tokio::time::sleep(Duration::from_millis(100)) => {
                    if state.hub.desktop_layout_owner().await? == Some(false) {
                        if pending.withdraw_layout() {
                            let keeper = Keeper::Saved { tab, terminal };
                            let created = state.hub.arrange(keeper, op).await?;
                            return Ok(Some(created.map_or(layout::Answer::Done, layout::Answer::Split)));
                        }
                        // Taken by a desktop that exited: the operation may
                        // already be on disk. Do not toggle or split twice.
                        return Err(ApiError::from(Error::TimedOut));
                    }
                }
            }
        }
    };
    match tokio::time::timeout(wait, answer).await {
        Ok(Err(error)) => Err(error),
        Ok(Ok(Some(layout::Answer::Done))) => Ok(None),
        Ok(Ok(Some(layout::Answer::Split(created)))) if created.len() <= layout::MAX_TERMINAL => {
            Ok(Some(created))
        }
        Ok(Ok(Some(layout::Answer::Split(_)))) => Err(mismatch()),
        Ok(Ok(Some(layout::Answer::Failed(failure)))) => Err(Error::Layout(failure).into()),
        Ok(Ok(None)) | Err(_) => Err(Error::TimedOut.into()),
    }
}

/// Makes `op` where `keeper` says: Sheprd's saved tab is Sheprd's to
/// change while it is open, and this daemon's otherwise.
pub(crate) async fn arrange(
    state: &Shared,
    keeper: Keeper,
    op: layout::Op,
) -> Result<Option<String>, ApiError> {
    // The saved-tabs lock, not a recent heartbeat, is the authority. A
    // desktop that just quit can still look open for twelve seconds.
    match state.hub.arrange(keeper.clone(), op.clone()).await {
        Ok(answer) => Ok(answer),
        Err(error) if error.desktop_owns_layout() => match keeper {
            Keeper::Saved { tab, terminal } => change_layout(state, tab, terminal, op).await,
            Keeper::Own(_) => Err(error.into()),
        },
        Err(error) => Err(error.into()),
    }
}

/// An answer that does not fit its question: never one from this Sheprd.
fn mismatch() -> ApiError {
    Error::Failed(Failure::Unreadable).into()
}

pub(crate) async fn files(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
    Query(query): Query<FilesQuery>,
) -> Result<Json<FileList>, ApiError> {
    let wanted = Wanted::Files { scope: query.scope };
    match ask(&state, workspace, wanted).await? {
        Answer::Files(list) => Ok(Json(list)),
        _ => Err(mismatch()),
    }
}

pub(crate) async fn diff(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
    Query(query): Query<DiffQuery>,
) -> Result<Json<FileDiff>, ApiError> {
    if query.path.is_empty() || query.path.len() > MAX_PATH {
        return Err(ApiError::Invalid("that is not a changed file"));
    }
    let wanted = Wanted::Diff {
        scope: query.scope,
        path: query.path,
    };
    match ask(&state, workspace, wanted).await? {
        Answer::Diff(diff) => Ok(Json(diff)),
        _ => Err(mismatch()),
    }
}

pub(crate) async fn checks(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
) -> Result<Json<Checks>, ApiError> {
    match ask(&state, workspace, Wanted::Checks).await? {
        Answer::Checks(checks) => Ok(Json(checks)),
        _ => Err(mismatch()),
    }
}

pub(crate) async fn check_log(
    State(state): State<Shared>,
    _device: Device,
    Path((workspace, job)): Path<(String, u64)>,
) -> Result<Json<CheckLog>, ApiError> {
    match ask(&state, workspace, Wanted::CheckLog { job }).await? {
        Answer::CheckLog(log) => Ok(Json(log)),
        _ => Err(mismatch()),
    }
}

#[cfg(test)]
mod tests;

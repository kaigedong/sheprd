//! `POST /api/v2/workspaces/{workspace}/changes/commit` and `/push`: the
//! Git writes a desktop makes on a checkout, made here on the host by the
//! same `sheprd-vcs` code, for a workspace this daemon lists. A phone gets
//! Commit and Push this way, and a desktop that reaches this host without
//! SSH will too (`docs/hosts-without-ssh-plan.md`). Hooks run and a push
//! uses this computer's own Git credentials, as they did over SSH.

use crate::web::{ApiError, Device, Shared};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use sheprd_github::pull_request::Input;
use sheprd_vcs::git::{
    Action, Error as GitError,
    claim::{self, Resolved},
    perform_now,
};

/// The longest commit message a phone may send, as `sheprd-vcs` allows.
pub(crate) const MAX_MESSAGE: usize = 4096;
/// The body limit of the commit route: the message, JSON-escaped.
pub(crate) const MAX_BODY: usize = 6 * MAX_MESSAGE + 64;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    // keep-sorted start
    #[error("the demo runs no Git")]
    Demo,
    #[error("this workspace is not on a branch")]
    NoBranch,
    #[error("this workspace is not in a Git checkout")]
    NoRepository,
    #[error("{0}")]
    Vcs(#[source] sheprd_vcs::Error),
    #[error("the Git change stopped unexpectedly")]
    Worker,
    // keep-sorted end
}

impl Error {
    pub(crate) fn status(&self) -> StatusCode {
        match self {
            Self::Demo | Self::NoBranch | Self::NoRepository => StatusCode::CONFLICT,
            Self::Vcs(sheprd_vcs::Error::Git(GitError::CommitMessage)) => StatusCode::BAD_REQUEST,
            Self::Vcs(sheprd_vcs::Error::Git(GitError::Busy)) => StatusCode::TOO_MANY_REQUESTS,
            // Listed on a branch it has left, or no longer in Git at all.
            Self::Vcs(sheprd_vcs::Error::Git(
                GitError::NotCheckout | GitError::OtherBranch { .. },
            )) => StatusCode::CONFLICT,
            // A hook, a rejected push, or a checkout Git refuses: the
            // person's to sort out, with Git's own words.
            Self::Vcs(
                sheprd_vcs::Error::Git(GitError::NothingToCommit | GitError::Failed { .. })
                | sheprd_vcs::Error::GitHub(_),
            ) => StatusCode::CONFLICT,
            Self::Vcs(_) | Self::Worker => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommitBody {
    message: String,
}

/// What a write did, in the person's terms.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Done {
    pub(crate) message: String,
}

pub(crate) async fn commit(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
    Json(body): Json<CommitBody>,
) -> Result<Json<Done>, ApiError> {
    if body.message.trim().is_empty() || body.message.len() > MAX_MESSAGE {
        return Err(ApiError::Invalid(
            "enter a commit message of at most 4096 bytes",
        ));
    }
    run(&state, &workspace, Action::Commit(body.message)).await
}

pub(crate) async fn push(
    State(state): State<Shared>,
    _device: Device,
    Path(workspace): Path<String>,
) -> Result<Json<Done>, ApiError> {
    run(&state, &workspace, Action::Push).await
}

/// Runs `action` in `workspace`'s checkout: only a workspace this daemon
/// lists, still on the branch it lists, one change per checkout at a time
/// (`sheprd_vcs::git::claim`).
async fn run(state: &Shared, workspace: &str, action: Action) -> Result<Json<Done>, ApiError> {
    let (cwd, branch) = listed(state, workspace)?;
    let done = blocking(move || {
        let checkout = claim::resolve(&cwd, &branch)?;
        let _claim = claim::claim(&checkout)?;
        let input = Input {
            checkout: Some(checkout.toplevel),
            repo_key: None,
            branch,
        };
        perform_now(&input, action, None)
    })
    .await?;
    Ok(Json(Done {
        message: done.message,
    }))
}

/// The folder and branch of `workspace`, when this daemon lists it, it is
/// on a branch, and Git may run here at all.
pub(super) fn listed(state: &Shared, workspace: &str) -> Result<(String, String), ApiError> {
    if state.demo {
        return Err(Error::Demo.into());
    }
    let (cwd, branch) = {
        let layout = state.hub.layout();
        let listed = layout.workspace(workspace).ok_or(ApiError::NotFound)?;
        (listed.cwd.clone(), listed.branch.clone())
    };
    if cwd.is_empty() || !std::path::Path::new(&cwd).is_absolute() {
        return Err(Error::NoRepository.into());
    }
    let branch = branch
        .filter(|branch| !branch.is_empty())
        .ok_or(Error::NoBranch)?;
    Ok((cwd, branch))
}

/// Resolves `workspace`'s checkout, as [`listed`] and `claim::resolve`
/// check it: the folder is in Git and still on the listed branch.
pub(super) async fn resolved(state: &Shared, workspace: &str) -> Result<Resolved, ApiError> {
    let (cwd, branch) = listed(state, workspace)?;
    blocking(move || claim::resolve(&cwd, &branch)).await
}

/// Runs blocking Git work off the async runtime.
pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> sheprd_vcs::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::Worker)?
        .map_err(|error| Error::Vcs(error).into())
}

//! Checkpoint operations: list, take, and restore a checkout's agent
//! checkpoints with the same scripts and refs the desktop's checkpoints
//! dialog uses (`sheprd_vcs::checkpoint::direct`). Blocking.

use sheprd_client::ConnectTarget;
use sheprd_client::link::{
    Refusal, RefusalKind,
    ops::{Checkout, Checkpoint, CheckpointListing, CheckpointRestored, CheckpointTaken},
};
use sheprd_vcs::{
    checkpoint::{self, direct},
    git::claim,
};

/// The longest label a checkpoint may be given.
pub(crate) const MAX_LABEL: usize = 200;

pub(crate) fn list(repo_key: &str, branch: &str) -> Result<CheckpointListing, Refusal> {
    let checkout = here(repo_key, branch)?;
    let checkpoints = direct::list(&checkout, direct::here).map_err(refusal)?;
    Ok(CheckpointListing {
        checkpoints: checkpoints.into_iter().map(listed).collect(),
    })
}

pub(crate) fn take(
    resolve: impl FnOnce() -> Result<claim::Resolved, Refusal>,
    label: &str,
) -> Result<CheckpointTaken, Refusal> {
    if label.len() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(Refusal::new(
            RefusalKind::BadRequest,
            "a checkpoint label is one line of at most 200 bytes",
        ));
    }
    let (_claim, checkout) = claimed(resolve()?)?;
    let id = direct::create(&checkout, label, direct::here).map_err(refusal)?;
    Ok(CheckpointTaken { id })
}

pub(crate) fn restore(
    resolve: impl FnOnce() -> Result<claim::Resolved, Refusal>,
    id: &str,
) -> Result<CheckpointRestored, Refusal> {
    if !checkpoint::valid_id(id) {
        return Err(Refusal::new(
            RefusalKind::NotFound,
            "that checkpoint no longer exists",
        ));
    }
    let (_claim, checkout) = claimed(resolve()?)?;
    direct::restore(&checkout, id, direct::here).map_err(refusal)?;
    Ok(CheckpointRestored {})
}

/// Link names a worktree by branch. A phone already has the exact checkout
/// resolved from the listed workspace, so it need not look it up again.
pub(super) fn find(checkout: &Checkout) -> Result<claim::Resolved, Refusal> {
    here(&checkout.repo_key, &checkout.branch)?;
    claim::find(&checkout.repo_key, &checkout.branch).map_err(refusal)
}

fn claimed(resolved: claim::Resolved) -> Result<(claim::Claim, checkpoint::Checkout), Refusal> {
    let claim = claim::claim(&resolved).map_err(refusal)?;
    let checkout = here(&resolved.common_dir, &resolved.branch)?;
    Ok((claim, checkout))
}

fn here(repo_key: &str, branch: &str) -> Result<checkpoint::Checkout, Refusal> {
    let host = checkpoint::host_for(&ConnectTarget::Local, true).ok_or_else(|| {
        Refusal::new(
            RefusalKind::Conflict,
            "local checkpoints require a Linux or macOS host",
        )
    })?;
    checkpoint::Checkout::new(host, repo_key, Some(branch)).ok_or_else(|| {
        Refusal::new(
            RefusalKind::BadRequest,
            "that is not a checkout's repository and branch",
        )
    })
}

fn listed(checkpoint: checkpoint::Checkpoint) -> Checkpoint {
    Checkpoint {
        id: checkpoint.id,
        created: checkpoint.created,
        label: checkpoint.label,
        branch: checkpoint.branch,
        files: checkpoint.diff.files,
        additions: checkpoint.diff.additions,
        deletions: checkpoint.diff.deletions,
    }
}

/// The checkpoint scripts' failure, as a refusal with their own words.
pub(crate) fn refusal(error: sheprd_vcs::Error) -> Refusal {
    use checkpoint::Error;
    let kind = match &error {
        sheprd_vcs::Error::Checkpoint(Error::Missing) => RefusalKind::NotFound,
        sheprd_vcs::Error::Checkpoint(
            Error::Branch | Error::Busy | Error::Checkout | Error::Unborn,
        ) => RefusalKind::Conflict,
        sheprd_vcs::Error::Checkpoint(Error::Claimed)
        | sheprd_vcs::Error::Git(sheprd_vcs::git::Error::Busy) => RefusalKind::Busy,
        sheprd_vcs::Error::Git(
            sheprd_vcs::git::Error::NotCheckout | sheprd_vcs::git::Error::OtherBranch { .. },
        ) => RefusalKind::Conflict,
        _ => RefusalKind::Failed,
    };
    Refusal::new(kind, error.to_string())
}

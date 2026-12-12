//! One Git change at a time in a checkout, whichever process makes it: the
//! host's remote control daemon answering a phone, or its `call` command
//! answering another computer. The claim is a file lock in the checkout's
//! own Git folder, so two folders of one checkout, or two processes, share
//! it, and the system drops it if a process dies holding it. The desktop's
//! own commits and pushes wait for it ([`wait`]). The desktop's restore
//! script takes the lock itself. Remote control holds it around the script.

use super::{Error, git};
use std::{
    fs::{File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Shared deadline for the checkout and branch lookups.
const LOOKUP: Duration = Duration::from_secs(15);
/// How often a waiting claim looks again.
const RETRY: Duration = Duration::from_millis(100);
/// The lock file, beside Git's own in the checkout's Git folder. The
/// checkpoint restore script takes the same one (`checkpoint::script`).
pub const LOCK: &str = "sheprd-write.lock";

/// The checkout a folder is in, as Git resolves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// The checkout's top-level folder.
    pub toplevel: String,
    /// The repository's common Git folder, which names it for checkpoints.
    pub common_dir: String,
    /// This checkout's own Git folder.
    pub git_dir: PathBuf,
    /// The branch it has checked out: the one the caller asked for.
    pub branch: String,
}

/// Held while a Git change runs; dropping it lets the next one in.
#[derive(Debug)]
pub struct Claim {
    file: File,
}

impl Drop for Claim {
    fn drop(&mut self) {
        // Closing alone can leave the lock held by a concurrently forked
        // child until it execs, making the next write appear busy.
        let _ = self.file.unlock();
    }
}

/// Resolves the checkout `folder` is in and checks that it has `branch`
/// checked out now, not only when it was listed. A branch with no commit
/// yet counts: its first commit is a change like any other. Blocking.
pub fn resolve(folder: &str, branch: &str) -> crate::Result<Resolved> {
    let deadline = Instant::now() + LOOKUP;
    let text = git(
        folder,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-common-dir",
            "--absolute-git-dir",
        ],
        "find the checkout",
        deadline,
        &|| false,
    )
    .map_err(|_| Error::NotCheckout)?;
    let mut lines = text.lines();
    let (Some(toplevel), Some(common_dir), Some(git_dir), None) =
        (lines.next(), lines.next(), lines.next(), lines.next())
    else {
        return Err(Error::NotCheckout.into());
    };
    // `symbolic-ref` names the branch even before its first commit, where
    // `rev-parse HEAD` fails; it fails only on a detached `HEAD`.
    let live = git(
        folder,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
        "read the branch",
        deadline,
        &|| false,
    )
    .ok();
    if live.as_deref() != Some(branch) {
        return Err(Error::OtherBranch {
            branch: branch.to_owned(),
        }
        .into());
    }
    Ok(Resolved {
        toplevel: toplevel.to_owned(),
        common_dir: common_dir.to_owned(),
        git_dir: PathBuf::from(git_dir),
        branch: branch.to_owned(),
    })
}

/// Resolves the worktree of the repository whose common Git folder is
/// `common_dir` that has `branch` checked out: how checkpoints name a
/// checkout. Git keeps a branch in at most one worktree. Blocking.
pub fn find(common_dir: &str, branch: &str) -> crate::Result<Resolved> {
    let listing = git(
        common_dir,
        &["worktree", "list", "--porcelain"],
        "list the worktrees",
        Instant::now() + LOOKUP,
        &|| false,
    )
    .map_err(|_| Error::NotCheckout)?;
    let wanted = format!("branch refs/heads/{branch}");
    let mut folder = None;
    for line in listing.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            folder = Some(path);
        } else if line == wanted {
            let folder = folder.ok_or(Error::NotCheckout)?;
            let resolved = resolve(folder, branch)?;
            // The folder Git named belongs to this repository, not one
            // nested inside it.
            if resolved.common_dir.trim_end_matches('/') != common_dir.trim_end_matches('/') {
                return Err(Error::NotCheckout.into());
            }
            return Ok(resolved);
        }
    }
    Err(Error::OtherBranch {
        branch: branch.to_owned(),
    }
    .into())
}

/// Claims `checkout` for one change, or [`Error::Busy`] while another runs.
pub fn claim(checkout: &Resolved) -> crate::Result<Claim> {
    try_claim(&checkout.git_dir)?.ok_or_else(|| Error::Busy.into())
}

/// Claims the checkout `folder` is in, waiting until `deadline` for a
/// change already running there, such as one a phone asked the host's
/// remote control for, to finish: for the desktop's own writes, which
/// would otherwise race it. Blocking.
pub fn wait(folder: &str, deadline: Instant) -> crate::Result<Claim> {
    let git_dir = git(
        folder,
        &["rev-parse", "--absolute-git-dir"],
        "find the checkout",
        deadline.min(Instant::now() + LOOKUP),
        &|| false,
    )
    .map_err(|_| Error::NotCheckout)?;
    let git_dir = PathBuf::from(git_dir);
    loop {
        if let Some(claim) = try_claim(&git_dir)? {
            return Ok(claim);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(Error::Busy.into());
        }
        std::thread::sleep(RETRY.min(deadline - now));
    }
}

/// The claim, or `None` while another change holds it.
fn try_claim(git_dir: &Path) -> crate::Result<Option<Claim>> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(git_dir))
        .map_err(|source| Error::Process {
            operation: "claim the checkout",
            source,
        })?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Claim { file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(source)) => Err(Error::Process {
            operation: "claim the checkout",
            source,
        }
        .into()),
    }
}

fn lock_path(git_dir: &Path) -> PathBuf {
    git_dir.join(LOCK)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)]
mod tests;

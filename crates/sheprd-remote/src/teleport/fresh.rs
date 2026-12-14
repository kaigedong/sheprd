//! A fresh worktree on another host, for smart dispatch: nothing moves but
//! the base commit. The repository is found on the destination (or cloned
//! there, as Teleport does), the base commit is shipped when the destination
//! lacks it, and the destination's own daemon creates the worktree from it.
//! On a destination whose terminals herdr-core runs, Git makes it instead
//! (see [`kept`]).

use crate::teleport::{
    WorktreeCreated,
    error::{Error, Result, Step},
    git,
    host::Host,
    job::{self, HostRepositories, Keeping, Place, Repository, Source},
    snapshot::CreatedPane,
};
use crate::work;
use std::{collections::HashMap, io::Seek, sync::atomic::AtomicBool};

mod kept;

pub use kept::{dispatch_kept_workspace, dispatch_kept_worktree};

/// The repository a dispatched worktree branches from, on its own host.
#[derive(Debug, Clone)]
pub struct Origin {
    pub place: Place,
    /// A workspace of the repository, preferably its main checkout.
    pub workspace_id: String,
    /// The repository's Git common directory on the origin host.
    pub repo_key: String,
    pub repo_label: String,
}

impl Origin {
    fn source(&self) -> Source {
        Source {
            place: self.place.clone(),
            workspace_id: self.workspace_id.clone(),
            keeping: Keeping::Herdr1,
            custom_label: None,
            repo_key: self.repo_key.clone(),
            repo_label: self.repo_label.clone(),
            // A fresh worktree never reclaims a checkout work once left.
            branch: None,
            tab_labels: HashMap::new(),
            core_tabs: Vec::new(),
            terminals: sheprd_backend::TerminalBackend::Herdr,
        }
    }
}

/// The commit `reference` names on the origin, so every destination
/// branches from the same commit however its own refs differ.
pub fn base_commit(origin: &Origin, reference: &str, cancelled: &AtomicBool) -> Result<String> {
    git::resolve_commit(&origin.place.host, &origin.repo_key, reference, cancelled)
}

/// The repository open on a destination with the base commit in it.
#[derive(Debug)]
pub struct Prepared {
    pub repository: Repository,
    work_repository: work::Repository,
    host: Host,
    /// The shipped commit's temporary reference, dropped by [`Prepared::finish`].
    reference: Option<String>,
}

impl Prepared {
    /// The backend-specific repository to pass to `work::create` or `work::start`.
    pub fn work_repository(&self) -> &work::Repository {
        &self.work_repository
    }

    /// Drop the shipped commit's temporary reference. The new branches keep
    /// the commit reachable.
    pub fn finish(&self, cancelled: &AtomicBool) {
        if let Some(reference) = &self.reference {
            git::drop_reference(&self.host, &self.repository.key, reference, cancelled);
        }
    }
}

/// Put the repository on `destination`, opened as a workspace, and make sure
/// it has `commit`.
pub fn prepare(
    origin: &Origin,
    destination: &HostRepositories,
    commit: &str,
    report: &mut impl FnMut(Step),
    cancelled: &AtomicBool,
) -> Result<Prepared> {
    if destination.lands_in == sheprd_session::Keeper::App {
        return kept::prepare(origin, destination, commit, report, cancelled);
    }
    report(Step::Discover);
    let source = origin.source();
    let candidate = job::resolve(&source, destination, cancelled)?;
    let repository = job::arrive(&source, &candidate, report, cancelled)?;
    let to = &destination.place.host;
    let mut prepared = Prepared {
        work_repository: work::Repository::Herdr1 {
            workspace_id: repository.workspace_id.clone(),
        },
        repository,
        host: to.clone(),
        reference: None,
    };
    prepared.reference = ship(
        origin,
        to,
        &prepared.repository.key,
        commit,
        report,
        cancelled,
    )?;
    Ok(prepared)
}

/// Ship `commit` from the origin into the repository `key` on `to` when it
/// lacks it. Answers the temporary reference that now holds it there, for
/// the caller to drop once a branch keeps the commit reachable.
fn ship(
    origin: &Origin,
    to: &Host,
    key: &str,
    commit: &str,
    report: &mut impl FnMut(Step),
    cancelled: &AtomicBool,
) -> Result<Option<String>> {
    if git::has_commit(to, key, commit, cancelled)? {
        return Ok(None);
    }
    report(Step::Capture);
    // The branch name only matters for Teleport; tips are what is needed.
    let tips = git::destination_branch(to, key, "HEAD", cancelled)?.tips;
    let reference = job::reference_name();
    let mut bundle = tempfile::tempfile().map_err(Error::LocalFile)?;
    git::bundle_commit(
        &origin.place.host,
        &origin.repo_key,
        commit,
        &reference,
        &tips,
        &mut bundle,
        cancelled,
    )?;
    bundle.rewind().map_err(Error::LocalFile)?;
    report(Step::Transfer);
    let uploaded = git::upload(to, bundle, cancelled)?;
    report(Step::Fetch);
    let fetched = git::fetch(to, key, &uploaded, &reference, cancelled);
    let _ = git::discard_upload(to, &uploaded, cancelled);
    fetched?;
    Ok(Some(reference))
}

/// What the new worktree is called. Either may be left to the daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Naming {
    pub branch: Option<String>,
    pub label: Option<String>,
}

/// Where a dispatched worktree or workspace was created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub endpoint_id: String,
    pub workspace_id: String,
    /// The new worktree's root pane, where its agent starts.
    pub root_pane: Option<CreatedPane>,
    /// A new worktree, for its setup script; a workspace has none.
    pub checkout: Option<NewCheckout>,
}

/// A worktree created on the destination, as its setup script needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCheckout {
    /// The destination repository's Git common directory, which the user's
    /// trust in its script file is kept under.
    pub repo_key: String,
    pub path: String,
    /// The repository's main checkout there, when it could be read.
    pub root: Option<String>,
}

/// Create one worktree on `destination` from `commit`, through `prepared`'s
/// workspace. Without a branch, the daemon names it.
fn create_worktree(
    prepared: &Prepared,
    commit: &str,
    naming: &Naming,
    report: &mut impl FnMut(Step),
    cancelled: &AtomicBool,
) -> Result<WorktreeCreated> {
    report(Step::CreateWorktree);
    Ok(work::create_in_herdr1_reply(
        &prepared.host,
        &prepared.repository.workspace_id,
        naming.branch.as_deref(),
        commit,
        naming.label.as_deref(),
        cancelled,
    )?)
}

/// The whole of a dispatched new worktree: resolve the base on the origin,
/// prepare the destination, and create the worktree there.
pub fn dispatch_worktree(
    origin: &Origin,
    destination: &HostRepositories,
    base: &str,
    naming: &Naming,
    mut report: impl FnMut(Step),
    cancelled: &AtomicBool,
) -> Result<Created> {
    let commit = base_commit(origin, base, cancelled)?;
    let prepared = prepare(origin, destination, &commit, &mut report, cancelled)?;
    let created = create_worktree(&prepared, &commit, naming, &mut report, cancelled);
    prepared.finish(&AtomicBool::new(false));
    let created = created?;
    let key = &prepared.repository.key;
    let root = git::main_checkout(&destination.place.host, key, cancelled).ok();
    Ok(Created {
        endpoint_id: destination.place.endpoint_id.clone(),
        workspace_id: created.workspace.workspace_id,
        root_pane: Some(created.root_pane),
        checkout: Some(NewCheckout {
            repo_key: key.clone(),
            path: created.worktree.path,
            root,
        }),
    })
}

/// Open the repository on `destination` as a new workspace, for a new
/// workspace dispatched there. A repository already open there gets one
/// more workspace on its main checkout.
pub fn dispatch_workspace(
    origin: &Origin,
    destination: &HostRepositories,
    label: Option<&str>,
    mut report: impl FnMut(Step),
    cancelled: &AtomicBool,
) -> Result<Created> {
    report(Step::Discover);
    let source = origin.source();
    let candidate = job::resolve(&source, destination, cancelled)?;
    let workspace_id = job::open_workspace(&source, &candidate, label, &mut report, cancelled)?;
    Ok(Created {
        endpoint_id: destination.place.endpoint_id.clone(),
        workspace_id,
        root_pane: None,
        checkout: None,
    })
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

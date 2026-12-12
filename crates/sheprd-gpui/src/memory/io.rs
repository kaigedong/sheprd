//! Blocking disk, Git, and SQLite work for the Memory section, always run on
//! GPUI's background executor rather than the UI thread.

use super::model::{Draft, RepoMemory};
use sheprd_memory::{Checkout, Entry, Memory};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A local checkout candidate gathered from the window's open workspaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) path: PathBuf,
    pub(crate) focused: bool,
}

/// Snapshot refreshed for one repository after a write.
#[derive(Clone, Debug)]
pub(crate) struct RepoSnapshot {
    pub(crate) common_dir: PathBuf,
    pub(crate) entries: Vec<Entry>,
    pub(crate) total: usize,
    pub(crate) pinned: usize,
    pub(crate) saved_id: Option<i64>,
}

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

/// Resolves each local checkout to its Git common directory, deduplicates
/// worktrees of the same repository (putting the focused workspace's repo
/// first), and reads existing `memory.sqlite3` files without creating new ones.
pub(crate) fn discover_and_load(candidates: &[Candidate]) -> Vec<RepoMemory> {
    let mut repos: Vec<RepoMemory> = Vec::new();
    for candidate in candidates {
        let Ok(checkout) = Checkout::find(&candidate.path) else {
            continue;
        };
        if let Some(existing) = repos
            .iter_mut()
            .find(|repo| repo.common_dir == checkout.common_dir)
        {
            if candidate.focused && !existing.focused {
                existing.focused = true;
                existing.active_branch = checkout.branch();
            }
            continue;
        }
        let Some(db_path) = sheprd_memory::path(&checkout.common_dir) else {
            continue;
        };
        let label = repo_label(&checkout.common_dir, &candidate.path);
        let active_branch = checkout.branch();
        let local_branches = checkout
            .local_branches()
            .unwrap_or_default()
            .into_iter()
            .collect::<HashSet<_>>();
        let (entries, total, pinned, error) = read_store(&db_path);
        repos.push(RepoMemory {
            common_dir: checkout.common_dir,
            db_path,
            label,
            active_branch,
            focused: candidate.focused,
            local_branches,
            entries,
            total,
            pinned,
            error,
        });
    }
    // Keep the focused repository first while preserving discovery order for the rest.
    repos.sort_by_key(|repo| !repo.focused);
    repos
}

/// Reads an existing memory store; missing files are empty rather than created
/// on disk until the user writes a memory.
pub(crate) fn read_store(db_path: &Path) -> (Vec<Entry>, usize, usize, Option<String>) {
    if !db_path.exists() {
        return (Vec::new(), 0, 0, None);
    }
    match Memory::open(db_path) {
        Ok(memory) => {
            let entries = match memory.list_all() {
                Ok(entries) => entries,
                Err(error) => return (Vec::new(), 0, 0, Some(error.to_string())),
            };
            let (total, pinned) = memory.counts().unwrap_or((
                entries.len(),
                entries.iter().filter(|entry| entry.pinned).count(),
            ));
            (entries, total, pinned, None)
        }
        Err(error) => (Vec::new(), 0, 0, Some(error.to_string())),
    }
}

pub(crate) fn create_entry(
    common_dir: PathBuf,
    db_path: &Path,
    draft: &Draft,
) -> Result<RepoSnapshot, sheprd_memory::Error> {
    let mut memory = Memory::open(db_path)?;
    let added = memory.add(&draft.as_new(), now_unix())?;
    let entries = memory.list_all()?;
    let (total, pinned) = memory.counts()?;
    Ok(RepoSnapshot {
        common_dir,
        entries,
        total,
        pinned,
        saved_id: Some(added.id()),
    })
}

pub(crate) fn update_entry(
    common_dir: PathBuf,
    db_path: &Path,
    id: i64,
    draft: &Draft,
) -> Result<RepoSnapshot, sheprd_memory::Error> {
    let mut memory = Memory::open(db_path)?;
    if !memory.update(id, &draft.as_new(), now_unix())? {
        return Err(sheprd_memory::Error::NotFound { id });
    }
    let entries = memory.list_all()?;
    let (total, pinned) = memory.counts()?;
    Ok(RepoSnapshot {
        common_dir,
        entries,
        total,
        pinned,
        saved_id: Some(id),
    })
}

pub(crate) fn set_pin(
    common_dir: PathBuf,
    db_path: &Path,
    id: i64,
    pinned: bool,
) -> Result<RepoSnapshot, sheprd_memory::Error> {
    let mut memory = Memory::open(db_path)?;
    if !memory.pin(id, pinned)? {
        return Err(sheprd_memory::Error::NotFound { id });
    }
    let entries = memory.list_all()?;
    let (total, pinned_count) = memory.counts()?;
    Ok(RepoSnapshot {
        common_dir,
        entries,
        total,
        pinned: pinned_count,
        saved_id: Some(id),
    })
}

pub(crate) fn forget_entries(
    common_dir: PathBuf,
    db_path: &Path,
    ids: &[i64],
) -> Result<RepoSnapshot, sheprd_memory::Error> {
    let mut memory = Memory::open(db_path)?;
    let _ = memory.forget_many(ids)?;
    let entries = memory.list_all()?;
    let (total, pinned) = memory.counts()?;
    Ok(RepoSnapshot {
        common_dir,
        entries,
        total,
        pinned,
        saved_id: None,
    })
}

pub(crate) fn repo_label(common_dir: &Path, checkout_path: &Path) -> String {
    // Normal checkouts have `<repo>/.git`; bare repos have `<repo>.git`.
    let candidate = if common_dir.file_name().and_then(|n| n.to_str()) == Some(".git") {
        common_dir.parent().unwrap_or(checkout_path)
    } else {
        common_dir
    };
    candidate
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.strip_suffix(".git").unwrap_or(name))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| checkout_path.display().to_string())
}

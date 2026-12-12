//! `space` runs: which spaces (Herdr 1 workspaces or Herdr 2 checkouts) a run
//! goes through.

use crate::{agents, drive::Drive, herdr::Workspace, pr_gate::MAX_PASSES, steps::Error};
use sheprd_automation::{SpaceValues, report::ItemRef};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// The spaces a run goes through, the ids/paths asked for that are not open or
/// missing, and those past [`MAX_PASSES`], which it does not go through either.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Spaces {
    pub passes: Vec<SpaceValues>,
    pub missing: Vec<String>,
    pub over_limit: Vec<String>,
}

/// The main repository root enclosing `path` (parent of its git common dir).
pub(crate) fn repo_root_of(path: &Path) -> Option<PathBuf> {
    let common = agents::git_common_dir(path)?;
    if common.file_name().is_some_and(|name| name == ".git") {
        common.parent().map(Path::to_path_buf)
    } else {
        Some(common)
    }
}

/// The spaces `wanted` names, in its order, or, with none named, every open
/// space of `repo` (for a personal script, of the `registered`
/// repositories), at most [`MAX_PASSES`] either way. Works on Herdr 1,
/// Herdr 2 (`herdr-core`) and tmux, whose spaces are the folders their
/// terminals run in.
pub fn passes(
    drive: &Drive,
    repo: Option<&Path>,
    wanted: Option<&[ItemRef]>,
    registered: &[PathBuf],
) -> Result<Spaces, Error> {
    let mut spaces = all(drive, repo, wanted)?;
    if repo.is_none() && wanted.is_none() {
        let chosen = Chosen::of(registered);
        spaces.passes.retain(|space| chosen.holds(space));
    }
    truncate_over_limit(&mut spaces);
    Ok(spaces)
}

/// Every open space of `repo` (for a personal script, of the `registered`
/// repositories), with no [`MAX_PASSES`] limit: what `on_commit` watches. A
/// run it starts still goes through one space.
pub fn open_spaces(
    drive: &Drive,
    repo: Option<&Path>,
    registered: &[PathBuf],
) -> Result<Vec<SpaceValues>, Error> {
    let mut spaces = all(drive, repo, None)?.passes;
    if repo.is_none() {
        let chosen = Chosen::of(registered);
        spaces.retain(|space| chosen.holds(space));
    }
    Ok(spaces)
}

/// The registered repositories, as a space is matched against them.
struct Chosen {
    /// Each registered folder, resolved, with the repository root Git finds
    /// for it.
    checkouts: Vec<(PathBuf, Option<PathBuf>)>,
    /// The main repository root of each: a repository can be registered
    /// through one of its linked worktrees, while a space names the root
    /// its Git common directory belongs to.
    roots: Vec<PathBuf>,
}

impl Chosen {
    fn of(registered: &[PathBuf]) -> Self {
        let checkouts = registered
            .iter()
            .map(|path| {
                let checkout = resolved(path);
                let root = repo_root_of(&checkout).map(|root| resolved(&root));
                (checkout, root)
            })
            .collect();
        let roots = registered.iter().map(|path| worktree_root(path)).collect();
        Self { checkouts, roots }
    }

    /// Whether `space` belongs to a registered repository: its repository
    /// root is one of theirs, or its checkout is a registered folder or
    /// inside one and its root is the one Git finds for that folder. The
    /// second holds where a space's root is not the folder registered, as
    /// with `git init --separate-git-dir`, whose root is the separate Git
    /// directory; an independent repository nested in a registered folder
    /// has its own root, so it stays unchosen.
    fn holds(&self, space: &SpaceValues) -> bool {
        if in_repos(space, &self.roots) {
            return true;
        }
        if space.path.is_empty() || space.repo.is_empty() {
            return false;
        }
        let path = canonical(&space.path);
        let repo = canonical(&space.repo);
        self.checkouts
            .iter()
            .any(|(checkout, root)| path.starts_with(checkout) && root.as_ref() == Some(&repo))
    }
}

#[cfg(all(test, unix))]
fn roots(registered: &[PathBuf]) -> Vec<PathBuf> {
    Chosen::of(registered).roots
}

/// The main repository of `path` when `path` is a genuine linked worktree,
/// else `path` itself. A `.git` file's `gitdir:` pointer is followed only to
/// a `worktrees/NAME` folder of another repository whose own `gitdir` file
/// points back here, as `git worktree add` writes them: a crafted `.git`
/// file in a registered folder cannot make another, unchosen repository's
/// spaces count as chosen.
fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn worktree_root(path: &Path) -> PathBuf {
    let checkout = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    linked_main(&checkout).unwrap_or(checkout)
}

fn linked_main(checkout: &Path) -> Option<PathBuf> {
    let dot_git = checkout.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let pointer = Path::new(text.trim().strip_prefix("gitdir:")?.trim());
    let admin = std::fs::canonicalize(checkout.join(pointer)).ok()?;
    let worktrees = admin.parent()?;
    if worktrees.file_name()? != "worktrees" {
        return None;
    }
    let back = std::fs::read_to_string(admin.join("gitdir")).ok()?;
    let back = std::fs::canonicalize(back.trim()).ok()?;
    if back != std::fs::canonicalize(&dot_git).ok()? {
        return None;
    }
    let common = worktrees.parent()?;
    if common.file_name()? == ".git" {
        common.parent().map(Path::to_path_buf)
    } else {
        Some(common.to_path_buf())
    }
}

/// Whether `space` is a checkout of one of `repos`: personal scripts go
/// through the repositories the person chose, not every open folder.
fn in_repos(space: &SpaceValues, repos: &[PathBuf]) -> bool {
    if space.repo.is_empty() {
        return false;
    }
    let root = Path::new(&space.repo);
    let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    repos.iter().any(|repo| *repo == canonical || repo == root)
}

fn all(drive: &Drive, repo: Option<&Path>, wanted: Option<&[ItemRef]>) -> Result<Spaces, Error> {
    match drive {
        Drive::Herdr(herdr) => {
            herdr.ensure_server()?;
            Ok(choose_refs(herdr.list_workspaces()?, repo, wanted))
        }
        Drive::HerdrCore(core) => match wanted {
            Some(wanted) => Ok(choose_core_refs(wanted)),
            None => {
                let terminals = core.terminals()?;
                let paths = terminals
                    .into_iter()
                    .map(|terminal| terminal.cwd)
                    .filter(|cwd| !cwd.is_empty())
                    .collect::<Vec<_>>();
                Ok(choose_core_open(paths, repo))
            }
        },
        Drive::Tmux(tmux) => match wanted {
            Some(wanted) => Ok(choose_core_refs(wanted)),
            None => {
                let paths = tmux
                    .terminals()?
                    .into_iter()
                    .filter(crate::tmux::live)
                    .filter_map(|terminal| terminal.cwd)
                    .map(|cwd| cwd.to_string_lossy().into_owned())
                    .collect::<Vec<_>>();
                Ok(choose_core_open(paths, repo))
            }
        },
    }
}

#[cfg(test)]
fn choose(open: Vec<Workspace>, repo: Option<&Path>, wanted: Option<&[String]>) -> Spaces {
    let refs = wanted.map(|ids| {
        ids.iter()
            .map(|id| ItemRef::Space {
                id: Some(id.clone()),
                path: None,
                name: None,
            })
            .collect::<Vec<_>>()
    });
    let mut spaces = choose_refs(open, repo, refs.as_deref());
    truncate_over_limit(&mut spaces);
    spaces
}

fn choose_refs(open: Vec<Workspace>, repo: Option<&Path>, wanted: Option<&[ItemRef]>) -> Spaces {
    let mut spaces = Spaces::default();
    match wanted {
        Some(wanted) => {
            for item in wanted {
                let ItemRef::Space { id, path, name } = item else {
                    continue;
                };
                let found = id
                    .as_deref()
                    .and_then(|id| open.iter().find(|workspace| workspace.id == id))
                    .or_else(|| {
                        let target = path.as_deref().map(canonical)?;
                        open.iter().find(|workspace| {
                            workspace
                                .path
                                .as_deref()
                                .is_some_and(|ws_path| canonical(ws_path) == target)
                        })
                    });
                match found {
                    Some(workspace) => {
                        let mut val = values(workspace);
                        if let Some(custom) = name.as_deref().filter(|n| !n.is_empty())
                            && val.name == val.id
                        {
                            val.name = custom.to_owned();
                        }
                        spaces.passes.push(val);
                    }
                    None => {
                        let label = id
                            .as_deref()
                            .or(path.as_deref())
                            .unwrap_or("(unnamed)")
                            .to_owned();
                        spaces.missing.push(label);
                    }
                }
            }
        }
        None => {
            let common = repo.and_then(agents::git_common_dir);
            spaces.passes = open
                .iter()
                .filter(|workspace| match (repo, &common) {
                    (None, _) => true,
                    (Some(_), Some(common)) => workspace
                        .repo_key
                        .as_deref()
                        .map(canonical)
                        .is_some_and(|key| key == *common),
                    (Some(_), None) => false,
                })
                .map(values)
                .collect();
        }
    }
    spaces
}

/// Resolves explicit Herdr 2 space references by their checkout directory.
pub(crate) fn choose_core_refs(wanted: &[ItemRef]) -> Spaces {
    let mut spaces = Spaces::default();
    for item in wanted {
        let ItemRef::Space { id, path, name } = item else {
            continue;
        };
        let dir = path
            .as_deref()
            .map(PathBuf::from)
            .or_else(|| id.as_deref().map(PathBuf::from).filter(|p| p.is_dir()));
        match dir.filter(|dir| dir.is_dir()) {
            Some(dir) => {
                let canon = std::fs::canonicalize(&dir).unwrap_or(dir);
                let path_text = canon.to_string_lossy().into_owned();
                let dir_name = canon
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| path_text.clone());
                let space_id = id
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| path_text.clone());
                let space_name = name.clone().filter(|s| !s.is_empty()).unwrap_or(dir_name);
                let branch = agents::git_branch(&canon).unwrap_or_default();
                let repo = repo_root_of(&canon)
                    .map(|r| r.to_string_lossy().into_owned())
                    .unwrap_or_default();
                spaces.passes.push(SpaceValues {
                    id: space_id,
                    name: space_name,
                    path: path_text,
                    branch,
                    repo,
                    keeper: "herdr-core".to_owned(),
                    ..SpaceValues::default()
                });
            }
            None => {
                let label = id
                    .as_deref()
                    .or(path.as_deref())
                    .unwrap_or("(unnamed)")
                    .to_owned();
                spaces.missing.push(label);
            }
        }
    }
    spaces
}

/// Discovers unique open Herdr 2 checkouts from active terminal cwds.
fn choose_core_open(cwds: Vec<String>, repo: Option<&Path>) -> Spaces {
    let common = repo.and_then(agents::git_common_dir);
    let mut seen = HashSet::new();
    let mut refs = Vec::new();
    for cwd in cwds {
        let dir = canonical(&cwd);
        if !dir.is_dir() || !seen.insert(dir.clone()) {
            continue;
        }
        if let Some(common) = &common {
            if agents::git_common_dir(&dir).as_ref() != Some(common) {
                continue;
            }
        } else if repo.is_some() {
            continue;
        }
        refs.push(ItemRef::Space {
            id: None,
            path: Some(dir.to_string_lossy().into_owned()),
            name: None,
        });
    }
    choose_core_refs(&refs)
}

fn truncate_over_limit(spaces: &mut Spaces) {
    if spaces.passes.len() > MAX_PASSES {
        spaces.over_limit = spaces
            .passes
            .split_off(MAX_PASSES)
            .into_iter()
            .map(|space| space.id)
            .collect();
    }
}

fn canonical(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

fn values(workspace: &Workspace) -> SpaceValues {
    let path = workspace.path.clone().unwrap_or_default();
    let repo = workspace
        .path
        .as_deref()
        .and_then(|p| repo_root_of(Path::new(p)))
        .or_else(|| {
            workspace
                .repo_key
                .as_deref()
                .map(canonical)
                .and_then(|key| {
                    if key.file_name().is_some_and(|n| n == ".git") {
                        key.parent().map(Path::to_path_buf)
                    } else {
                        Some(key)
                    }
                })
        })
        .map(|r| r.to_string_lossy().into_owned())
        .unwrap_or_default();
    SpaceValues {
        id: workspace.id.clone(),
        name: if workspace.label.is_empty() {
            workspace.id.clone()
        } else {
            workspace.label.clone()
        },
        branch: workspace
            .path
            .as_deref()
            .and_then(|path| agents::git_branch(Path::new(path)))
            .unwrap_or_default(),
        path,
        repo,
        keeper: "herdr1".to_owned(),
        ..SpaceValues::default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

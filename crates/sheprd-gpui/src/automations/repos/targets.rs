//! The repositories automations can run on: one per repository, however
//! many worktrees of it are open, so the picker lists `herdr-gpui` once and
//! not each of its agents' checkouts.

use super::super::Machine;
use sheprd_client::protocol::ClientShellWorkspace;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RepoTarget {
    pub(super) machine: Machine,
    pub(super) host_label: String,
    /// The repository's main checkout, where samples are copied.
    pub(super) repo: String,
    /// Linked worktrees of it, whose scripts count as this repository's.
    pub(super) checkouts: Vec<String>,
}

impl RepoTarget {
    /// The repository's folder name, by either separator: the path is the
    /// host's, which may not use this computer's.
    pub(super) fn name(&self) -> &str {
        self.repo
            .rsplit(['/', '\\'])
            .find(|name| !name.is_empty())
            .unwrap_or(&self.repo)
    }

    /// Whether `path` is this repository or one of its worktrees.
    pub(super) fn holds(&self, path: &str) -> bool {
        let path = trim(path);
        path == self.repo || self.checkouts.iter().any(|checkout| checkout == path)
    }
}

/// The checkout a workspace works in, and the main checkout of its
/// repository: the same path unless the workspace is a linked worktree.
pub(super) fn workspace_checkout(workspace: &ClientShellWorkspace) -> Option<(&str, &str)> {
    let cwd = trim(&workspace.new_workspace_cwd);
    if cwd.is_empty() {
        return None;
    }
    let root = workspace
        .worktree
        .as_ref()
        .filter(|tree| tree.is_linked_worktree)
        .and_then(|tree| {
            tree.key
                .strip_suffix("/.git")
                .or_else(|| tree.key.strip_suffix("\\.git"))
        })
        .filter(|root| absolute(root))
        .unwrap_or(cwd);
    Some((cwd, root))
}

/// Collects targets: open checkouts first, so a registered path that is one
/// of their worktrees folds into its repository.
#[derive(Default)]
pub(super) struct Targets {
    list: Vec<RepoTarget>,
}

impl Targets {
    pub(super) fn checkout(&mut self, machine: &Machine, host_label: &str, path: &str, root: &str) {
        let (path, root) = (trim(path), trim(root));
        if root.is_empty() {
            return;
        }
        let index = self.entry(machine, host_label, root);
        if path != root && !self.list[index].checkouts.iter().any(|known| known == path) {
            self.list[index].checkouts.push(path.to_owned());
        }
    }

    /// A repository the host reports, such as a registered one or a script's.
    pub(super) fn repo(&mut self, machine: &Machine, host_label: &str, path: &str) {
        let path = trim(path);
        if path.is_empty()
            || self
                .list
                .iter()
                .any(|target| target.machine == *machine && target.holds(path))
        {
            return;
        }
        self.entry(machine, host_label, path);
    }

    fn entry(&mut self, machine: &Machine, host_label: &str, root: &str) -> usize {
        if let Some(index) = self
            .list
            .iter()
            .position(|target| target.machine == *machine && target.repo == root)
        {
            return index;
        }
        self.list.push(RepoTarget {
            machine: machine.clone(),
            host_label: host_label.to_owned(),
            repo: root.to_owned(),
            checkouts: Vec::new(),
        });
        self.list.len() - 1
    }

    /// The targets by host, then name.
    pub(super) fn finish(mut self) -> Vec<RepoTarget> {
        self.list.sort_by(|a, b| {
            a.host_label
                .cmp(&b.host_label)
                .then_with(|| a.name().to_lowercase().cmp(&b.name().to_lowercase()))
                .then_with(|| a.repo.cmp(&b.repo))
        });
        self.list
    }
}

/// Whether `path` is absolute on any host: a Unix path, a Windows drive
/// path, or a UNC share. A remote host's paths follow its own rules, so this
/// computer's `Path::is_absolute` cannot judge them.
fn absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || path.starts_with("\\\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'))
}

fn trim(path: &str) -> &str {
    let path = path.trim();
    match path.trim_end_matches(['/', '\\']) {
        "" => path,
        trimmed => trimmed,
    }
}

#[cfg(test)]
mod tests;

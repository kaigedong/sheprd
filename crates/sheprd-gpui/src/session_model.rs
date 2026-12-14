//! The app's [`Session`] of each host: Herdr 1's, read from the daemon's
//! snapshot, and herdr-core's, which the window keeps from its tabs and
//! what the core reports. Readers that move onto it work on both backends
//! (`docs/session-model.md`).

use sheprd_client::protocol::{ClientShellSnapshot, ClientShellWorkspace};
use sheprd_session::{Agent, Keeper, Session, Tab, Workspace, Worktree};
use std::{borrow::Cow, cell::RefCell, collections::HashMap, sync::Arc};

mod births;
mod order;

pub(crate) use births::Births;
pub(crate) use order::Order;

/// Answers from the owning host, by folder. An override of a daemon report
/// applies only to the exact key the worker found stale.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FolderCheckout {
    pub(crate) replaces: Option<String>,
    pub(crate) tree: Worktree,
}
pub(crate) type FolderCheckouts = Arc<HashMap<String, FolderCheckout>>;

/// The session a Herdr 1 snapshot describes.
pub(crate) fn of_snapshot(snapshot: &ClientShellSnapshot) -> Session {
    of_snapshot_with(snapshot, &HashMap::new())
}

/// [`of_snapshot`], with missing or stale checkout metadata resolved on the host.
pub(crate) fn of_snapshot_with(
    snapshot: &ClientShellSnapshot,
    folders: &HashMap<String, FolderCheckout>,
) -> Session {
    Session {
        agents: snapshot
            .agents
            .iter()
            .map(|agent| Agent {
                focused: agent.focused,
                identity: agent.agent.clone(),
                name: crate::sidebar::agent_name(agent).to_owned(),
                pane: agent.pane_id.clone(),
                status: agent.agent_status,
                tab: agent.tab_id.clone(),
                workspace: agent.workspace_id.clone(),
            })
            .collect(),
        // The daemon marks its focused workspace both ways; either does.
        focused: snapshot.focused_workspace_id.clone().or_else(|| {
            snapshot
                .workspaces
                .iter()
                .find(|workspace| workspace.focused)
                .map(|workspace| workspace.workspace_id.clone())
        }),
        workspaces: snapshot
            .workspaces
            .iter()
            .map(|workspace| of_workspace(snapshot, workspace, folders))
            .collect(),
    }
}

fn of_workspace(
    snapshot: &ClientShellSnapshot,
    workspace: &ClientShellWorkspace,
    folders: &HashMap<String, FolderCheckout>,
) -> Workspace {
    Workspace {
        ahead_behind: workspace.git_ahead_behind,
        branch: workspace.branch.clone(),
        cwd: workspace.new_workspace_cwd.clone(),
        custom_label: workspace.custom_label,
        id: workspace.workspace_id.clone(),
        keeper: Keeper::Herdr1,
        label: workspace.label.clone(),
        status: workspace.agent_status,
        tabs: snapshot
            .tabs
            .iter()
            .filter(|tab| tab.workspace_id == workspace.workspace_id)
            .map(|tab| Tab {
                focused: tab.focused,
                id: tab.tab_id.clone(),
                label: tab.label.clone(),
                status: tab.agent_status,
            })
            .collect(),
        tokens: workspace.tokens.clone(),
        worktree: folders
            .get(&workspace.new_workspace_cwd)
            .filter(|answer| {
                workspace.worktree.as_ref().is_none_or(|tree| {
                    answer.replaces.as_ref() == Some(&tree.key)
                        && answer.tree.linked == tree.is_linked_worktree
                })
            })
            .map(|answer| answer.tree.clone())
            .or_else(|| {
                workspace.worktree.as_ref().map(|worktree| Worktree {
                    key: worktree.key.clone(),
                    label: worktree.label.clone(),
                    linked: worktree.is_linked_worktree,
                })
            }),
    }
}

/// Also check orphan links and a main checkout whose reported path no
/// longer covers its folder. Healthy groups need no extra SSH queries.
pub(crate) fn checkout_folders(
    snapshot: &ClientShellSnapshot,
    remote: bool,
) -> impl Iterator<Item = &str> {
    let parents: std::collections::HashSet<_> = snapshot
        .workspaces
        .iter()
        .filter_map(|w| {
            let tree = w.worktree.as_ref()?;
            (!tree.is_linked_worktree
                && !sheprd_github::checkout::left_checkout(&tree.key, &w.new_workspace_cwd))
            .then_some(&tree.key)
        })
        .collect();
    snapshot
        .workspaces
        .iter()
        .filter(move |workspace| match &workspace.worktree {
            None => true,
            Some(tree) if tree.is_linked_worktree => !parents.contains(&tree.key),
            Some(tree) => {
                sheprd_github::checkout::left_checkout(&tree.key, &workspace.new_workspace_cwd)
            }
        })
        .map(|workspace| workspace.new_workspace_cwd.as_str())
        .filter(move |cwd| {
            if remote {
                cwd.starts_with('/')
            } else {
                std::path::Path::new(cwd).is_absolute()
            }
        })
}

/// A snapshot's session, built once for each snapshot that lands rather
/// than on every read. Keyed by the snapshot itself, so a snapshot swapped
/// in by any path, a test's included, is never read through a stale one.
/// Folder answers count too, so a checkout Git found rebuilds it.
#[derive(Clone, Debug, Default)]
pub(crate) struct SnapshotSession(RefCell<Option<Built>>);

/// What a session was built from, and the session.
type Built = (Arc<ClientShellSnapshot>, FolderCheckouts, Arc<Session>);

impl SnapshotSession {
    pub(crate) fn get(
        &self,
        snapshot: &Arc<ClientShellSnapshot>,
        folders: &FolderCheckouts,
    ) -> Arc<Session> {
        let mut cached = self.0.borrow_mut();
        if let Some((built, answers, session)) = cached.as_ref()
            && Arc::ptr_eq(built, snapshot)
            && Arc::ptr_eq(answers, folders)
        {
            return session.clone();
        }
        let session = Arc::new(of_snapshot_with(snapshot, folders));
        *cached = Some((snapshot.clone(), folders.clone(), session.clone()));
        session
    }
}

/// One host's sessions together: Herdr 1's, and on this computer the one
/// over herdr-core. Readers walk both, or lay them out as one list with
/// [`Sessions::merged`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Sessions {
    /// When the host's linked worktrees were made, to list Herdr 1's and the
    /// core's in that order: known on this computer only.
    pub(crate) births: Births,
    pub(crate) core: Option<Arc<Session>>,
    /// Whether the core behind `core` answers, which a host with no Herdr 1
    /// installed is online by.
    pub(crate) core_answers: bool,
    pub(crate) herdr_1: Option<Arc<Session>>,
    /// The order the user mixed both keepers' rows in, if ever.
    pub(crate) order: Order,
    /// The workspaces whose chats say more than a status does, by id; filled
    /// only as the window shows them (`SheprdWindow::shown_sessions`).
    pub(crate) marks: HashMap<String, crate::sidebar::ChatMark>,
}

impl Sessions {
    /// Herdr 1's session, then herdr-core's.
    pub(crate) fn each(&self) -> impl Iterator<Item = &Session> {
        self.herdr_1.iter().chain(&self.core).map(Arc::as_ref)
    }

    /// The workspace of `session`, kept by `keeper`, that shows as focused
    /// while `kept_front` is the kept workspace in front, if any: Herdr 1's
    /// own focus unless a kept workspace stands in front of it.
    pub(crate) fn front_of<'a>(
        keeper: Keeper,
        session: &'a Session,
        kept_front: Option<&'a str>,
    ) -> Option<&'a str> {
        match keeper {
            Keeper::Herdr1 => kept_front
                .is_none()
                .then_some(session.focused.as_deref())
                .flatten(),
            Keeper::App => kept_front,
        }
    }

    /// Herdr 1's session, then herdr-core's, as one, so the sidebar lays out
    /// a repository's checkouts together whichever backend keeps each: a
    /// worktree kept for Herdr 2 nests under its Herdr 1 checkout, among
    /// Herdr 1's worktrees by when it was made ([`Births`]). Rows the user
    /// placed among the other keeper's list where they were put ([`Order`]). Each
    /// workspace still names its keeper; Herdr 1's focus stands for both,
    /// as [`Self::front_of`] reads it.
    pub(crate) fn merged(&self) -> Cow<'_, Session> {
        match (self.herdr_1.as_deref(), self.core.as_deref()) {
            (Some(herdr_1), Some(core))
                if !core.workspaces.is_empty() || !core.agents.is_empty() =>
            {
                let mut merged = herdr_1.clone();
                let own = std::mem::take(&mut merged.workspaces);
                merged.workspaces = self.order.merge(own, &core.workspaces);
                self.births.interleave(&mut merged.workspaces, &self.order);
                merged.agents.extend(core.agents.iter().cloned());
                Cow::Owned(merged)
            }
            (Some(session), _) | (None, Some(session)) => Cow::Borrowed(session),
            (None, None) => Cow::Owned(Session::default()),
        }
    }

    /// Each session with who keeps its workspaces.
    pub(crate) fn keyed(&self) -> impl Iterator<Item = (Keeper, &Session)> {
        let herdr_1 = self
            .herdr_1
            .as_deref()
            .map(|session| (Keeper::Herdr1, session));
        let core = self.core.as_deref().map(|session| (Keeper::App, session));
        herdr_1.into_iter().chain(core)
    }

    pub(crate) fn agents(&self) -> impl Iterator<Item = &Agent> {
        self.each().flat_map(|session| &session.agents)
    }

    pub(crate) fn workspaces(&self) -> impl Iterator<Item = &Workspace> {
        self.each().flat_map(|session| &session.workspaces)
    }

    pub(crate) fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces().find(|workspace| workspace.id == id)
    }

    /// The mark `workspace`'s row draws. The head of a `folded` group shows
    /// the status of everything under it, so it draws that status's own: its
    /// own failure would hide a question further down.
    pub(crate) fn mark(
        &self,
        workspace: &Workspace,
        folded: bool,
    ) -> Option<crate::sidebar::ChatMark> {
        (!folded)
            .then(|| self.marks.get(&workspace.id).copied())
            .flatten()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.herdr_1.is_none()
            && self
                .core
                .as_ref()
                .is_none_or(|core| core.workspaces.is_empty())
    }
}

/// The herdr-core session with every workspace its agents work in: a Herdr
/// 2 tab opened in a Herdr 1 workspace has its agent here and its checkout
/// in Herdr 1's session, which a reader of agents' checkouts needs too.
/// The same `Arc` when nothing is missing, so a watcher of it sees no change.
pub(crate) fn core_with_checkouts(sessions: &Sessions) -> Option<Arc<Session>> {
    let core = sessions.core.as_ref()?;
    let missing: Vec<&Workspace> = sessions
        .herdr_1
        .iter()
        .flat_map(|herdr_1| &herdr_1.workspaces)
        .filter(|workspace| {
            core.workspace(&workspace.id).is_none()
                && core
                    .agents
                    .iter()
                    .any(|agent| agent.workspace == workspace.id)
        })
        .collect();
    if missing.is_empty() {
        return Some(core.clone());
    }
    let mut session = Session::clone(core);
    session.workspaces.extend(missing.into_iter().cloned());
    Some(Arc::new(session))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

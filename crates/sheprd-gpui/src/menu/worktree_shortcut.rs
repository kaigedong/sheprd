//! Herdr's `open_worktree` and `remove_worktree` shortcuts: each acts on the
//! focused workspace, as in the TUI, by opening the dialog that workspace's
//! menu row would open, confirmation included.

// i18n: migrated
use super::{Page, WorkspaceAction, workspace::WorkspaceTarget};
use crate::{SheprdWindow, i18n::fl};
use gpui::{Context, Point, Window};
use sheprd_client::protocol::ClientShellSnapshot;

/// A worktree shortcut, each opening one dialog of the workspace menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorktreeShortcut {
    /// "Open worktree...", listing the repository's other checkouts.
    Open,
    /// "Delete worktree checkout", asking for confirmation first.
    Remove,
}

/// Why a worktree shortcut found no workspace to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unavailable {
    Disconnected,
    NoWorkspace,
    NotGit,
    /// A linked checkout opens worktrees through its main checkout, which is
    /// not open.
    MainCheckoutClosed,
    /// Herdr removes only linked worktrees, never a repository's main checkout.
    MainCheckout,
}

impl Unavailable {
    pub(super) fn message(self) -> String {
        match self {
            Self::Disconnected => fl!("worktree-popover-change-disconnected"),
            Self::NoWorkspace => fl!("worktree-popover-no-workspace"),
            Self::NotGit => fl!("worktree-popover-not-git"),
            Self::MainCheckoutClosed => fl!("worktree-popover-open-main-closed"),
            Self::MainCheckout => fl!("worktree-popover-main-checkout"),
        }
    }
}

impl WorktreeShortcut {
    fn action(self) -> WorkspaceAction {
        match self {
            Self::Open => WorkspaceAction::OpenWorktree,
            Self::Remove => WorkspaceAction::DeleteWorktree,
        }
    }

    /// The workspace whose menu row this shortcut stands in for. Herdr lists
    /// and opens checkouts only through a repository's main checkout, so a
    /// focused linked checkout opens through it, as a new worktree does.
    pub(super) fn target(self, snapshot: &ClientShellSnapshot) -> Result<String, Unavailable> {
        let focused = snapshot
            .workspaces
            .iter()
            .find(|w| Some(&w.workspace_id) == snapshot.focused_workspace_id.as_ref())
            .ok_or(Unavailable::NoWorkspace)?;
        // The same tests the menu uses to offer each row.
        let target = WorkspaceTarget::new(snapshot, focused);
        if !target.can_create() && !target.can_delete() {
            return Err(Unavailable::NotGit);
        }
        let linked = focused
            .worktree
            .as_ref()
            .filter(|tree| tree.is_linked_worktree);
        let row = match (self, linked) {
            (Self::Open, Some(tree)) => super::workspace::main_checkout(snapshot, tree)
                // A main checkout whose shell wandered off would list the
                // repository it moved to, so the dialog opens through the
                // linked checkout and names the repository's root instead.
                .or_else(|| {
                    snapshot
                        .workspaces
                        .iter()
                        .any(|w| super::workspace::is_main_of(w, tree))
                        .then_some(focused)
                })
                .ok_or(Unavailable::MainCheckoutClosed)?,
            (Self::Open, None) | (Self::Remove, Some(_)) => focused,
            (Self::Remove, None) => return Err(Unavailable::MainCheckout),
        };
        Ok(row.workspace_id.clone())
    }
}

impl SheprdWindow {
    /// Opens the dialog `shortcut` names for the focused workspace, as its
    /// menu row would, so removal still asks for a fresh confirmation. When
    /// there is no such row, a flash says why rather than the shortcut doing
    /// nothing visible.
    pub(crate) fn open_worktree_shortcut(
        &mut self,
        shortcut: WorktreeShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(kept) = self.kept_in_front().map(str::to_owned) {
            self.open_kept_worktree_shortcut(&kept, shortcut, window, cx);
            return;
        }
        let target = match &self.live.snapshot {
            Some(snapshot) if self.live.status.is_connected() => shortcut.target(snapshot),
            _ => Err(Unavailable::Disconnected),
        };
        let id = match target {
            Ok(id) => id,
            Err(reason) => {
                self.show_flash(crate::window::Flash::warning(reason.message()), cx);
                return;
            }
        };
        self.open_workspace_menu(&id, Point::default(), window, cx);
        if self.menu.page == Some(Page::Workspace) {
            self.open_workspace_dialog(shortcut.action(), window, cx);
        }
    }

    /// [`Self::open_worktree_shortcut`] for the kept workspace `id` in
    /// front. Its new worktree dialog lists the repository's other
    /// checkouts, so opening one shows that list.
    fn open_kept_worktree_shortcut(
        &mut self,
        id: &str,
        shortcut: WorktreeShortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let linked = self
            .sessions(self.selected_endpoint)
            .core
            .as_ref()
            .and_then(|core| core.workspace(id))
            .map(|workspace| workspace.worktree.as_ref().map(|tree| tree.linked));
        // Git runs through host scripts, which need `/bin/sh`, as the
        // menu's rows say.
        let scripts = cfg!(any(target_os = "linux", target_os = "macos"));
        // Git runs on this computer, so another host's kept workspaces wait.
        let local = !self.selected_is_remote();
        let linked = linked.flatten().filter(|_| scripts && local);
        let action = match (shortcut, linked) {
            (_, None) => Err(Unavailable::NotGit),
            (WorktreeShortcut::Remove, Some(false)) => Err(Unavailable::MainCheckout),
            (WorktreeShortcut::Open, Some(_)) => Ok(WorkspaceAction::NewWorktree),
            (WorktreeShortcut::Remove, Some(true)) => Ok(WorkspaceAction::DeleteWorktree),
        };
        let action = match action {
            Ok(action) => action,
            Err(reason) => {
                self.show_flash(crate::window::Flash::warning(reason.message()), cx);
                return;
            }
        };
        self.open_workspace_dialog_for(id, action, Point::default(), window, cx);
        if action == WorkspaceAction::NewWorktree {
            self.show_existing_worktrees(window, cx);
        }
    }

    /// Only a checked, focused merge opens the ordinary delete dialog automatically.
    pub(crate) fn ask_merged_removal(
        &mut self,
        candidate: &crate::merged_cleanup::Candidate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_workspace_menu(&candidate.workspace, Point::default(), window, cx);
        if self.menu.page != Some(Page::Workspace) {
            return;
        }
        self.open_workspace_dialog(WorkspaceAction::DeleteWorktree, window, cx);
        if let Some(deletion) = &mut self.menu.deletion {
            // An earlier manual refusal must never arm a suggested deletion.
            deletion.force = false;
            deletion.merged = Some(crate::merged_cleanup::Suggestion::new(candidate));
        }
    }

    /// Recheck on a window tick and on confirmation. A manual dialog or a
    /// removal already underway keeps its usual feedback and controls.
    pub(super) fn dismiss_stale_suggestion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(deletion) = self.menu.deletion.as_ref() else {
            return false;
        };
        let Some(suggestion) = &deletion.merged else {
            return false;
        };
        if self.removal.as_ref().is_some_and(super::Removal::waiting)
            || (deletion.pending.is_some()
                && self
                    .menu
                    .target
                    .as_ref()
                    .is_some_and(|target| target.keeper() == sheprd_session::Keeper::App))
        {
            return false;
        }
        if !deletion.force
            && self.menu_target_current()
            && self
                .check_merged_activity(&suggestion.candidate, cx)
                .is_ok()
            && let Some(suggestion) = self.menu.deletion.as_mut().and_then(|d| d.merged.as_mut())
            && suggestion.still_clean(
                &self.endpoints[self.selected_endpoint].connection.target,
                cx,
            )
        {
            return false;
        }
        self.dismiss_menu(window, cx);
        true
    }
}

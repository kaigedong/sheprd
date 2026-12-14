//! The standalone window owns its form across main-window menu changes.
//! Only lend the dialog fields to the shared Classic handlers for the
//! duration of a synchronous edit, listing event or creation response.

use crate::{
    SheprdWindow,
    dialog_input::DialogInput,
    menu::{MenuState, Page, WorkspaceTarget, WorktreeSource},
};
use std::mem::swap;

#[derive(Default)]
pub(super) struct Draft {
    page: Option<Page>,
    endpoint_target: (u64, u64),
    target: Option<WorkspaceTarget>,
    input: Option<DialogInput>,
    error: Option<String>,
    creation: Option<String>,
    deletion: Option<crate::menu::state::Deletion>,
    worktree: Option<WorktreeSource>,
    dispatch: Option<crate::dispatch::Picker>,
    landing: Option<crate::worktree_landing::Picker>,
}

impl Draft {
    fn swap(&mut self, menu: &mut MenuState) {
        swap(&mut self.page, &mut menu.page);
        swap(&mut self.endpoint_target, &mut menu.endpoint_target);
        swap(&mut self.target, &mut menu.target);
        swap(&mut self.input, &mut menu.input);
        swap(&mut self.error, &mut menu.error);
        swap(&mut self.creation, &mut menu.creation);
        swap(&mut self.deletion, &mut menu.deletion);
        swap(&mut self.worktree, &mut menu.worktree);
        swap(&mut self.dispatch, &mut menu.dispatch);
        swap(&mut self.landing, &mut menu.landing);
    }
}

impl MenuState {
    pub(crate) fn standalone_session(&self) -> Option<gpui::EntityId> {
        self.draft
            .as_ref()?
            .worktree
            .as_ref()
            .map(|source| source.search.entity_id())
    }

    pub(crate) fn close_standalone_worktree(&mut self) {
        self.draft = None;
    }

    pub(super) fn detach_worktree(&mut self) {
        self.page = None;
        let mut draft = Box::<Draft>::default();
        draft.swap(self);
        self.draft = Some(draft);
    }

    pub(crate) fn worktree_source(&self) -> Option<&WorktreeSource> {
        self.draft
            .as_ref()
            .map_or(&self.worktree, |d| &d.worktree)
            .as_ref()
    }

    pub(super) fn worktree_target(&self) -> Option<&WorkspaceTarget> {
        self.draft
            .as_ref()
            .map_or(&self.target, |d| &d.target)
            .as_ref()
    }

    pub(super) fn worktree_input(&self) -> Option<&DialogInput> {
        self.draft
            .as_ref()
            .map_or(&self.input, |d| &d.input)
            .as_ref()
    }

    pub(super) fn worktree_error(&self) -> Option<&str> {
        self.draft
            .as_ref()
            .map_or(&self.error, |d| &d.error)
            .as_deref()
    }

    pub(crate) fn worktree_hosts(&self) -> Option<&crate::dispatch::Picker> {
        self.draft
            .as_ref()
            .map_or(&self.dispatch, |d| &d.dispatch)
            .as_ref()
    }

    pub(super) fn worktree_agent(&self) -> Option<&crate::worktree_landing::Picker> {
        self.draft
            .as_ref()
            .map_or(&self.landing, |d| &d.landing)
            .as_ref()
    }

    pub(super) fn worktree_request(&self) -> Option<&str> {
        self.draft
            .as_ref()
            .map_or(&self.creation, |d| &d.creation)
            .as_deref()
    }
}

impl SheprdWindow {
    pub(super) fn raise_worktree(&mut self) {
        self.with_worktree(|this| {
            if let Some(source) = &mut this.menu.worktree {
                source.raise = source.raise.wrapping_add(1);
            }
        });
    }

    pub(crate) fn with_worktree<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        let Some(mut draft) = self.menu.draft.take() else {
            return run(self);
        };
        draft.swap(&mut self.menu);
        let result = run(self);
        draft.swap(&mut self.menu);
        if draft.worktree.is_some() {
            self.menu.draft = Some(draft);
        }
        result
    }
}

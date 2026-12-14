//! The new worktree dialog's first prompt: what the chosen agent is asked
//! once the checkout exists, so a task starts with the worktree. Left
//! empty, the checkout opens as before. Enter creates, Shift-Enter starts a
//! new line, and a composition owns both until it commits.

use super::{Page, WorkspaceAction, worktree_backend::Backend};
use crate::{
    SheprdWindow, dispatch::Destination, i18n::fl, multiline_input::MultilineInput,
    worktree_landing::Landing,
};
use gpui::{App, AppContext as _, Context, Entity, EntityInputHandler as _, KeyDownEvent, Window};

impl SheprdWindow {
    /// A new, empty prompt field in the dialog's look.
    pub(super) fn new_worktree_prompt(&self, cx: &mut Context<Self>) -> Entity<MultilineInput> {
        let (font, theme) = (self.config.ui.clone(), self.theme.clone());
        cx.new(|cx| {
            let mut input = MultilineInput::new(cx);
            input.set_placeholder_with(|| fl!("worktree-prompt-placeholder"), cx);
            input.set_appearance(font, theme, cx);
            input
        })
    }

    /// Whether the prompt field has focus, so typing, Enter and Escape aside,
    /// stays in it.
    pub(crate) fn worktree_prompt_focused(&self, window: &Window, cx: &App) -> bool {
        self.menu.page == Some(Page::Dialog(WorkspaceAction::NewWorktree))
            && self
                .menu
                .worktree
                .as_ref()
                .is_some_and(|source| source.prompt.read(cx).focus.is_focused(window))
    }

    /// Why the dialog would not send a prompt now, or `None` when it would.
    pub(super) fn worktree_prompt_unasked(&self) -> Option<String> {
        if matches!(self.worktree_destination(), Some(Destination::Sandbox(_))) {
            return Some(fl!("worktree-prompt-elsewhere"));
        }
        if !matches!(self.worktree_backend(), Backend::HERDR | Backend::CORE) {
            return Some(fl!("worktree-prompt-backend"));
        }
        match self.menu.worktree_agent().map(|picker| picker.chosen) {
            None => Some(fl!("worktree-prompt-no-agent")),
            Some(Landing::Terminal) => Some(fl!("worktree-prompt-shell")),
            Some(Landing::Agent(_) | Landing::Chat(_)) => None,
        }
    }

    /// The trimmed prompt the dialog sends with the new checkout, if any.
    pub(crate) fn worktree_prompt(&self, cx: &App) -> Option<String> {
        if self.worktree_prompt_unasked().is_some() {
            return None;
        }
        let source = self.menu.worktree_source()?;
        let text = source.prompt.read(cx).text().trim();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Whether a prompt is typed, sent or not.
    pub(super) fn worktree_prompt_typed(&self, cx: &App) -> bool {
        self.menu
            .worktree
            .as_ref()
            .is_some_and(|source| !source.prompt.read(cx).text().trim().is_empty())
    }

    /// Keys reaching the dialog from the focused prompt field. Reports
    /// whether the dialog must leave the key alone: only Escape goes on.
    pub(super) fn worktree_prompt_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(prompt) = self
            .menu
            .worktree
            .as_ref()
            .map(|source| source.prompt.clone())
        else {
            return false;
        };
        if prompt.read(cx).is_composing() {
            return true;
        }
        let modifiers = event.keystroke.modifiers;
        let shift_only =
            modifiers.shift && !modifiers.control && !modifiers.alt && !modifiers.platform;
        let plain = !modifiers.modified();
        match event.keystroke.key.as_str() {
            "enter" if shift_only => {
                prompt.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "\n", window, cx);
                });
                cx.stop_propagation();
                window.prevent_default();
                true
            }
            "enter" => {
                cx.stop_propagation();
                window.prevent_default();
                // A key held across the dialog's opening cannot create.
                if plain && !event.is_held {
                    self.submit_workspace_dialog(window, cx);
                }
                true
            }
            "escape" => false,
            _ => true,
        }
    }
}

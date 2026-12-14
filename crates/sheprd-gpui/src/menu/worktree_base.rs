//! The new worktree form's base: the commit the new branch starts from.
//! `HEAD` comes first and is chosen by default, then every local branch by
//! name, each with its commit's short hash. A creation from the form sends
//! the full hash shown, so the checkout starts there even if the branch moves
//! or is deleted before Git runs. Nothing is fetched.

use super::{Page, WorkspaceAction};
use crate::{
    SheprdWindow,
    direction::Logical,
    dropdown::{self, Choice, Dropdown, Key},
    i18n::{Localize, fl},
    repo_items::{self, Bases, Commit, Tip},
};
use gpui::{prelude::*, *};

/// The dropdown's id, which is also its debug selector.
const ID: &str = "worktree-base";

/// The form's base dropdown and the listing behind it.
pub(crate) struct BasePicker {
    bases: Option<Bases>,
    /// Why the branches could not be listed, shown under the dropdown.
    unavailable: Option<String>,
    /// The branch chosen with the commit it showed; `None` is `HEAD`.
    chosen: Option<Tip>,
    /// The branch a linked checkout, created through its main checkout,
    /// starts from: its `HEAD` is that branch, not the main checkout's.
    linked: Option<String>,
    /// A branch a command asked for, chosen once the listing arrives.
    wanted: Option<String>,
    /// The open list; its rows are `HEAD`, then the branches.
    list: Option<Dropdown>,
    /// The closed button's, so Tab reaches it.
    focus: FocusHandle,
    /// Dropping the dialog drops the listing, so a late answer has nowhere
    /// to land.
    task: Option<Task<()>>,
}

impl BasePicker {
    pub(super) fn new(linked: Option<String>, cx: &mut App) -> Self {
        Self {
            bases: None,
            unavailable: None,
            chosen: None,
            linked,
            wanted: None,
            list: None,
            focus: cx.focus_handle(),
            task: None,
        }
    }

    pub(super) fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// The branch `HEAD` names, if any, and its commit, once listed.
    fn head(&self) -> (Option<&str>, Option<&Commit>) {
        let bases = self.bases.as_ref();
        match self.linked.as_deref() {
            Some(branch) => (
                Some(branch),
                bases
                    .and_then(|bases| bases.branches.iter().find(|tip| tip.name == branch))
                    .map(|tip| &tip.commit),
            ),
            None => (
                bases.and_then(|bases| bases.head_branch.as_deref()),
                bases.and_then(|bases| bases.head.as_ref()),
            ),
        }
    }

    /// The commit a creation from the form starts at.
    pub(crate) fn commit(&self) -> Option<&Commit> {
        match &self.chosen {
            Some(tip) => Some(&tip.commit),
            None => self.head().1,
        }
    }

    fn head_label(&self) -> String {
        match self.head().0 {
            Some(branch) => fl!("worktree-base-head", branch = branch),
            None => "HEAD".to_owned(), // i18n: data
        }
    }

    /// The chosen row's name.
    pub(crate) fn label(&self) -> String {
        self.chosen
            .as_ref()
            .map_or_else(|| self.head_label(), |tip| tip.name.clone())
    }

    fn branches(&self) -> &[Tip] {
        self.bases
            .as_ref()
            .map_or(&[], |bases| bases.branches.as_slice())
    }

    /// The list's rows: `HEAD`, then every branch, each with its short hash.
    fn choices(&self) -> Vec<Choice> {
        let row = |label: String, commit: Option<&Commit>| Choice {
            label: label.into(),
            detail: commit.map(|commit| commit.short().to_owned().into()),
        };
        std::iter::once(row(self.head_label(), self.head().1))
            .chain(
                self.branches()
                    .iter()
                    .map(|tip| row(tip.name.clone(), Some(&tip.commit))),
            )
            .collect()
    }

    fn chosen_row(&self) -> usize {
        self.chosen
            .as_ref()
            .and_then(|chosen| {
                self.branches()
                    .iter()
                    .position(|tip| tip.name == chosen.name)
            })
            .map_or(0, |index| index + 1)
    }

    /// The list's rows as a layout of mods draws them, each name and short
    /// commit, and the chosen one's index.
    pub(crate) fn rows(&self) -> (Vec<(String, Option<String>)>, usize) {
        let rows = self
            .choices()
            .into_iter()
            .map(|choice| {
                (
                    choice.label.to_string(),
                    choice.detail.map(|detail| detail.to_string()),
                )
            })
            .collect();
        (rows, self.chosen_row())
    }

    /// Whether the list is open.
    pub(crate) fn listing(&self) -> bool {
        self.list.is_some()
    }

    /// Whether `branch` is a local branch already, which Git checks out as it
    /// is, without a base.
    pub(crate) fn exists(&self, branch: &str) -> bool {
        self.branches().iter().any(|tip| tip.name == branch)
    }

    /// Ask for `branch`, or `HEAD`, to be chosen once the listing has it.
    /// Returns it at once when it cannot be: the listing has it not, or no
    /// listing can come, which leaves `HEAD` chosen, to be reported.
    pub(crate) fn want(&mut self, branch: String) -> Option<String> {
        self.wanted = Some(branch);
        if self.bases.is_some() {
            return self.apply_wanted();
        }
        if self.unavailable.is_some() {
            return self.wanted.take();
        }
        None
    }

    /// Whether a branch a command asked for still waits on the listing.
    /// Creating meanwhile would start from `HEAD` instead, so it waits too.
    pub(crate) fn pending(&self) -> bool {
        self.wanted.is_some()
    }

    /// Choose the branch a command asked for. A name the listing lacks keeps
    /// `HEAD` and is returned, to be reported.
    fn apply_wanted(&mut self) -> Option<String> {
        let wanted = self.wanted.take()?;
        if wanted == "HEAD" {
            self.chosen = None;
            return None;
        }
        match self.branches().iter().find(|tip| tip.name == wanted) {
            Some(tip) => {
                self.chosen = Some(tip.clone());
                None
            }
            None => Some(wanted),
        }
    }

    /// Take a fresh listing. A chosen branch shows, and creates from, its
    /// new commit; one that is gone keeps the commit it showed. A failed
    /// reread keeps the listing already shown. Returns a branch a command
    /// asked for that the listing lacks.
    pub(crate) fn listed(&mut self, result: crate::Result<Bases>) -> Option<String> {
        match result {
            Ok(bases) => {
                if let Some(chosen) = &mut self.chosen
                    && let Some(tip) = bases.branches.iter().find(|tip| tip.name == chosen.name)
                {
                    chosen.commit = tip.commit.clone();
                }
                self.bases = Some(bases);
                self.unavailable = None;
                self.apply_wanted()
            }
            Err(error) => {
                tracing::warn!(%error, "Could not list the bases for a new worktree");
                if self.bases.is_none() {
                    self.unavailable = Some(error.localize());
                    // No listing can choose a requested branch now.
                    return self.wanted.take();
                }
                None
            }
        }
    }

    /// Show the latest listing in the open list, keeping its selection on
    /// the same name where it still is.
    fn refresh_list(&mut self, cx: &App) {
        let choices = self.choices();
        let chosen = self.chosen_row();
        if let Some(list) = &mut self.list {
            let label = list.choices.get(list.selected).map(|row| row.label.clone());
            let selected = label
                .and_then(|label| choices.iter().position(|row| row.label == label))
                .unwrap_or(chosen);
            list.set_choices(choices, selected, cx);
        }
    }

    fn choose(&mut self, row: usize) {
        if row == 0 {
            self.chosen = None;
        } else if let Some(tip) = self.branches().get(row - 1) {
            self.chosen = Some(tip.clone());
        }
        self.list = None;
    }
}

impl SheprdWindow {
    /// Read the bases on the selected host off the UI thread.
    pub(super) fn list_worktree_bases(&mut self, cx: &mut Context<Self>) {
        let input = self.branch_repository_input();
        let kept = self.kept_checkout().is_some();
        let base = self
            .menu
            .target
            .as_ref()
            .map_or("HEAD", |target| target.base_label())
            .to_owned();
        let target = self.endpoints[self.selected_endpoint]
            .connection
            .target
            .clone();
        let endpoint = self.menu.endpoint_target;
        let Some(source) = &mut self.menu.worktree else {
            return;
        };
        let input = match input {
            Ok(input) => input,
            Err(error) => {
                let remote_herdr_1 = !kept
                    && matches!(
                        error,
                        crate::Error::GitHub(sheprd_github::Error::PullRequest(
                            sheprd_github::pull_request::Error::UntrustedEndpoint
                        ))
                    );
                source.base.unavailable = Some(if remote_herdr_1 {
                    fl!("worktree-base-remote-herdr-1", base = base)
                } else {
                    error.localize()
                });
                return;
            }
        };
        let work = cx.background_executor().spawn(async move {
            repo_items::list_bases_on(&target, &input, &std::sync::atomic::AtomicBool::new(false))
        });
        let request = source.search.entity_id();
        source.base.task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.with_worktree(|this| {
                    if this.menu.endpoint_target != endpoint {
                        return;
                    }
                    let Some(source) = this
                        .menu
                        .worktree
                        .as_mut()
                        .filter(|source| source.search.entity_id() == request)
                    else {
                        return;
                    };
                    let missing = source.base.listed(result);
                    source.base.refresh_list(cx);
                    if let Some(missing) = missing {
                        this.menu.error = Some(fl!("worktree-base-missing", branch = missing));
                    }
                    cx.notify();
                })
            });
        }));
    }

    /// Whether the dropdown, or its open list, has the keyboard.
    pub(crate) fn worktree_base_focused(&self, window: &Window) -> bool {
        self.menu.page == Some(Page::Dialog(WorkspaceAction::NewWorktree))
            && self.menu.worktree.as_ref().is_some_and(|source| {
                source.base.focus.is_focused(window)
                    || source
                        .base
                        .list
                        .as_ref()
                        .is_some_and(|list| list.focus().is_focused(window))
            })
    }

    /// Why the dropdown is disabled, said under it; `None` while it works.
    pub(super) fn worktree_base_note(&self) -> Option<String> {
        let picker = &self.menu.worktree_source()?.base;
        if let Some(unavailable) = &picker.unavailable {
            return Some(unavailable.clone());
        }
        let branch = self.draft_branch()?.trim();
        picker
            .exists(branch)
            .then(|| fl!("worktree-base-branch-exists", branch = branch))
    }

    /// The full commit for New or an issue reviewed in the form.
    pub(in crate::menu) fn form_base(&self) -> Option<String> {
        let source = self
            .menu
            .worktree
            .as_ref()
            .filter(|source| source.editable_branch())?;
        source
            .base
            .commit()
            .map(|commit| commit.as_str().to_owned())
    }

    /// Whether the branch form must wait for a requested base to be listed.
    pub(in crate::menu) fn worktree_base_pending(&self) -> bool {
        self.menu
            .worktree_source()
            .is_some_and(|source| source.editable_branch() && source.base.pending())
    }

    pub(super) fn toggle_worktree_base(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree_base_note().is_some() || self.menu.creation.is_some() {
            return;
        }
        let mono = self.config.terminal.family.clone();
        let ui = self.config.ui.font();
        let Some(picker) = self.menu.worktree.as_mut().map(|source| &mut source.base) else {
            return;
        };
        if picker.list.is_some() {
            self.close_worktree_base(window, cx);
            return;
        }
        picker.list = Some(
            Dropdown::open(ID, picker.choices(), picker.chosen_row(), window, cx)
                .with_detail_font(mono.into())
                .measured_in(ui, cx),
        );
        // Opening reads the branches again, so the hashes shown are current.
        self.list_worktree_bases(cx);
        cx.notify();
    }

    /// Close the open list, giving the keyboard back to the button.
    pub(super) fn close_worktree_base(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = self.menu.worktree.as_mut().map(|source| &mut source.base) else {
            return;
        };
        if let Some(list) = picker.list.take()
            && list.focus().is_focused(window)
        {
            window.focus(&picker.focus, cx);
        }
        cx.notify();
    }

    pub(super) fn choose_worktree_base(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(source) = &mut self.menu.worktree {
            source.base.choose(row);
            window.focus(&source.base.focus, cx);
            cx.notify();
        }
    }

    /// Keys while the dropdown has focus. On the closed button, Space and
    /// the arrows open the list, and Enter and Escape are the dialog's. The
    /// open list moves with the arrows, picks with Enter, and closes with
    /// Escape. Everything else is consumed, so it never types into the branch.
    pub(super) fn worktree_base_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = self.menu.worktree.as_mut().map(|source| &mut source.base) else {
            return false;
        };
        if let Some(list) = &mut picker.list {
            match list.key(event) {
                Key::Picked(row) => self.choose_worktree_base(row, window, cx),
                Key::Dismissed => self.close_worktree_base(window, cx),
                Key::Moved => cx.notify(),
                Key::Ignored => {}
            }
            return true;
        }
        match event.keystroke.key.as_str() {
            "enter" | "escape" => false,
            "space" | "up" | "down" => {
                self.toggle_worktree_base(window, cx);
                true
            }
            _ => true,
        }
    }

    /// The dropdown, its list while open, and why it is disabled.
    pub(super) fn render_worktree_base(&self, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(picker) = self.menu.worktree.as_ref().map(|source| &source.base) else {
            return div().into_any_element();
        };
        let theme = &self.theme;
        let note = self.worktree_base_note();
        let enabled = !busy && note.is_none();
        let label = div()
            .row()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().truncate().child(picker.label()))
            .children(picker.commit().map(|commit| {
                div()
                    .flex_none()
                    .font_family(self.config.terminal.family.clone())
                    .text_color(rgb(theme.muted))
                    .child(commit.short().to_owned())
            }));
        let view = cx.entity().downgrade();
        let (opener, picker_view, dismisser) = (view.clone(), view.clone(), view);
        let button = dropdown::dropdown(
            theme,
            ID,
            label,
            enabled,
            picker.list.as_ref(),
            move |window, cx| {
                let _ = opener.update(cx, |this, cx| this.toggle_worktree_base(window, cx));
            },
            move |row, window, cx| {
                let _ =
                    picker_view.update(cx, |this, cx| this.choose_worktree_base(row, window, cx));
            },
            move |window, cx| {
                let _ = dismisser.update(cx, |this, cx| this.close_worktree_base(window, cx));
            },
        )
        .w_full()
        .track_focus(&picker.focus)
        .role(Role::Button)
        .aria_label(fl!("workspace-dialog-base"))
        .aria_value(SharedString::from(picker.label()))
        .aria_expanded(picker.list.is_some())
        .focus(|button| button.border_color(rgb(theme.primary())));
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(button)
            .children(note.map(|note| {
                div()
                    .debug_selector(|| "worktree-base-note".into())
                    .text_color(rgb(theme.subtext()))
                    .child(note)
            }))
            .into_any_element()
    }
}

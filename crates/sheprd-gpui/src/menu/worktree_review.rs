//! A listing pick fills in the same form as New. Keep the actual source
//! alongside the edits so a list refresh cannot change what gets submitted.
use crate::{
    SheprdWindow,
    i18n::fl,
    menu::{
        workspace::Ask,
        worktree_source::{Pending, Row, WorktreeSource},
    },
    repo_items::Kind,
};
use gpui::Context;

pub(super) struct Review {
    pub(super) pick: Pending,
    pub(super) name: String,
    pub(super) branch: String,
}

impl Review {
    pub(super) fn new(row: Row<'_>) -> Self {
        match row {
            Row::Checkout(entry) => Self {
                pick: Pending::Checkout(entry.path.clone()),
                name: entry.label.clone(),
                branch: entry
                    .branch
                    .clone()
                    .unwrap_or_else(|| fl!("worktree-source-detached")),
            },
            Row::Branch(branch) => Self {
                pick: Pending::Branch(branch.clone()),
                name: branch.name.clone(),
                branch: branch.name.clone(),
            },
            Row::Item(item) => Self {
                pick: Pending::Item(item.clone()),
                name: item.label(),
                branch: item.branch(),
            },
        }
    }

    pub(super) fn new_branch(&self) -> bool {
        matches!(&self.pick, Pending::Item(item) if item.kind == Kind::Issue)
    }
}

impl WorktreeSource {
    pub(super) fn editable_branch(&self) -> bool {
        self.tab == crate::menu::worktree_source::Tab::New
            || self.review.as_ref().is_some_and(Review::new_branch)
    }
}

impl SheprdWindow {
    pub(super) fn draft_branch(&self) -> Option<&str> {
        self.menu
            .worktree_source()
            .and_then(|source| source.review.as_ref())
            .map(|review| review.branch.as_str())
            .or_else(|| self.menu.worktree_input().map(|input| input.text.as_str()))
    }

    pub(super) fn submit_worktree_review(&mut self, cx: &mut Context<Self>) {
        let Some(source) = &self.menu.worktree else {
            return;
        };
        let Some(review) = &source.review else { return };
        if !self.worktree_backend_available() || self.worktree_base_pending() {
            return;
        }
        let pending = review.pick.clone();
        let prompt = self.worktree_prompt(cx);
        if let Some(picker) = &mut self.menu.landing {
            picker.prompt = prompt;
        }
        self.begin_worktree_pick(pending, cx);
    }

    /// Only an issue proposes a new branch. Keep a PR's fetched ref and
    /// a local branch's identity even if a layout sends a stale branch edit.
    pub(super) fn worktree_pick_ask(&self, pending: &Pending, base: String) -> crate::Result<Ask> {
        let mut ask = Ask::of(pending, base)?;
        if let Some(review) = self
            .menu
            .worktree
            .as_ref()
            .and_then(|source| source.review.as_ref())
            && let Ask::Create {
                label,
                branch,
                base,
            } = &mut ask
        {
            let name = review.name.trim();
            *label = (!name.is_empty()).then(|| name.to_owned());
            if review.new_branch() {
                crate::worktree::validate_branch(&review.branch)?;
                branch.clone_from(&review.branch);
                if let Some(commit) = self.form_base() {
                    *base = commit;
                }
            }
        }
        Ok(ask)
    }
}

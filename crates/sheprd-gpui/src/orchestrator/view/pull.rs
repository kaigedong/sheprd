//! A pull request's own pages: its conversation (drawn by `conversation`,
//! commented on and merged through `pr_actions`, which sends each write once
//! and never retries it) and its checks, from the status the worker looked
//! up by number.

use super::{
    OrchestratorView,
    dispatch::Confirm,
    look::{GREEN, MAGENTA, RED, YELLOW},
};
use crate::{
    i18n::{Localize, fl},
    orchestrator::Item,
    pr_actions,
    pull_request::{Outcome, PullRequest, State},
};
use gpui::{prelude::*, *};

impl OrchestratorView {
    pub(super) fn poll_pr_actions(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.pr.poll() {
            return false;
        }
        if self.pr.take_settled() {
            if let Some(outcome) = self.pr.outcome()
                && let Some(shared) = cx.try_global::<crate::pull_request::Shared>()
                && let Ok(mut store) = shared.0.try_borrow_mut()
            {
                for url in &outcome.merged_urls {
                    store.mark_merged(url);
                }
            }
            self.refresh();
        }
        self.fetch_avatars(cx);
        true
    }

    /// Both Git Actions and the PR list can merge. Overlay the same result
    /// when another window finishes a write or a worker replaces a snapshot.
    pub(super) fn apply_confirmed_merges(&mut self, read: bool, cx: &App) -> bool {
        let Some(shared) = cx.try_global::<crate::pull_request::Shared>() else {
            return false;
        };
        let Ok(store) = shared.0.try_borrow() else {
            return false;
        };
        if store.merge_revision() == 0 || (!read && self.merge_revision == store.merge_revision()) {
            return false;
        }
        self.merge_revision = store.merge_revision();
        let mut changed = false;
        for repo in &mut self.repos {
            let snapshot = &mut repo.snapshot;
            if let Some(lookup) = &mut snapshot.pull_request
                && let Ok(Some(pr)) = lookup.result.as_ref()
                && pr.state != State::Merged
                && store.confirmed_merged(&pr.url)
            {
                let mut merged = pr.clone();
                merged.state = State::Merged;
                merged.is_in_merge_queue = false;
                lookup.result = std::sync::Arc::new(Ok(Some(merged)));
                changed = true;
            }
            for index in 0..snapshot.items.len() {
                let item = &snapshot.items[index];
                if item.state != "merged"
                    && item.github_pull_request().is_some()
                    && item
                        .url
                        .as_deref()
                        .is_some_and(|url| store.confirmed_merged(url))
                {
                    std::sync::Arc::make_mut(&mut snapshot.items)[index].state = "merged".into();
                    changed = true;
                }
            }
        }
        changed
    }

    /// The token that reads the followed pull request's repository.
    fn pr_token(&self) -> Option<crate::github::ServerToken> {
        let tokens = self.request()?.token.as_ref()?;
        match self.pr.target() {
            Some(target) => tokens.for_owner(&target.server, &target.owner).cloned(),
            None => tokens.main().cloned(),
        }
    }

    /// The looked-up status of the open pull request, once it arrived.
    pub(super) fn open_pull_request(&self) -> Option<&PullRequest> {
        let number = self
            .item(&self.detail.as_ref()?.key)?
            .github_pull_request()?
            .number;
        let lookup = self.snapshot().pull_request.as_ref()?;
        if lookup.number != number {
            return None;
        }
        lookup.result.as_ref().as_ref().ok()?.as_ref()
    }

    /// Follows the open pull request, and reads its conversation when the
    /// Conversation page shows and nothing was read yet.
    pub(super) fn follow_pull_request(&mut self) {
        let target = self
            .open_pull_request()
            .and_then(|pr| pr_actions::Target::for_reading(pr).ok());
        self.pr.track(target);
        let wants =
            matches!(&self.detail, Some(detail) if detail.tab == super::DetailTab::Conversation);
        if wants
            && self.pr.target().is_some()
            && self.pr.comments().is_none()
            && !self.pr.loading()
            && self.pr.comments_error().is_none()
            && self.pr.running().is_none()
            && let Some(token) = self.pr_token()
        {
            let _ = self.pr.load_comments(token);
        }
    }

    pub(super) fn post_comment(&mut self, cx: &mut Context<Self>) {
        let text = self.comment.read(cx).text().trim().to_owned();
        let (Some(token), Some(pr)) = (self.pr_token(), self.open_pull_request()) else {
            return;
        };
        let methods = pr.merge_methods.clone();
        if text.is_empty() {
            return;
        }
        if self
            .pr
            .start(pr_actions::Action::Comment(text), &methods, token)
            .is_ok()
        {
            self.comment.update(cx, |input, cx| input.clear(cx));
        }
        cx.notify();
    }

    /// Runs `action`, a merge, a stack merge, or a queue change, on
    /// `expected`, the pull request and head commit the user confirmed. A
    /// refresh that moved the head, or another pull request opened since,
    /// refuses it instead of naming a commit the user never saw.
    pub(super) fn run_pr_action(
        &mut self,
        action: pr_actions::Action,
        expected: &pr_actions::Target,
        cx: &mut Context<Self>,
    ) {
        if self.pr.target() != Some(expected) {
            self.notice = Some(crate::orchestrator::Notice {
                outcome: Err(std::sync::Arc::new(
                    crate::orchestrator::Error::PullRequestChanged,
                )),
                dispatch: false,
            });
            cx.notify();
            return;
        }
        let (Some(token), Some(pr)) = (self.pr_token(), self.open_pull_request()) else {
            return;
        };
        let methods = pr.merge_methods.clone();
        let _ = self.pr.start(action, &methods, token);
        cx.notify();
    }

    /// Reads the conversation again while its page shows; the comments read
    /// before stay until the new ones arrive.
    pub(super) fn reload_conversation(&mut self) {
        let shown =
            matches!(&self.detail, Some(detail) if detail.tab == super::DetailTab::Conversation);
        if shown
            && self.pr.target().is_some()
            && self.pr.running().is_none()
            && let Some(token) = self.pr_token()
        {
            let _ = self.pr.load_comments(token);
        }
    }

    pub(super) fn render_checks(&self, item: &Item) -> AnyElement {
        let look = &self.look;
        let theme = &look.theme;
        let mut column = div()
            .id("orchestrator-checks")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_1();
        let Some(pr) = self.open_pull_request() else {
            let text = match self.lookup_problem(item) {
                _ if self.request().is_none_or(|request| request.token.is_none()) => {
                    fl!("orchestrator-checks-sign-in")
                }
                Some(problem) => problem,
                None => fl!("orchestrator-checks-reading"),
            };
            return column.child(look.muted(text)).into_any_element();
        };
        column = column
            .child(look.label(fl!(
                "orchestrator-checks-heading",
                summary = pr.checks_summary.to_uppercase()
            )))
            .children(pr.check_list().enumerate().map(|(index, (name, outcome))| {
                let (mark, hue) = outcome_mark(outcome);
                div()
                    .id(("orchestrator-check", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(look.small())
                    .child(div().w(px(14.)).text_color(rgb(look.hue(hue))).child(mark))
                    .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
                    .child(look.muted(outcome_word(outcome)))
            }))
            .child(div().h_3())
            .child(look.label(fl!("orchestrator-checks-review")))
            .child(div().text_size(look.small()).child(pr.review()))
            .child(div().h_3())
            .child(look.label(fl!("orchestrator-checks-merge")))
            .child(
                div()
                    .text_size(look.small())
                    .text_color(rgb(theme.subtext()))
                    .child(format!("{} \u{00b7} {}", pr.lifecycle(), pr.merge_status())),
            );
        column.into_any_element()
    }

    /// Why `item`'s pull request lookup came back without one: its error,
    /// or GitHub knowing no such pull request. `None` while it is read.
    pub(super) fn lookup_problem(&self, item: &Item) -> Option<String> {
        let lookup = self.snapshot().pull_request.as_ref()?;
        if Some(lookup.number) != item.pull_request.as_ref().map(|pr| pr.number) {
            return None;
        }
        match lookup.result.as_ref() {
            Err(error) => Some(error.localize()),
            Ok(Some(_)) => None,
            Ok(None) => Some(fl!("orchestrator-no-such-pull-request")),
        }
    }

    /// The merge methods GitHub allows here, in a row under Merge once it
    /// is open.
    pub(super) fn render_merge_methods(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.merge_open {
            return None;
        }
        let pr = self.open_pull_request()?;
        let look = &self.look;
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(pr.merge_methods.iter().copied().map(|method| {
                    look.button(
                        SharedString::from(format!("orchestrator-merge-{}", method.graphql())),
                        super::dispatch::merge_action(method),
                        false,
                    )
                    .debug_selector(move || format!("orchestrator-merge-{}", method.graphql()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.merge_open = false;
                        // The confirmation names what the row showed; a
                        // stacked one's names every layer it lands.
                        let Some(target) = this.pr.target().cloned() else {
                            return;
                        };
                        let stacked = this
                            .open_pull_request()
                            .filter(|pr| pr.stack().is_some())
                            .map(|pr| pr.lands());
                        let confirm = match stacked {
                            Some(lands) => Confirm::Land {
                                change: super::stack::Change::Merge(method),
                                target,
                                lands,
                            },
                            None => Confirm::Merge { method, target },
                        };
                        this.ask(confirm, cx);
                    }))
                }))
                .when(pr.merge_methods.is_empty(), |el| {
                    el.child(look.muted(fl!("orchestrator-no-merge-method")))
                }),
        )
    }

    /// Whether the open pull request can be merged from here.
    pub(super) fn mergeable(&self) -> bool {
        // A stacked one merges with the layers below it, so only once all
        // of them are known and ready, and through the stack's confirmation.
        self.open_pull_request()
            .is_some_and(|pr| pr.state == State::Open && !pr.is_draft && pr.stack_mergeable())
            && self.pr.target().is_some()
            && self.pr.running().is_none()
    }
}

/// A check's outcome, as its row says it.
fn outcome_word(outcome: Outcome) -> String {
    match outcome {
        Outcome::Passed => fl!("orchestrator-outcome-passed"),
        Outcome::Failed => fl!("orchestrator-outcome-failed"),
        Outcome::Pending => fl!("orchestrator-outcome-pending"),
        Outcome::Skipped => fl!("orchestrator-outcome-skipped"),
    }
}

fn outcome_mark(outcome: Outcome) -> (&'static str, usize) {
    match outcome {
        Outcome::Passed => ("\u{2713}", GREEN),
        Outcome::Failed => ("\u{2717}", RED),
        Outcome::Pending => ("\u{25cf}", YELLOW),
        Outcome::Skipped => ("\u{2013}", MAGENTA),
    }
}

//! CI on the default branch for chats working on it: when a local chat's
//! checkout has the repository's default branch out, its rail shows the
//! checks of that branch's newest commit, running or finished, so a person
//! sees whether `main` is green without opening GitHub. Read in the
//! background, per checkout, more often while checks still run.

use crate::{SheprdWindow, i18n::fl, notifications::safe_text};
use gpui::Context;
use sheprd_github::pull_request::{BranchChecks, Outcome};
use sheprd_mods::{ChatMainCi, ChatMainCiCheck};
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};

/// How often a settled run is read again.
const SETTLED: Duration = Duration::from_secs(60);
/// How often a run with checks still going is read again.
const RUNNING: Duration = Duration::from_secs(15);
/// How long a failed read waits before the next.
const FAILED: Duration = Duration::from_secs(120);
/// Checkouts remembered at once; the least recently read goes first.
const LIMIT: usize = 16;

#[derive(Default)]
struct Entry {
    /// The last answer: `None` when the checkout is on another branch.
    checks: Option<BranchChecks>,
    /// When the last read finished, or `None` before the first.
    read: Option<Instant>,
    in_flight: bool,
    failed: bool,
    /// Until when GitHub asked the account to wait, after a rate limit.
    cooldown: Option<Instant>,
}

impl Entry {
    fn due(&self, now: Instant) -> bool {
        if self.in_flight || self.cooldown.is_some_and(|until| now < until) {
            return false;
        }
        let Some(read) = self.read else {
            return true;
        };
        let wait = if self.failed {
            FAILED
        } else if self.checks.as_ref().is_some_and(BranchChecks::running) {
            RUNNING
        } else {
            SETTLED
        };
        now.duration_since(read) >= wait
    }
}

/// What the window knows of each chat checkout's default-branch CI.
#[derive(Default)]
pub(crate) struct MainCi {
    entries: HashMap<String, Entry>,
    /// The focused worktree's folder the Moonframe Details pane last asked
    /// about while drawing, read by the next poll.
    wanted: RefCell<Option<String>>,
}

/// The header's verdict for the run. Counts show only when the listed
/// checks account for it: with more checks than were read, or GitHub's
/// verdict resting on checks not listed, it names the verdict alone.
pub(crate) fn summary(checks: &BranchChecks) -> String {
    let [passed, failed, pending, _] = checks.counts();
    let total = passed + failed + pending;
    let outcome = checks.outcome();
    let counted = !checks.truncated
        && match outcome {
            Some(Outcome::Failed) => failed > 0,
            Some(Outcome::Pending) => pending > 0,
            _ => true,
        };
    let verdict = match outcome {
        Some(Outcome::Failed) => "failed",
        Some(Outcome::Pending) => "running",
        _ => "passed",
    };
    match outcome {
        None => fl!("chat-rail-main-ci-none"),
        _ if !counted => fl!("chat-rail-main-ci-partial", verdict = verdict),
        Some(Outcome::Failed) => fl!("chat-rail-main-ci-failed", count = failed),
        Some(Outcome::Pending) => fl!("chat-rail-main-ci-running", count = pending),
        Some(_) => fl!("chat-rail-main-ci-passed", passed = passed, total = total),
    }
}

/// The theme tone an outcome shows in, as Luau names tones.
fn tone(outcome: Option<Outcome>) -> &'static str {
    match outcome {
        Some(Outcome::Passed) => "success",
        Some(Outcome::Failed) => "danger",
        Some(Outcome::Pending) => "accent",
        Some(Outcome::Skipped) | None => "muted",
    }
}

/// What Luau views get of `checks`: the Luau chat rail and Moonframe's
/// Details pane, with the same words and order as the native rail.
pub(crate) fn mod_view(checks: &BranchChecks) -> ChatMainCi {
    let mut shown: Vec<_> = checks
        .checks()
        .filter(|check| matches!(check.outcome, Outcome::Failed | Outcome::Pending))
        .collect();
    shown.sort_by_key(|check| check.outcome != Outcome::Failed);
    ChatMainCi {
        title: fl!("chat-rail-main-ci", branch = checks.branch.clone()),
        summary: summary(checks),
        tone: tone(checks.outcome()).to_owned(),
        branch: safe_text(&checks.branch, 128),
        headline: safe_text(&checks.headline, 200),
        short_oid: checks.short_oid().to_owned(),
        url: checks.runs_url.clone(),
        checks: shown
            .into_iter()
            .map(|check| ChatMainCiCheck {
                name: safe_text(check.name, 128),
                tone: tone(Some(check.outcome)).to_owned(),
                url: check.url.map(str::to_owned),
            })
            .collect(),
    }
}

/// [`mod_view`] as JSON, for Moonframe's `app.sheprd`.
pub(crate) fn json_view(checks: &BranchChecks) -> serde_json::Value {
    let view = mod_view(checks);
    serde_json::json!({
        "title": view.title,
        "summary": view.summary,
        "tone": view.tone,
        "branch": view.branch,
        "headline": view.headline,
        "short_oid": view.short_oid,
        "url": view.url,
        "checks": view.checks.iter().map(|check| serde_json::json!({
            "name": check.name,
            "tone": check.tone,
            "url": check.url,
        })).collect::<Vec<_>>(),
    })
}

impl MainCi {
    /// The default branch's checks for the checkout at `cwd`, when it has
    /// that branch out.
    pub(crate) fn get(&self, cwd: &str) -> Option<&BranchChecks> {
        self.entries.get(cwd)?.checks.as_ref()
    }

    /// The checks for the Moonframe Details pane's folder, remembering it
    /// so the next poll reads it; `None` when Details needs none, which
    /// stops those reads.
    pub(crate) fn want(&self, cwd: Option<&str>) -> Option<&BranchChecks> {
        if self.wanted.borrow().as_deref() != cwd {
            *self.wanted.borrow_mut() = cwd.map(str::to_owned);
        }
        self.get(cwd?)
    }

    /// The link for the Details pane's CI: the runs, or the `check`th
    /// listed check, in [`mod_view`]'s order.
    pub(crate) fn wanted_url(&self, check: Option<usize>) -> Option<String> {
        let wanted = self.wanted.borrow();
        let view = mod_view(self.get(wanted.as_deref()?)?);
        match check {
            None => Some(view.url),
            Some(index) => view.checks.into_iter().nth(index)?.url,
        }
    }

    /// Keeps `checks` for `cwd` as a fresh read, for previews.
    #[cfg(any(test, feature = "mockup"))]
    pub(crate) fn seed(&mut self, cwd: &str, checks: BranchChecks) {
        let entry = self.entries.entry(cwd.to_owned()).or_default();
        entry.checks = Some(checks);
        entry.read = Some(Instant::now());
    }

    /// Whether `cwd` is due a read.
    fn due(&self, cwd: &str, now: Instant) -> bool {
        self.entries.get(cwd).is_none_or(|entry| entry.due(now))
    }

    /// Marks `cwd` as being read when it is due; whether it was.
    fn start(&mut self, cwd: &str, now: Instant) -> bool {
        if !self.due(cwd, now) {
            return false;
        }
        if !self.entries.contains_key(cwd) && self.entries.len() >= LIMIT {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| !entry.in_flight)
                .min_by_key(|(_, entry)| entry.read)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    self.entries.remove(&key);
                }
                None => return false,
            }
        }
        self.entries.entry(cwd.to_owned()).or_default().in_flight = true;
        true
    }

    /// Keeps a read's answer; whether what shows changed.
    fn finish(
        &mut self,
        cwd: &str,
        result: sheprd_github::Result<Option<BranchChecks>>,
        cooldown: Option<Duration>,
        now: Instant,
    ) -> bool {
        let entry = self.entries.entry(cwd.to_owned()).or_default();
        entry.in_flight = false;
        entry.read = Some(now);
        entry.cooldown = cooldown.and_then(|wait| now.checked_add(wait));
        match result {
            Ok(checks) => {
                entry.failed = false;
                entry.checks = checks;
            }
            Err(error) => {
                // What showed stays until a read succeeds again.
                tracing::debug!(category = "main_ci", %error, "Default branch CI read failed");
                entry.failed = true;
                return false;
            }
        }
        true
    }
}

impl SheprdWindow {
    /// The default branch's CI for `chat`, when it runs locally in a
    /// checkout that has that branch out.
    pub(crate) fn chat_main_ci(&self, chat: &super::chats::ChatPane) -> Option<&BranchChecks> {
        if !chat.target.is_local() {
            return None;
        }
        self.main_ci.get(super::view::chat_cwd(chat)?)
    }

    /// Reads the default branch's CI for the local chat at `pane_id` when due.
    pub(crate) fn poll_chat_main_ci(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        if !chat.target.is_local() {
            return;
        }
        let Some(cwd) = super::view::chat_cwd(chat) else {
            return;
        };
        if self.main_ci.due(cwd, Instant::now()) {
            let cwd = cwd.to_owned();
            self.poll_main_ci_at(cwd, cx);
        }
    }

    /// Reads the default branch's CI for the folder Moonframe's Details pane
    /// last showed, when due.
    pub(crate) fn poll_wanted_main_ci(&mut self, cx: &mut Context<Self>) {
        // Details may have closed since it last drew.
        if !self.hosted || !self.config.features.moonframe_tools || !self.details_position.visible()
        {
            self.main_ci.want(None);
            return;
        }
        let wanted = self
            .main_ci
            .wanted
            .borrow()
            .as_deref()
            .filter(|cwd| self.main_ci.due(cwd, Instant::now()))
            .map(str::to_owned);
        if let Some(cwd) = wanted {
            self.poll_main_ci_at(cwd, cx);
        }
    }

    /// Reads the default branch's CI for the local checkout at `cwd`, due
    /// as the callers checked; account tokens are built only then.
    fn poll_main_ci_at(&mut self, cwd: String, cx: &mut Context<Self>) {
        if !self.main_signed_in() {
            return;
        }
        let Some(tokens) = self.main_tokens() else {
            return;
        };
        if !self.main_ci.start(&cwd, Instant::now()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let key = cwd.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut cooldown = None;
                    let result = sheprd_github::pull_request::default_branch_checks(
                        &cwd,
                        &tokens,
                        || false,
                        &mut cooldown,
                    );
                    (result, cooldown)
                })
                .await;
            let (result, cooldown) = result;
            let _ = this.update(cx, |this, cx| {
                if this.main_ci.finish(&key, result, cooldown, Instant::now()) {
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;

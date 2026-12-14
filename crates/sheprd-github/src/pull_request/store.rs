//! What every window's PR cache shares: the answers, each account's pause,
//! the repositories GitHub would not show, and the lookups some window has in
//! flight. Two windows showing the same checkouts then ask GitHub once, and a
//! rate limit one window hit pauses the others. Bounded like a single cache.

use crate::pull_request::{Input, Origin, PullRequest, State};
use std::time::{Duration, Instant};

pub(super) const CACHE_LIMIT: usize = 128;
/// Pull requests kept after no checkout points to them any more.
const RECENT_LIMIT: usize = 32;
/// How long one of those still answers [`Store::by_url`] after it was read.
const RECENT_FOR: Duration = Duration::from_secs(30 * 60);

/// Whose lookups an entry is: the device the checkout is on and the GitHub
/// account that read it. A window refreshes only its selected device's view,
/// and each device's rows show their own view's answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub origin: Origin,
    /// The account set's key, as [`crate::Tokens::key`] gives it.
    pub login: String,
}

/// What a checkout lookup resolved to: either no pull request, a reference to
/// the single canonical [`StoredPullRequest`] in [`Store::pull_requests`], or
/// an inline value when a synthetic fixture has an empty URL.
pub(super) enum EntryValue {
    None,
    Url(String),
    Inline(Box<PullRequest>),
}

/// One pull request's latest state for a `(view, branch, canonical_url)`,
/// stored once so every checkout entry for that branch resolving to the same
/// pull request reads the same status.
pub(super) struct StoredPullRequest {
    pub(super) view: View,
    pub(super) branch: String,
    pub(super) url: String,
    pub(super) value: PullRequest,
    pub(super) checked: Instant,
}

/// The most recently read of `list` at the canonical address `key`.
fn freshest<'a>(list: &'a [StoredPullRequest], key: &str) -> Option<&'a StoredPullRequest> {
    list.iter()
        .filter(|stored| stored.url == key)
        .max_by_key(|stored| stored.checked)
}

fn canonical_url(url: &str) -> Option<String> {
    (!url.is_empty()).then(|| url.to_ascii_lowercase())
}

pub(super) struct Entry {
    pub(super) view: View,
    pub(super) input: Input,
    pub(super) value: EntryValue,
    pub(super) message: Option<String>,
    pub(super) checked: Instant,
    pub(super) due: Instant,
    pub(super) used: Instant,
    /// Asked for explicitly, so an idle window does not stretch its wait.
    pub(super) urgent: bool,
}

/// A repository GitHub would not show this credential, paused as a whole so
/// its branches do not each ask on their own backoff.
pub(super) struct HiddenRepository {
    pub(super) view: View,
    pub(super) repo_key: String,
    pub(super) until: Instant,
    pub(super) message: String,
}

/// An account GitHub refused, until when, and the failure that paused it.
pub(super) struct Pause {
    pub(super) login: String,
    pub(super) until: Instant,
    pub(super) reason: Option<String>,
    pub(super) rate_limited: bool,
}

#[derive(Default)]
pub struct Store {
    confirmed: std::collections::VecDeque<String>,
    merge_revision: u64,
    pub(super) entries: Vec<Entry>,
    pub(super) pull_requests: Vec<StoredPullRequest>,
    /// Pull requests no checkout points to any more, such as one whose entry
    /// a full cache evicted, kept so a reader by address (a chat's rail)
    /// shows the last answer until a lookup gives a new one rather than
    /// blinking out meanwhile. Bounded by [`RECENT_LIMIT`].
    pub(super) recent: Vec<StoredPullRequest>,
    pub(super) hidden: Vec<HiddenRepository>,
    pub(super) pauses: Vec<Pause>,
    /// Checkouts some window is asking about, so another does not ask too.
    pub(super) asking: Vec<(View, Input)>,
    /// Counts every change a window could show, so each window redraws
    /// when another one records an answer, a pause, or a lookup.
    pub(super) revision: u64,
}

impl Store {
    /// Confirmed writes also cover PRs opened by URL without a checkout.
    pub fn mark_merged(&mut self, url: &str) {
        let Some(key) = canonical_url(url) else {
            return;
        };
        if self.confirmed.contains(&key) {
            return;
        }
        if self.confirmed.len() == CACHE_LIMIT {
            self.confirmed.pop_front();
        }
        for stored in self.pull_requests.iter_mut().chain(&mut self.recent) {
            if stored.url == key {
                stored.value.state = State::Merged;
                stored.value.is_in_merge_queue = false;
            }
        }
        self.confirmed.push_back(key);
        self.merge_revision = self.merge_revision.wrapping_add(1);
        self.changed();
    }

    pub fn merge_revision(&self) -> u64 {
        self.merge_revision
    }

    pub fn confirmed_merged(&self, url: &str) -> bool {
        self.confirmed
            .iter()
            .any(|key| key.eq_ignore_ascii_case(url))
    }

    pub(super) fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn entry(&self, view: &View, input: &Input) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| &entry.view == view && &entry.input == input)
    }

    pub(super) fn entry_mut(&mut self, view: &View, input: &Input) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| &entry.view == view && &entry.input == input)
    }

    /// Resolves an entry's pull request from the single canonical store.
    pub(super) fn value<'a>(&'a self, entry: &'a Entry) -> Option<&'a PullRequest> {
        match &entry.value {
            EntryValue::None => None,
            EntryValue::Url(url) => self
                .pull_requests
                .iter()
                .find(|stored| {
                    stored.view == entry.view
                        && stored.branch == entry.input.branch
                        && stored.url == *url
                })
                .map(|stored| &stored.value),
            EntryValue::Inline(pr) => Some(pr.as_ref()),
        }
    }

    /// The freshest cached pull request at `url` across views, else the
    /// last one dropped within [`RECENT_FOR`].
    pub(super) fn by_url(&self, url: &str) -> Option<&PullRequest> {
        let key = canonical_url(url)?;
        freshest(&self.pull_requests, &key)
            .or_else(|| {
                freshest(&self.recent, &key).filter(|stored| stored.checked.elapsed() < RECENT_FOR)
            })
            .map(|stored| &stored.value)
    }

    /// Whether a checkout's lookup holds the pull request at `url` now,
    /// rather than only [`Self::recent`] remembering it.
    pub(super) fn live_by_url(&self, url: &str) -> bool {
        canonical_url(url).is_some_and(|key| freshest(&self.pull_requests, &key).is_some())
    }

    /// Whether a branch ending at `head` has work no pull request carries.
    /// Only a settled answer says so: no entry yet, or a failed lookup (which
    /// is every checkout not on GitHub), must not suggest opening one. A
    /// merged or closed pull request carries its own head, and a branch that
    /// moved past it needs a new one; an open one receives what is pushed.
    pub(super) fn entry_unopened(&self, entry: &Entry, head: &str) -> bool {
        entry.message.is_none()
            && self.value(entry).is_none_or(|pr| {
                pr.state != State::Open && !pr.head_ref_oid.is_empty() && pr.head_ref_oid != head
            })
    }

    fn store_value(
        &mut self,
        view: &View,
        branch: &str,
        pr: Option<PullRequest>,
        now: Instant,
    ) -> EntryValue {
        let Some(mut pr) = pr else {
            return EntryValue::None;
        };
        let Some(url) = canonical_url(&pr.url) else {
            return EntryValue::Inline(Box::new(pr));
        };
        // A read started before a merge can arrive afterwards. A merged
        // PR cannot reopen, but a new PR on this branch has a different URL.
        if self.confirmed.contains(&url) {
            pr.state = State::Merged;
            pr.is_in_merge_queue = false;
        }
        self.recent.retain(|recent| recent.url != url);
        if let Some(stored) = self
            .pull_requests
            .iter_mut()
            .find(|stored| stored.view == *view && stored.branch == branch && stored.url == url)
        {
            stored.value = pr;
            stored.checked = now;
        } else {
            self.pull_requests.push(StoredPullRequest {
                view: view.clone(),
                branch: branch.to_owned(),
                url: url.clone(),
                value: pr,
                checked: now,
            });
        }
        EntryValue::Url(url)
    }

    /// Drops pull requests no checkout entry still points to, keeping
    /// `pull_requests` bounded by `entries.len() <= CACHE_LIMIT`.
    /// What is dropped moves to `recent`, the oldest of which make room.
    pub(super) fn prune_pull_requests(&mut self) {
        let entries = &self.entries;
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pull_requests)
            .into_iter()
            .partition(|stored| {
                entries.iter().any(|entry| {
                    entry.view == stored.view
                        && entry.input.branch == stored.branch
                        && matches!(&entry.value, EntryValue::Url(url) if *url == stored.url)
                })
            });
        self.pull_requests = kept;
        for stored in dropped {
            // Another checkout may still point to the same address.
            if self.pull_requests.iter().any(|kept| kept.url == stored.url) {
                continue;
            }
            self.recent.retain(|recent| recent.url != stored.url);
            if self.recent.len() >= RECENT_LIMIT
                && let Some(oldest) = self
                    .recent
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, recent)| recent.checked)
                    .map(|(index, _)| index)
            {
                self.recent.remove(oldest);
            }
            self.recent.push(stored);
        }
    }

    pub(super) fn asking(&self, view: &View, input: &Input) -> bool {
        self.asking
            .iter()
            .any(|(asked, asking)| asked == view && asking == input)
    }

    pub(super) fn release(&mut self, view: &View, inputs: &[Input]) {
        let before = self.asking.len();
        self.asking
            .retain(|(asked, input)| asked != view || !inputs.contains(input));
        // Suspending runs every tick while disconnected: only a real change
        // redraws the windows.
        if self.asking.len() != before {
            self.changed();
        }
    }

    /// When `login`'s requests resume and why they stopped, while paused.
    pub(super) fn pause(&self, login: &str, now: Instant) -> Option<(Instant, Option<&str>)> {
        self.pauses
            .iter()
            .find(|pause| pause.login == login && now < pause.until)
            .map(|pause| (pause.until, pause.reason.as_deref()))
    }

    pub(super) fn set_pause(&mut self, login: &str, until: Instant, error: Option<&crate::Error>) {
        self.changed();
        self.pauses.retain(|pause| pause.login != login);
        if self.pauses.len() == CACHE_LIMIT {
            self.pauses.remove(0);
        }
        self.pauses.push(Pause {
            login: login.to_owned(),
            until,
            reason: error.map(ToString::to_string),
            rate_limited: matches!(error, Some(crate::Error::RateLimit { .. })),
        });
    }

    /// Forgets an account set's answers and its accounts' pauses, for
    /// signing it out.
    pub(super) fn forget<'a>(&mut self, login: &str, accounts: impl IntoIterator<Item = &'a str>) {
        let accounts: Vec<&str> = accounts.into_iter().collect();
        let before = (
            self.entries.len(),
            self.hidden.len(),
            self.pauses.len(),
            self.asking.len(),
        );
        if !login.is_empty() && !self.confirmed.is_empty() {
            self.confirmed.clear();
            self.merge_revision = self.merge_revision.wrapping_add(1);
        }
        self.entries.retain(|entry| entry.view.login != login);
        self.prune_pull_requests();
        self.recent.retain(|recent| recent.view.login != login);
        self.hidden.retain(|hidden| hidden.view.login != login);
        self.pauses
            .retain(|pause| !accounts.contains(&pause.login.as_str()));
        self.asking.retain(|(view, _)| view.login != login);
        // Clearing runs every tick while signed out, like `release`.
        let after = (
            self.entries.len(),
            self.hidden.len(),
            self.pauses.len(),
            self.asking.len(),
        );
        if after != before {
            self.changed();
        }
    }

    /// Stores a finished (or skipped) lookup. `value` is `None` to keep the
    /// visible one, as a failure does. A new entry in a full cache evicts the
    /// least recently used one that is due, else the least recently used, so
    /// the store never outgrows [`CACHE_LIMIT`].
    pub(super) fn record(
        &mut self,
        view: &View,
        input: Input,
        value: Option<Option<PullRequest>>,
        message: Option<String>,
        (now, due): (Instant, Instant),
    ) {
        self.changed();
        let new_value = value.map(|value| self.store_value(view, &input.branch, value, now));
        if let Some(entry) = self.entry_mut(view, &input) {
            let replaced = new_value.is_some();
            if let Some(new_value) = new_value {
                entry.value = new_value;
            }
            entry.message = message;
            entry.checked = now;
            entry.due = due;
            entry.urgent = false;
            if replaced {
                self.prune_pull_requests();
            }
            return;
        }
        let mut evicted = false;
        if self.entries.len() >= CACHE_LIMIT {
            let least_used = |due_only: bool| {
                self.entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| !due_only || now >= e.due)
                    .min_by_key(|(_, e)| e.used)
                    .map(|(index, _)| index)
            };
            if let Some(index) = least_used(true).or_else(|| least_used(false)) {
                self.entries.remove(index);
                evicted = true;
            }
        }
        self.entries.push(Entry {
            view: view.clone(),
            input,
            value: new_value.unwrap_or(EntryValue::None),
            message,
            checked: now,
            due,
            used: now,
            urgent: false,
        });
        if evicted {
            self.prune_pull_requests();
        }
    }

    /// Holds a checkout whose account is paused until `until`, saying why,
    /// without marking it checked: its visible answer stays as it was.
    pub(super) fn hold(
        &mut self,
        view: &View,
        input: Input,
        message: String,
        (now, until): (Instant, Instant),
    ) {
        match self.entry_mut(view, &input) {
            Some(entry) => {
                entry.message = Some(message);
                entry.due = entry.due.max(until);
                entry.urgent = false;
                self.changed();
            }
            None => self.record(view, input, None, Some(message), (now, until)),
        }
    }

    /// Pauses every branch of `repo_key` until `until`, and shows why on those
    /// already looked up, so none asks GitHub again on its own backoff.
    pub(super) fn hide(
        &mut self,
        view: &View,
        (repository, repo_key): (String, String),
        message: String,
        until: Instant,
    ) {
        self.changed();
        tracing::info!(
            category = "github_pause",
            repository = repository.as_str(),
            seconds = until.saturating_duration_since(Instant::now()).as_secs(),
            "Pausing pull request lookups for a repository GitHub would not show"
        );
        for entry in &mut self.entries {
            if &entry.view == view && entry.input.repo_key.as_deref() == Some(repo_key.as_str()) {
                entry.message = Some(message.clone());
                entry.due = entry.due.max(until);
            }
        }
        self.hidden
            .retain(|hidden| &hidden.view != view || hidden.repo_key != repo_key);
        if self.hidden.len() == CACHE_LIMIT {
            self.hidden.remove(0);
        }
        self.hidden.push(HiddenRepository {
            view: view.clone(),
            repo_key,
            until,
            message,
        });
    }

    /// When `input`'s repository resumes and why it is paused, while it is.
    pub(super) fn hidden_for(
        &mut self,
        view: &View,
        input: &Input,
        now: Instant,
    ) -> Option<(Instant, String)> {
        self.hidden.retain(|hidden| now < hidden.until);
        let key = input.repo_key.as_deref()?;
        self.hidden
            .iter()
            .find(|hidden| &hidden.view == view && hidden.repo_key == key)
            .map(|hidden| (hidden.until, hidden.message.clone()))
    }

    /// Lifts the pause on `repo_key`, for asking about one of its branches.
    pub(super) fn unhide(&mut self, view: &View, repo_key: &str) {
        self.hidden
            .retain(|hidden| &hidden.view != view || hidden.repo_key != repo_key);
    }
}

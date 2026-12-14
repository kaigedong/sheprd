//! The app's suggestions, when the person was last seen, and the keys they
//! recently dismissed, which are not offered again for a day.

use super::{Action, Kind};
use crate::state_file;
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FILE: &str = "suggestions.json";
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// The most suggestions waiting; the oldest goes first.
const MAX_ITEMS: usize = 20;
/// The most dismissed keys remembered; the oldest goes first.
const MAX_QUIET: usize = 200;
/// How long a dismissed key stays quiet.
pub(crate) const DISMISSED_FOR: Duration = Duration::from_secs(24 * 3600);
/// How long Later hides a suggestion.
pub(crate) const LATER_FOR: Duration = Duration::from_secs(4 * 3600);
/// How often the time the person was last seen is saved while they stay.
const SEEN_SAVE_EVERY: Duration = Duration::from_secs(5 * 60);
/// How often usage is read for a spike.
const USAGE_EVERY: Duration = Duration::from_secs(15 * 60);

/// One suggestion: why, what, and the action that takes it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Suggestion {
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub reason: String,
    pub action: Action,
    pub at: SystemTime,
    /// Hidden by Later until then.
    pub hidden_until: Option<SystemTime>,
}

impl Suggestion {
    fn shown(&self, now: SystemTime) -> bool {
        self.hidden_until.is_none_or(|until| until <= now)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    /// Unix seconds.
    #[serde(default)]
    last_seen: Option<u64>,
    /// Unix seconds of the latest return whose suggestion was opened.
    #[serde(default)]
    recap_seen: Option<u64>,
    #[serde(default)]
    quiet: Vec<Quiet>,
}

/// A dismissed key, and until when (Unix seconds) it is not offered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Quiet {
    key: String,
    until: u64,
}

#[derive(Default)]
pub(crate) struct Store {
    /// Newest first.
    items: Vec<Suggestion>,
    saved: Saved,
    /// When `saved.last_seen` was last written.
    seen_saved: Option<SystemTime>,
    writer: Option<state_file::Writer<Saved>>,
    /// Counts changes, so a window redraws when another changed the list.
    revision: u64,
    usage_read: Option<Instant>,
    /// Counts the keys made up for `suggest add` without one.
    made_up: u64,
}

impl Global for Store {}

fn unix(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Store {
    fn path() -> Option<PathBuf> {
        crate::preferences::state_dir().map(|dir| dir.join(FILE))
    }

    /// Called before starting GPUI. A missing or damaged file starts as if
    /// the person was never seen.
    pub(crate) fn load() -> Self {
        Self::at(Self::path())
    }

    pub(super) fn at(path: Option<PathBuf>) -> Self {
        let saved = path
            .as_deref()
            .and_then(|path| match state_file::read(path, MAX_FILE_BYTES) {
                Ok(bytes) => bytes,
                Err(error) => {
                    tracing::warn!(%error, "Cannot restore suggestions");
                    None
                }
            })
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .unwrap_or_default();
        let writer = path.and_then(
            |path| match state_file::Writer::start("suggestions", path) {
                Ok(writer) => Some(writer),
                Err(error) => {
                    tracing::warn!(%error, "Cannot start the suggestions worker");
                    None
                }
            },
        );
        Self {
            saved,
            writer,
            ..Self::default()
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let store = cx.global_mut::<Self>();
            let writer = store.writer.take();
            let saved = store.saved.clone();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.save(saved);
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// Runs `f` against the app's store, creating an unsaved one for
    /// fixtures that never installed it.
    pub(crate) fn update<R>(cx: &mut App, f: impl FnOnce(&mut Self) -> R) -> R {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        f(cx.global_mut::<Self>())
    }

    pub(crate) fn of(cx: &App) -> Option<&Self> {
        cx.try_global::<Self>()
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn recap_seen(&self) -> Option<u64> {
        self.saved.recap_seen
    }

    pub(super) fn opened(&mut self, now: SystemTime) {
        let returned = self
            .shown(now)
            .find(|item| item.kind == Kind::Away)
            .map(|item| unix(item.at));
        if returned.is_some() && self.saved.recap_seen != returned {
            self.saved.recap_seen = returned;
            self.save();
        }
    }

    fn save(&self) {
        if let Some(writer) = &self.writer {
            writer.save(self.saved.clone());
        }
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    /// The suggestions shown at `now`, newest first.
    pub(crate) fn shown(&self, now: SystemTime) -> impl Iterator<Item = &Suggestion> {
        self.items.iter().filter(move |item| item.shown(now))
    }

    /// Every suggestion waiting, hidden ones too, newest first.
    pub(crate) fn all(&self) -> &[Suggestion] {
        &self.items
    }

    /// Whether `key` was dismissed lately.
    fn quiet(&self, key: &str, now: SystemTime) -> bool {
        let now = unix(now);
        self.saved
            .quiet
            .iter()
            .any(|quiet| quiet.key == key && quiet.until > now)
    }

    /// Offers `suggestion`, replacing one of the same key; refused while its
    /// key is quiet.
    pub(crate) fn offer(&mut self, suggestion: Suggestion) -> bool {
        if self.quiet(&suggestion.key, suggestion.at) {
            return false;
        }
        let mut suggestion = suggestion;
        // Offering it again, as a detector or a script may, keeps Later.
        if let Some(earlier) = self.items.iter().find(|item| item.key == suggestion.key) {
            suggestion.hidden_until = suggestion.hidden_until.max(earlier.hidden_until);
        }
        self.items.retain(|item| item.key != suggestion.key);
        self.items.insert(0, suggestion);
        self.items.truncate(MAX_ITEMS);
        self.changed();
        true
    }

    /// Removes the suggestion of `key`, as taking it does, without
    /// quieting the key.
    pub(crate) fn take(&mut self, key: &str) -> Option<Suggestion> {
        let index = self.items.iter().position(|item| item.key == key)?;
        self.changed();
        Some(self.items.remove(index))
    }

    /// Removes the suggestion of `key` and keeps the key quiet for a day.
    pub(crate) fn dismiss(&mut self, key: &str, now: SystemTime) -> bool {
        let found = self.take(key).is_some();
        let until = unix(now + DISMISSED_FOR);
        let quiet = &mut self.saved.quiet;
        let today = unix(now);
        quiet.retain(|quiet| quiet.key != key && quiet.until > today);
        quiet.push(Quiet {
            key: key.to_owned(),
            until,
        });
        if quiet.len() > MAX_QUIET {
            let excess = quiet.len() - MAX_QUIET;
            quiet.drain(..excess);
        }
        self.changed();
        self.save();
        found
    }

    /// Hides the suggestion of `key` until `until`.
    pub(crate) fn later(&mut self, key: &str, until: SystemTime) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.key == key) else {
            return false;
        };
        item.hidden_until = Some(until);
        self.changed();
        true
    }

    /// Drops every suggestion of a kind no longer offered.
    pub(crate) fn retain_kinds(&mut self, offered: impl Fn(Kind) -> bool) {
        let before = self.items.len();
        self.items.retain(|item| offered(item.kind));
        if self.items.len() != before {
            self.changed();
        }
    }

    /// Drops every usage spike but today's, whose key is `today`; true when
    /// one went.
    pub(crate) fn retain_usage_day(&mut self, today: &str) -> bool {
        let before = self.items.len();
        self.items
            .retain(|item| item.kind != Kind::UsageSpike || item.key == today);
        let dropped = self.items.len() != before;
        if dropped {
            self.changed();
        }
        dropped
    }

    /// Records that the person is here at `now`. Returns how long they were
    /// gone when that is at least `away`.
    pub(crate) fn seen(&mut self, now: SystemTime, away: Option<Duration>) -> Option<Duration> {
        let gone = self
            .saved
            .last_seen
            .map(|last| Duration::from_secs(unix(now).saturating_sub(last)));
        self.saved.last_seen = Some(unix(now));
        let back = gone.filter(|gone| away.is_some_and(|away| *gone >= away));
        let stale = self
            .seen_saved
            .is_none_or(|at| now.duration_since(at).unwrap_or_default() >= SEEN_SAVE_EVERY);
        if back.is_some() || stale {
            self.seen_saved = Some(now);
            self.save();
        }
        back
    }

    /// Whether usage is due to be read for a spike; claims the read.
    pub(crate) fn take_usage_read(&mut self, now: Instant) -> bool {
        let due = self
            .usage_read
            .is_none_or(|at| now.duration_since(at) >= USAGE_EVERY);
        if due {
            self.usage_read = Some(now);
        }
        due
    }

    /// Saves what is pending and stops the writer, as quitting does.
    #[cfg(test)]
    pub(super) fn flush(&mut self) {
        if let Some(writer) = self.writer.take() {
            writer.save(self.saved.clone());
            writer.finish();
        }
    }

    /// A key for a suggestion offered without one.
    pub(crate) fn made_up_key(&mut self, now: SystemTime) -> String {
        self.made_up += 1;
        format!("command-{}-{}", unix(now), self.made_up)
    }
}

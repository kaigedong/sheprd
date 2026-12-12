//! Recent beta changes and the latest stable release for the App Updates dialog
//! (`update_panel/reader.rs`), which opens from the status bar's version.
//!
//! The list is read from GitHub when the dialog opens and kept for every
//! window, so opening it again shows it at once. The version that ran when the
//! dialog was last opened is kept on disk: releases after it are marked as new,
//! which matters when betas install themselves several times a day.

#[cfg(test)]
mod tests;

use crate::{
    constants::APP_VERSION,
    updater::{self, Failure, ReleaseChanges, UpdateChannel},
};
use gpui::{App, BorrowAppContext, Global, Task};
use std::{
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

/// The version that ran when the dialog was last opened.
const SEEN_FILE: &str = "changelog-seen.json";
/// One version, with room to spare.
const SEEN_MAX_BYTES: u64 = 256;
/// How long a list is shown without asking GitHub again.
const FRESH: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub(crate) struct Changelog {
    /// The newest first; empty until read once.
    releases: Rc<[ReleaseChanges]>,
    /// This build's version.
    running: String,
    read: Option<(Instant, UpdateChannel)>,
    failed: Option<Failure>,
    loading: Option<Task<()>>,
    /// What ran when the dialog was last opened before this launch.
    seen: Option<String>,
    seen_path: Option<PathBuf>,
}

impl Global for Changelog {}

impl Changelog {
    /// The App Store build lists nothing: the store decides what it offers.
    pub(crate) fn install(cx: &mut App) {
        if cfg!(feature = "mas") {
            return;
        }
        let seen_path = crate::preferences::state_dir().map(|dir| dir.join(SEEN_FILE));
        let seen = seen_path.as_deref().and_then(|path| {
            crate::state_file::read(path, SEEN_MAX_BYTES)
                .inspect_err(|error| tracing::warn!(%error, "Could not read the seen version"))
                .ok()
                .flatten()
                .and_then(|bytes| serde_json::from_slice::<String>(&bytes).ok())
        });
        let first = seen.is_none();
        cx.set_global(Self {
            running: APP_VERSION.into(),
            seen,
            seen_path,
            ..Self::default()
        });
        // What comes after the version first run is new, dialog or not.
        if first {
            Self::mark_seen(cx);
        }
    }

    /// Holds `releases` without the network, for tests of what draws them.
    #[cfg(test)]
    pub(crate) fn hold(
        cx: &mut App,
        releases: Vec<ReleaseChanges>,
        running: &str,
        seen: Option<&str>,
    ) {
        cx.set_global(Self {
            releases: releases.into(),
            running: running.into(),
            read: Some((Instant::now(), UpdateChannel::default())),
            seen: seen.map(Into::into),
            ..Self::default()
        });
    }

    /// Holds a list still being read, for tests.
    #[cfg(test)]
    pub(crate) fn hold_loading(cx: &mut App) {
        cx.set_global(Self {
            loading: Some(Task::ready(())),
            ..Self::default()
        });
    }

    /// Holds a list that could not be read, for tests.
    #[cfg(test)]
    pub(crate) fn hold_failed(cx: &mut App, kept: Vec<ReleaseChanges>, failure: Failure) {
        cx.set_global(Self {
            releases: kept.into(),
            read: Some((Instant::now(), UpdateChannel::default())),
            failed: Some(failure),
            ..Self::default()
        });
    }

    /// The list, once installed; tests, native test modes, and the demo have
    /// none.
    pub(crate) fn get(cx: &App) -> Option<&Self> {
        cx.try_global::<Self>()
    }

    pub(crate) fn releases(&self) -> &Rc<[ReleaseChanges]> {
        &self.releases
    }

    pub(crate) fn running(&self) -> &str {
        &self.running
    }

    pub(crate) fn loading(&self) -> bool {
        self.loading.is_some()
    }

    pub(crate) fn failed(&self) -> Option<&Failure> {
        self.failed.as_ref()
    }

    /// The version that ran when the dialog was last opened, unless a later
    /// one than the running release.
    pub(crate) fn seen(&self) -> Option<&str> {
        self.seen
            .as_deref()
            .filter(|seen| !updater::is_newer(seen, &self.running))
    }

    /// Whether `version` came out after the dialog was last opened.
    pub(crate) fn is_new(&self, version: &str) -> bool {
        self.seen()
            .is_some_and(|seen| updater::is_newer(version, seen))
    }

    pub(crate) fn lists(&self, version: &str) -> bool {
        // An offer can lag behind the newest automatic build. Its notes
        // are still in Recent, so keep the reader open without refetching.
        self.releases
            .iter()
            .any(|release| release.version == version)
            || matches!(&*self.releases, [recent, stable]
                if recent.beta && !stable.beta
                    && updater::is_newer(&recent.version, version)
                    && updater::is_newer(version, &stable.version))
    }

    /// Whether the list must be read again to show `channel`, with `offered`
    /// among it when an update waits.
    fn stale(&self, channel: UpdateChannel, offered: Option<&str>) -> bool {
        self.loading.is_none()
            && self.read.is_none_or(|(at, read)| {
                read != channel
                    || at.elapsed() >= FRESH
                    || (self.failed.is_none()
                        && offered.is_some_and(|version| !self.lists(version)))
            })
    }

    /// Reads the list unless what is held will do.
    pub(crate) fn refresh(channel: UpdateChannel, offered: Option<&str>, cx: &mut App) {
        if Self::get(cx).is_some_and(|store| store.stale(channel, offered)) {
            Self::read(channel, cx);
        }
    }

    /// Reads the list now, as after a failure.
    pub(crate) fn read(channel: UpdateChannel, cx: &mut App) {
        if Self::get(cx).is_none_or(Self::loading) {
            return;
        }
        let task = cx.spawn(async move |cx| {
            let read = cx
                .background_executor()
                .spawn(async move { updater::release_changes(channel, &Default::default()) })
                .await;
            cx.update(|cx| {
                cx.update_global::<Self, _>(|store, _| {
                    store.loading = None;
                    store.read = Some((Instant::now(), channel));
                    match read {
                        Ok(releases) => {
                            store.releases = releases.into();
                            store.failed = None;
                        }
                        Err(error) => {
                            tracing::warn!(%error, "Could not read what releases changed");
                            store.failed = Some(error.into());
                        }
                    }
                });
                cx.refresh_windows();
            });
        });
        cx.update_global::<Self, _>(|store, _| {
            store.failed = None;
            store.loading = Some(task);
        });
        cx.refresh_windows();
    }

    /// Keeps the running version as seen for the next launch. What is marked
    /// as new stays so until then, so reopening the dialog shows the same.
    pub(crate) fn mark_seen(cx: &mut App) {
        // A local build has no version to compare with.
        if !updater::is_release(APP_VERSION) {
            return;
        }
        let Some(path) = Self::get(cx).and_then(|store| store.seen_path.clone()) else {
            return;
        };
        cx.background_executor()
            .spawn(async move {
                if let Err(error) = crate::state_file::write(&path, APP_VERSION) {
                    tracing::warn!(%error, "Could not keep the seen version");
                }
            })
            .detach();
    }
}

//! Serves local pages to the system browser over `127.0.0.1:0` when the window
//! cannot embed native web views (Linux Phase 1, and Wayland fallback).
//!
//! Each opened local file gets an unguessable 256-bit in-memory token at
//! `/p/<token>/<entry>` that expires when the app quits. `sheprd.send` posts to
//! `/p/<token>/.sheprd/send` and queues a [`PendingResult`] that the user must
//! explicitly confirm in Sheprd before anything reaches an agent.

mod http;
mod server;

use super::{FeedbackKey, LocalFile, kit};
use gpui::Global;
use server::Server;
use std::{collections::VecDeque, path::PathBuf};

/// Maximum unconfirmed page results kept at once; oldest evicted first.
const MAX_PENDING: usize = 8;

/// Metadata associated with one served local page token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ServedPage {
    pub(crate) file: LocalFile,
    /// The agent pane that opened the page, when opened from one.
    pub(crate) recipient: Option<FeedbackKey>,
    /// The caller's Herdr 1 daemon socket, for window delivery matching.
    pub(crate) daemon: Option<PathBuf>,
    /// Preferred Sheprd window ID that opened the page, if any.
    pub(crate) window: Option<u64>,
}

/// A validated `sheprd.send` payload sent from the HTTP worker to the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IncomingResult {
    pub(super) token: String,
    pub(super) page: ServedPage,
    pub(super) summary: String,
    pub(super) data: String,
}

/// A `sheprd.send` result awaiting explicit confirmation in a Sheprd window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingResult {
    pub(crate) id: u64,
    token: String,
    pub(crate) page: ServedPage,
    pub(crate) summary: String,
    pub(crate) data: String,
}

/// App-wide loopback HTTP server and queue of unconfirmed `sheprd.send` results.
#[derive(Default)]
pub(crate) struct Loopback {
    server: Option<Server>,
    theme_key: kit::ThemeKey,
    theme_css: String,
    pending: VecDeque<PendingResult>,
    next_id: u64,
}

impl Global for Loopback {}

impl Loopback {
    /// Registers `page` (starting the loopback server lazily on first use) and
    /// returns the `http://127.0.0.1:<port>/p/<token>/<entry>` URL to open.
    pub(crate) fn register(&mut self, page: ServedPage) -> std::io::Result<String> {
        let server = match &self.server {
            Some(server) => server,
            None => {
                let started = Server::start(self.theme_css.clone())?;
                self.server.insert(started)
            }
        };
        server.register(page)
    }

    /// Updates the served `/.sheprd/theme.css` when the window's theme changes.
    pub(crate) fn set_theme(&mut self, theme: &crate::config::Theme) {
        let key = kit::theme_key(theme);
        if self.theme_key == key && !self.theme_css.is_empty() {
            return;
        }
        self.theme_key = key;
        self.theme_css = kit::theme_css(theme);
        if let Some(server) = &self.server {
            server.set_theme(self.theme_css.clone());
        }
    }

    /// Drains results posted by local pages into the confirmation queue.
    /// Returns whether any new result arrived.
    pub(crate) fn drain(&mut self) -> bool {
        let mut incoming = Vec::new();
        if let Some(server) = &self.server {
            while let Some(result) = server.try_recv() {
                incoming.push(result);
            }
        }
        let changed = !incoming.is_empty();
        for result in incoming {
            self.push_incoming(result);
        }
        changed
    }

    fn push_incoming(&mut self, incoming: IncomingResult) {
        self.next_id += 1;
        let next = PendingResult {
            id: self.next_id,
            token: incoming.token,
            page: incoming.page,
            summary: incoming.summary,
            data: incoming.data,
        };
        // A newer result from the same page replaces an unconfirmed older one,
        // matching the in-window notes panel's behavior.
        if let Some(existing) = self
            .pending
            .iter_mut()
            .find(|pending| pending.token == next.token)
        {
            *existing = next;
            return;
        }
        while self.pending.len() >= MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back(next);
    }

    /// The first pending result that `window_id` should display, plus the total
    /// number of results waiting for this window.
    pub(crate) fn front_for(
        &self,
        window_id: u64,
        open_windows: &[u64],
    ) -> Option<(&PendingResult, usize)> {
        let mut matches = self
            .pending
            .iter()
            .filter(|result| match result.page.window {
                Some(preferred) if open_windows.contains(&preferred) => preferred == window_id,
                _ => true,
            });
        let first = matches.next()?;
        let count = 1 + matches.count();
        Some((first, count))
    }

    /// Removes and returns pending result `id`, once the user confirms, copies,
    /// or dismisses it.
    pub(crate) fn take(&mut self, id: u64) -> Option<PendingResult> {
        let index = self.pending.iter().position(|result| result.id == id)?;
        self.pending.remove(index)
    }

    #[cfg(test)]
    pub(crate) fn port(&self) -> Option<u16> {
        self.server.as_ref().map(Server::port)
    }

    #[cfg(test)]
    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests;

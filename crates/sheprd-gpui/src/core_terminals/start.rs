//! A newly spawned terminal belongs to its waiting window only once its
//! result is handed back. A cancelled start must not leave an orphaned chat.

use super::{Host, Purpose, Started, Wanted};
use crate::config::TerminalBackend;
use sheprd_backend::{TerminalId, TerminalInfo};
use sheprd_core_client::CoreBackend;
use std::{
    path::PathBuf,
    sync::mpsc::{self, SyncSender},
};

/// Result of a terminal start observed by `sheprd space create`: either the
/// chat-addressable pane key (`core:<id>` / `core@<host>:<id>`) once its tab
/// has opened, or the failure message.
pub(crate) type StartReply = Result<String, String>;

/// A terminal spawn in flight on a worker thread.
pub(super) struct Starting {
    pub(super) purpose: Purpose,
    pub(super) host: Host,
    /// When a non-shell program (such as an ACP chat) fails to start as a
    /// kept workspace's only tab, a fallback shell starts in its folder.
    pub(super) fallback_shell: Option<(TerminalBackend, Option<PathBuf>)>,
    pub(super) outcome: Started,
    pub(super) notify: Option<SyncSender<StartReply>>,
}

/// What a queued start hands its program once it starts, and removes when
/// it never does.
pub(super) enum Handoff {
    File(tempfile::TempPath),
    Brief(crate::chat::brief::Unread),
}

impl Handoff {
    /// The program started: the file is its own now.
    pub(super) fn keep(self) {
        match self {
            Self::File(file) => {
                if let Err(error) = file.keep() {
                    tracing::warn!(%error, "Could not hand a file to a herdr-core program");
                }
            }
            Self::Brief(brief) => brief.keep(),
        }
    }
}

pub(super) struct Outcome {
    result: Result<TerminalInfo, super::Error>,
    received: Option<SyncSender<()>>,
    /// A link to the core the start restarted or found restarted
    /// (`super::heal`), which replaces the window's link to the old one.
    replaced: Option<CoreBackend>,
}

impl Outcome {
    /// Takes the link to the core that replaced the old one, if any.
    pub(super) fn replaced(&mut self) -> Option<CoreBackend> {
        self.replaced.take()
    }

    /// The UI takes responsibility for placement or ending this terminal.
    /// Acknowledging never waits: the one-slot channel is empty until here.
    pub(super) fn take(self) -> Result<TerminalInfo, super::Error> {
        if let Some(received) = self.received {
            let _ = received.send(());
        }
        self.result
    }

    #[cfg(test)]
    pub(super) fn unwatched(result: Result<TerminalInfo, super::Error>) -> Self {
        Self {
            result,
            received: None,
            replaced: None,
        }
    }
}

pub(super) fn deliver(
    result: Result<TerminalInfo, super::Error>,
    replaced: Option<CoreBackend>,
    sender: SyncSender<Outcome>,
    end: impl FnOnce(&TerminalId),
) -> bool {
    let created = result.as_ref().ok().map(|info| info.id.clone());
    let (received, accepted) = mpsc::sync_channel(1);
    let handed = sender
        .send(Outcome {
            result,
            received: Some(received),
            replaced,
        })
        .is_ok()
        && accepted.recv().is_ok();
    if !handed && let Some(terminal) = created {
        end(&terminal);
    }
    handed
}

impl Wanted {
    pub(super) fn fallback_shell(&self) -> Option<(TerminalBackend, Option<PathBuf>)> {
        // CLI space creation reports failure and forgets the empty space.
        // Only interactive starts should leave a replacement shell behind.
        (self.notify.is_none() && !self.spawn.argv.is_empty())
            .then(|| (self.backend, self.spawn.cwd.clone()))
    }
}

impl crate::SheprdWindow {
    /// Starts the wanted shell once the hub is connected.
    pub(super) fn start_core_shell(&mut self) {
        #[cfg(test)]
        if self.core_terminals.pause_spawns {
            return;
        }
        if self.core_terminals.starting.is_some() {
            return;
        }
        let terminals = &mut self.core_terminals;
        // A disconnected host must not block starts on another ready backend.
        let Some((index, mut backend)) =
            terminals
                .wanted
                .iter()
                .enumerate()
                .find_map(|(index, wanted)| {
                    terminals
                        .provider(&wanted.host, wanted.backend, self.config.herdr_2_scrollback)
                        .map(|backend| (index, backend))
                })
        else {
            return;
        };
        let Some(wanted) = terminals.wanted.remove(index) else {
            return;
        };
        let fallback_shell = wanted.fallback_shell();
        let Wanted {
            purpose,
            host,
            spawn,
            file,
            notify,
            ..
        } = wanted;
        let (send, receive) = mpsc::sync_channel(1);
        let on = host.clone();
        let spawned = std::thread::Builder::new()
            .name("herdr-core-spawn".into())
            .spawn(move || {
                let (started, replaced) = super::heal::spawn(&mut backend, &on, &spawn);
                let succeeded = started.is_ok();
                let handed = deliver(started, replaced, send, |terminal| {
                    // The receiver vanished with its host/window. End only
                    // the terminal this worker created, on its captured core;
                    // never retry its ID against a replacement saved host.
                    if let Err(error) = backend.kill(terminal) {
                        tracing::warn!(%error, %terminal, "Could not end an abandoned herdr-core start");
                    }
                });
                // Keep a program's handoff file only after its window accepts
                // the start; failed/cancelled starts retain local cleanup.
                if handed && succeeded && let Some(file) = file {
                    file.keep();
                }
            });
        match spawned {
            Ok(_) => {
                terminals.starting = Some(Starting {
                    purpose,
                    host,
                    fallback_shell,
                    outcome: receive,
                    notify,
                })
            }
            Err(error) => {
                if let Some(tx) = notify {
                    let _ = tx.send(Err(error.to_string()));
                }
                tracing::warn!(%error, "Could not start a herdr-core spawn worker");
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

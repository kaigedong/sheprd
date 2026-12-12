//! The Herdr desktop app's spaces (`sheprd_session::herdr_app`) on each
//! core a window reaches, shown with the workspaces the app keeps, as the
//! phone shows them. The document is read every couple of seconds on a
//! worker thread, with the terminals the core runs; this computer's spaces
//! then list the terminals no tab of the app holds, in Herdr's splits.
//!
//! That app owns its spaces: the store holds them only while the app runs
//! (`Store::mirror_herdr_app`), and nothing here writes the document.
//! Opening a tab in one of them, or splitting one of its tabs, is refused,
//! since Herdr would never list the new terminal.

use super::{Host, Purpose};
use crate::{
    SheprdWindow,
    browser::{
        HerdrSpace, HerdrSpaces, HerdrTab, Location, Scope, Store, TabId, herdr_app_id,
        is_herdr_app,
    },
    i18n::fl,
    window::Flash,
};
use gpui::{Context, Global};
use sheprd_backend::TerminalId;
use sheprd_core_client::{Core, CoreBackend, Error};
use sheprd_session::herdr_app::{DOC, Spaces};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc::{Receiver, TryRecvError, sync_channel},
    time::{Duration, Instant},
};

/// How often a core's document is read again.
const READ_EVERY: Duration = Duration::from_secs(2);

/// One read of a core: its document unless it is the version already
/// read, and the terminals it runs.
struct Answer {
    version: u64,
    /// `None` when the document is the version asked about.
    spaces: Option<Option<Spaces>>,
    live: HashSet<String>,
}

type Outcome = Result<Answer, Error>;

/// One core's document as last read, and the read on its way.
#[derive(Default)]
struct HostRead {
    version: u64,
    spaces: Option<Spaces>,
    live: HashSet<String>,
    read: Option<Instant>,
    pending: Option<Receiver<Outcome>>,
    /// What the store last took, so an unchanged read claims nothing:
    /// claiming the store redraws every window.
    mirrored: Option<HerdrSpaces>,
}

/// Each core's read. The app's, not a window's: whichever window ticks
/// first moves it along, and every window shows the one store.
#[derive(Default)]
pub(crate) struct HerdrApp {
    hosts: HashMap<Host, HostRead>,
}

impl Global for HerdrApp {}

/// Reads `core`'s document, parsing it only when its version is not
/// `known`, and the terminals it runs. Blocking: on a worker thread only.
fn read(core: &Core, known: u64) -> Outcome {
    let (version, spaces) = match core.doc_get(DOC) {
        // Never written, or a core that keeps no documents.
        Ok(doc) if doc.version == 0 => (0, Some(None)),
        Ok(doc) if doc.version == known => (doc.version, None),
        Ok(doc) => (doc.version, Some(Spaces::read(doc.value))),
        Err(Error::Refused { .. }) => (0, Some(None)),
        Err(error) => return Err(error),
    };
    let live = (core.list(false)?.terminals.into_iter())
        .map(|terminal| terminal.address)
        .collect();
    Ok(Answer {
        version,
        spaces,
        live,
    })
}

/// This computer's spaces of `spaces`, each tab holding the terminals the
/// core runs that no tab of the app holds (`held`) and no earlier tab
/// took, in its split. A space keeps its place with no tab left, as on the
/// phone.
pub(crate) fn project(
    spaces: &Spaces,
    live: &HashSet<String>,
    held: &HashSet<TerminalId>,
) -> HerdrSpaces {
    let mut assigned: HashSet<TerminalId> = HashSet::new();
    let local = || (spaces.spaces().iter()).filter(|space| space.is_local());
    let listed = local()
        .flat_map(|space| {
            std::iter::once(herdr_app_id(space.id()))
                .chain(space.tabs().iter().map(|tab| herdr_app_id(tab.id())))
        })
        .collect();
    let spaces = local()
        .map(|space| {
            let tabs = (space.tabs().iter())
                .filter_map(|tab| {
                    let panes = tab.panes(|address| {
                        live.contains(address)
                            .then(|| TerminalId::new(address).ok())
                            .flatten()
                            .filter(|terminal| !held.contains(terminal))
                            .filter(|terminal| !assigned.contains(terminal))
                    })?;
                    assigned.extend(panes.terminals().into_iter().cloned());
                    Some(HerdrTab {
                        id: herdr_app_id(tab.id()),
                        name: Some(tab.name().to_owned()).filter(|name| !name.is_empty()),
                        panes,
                    })
                })
                .collect();
            let (label, custom) = if space.name().is_empty() {
                (folder_name(space.folder()), false)
            } else {
                (space.name().to_owned(), true)
            };
            HerdrSpace {
                id: herdr_app_id(space.id()),
                label,
                custom,
                cwd: space.folder().to_owned(),
                tabs,
            }
        })
        .collect();
    HerdrSpaces { spaces, listed }
}

/// A space's name from its folder until the checkout names it.
fn folder_name(folder: &str) -> String {
    let home = sheprd_client::local_path::home_dir();
    if folder.is_empty() || home.is_some_and(|home| Path::new(folder) == home) {
        return "~".to_owned();
    }
    (Path::new(folder).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or(folder)
        .to_owned()
}

impl SheprdWindow {
    /// Moves each reached core's read along: takes a finished read into the
    /// store and sends the next one on a worker thread.
    pub(super) fn sync_herdr_app(&mut self, cx: &mut Context<Self>) {
        // Herdr's spaces show before any Herdr 2 tab here: while a host is
        // shown, its core is joined (never started on this computer; skipped
        // on another host known to lack one).
        let endpoint = &self.endpoints[self.selected_endpoint];
        if self.core_host() == Some(self.selected_endpoint) {
            self.core_terminals.hub.connect(super::Start::Join);
        } else if endpoint.connection.target.is_remote() && endpoint.active() {
            let host = Host::Remote(crate::browser::scope(endpoint));
            if !self.core_terminals.lacks_core(&host)
                && let Some(hub) = self.core_hub(&host)
            {
                hub.connect(super::Start::Join);
            }
        }
        let local = self
            .core_host()
            .map(|index| crate::browser::scope(&self.endpoints[index]));
        let hosts: Vec<(Host, Scope, CoreBackend)> = (self.core_terminals.hosts().into_iter())
            .filter_map(|host| {
                let backend = self.core_terminals.backend_of(&host)?.clone();
                let scope = match &host {
                    Host::Local => local.clone()?,
                    Host::Remote(scope) => scope.clone(),
                };
                Some((host, scope, backend))
            })
            .collect();
        if !cx.has_global::<HerdrApp>() {
            cx.set_global(HerdrApp::default());
        }
        let now = Instant::now();
        let mut changed = false;
        for (host, scope, backend) in hosts {
            let mut state = (cx.global_mut::<HerdrApp>().hosts.remove(&host)).unwrap_or_default();
            let finished = match state.pending.as_ref().map(Receiver::try_recv) {
                Some(Ok(outcome)) => Some(outcome),
                Some(Err(TryRecvError::Disconnected)) => Some(Err(Error::Lost)),
                Some(Err(TryRecvError::Empty)) | None => None,
            };
            if let Some(outcome) = finished {
                state.pending = None;
                match outcome {
                    Ok(answer) => {
                        state.version = answer.version;
                        if let Some(spaces) = answer.spaces {
                            state.spaces = spaces;
                        }
                        state.live = answer.live;
                        changed |= mirror(&mut state, &scope, cx);
                    }
                    // Kept as last read: a slow core says nothing of them.
                    Err(error) => tracing::debug!(%error, "Could not read Herdr's spaces"),
                }
            }
            if state.pending.is_none()
                && (state.read).is_none_or(|read| now.saturating_duration_since(read) >= READ_EVERY)
            {
                state.read = Some(now);
                state.pending = send(backend, state.version);
            }
            cx.global_mut::<HerdrApp>().hosts.insert(host, state);
        }
        if changed {
            self.sync_core_views(cx);
            cx.notify();
        }
    }

    /// Whether `purpose` would add a terminal to one of Herdr's spaces,
    /// which Herdr would never list: a new tab there, or a split of one of
    /// its tabs. Says so when it would.
    pub(super) fn refuse_herdr_app(&mut self, purpose: &Purpose, cx: &gpui::App) -> bool {
        let space = match purpose {
            Purpose::Tab { workspace, .. } => Some(workspace.clone()).filter(|id| is_herdr_app(id)),
            Purpose::Split { tab, .. } => external_space(*tab, cx),
        };
        if let Some(space) = &space {
            self.core_terminals.herdr_app_refused = Some(owner(space));
        }
        space.is_some()
    }

    /// Whether `tab` is one of Herdr's; says so when it is, as a change to
    /// it was asked for.
    pub(super) fn refuse_herdr_app_tab(&mut self, tab: TabId, cx: &mut Context<Self>) -> bool {
        let Some(space) = external_space(tab, cx) else {
            return false;
        };
        let text = match owner(&space) {
            Owner::Herdr => fl!("core-terminals-herdr-app-owned"),
            Owner::T3 => fl!("core-terminals-t3-owned"),
        };
        self.show_flash(Flash::warning(text), cx);
        true
    }

    /// Says once that a change to one of Herdr's spaces was refused.
    pub(super) fn flash_herdr_app_refused(&mut self, cx: &mut Context<Self>) {
        let text = match self.core_terminals.herdr_app_refused.take() {
            Some(Owner::Herdr) => fl!("core-terminals-herdr-app-read-only"),
            Some(Owner::T3) => fl!("core-terminals-t3-read-only"),
            None => return,
        };
        self.show_flash(Flash::warning(text), cx);
    }
}

/// Takes `state` into the store for `scope`. Whether the store changed.
fn mirror(state: &mut HostRead, scope: &Scope, cx: &mut gpui::App) -> bool {
    let held: HashSet<TerminalId> = cx.try_global::<Store>().map_or_else(HashSet::new, |store| {
        (store.in_scope(scope))
            .filter(|tab| !tab.is_herdr_app())
            .filter_map(|tab| match &tab.location {
                Some(Location::CoreTerminal {
                    panes,
                    observe: false,
                    ..
                }) => Some(panes.terminals().into_iter().cloned()),
                _ => None,
            })
            .flatten()
            .collect()
    });
    let spaces = (state.spaces.as_ref())
        .map(|spaces| project(spaces, &state.live, &held))
        .unwrap_or_default();
    let unchanged = match &state.mirrored {
        Some(mirrored) => *mirrored == spaces,
        None => spaces.spaces.is_empty(),
    };
    if unchanged || !cx.has_global::<Store>() {
        return false;
    }
    let changed = Store::update(cx, |store| store.mirror_herdr_app(scope, &spaces));
    state.mirrored = Some(spaces);
    changed
}

/// Whether `tab` is one of the Herdr desktop app's.
pub(super) fn is_herdr_app_tab(tab: TabId, cx: &gpui::App) -> bool {
    external_space(tab, cx).is_some()
}

/// The store id of the externally owned space or tab `tab` mirrors.
fn external_space(tab: TabId, cx: &gpui::App) -> Option<String> {
    (cx.try_global::<Store>())
        .and_then(|store| store.get(tab))
        .filter(|tab| tab.is_herdr_app())
        .and_then(|tab| tab.space.clone())
}

/// Who owns a mirrored space, to name in a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    /// The Herdr desktop app, or a Rex server.
    Herdr,
    T3,
}

fn owner(id: &str) -> Owner {
    if crate::browser::is_t3(id) {
        Owner::T3
    } else {
        Owner::Herdr
    }
}

/// Reads on a worker thread of its own, as the window's other herdr-core
/// calls do.
fn send(backend: CoreBackend, known: u64) -> Option<Receiver<Outcome>> {
    let (answer, answered) = sync_channel(1);
    let started = std::thread::Builder::new()
        .name("herdr-core-herdr-app".into())
        .spawn(move || {
            let _ = answer.send(read(backend.core(), known));
        });
    match started {
        Ok(_) => Some(answered),
        Err(error) => {
            tracing::warn!(%error, "Could not start a Herdr desktop spaces worker");
            None
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

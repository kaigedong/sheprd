//! A T3 Code server on this computer (`docs/t3-plan.md`): each of its
//! projects shown as a workspace after the ones the app keeps, as the Herdr
//! app's spaces are, and each thread as an agent in it. Opening a thread
//! starts its chat (`sheprd-acp t3 THREAD`) in a herdr-core tab of that
//! workspace; until then a thread runs nothing here.
//!
//! T3 Code owns its projects and threads: the store holds them only while
//! the server answers, never saves them, and nothing here changes T3.
//! Reading needs a token: when a server on this computer answers without
//! one, Sheprd signs in on its own once per run with `t3 auth pairing
//! create` and says what it imported; only when that fails, or the token is
//! revoked later, does a notice offer to try again. Every read, sign-in, and
//! start runs on a worker thread.

mod notice;
mod worker;

use super::{Host, hub::Start, panes::Panes};
use crate::{
    SheprdWindow,
    browser::{HerdrSpace, HerdrSpaces, HerdrTab, Scope, Store, scope, t3_id},
    chat::start::Program,
    i18n::fl,
    window::Flash,
};
use gpui::{App, Context, EntityId, Global, Window};
use sheprd_backend::{AgentStatus, Spawn, TerminalId};
use sheprd_chat_protocol::{EndpointId, TOKEN};
use sheprd_session::{Agent, Session};
use sheprd_t3::shell::ThreadSummary;
use std::{
    collections::BTreeSet,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};
use worker::{Found, Listing, PairError};

/// Why signing in failed, as the notice explains it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// No `t3` command to ask for a pairing code.
    NoCommand,
    Other,
}

/// How often the server is read again.
const READ_EVERY: Duration = Duration::from_secs(3);
/// How a thread not yet opened names its pane in the session, apart from
/// every herdr-core terminal id.
const PANE_PREFIX: &str = "t3-thread:";
/// How long a clicked thread waits for the chat program and the core
/// before its start is given up.
const WANT_FOR: Duration = Duration::from_secs(30);

/// A chat's start, answering with its terminal.
type Started = Receiver<Result<TerminalId, String>>;

/// The server's last read and the work on its way. The app's, not a
/// window's: whichever window ticks first moves it along.
#[derive(Default)]
pub(crate) struct T3 {
    read: Option<Instant>,
    pending: Option<Receiver<Found>>,
    listing: Option<Listing>,
    /// A server answers that Sheprd holds no token for.
    unpaired: bool,
    /// Sheprd signed in on its own this run, or the server refused the
    /// token it held: it does not sign in on its own again, so a token the
    /// user revoked stays revoked until they reconnect.
    auto_tried: bool,
    /// Why the last sign-in failed, for the notice.
    failure: Option<Failure>,
    /// Say how much was imported once the next read lists it.
    announce: bool,
    /// The user put the sign-in notice away for this run.
    dismissed: bool,
    pairing: Option<Receiver<Result<(), PairError>>>,
    /// The window that asked, the thread whose chat is starting, and the
    /// start.
    opening: Option<(EntityId, String, Started)>,
    /// A thread a window asked to open while the chat program was still
    /// being looked for or the core still starting, and since when.
    wanted: Option<(EntityId, String, Instant)>,
    /// The window to show it in, the tab by its store id once the mirror
    /// holds it, and the chat in it.
    focus: Option<(EntityId, String, TerminalId)>,
    mirrored: Option<HerdrSpaces>,
}

impl Global for T3 {}

impl T3 {
    /// Whether to sign in now without asking: an unpaired server on this
    /// computer is the user's own, so once per run Sheprd signs in itself.
    fn signs_in_on_its_own(&self) -> bool {
        self.unpaired && !self.auto_tried && self.pairing.is_none()
    }

    /// Takes a read that found the server without a token Sheprd may use.
    /// One it `revoked` asks the user to reconnect rather than being
    /// signed in again on its own.
    fn found_unpaired(&mut self, revoked: bool) {
        self.listing = None;
        self.unpaired = true;
        self.auto_tried |= revoked;
    }

    /// Whether the notice shows: the server still has no token for Sheprd
    /// after it signed in on its own, and the user has not put the notice
    /// away. A shown notice stays while its retry runs (`shown`); Sheprd's
    /// own first try shows none.
    fn notice_wanted(&self, shown: bool) -> bool {
        self.unpaired && self.auto_tried && !self.dismissed && (self.pairing.is_none() || shown)
    }
}

/// `listing` as the store shows it: a workspace per project, in title
/// order, each with a tab per thread whose chat runs, newest first.
fn project(listing: &Listing) -> HerdrSpaces {
    let environment = &listing.environment;
    let mut listed = BTreeSet::new();
    let mut projects: Vec<_> = listing.shell.projects.values().collect();
    projects.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.id.cmp(&b.id)));
    let spaces = projects
        .into_iter()
        .map(|project| {
            let id = t3_id(environment, &project.id);
            listed.insert(id.clone());
            let tabs = threads_of(&listing.shell, &project.id)
                .into_iter()
                .filter_map(|thread| {
                    let id = t3_id(environment, &thread.id);
                    listed.insert(id.clone());
                    let terminal = listing.opened.get(&thread.id)?;
                    Some(HerdrTab {
                        id,
                        name: Some(thread.title.clone()).filter(|title| !title.is_empty()),
                        panes: Panes::single(terminal.clone()),
                    })
                })
                .collect();
            HerdrSpace {
                id,
                label: project.title.clone(),
                custom: true,
                cwd: project.workspace_root.clone(),
                tabs,
            }
        })
        .collect();
    HerdrSpaces { spaces, listed }
}

/// `project`'s threads, the most recently updated first.
fn threads_of<'a>(shell: &'a sheprd_t3::shell::Shell, project: &str) -> Vec<&'a ThreadSummary> {
    let mut threads: Vec<_> = (shell.threads.values())
        .filter(|thread| thread.project_id == project)
        .collect();
    threads.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    threads
}

/// A thread's status as the sidebar's dot shows it.
fn status(thread: &ThreadSummary) -> AgentStatus {
    if thread.waiting() {
        return AgentStatus::Blocked;
    }
    match thread.status.as_deref() {
        Some("running" | "starting" | "preparing" | "pending" | "active") => AgentStatus::Working,
        _ => AgentStatus::Idle,
    }
}

/// The agents of `listing`'s threads in the workspaces `session` holds,
/// apart from a running chat that reports itself as an agent.
fn agents(listing: &Listing, session: &Session) -> Vec<Agent> {
    let mut agents = Vec::new();
    for project in listing.shell.projects.values() {
        let workspace = t3_id(&listing.environment, &project.id);
        if session.workspace(&workspace).is_none() {
            continue;
        }
        for thread in threads_of(&listing.shell, &project.id) {
            let reported = listing.opened.get(&thread.id).is_some_and(|terminal| {
                (session.agents.iter()).any(|agent| agent.pane == terminal.as_str())
            });
            if reported {
                continue;
            }
            agents.push(Agent {
                focused: false,
                identity: Some("t3code".to_owned()),
                name: thread.title.clone(),
                pane: format!("{PANE_PREFIX}{}", thread.id),
                status: status(thread),
                tab: String::new(),
                workspace: workspace.clone(),
            });
        }
    }
    agents
}

impl SheprdWindow {
    /// Moves the server's read along on this computer: takes a finished
    /// read into the store, answers a finished sign-in or start, and sends
    /// the next read.
    pub(super) fn sync_t3(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.core_host() else {
            return;
        };
        let scope = scope(&self.endpoints[index]);
        if !cx.has_global::<T3>() {
            cx.set_global(T3::default());
        }
        let mut changed = false;
        let lost = || Found::Failed("the worker ended".to_owned());
        if let Some(found) = take(&mut cx.global_mut::<T3>().pending, lost) {
            changed |= self.take_t3_read(found, &scope, cx);
        }
        let lost_pairing = || Err(PairError::Failed("the worker ended".to_owned()));
        if let Some(paired) = take(&mut cx.global_mut::<T3>().pairing, lost_pairing) {
            let state = cx.global_mut::<T3>();
            state.read = None;
            match paired {
                Ok(()) => {
                    state.unpaired = false;
                    state.failure = None;
                    state.announce = true;
                }
                Err(PairError::NoCommand) => {
                    tracing::info!("T3 Code answers, but no t3 command to sign in with");
                    state.failure = Some(Failure::NoCommand);
                }
                Err(PairError::Failed(error)) => {
                    tracing::warn!(%error, "Could not sign in to T3 Code");
                    state.failure = Some(Failure::Other);
                }
            }
            changed = true;
        }
        // An unpaired server on this computer is the user's own: sign in
        // at once, so its threads show without a question. Once per run.
        let state = cx.global_mut::<T3>();
        if state.signs_in_on_its_own() {
            state.auto_tried = true;
            self.connect_t3(cx);
        }
        let started = match &cx.global::<T3>().opening {
            Some((asker, thread, receiver)) => match receiver.try_recv() {
                Ok(answer) => Some((*asker, thread.clone(), answer)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some((*asker, thread.clone(), lost_worker())),
            },
            None => None,
        };
        if let Some((asker, thread, started)) = started {
            let state = cx.global_mut::<T3>();
            state.opening = None;
            match started {
                Ok(terminal) => {
                    state.read = None;
                    if let Some(listing) = &mut state.listing {
                        // Opened from now on, before the next read lists
                        // it, so another click shows it rather than
                        // starting a second chat.
                        listing.opened.insert(thread.clone(), terminal.clone());
                        let id = t3_id(&listing.environment, &thread);
                        state.focus = Some((asker, id, terminal));
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "Could not open a T3 Code thread");
                    self.show_flash(Flash::warning(fl!("core-terminals-t3-open-failed")), cx);
                }
            }
        }
        let now = Instant::now();
        let state = cx.global::<T3>();
        if state.pending.is_none()
            && (state.read).is_none_or(|read| now.saturating_duration_since(read) >= READ_EVERY)
            && let Some(token_file) = worker::token_file()
        {
            let core = self.core_terminals.backend_of(&Host::Local).cloned();
            let state = cx.global_mut::<T3>();
            state.read = Some(now);
            state.pending = worker::send_read(core, token_file);
        }
        if cx.global::<T3>().listing.is_some() {
            // Ready before a thread is clicked: a chat needs the program.
            self.locate_chat_program(cx);
        }
        self.retry_wanted_t3(now, cx);
        self.show_t3_focus(&scope, window, cx);
        let state = cx.global::<T3>();
        let notice = state.notice_wanted(self.core_terminals.t3_notice);
        if notice != self.core_terminals.t3_notice {
            self.core_terminals.t3_notice = notice;
            changed = true;
        }
        if changed {
            self.sync_core_views(cx);
            cx.notify();
        }
    }

    /// Takes a finished read. Whether the store or the notice changed.
    fn take_t3_read(&mut self, found: Found, scope: &Scope, cx: &mut Context<Self>) -> bool {
        // Just signed in: say what the first list holds.
        if let Found::Listed(listing) = &found
            && std::mem::take(&mut cx.global_mut::<T3>().announce)
        {
            let text = fl!(
                "core-terminals-t3-imported",
                threads = listing.shell.threads.len(),
                projects = listing.shell.projects.len()
            );
            self.show_flash(Flash::success(text), cx);
        }
        let state = cx.global_mut::<T3>();
        let was_unpaired = state.unpaired;
        match found {
            Found::NoServer => {
                state.listing = None;
                state.unpaired = false;
            }
            Found::Unpaired {
                environment,
                revoked,
            } => {
                tracing::debug!(environment, revoked, "T3 Code answers, not signed in");
                state.found_unpaired(revoked);
            }
            Found::Listed(listing) => {
                state.listing = Some(listing);
                state.unpaired = false;
            }
            // Kept as last read: a slow server says nothing of its threads.
            Found::Failed(error) => {
                tracing::debug!(%error, "Could not read T3 Code's threads");
                return false;
            }
        }
        let spaces = (state.listing.as_ref()).map(project).unwrap_or_default();
        let unchanged = match &state.mirrored {
            Some(mirrored) => *mirrored == spaces,
            None => spaces.spaces.is_empty(),
        };
        let unpaired_changed = was_unpaired != state.unpaired;
        if unchanged || !cx.has_global::<Store>() {
            return unpaired_changed;
        }
        cx.global_mut::<T3>().mirrored = Some(spaces.clone());
        Store::update(cx, |store| store.mirror_t3(scope, &spaces)) || unpaired_changed
    }

    /// Opens the thread this window asked for once the chat program is
    /// found and the core answers, or says it could not after [`WANT_FOR`].
    fn retry_wanted_t3(&mut self, now: Instant, cx: &mut Context<Self>) {
        let me = cx.entity_id();
        let Some((_, thread, since)) =
            (cx.global::<T3>().wanted.clone()).filter(|(asker, _, _)| *asker == me)
        else {
            return;
        };
        let ready = self.chats.program.found().is_ok()
            && self.core_terminals.backend_of(&Host::Local).is_some();
        if ready {
            cx.global_mut::<T3>().wanted = None;
            self.open_t3_thread(&format!("{PANE_PREFIX}{thread}"), cx);
        } else if now.saturating_duration_since(since) >= WANT_FOR
            || matches!(self.chats.program, Program::Missing)
        {
            cx.global_mut::<T3>().wanted = None;
            tracing::warn!("Gave up opening a T3 Code thread: no chat program or core");
            self.show_flash(Flash::warning(fl!("core-terminals-t3-open-failed")), cx);
        }
    }

    /// Shows the tab of a thread just opened once the mirror holds it, in
    /// the window that opened it.
    fn show_t3_focus(&mut self, scope: &Scope, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity_id();
        let Some((_, space, terminal)) =
            (cx.global::<T3>().focus.clone()).filter(|(asker, _, _)| *asker == me)
        else {
            return;
        };
        let tab = cx.try_global::<Store>().and_then(|store| {
            (store.in_scope(scope))
                .find(|tab| tab.space.as_deref() == Some(space.as_str()))
                .map(|tab| tab.id)
        });
        if let Some(tab) = tab {
            cx.global_mut::<T3>().focus = None;
            self.sync_core_views(cx);
            self.show_core_pane(tab, &terminal, window, cx);
        }
    }

    /// This computer's threads, as agents of their projects' workspaces in
    /// `session`, unless a chat of theirs reports one.
    pub(super) fn add_t3_agents(session: &mut Session, cx: &App) {
        let Some(listing) = cx.try_global::<T3>().and_then(|t3| t3.listing.as_ref()) else {
            return;
        };
        let agents = agents(listing, session);
        session.agents.extend(agents);
    }

    /// Opens the thread an agent row names by `pane`, starting its chat in
    /// a tab of its project's workspace. Whether `pane` named a thread.
    pub(crate) fn open_t3_thread(&mut self, pane: &str, cx: &mut Context<Self>) -> bool {
        let Some(thread) = pane.strip_prefix(PANE_PREFIX) else {
            return false;
        };
        if cx.try_global::<T3>().is_none_or(|t3| t3.opening.is_some()) {
            return true;
        }
        let Some(listing) = cx.try_global::<T3>().and_then(|t3| t3.listing.clone()) else {
            return true;
        };
        let Some(summary) = listing.shell.threads.get(thread) else {
            return true;
        };
        let me = cx.entity_id();
        if let Some(terminal) = listing.opened.get(thread) {
            // Its chat runs already: show its tab, back if it was closed.
            let id = t3_id(&listing.environment, thread);
            self.reveal_t3_tab(&id, cx);
            cx.global_mut::<T3>().focus = Some((me, id, terminal.clone()));
            return true;
        }
        let title = crate::truncate::one_line(&summary.title, 64);
        let opening = Flash::hint(fl!("core-terminals-t3-opening", title = title));
        let no_core = self.core_terminals.backend_of(&Host::Local).is_none();
        if no_core || matches!(self.chats.program, Program::Unknown | Program::Looking) {
            // Opened once both are ready (`retry_wanted_t3`).
            self.locate_chat_program(cx);
            if no_core && let Some(hub) = self.core_hub(&Host::Local) {
                hub.connect(Start::IfMissing);
            }
            cx.global_mut::<T3>().wanted = Some((me, thread.to_owned(), Instant::now()));
            self.show_flash(opening, cx);
            return true;
        }
        let started = self.t3_chat_spawn(&listing, summary).and_then(|spawn| {
            let core = self.core_terminals.backend_of(&Host::Local).cloned()?;
            worker::send_start(core, spawn)
        });
        match started {
            Some(started) => {
                cx.global_mut::<T3>().opening = Some((me, thread.to_owned(), started));
                self.show_flash(opening, cx);
            }
            None => self.show_flash(Flash::warning(fl!("core-terminals-t3-open-failed")), cx),
        }
        true
    }

    /// Shows the thread tab `id` again if the user closed it: closing hides
    /// it while T3 lists it, and its chat runs on.
    fn reveal_t3_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = self.core_host() else {
            return;
        };
        let scope = scope(&self.endpoints[index]);
        let Some(spaces) = cx.global::<T3>().mirrored.clone() else {
            return;
        };
        if cx.has_global::<Store>()
            && Store::update(cx, |store| {
                store.reveal_external(&scope, id) && store.mirror_t3(&scope, &spaces)
            })
        {
            self.sync_core_views(cx);
        }
    }

    /// The chat that follows `thread`, in its project's folder.
    fn t3_chat_spawn(&self, listing: &Listing, thread: &ThreadSummary) -> Option<Spawn> {
        if !self.config.features.acp_chats {
            return None;
        }
        let program = self.chats.program.found().ok()?;
        let token = worker::token_file()?;
        let cwd = (listing.shell.projects.get(&thread.project_id))
            .map(|project| std::path::PathBuf::from(&project.workspace_root));
        let endpoint = EndpointId::random().to_string();
        Some(Spawn {
            argv: vec![
                program.to_string_lossy().into_owned(),
                "t3".into(),
                thread.id.clone(),
                "--token-file".into(),
                token.to_string_lossy().into_owned(),
                "--endpoint".into(),
                endpoint.clone(),
            ],
            cwd,
            labels: [
                (TOKEN.to_owned(), endpoint),
                (
                    worker::THREAD_LABEL.to_owned(),
                    format!("{}/{}", listing.environment, thread.id),
                ),
            ]
            .into(),
            // No name: herdr-core takes only short slugs, and the tab shows
            // the thread's title.
            ..Spawn::default()
        })
    }

    /// Signs in to the server found on this computer, as the user asked.
    pub(crate) fn connect_t3(&mut self, cx: &mut Context<Self>) {
        let state = cx.global::<T3>();
        if state.pairing.is_some() {
            return;
        }
        let Some(token_file) = worker::token_file() else {
            return;
        };
        cx.global_mut::<T3>().pairing = worker::send_pair(token_file);
        cx.notify();
    }

    /// Puts the sign-in notice away until the app starts again.
    pub(crate) fn dismiss_t3(&mut self, cx: &mut Context<Self>) {
        cx.global_mut::<T3>().dismissed = true;
        self.core_terminals.t3_notice = false;
        cx.notify();
    }
}

/// The answer `receiver` holds, if it finished, or `lost` when its worker
/// ended without one; `receiver` is emptied either way once it does.
fn take<T>(receiver: &mut Option<Receiver<T>>, lost: impl FnOnce() -> T) -> Option<T> {
    let answer = match receiver.as_ref()?.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => lost(),
    };
    *receiver = None;
    Some(answer)
}

fn lost_worker<T>() -> Result<T, String> {
    Err("the worker ended".to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

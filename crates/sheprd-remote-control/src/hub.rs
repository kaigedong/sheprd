//! Everything the server shows comes through here: the local Herdr daemon's
//! layout ([`daemon`], [`layout`]) and one shared connection per chat pane
//! ([`chat`]). Chats are only ever reached at the address their endpoint id
//! derives, in this user's private directory, never at a path read from
//! daemon data: the same trust boundary as Sheprd's chat views.

mod api;
mod attach;
mod chat;
pub(crate) mod chat_title;
mod convert;
mod core;
mod daemon;
mod launcher;
pub(crate) use launcher::Continuation;
mod layout;
mod new_workspace;
mod observed;
mod recency;
pub(crate) mod row_summary;
mod sessions;
#[cfg(feature = "tmux")]
mod tmux;
mod wake;

pub(crate) use api::ApiMethod;
pub(crate) use attach::TermHold;
pub(crate) use chat::{Chat, Event, Summary, View};
pub(crate) use convert::Error as ConvertError;
#[cfg(test)]
pub(crate) use core::project_spaces;
pub(crate) use core::{Keeper, TabRef, arrangeable, backend_tabs, herdr_app_space};
pub(crate) use launcher::Launcher;
pub(crate) use layout::{
    Chat as ChatRow, Job, Layout, Terminal, TerminalAgent, TerminalPane, Workspace,
};
pub(crate) use new_workspace::NewWorkspace;
pub(crate) use observed::observable;
pub(crate) use row_summary::RowSummary;
pub(crate) use sessions::{split_id as split_workspace_id, wsl_distribution};

use serde_json::{Value, json};
use sheprd_chat_protocol::{Agent, Command, EndpointId, Rejection};
use sheprd_client::ConnectTarget;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, atomic::AtomicBool},
    time::Duration,
};
use tokio::sync::{broadcast, watch};

pub(crate) type Result<T> = std::result::Result<T, Error>;

/// Steps of every chat queued for the push notifier.
const ALL_QUEUE: usize = 4096;

/// How often a listed chat is checked for its link, which [`Hub::follow`]
/// makes on the same layout change without signalling.
const LINK_CHECK: Duration = Duration::from_millis(50);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("too many requests are waiting")]
    Busy,
    #[error("the chat program cannot be reached")]
    ChatUnavailable,
    #[error(transparent)]
    Convert(#[from] convert::Error),
    #[error(transparent)]
    Core(#[from] core::Error),
    #[error("Herdr refused: {0}")]
    Daemon(String),
    #[error("Herdr is not running on this computer")]
    NotConnected,
    #[error(transparent)]
    Observed(#[from] observed::Error),
    #[error("sheprd-acp was not found beside sheprd-remote-control or on PATH")]
    ProgramMissing,
    #[error(transparent)]
    Request(#[from] sheprd_client::Error),
    #[error("Herdr's answer did not have the expected shape")]
    Response,
    #[error(
        "new work here starts in Herdr 2, which has no Herdr 1 sessions; start it from a Herdr 2 workspace"
    )]
    SessionOnHerdr2,
    #[error("Herdr did not answer in time")]
    Timeout,
    #[cfg(feature = "tmux")]
    #[error(transparent)]
    Tmux(#[from] sheprd_tmux::Error),
    #[cfg(feature = "tmux")]
    #[error("This action requires a terminal view on the tmux host")]
    TmuxAction,
    #[cfg(feature = "tmux")]
    #[error("Open Sheprd on this computer once to give this tmux terminal a tab, then try again")]
    TmuxUnkept,
    #[error("no such chat")]
    UnknownChat,
    #[error("no such workspace")]
    UnknownWorkspace,
    #[error("chats cannot start inside WSL from here; open a terminal tab and start it there")]
    WslChat,
    // keep-sorted end
}

/// A workspace [`Hub::create_workspace`] opened, and the pane its chat
/// starts in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CreatedWorkspace {
    pub(crate) pane: String,
    pub(crate) workspace: String,
}

pub(crate) struct Hub {
    /// Owns the worker that projects the layout; dropping it disconnects.
    _daemon: daemon::Daemon,
    all: broadcast::Sender<(String, Event)>,
    api: api::Api,
    /// Whether the chat program lets chats switch agents, as last asked.
    asked: launcher::Asked,
    /// Where chat sockets live; `None` resolves from the environment.
    chat_dir: Option<PathBuf>,
    chats: Mutex<HashMap<String, (EndpointId, Arc<Chat>)>>,
    core: Option<Arc<core::Source>>,
    /// Where agents keep their own records, such as Claude Code's sessions;
    /// `None` is this user's home. Tests point it at a fixture.
    home: Option<PathBuf>,
    layout: watch::Receiver<Arc<Layout>>,
    /// Terminal agents moving into chats now.
    moving: convert::Moving,
    /// Terminal agents' conversations phones read as chats now.
    observed: observed::Observed,
    /// The primary session's own layout, to tell whether it answers.
    primary: watch::Receiver<Arc<Layout>>,
    program: Option<PathBuf>,
    /// Whether a missing program is looked for again as a chat starts: one
    /// installed after the daemon started (pairing again copies one) works
    /// without restarting it. Tests leave it off.
    search_program: bool,
    sessions: Arc<sessions::Sessions>,
    /// Held while this machine's core starts, so phones start one at most;
    /// when the last start failed.
    waking: tokio::sync::Mutex<Option<std::time::Instant>>,
    /// Where new checkouts go for work on a core.
    worktrees: Option<PathBuf>,
}

impl Hub {
    /// Connects to the local daemon at `socket` (discovered when `None`)
    /// and every other running Herdr 1 session of this user, and keeps chat
    /// connections, found in `chat_dir`, in step with their layout, and the
    /// distributions saved in `wsl_catalog`. Must run inside a Tokio runtime.
    pub(crate) fn start(
        socket: Option<PathBuf>,
        chat_dir: Option<PathBuf>,
        wsl_catalog: Option<PathBuf>,
        core_endpoint: crate::core_target::CoreTarget,
        state_dir: &Path,
    ) -> std::io::Result<Arc<Self>> {
        let (sender, layout) = watch::channel(Arc::new(Layout::default()));
        let api = api::Api::new(socket.clone());
        let primary_socket = socket
            .clone()
            .or_else(|| ConnectTarget::Local.socket_path().ok());
        let target = socket.map_or(ConnectTarget::Local, ConnectTarget::Socket);
        let (daemon_sender, daemon_layout) = watch::channel(Arc::new(Layout::default()));
        let daemon = daemon::Daemon::start(
            daemon_sender,
            target.clone(),
            primary_socket.as_deref().and_then(sessions::session_name),
        )?;
        let (core_sender, core_layout) = watch::channel(Arc::new(Layout::default()));
        let sessions = sessions::Sessions::start(primary_socket, wsl_catalog);
        let core = core::Source::start(
            core_sender,
            &target,
            core_endpoint,
            state_dir,
            sessions.clone(),
        )?;
        let (base_sender, base_layout) = watch::channel(Arc::new(Layout::default()));
        tokio::spawn(core::merge_sources(
            base_sender,
            daemon_layout.clone(),
            core_layout,
        ));
        #[cfg(feature = "tmux")]
        let base_layout = tmux::with_chats(base_layout, &target, state_dir, sessions.clone());
        tokio::spawn(sessions::merge_sources(
            sender,
            base_layout,
            sessions.clone(),
        ));
        let (all, _) = broadcast::channel(ALL_QUEUE);
        let hub = Arc::new(Self {
            _daemon: daemon,
            all,
            api,
            asked: launcher::Asked::default(),
            chat_dir,
            chats: Mutex::new(HashMap::new()),
            core: Some(core),
            home: None,
            layout,
            moving: convert::Moving::default(),
            observed: observed::Observed::default(),
            primary: daemon_layout,
            program: locate_program(),
            search_program: true,
            sessions,
            waking: tokio::sync::Mutex::default(),
            worktrees: core::worktree::root(),
        });
        // A daemon started from a copy of its binary finds no program, and
        // only a phone creating work would ever find out.
        match hub.program() {
            Some(program) => tracing::info!(program = %program.display(), "Chat program found"),
            None => tracing::warn!("{}", Error::ProgramMissing),
        }
        let follower = hub.clone();
        tokio::spawn(async move { follower.follow().await });
        tokio::spawn(hub.clone().follow_observed_sessions());
        Ok(hub)
    }

    /// The `sheprd-acp` chats start with, when one is found.
    pub(crate) fn program(&self) -> Option<PathBuf> {
        self.program
            .clone()
            .or_else(|| self.search_program.then(locate_program).flatten())
    }

    /// A hub showing `layout` that never connects to a daemon or a chat,
    /// for tests that must not reach a real Herdr.
    #[cfg(test)]
    pub(crate) fn offline(layout: Layout) -> Arc<Self> {
        Arc::new(Self::offline_in(layout, None, None))
    }

    /// An offline hub whose API calls go to the socket beside
    /// `client_socket`, for tests that answer them themselves.
    #[cfg(all(test, unix))]
    pub(crate) fn offline_with_api(layout: Layout, client_socket: PathBuf) -> Arc<Self> {
        Arc::new(Self::offline_in(layout, None, Some(client_socket)))
    }

    /// An offline hub that connects to the chats of `layout` in `chat_dir`,
    /// for tests that serve a chat program of their own.
    #[cfg(all(test, unix))]
    pub(crate) fn offline_with_chats(layout: Layout, chat_dir: PathBuf) -> Arc<Self> {
        let hub = Self::offline_in(layout, Some(chat_dir), None);
        hub.reconcile(&hub.layout());
        Arc::new(hub)
    }

    /// An offline hub whose primary does not answer, beside one session
    /// `name` listing `layout` whose API calls go to the socket beside
    /// `client_socket`.
    #[cfg(all(test, unix))]
    pub(crate) fn offline_with_session(
        layout: Layout,
        name: &str,
        client_socket: PathBuf,
    ) -> Arc<Self> {
        let merged = sessions::merge(
            &Layout::default(),
            &[(name.to_owned(), Arc::new(layout.clone()))],
        );
        let mut hub = Self::offline_in(merged, None, None);
        hub.primary = watch::channel(Arc::new(Layout::default())).1;
        hub.sessions = sessions::Sessions::offline_with(name, layout, client_socket);
        Arc::new(hub)
    }

    #[cfg(test)]
    fn offline_in(
        layout: Layout,
        chat_dir: Option<PathBuf>,
        client_socket: Option<PathBuf>,
    ) -> Self {
        let (sender, receiver) = watch::channel(Arc::new(layout));
        let (all, _) = broadcast::channel(ALL_QUEUE);
        Self {
            _daemon: daemon::Daemon::offline(sender),
            all,
            // No socket answers there unless a test serves one, so a request
            // fails rather than reach a real Herdr.
            api: api::Api::new(Some(
                client_socket.unwrap_or_else(|| PathBuf::from("/nonexistent/herdr-client.sock")),
            )),
            asked: launcher::Asked::default(),
            chat_dir,
            chats: Mutex::new(HashMap::new()),
            core: None,
            home: None,
            moving: convert::Moving::default(),
            observed: observed::Observed::default(),
            primary: receiver.clone(),
            layout: receiver,
            program: None,
            search_program: false,
            sessions: sessions::Sessions::offline(),
            waking: tokio::sync::Mutex::default(),
            worktrees: None,
        }
    }

    pub(crate) fn layout(&self) -> Arc<Layout> {
        self.layout.borrow().clone()
    }

    /// Where checkout work for a workspace runs: its named Herdr session
    /// when present, else this hub's primary endpoint.
    pub(crate) fn workspace_target(&self, session: Option<&str>) -> ConnectTarget {
        session
            .and_then(|name| self.sessions.get(name))
            .map(|session| session.api.target())
            .unwrap_or_else(|| self.api.target())
    }

    pub(crate) fn watch_layout(&self) -> watch::Receiver<Arc<Layout>> {
        self.layout.clone()
    }

    /// The primary Herdr 1 session's own layout, whose boot favorites follow.
    pub(crate) fn watch_primary(&self) -> watch::Receiver<Arc<Layout>> {
        self.primary.clone()
    }

    /// Every step of every chat, tagged with its pane.
    pub(crate) fn subscribe_all(&self) -> broadcast::Receiver<(String, Event)> {
        self.all.subscribe()
    }

    pub(crate) fn chat(&self, pane: &str) -> Option<Arc<Chat>> {
        self.chats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(pane)
            .map(|(_, chat)| chat.clone())
    }

    pub(crate) fn chat_with_endpoint(&self, pane: &str) -> Option<(EndpointId, Arc<Chat>)> {
        let chats = self.chats.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((endpoint, chat)) = chats.get(pane) {
            return Some((endpoint.clone(), chat.clone()));
        }
        let address = pane.strip_prefix("core:")?;
        if address.is_empty() {
            return None;
        }
        let core_key = self
            .core
            .as_deref()
            .and_then(|core| core.pane_id_for_address(address))
            .or_else(|| {
                self.layout()
                    .boot
                    .strip_prefix("core:")
                    .map(|boot| crate::control::favorites::core_pane(boot, address))
            })?;
        chats
            .get(&core_key)
            .map(|(endpoint, chat)| (endpoint.clone(), chat.clone()))
    }

    pub(crate) async fn command(&self, pane: &str, command: Command) -> Result<Option<Rejection>> {
        let chat = self.chat(pane).ok_or(Error::UnknownChat)?;
        chat.command(command).await
    }

    /// Opens a tab in `workspace` running a chat with `agent`, in `cwd` or
    /// the workspace's folder, as Sheprd's `chat new` does. Returns the
    /// new chat's pane id.
    pub(crate) async fn start_chat(
        &self,
        workspace: &str,
        agent: Agent,
        cwd: Option<&str>,
    ) -> Result<String> {
        self.continue_chat(workspace, agent, cwd, None).await
    }

    pub(crate) async fn continue_chat(
        &self,
        workspace: &str,
        agent: Agent,
        cwd: Option<&str>,
        continuation: Option<Continuation>,
    ) -> Result<String> {
        // The program here is this computer's: it cannot run in a
        // distribution, and its endpoint could not be reached there.
        if sessions::in_wsl(workspace) {
            return Err(Error::WslChat);
        }
        let mut launcher = self.launcher().await?;
        launcher.continuation = continuation;
        let layout = self.layout();
        let folder = layout
            .workspace(workspace)
            .ok_or(Error::UnknownWorkspace)?
            .cwd
            .clone();
        #[cfg(feature = "tmux")]
        if self.wants_tmux(Some(workspace)).await {
            let cwd = cwd.unwrap_or(&folder).to_owned();
            let workspace = workspace.to_owned();
            return tokio::task::spawn_blocking(move || {
                tmux::open_chat(agent, &launcher, &workspace, &cwd, &folder)
            })
            .await
            .map_err(|_| Error::NotConnected)?;
        }
        if let Some(core) = self.core_for_work().await? {
            let cwd = cwd.unwrap_or(&folder).to_owned();
            // Labelled for its workspace, so Sheprd puts it in a tab there.
            let workspace = workspace.to_owned();
            return on_core(move || {
                core.open_chat(agent, &launcher, &cwd, Some(place(&workspace, &folder)))
            })
            .await;
        }
        let response = self
            .call(
                ApiMethod::TabCreate,
                tab_params(workspace, cwd.unwrap_or(&folder), agent, &launcher.program),
            )
            .await?;
        let (_, pane) = created_tab(&response).ok_or(Error::Response)?;
        self.run_line(&pane, &command_line(&launcher, agent))
            .await?;
        Ok(pane)
    }

    /// Waits up to `limit` for the chat in `pane` to be listed and linked,
    /// so a phone can open it. Returns whether it got there.
    pub(crate) async fn chat_ready(&self, pane: &str, limit: Duration) -> bool {
        let mut layout = self.layout.clone();
        tokio::time::timeout(
            limit,
            chat_listed_and_linked(&mut layout, pane, || {
                self.chat(pane).is_some_and(|chat| chat.ready_to_open())
            }),
        )
        .await
        .is_ok()
    }

    /// Types `line` and Enter into `pane`, as Sheprd starts a chat.
    async fn run_line(&self, pane: &str, line: &str) -> Result<()> {
        self.call(
            ApiMethod::PaneSendInput,
            json!({"pane_id": pane, "text": line, "keys": ["Enter"]}),
        )
        .await?;
        Ok(())
    }

    /// The core new work goes to, while one answers.
    fn active_core(&self) -> Option<Arc<core::Source>> {
        self.core.clone().filter(|core| core.connected())
    }

    /// A new tab on the core for `workspace`'s folder, answered as Herdr
    /// answers one, once listed so a phone can open it. `None` when no
    /// core answers, or `workspace` is in WSL, and the tab is Herdr 1's to make.
    pub(crate) async fn new_core_tab(&self, workspace: &str) -> Result<Option<Value>> {
        // A core on this computer knows neither a distribution nor its paths.
        if sessions::in_wsl(workspace) {
            return Ok(None);
        }
        #[cfg(feature = "tmux")]
        if self.wants_tmux(Some(workspace)).await {
            return self.new_tmux_tab(workspace).await.map(Some);
        }
        let Some(core) = self.core_for_work().await? else {
            return Ok(None);
        };
        let cwd = self
            .layout()
            .workspace(workspace)
            .map_or_else(String::new, |workspace| workspace.cwd.clone());
        let workspace = workspace.to_owned();
        let pane = on_core(move || core.open_shell(&cwd, Some(place(&workspace, &cwd)))).await?;
        let mut layout = self.layout.clone();
        let listed = layout.wait_for(|layout| layout.terminal(&pane).is_some());
        // An unlisted tab is still made: the phone reloads and finds it.
        let _ = tokio::time::timeout(CORE_LISTING, listed).await;
        Ok(Some(json!({"pane": {"pane_id": pane}})))
    }

    /// A shell tab in `workspace`, on the core while one answers, as a
    /// phone's New Terminal opens one. Answers its pane.
    pub(crate) async fn new_terminal(&self, workspace: &str) -> Result<String> {
        if let Some(created) = self.new_core_tab(workspace).await? {
            return created["pane"]["pane_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or(Error::Response);
        }
        let response = self
            .call(
                ApiMethod::TabCreate,
                json!({"workspace_id": workspace, "focus": false}),
            )
            .await?;
        created_tab(&response)
            .map(|(_, pane)| pane)
            .ok_or(Error::Response)
    }

    /// Calls Herdr's public API, for the terminal views.
    pub(crate) async fn call(&self, method: ApiMethod, params: Value) -> Result<Value> {
        #[cfg(feature = "tmux")]
        if sessions::ID_KEYS.iter().any(|key| {
            params[key]
                .as_str()
                .is_some_and(|id| id.starts_with("tmux:"))
        }) {
            return self.tmux_call(method, params).await;
        }
        if core::owns(&params) {
            if !self.layout().connected {
                return Err(Error::NotConnected);
            }
            let core = self.core.clone().ok_or(core::Error::Disconnected)?;
            return tokio::task::spawn_blocking(move || core.call(method, &params))
                .await
                .map_err(|_| core::Error::Disconnected)?;
        }
        if let Some((session, params)) = self.session_for(method, &params)? {
            let mut answer = session.api.call(method, params).await?;
            sessions::prefix_answer(&mut answer, &session.name);
            return Ok(answer);
        }
        match self.api.call(method, params).await {
            Err(Error::NotConnected) if self.core.as_ref().is_some_and(|core| core.connected()) => {
                Err(core::Error::Unsupported.into())
            }
            result => result,
        }
    }

    /// A terminal pane's visible screen as text, for its row's preview. A
    /// Herdr 2 pane is read by its core, so these reads never hold a screen
    /// a phone needs to open a terminal; any other goes to `pane.read`.
    pub(crate) async fn screen_text(&self, pane: &str) -> Result<String> {
        let params = json!({"pane_id": pane, "source": "visible", "format": "ansi"});
        if core::owns(&params) {
            if !self.layout().connected {
                return Err(Error::NotConnected);
            }
            let core = self.core.clone().ok_or(core::Error::Disconnected)?;
            let pane = pane.to_owned();
            return tokio::task::spawn_blocking(move || core.screen_text(&pane))
                .await
                .map_err(|_| core::Error::Disconnected)?;
        }
        let answer = self.call(ApiMethod::PaneRead, params).await?;
        Ok(answer["read"]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned())
    }

    /// [`Hub::call`] for a request whose ids do not say where it goes, such
    /// as a new workspace: to the session this daemon follows by `session`'s
    /// name, else as `call` sends it. The primary's own name is not among
    /// those followed, so it goes to the primary.
    pub(crate) async fn call_in(
        &self,
        session: Option<&str>,
        method: ApiMethod,
        params: Value,
    ) -> Result<Value> {
        let Some(session) = session.and_then(|name| self.sessions.get(name)) else {
            return self.call(method, params).await;
        };
        let mut answer = session.api.call(method, params).await?;
        sessions::prefix_answer(&mut answer, &session.name);
        Ok(answer)
    }

    /// Where `path`, a file on this computer, is for the program in `pane`
    /// when that pane is in a WSL distribution; `None` when it is not, and
    /// the path reads the same there.
    pub(crate) async fn wsl_path(&self, pane: &str, path: &Path) -> Result<Option<String>> {
        if !sessions::in_wsl(pane) {
            return Ok(None);
        }
        let (name, _) = sessions::owner(&json!({"pane_id": pane}))?.ok_or(Error::Response)?;
        let session = self.sessions.get(&name).ok_or(Error::NotConnected)?;
        let ConnectTarget::Wsl { distro, .. } = session.api.target() else {
            return Ok(None);
        };
        let path = path.to_owned();
        let mut paths = tokio::task::spawn_blocking(move || {
            sheprd_client::wsl_paths(&distro, &[path], &AtomicBool::new(false))
        })
        .await
        .map_err(|_| Error::NotConnected)??;
        paths.pop().map(Some).ok_or(Error::Response)
    }

    /// The named session a request is for, with its ids as that session
    /// knows them; `None` for the primary.
    fn session_for(
        &self,
        method: ApiMethod,
        params: &Value,
    ) -> Result<Option<(Arc<sessions::Session>, Value)>> {
        if let Some((name, params)) = sessions::owner(params)? {
            let session = self.sessions.get(&name).ok_or(Error::NotConnected)?;
            return Ok(Some((session, params)));
        }
        // A new workspace has no id to route by: it goes to the primary, or
        // to a session when only sessions answer.
        if method == ApiMethod::WorkspaceCreate && !self.primary.borrow().connected {
            return Ok(self
                .sessions
                .first_connected()
                .map(|session| (session, params.clone())));
        }
        Ok(None)
    }

    /// Starts connections for new chat panes and closes those whose pane
    /// went away or whose program changed.
    async fn follow(self: Arc<Self>) {
        let mut layout = self.layout.clone();
        loop {
            let current = layout.borrow_and_update().clone();
            self.reconcile(&current);
            if layout.changed().await.is_err() {
                return;
            }
        }
    }

    fn reconcile(&self, layout: &Layout) {
        self.observed.retain(|pane| self.observable(pane));
        let mut chats = self.chats.lock().unwrap_or_else(PoisonError::into_inner);
        chats.retain(|pane, (endpoint, chat)| {
            let keep = layout
                .chat(pane)
                .is_some_and(|(_, current)| &current.endpoint == endpoint);
            if !keep {
                chat.close();
            }
            keep
        });
        for chat in layout.chats() {
            if chats.contains_key(&chat.pane) {
                continue;
            }
            let address = match (&self.chat_dir, cfg!(windows)) {
                // Windows chats listen on named pipes, not in a folder.
                (Some(dir), false) => {
                    Some(sheprd_chat_protocol::endpoint_path(dir, &chat.endpoint))
                }
                _ => sheprd_chat_protocol::endpoint_address(&chat.endpoint),
            };
            let Some(address) = address else {
                continue;
            };
            if let Ok(link) = Chat::start(chat.pane.clone(), address, self.all.clone()) {
                chats.insert(chat.pane.clone(), (chat.endpoint.clone(), link));
            }
        }
    }
}

/// The environment variable the typed line runs the program from, as in
/// Sheprd.
const PROGRAM_ENV: &str = "HERDR_ACP";
/// How long a new core tab waits to be listed: a few of the core's polls.
const CORE_LISTING: Duration = Duration::from_secs(2);
const PROGRAM: &str = if cfg!(windows) {
    "herdr-acp.exe"
} else {
    "herdr-acp"
};

/// The `herdr-acp` beside this executable (the app bundle ships both, and
/// pairing puts one beside the daemon on a host), else where Sheprd looks
/// for one on an SSH host (`~/.herdr/bin`, `~/.cargo/bin`, `~/.local/bin`:
/// a service's `PATH` often lacks them), else the first on `PATH`.
fn locate_program() -> Option<PathBuf> {
    let renamed = PROGRAM.replacen("herdr-", "sheprd-", 1);
    [renamed.as_str(), PROGRAM].into_iter().find_map(locate)
}

/// The first runnable `program` where [`program_dirs`] looks.
fn locate(program: &str) -> Option<PathBuf> {
    locate_on(program, std::env::var_os("PATH").as_deref())
}

/// [`locate`] with `path` searched in place of this process's `PATH`.
fn locate_on(program: &str, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    program_dirs(exe.as_deref(), home.as_deref(), path)
        .into_iter()
        .map(|dir| dir.join(program))
        .find(|candidate| runnable(candidate))
}

/// Whether `path` is a file this user may run: one left without the
/// execute bit must not hide a working copy further on.
fn runnable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// Where a chat program is looked for, in order. Only absolute folders: a
/// relative one would depend on where the daemon was started.
fn program_dirs(
    exe: Option<&Path>,
    home: Option<&Path>,
    path: Option<&std::ffi::OsStr>,
) -> Vec<PathBuf> {
    let beside = exe.and_then(Path::parent).map(Path::to_path_buf);
    let home = home
        .filter(|home| home.is_absolute())
        .into_iter()
        .flat_map(|home| [".herdr/bin", ".cargo/bin", ".local/bin"].map(|dir| home.join(dir)));
    let path = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| dir.is_absolute());
    beside.into_iter().chain(home).chain(path).collect()
}

/// Where new work in the phone-facing `workspace` goes, as its labels name
/// it: its own id, and its Herdr 1 session when it is a named one's. A
/// phone's new workspace Sheprd keeps none for yet is its `folder`, so more
/// work there joins the workspace Sheprd keeps for it.
fn place<'a>(workspace: &'a str, folder: &'a str) -> core::Place<'a> {
    #[cfg(feature = "tmux")]
    let new = core::is_new_workspace(workspace) || tmux::is_new_workspace(workspace);
    #[cfg(not(feature = "tmux"))]
    let new = core::is_new_workspace(workspace);
    if new {
        return core::Place::New {
            cwd: folder,
            title: None,
        };
    }
    let (session, id) = sessions::split_id(workspace);
    core::Place::Workspace(sheprd_session::Labelled { id, session })
}

/// Runs blocking core work off the runtime.
async fn on_core<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::from(core::Error::Disconnected))?
}

fn tab_params(workspace: &str, cwd: &str, agent: Agent, program: &Path) -> Value {
    json!({
        "workspace_id": workspace,
        "label": agent.display_name(),
        "focus": false,
        "cwd": cwd,
        "env": { PROGRAM_ENV: program.to_string_lossy() },
    })
}

/// The tab and root pane a `tab_created` answer names.
fn created_tab(result: &Value) -> Option<(String, String)> {
    let id = |value: &Value| {
        value
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    (result["type"] == "tab_created").then_some(())?;
    Some((
        id(&result["tab"]["tab_id"])?,
        id(&result["root_pane"]["pane_id"])?,
    ))
}

/// Returns once `layout` lists the chat in `pane` and `linked` says its
/// connection is up; the caller bounds the wait.
async fn chat_listed_and_linked(
    layout: &mut watch::Receiver<Arc<Layout>>,
    pane: &str,
    linked: impl Fn() -> bool,
) {
    loop {
        let listed = layout.borrow_and_update().chat(pane).is_some();
        if listed && linked() {
            return;
        }
        if listed {
            tokio::time::sleep(LINK_CHECK).await;
        } else if layout.changed().await.is_err() {
            // The daemon watcher is gone, so the chat never appears.
            std::future::pending::<()>().await;
        }
    }
}

/// The line typed into a new chat tab, the same as Sheprd types: the
/// program comes from the tab's environment, so nothing typed depends on
/// where it is installed.
fn command_line(launcher: &Launcher, agent: Agent) -> String {
    if cfg!(windows) {
        let args = launcher.words(agent, powershell_quote);
        format!("& $env:{PROGRAM_ENV} {args}")
    } else {
        // `sh` reads the words, and the pane's shell the whole script.
        let args = launcher.words(agent, sheprd_client::shell_quote);
        let script = format!("exec \"${PROGRAM_ENV}\" {args}");
        format!(" sh -c {}", sheprd_client::shell_quote(&script))
    }
}

fn powershell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "''"))
}

/// The line for a pane made without the program in its environment.
fn direct_command_line(launcher: &Launcher, agent: Agent) -> String {
    let program = launcher.program.to_string_lossy();
    if cfg!(windows) {
        let args = launcher.words(agent, powershell_quote);
        format!("& {} {args}", powershell_quote(&program))
    } else {
        let args = launcher.words(agent, sheprd_client::shell_quote);
        format!(" {} {args}", sheprd_client::shell_quote(&program))
    }
}

/// Whether workspace `id` lives inside a WSL distribution, whose folders
/// this computer's own processes cannot read.
pub(crate) fn in_wsl(id: &str) -> bool {
    sessions::in_wsl(id)
}

/// The terminal backend that runs `pane`, from the namespace its id is in:
/// tmux's and Herdr 2's panes are prefixed, Herdr 1's are not.
pub(crate) fn pane_backend(pane: &str) -> sheprd_backend::TerminalBackend {
    use sheprd_backend::TerminalBackend;
    if pane.starts_with("tmux:") {
        TerminalBackend::Tmux
    } else if Hub::is_core_pane(pane) {
        TerminalBackend::Core
    } else {
        TerminalBackend::Herdr
    }
}

/// A terminal row, for other modules' tests.
#[cfg(test)]
pub(crate) fn layout_terminal(tab: &str, label: &str) -> Terminal {
    Terminal {
        tab: tab.into(),
        label: label.into(),
        cwd: None,
        panes: vec![TerminalPane {
            pane: format!("{tab}-p1"),
            label: None,
            cwd: None,
            focused: true,
            job: None,
        }],
        zoomed: false,
        agent: None,
        agents: Vec::new(),
        convert: None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

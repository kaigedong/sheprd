//! Where a new worktree lands: its shell, an agent the window starts in
//! that shell, or a chat with an agent. The new worktree dialog offers the
//! agents installed on the checkout's host, a chat for those `herdr-acp`
//! runs when chats can start there, and the last choice made is offered
//! first next time, in every window and across runs.

mod backend;
mod prompt;
mod remembered;

pub(crate) use prompt::Kept;
pub(crate) use remembered::Remembered;
#[cfg(test)]
use remembered::{Saved, parse};

use crate::{
    SheprdWindow,
    config::ChatAgents,
    i18n::{Localize, fl},
    teleport::{AgentKind, Host},
};
use gpui::{
    AnyElement, AppContext, Context, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, Toggled, Window, div, prelude::FluentBuilder,
    px, rgb,
};
use sheprd_chat_protocol::Agent;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// The width of each row's label, so both rows' tiles start at one edge.
const LINE_LABEL_WIDTH: f32 = 76.;

/// What a new worktree's first pane shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Landing {
    /// The shell Herdr opens in the checkout.
    #[default]
    Terminal,
    /// `kind`, started in that shell.
    Agent(AgentKind),
    /// A chat with the agent, `herdr-acp` started in that shell.
    Chat(Agent),
}

impl Landing {
    /// Its tile's key, unique among the tiles, its name and its icon.
    pub(crate) fn face(self) -> (String, String, &'static str) {
        match self {
            Self::Terminal => (
                "terminal".to_owned(),
                fl!("worktree-landing-shell"),
                "icons/terminal.svg",
            ),
            Self::Agent(kind) => (
                kind.name().to_owned(),
                kind.name().to_owned(),
                crate::icons::AgentIcon::from_identity(Some(kind.name())).path(),
            ),
            Self::Chat(agent) => (
                format!("chat-{}", agent.name()),
                fl!("worktree-landing-chat-agent", agent = agent.display_name()),
                crate::icons::AgentIcon::from_identity(Some(agent.name())).path(),
            ),
        }
    }

    fn agent(self) -> Option<AgentKind> {
        match self {
            Self::Terminal | Self::Chat(_) => None,
            Self::Agent(kind) => Some(kind),
        }
    }
}

/// The Herdr terminal agent corresponding to chat `agent`, if one exists.
fn terminal_agent(agent: Agent) -> Option<AgentKind> {
    match agent {
        Agent::Antigravity => Some(AgentKind::Antigravity),
        Agent::Claude => Some(AgentKind::Claude),
        Agent::Codex => Some(AgentKind::Codex),
        Agent::Copilot => Some(AgentKind::Copilot),
        Agent::Gemini | Agent::Muse => None,
        Agent::Kimi => Some(AgentKind::Kimi),
        Agent::Opencode => Some(AgentKind::Opencode),
        Agent::Pi => Some(AgentKind::Pi),
    }
}

/// The chat `herdr-acp` runs for `kind`, if it runs one.
pub(crate) fn chat_agent(kind: AgentKind) -> Option<Agent> {
    match kind {
        AgentKind::Antigravity => Some(Agent::Antigravity),
        AgentKind::Claude => Some(Agent::Claude),
        AgentKind::Codex => Some(Agent::Codex),
        AgentKind::Copilot => Some(Agent::Copilot),
        AgentKind::Kimi => Some(Agent::Kimi),
        AgentKind::Opencode => Some(Agent::Opencode),
        AgentKind::Pi => Some(Agent::Pi),
        _ => None,
    }
}

/// Non-fetcher binaries that show chat `agent` is installed on a host.
fn chat_binaries(agent: Agent) -> impl Iterator<Item = &'static str> {
    let native = terminal_agent(agent).map(AgentKind::binary);
    let acp = agent
        .candidates()
        .iter()
        .map(|(program, _)| *program)
        .filter(|program| *program != "npx");
    native.into_iter().chain(acp)
}

/// The dialog's landing rows: what is chosen, and the agents its host has.
pub(crate) struct Picker {
    pub(crate) chosen: Landing,
    /// Whether this window can start a chat on the host, so the chat row
    /// shows.
    chats: bool,
    /// The installed agents, in [`AgentKind::ALL`] order; `None` while the
    /// host is being looked at.
    installed: Option<Vec<AgentKind>>,
    /// Chat agents reported by `herdr-acp agents`, in [`Agent::ALL`] order;
    /// takes precedence over `installed_chats` when known.
    probed_chats: Option<Vec<Agent>>,
    /// Chat agents found by the dialog's host lookup, in [`Agent::ALL`]
    /// order, used until `probed_chats` answers.
    installed_chats: Option<Vec<Agent>>,
    /// `[chat] agents`: the chats offered among those the host has.
    allowed: ChatAgents,
    host: Host,
    /// Set when the dialog closes, ending a lookup still running.
    cancelled: Arc<AtomicBool>,
    /// What the agent is asked first, read from the dialog as it submits.
    pub(crate) prompt: Option<String>,
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Picker {
    /// A remembered chat, where no chat can start, lands in its agent's
    /// terminal instead.
    pub(crate) fn new(host: Host, chosen: Landing, chats: bool) -> Self {
        let mut picker = Self {
            chosen,
            chats,
            installed: None,
            probed_chats: None,
            installed_chats: None,
            allowed: ChatAgents::default(),
            host,
            cancelled: Arc::new(AtomicBool::new(false)),
            prompt: None,
        };
        picker.allow_chats(chats);
        picker
    }

    /// Offer only the chats `allowed` names for this host.
    pub(crate) fn allowing(mut self, allowed: ChatAgents) -> Self {
        self.allow(allowed);
        self
    }

    /// Follow a changed agent allowlist while the dialog is open. A chosen
    /// chat the list leaves out lands in the terminal at once, even before
    /// the host has answered which agents it has.
    pub(crate) fn allow(&mut self, allowed: ChatAgents) {
        self.allowed = allowed;
        self.reconcile_chosen();
    }

    fn available_chats(&self) -> Option<Vec<Agent>> {
        self.probed_chats
            .as_deref()
            .or(self.installed_chats.as_deref())
            .map(|agents| self.allowed.filter(agents))
    }

    fn reconcile_chosen(&mut self) {
        match self.chosen {
            Landing::Terminal => {}
            Landing::Agent(kind) => {
                if self
                    .installed
                    .as_ref()
                    .is_some_and(|installed| !installed.contains(&kind))
                {
                    self.chosen = Landing::Terminal;
                }
            }
            Landing::Chat(agent) => {
                if !self.chats {
                    self.chosen = terminal_agent(agent)
                        .filter(|kind| {
                            self.installed
                                .as_ref()
                                .is_none_or(|installed| installed.contains(kind))
                        })
                        .map_or(Landing::Terminal, Landing::Agent);
                } else if !self.allowed.allows(agent)
                    || self
                        .available_chats()
                        .is_some_and(|agents| !agents.contains(&agent))
                {
                    self.chosen = Landing::Terminal;
                }
            }
        }
    }

    /// Show or hide the chat row, as whether a chat can start changes while
    /// the dialog is open. A chosen chat that can no longer start lands in
    /// its agent's terminal, or the shell where the host lacks the agent.
    pub(crate) fn allow_chats(&mut self, chats: bool) {
        self.chats = chats;
        self.reconcile_chosen();
    }

    /// Whether the host is still being looked at.
    pub(crate) fn looking(&self) -> bool {
        self.installed.is_none()
    }

    /// Take the host's installed terminal agents, deriving their matching chat
    /// agents when no `herdr-acp agents` probe has answered.
    #[cfg(test)]
    pub(crate) fn offer(&mut self, installed: sheprd_client::Result<Vec<AgentKind>>) {
        let found = installed.map(|kinds| {
            let chats = Agent::ALL
                .iter()
                .copied()
                .filter(|agent| kinds.iter().any(|&kind| chat_agent(kind) == Some(*agent)))
                .collect();
            (kinds, chats)
        });
        self.offer_found(found);
    }

    /// Take the host's terminal and chat agents. One the host lacks cannot be
    /// chosen, so a remembered one that is missing lands in the terminal
    /// instead. A host that could not be looked at offers every agent rather
    /// than none; the start then reports one that is missing.
    pub(crate) fn offer_found(
        &mut self,
        found: sheprd_client::Result<(Vec<AgentKind>, Vec<Agent>)>,
    ) {
        let (installed, chats) = found.unwrap_or_else(|error| {
            tracing::warn!(%error, "Cannot look up the host's agents");
            (AgentKind::ALL.to_vec(), Agent::ALL.to_vec())
        });
        self.installed = Some(installed);
        self.installed_chats = Some(chats);
        self.reconcile_chosen();
    }

    /// Take the chat agents `herdr-acp agents` found on the host, in
    /// [`Agent::ALL`] order.
    pub(crate) fn offer_chats(&mut self, agents: Vec<Agent>) {
        self.probed_chats = Some(
            Agent::ALL
                .iter()
                .copied()
                .filter(|agent| agents.contains(agent))
                .collect(),
        );
        self.reconcile_chosen();
    }

    /// The landings to show, the terminal first. While the host is looked
    /// at, the chosen agent shows alone so the remembered pick is visible.
    pub(crate) fn offered(&self) -> Vec<Landing> {
        let agents = match &self.installed {
            Some(installed) => installed.clone(),
            None => self.chosen.agent().into_iter().collect(),
        };
        std::iter::once(Landing::Terminal)
            .chain(agents.into_iter().map(Landing::Agent))
            .collect()
    }

    /// The chats to show, in [`Agent::ALL`] order: every available chat agent
    /// on the host, none where no chat can start. While the host is looked at,
    /// a chosen chat shows alone.
    pub(crate) fn offered_chats(&self) -> Vec<Landing> {
        if !self.chats {
            return Vec::new();
        }
        match self.available_chats() {
            Some(agents) => agents.into_iter().map(Landing::Chat).collect(),
            None => match self.chosen {
                Landing::Chat(_) => vec![self.chosen],
                _ => Vec::new(),
            },
        }
    }

    /// Choose `landing` when it is offered.
    pub(crate) fn choose(&mut self, landing: Landing) -> bool {
        let offered = self.offered().contains(&landing) || self.offered_chats().contains(&landing);
        if offered {
            self.chosen = landing;
        }
        offered
    }
}

/// The terminal and chat agents installed on `host`.
fn installed_on(
    host: &Host,
    cancelled: &AtomicBool,
) -> sheprd_client::Result<(Vec<AgentKind>, Vec<Agent>)> {
    let mut binaries: Vec<&str> = AgentKind::ALL.map(AgentKind::binary).into_iter().collect();
    for agent in Agent::ALL {
        for binary in chat_binaries(*agent) {
            if !binaries.contains(&binary) {
                binaries.push(binary);
            }
        }
    }
    let found = host.installed_programs(&binaries, cancelled)?;
    let terminal = AgentKind::ALL
        .into_iter()
        .filter(|kind| found.iter().any(|binary| binary == kind.binary()))
        .collect();
    let chats = Agent::ALL
        .iter()
        .copied()
        .filter(|agent| chat_binaries(*agent).any(|bin| found.iter().any(|binary| binary == bin)))
        .collect();
    Ok((terminal, chats))
}

/// A Herdr agent name for `kind` that no other agent uses: Herdr's names
/// start with a lowercase letter and hold at most 32 lowercase letters,
/// digits, and dashes.
fn agent_name(kind: AgentKind) -> String {
    let hex = uuid::Uuid::new_v4().simple().to_string();
    format!("{}-{}", kind.name(), &hex[..8])
}

/// A new worktree's landing, kept by its background creation until the
/// daemon answers, which fences it to its connection and boot.
#[derive(Debug)]
pub(crate) struct Launch {
    pub(crate) landing: Landing,
    pub(crate) host: Host,
    /// What the agent is asked first, sent once it is ready.
    pub(crate) prompt: Option<String>,
}

impl Launch {
    /// `picker`'s choice. A shell has no agent to ask, so it keeps no prompt.
    pub(crate) fn new(picker: &Picker) -> Self {
        Self {
            landing: picker.chosen,
            host: picker.host.clone(),
            prompt: picker
                .prompt
                .clone()
                .filter(|_| picker.chosen != Landing::Terminal),
        }
    }
}

/// The `herdr` arguments that run `line` in `pane`, as Teleport launches
/// into a Herdr 1 pane.
pub(crate) fn chat_run_args<'a>(pane: &'a str, line: &'a str) -> [&'a str; 4] {
    ["pane", "run", pane, line]
}

/// The created checkout's root pane and its terminal, from the daemon's
/// `worktree_created` answer.
fn root_pane(response: &serde_json::Value) -> Option<(&str, Option<&str>)> {
    let result = &response["result"];
    if result["type"] != "worktree_created" {
        return None;
    }
    let pane = &result["root_pane"];
    let id = pane["pane_id"].as_str().filter(|id| !id.is_empty())?;
    Some((id, pane["terminal_id"].as_str().filter(|id| !id.is_empty())))
}

impl SheprdWindow {
    /// Re-select the captured destination only while its saved route is
    /// unchanged. A removed or edited device never falls back to Local.
    pub(crate) fn select_worktree_host(
        &mut self,
        endpoint: &str,
        target: &sheprd_client::ConnectTarget,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.worktree_host_scope(endpoint, target).is_none() {
            return false;
        }
        if self.endpoints[self.selected_endpoint].id != endpoint
            && !self.select_endpoint(endpoint, cx)
        {
            return false;
        }
        self.refresh_core_session(cx);
        true
    }

    /// The scope of the captured destination while its saved route is
    /// unchanged, without selecting it.
    pub(crate) fn worktree_host_scope(
        &self,
        endpoint: &str,
        target: &sheprd_client::ConnectTarget,
    ) -> Option<crate::browser::Scope> {
        self.endpoints
            .iter()
            .find(|known| known.id == endpoint && &known.connection.target == target)
            .map(crate::browser::scope)
    }

    /// Re-probe the destination without changing the window's active host.
    /// Dropping the old picker cancels its lookup and fences late results.
    pub(crate) fn refresh_worktree_landing_host(&mut self, cx: &mut Context<Self>) {
        if self.menu.worktree.is_none() || self.menu.dispatch.is_none() {
            return;
        }
        let Some(index) = self.worktree_host_index() else {
            return;
        };
        let Ok(host) = crate::teleport::host_for(&self.endpoints[index].connection.target) else {
            self.menu.landing = None;
            return;
        };
        if self
            .menu
            .landing
            .as_ref()
            .is_some_and(|picker| picker.host == host)
        {
            return;
        }
        let chosen = self
            .menu
            .landing
            .as_ref()
            .map_or_else(|| Remembered::landing(cx), |picker| picker.chosen);
        self.menu.landing = self.landing_on(index, chosen, cx);
    }

    fn landing_chats_at(&self, index: usize) -> bool {
        if index == self.selected_endpoint {
            self.may_start_chat()
        } else {
            self.config.features.acp_chats
                && (self.endpoints[index].connection.target.is_remote()
                    || self.chats.program != crate::chat::Program::Missing)
        }
    }

    /// The landing row for a new worktree on its initial destination, looking
    /// up its agents off the UI thread. `None` where the host cannot be
    /// scripted, so only its shell could be offered.
    pub(crate) fn open_landing(&mut self, cx: &mut Context<Self>) -> Option<Picker> {
        self.landing_on(self.worktree_host_index()?, Remembered::landing(cx), cx)
    }

    fn landing_on(
        &mut self,
        index: usize,
        chosen: Landing,
        cx: &mut Context<Self>,
    ) -> Option<Picker> {
        let selected = self.endpoints.get(index)?;
        if !cfg!(any(target_os = "linux", target_os = "macos")) {
            return None;
        }
        let host = crate::teleport::host_for(&selected.connection.target).ok()?;
        let host_key = (!host.is_local()).then(|| host.machine_identity());
        let allowed = self
            .config
            .chat
            .agents_for_host(host_key.as_deref())
            .clone();
        let mut picker =
            Picker::new(host.clone(), chosen, self.landing_chats_at(index)).allowing(allowed);
        if let Some(agents) = self.probed_chat_agents_at(index) {
            picker.offer_chats(agents);
        }
        if index == self.selected_endpoint {
            self.probe_chat_agents(cx);
        } else {
            if cfg!(test) {
                return Some(picker);
            }
            let id = selected.id.clone();
            self.probe_chat_agents_for(&id, false, cx);
        }
        let cancelled = picker.cancelled.clone();
        let lookup = cx.background_executor().spawn({
            let cancelled = cancelled.clone();
            async move { installed_on(&host, &cancelled) }
        });
        cx.spawn(async move |this, cx| {
            let result = lookup.await;
            let _ = this.update(cx, |this, cx| {
                this.with_worktree(|this| {
                    // Only the dialog that asked: a newer one has its own lookup.
                    if let Some(picker) = &mut this.menu.landing
                        && Arc::ptr_eq(&picker.cancelled, &cancelled)
                    {
                        picker.offer_found(result);
                        cx.notify();
                    }
                })
            });
        })
        .detach();
        Some(picker)
    }

    /// Brings the open dialog's chat row up to date with whether a chat can
    /// start, that host's agent allowlist, and which chat agents `herdr-acp
    /// agents` found on the host.
    pub(crate) fn refresh_landing_chats(&mut self) {
        self.with_worktree(Self::refresh_worktree_chats);
    }

    fn refresh_worktree_chats(&mut self) {
        let Some(index) = self.worktree_host_index() else {
            return;
        };
        let chats = self.landing_chats_at(index);
        let agents = self.probed_chat_agents_at(index);
        let allowed = self.menu.landing.as_ref().map(|picker| {
            let host_key = (!picker.host.is_local()).then(|| picker.host.machine_identity());
            self.config
                .chat
                .agents_for_host(host_key.as_deref())
                .clone()
        });
        if let Some(picker) = &mut self.menu.landing {
            if let Some(allowed) = allowed {
                picker.allow(allowed);
            }
            picker.allow_chats(chats);
            if let Some(agents) = agents {
                picker.offer_chats(agents);
            }
        }
    }

    /// Remember `launch`'s choice and start its agent in the created root
    /// pane off the UI thread, reporting a failure. A refused or unexpected
    /// answer created nothing to land in.
    pub(crate) fn land(
        &mut self,
        launch: Launch,
        response: &serde_json::Value,
        cx: &mut Context<Self>,
    ) {
        let Some((pane, terminal)) = root_pane(response) else {
            return;
        };
        self.land_in_pane(launch, pane, terminal, cx);
    }

    pub(crate) fn land_in_pane(
        &mut self,
        launch: Launch,
        pane: &str,
        terminal: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        Remembered::record(launch.landing, cx);
        if let Landing::Chat(agent) = launch.landing {
            return match launch.prompt {
                Some(prompt) => self.land_prompted_chat(launch.host, pane, agent, prompt, cx),
                None => self.land_chat(launch.host, pane, agent, cx),
            };
        }
        let Some(kind) = launch.landing.agent() else {
            return;
        };
        let (pane, terminal) = (pane.to_owned(), terminal.map(str::to_owned));
        let (host, prompt) = (launch.host, launch.prompt);
        let started = cx.background_executor().spawn(async move {
            let cancelled = AtomicBool::new(false);
            sheprd_orchestrator::actions::start_agent(
                &host,
                kind,
                &agent_name(kind),
                &pane,
                terminal.as_deref(),
                &cancelled,
            )?;
            if let Some(prompt) = prompt {
                let started = sheprd_remote::work::Started::Herdr1 { pane_id: pane };
                sheprd_remote::work::prompt(&host, &started, &prompt, &cancelled)?;
            }
            Ok::<_, crate::Error>(())
        });
        cx.spawn(async move |this, cx| {
            let Err(error) = started.await else {
                return;
            };
            tracing::warn!(%error, agent = kind.name(), "Cannot start the new worktree's agent");
            let _ = this.update(cx, |this, cx| {
                this.local_error = Some(fl!(
                    "worktree-landing-failed",
                    agent = kind.name(),
                    error = error.localize()
                ));
                cx.notify();
            });
        })
        .detach();
    }
}

impl SheprdWindow {
    /// Runs the line that starts a chat with `agent` in a new checkout's
    /// root pane on `host`, off the UI thread, reporting a failure. The
    /// shell stays when the chat quits, as for a chat's own tab.
    ///
    /// Herdr's API writes it, not this client's shell input: Herdr drops
    /// shell input for a pane the client does not view, and this client may
    /// not have switched to the new workspace yet, or ever, when the dialog
    /// closed first.
    pub(super) fn land_chat(
        &mut self,
        host: Host,
        pane: &str,
        agent: Agent,
        cx: &mut Context<Self>,
    ) {
        let line = match self.chat_line(agent) {
            Ok(line) => line,
            Err(error) => {
                // No chat reads a brief it was started with.
                if let Some(brief) = self.chats.brief.clone() {
                    cx.background_executor()
                        .spawn(async move { brief.discard() })
                        .detach();
                }
                let error = crate::Error::from(crate::chat::Error::from(error));
                tracing::warn!(%error, agent = agent.name(), "Cannot start the new worktree's chat");
                return self.land_failed(agent.display_name(), &error, cx);
            }
        };
        let pane = pane.to_owned();
        // A brief the chat never started to read is deleted with it.
        let brief = self.chats.brief.clone();
        let started = cx.background_executor().spawn(async move {
            let started = host.herdr_ok(
                crate::teleport::Step::Launch,
                &chat_run_args(&pane, &line),
                &AtomicBool::new(false),
            );
            if started.is_err()
                && let Some(brief) = brief
            {
                brief.discard();
            }
            started
        });
        cx.spawn(async move |this, cx| {
            let Err(error) = started.await else {
                return;
            };
            let error = crate::Error::from(error);
            tracing::warn!(%error, agent = agent.name(), "Cannot start the new worktree's chat");
            let _ = this.update(cx, |this, cx| {
                this.land_failed(agent.display_name(), &error, cx);
            });
        })
        .detach();
    }

    pub(super) fn land_failed(
        &mut self,
        agent: &str,
        error: &crate::Error,
        cx: &mut Context<Self>,
    ) {
        self.local_error = Some(fl!(
            "worktree-landing-failed",
            agent = agent,
            error = error.localize()
        ));
        cx.notify();
    }

    /// Land a checkout made for a workspace the app keeps for Herdr 2:
    /// remember the choice, then keep a workspace at `checkout` named for
    /// `label`, whose first tab is its shell, or the chosen agent typed into
    /// a herdr-core shell there by `sheprd_remote::work`, as fan-out and
    /// dispatch start theirs, so the shell stays when the agent ends.
    pub(crate) fn land_kept(
        &mut self,
        chosen: Option<Landing>,
        label: Option<String>,
        checkout: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.land_kept_asking(chosen, label, checkout, None, window, cx);
    }

    /// [`Self::land_kept`], a terminal agent asked `prompt` first once it
    /// is ready. A chat's prompt rides as its brief instead.
    pub(crate) fn land_kept_asking(
        &mut self,
        chosen: Option<Landing>,
        label: Option<String>,
        checkout: PathBuf,
        prompt: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(chosen) = chosen {
            Remembered::record(chosen, cx);
        }
        let label = label.unwrap_or_else(|| {
            checkout
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        });
        if let Some(Landing::Chat(agent)) = chosen {
            if let Err(error) = self.new_kept_chat_workspace(agent, Some(&label), checkout, cx) {
                tracing::warn!(%error, agent = agent.name(), "Cannot start the new worktree's chat");
                let error = crate::Error::from(crate::chat::Error::from(error));
                self.land_failed(agent.display_name(), &error, cx);
            }
            return;
        }
        let Some(kind) = chosen.and_then(Landing::agent) else {
            match self.kept_workspace_at(&checkout) {
                Some(id) => {
                    self.focus_kept_workspace(&id, cx);
                }
                None => self.new_kept_workspace(Some(&label), Some(checkout), cx),
            }
            return;
        };
        let endpoint = self.endpoints[self.selected_endpoint].id.clone();
        let target = self.endpoints[self.selected_endpoint]
            .connection
            .target
            .clone();
        let launch_target = target.clone();
        let path = checkout.to_string_lossy().into_owned();
        let started = cx.background_executor().spawn(async move {
            let host = sheprd_remote::work::host_for_kept(&launch_target)?;
            let worktree = sheprd_remote::work::Worktree {
                path,
                opened: sheprd_remote::work::Opened::Herdr2,
            };
            let agent = sheprd_remote::work::Agent {
                kind,
                name: &agent_name(kind),
                model: None,
                prompt: prompt.as_deref(),
            };
            let started = sheprd_remote::work::start_agent(
                &host,
                &worktree,
                &agent,
                &AtomicBool::new(false),
            )?;
            Ok::<_, crate::Error>(started)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = started.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !this.select_worktree_host(&endpoint, &target, cx) {
                    this.local_error = Some(crate::Error::StaleWorkspace.localize());
                    return;
                }
                let (started, error) = kept_start_outcome(result);
                if let Some(error) = error {
                    tracing::warn!(%error, agent = kind.name(), "Cannot start the new worktree's agent");
                    this.local_error = Some(fl!(
                        "worktree-landing-failed",
                        agent = kind.name(),
                        error = error.localize()
                    ));
                }
                match started {
                Some(sheprd_remote::work::Started::Herdr2 { terminal }) => {
                    let Ok(terminal) = sheprd_backend::TerminalId::new(terminal) else {
                        return;
                    };
                    let location = crate::browser::Location::core_terminal(
                        crate::core_terminals::panes::Panes::single(terminal),
                        false,
                    );
                    this.open_kept_workspace(Some(&label), &checkout, location, window, cx);
                }
                Some(sheprd_remote::work::Started::Herdr1 { .. }) => {}
                None => {
                    // The checkout is there; its shell still opens.
                    this.new_kept_workspace(Some(&label), Some(checkout), cx);
                }
            }});
        })
        .detach();
    }

    /// The dialog's landing choices as icon tiles in two rows: in a
    /// terminal, its shell then each agent the host has, and as a chat,
    /// each of those `herdr-acp` runs. One choice spans both rows. Each
    /// tile is named in a tooltip and to assistive technology; the chat
    /// row shows only where a chat can start, and a narrow dialog wraps.
    pub(crate) fn render_landing(&self, picker: &Picker, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let chats = picker.offered_chats();
        let line =
            |key: &'static str, icon: &'static str, label: String, tiles: Vec<AnyElement>| {
                div()
                    .debug_selector(move || format!("worktree-landing-{key}-row"))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_none()
                            .w(px(LINE_LABEL_WIDTH))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_color(rgb(theme.subtext()))
                            .child(crate::icons::icon(icon, 12., theme.subtext()))
                            .child(div().min_w_0().truncate().child(label)),
                    )
                    .children(tiles)
            };
        let mut terminal: Vec<AnyElement> = Vec::new();
        for landing in picker.offered() {
            terminal.push(self.render_landing_tile(picker, landing, cx));
            if landing == Landing::Terminal {
                terminal.push(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(20.))
                        .bg(rgb(theme.active))
                        .into_any_element(),
                );
            }
        }
        if picker.looking() {
            terminal.push(
                div()
                    .text_color(rgb(theme.muted))
                    .child(fl!("worktree-landing-looking"))
                    .into_any_element(),
            );
        }
        let chat: Vec<AnyElement> = chats
            .iter()
            .map(|&landing| self.render_landing_tile(picker, landing, cx))
            .collect();
        div()
            .id("worktree-landing")
            .debug_selector(|| "worktree-landing".into())
            .role(Role::RadioGroup)
            .aria_label(fl!("worktree-landing-label"))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(line(
                "terminal",
                "icons/terminal.svg",
                fl!("worktree-landing-terminal"),
                terminal,
            ))
            .when(!chat.is_empty(), |rows| {
                rows.child(line(
                    "chat",
                    "icons/chat.svg",
                    fl!("worktree-landing-chat"),
                    chat,
                ))
            })
            .into_any_element()
    }

    fn render_landing_tile(
        &self,
        picker: &Picker,
        landing: Landing,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let (foreground, surface) = (theme.foreground, theme.surface);
        let on = picker.chosen == landing;
        let (key, name, icon) = landing.face();
        let name = SharedString::from(name);
        let hint = name.clone();
        let selector = format!("worktree-landing-{key}");
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector.clone())
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .size(px(32.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(crate::config::corners::CONTROL))
            .border_1()
            .border_color(rgb(if on { theme.primary() } else { theme.active }))
            .when(on, |tile| tile.bg(rgb(theme.primary_wash())))
            .hover(|tile| tile.bg(rgb(theme.active)))
            .tooltip(move |_, cx| {
                cx.new(|_| crate::usage::Hint {
                    text: hint.clone(),
                    foreground,
                    surface,
                })
                .into()
            })
            .when(!on, |tile| {
                tile.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(picker) = &mut this.menu.landing
                            && picker.choose(landing)
                        {
                            cx.notify();
                        }
                    }))
            })
            .child(crate::icons::icon(
                icon,
                18.,
                if on { foreground } else { theme.subtext() },
            ))
            .into_any_element()
    }
}

/// A failed send may have reached the agent. Preserve its known terminal
/// and show it with the error, rather than hiding it behind a fresh shell.
fn kept_start_outcome(
    result: crate::Result<sheprd_remote::work::Started>,
) -> (Option<sheprd_remote::work::Started>, Option<crate::Error>) {
    match result {
        Ok(started) => (Some(started), None),
        Err(error) => {
            let started = match &error {
                crate::Error::Remote(sheprd_remote::Error::Work(
                    sheprd_remote::work::Error::Unprompted { started, .. },
                )) => Some(started.clone()),
                _ => None,
            };
            (started, Some(error))
        }
    }
}

#[cfg(test)]
mod tests;

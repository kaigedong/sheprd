//! Chats in herdr-core (Herdr 2) panes. herdr-core keeps no pane metadata
//! a program could report its endpoint through, so the window chooses the
//! endpoint itself when it starts `herdr-acp` in a terminal: it passes the
//! id in [`ENDPOINT_ENV`] and labels the terminal with it under [`TOKEN`].
//! herdr-core keeps the label, so this window finds the chat again after a
//! restart, as any other window does.
//!
//! The label is daemon data like Herdr's token. Local endpoints are derived
//! in this user's directory; remote endpoints are opened by ACP on their
//! owning host, through that saved host's authenticated transport.

use super::view::Place;
use super::{Route, Surface, Target};
use crate::{
    SheprdWindow,
    browser::TabId,
    core_terminals::{CoreTerminalView, Purpose},
};
use sheprd_backend::{Spawn, TerminalId, TerminalInfo};
use sheprd_chat_protocol::{Agent, ENDPOINT_ENV, EndpointId, Settings, TOKEN};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

/// The variable naming the Herdr pane `herdr-acp` reports to.
const PANE_ENV: &str = "HERDR_PANE_ID";

/// The window's key for the chat in `terminal`. Herdr pane ids have no
/// `core:` workspace, and a clash is dropped rather than shared.
pub(crate) fn key(terminal: &TerminalId) -> String {
    key_on(&crate::core_terminals::Host::Local, terminal)
}

/// A core terminal's chat identity, scoped to its owning host. The length
/// prefix keeps colons in saved host scopes or terminal IDs unambiguous.
pub(crate) fn key_on(host: &crate::core_terminals::Host, terminal: &TerminalId) -> String {
    match host {
        crate::core_terminals::Host::Local => format!("core:{terminal}"),
        crate::core_terminals::Host::Remote(scope) => format!(
            "core@{}:{}:{terminal}",
            scope.as_str().len(),
            scope.as_str()
        ),
    }
}

/// The herdr-core terminal a [`key`] names, if it is one.
pub(crate) fn terminal_of(key: &str) -> Option<TerminalId> {
    TerminalId::new(key.strip_prefix("core:")?).ok()
}

/// Parses a host-scoped key built by [`key_on`] into its host and terminal.
pub(crate) fn parse_key(key: &str) -> Option<(crate::core_terminals::Host, TerminalId)> {
    if let Some(terminal) = terminal_of(key) {
        return Some((crate::core_terminals::Host::Local, terminal));
    }
    let rest = key.strip_prefix("core@")?;
    let (len, rest) = rest.split_once(':')?;
    let len: usize = len.parse().ok()?;
    let scope = rest.get(..len)?;
    let terminal = rest.get(len..)?.strip_prefix(':')?;
    Some((
        crate::core_terminals::Host::Remote(crate::browser::Scope::endpoint(scope)),
        TerminalId::new(terminal).ok()?,
    ))
}

/// The chats among `terminals`, in their order, one per terminal. A terminal on another machine this core added
/// (`box/t7`) runs its program there, out of reach.
#[cfg(test)]
pub(super) fn targets<'a>(terminals: impl IntoIterator<Item = &'a TerminalInfo>) -> Vec<Target> {
    targets_on(
        &crate::core_terminals::Host::Local,
        &Route::Local,
        terminals,
    )
}

#[cfg(test)]
fn targets_on<'a>(
    host: &crate::core_terminals::Host,
    route: &Route,
    terminals: impl IntoIterator<Item = &'a TerminalInfo>,
) -> Vec<Target> {
    bounded_targets(
        terminals
            .into_iter()
            .filter_map(|info| target_on(host, route, info)),
    )
}

fn bounded_targets(targets: impl IntoIterator<Item = Target>) -> Vec<Target> {
    let mut seen = HashSet::new();
    targets
        .into_iter()
        .filter(|target| seen.insert(target.pane_id.clone()))
        .collect()
}

fn target_on(
    host: &crate::core_terminals::Host,
    route: &Route,
    info: &TerminalInfo,
) -> Option<Target> {
    if info.id.as_str().contains('/') || info.state != sheprd_backend::RunState::Running {
        return None;
    }
    Some(Target {
        endpoint: sheprd_core_client::convert::chat_endpoint(info)?,
        existing: None,
        pane_id: key_on(host, &info.id),
        route: route.clone(),
        surface: match host {
            crate::core_terminals::Host::Local => Surface::Core(info.id.clone()),
            _ => Surface::RemoteCore {
                host: host.clone(),
                terminal: info.id.clone(),
            },
        },
    })
}

/// `herdr` followed by each of `core` whose key no Herdr chat already
/// holds. [`super::discovery::bounded`] then picks the ones that attach.
pub(super) fn with_core(mut herdr: Vec<Target>, core: Vec<Target>) -> Vec<Target> {
    for target in core {
        if !herdr.iter().any(|known| known.pane_id == target.pane_id) {
            herdr.push(target);
        }
    }
    herdr
}

/// The terminal that runs `program` as a chat with `agent`, open to
/// another agent as `choice` says, listening on `endpoint` and labelled
/// with it, with the `[chat.env]` variables `extra`.
pub(super) fn spawn(
    (agent, choice): (Agent, super::start::AgentChoice),
    program: &Path,
    endpoint: &EndpointId,
    extra: &BTreeMap<String, String>,
) -> Spawn {
    let mut env: Vec<(String, String)> = extra
        .iter()
        .filter(|(name, _)| name.as_str() != ENDPOINT_ENV && name.as_str() != PANE_ENV)
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    env.push((ENDPOINT_ENV.to_owned(), endpoint.to_string()));
    // A core started from a Herdr pane passes that pane on; the chat must
    // not report itself there.
    env.push((PANE_ENV.to_owned(), String::new()));
    Spawn {
        argv: std::iter::once(program.to_string_lossy().into_owned())
            .chain(choice.option().map(str::to_owned))
            .chain([agent.to_string()])
            .collect(),
        env,
        labels: BTreeMap::from([(TOKEN.to_owned(), endpoint.to_string())]),
        // herdr-core names are unique handles, so two chats with one agent
        // could not share one; the program titles its pane instead.
        ..Spawn::default()
    }
}

/// A chat the host's own `sheprd-acp` runs. With `brief`, it reads the copy
/// the spawn's environment names ([`super::brief::FILE_ENV`]).
#[cfg_attr(not(test), allow(dead_code))]
fn remote_spawn(
    agent: Agent,
    brief: Option<&super::brief::Brief>,
    endpoint: &EndpointId,
    extra: &BTreeMap<String, String>,
) -> Spawn {
    remote_spawn_with_resume(agent, brief, None, endpoint, extra)
}

fn remote_spawn_with_resume(
    agent: Agent,
    brief: Option<&super::brief::Brief>,
    resume: Option<&super::resume::Resume>,
    endpoint: &EndpointId,
    extra: &BTreeMap<String, String>,
) -> Spawn {
    // The host's `sheprd-acp` may predate `--choose`, so a remote chat keeps
    // the agent it starts with.
    let mut request = spawn(
        (agent, super::start::AgentChoice::Fixed),
        Path::new("sheprd-acp"),
        endpoint,
        extra,
    );
    request.argv = vec![
        "/bin/sh".into(),
        "-c".into(),
        super::remote_interactive_program_script(&format!(
            "{}{}{agent}",
            brief.map_or_else(String::new, super::brief::Brief::remote_words),
            resume.map_or_else(String::new, super::resume::Resume::remote_words),
        )),
    ];
    request
}

impl SheprdWindow {
    /// The chats in the panes of the focused workspace's herdr-core tabs.
    pub(super) fn core_chat_targets(&self) -> Vec<Target> {
        bounded_targets(
            self.core_terminals
                .routed_chat_terminals()
                .filter_map(|(host, info)| {
                    if let crate::core_terminals::Host::Remote(scope) = host
                        && self.core_terminals.remote_target(scope) != self.saved_target(scope)
                    {
                        return None;
                    }
                    let route = self.core_chat_route(host)?;
                    target_on(host, &route, info)
                }),
        )
    }

    pub(super) fn core_chat_route(&self, host: &crate::core_terminals::Host) -> Option<Route> {
        match host {
            crate::core_terminals::Host::Local => Some(Route::Local),
            crate::core_terminals::Host::Remote(scope) => {
                super::discovery::remote_route(self.saved_target(scope)?)
            }
        }
    }

    pub(crate) fn core_chat_key(&self, tab: TabId, terminal: &TerminalId) -> String {
        key_on(&self.core_terminals.host_of(tab), terminal)
    }

    /// Starts a background chat tab in the current pane's workspace and folder.
    pub(crate) fn start_core_chat(
        &mut self,
        agent: Agent,
        tab: TabId,
        carry: Option<&Settings>,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        let at = self
            .core_terminals
            .chat_split_at(tab)
            .ok_or(super::StartError::NoWorkspace)?;
        self.start_core_chat_at(agent, tab, at, carry, cx)
    }

    /// A launcher opens a chat tab in the terminal's workspace and folder.
    pub(crate) fn start_core_chat_in_tab(
        &mut self,
        agent: Agent,
        tab: TabId,
        group: Option<crate::browser::GroupId>,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        self.start_core_chat_in_group(agent, tab, group, None, cx)
    }

    /// [`Self::start_core_chat_in_tab`] in the front group, with the settings
    /// `carry` copies from another chat.
    pub(crate) fn start_core_chat_in_front(
        &mut self,
        agent: Agent,
        tab: TabId,
        carry: Option<&Settings>,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        self.start_core_chat_in_group(agent, tab, None, carry, cx)
    }

    fn start_core_chat_in_group(
        &mut self,
        agent: Agent,
        tab: TabId,
        group: Option<crate::browser::GroupId>,
        carry: Option<&Settings>,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        let store = cx
            .try_global::<crate::browser::Store>()
            .ok_or(super::StartError::NoWorkspace)?;
        let saved = store.get(tab).ok_or(super::StartError::NoWorkspace)?;
        let scope = saved.scope.clone();
        let workspace = saved.workspace_id.clone();
        let cwd = self
            .core_terminals
            .chat_split_at(tab)
            .and_then(|terminal| self.core_terminals.info(tab, &terminal))
            .and_then(|info| info.cwd.clone());
        self.start_core_chat_tab(
            agent,
            Purpose::Tab {
                focus: true,
                scope,
                workspace,
                group,
            },
            cwd,
            carry,
            cx,
        )
    }

    /// Explicit CLI pane keys resolve against the owning core, including
    /// ordinary terminal panes; an unknown key never falls through to Herdr 1.
    pub(crate) fn start_core_chat_beside(
        &mut self,
        agent: Agent,
        key: &str,
        carry: Option<&Settings>,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        // The stand-in shell has a terminal address but no tab to split.
        // A chat launched from it gets a tab in its own kept workspace.
        let local = crate::core_terminals::Host::Local;
        if let Some(id) = self.core_terminals.fallback_terminal()
            && key_on(&local, id) == key
        {
            let scope = crate::browser::scope(&self.endpoints[self.selected_endpoint]);
            let purpose = Purpose::Tab {
                focus: false,
                scope,
                workspace: crate::core_terminals::WORKSPACE.to_owned(),
                group: None,
            };
            if self.purpose_host(&purpose) != local {
                return Err(super::StartError::NoWorkspace);
            }
            let backend = crate::config::TerminalBackend::owner(id);
            let mut spawn = self.prepare_core_chat(agent, &local, carry)?;
            if self.chats.resume.is_none() && self.chats.start_cwd.is_none() {
                spawn.cwd = self
                    .core_terminals
                    .reported(&local, id)
                    .and_then(|info| info.cwd.clone());
            }
            if !self.start_on_provider(purpose, spawn, None, Some(backend), cx) {
                return Err(super::StartError::SlotBusy);
            }
            self.chats.last_started = Some(agent);
            return Ok(());
        }
        let routed = self
            .core_terminals
            .routed_chat_terminals()
            .find(|(host, info)| key_on(host, &info.id) == key)
            .map(|(host, info)| (host.clone(), info.id.clone()));
        if let Some((host, at)) = routed {
            let tab = self
                .core_terminals
                .chat_tab_on(&host, &at)
                .ok_or(super::StartError::NoWorkspace)?;
            return self.start_core_chat_at(agent, tab, at, carry, cx);
        }
        // A terminal in a background space (such as one just created by
        // `sheprd space create`) lives in `Store` before its views are synced.
        let found = cx.try_global::<crate::browser::Store>().and_then(|store| {
            store.tabs().find_map(|tab| {
                let Some(crate::browser::Location::CoreTerminal {
                    panes,
                    observe: false,
                    ..
                }) = &tab.location
                else {
                    return None;
                };
                let host = crate::core_terminals::Host::of(&tab.scope);
                let terminal = panes
                    .terminals()
                    .into_iter()
                    .find(|terminal| key_on(&host, terminal) == key)?
                    .clone();
                let kept_cwd = store
                    .kept_workspaces(&tab.scope)
                    .find(|ws| ws.id == tab.workspace_id && !ws.cwd.is_empty())
                    .map(|ws| std::path::PathBuf::from(&ws.cwd));
                Some((
                    tab.scope.clone(),
                    tab.workspace_id.clone(),
                    host,
                    terminal,
                    kept_cwd,
                ))
            })
        });
        let Some((scope, workspace, host, terminal, kept_cwd)) = found else {
            return Err(super::StartError::NoWorkspace);
        };
        if terminal.as_str().contains('/') {
            return Err(super::StartError::NotLocal);
        }
        let backend = crate::config::TerminalBackend::owner(&terminal);
        let mut spawn = self.prepare_core_chat(agent, &host, carry)?;
        if self.chats.resume.is_none() && self.chats.start_cwd.is_none() {
            spawn.cwd = self
                .core_terminals
                .reported(&host, &terminal)
                .and_then(|info| info.cwd.clone())
                .or(kept_cwd);
        }
        let purpose = Purpose::Tab {
            scope,
            workspace,
            group: None,
            focus: false,
        };
        if !self.start_on_provider(purpose, spawn, None, Some(backend), cx) {
            return Err(super::StartError::SlotBusy);
        }
        self.chats.last_started = Some(agent);
        Ok(())
    }

    fn start_core_chat_at(
        &mut self,
        agent: Agent,
        tab: TabId,
        at: TerminalId,
        carry: Option<&Settings>,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        if at.as_str().contains('/') {
            return Err(super::StartError::NotLocal);
        }
        let (scope, workspace) = self
            .core_terminals
            .tab_workspace(tab)
            .cloned()
            .ok_or(super::StartError::NoWorkspace)?;
        let cwd = self
            .core_terminals
            .info(tab, &at)
            .and_then(|info| info.cwd.clone());
        let backend = crate::config::TerminalBackend::owner(&at);
        let purpose = Purpose::Tab {
            scope,
            workspace,
            group: None,
            focus: false,
        };
        let host = self.purpose_host(&purpose);
        let mut spawn = self.prepare_core_chat(agent, &host, carry)?;
        if self.chats.resume.is_none() && self.chats.start_cwd.is_none() {
            spawn.cwd = cwd;
        }
        if !self.start_on_provider(purpose, spawn, None, Some(backend), cx) {
            return Err(super::StartError::SlotBusy);
        }
        self.chats.last_started = Some(agent);
        Ok(())
    }

    /// A kept workspace with no driven tab still starts its chat on its own
    /// core, rather than asking a missing or unrelated Herdr 1 for a tab.
    pub(crate) fn start_kept_core_chat(
        &mut self,
        agent: Agent,
        carry: Option<&Settings>,
        group: Option<crate::browser::GroupId>,
        focus: bool,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        self.kept_in_front().ok_or(super::StartError::NoWorkspace)?;
        let (scope, workspace) = self.browser_key().ok_or(super::StartError::NoWorkspace)?;
        let cwd = self.front_workspace_cwd();
        self.start_core_chat_tab(
            agent,
            Purpose::Tab {
                focus,
                scope,
                workspace,
                group,
            },
            cwd,
            carry,
            cx,
        )
    }

    /// Starts a chat for the captured workspace and group in `purpose`.
    pub(crate) fn start_core_chat_tab(
        &mut self,
        agent: Agent,
        purpose: Purpose,
        cwd: Option<std::path::PathBuf>,
        carry: Option<&Settings>,
        cx: &gpui::App,
    ) -> Result<(), super::StartError> {
        self.start_core_chat_tab_tracked(agent, purpose, cwd, carry, cx)
            .map(|_| ())
    }

    /// Starts a chat for `purpose` and returns the [`EndpointId`] the new
    /// `sheprd-acp` process will advertise once it comes up.
    pub(crate) fn start_core_chat_tab_tracked(
        &mut self,
        agent: Agent,
        purpose: Purpose,
        cwd: Option<std::path::PathBuf>,
        carry: Option<&Settings>,
        cx: &gpui::App,
    ) -> Result<EndpointId, super::StartError> {
        let host = self.purpose_host(&purpose);
        let mut spawn = self.prepare_core_chat(agent, &host, carry)?;
        let endpoint = spawn
            .labels
            .get(TOKEN)
            .and_then(|value| value.parse::<EndpointId>().ok())
            .ok_or(super::StartError::NotConnected)?;
        // A resumed or workspace-picked session keeps the folder `prepare_core_chat` gave it.
        if self.chats.resume.is_none() && self.chats.start_cwd.is_none() {
            spawn.cwd = cwd;
        }
        if !self.start_core_program(purpose, spawn, cx) {
            return Err(super::StartError::SlotBusy);
        }
        self.chats.last_started = Some(agent);
        Ok(endpoint)
    }

    pub(crate) fn prepare_core_chat(
        &self,
        agent: Agent,
        host: &crate::core_terminals::Host,
        carry: Option<&Settings>,
    ) -> Result<Spawn, super::StartError> {
        if !self.config.features.acp_chats {
            return Err(super::StartError::Disabled);
        }
        if let crate::core_terminals::Host::Remote(scope) = host
            && self
                .core_terminals
                .remote_target(scope)
                .is_some_and(|target| Some(target) != self.saved_target(scope))
        {
            return Err(super::StartError::NotConnected);
        }
        if self.core_chat_agent_missing(host, agent) {
            return Err(super::StartError::AgentMissing(agent));
        }
        let route = self
            .core_chat_route(host)
            .ok_or(super::StartError::NotLocal)?;
        if let Some(brief) = &self.chats.brief {
            let target = match host {
                crate::core_terminals::Host::Local => Some(sheprd_client::ConnectTarget::Local),
                crate::core_terminals::Host::Remote(scope) => self.saved_target(scope).cloned(),
            }
            .ok_or(super::StartError::NotConnected)?;
            if !brief.readable_on(&target) {
                return Err(super::StartError::BriefHost(target));
            }
        }
        let program = if route == Route::Local {
            Some(self.local_brief_program()?)
        } else if self.chats.resume.is_some() && agent != Agent::Antigravity {
            return Err(super::StartError::ResumeRemote);
        } else {
            None
        };
        let endpoint = self
            .chats
            .brief
            .as_ref()
            .map_or_else(EndpointId::random, |brief| brief.endpoint.clone());
        let env = self.chat_env(carry);
        let brief = self.chats.brief.as_ref();
        let resume = self.chats.resume.as_ref();
        let mut spawn = match program.as_deref() {
            Some(program) => {
                let mut spawn = spawn((agent, self.chats.program_choice), program, &endpoint, &env);
                if let Some(brief) = brief {
                    brief.insert_into(&mut spawn.argv);
                }
                spawn
            }
            None => remote_spawn_with_resume(agent, brief, resume, &endpoint, &env),
        };
        if let Some(resume) = resume {
            if program.is_some() {
                resume.insert_into(&mut spawn.argv);
            }
            spawn.cwd = Some(resume.cwd.clone());
        } else if let Some(dir) = &self.chats.start_cwd {
            spawn.cwd = Some(dir.clone());
        }
        if route == Route::Local && !self.chats.extra_args.is_empty() {
            let at = spawn.argv.len().saturating_sub(1);
            spawn
                .argv
                .splice(at..at, self.chats.extra_args.iter().cloned());
        }
        Ok(spawn)
    }

    /// `view`, opening its pane's menu on a right-click the program does not
    /// take, as a Herdr pane does.
    fn core_pane_menu_area(
        &self,
        tab: TabId,
        terminal: &TerminalId,
        view: gpui::Entity<CoreTerminalView>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        use gpui::{InteractiveElement as _, IntoElement as _, ParentElement as _, Styled as _};
        let terminal = terminal.clone();
        gpui::div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            .child(view)
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let target = crate::core_terminals::menu::Target::Pane {
                        tab,
                        terminal: terminal.clone(),
                    };
                    this.open_core_menu(target, event.position, window, cx);
                    this.menu.opening_right_click =
                        this.menu.page == Some(crate::menu::Page::CoreMenu);
                }),
            )
            .into_any_element()
    }

    /// `terminal`'s pane in `tab`: its view, with its chat drawn over it when
    /// one is attached, or the button that brings the chat back over a pane
    /// turned to its terminal. A mirror only watches, so it keeps the view.
    pub(crate) fn core_pane_body(
        &self,
        tab: TabId,
        terminal: &TerminalId,
        view: &gpui::Entity<CoreTerminalView>,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        use gpui::{IntoElement as _, ParentElement as _, Styled as _, div};
        let pane_id = self.core_chat_key(tab, terminal);
        let chat = self
            .core_terminals
            .drives(tab)
            .then(|| self.chats.pane(&pane_id))
            .flatten();
        let Some(chat) = chat else {
            view.update(cx, |view, _| view.set_covered(false));
            return self.core_pane_menu_area(tab, terminal, view.clone(), cx);
        };
        // The cells' last size shapes the chat's rail; it covers the pane.
        let size = view
            .read(cx)
            .bounds()
            .map(|bounds| bounds.size)
            .unwrap_or_default();
        let raw = self.chats.raw(&pane_id);
        let covered = chat.available() && !raw;
        let overlay = if covered {
            self.render_chat(chat, Place::Fill(size), cx)
        } else if chat.available() {
            self.render_chat_switch(&pane_id, Place::Fill(size), cx)
        } else if chat.loading() && !raw {
            self.render_acp_chat_loading(chat, Place::Fill(size), cx)
        } else {
            view.update(cx, |view, _| view.set_covered(false));
            return self.core_pane_menu_area(tab, terminal, view.clone(), cx);
        };
        // The chat paints its own ground, and on macOS leaves a page in it
        // unpainted to show from beneath: the terminal's cells and ground
        // under it would cover the page and stay put while the chat scrolls.
        view.update(cx, |view, _| view.set_covered(covered));
        div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .size_full()
            // Turned to its terminal, the pane still opens its menu there.
            .child(self.core_pane_menu_area(tab, terminal, view.clone(), cx))
            .child(overlay)
            .into_any_element()
    }

    /// The herdr-core tab whose pane the chat keyed `pane_id` is drawn
    /// over, when it is a herdr-core pane's.
    pub(crate) fn core_chat_tab(&self, pane_id: &str) -> Option<TabId> {
        match &self.chats.pane(pane_id)?.target.surface {
            Surface::Core(terminal) => self.core_terminals.tab_of(terminal),
            Surface::RemoteCore { host, terminal } => {
                self.core_terminals.chat_tab_on(host, terminal)
            }
            Surface::Herdr => None,
        }
    }

    /// What takes the keyboard in `terminal`'s pane of `tab` when its chat
    /// shows: an open viewer, the conversation being read, or the composer.
    /// None in a mirror, which shows no chat.
    pub(crate) fn core_chat_focus(
        &self,
        tab: TabId,
        terminal: &TerminalId,
        window: &gpui::Window,
        cx: &gpui::App,
    ) -> Option<gpui::FocusHandle> {
        let pane_id = self.core_chat_key(tab, terminal);
        if !self.core_terminals.drives(tab) || self.chats.raw(&pane_id) {
            return None;
        }
        let pane = self.chats.pane(&pane_id).filter(|pane| pane.available())?;
        if let Some(focus) = pane.viewer.as_ref().and_then(|viewer| viewer.open_focus()) {
            return Some(focus.clone());
        }
        if let Some(focus) = pane.reader_focus(window, cx) {
            return Some(focus);
        }
        pane.input_focus(cx)
    }

    /// Moves the keyboard from a herdr-core pane's terminal view to the chat
    /// drawn over it, as when the chat attaches while the pane has focus.
    pub(super) fn follow_core_chat_focus(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some((tab, terminal)) = self.core_terminals.focused_pane(window, cx) else {
            return;
        };
        if let Some(focus) = self.core_chat_focus(tab, &terminal, window, cx) {
            window.focus(&focus, cx);
        }
    }

    /// The key of the chat in the herdr-core pane that holds the keyboard,
    /// through its chat or its terminal view, in a tab that drives it.
    pub(crate) fn focused_core_chat_key(
        &self,
        window: &gpui::Window,
        cx: &gpui::App,
    ) -> Option<String> {
        let (tab, terminal) = self
            .focused_core_chat(window, cx)
            .or_else(|| self.core_terminals.focused_pane(window, cx))?;
        let pane_id = self.core_chat_key(tab, &terminal);
        (self.core_terminals.drives(tab) && self.chats.pane(&pane_id).is_some()).then_some(pane_id)
    }

    /// The herdr-core tab and pane whose chat holds the keyboard.
    pub(crate) fn focused_core_chat(
        &self,
        window: &gpui::Window,
        cx: &gpui::App,
    ) -> Option<(TabId, TerminalId)> {
        self.chats.panes().find_map(|pane| {
            let (tab, terminal) = match &pane.target.surface {
                Surface::Core(terminal) => (self.core_terminals.tab_of(terminal)?, terminal),
                Surface::RemoteCore { host, terminal } => {
                    (self.core_terminals.chat_tab_on(host, terminal)?, terminal)
                }
                Surface::Herdr => return None,
            };
            pane.focused_handle(window, cx)
                .is_some()
                .then(|| (tab, terminal.clone()))
        })
    }

    /// Makes the pane under the chat keyed `pane_id` the one in use, as a
    /// click on its terminal does: Herdr's focused pane once its frame is
    /// ready for input, or the herdr-core tab's active one, which needs no
    /// Herdr connection.
    pub(crate) fn focus_chat_surface(&mut self, pane_id: &str, cx: &mut gpui::Context<Self>) {
        let surface = self
            .chats
            .pane(pane_id)
            .map(|pane| pane.target.surface.clone());
        match surface {
            Some(Surface::RemoteCore { host, terminal }) => {
                if let Some(tab) = self.core_terminals.chat_tab_on(&host, &terminal)
                    && self.core_terminals.set_active(tab, terminal)
                {
                    cx.notify();
                }
            }
            Some(Surface::Core(terminal)) => {
                if let Some(tab) = self.core_terminals.tab_of(&terminal)
                    && self.core_terminals.set_active(tab, terminal)
                {
                    cx.notify();
                }
            }
            Some(Surface::Herdr) if self.input_ready() => self.focus_clicked_pane(pane_id, cx),
            Some(Surface::Herdr) => {}
            None => {}
        }
    }

    /// The herdr-core tab `group` shows, else the active group, that a new
    /// chat splits rather than opening a Herdr tab.
    pub(crate) fn core_chat_group_tab(
        &self,
        group: Option<crate::browser::GroupId>,
        cx: &gpui::App,
    ) -> Option<TabId> {
        let group = group.or_else(|| self.active_group())?;
        match self.group_shown(group, cx) {
            crate::browser::Shown::Page(tab) => self.core_terminals.chat_split_at(tab).map(|_| tab),
            _ => None,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

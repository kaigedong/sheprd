//! Which agents a new chat can run on the selected host: those whose own
//! ACP command `herdr-acp agents` finds there, run here off the UI thread or
//! on an SSH host over `ssh`. The answer is kept per Herdr connection and
//! asked again now and then, so an agent installed meanwhile shows up.

use super::{Route, start::Program};
use crate::SheprdWindow;
use gpui::prelude::*;
use sheprd_chat_protocol::{Agent, HostAgents, MAX_INVENTORY_BYTES};
use sheprd_client::ScriptLimits;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

/// How often the answer is asked again on this machine, and over SSH.
const LOCAL_REFRESH: Duration = Duration::from_secs(60);
const REMOTE_REFRESH: Duration = Duration::from_secs(300);
/// Room for `sheprd-acp agents --json` with each installed agent's models,
/// thinking levels, modes, and last picks.
const LIMITS: ScriptLimits = ScriptLimits {
    output: MAX_INVENTORY_BYTES as u64,
    idle: Duration::from_secs(20),
};

/// The installed agents `output` names, one per line, in table order;
/// unknown names, as from a newer program, are skipped.
pub(crate) fn parse(output: &[u8]) -> Vec<Agent> {
    let text = String::from_utf8_lossy(output);
    let named: Vec<Agent> = text
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect();
    Agent::ALL
        .iter()
        .copied()
        .filter(|agent| named.contains(agent))
        .collect()
}

#[derive(Debug)]
struct Probe {
    /// The last structured answer; `None` until one came, or when the last ask failed.
    inventory: Option<HostAgents>,
    /// Cached `inventory.agent_list()` so [`Harnesses::agents_for`] borrows without allocating.
    agents: Option<Vec<Agent>>,
    asked: Instant,
    running: bool,
}

/// The installed agents and cached capabilities of each Herdr connection, by its id.
#[derive(Debug, Default)]
pub(crate) struct Harnesses {
    probes: HashMap<String, Probe>,
    routes: HashMap<String, sheprd_client::ConnectTarget>,
    /// A local probe requested while the local `sheprd-acp` binary was still
    /// being located, retried once discovery finishes.
    pending_local: Option<(String, bool)>,
    revision: u64,
}

impl Harnesses {
    /// Monotonic counter bumped whenever any host probe finishes, so observers
    /// (such as Settings > Chat) redraw only when agent inventory changes.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether a probe is currently in flight (or waiting for local program
    /// discovery) for `endpoint`.
    pub(crate) fn is_probing(&self, endpoint: &str) -> bool {
        self.probes.get(endpoint).is_some_and(|probe| probe.running)
            || self
                .pending_local
                .as_ref()
                .is_some_and(|(id, _)| id == endpoint)
    }

    fn defer_local(&mut self, endpoint: String, force: bool) {
        let force = force
            || self
                .pending_local
                .as_ref()
                .is_some_and(|(id, pending_force)| *id == endpoint && *pending_force);
        self.pending_local = Some((endpoint, force));
        self.revision = self.revision.wrapping_add(1);
    }

    fn take_deferred_local(&mut self) -> Option<(String, bool)> {
        self.pending_local.take()
    }

    pub(super) fn clear_deferred_local(&mut self) {
        if self.pending_local.take().is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn bind(&mut self, endpoint: &str, target: &sheprd_client::ConnectTarget) {
        if self.routes.get(endpoint) != Some(target) {
            if self.routes.contains_key(endpoint) {
                self.probes.remove(endpoint);
                self.revision = self.revision.wrapping_add(1);
            }
            self.routes.insert(endpoint.to_owned(), target.clone());
        }
    }

    pub(crate) fn inventory_for(
        &self,
        endpoint: &str,
        target: &sheprd_client::ConnectTarget,
    ) -> Option<&HostAgents> {
        if self
            .routes
            .get(endpoint)
            .is_some_and(|known| known != target)
        {
            return None;
        }
        self.probes.get(endpoint)?.inventory.as_ref()
    }

    fn agents_for(
        &self,
        endpoint: &str,
        target: &sheprd_client::ConnectTarget,
    ) -> Option<&[Agent]> {
        if self
            .routes
            .get(endpoint)
            .is_some_and(|known| known != target)
        {
            return None;
        }
        self.agents(endpoint)
    }
    pub(crate) fn agents(&self, endpoint: &str) -> Option<&[Agent]> {
        self.probes.get(endpoint)?.agents.as_deref()
    }

    /// Whether `endpoint` should be asked now; marks it asked when so.
    fn begin(&mut self, endpoint: &str, refresh: Duration, now: Instant) -> bool {
        match self.probes.get_mut(endpoint) {
            Some(probe) if probe.running || now.duration_since(probe.asked) < refresh => false,
            Some(probe) => {
                probe.running = true;
                probe.asked = now;
                true
            }
            None => {
                self.probes.insert(
                    endpoint.to_owned(),
                    Probe {
                        inventory: None,
                        agents: None,
                        asked: now,
                        running: true,
                    },
                );
                true
            }
        }
    }

    /// Sets `endpoint`'s answer, as a probe would.
    #[cfg(test)]
    pub(crate) fn record(&mut self, endpoint: &str, agents: Vec<Agent>) {
        self.record_inventory(endpoint, HostAgents::from_agents(agents));
    }

    /// Sets `endpoint`'s structured inventory, as `sheprd-acp agents --json` would.
    #[cfg(test)]
    pub(crate) fn record_inventory(&mut self, endpoint: &str, inventory: HostAgents) {
        self.begin(endpoint, Duration::ZERO, Instant::now());
        self.finish(endpoint, Some(inventory));
    }

    /// Records an answer; a failed ask keeps the last one known.
    fn finish(&mut self, endpoint: &str, inventory: Option<HostAgents>) {
        if let Some(probe) = self.probes.get_mut(endpoint) {
            probe.running = false;
            if let Some(inventory) = inventory {
                probe.agents = Some(inventory.agent_list());
                probe.inventory = Some(inventory);
            }
            self.revision = self.revision.wrapping_add(1);
        }
    }
}

/// Where a probe runs: this app's program here, or the host's own.
enum Probing {
    Local(PathBuf),
    Remote(sheprd_client::ConnectTarget),
    Ssh(String),
}

impl Probing {
    /// Runs `herdr-acp <args>` on this probing route and captures stdout.
    fn run_args(&self, args: &str) -> Option<Vec<u8>> {
        // Held until the lookup's child is reaped below.
        let (command, _channel) = match self {
            Self::Remote(target) => {
                let cancelled = AtomicBool::new(false);
                return super::remote_route::with_command(
                    target,
                    &super::remote_program_script(args),
                    &cancelled,
                    |command| {
                        let mut output = Vec::new();
                        sheprd_client::run_script_command(
                            command,
                            std::io::empty(),
                            &mut output,
                            LIMITS,
                            &cancelled,
                        )
                        .ok()?;
                        Some(output)
                    },
                )
                .ok()
                .flatten();
            }
            Self::Local(program) => {
                let mut command = sheprd_client::new_command(program);
                command.args(args.split_whitespace());
                if let Some(path) = crate::login_env::path() {
                    command.env("PATH", path);
                }
                (command, None)
            }
            Self::Ssh(host) => {
                let script = super::remote_program_script(args);
                sheprd_client::shared_script_command(host, &script, sheprd_client::SshLane::Quick)
                    .ok()?
            }
        };
        let mut output = Vec::new();
        let cancelled = AtomicBool::new(false);
        sheprd_client::run_script_command(
            command,
            std::io::empty(),
            &mut output,
            LIMITS,
            &cancelled,
        )
        .ok()?;
        Some(output)
    }

    /// Runs `sheprd-acp agents --json`, falling back to plain `agents` for
    /// older binaries on remote hosts. Blocking: for the background executor.
    fn run(self) -> Option<HostAgents> {
        if let Some(output) = self.run_args("agents --json")
            && let Ok(inventory) = HostAgents::parse(&output)
        {
            return Some(inventory);
        }
        let output = self.run_args("agents")?;
        Some(HostAgents::from_agents(parse(&output)))
    }
}

impl SheprdWindow {
    pub(super) fn core_chat_agent_missing(
        &self,
        host: &crate::core_terminals::Host,
        agent: Agent,
    ) -> bool {
        self.endpoints
            .iter()
            .find(|endpoint| {
                crate::core_terminals::Host::of(&crate::browser::scope(endpoint)) == *host
            })
            .and_then(|endpoint| {
                self.chats
                    .agents
                    .agents_for(&endpoint.id, &endpoint.connection.target)
            })
            .is_some_and(|agents| !agents.contains(&agent))
    }

    /// Runs every tick: asks the selected host which agents it has, when
    /// its answer is missing or old.
    pub(crate) fn probe_chat_agents(&mut self, cx: &mut Context<Self>) {
        let Some(endpoint) = self.endpoints.get(self.selected_endpoint) else {
            return;
        };
        let Some(route) = self.chat_route() else {
            return;
        };
        let id = endpoint.id.clone();
        let target = endpoint.connection.target.clone();
        self.start_chat_agent_probe(id, target, route, false, cx);
    }

    /// Probes any configured endpoint on demand (for Settings > Chat's host
    /// switcher or Refresh button), even when another endpoint is focused.
    pub(crate) fn probe_chat_agents_for(
        &mut self,
        endpoint_id: &str,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == endpoint_id)
        else {
            return;
        };
        let target = self.endpoints[index].connection.target.clone();
        let route = if index == self.selected_endpoint {
            self.chat_route().or_else(|| {
                if target.is_remote() {
                    super::discovery::remote_route(&target)
                } else {
                    Some(Route::Local)
                }
            })
        } else if target.is_remote() {
            super::discovery::remote_route(&target)
        } else {
            Some(Route::Local)
        };
        let Some(route) = route else {
            return;
        };
        self.start_chat_agent_probe(endpoint_id.to_owned(), target, route, force, cx);
    }

    /// Retries a local probe that was requested while `locate_chat_program`
    /// was still running.
    pub(super) fn retry_deferred_local_chat_agents(&mut self, cx: &mut Context<Self>) {
        if let Some((endpoint_id, force)) = self.chats.agents.take_deferred_local() {
            self.probe_chat_agents_for(&endpoint_id, force, cx);
        }
    }

    fn start_chat_agent_probe(
        &mut self,
        id: String,
        target: sheprd_client::ConnectTarget,
        route: Route,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let (probing, default_refresh) = match route {
            Route::Local => match &self.chats.program {
                Program::Found(program) => {
                    self.chats.agents.take_deferred_local();
                    (Probing::Local(program.clone()), LOCAL_REFRESH)
                }
                Program::Unknown | Program::Looking => {
                    self.chats.agents.defer_local(id, force);
                    if self.chats.program == Program::Unknown {
                        self.locate_chat_program(cx);
                    }
                    cx.notify();
                    return;
                }
                Program::Missing => {
                    self.chats.agents.clear_deferred_local();
                    return;
                }
            },
            Route::Ssh(host) => (Probing::Ssh(host), REMOTE_REFRESH),
            Route::Remote(target) => (Probing::Remote(target), REMOTE_REFRESH),
        };
        let refresh = if force {
            Duration::ZERO
        } else {
            default_refresh
        };
        self.chats.agents.bind(&id, &target);
        if !self.chats.agents.begin(&id, refresh, Instant::now()) {
            return;
        }
        let answer = cx.background_spawn(async move { probing.run() });
        cx.spawn(async move |this, cx| {
            let inventory = answer.await;
            let _ = this.update(cx, |this, cx| {
                if !this
                    .endpoints
                    .iter()
                    .any(|endpoint| endpoint.id == id && endpoint.connection.target == target)
                {
                    return;
                }
                this.chats.agents.finish(&id, inventory);
                this.refresh_landing_chats();
                cx.notify();
            });
        })
        .detach();
    }

    /// The installed chat agents reported by `herdr-acp agents` for the
    /// selected host, narrowed by `[chat] agents` locally or
    /// `[chat.host_agents]` for that remote host, or `None` until that probe
    /// answers.
    pub(crate) fn probed_chat_agents(&self) -> Option<Vec<Agent>> {
        self.probed_chat_agents_at(self.selected_endpoint)
    }

    pub(crate) fn probed_chat_agents_at(&self, index: usize) -> Option<Vec<Agent>> {
        self.endpoints.get(index).and_then(|endpoint| {
            let agents = self
                .chats
                .agents
                .agents_for(&endpoint.id, &endpoint.connection.target)?;
            let host = crate::config::chat::host_key(&endpoint.connection.target);
            Some(
                self.config
                    .chat
                    .agents_for_host(host.as_deref())
                    .filter(agents),
            )
        })
    }

    /// The agents a new chat may run on the selected host: the installed ones
    /// offered by that host's allowlist once known, none before.
    pub(crate) fn chat_agents(&self) -> Vec<Agent> {
        if !self.can_start_chat() {
            return Vec::new();
        }
        self.probed_chat_agents().unwrap_or_default()
    }

    /// Whether `agent` is known not to be installed on the selected host.
    pub(super) fn chat_agent_missing(&self, agent: Agent) -> bool {
        self.endpoints
            .get(self.selected_endpoint)
            .and_then(|endpoint| {
                self.chats
                    .agents
                    .agents_for(&endpoint.id, &endpoint.connection.target)
            })
            .is_some_and(|agents| !agents.contains(&agent))
    }
}

#[cfg(test)]
mod tests;

//! Starting a new chat from this window: a tab in the focused workspace, in
//! the focused pane's folder, running the `herdr-acp` that came with this
//! app for the agent the user picked. Once the program reports its pane,
//! discovery attaches the chat view as for any other chat.
//!
//! The endpoint API has no method that starts a command, so this follows the
//! closed-agent reopen: `tab.create` through the connection's script slot,
//! then one fixed line typed into the shell of the pane it made. The
//! program's path rides in the tab's environment rather than in the line,
//! so nothing typed depends on where the app is installed, and the agent's
//! name comes from the shared table, never from daemon text.

use crate::{
    NavigationTarget, SheprdWindow,
    browser::GroupId,
    i18n::{Localize, fl},
    window::Flash,
};
use gpui::{prelude::*, *};
use serde_json::json;
use sheprd_chat_protocol::{Agent, PiProgram, Settings};
use sheprd_client::Method;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The environment variable the typed line runs the program from.
pub(crate) const PROGRAM_ENV: &str = "HERDR_ACP";
/// The program's file name on this platform.
const PROGRAM: &str = if cfg!(windows) {
    "herdr-acp.exe"
} else {
    "herdr-acp"
};
pub(crate) use sheprd_client::agent_choice::AgentChoice;

/// Whether `program` takes a brief, from its `--help`: an older one would
/// refuse [`super::brief::FILE_OPTION`] and start nothing. Blocking: run it
/// off the UI thread.
pub(crate) fn takes_briefs(program: &Path) -> bool {
    sheprd_client::agent_choice::offers(program, super::brief::FILE_OPTION)
}

/// Whether `program` starts a finder, asked as [`takes_briefs`] is.
pub(crate) fn takes_finds(program: &Path) -> bool {
    sheprd_client::agent_choice::offers(program, sheprd_chat_protocol::find::FILE_OPTION)
}

/// How long a start may wait for the daemon to make its tab.
const DEADLINE: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("{} is not installed on this host", .0.display_name())]
    AgentMissing(Agent),
    /// The brief must first be copied to this host, where the chat runs.
    #[error("the brief is not on the chat's host")]
    BriefHost(sheprd_client::ConnectTarget),
    #[error("this computer's sheprd-acp predates briefs; update Sheprd to start a chat with one")]
    BriefUnsupported,
    #[error("ACP chats are off in Settings")]
    Disabled,
    #[error("this computer's sheprd-acp cannot look for a search; update Sheprd")]
    FindUnsupported,
    #[error("the chat's command cannot be typed into a shell")]
    Line,
    #[error("Sheprd is not connected")]
    NotConnected,
    #[error("this pane has no supported chat route")]
    NotLocal,
    #[error("no workspace is focused")]
    NoWorkspace,
    #[error("sheprd-acp was not found beside Sheprd or on PATH")]
    ProgramMissing,
    #[error("Sheprd is still looking for sheprd-acp")]
    ProgramUnknown,
    #[error("{0}")]
    Request(#[source] std::sync::Arc<crate::Error>),
    #[error("Herdr's answer did not name the chat's tab")]
    Response,
    #[error("a session can only be resumed on this machine")]
    ResumeRemote,
    #[error("a chat for this session is still starting")]
    ResumeStarting,
    #[error(
        "Another tab operation is in progress. This chat has not started; wait for it to finish, then try again."
    )]
    SlotBusy,
    #[error("Herdr did not open the chat's tab in time")]
    Timeout,
    // keep-sorted end
}

/// Where the `herdr-acp` this window starts chats with is, once looked for.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum Program {
    #[default]
    Unknown,
    Looking,
    Found(PathBuf),
    Missing,
}

impl Program {
    /// The program found on this machine. A lookup not yet finished is not
    /// a missing program: it may still find one.
    pub(crate) fn found(&self) -> Result<&Path, Error> {
        match self {
            Self::Found(program) => Ok(program),
            Self::Missing => Err(Error::ProgramMissing),
            Self::Unknown | Self::Looking => Err(Error::ProgramUnknown),
        }
    }
}

/// The program beside this app's executable, as the bundle and `cargo
/// build` lay it out, else the first on the login shell's `PATH`. Blocking:
/// run it off the UI thread.
pub(crate) fn locate() -> Option<PathBuf> {
    crate::bundled::locate(PROGRAM)
}

#[cfg(test)]
pub(crate) fn locate_in(exe: Option<&Path>, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    crate::bundled::locate_in(PROGRAM, exe, path)
}

/// The line typed into the new tab's shell. On Unix `sh` runs it, so it
/// reads the same from bash, zsh, fish, or nushell; on Windows it is the
/// PowerShell Herdr gives panes. A leading space keeps it out of the history
/// of shells that honor that. The shell stays when the chat quits, so an
/// agent that failed to start leaves its message on screen.
/// With `brief`, the line reads its file from the tab's environment; with
/// `resume`, it continues that session.
pub(crate) fn command_line(
    agent: Agent,
    choice: AgentChoice,
    brief: Option<&super::brief::Brief>,
    resume: Option<&super::resume::Resume>,
) -> String {
    let mut options = choice
        .option()
        .map_or_else(String::new, |option| format!("{option} "));
    if let Some(brief) = brief {
        options.push_str(&brief.line_words());
    }
    if let Some(resume) = resume {
        options.push_str(&resume.line_words());
    }
    if cfg!(windows) {
        format!("& $env:{PROGRAM_ENV} {options}{agent}")
    } else {
        format!(" sh -c 'exec \"${PROGRAM_ENV}\" {options}{agent}'")
    }
}

/// [`command_line`] for a shell Herdr opened without the program in its
/// environment, such as a new worktree's root pane: its path and the
/// `[chat.env]` variables ride in the line. Read by `sh`, so not for
/// Windows panes; `None` when a word holds a quote or control character.
/// A `brief` the chat starts with is named before the agent.
pub(crate) fn shell_line(
    agent: Agent,
    program: &Path,
    choice: AgentChoice,
    env: &BTreeMap<String, String>,
    brief: Option<&super::brief::Brief>,
) -> Option<String> {
    let mut words = shell_words(agent, program, choice, env)?;
    if let Some(brief) = brief {
        brief.insert_into(&mut words);
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    sheprd_client::quoted_line(&words)
}

/// The words [`shell_line`] quotes: any `env` assignments, the program,
/// its choice option, and the agent's name last, where options such as a
/// brief go before it. `None` when the program's path is not UTF-8.
pub(crate) fn shell_words(
    agent: Agent,
    program: &Path,
    choice: AgentChoice,
    env: &BTreeMap<String, String>,
) -> Option<Vec<String>> {
    let mut words = Vec::with_capacity(env.len() + 4);
    if !env.is_empty() {
        words.push("env".to_owned());
        words.extend(env.iter().map(|(name, value)| format!("{name}={value}")));
    }
    words.push(program.to_str()?.to_owned());
    words.extend(choice.option().map(str::to_owned));
    words.push(agent.name().to_owned());
    Some(words)
}

/// The line typed into a new tab on an SSH host: the first `herdr-acp`
/// found there, `~/.herdr/bin` before the rest, else a message saying where
/// to install it, which stays on screen.
/// With `brief`, the program there reads the copy its tab's environment names.
/// `pi_program` rides along as an `env` assignment, the way a local line
/// carries the app's chat environment, so the host starts the chosen
/// pi-family program instead of the first it finds.
pub(crate) fn remote_command_line(
    agent: Agent,
    brief: Option<&super::brief::Brief>,
    pi_program: PiProgram,
) -> String {
    remote_command_line_with_resume(agent, brief, None, pi_program)
}

fn remote_command_line_with_resume(
    agent: Agent,
    brief: Option<&super::brief::Brief>,
    resume: Option<&super::resume::Resume>,
    pi_program: PiProgram,
) -> String {
    let args = format!(
        "{}{}{agent}",
        brief.map_or_else(String::new, super::brief::Brief::remote_words),
        resume.map_or_else(String::new, super::resume::Resume::remote_words),
    );
    format!(
        " env {}={} sh -c {}",
        sheprd_chat_protocol::PI_PROGRAM_ENV,
        pi_program.name(),
        sheprd_client::shell_quote(&super::remote_program_script(&args))
    )
}

/// `line`, a [`remote_command_line`] whose words read the brief's file from
/// [`super::brief::FILE_ENV`], with that variable set to the host's copy:
/// a line typed into a pane has no environment of its own to carry it.
pub(super) fn with_brief_file(line: &str, brief: &super::brief::Brief) -> String {
    let file = format!(
        " env {}={} ",
        super::brief::FILE_ENV,
        sheprd_client::shell_quote(&brief.program_file())
    );
    line.replacen(" env ", &file, 1)
}

/// The `tab.create` a chat runs in, labelled after its agent, with the
/// `[chat.env]` variables in its environment. A local chat also carries
/// this app's program there; a remote one finds its host's own.
pub(crate) fn tab_params(
    workspace: &str,
    cwd: Option<&str>,
    agent: Agent,
    program: Option<&Path>,
    extra: &BTreeMap<String, String>,
    focus: bool,
) -> serde_json::Value {
    let mut params = json!({
        "workspace_id": workspace,
        "label": agent.display_name(),
        "focus": focus,
    });
    let mut env: serde_json::Map<String, serde_json::Value> = extra
        .iter()
        .map(|(name, value)| (name.clone(), json!(value)))
        .collect();
    if let Some(program) = program {
        env.insert(PROGRAM_ENV.to_owned(), json!(program.to_string_lossy()));
    }
    if !env.is_empty() {
        params["env"] = serde_json::Value::Object(env);
    }
    if let Some(cwd) = cwd {
        params["cwd"] = json!(cwd);
    }
    params
}

/// A chat whose tab is being made, fenced by the selection, connection, and
/// daemon boot it was asked of, like a worktree script.
#[derive(Debug)]
pub(crate) struct Starting {
    agent: Agent,
    /// The brief the chat starts with, whose file its line names.
    brief: Option<super::brief::Brief>,
    /// The session the chat continues.
    resume: Option<super::resume::Resume>,
    /// Whether the chat runs on an SSH host, so its line finds the host's
    /// own program.
    remote: bool,
    boot: String,
    deadline: Instant,
    endpoint: (u64, u64),
    endpoint_id: String,
    focus: bool,
    request: String,
}

enum TabLocation<'a> {
    Beside(Option<&'a str>),
    Checkout { workspace: &'a str, cwd: &'a str },
}

impl SheprdWindow {
    /// Looks for the program once, off the UI thread, and checks whether it
    /// accepts `--choose` and a brief before publishing it so no early start
    /// omits the one or gives the other to a program that refuses it.
    pub(crate) fn locate_chat_program(&mut self, cx: &mut Context<Self>) {
        if self.chats.program != Program::Unknown {
            return;
        }
        self.chats.program = Program::Looking;
        let executor = cx.background_executor().clone();
        let found = executor.spawn(async {
            let program = locate()?;
            let choice = AgentChoice::of(&program);
            let briefs = takes_briefs(&program);
            let finds = takes_finds(&program);
            Some((program, choice, briefs, finds))
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Some((program, choice, briefs, finds)) => {
                        this.chats.program = Program::Found(program);
                        this.chats.program_choice = choice;
                        this.chats.program_briefs = briefs;
                        this.chats.program_finds = finds;
                        this.retry_deferred_local_chat_agents(cx);
                    }
                    None => {
                        this.chats.program = Program::Missing;
                        this.chats.agents.clear_deferred_local();
                    }
                }
                this.refresh_landing_chats();
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether this window can start a chat now: the selected Herdr runs on
    /// this machine and the program is here, or it runs on an SSH host,
    /// whose own program the new tab looks for.
    pub(crate) fn can_start_chat(&self) -> bool {
        if !self.config.features.acp_chats {
            return false;
        }
        match self.chat_route() {
            Some(super::Route::Local) => matches!(self.chats.program, Program::Found(_)),
            Some(super::Route::Ssh(_) | super::Route::Remote(_)) => true,
            None => false,
        }
    }

    /// [`Self::can_start_chat`], counting a local program still looked for,
    /// whose start then says so, rather than offering no chat meanwhile.
    pub(crate) fn may_start_chat(&self) -> bool {
        if !self.config.features.acp_chats {
            return false;
        }
        match self.chat_route() {
            Some(super::Route::Local) => self.chats.program != Program::Missing,
            Some(super::Route::Ssh(_) | super::Route::Remote(_)) => true,
            None => false,
        }
    }

    pub(crate) fn chat_route(&self) -> Option<super::Route> {
        self.endpoints
            .get(self.selected_endpoint)
            .and_then(|endpoint| {
                super::discovery::route(&endpoint.connection.target, &self.live).or_else(|| {
                    let host = crate::core_terminals::Host::of(&crate::browser::scope(endpoint));
                    self.core_terminals
                        .answers(&host)
                        .then(|| self.core_chat_route(&host))
                        .flatten()
                })
            })
    }

    /// The line that starts a chat with `agent` in a shell Herdr already
    /// opened on the selected host, such as a new worktree's root pane.
    pub(crate) fn chat_line(&self, agent: Agent) -> Result<String, Error> {
        if !self.config.features.acp_chats {
            return Err(Error::Disabled);
        }
        if self.chat_agent_missing(agent) {
            return Err(Error::AgentMissing(agent));
        }
        let brief = self.chats.brief.as_ref();
        match self.chat_route().ok_or(Error::NotLocal)? {
            super::Route::Ssh(_) | super::Route::Remote(_) => {
                let line = remote_command_line(agent, brief, self.config.chat.pi_program);
                Ok(match brief {
                    Some(brief) => with_brief_file(&line, brief),
                    None => line,
                })
            }
            super::Route::Local => shell_line(
                agent,
                &self.local_brief_program()?,
                self.chats.program_choice,
                &self.app_chat_env(),
                brief,
            )
            .ok_or(Error::Line),
        }
    }

    /// The environment every chat this window starts carries: the
    /// `[chat.env]` variables with the ones Sheprd sets itself, plus
    /// `carry`, the settings of the chat a new one copies, when they fit
    /// their bound; else the new chat starts with its agent's own.
    pub(crate) fn chat_env(&self, carry: Option<&Settings>) -> Cow<'_, BTreeMap<String, String>> {
        let brief = self.chats.brief.as_ref();
        if carry.is_none() && brief.is_none() {
            return Cow::Owned(self.app_chat_env());
        }
        let mut env = self.app_chat_env();
        if let Some(brief) = brief {
            if let Some(parent) = &brief.parent
                && let Ok(value) = serde_json::to_string(parent)
            {
                env.insert(
                    sheprd_chat_protocol::ENDPOINT_ENV.to_owned(),
                    brief.endpoint.to_string(),
                );
                env.insert(
                    sheprd_chat_protocol::brief::Delegation::ENV.to_owned(),
                    value,
                );
            }
            env.insert(super::brief::FILE_ENV.to_owned(), brief.program_file());
        }
        match carry.map(Settings::encode).transpose() {
            Ok(Some(text)) => {
                env.insert(sheprd_chat_protocol::SETTINGS_ENV.to_owned(), text);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, "A new chat starts without the settings it copies");
            }
        }
        Cow::Owned(env)
    }

    /// The `[chat.env]` variables with the ones Sheprd sets itself for
    /// every chat it starts: the pi-family program choice, which
    /// `sheprd-acp` reads as `SHEPRD_PI_PROGRAM`. The window's own chat
    /// launches and the orchestrator's dispatch both carry it.
    pub(crate) fn app_chat_env(&self) -> BTreeMap<String, String> {
        let mut env = self.config.chat.env.clone();
        env.insert(
            sheprd_chat_protocol::PI_PROGRAM_ENV.to_owned(),
            self.config.chat.pi_program.name().to_owned(),
        );
        env
    }

    /// The built-in agent of the chat in pane `key` and the settings it
    /// runs with, for a new chat like it; `None` when no chat this window
    /// shows runs there, or it runs a custom command.
    pub(crate) fn like_chat(&self, key: &str) -> Option<(Agent, Settings)> {
        let transcript = self.chats.pane(key)?.session.transcript();
        let agent = Self::home_agent(transcript)?;
        Some((agent, Settings::of(agent, transcript)))
    }

    pub(super) fn home_agent(transcript: &sheprd_chat_protocol::Transcript) -> Option<Agent> {
        transcript
            .harnesses
            .as_ref()
            .and_then(|harnesses| harnesses.current)
            .or_else(|| {
                Agent::ALL
                    .iter()
                    .copied()
                    .find(|agent| agent.display_name() == transcript.agent)
            })
    }

    /// This computer's program, refused when a brief starts the chat and it
    /// predates briefs: it would refuse the brief's option and start nothing.
    pub(crate) fn local_brief_program(&self) -> Result<PathBuf, Error> {
        let program = self.chats.program.found()?.to_owned();
        match &self.chats.brief {
            Some(brief) if brief.find && !self.chats.program_finds => Err(Error::FindUnsupported),
            Some(brief) if !brief.find && !self.chats.program_briefs => {
                Err(Error::BriefUnsupported)
            }
            _ => Ok(program),
        }
    }

    pub(crate) fn chat_starting(&self) -> bool {
        self.chats.starting.is_some()
    }

    /// Opens a tab running a chat with `agent` in the workspace of `beside`,
    /// else of the focused pane, in that pane's folder, with the settings
    /// `carry` copies from another chat.
    pub(crate) fn start_chat(
        &mut self,
        agent: Agent,
        beside: Option<&str>,
        carry: Option<&Settings>,
    ) -> Result<(), Error> {
        self.start_chat_with_focus(agent, beside, carry, true)
    }

    pub(crate) fn start_chat_with_focus(
        &mut self,
        agent: Agent,
        beside: Option<&str>,
        carry: Option<&Settings>,
        focus: bool,
    ) -> Result<(), Error> {
        self.start_chat_at(agent, TabLocation::Beside(beside), carry, focus)
    }

    /// A workspace menu targets the checkout, not a shell's current directory.
    pub(crate) fn start_checkout_chat(
        &mut self,
        agent: Agent,
        workspace: &str,
        cwd: &str,
    ) -> Result<(), Error> {
        if cwd.trim().is_empty() {
            return Err(Error::NoWorkspace);
        }
        self.start_chat_at(agent, TabLocation::Checkout { workspace, cwd }, None, true)
    }

    fn start_chat_at(
        &mut self,
        agent: Agent,
        location: TabLocation<'_>,
        carry: Option<&Settings>,
        focus: bool,
    ) -> Result<(), Error> {
        if !self.config.features.acp_chats {
            return Err(Error::Disabled);
        }
        if self.chat_agent_missing(agent) {
            return Err(Error::AgentMissing(agent));
        }
        let route = self.chat_route().ok_or(Error::NotLocal)?;
        let target = match route {
            super::Route::Local => sheprd_client::ConnectTarget::Local,
            super::Route::Ssh(_) | super::Route::Remote(_) => self
                .endpoints
                .get(self.selected_endpoint)
                .map(|endpoint| endpoint.connection.target.clone())
                .ok_or(Error::NotConnected)?,
        };
        if let Some(brief) = &self.chats.brief
            && !brief.readable_on(&target)
        {
            return Err(Error::BriefHost(target));
        }
        let program = match route {
            super::Route::Ssh(_) | super::Route::Remote(_)
                if self.chats.resume.is_some() && agent != Agent::Antigravity =>
            {
                return Err(Error::ResumeRemote);
            }
            super::Route::Ssh(_) | super::Route::Remote(_) => None,
            super::Route::Local => Some(self.local_brief_program()?),
        };
        if self.script_slot_busy() {
            return Err(Error::SlotBusy);
        }
        let snapshot = self
            .live
            .snapshot
            .as_deref()
            .filter(|_| self.live.status.is_connected())
            .ok_or(Error::NotConnected)?;
        let (workspace, cwd) = match location {
            TabLocation::Checkout { workspace, cwd } => (workspace, Some(Cow::Borrowed(cwd))),
            TabLocation::Beside(beside) => {
                let pane = beside
                    .or(snapshot.focused_pane_id.as_deref())
                    .and_then(|id| snapshot.panes.iter().find(|pane| pane.pane_id == id));
                let workspace = pane
                    .map(|pane| pane.workspace_id.as_str())
                    .or(snapshot.focused_workspace_id.as_deref())
                    .ok_or(Error::NoWorkspace)?;
                // A resumed session (or workspace-picked new chat) runs in its own folder.
                let cwd = match (&self.chats.resume, &self.chats.start_cwd) {
                    (Some(resume), _) => Some(resume.cwd.to_string_lossy()),
                    (None, Some(dir)) => Some(dir.to_string_lossy()),
                    (None, None) => pane
                        .and_then(|pane| pane.foreground_cwd.as_deref().or(pane.cwd.as_deref()))
                        .map(Cow::Borrowed),
                };
                (workspace, cwd)
            }
        };
        let boot = snapshot.boot_id.clone();
        let params = tab_params(
            workspace,
            cwd.as_deref(),
            agent,
            program.as_deref(),
            &self.chat_env(carry),
            focus,
        );
        let endpoint = &self.endpoints[self.selected_endpoint];
        let request = endpoint
            .connection
            .request_script(&boot, Method::TabCreate, params)
            .map_err(|_| Error::NotConnected)?;
        self.chats.last_started = Some(agent);
        self.chats.starting = Some(Starting {
            agent,
            brief: self.chats.brief.clone(),
            resume: self.chats.resume.clone(),
            remote: program.is_none(),
            boot,
            deadline: Instant::now() + DEADLINE,
            endpoint: (self.selection_epoch, endpoint.generation),
            endpoint_id: endpoint.id.clone(),
            focus,
            request,
        });
        Ok(())
    }

    /// [`Self::start_chat`], reporting a failure as a flash.
    /// Herdr-core chats open in a new tab, like Herdr 1 chats.
    pub(crate) fn start_chat_or_flash(&mut self, agent: Agent, cx: &mut Context<Self>) {
        if let Err(error) = self.start_chat_here(agent, cx) {
            self.flash_chat_error(&error, cx);
        }
        cx.notify();
    }

    /// [`Self::start_chat_or_flash`] with `brief` as the chat's first
    /// prompt. A brief no chat will read is deleted off the UI thread.
    pub(crate) fn start_chat_with_brief(
        &mut self,
        agent: Agent,
        brief: super::brief::Brief,
        cx: &mut Context<Self>,
    ) {
        let kept = brief.clone();
        self.chats.brief = Some(brief);
        let started = self.start_chat_here(agent, cx);
        self.chats.brief = None;
        if let Err(error) = started {
            cx.background_executor()
                .spawn(async move { kept.discard() })
                .detach();
            self.flash_chat_error(&error, cx);
        }
        cx.notify();
    }

    fn start_chat_here(&mut self, agent: Agent, cx: &mut Context<Self>) -> Result<(), Error> {
        match self.core_chat_group_tab(None, cx) {
            Some(tab) => self.start_core_chat_in_tab(agent, tab, None, cx),
            None if self.kept_in_front().is_some() => {
                self.start_kept_core_chat(agent, None, None, true, cx)
            }
            None => self.start_chat(agent, None, None),
        }
    }

    /// Starts a chat from a tab strip's launcher, so its tab opens in that
    /// strip's group as one from the strip's "+" does.
    /// Herdr-core chats use the same group ownership as terminal tabs.
    pub(crate) fn start_chat_in(&mut self, agent: Agent, group: GroupId, cx: &mut Context<Self>) {
        if let Some(tab) = self.core_chat_group_tab(Some(group), cx) {
            if let Err(error) = self.start_core_chat_in_tab(agent, tab, Some(group), cx) {
                self.flash_chat_error(&error, cx);
            }
            cx.notify();
            return;
        }
        if self.kept_in_front().is_some() {
            if let Err(error) = self.start_kept_core_chat(agent, None, Some(group), true, cx) {
                self.flash_chat_error(&error, cx);
            }
            cx.notify();
            return;
        }
        let started = self.start_chat(agent, None, None);
        match started {
            Ok(()) => self.expect_new_tab_in(group),
            Err(error) => self.flash_chat_error(&error, cx),
        }
        cx.notify();
    }

    pub(in crate::chat) fn flash_chat_error(&mut self, error: &Error, cx: &mut Context<Self>) {
        let text = fl!("chat-start-failed", error = error.localize());
        let flash = if matches!(error, Error::SlotBusy) {
            Flash::hint(text)
        } else {
            Flash::warning(text)
        };
        self.show_flash(flash, cx);
    }

    /// Runs every tick: once the tab exists, types the line that starts the
    /// chat and, for an interactive launch, shows its tab.
    pub(super) fn poll_chat_start(&mut self, cx: &mut Context<Self>) {
        let Some(starting) = &self.chats.starting else {
            return;
        };
        let current = starting.endpoint
            == (
                self.selection_epoch,
                self.endpoints[self.selected_endpoint].generation,
            )
            && self.live.status.is_connected()
            && self
                .live
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.boot_id == starting.boot);
        if !current {
            discard_brief(self.chats.starting.take(), cx);
            return self.show_flash(
                Flash::warning(fl!(
                    "chat-start-failed",
                    error = crate::Error::StaleConnection.localize()
                )),
                cx,
            );
        }
        if Instant::now() >= starting.deadline {
            discard_brief(self.chats.starting.take(), cx);
            return self.show_flash(
                Flash::warning(fl!("chat-start-failed", error = Error::Timeout.localize())),
                cx,
            );
        }
        let request = starting.request.clone();
        let Some(result) = self.take_answer(crate::state::Answer::Script, &request) else {
            return;
        };
        let Some(starting) = self.chats.starting.take() else {
            return;
        };
        let created = result
            .map_err(|error| super::Error::from(Error::Request(error)).into())
            .and_then(|response| {
                let terminal = crate::worktree_scripts::created_tab_terminal(&response);
                crate::worktree_scripts::created_tab(&response)
                    .map(|(tab, pane)| (tab, pane, terminal))
                    .map_err(|error| match error {
                        crate::Error::WorktreeScripts(crate::worktree_scripts::Error::Response) => {
                            super::Error::from(Error::Response).into()
                        }
                        error => error,
                    })
            });
        let (tab, pane, terminal_id) = match created {
            Ok(created) => created,
            Err(error) => {
                discard_brief(Some(starting), cx);
                self.show_flash(
                    Flash::warning(fl!("chat-start-failed", error = error.localize())),
                    cx,
                );
                return;
            }
        };
        let line = if starting.remote {
            remote_command_line_with_resume(
                starting.agent,
                starting.brief.as_ref(),
                starting.resume.as_ref(),
                self.config.chat.pi_program,
            )
        } else {
            command_line(
                starting.agent,
                self.chats.program_choice,
                starting.brief.as_ref(),
                starting.resume.as_ref(),
            )
        };
        if starting.focus {
            match self.type_script_line(&starting.boot, &pane, &line) {
                Ok(()) => {
                    tracing::info!(
                        agent = %starting.agent,
                        %pane,
                        remote = starting.remote,
                        "Typed a new chat's line into its tab"
                    );
                    self.navigate_endpoint(&starting.endpoint_id, NavigationTarget::Tab(&tab), cx);
                    cx.notify();
                }
                Err(error) => {
                    discard_brief(Some(starting), cx);
                    self.show_flash(
                        Flash::warning(fl!("chat-start-failed", error = error.localize())),
                        cx,
                    );
                }
            }
            return;
        }
        // Background tabs (`focus: false`, e.g. `sheprd chat new`) are not
        // viewed by this client, so Herdr drops `ClientShellPaneInput` for
        // them. Deliver the launch line through Herdr's public API instead
        // without stealing focus.
        cx.notify();
        let send = self.send_background_script_line(
            &starting.boot,
            &pane,
            terminal_id.as_deref(),
            &line,
            cx,
        );
        let agent = starting.agent;
        let remote = starting.remote;
        cx.spawn(async move |this, cx| match send.await {
            Ok(()) => {
                tracing::info!(
                    %agent,
                    %pane,
                    remote,
                    "Typed a new chat's line into its background tab"
                );
            }
            Err(error) => {
                tracing::warn!(
                    %agent,
                    %pane,
                    remote,
                    %error,
                    "Failed to type a new chat's line into its background tab"
                );
                let _ = this.update(cx, |this, cx| {
                    this.show_flash(
                        Flash::warning(fl!("chat-start-failed", error = error.localize())),
                        cx,
                    );
                });
                if let Some(brief) = starting.brief {
                    cx.background_executor()
                        .spawn(async move { brief.discard() })
                        .detach();
                }
            }
        })
        .detach();
        cx.notify();
    }
}

/// Deletes, off the UI thread, the brief of a chat that did not start.
fn discard_brief(starting: Option<Starting>, cx: &App) {
    if let Some(brief) = starting.and_then(|starting| starting.brief) {
        cx.background_executor()
            .spawn(async move { brief.discard() })
            .detach();
    }
}

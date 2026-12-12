//! Keep the source chat intact until the new agent acknowledges its first
//! prompt. The window owns this work, even if the user visits another tab.

use super::super::{Target, chats::ChatPane};
use crate::{
    SheprdWindow,
    dispatch::{self, Dispatched, Then},
    i18n::{Localize, fl},
    menu::{KeptAnswer, KeptCreated, KeptNotMade},
    worktree_scripts::ChatSetup,
};
use gpui::{AppContext as _, Context, Window};
use sheprd_chat_protocol::{
    Agent, Attachment, Command, CommandId, Cursor, EndpointId, Settings, Status,
};
use sheprd_client::ConnectTarget;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

// Git, setup (including the trust decision), and agent startup each get
// their own budget. Upload and acknowledgement share the startup budget.
const LAUNCH_WAIT: Duration = Duration::from_secs(115);
const SETUP_WAIT: Duration = Duration::from_secs(300);

struct Source {
    target: Target,
    cursor: Option<Cursor>,
    files: Vec<PathBuf>,
    mode_option: Option<String>,
}

enum Step {
    Creating(KeptAnswer),
    Dispatching(Box<dispatch::Job>),
    Preparing(Option<ChatSetup>),
    Starting(EndpointId),
    Uploading(
        EndpointId,
        std::sync::mpsc::Receiver<Result<Vec<String>, String>>,
    ),
    Sending(EndpointId, CommandId),
}

pub(super) struct Job {
    source: Option<Source>,
    host: String,
    target: ConnectTarget,
    agent: Agent,
    carry: Option<Settings>,
    prompt: Option<String>,
    step: Step,
    deadline: Instant,
    mismatch: bool,
    created: Option<KeptCreated>,
    workspace: Option<String>,
    answer: KeptAnswer,
}

fn unavailable() -> String {
    fl!("chat-home-unavailable")
}

impl Job {
    fn status(&self) -> String {
        match &self.step {
            Step::Creating(_) => fl!("chat-home-creating"),
            Step::Dispatching(job) => job.status(),
            Step::Preparing(_) => fl!("chat-home-setup"),
            Step::Starting(_) => fl!("chat-home-starting", agent = self.agent.display_name()),
            Step::Uploading(..) => fl!("chat-files-copying"),
            Step::Sending(..) => fl!("chat-home-sending"),
        }
    }

    fn prepare(&mut self, setup: Option<ChatSetup>, now: Instant) {
        self.step = Step::Preparing(setup);
        self.deadline = now + SETUP_WAIT;
    }

    fn starting(&mut self, endpoint: EndpointId, now: Instant) {
        self.step = Step::Starting(endpoint);
        self.deadline = now + LAUNCH_WAIT;
    }

    fn launch(
        &mut self,
        view: &mut SheprdWindow,
        cx: &mut Context<SheprdWindow>,
    ) -> Result<(), String> {
        match &mut self.step {
            Step::Creating(answer) => {
                let Some(result) = answer.take() else {
                    return Ok(());
                };
                let created = result.map_err(|error| match error {
                    KeptNotMade::Refused(reason) => reason,
                    KeptNotMade::Unkept { path } => fl!(
                        "dispatch-created-unopened",
                        host = self.host.clone(),
                        path = path
                    ),
                })?;
                let setup = answer
                    .take_setup()
                    .map(|launch| ChatSetup::new(launch, &created.workspace));
                self.prepare(setup, Instant::now());
                self.workspace = Some(created.workspace.clone());
                self.created = Some(created);
            }
            Step::Dispatching(job) => {
                let (changed, result) = job.poll();
                if changed {
                    cx.notify();
                }
                let Some(result) = result else { return Ok(()) };
                let Dispatched::Kept {
                    endpoint_id,
                    path,
                    label,
                    checkout,
                    ..
                } = result?
                else {
                    return Err(unavailable());
                };
                if endpoint_id != self.host {
                    return Err(unavailable());
                }
                let scope = view
                    .worktree_host_scope(&self.host, &self.target)
                    .ok_or_else(unavailable)?;
                let workspace = view
                    .keep_workspace_in(&scope, label.as_deref(), Some(Path::new(&path)), cx)
                    .ok_or_else(unavailable)?;
                dispatch::History::update(cx, |history| history.record(&job.repo, &endpoint_id));
                let setup = if let Some(checkout) = checkout {
                    let launch = view
                        .dispatched_setup(endpoint_id, job.repo.clone(), checkout, false)
                        .ok_or_else(unavailable)?;
                    Some(ChatSetup::new(launch, &workspace))
                } else {
                    None
                };
                self.workspace = Some(workspace);
                self.prepare(setup, Instant::now());
            }
            Step::Preparing(setup) => {
                let scope = view
                    .worktree_host_scope(&self.host, &self.target)
                    .ok_or_else(unavailable)?;
                if let Some(setup) = setup
                    && !setup.ready(view, &scope, &self.target, cx)?
                {
                    return Ok(());
                }
                let workspace = self.workspace.as_deref().ok_or_else(unavailable)?;
                let (_, endpoint) = view
                    .start_chat_in_existing_workspace_with_settings(
                        &self.host,
                        &self.target,
                        workspace,
                        self.agent,
                        self.carry.as_ref(),
                        false,
                        cx,
                    )
                    .map_err(|error| error.to_string())?
                    .ok_or_else(unavailable)?;
                self.starting(endpoint, Instant::now());
            }
            _ => return Ok(()),
        }
        cx.notify();
        Ok(())
    }

    // Return the exact pane that accepted the prompt. Never retry a send on
    // a new pane if a connection disappears after writing the command.
    fn poll(
        &mut self,
        view: &mut SheprdWindow,
        cx: &mut Context<SheprdWindow>,
    ) -> Result<Option<String>, String> {
        if Instant::now() >= self.deadline {
            return Err(if self.mismatch {
                fl!("chat-home-mode-mismatch")
            } else {
                fl!("chat-home-timeout")
            });
        }
        let scope = view
            .worktree_host_scope(&self.host, &self.target)
            .ok_or_else(unavailable)?;
        let endpoint = match &self.step {
            Step::Starting(id) | Step::Uploading(id, _) | Step::Sending(id, _) => id,
            _ => {
                self.launch(view, cx)?;
                return Ok(None);
            }
        };
        let host = crate::core_terminals::Host::of(&scope);
        let Some(pane) = view.chats.all_panes_mut().find(|pane| {
            pane.target.endpoint == *endpoint
                && match &pane.target.surface {
                    crate::chat::Surface::Core(_) => host == crate::core_terminals::Host::Local,
                    crate::chat::Surface::RemoteCore { host: owner, .. } => owner == &host,
                    crate::chat::Surface::Herdr => false,
                }
        }) else {
            return Ok(None);
        };
        if let Step::Sending(_, command) = &self.step {
            return match pane.session.take_ack(*command) {
                None => Ok(None),
                Some(Some(error)) => Err(error.to_string()),
                Some(None) => Ok(Some(pane.target.pane_id.clone())),
            };
        }
        if !pane.available() {
            return Ok(None);
        }
        let transcript = pane.session.transcript();
        // Never apply a remembered default over an explicit source choice,
        // even while the destination still reports Starting.
        if self.carry.is_some() {
            pane.mode_settled = Some(transcript.agent.clone());
        }
        match &transcript.status {
            Status::Idle => {}
            Status::Failed { message, .. }
            | Status::Exited {
                message,
                restarts: false,
            } => {
                return Err(if message.is_empty() {
                    unavailable()
                } else {
                    message.clone()
                });
            }
            _ => return Ok(None),
        }
        if SheprdWindow::home_agent(transcript) != Some(self.agent) {
            return Err(unavailable());
        }
        if self.prompt.is_none() {
            return Ok(Some(pane.target.pane_id.clone()));
        }
        if !transcript.entries.is_empty()
            || !transcript.queued.is_empty()
            || transcript.turn.is_some()
        {
            return Err(unavailable());
        }
        if let Some(carry) = &self.carry {
            let current = Settings::of(self.agent, transcript);
            let mode = transcript.option(sheprd_chat_protocol::OptionCategory::Mode);
            let expected = self
                .source
                .as_ref()
                .and_then(|source| source.mode_option.as_deref());
            let same_option = mode.map(|option| option.id.as_str()) == expected
                && expected.is_none_or(|id| {
                    current.options.iter().find(|option| option.id == id)
                        == carry.options.iter().find(|option| option.id == id)
                });
            if !same_option
                || current.mode != carry.mode
                || current.auto_accept != carry.auto_accept
            {
                // Older remote ACP programs publish Idle before the last
                // settings reply. Never send under different permissions.
                self.mismatch = true;
                return Ok(None);
            }
        }
        self.mismatch = false;
        let files = self
            .source
            .as_ref()
            .map_or(&[][..], |source| source.files.as_slice());
        let paths = if let Step::Uploading(_, rx) = &self.step {
            match rx.try_recv() {
                Ok(paths) => paths?,
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(None),
                Err(_) => return Err(unavailable()),
            }
        } else if self.target.is_remote() && !files.is_empty() {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            let target = self.target.clone();
            let files = files.to_vec();
            cx.background_spawn(async move {
                let result = crate::core_terminals::files::upload(
                    &target,
                    &files,
                    &Default::default(),
                    |_, _| {},
                )
                .map_err(|error| error.localize());
                let _ = tx.send(result);
            })
            .detach();
            self.step = Step::Uploading(endpoint.clone(), rx);
            cx.notify();
            return Ok(None);
        } else {
            files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect()
        };
        let id = pane
            .send(Command::Prompt {
                text: self.prompt.clone().unwrap_or_default(),
                attachments: paths.into_iter().map(|path| Attachment { path }).collect(),
                origin: Some(pane.target.origin(cx)),
            })
            .map_err(|error| error.localize())?;
        self.step = Step::Sending(endpoint.clone(), id);
        cx.notify();
        Ok(None)
    }

    fn finish(
        self,
        result: Result<String, String>,
        view: &mut SheprdWindow,
        window: &mut Window,
        cx: &mut Context<SheprdWindow>,
    ) {
        let Some(source) = self.source else {
            self.answer.tell(match (self.created, result) {
                (Some(created), Ok(_)) => Ok(created),
                (Some(created), Err(reason)) => Err(KeptNotMade::Refused(fl!(
                    "chat-home-launch-failed",
                    path = created.path,
                    reason = reason
                ))),
                (_, Err(reason)) => Err(KeptNotMade::Refused(reason)),
                _ => Err(KeptNotMade::Refused(unavailable())),
            });
            return;
        };
        let key = &source.target.pane_id;
        let Some(pane) = view
            .chats
            .pane_mut(key)
            .filter(|pane| pane.is_current(&source.target, source.cursor))
        else {
            return;
        };
        let destination = match result {
            Ok(key) => key,
            Err(message) => {
                pane.error = Some(match self.created {
                    Some(created) => fl!(
                        "chat-home-launch-failed",
                        path = created.path,
                        reason = message
                    ),
                    None => message,
                });
                return;
            }
        };
        let Some(input) = pane.composer.as_ref() else {
            return;
        };
        if !pane.shows_home()
            || Some(input.read(cx).text()) != self.prompt.as_deref()
            || pane.attachments != source.files
            || pane.uploading != 0
        {
            return;
        }
        input.update(cx, |input, cx| input.clear(cx));
        pane.attachments.clear();
        pane.place = Default::default();
        let used = std::mem::take(&mut pane.pending_shortcut_uses);
        if !used.is_empty() {
            crate::text_shortcuts::Store::record_uses(cx, &used);
        }
        let Some(tab) = view.core_chat_tab(&destination) else {
            return;
        };
        let Some(workspace) = self.workspace else {
            return;
        };
        if !view.on_screen_chat_panes(cx).contains(key)
            || view.menu.page.is_some()
            || !view.chats.shown(key)
            || source.target.existing.is_some()
        {
            return;
        }
        if let Some(tab) = view.core_chat_tab(key) {
            if view.core_terminals.tab_terminals(tab).len() == 1 {
                view.close_browser_tab(tab, window, cx);
            }
        } else if let Some(snapshot) = view.live.snapshot.as_ref()
            && let Some(pane) = snapshot.panes.iter().find(|pane| pane.pane_id == *key)
            && snapshot
                .panes
                .iter()
                .filter(|other| other.tab_id == pane.tab_id)
                .count()
                == 1
        {
            let tab = pane.tab_id.clone();
            view.open_tab_close(&tab, window, cx);
        }
        if view.select_worktree_host(&self.host, &self.target, cx)
            && view.focus_kept_workspace(&workspace, cx)
        {
            view.show_browser_tab(tab, window, cx);
            view.focus_chat_surface(&destination, cx);
        }
    }
}

impl super::Cache {
    pub(in crate::chat) fn carrying(&self, endpoint: &EndpointId) -> bool {
        self.jobs.iter().any(|job| job.carry.is_some() && matches!(
            &job.step, Step::Starting(id) | Step::Uploading(id, _) | Step::Sending(id, _) if id == endpoint
        ))
    }
}

impl SheprdWindow {
    pub(in crate::chat) fn home_launch_status(&self, chat: &ChatPane) -> Option<String> {
        self.chats
            .home
            .jobs
            .iter()
            .find(|job| {
                job.source
                    .as_ref()
                    .is_some_and(|source| source.target == chat.target)
            })
            .map(Job::status)
    }

    pub(in crate::chat) fn poll_home_launches(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for mut job in std::mem::take(&mut self.chats.home.jobs) {
            match job.poll(self, cx) {
                Ok(None) => self.chats.home.jobs.push(job),
                Ok(Some(destination)) => {
                    job.finish(Ok(destination), self, window, cx);
                    cx.notify();
                }
                Err(reason) => {
                    job.finish(Err(reason), self, window, cx);
                    cx.notify();
                }
            }
        }
    }

    pub(in crate::chat) fn home_workspace(&self, chat: &ChatPane) -> Option<String> {
        let project = self.home_project(chat)?;
        let dir = self.pane_folder(&chat.target.pane_id)?;
        if self.selected_is_remote() {
            return None;
        }
        self.sessions(self.selected_endpoint)
            .workspaces()
            .filter(|ws| {
                !ws.cwd.is_empty()
                    && dir.starts_with(&ws.cwd)
                    && ws
                        .worktree
                        .as_ref()
                        .is_some_and(|tree| Path::new(&tree.key) == project.common)
            })
            .max_by_key(|ws| ws.cwd.len())
            .map(|ws| ws.id.clone())
    }

    pub(in crate::chat) fn route_home_prompt(
        &mut self,
        key: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pane) = self.chats.pane(key) else {
            return false;
        };
        if self.home_launch_status(pane).is_some() {
            return true;
        }
        if !pane.shows_home() || (!pane.place.worktree && pane.place.host.is_none()) {
            return false;
        }
        let result = self.begin_home_launch(key, text, cx);
        if let Some(pane) = self.chats.pane_mut(key) {
            pane.error = result.err();
            pane.menu = None;
        }
        cx.notify();
        true
    }

    fn begin_home_launch(
        &mut self,
        key: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let pane = self.chats.pane(key).ok_or_else(unavailable)?;
        if !pane.shows_home()
            || pane.session.pending_mode().is_some()
            || self.chats.home.jobs.len() >= 16
        {
            return Err(unavailable());
        }
        let (agent, carry) = self.like_chat(key).ok_or_else(unavailable)?;
        let source = Source {
            target: pane.target.clone(),
            cursor: pane.session.since(),
            files: pane.attachments.clone(),
            mode_option: pane
                .session
                .transcript()
                .option(sheprd_chat_protocol::OptionCategory::Mode)
                .map(|mode| mode.id.clone()),
        };
        let id = self.home_workspace(pane).ok_or_else(unavailable)?;
        let project = self.home_project(pane).ok_or_else(unavailable)?;
        let mut job = if let Some((host, target)) = pane.place.host.clone() {
            if !self
                .dispatch_candidates(&project.label, cx)
                .iter()
                .any(|candidate| {
                    candidate.endpoint_id == host && candidate.online && !candidate.current
                })
                || self.worktree_host_scope(&host, &target).is_none()
            {
                return Err(unavailable());
            }
            self.check_chat_host(&target, agent)?;
            let origin = self
                .dispatch_origin(
                    &id,
                    project.common.to_str().ok_or_else(unavailable)?,
                    &project.label,
                )
                .ok_or_else(unavailable)?;
            let destination = self.destination_of(&host, true).ok_or_else(unavailable)?;
            let dispatch = if pane.place.worktree {
                dispatch::Job::from_checkout(
                    origin,
                    destination,
                    self.pane_folder(key).ok_or_else(unavailable)?,
                )
            } else {
                dispatch::Job::on_host(origin, destination, Then::KeptWorkspace { label: None })
            };
            Job::new(
                host,
                target,
                agent,
                Some(text.to_owned()),
                Step::Dispatching(Box::new(dispatch)),
            )
        } else {
            let base = project.branch.as_ref().map_or_else(
                || "HEAD".to_owned(),
                |branch| format!("refs/heads/{branch}"),
            );
            self.local_chat_worktree(&id, None, Some(&base), agent, Some(text.to_owned()), cx)?
        };
        job.source = Some(source);
        job.carry = Some(carry);
        self.chats.home.jobs.push(job);
        Ok(())
    }

    fn check_chat_host(&self, target: &ConnectTarget, agent: Agent) -> Result<(), String> {
        let key = crate::config::chat::host_key(target);
        if !self.config.features.acp_chats
            || !self
                .config
                .chat
                .agents_for_host(key.as_deref())
                .allows(agent)
        {
            return Err(unavailable());
        }
        Ok(())
    }

    fn local_chat_worktree(
        &mut self,
        id: &str,
        branch: Option<String>,
        base: Option<&str>,
        agent: Agent,
        prompt: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<Job, String> {
        let endpoint = &self.endpoints[self.selected_endpoint];
        self.check_chat_host(&endpoint.connection.target, agent)?;
        let answer = KeptAnswer::for_chat();
        let job = Job::new(
            endpoint.id.clone(),
            endpoint.connection.target.clone(),
            agent,
            prompt,
            Step::Creating(answer.clone()),
        );
        self.create_kept_worktree_now(
            id,
            branch,
            base,
            Some(sheprd_backend::WorktreeBackend::CORE),
            answer,
            cx,
        )
        .map_err(|error| error.localize())?;
        Ok(job)
    }

    pub(crate) fn create_chat_worktree(
        &mut self,
        id: &str,
        branch: Option<String>,
        base: Option<&str>,
        agent: Agent,
        prompt: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<KeptAnswer, String> {
        if self.chats.home.jobs.len() >= 16 {
            return Err(unavailable());
        }
        let job = self.local_chat_worktree(id, branch, base, agent, prompt, cx)?;
        let answer = job.answer.clone();
        self.chats.home.jobs.push(job);
        Ok(answer)
    }
}

impl Job {
    fn new(
        host: String,
        target: ConnectTarget,
        agent: Agent,
        prompt: Option<String>,
        step: Step,
    ) -> Self {
        Self {
            source: None,
            host,
            target,
            agent,
            prompt,
            step,
            deadline: Instant::now() + LAUNCH_WAIT,
            mismatch: false,
            created: None,
            workspace: None,
            answer: Default::default(),
            carry: None,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
impl SheprdWindow {
    /// Replace only Git and spawning in tests. Discovery, delivery and
    /// acknowledgements still use the two real chat connections.
    pub(in crate::chat) fn track_home_for_test(
        &mut self,
        key: &str,
        endpoint: EndpointId,
        text: &str,
    ) {
        let pane = self.chats.pane(key).unwrap();
        let (agent, carry) = self.like_chat(key).unwrap();
        let mut job = Job::new(
            self.endpoints[self.selected_endpoint].id.clone(),
            ConnectTarget::Local,
            agent,
            Some(text.to_owned()),
            Step::Starting(endpoint),
        );
        job.carry = Some(carry);
        job.source = Some(Source {
            target: pane.target.clone(),
            cursor: pane.session.since(),
            files: pane.attachments.clone(),
            mode_option: pane
                .session
                .transcript()
                .option(sheprd_chat_protocol::OptionCategory::Mode)
                .map(|mode| mode.id.clone()),
        });
        self.chats.home.jobs.push(job);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[test]
fn a_slow_setup_leaves_time_for_the_first_prompt() {
    let mut job = Job::new(
        "local".into(),
        ConnectTarget::Local,
        Agent::Claude,
        Some("task".into()),
        Step::Creating(KeptAnswer::for_chat()),
    );
    let setup_at = job.deadline - Duration::from_secs(1);
    job.prepare(None, setup_at);
    let done = setup_at + Duration::from_secs(240);
    assert!(done < job.deadline);
    assert_eq!(job.deadline, setup_at + SETUP_WAIT);
    job.starting("fedcba9876543210fedcba9876543210".parse().unwrap(), done);
    assert_eq!(job.deadline, done + LAUNCH_WAIT);
    let caller =
        Duration::from_secs(sheprd_control_protocol::protocol::work::CHAT_CREATE_WAIT_SECONDS);
    assert!(LAUNCH_WAIT * 2 + SETUP_WAIT < caller);
}

//! What the agent sends: responses to the session's requests, session updates,
//! and its own requests (permission questions).

use acp::v1 as wire;
use serde_json::Value;
use sheprd_chat_protocol::{
    Agent, Change, NoticeLevel, OptionCategory, OptionKind, Permission, PermissionId,
    PermissionKind, PermissionOption, Question, Status, TurnEnd, TurnSummary,
};

use super::{Asked, Pending, Session, Update, now_ms};
use crate::{harness::steer, project, rpc::Inbound};

/// A configured ACP auth method. Never read or copy the agent's credential store.
fn auth_method(methods: &[wire::AuthMethod], requested: &str) -> Option<wire::AuthMethodId> {
    methods.iter().find_map(|method| match method {
        wire::AuthMethod::Agent(method) if method.id.0.as_ref() == requested => {
            Some(method.id.clone())
        }
        _ => None,
    })
}

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn agent(&mut self, inbound: Inbound) {
        match inbound {
            Inbound::Response { id, result } => {
                let wire::RequestId::Number(id) = id else {
                    return;
                };
                if let Some(pending) = self.pending.remove(&id) {
                    self.response(id, pending, result);
                }
            }
            // A resumed session replays history the transcript already
            // shows.
            Inbound::Notification { .. }
                if self.thread.replaying() || (!self.ready && self.idle.waking.is_some()) => {}
            Inbound::Notification { method, params } => match method.as_str() {
                "session/update" => self.session_update(params),
                "sheprd/codexLimit"
                    if self.config.harness == Some(Agent::Codex) && self.turn.is_none() =>
                {
                    self.quota(params["reset_ms"].as_u64(), false);
                }
                steer::STEERED => self.steer_notified(true, params),
                steer::UNSTEERED => self.steer_notified(false, params),
                crate::harness::reset::METHOD => self.conversation_reset(params),
                project::opencode::METHOD => {
                    if let Some(session) = &self.acp_session {
                        let changes = self.projector.opencode_child(
                            &self.transcript,
                            &session.0,
                            params,
                            now_ms(),
                        );
                        self.emit_all(changes);
                    }
                }
                _ => {}
            },
            Inbound::Request { id, method, params } => self.agent_request(id, &method, params),
            Inbound::Closed(Some(error)) => self.fail(&error.to_string()),
            Inbound::Closed(None) => {}
        }
    }

    fn response(&mut self, id: i64, pending: Pending, result: Result<Value, wire::Error>) {
        match pending {
            Pending::Authenticate { load_session } => self.authenticated(load_session, result),
            Pending::Initialize => self.initialized(result),
            Pending::NewSession | Pending::LoadSession => {
                self.session_opened(matches!(pending, Pending::LoadSession), result);
            }
            Pending::Prompt => self.turn_ended(id, result),
            Pending::Steer(prompt) => self.steer_answered(prompt, &result),
            Pending::SetOption => {
                self.option_set(result);
                self.carry_next();
            }
            Pending::SetMode(mode) => {
                self.mode_set(mode, result);
                self.carry_next();
            }
            Pending::SetModel(model) => {
                self.model_set(model, result);
                self.carry_next();
            }
        }
    }

    fn option_set(&mut self, result: Result<Value, wire::Error>) {
        match result {
            Ok(value) => {
                if let Some(options) = value.get("configOptions") {
                    let options = project::options(Some(options));
                    self.emit(Change::Options { options });
                    self.remember_picks();
                }
            }
            Err(error) => {
                let notice = self.projector.notice(
                    NoticeLevel::Warning,
                    format!("Could not change the setting: {}", error.message),
                );
                self.emit(notice);
            }
        }
    }

    fn mode_set(&mut self, mode: String, result: Result<Value, wire::Error>) {
        match result {
            Ok(_) => self.emit(Change::CurrentMode { id: mode }),
            Err(error) => {
                let notice = self.projector.notice(
                    NoticeLevel::Warning,
                    format!("Could not change mode: {}", error.message),
                );
                self.emit(notice);
            }
        }
    }

    fn model_set(&mut self, model: String, result: Result<Value, wire::Error>) {
        match result {
            Ok(_) => {
                let mut options = self.transcript.options.clone();
                if let Some(option) = options
                    .iter_mut()
                    .find(|option| option.id == project::models::OPTION_ID)
                    && let OptionKind::Select { current, .. } = &mut option.kind
                {
                    *current = model;
                    self.emit(Change::Options { options });
                    self.remember_picks();
                }
            }
            Err(error) => {
                let notice = self.projector.notice(
                    NoticeLevel::Warning,
                    format!("Could not change the setting: {}", error.message),
                );
                self.emit(notice);
            }
        }
    }

    fn auth_method_for(&self, agent: Agent) -> Option<wire::AuthMethodId> {
        let requested = match agent {
            Agent::Antigravity => self.config.antigravity_auth_method.as_deref(),
            Agent::Gemini => self.config.gemini_auth_method.as_deref(),
            _ => None,
        }?;
        auth_method(&self.auth_methods, requested)
    }

    fn auth_failed_message(&self, error: &wire::Error) -> String {
        let base = match &self.config.login_hint {
            Some(hint) => format!("{} needs you to sign in: {hint}", self.config.agent),
            None => format!("{} needs you to sign in first.", self.config.agent),
        };
        let detail = error.message.trim();
        let plain = detail.trim_end_matches('.');
        if plain.is_empty() || plain.eq_ignore_ascii_case("Authentication required") {
            base
        } else {
            format!("{base} ({detail})")
        }
    }

    fn initialized(&mut self, result: Result<Value, wire::Error>) {
        let response = match result.map(serde_json::from_value::<wire::InitializeResponse>) {
            Ok(Ok(response)) => response,
            Ok(Err(error)) => {
                return self.fail(&format!("The agent's handshake was invalid: {error}"));
            }
            Err(error) => {
                return self.fail(&format!(
                    "The agent refused the handshake: {}",
                    error.message
                ));
            }
        };
        let prompts = &response.agent_capabilities.prompt_capabilities;
        self.projector.opencode_children =
            response
                .agent_capabilities
                .meta
                .as_ref()
                .is_some_and(|meta| {
                    meta.get(project::opencode::CAPABILITY) == Some(&Value::Bool(true))
                });
        let native_steer = response
            .agent_capabilities
            .meta
            .as_ref()
            .is_some_and(|meta| meta.get(steer::CAPABILITY) == Some(&Value::Bool(true)));
        let hook_steer = !native_steer
            && self.config.listens
            && self
                .config
                .harness
                .is_some_and(crate::steer_hook::detect::installed);
        self.hook_steer.reset(hook_steer);
        self.can_steer = native_steer || hook_steer;
        self.accepts = crate::files::Accepts {
            embedded: prompts.embedded_context,
            image: prompts.image,
        };
        self.auth_methods = response.auth_methods;
        let load_session = response.agent_capabilities.load_session;
        self.can_load_session = load_session;
        if self.config.harness == Some(Agent::Antigravity)
            && let Some(method_id) = self.auth_method_for(Agent::Antigravity)
        {
            self.authenticate(method_id, load_session);
        } else {
            self.open_session(load_session);
        }
    }

    fn authenticated(&mut self, load_session: bool, result: Result<Value, wire::Error>) {
        match result {
            Ok(value) => match serde_json::from_value::<wire::AuthenticateResponse>(value) {
                Ok(_) => {
                    self.set_auth_prompt(None);
                    self.finish_sign_in();
                    self.open_session(load_session);
                }
                Err(error) => self.fail(&format!(
                    "{} returned an invalid authentication response: {error}",
                    self.config.agent
                )),
            },
            Err(error) => {
                let message = self.auth_failed_message(&error);
                self.offer_agent_auth(message.clone());
                self.fail(&message);
            }
        }
    }

    fn open_session(&mut self, can_load: bool) {
        let cwd = self.config.cwd.clone();
        match self.config.load.clone() {
            Some(id) if can_load => {
                let id = wire::SessionId::new(id);
                self.acp_session = Some(id.clone());
                self.loading = Some(super::harness::Replay::after(&self.transcript));
                self.request(
                    "session/load",
                    &wire::LoadSessionRequest::new(id, cwd).mcp_servers(self.mcp_servers()),
                    Pending::LoadSession,
                );
            }
            Some(id) if self.config.require_load => {
                self.fail(&format!(
                    "{} cannot continue session {id}, so no new session was started.",
                    self.config.agent
                ));
            }
            load => {
                if load.is_some() {
                    self.thread.resume_failed();
                    let notice = self.projector.notice(
                        NoticeLevel::Warning,
                        "This agent cannot continue a session; starting a new one.",
                    );
                    self.emit(notice);
                }
                self.request(
                    "session/new",
                    &wire::NewSessionRequest::new(cwd).mcp_servers(self.mcp_servers()),
                    Pending::NewSession,
                );
            }
        }
    }

    /// The MCP servers an ACP agent's session gets: the one reading the
    /// chat's thread and those the chat was started with, when the agent
    /// takes them in its session.
    fn mcp_servers(&self) -> Vec<wire::McpServer> {
        self.config.given.in_session()
    }

    fn session_opened(&mut self, loaded: bool, result: Result<Value, wire::Error>) {
        self.loading = None;
        let mut value = match result {
            Ok(value) => value,
            // An agent switched back to that cannot continue its earlier
            // session starts a new one, and is handed the conversation.
            Err(error) if loaded && self.thread.replaying() && !self.config.require_load => {
                self.thread.resume_failed();
                let notice = self.projector.notice(
                    NoticeLevel::Warning,
                    format!(
                        "{} could not continue its earlier session ({}); starting a new one.",
                        self.config.agent, error.message
                    ),
                );
                self.emit(notice);
                self.acp_session = None;
                let cwd = self.config.cwd.clone();
                self.request(
                    "session/new",
                    &wire::NewSessionRequest::new(cwd).mcp_servers(self.mcp_servers()),
                    Pending::NewSession,
                );
                return;
            }
            Err(error) => {
                if error.code == wire::Error::auth_required().code {
                    if !self.auth_attempted
                        && let Some(method_id) = self
                            .config
                            .harness
                            .and_then(|agent| self.auth_method_for(agent))
                    {
                        self.acp_session = None;
                        self.authenticate(method_id, self.can_load_session);
                        return;
                    }
                    let message = self.auth_failed_message(&error);
                    self.offer_agent_auth(message.clone());
                    return self.fail(&message);
                }
                return self.fail(&format!("Could not start the session: {}", error.message));
            }
        };
        // Both native bridges return the ID they opened. A different (or
        // missing) ID cannot safely receive a sleeping chat's queued prompt.
        if self.idle.waking.is_some()
            && (!loaded
                || value.get("sessionId").and_then(Value::as_str) != self.config.load.as_deref())
        {
            return self.fail("The agent did not resume the original session.");
        }
        // Read apart from the rest, so a setting of a kind this program does
        // not know cannot fail the whole session.
        let options = value
            .as_object_mut()
            .and_then(|object| object.remove("configOptions"));
        let models = value
            .as_object_mut()
            .and_then(|object| object.remove("models"));
        let mut options = project::options(options.as_ref());
        self.legacy_model_option = false;
        if !options
            .iter()
            .any(|option| option.category == OptionCategory::Model)
            && let Some(model) = project::models::option(models.as_ref())
        {
            options.push(model);
            self.legacy_model_option = true;
        }
        let modes = if loaded {
            serde_json::from_value::<wire::LoadSessionResponse>(value)
                .map(|response| response.modes)
                .unwrap_or_default()
        } else {
            match serde_json::from_value::<wire::NewSessionResponse>(value) {
                Ok(response) => {
                    self.acp_session = Some(response.session_id);
                    response.modes
                }
                Err(error) => {
                    return self.fail(&format!("The agent's session was invalid: {error}"));
                }
            }
        };
        let Some(id) = self.acp_session.clone() else {
            return;
        };
        let waking = self.idle.waking.is_some();
        if !waking {
            self.open_history(&id.0, loaded);
        }
        if loaded && !waking {
            self.thread.seed(&self.transcript.entries);
            if let Some(prompt) = self.thread.first_prompt().map(str::to_owned) {
                self.keep_started(&prompt);
            }
        }
        self.ready = true;
        (self.report)(Update::Opened(id.0.to_string()));
        self.keep_opened(id.0.as_ref());
        let continued = self.continued(loaded);
        self.emit(Change::Session {
            session: Some(sheprd_chat_protocol::SessionInfo {
                restored_entries: self.restored_entries(),
                can_steer: self.can_steer,
                continued,
                cwd: Some(self.config.cwd.display().to_string()),
                id: id.0.to_string(),
                title: None,
            }),
        });
        // The session's answer replaces whatever the chat showed while it
        // started, the agent's known settings included, even when it
        // offers none.
        let modes = modes.map(project::modes);
        if self.transcript.modes != modes {
            self.emit(Change::Modes { modes });
        }
        if self.transcript.options != options {
            self.emit(Change::Options { options });
        }
        self.learn(loaded);
        self.projector.close();
        if !waking {
            self.hand_over(loaded);
        }
        self.sign_in_ready();
        if loaded {
            // Native processes can start with default settings even on load.
            // Restore this pane's choices before draining its wake-up queue.
            self.config.settings = self.idle.waking.take();
        }
        self.carry_picks(loaded);
        self.apply_pending_model();
        self.carry_deferred();
        if waking {
            self.idle.waking.clone_from(&self.config.settings);
        } else {
            self.note_carried();
        }
        // An idle snapshot promises that the first prompt can run with
        // the permissions it shows. Keep starting until the last reply.
        if self.carrying() {
            self.carry_next();
        } else {
            self.status(Status::Idle);
            self.next_queued();
        }
    }

    /// The notice under the conversation a continued session brought with
    /// it, which the chat's first session places as it opens and every
    /// later one, after a switch of agent too, keeps. A chat whose first
    /// session is new, or brought nothing, has none.
    fn continued(&mut self, loaded: bool) -> Option<sheprd_chat_protocol::EntryId> {
        if let Some(divider) = self.divider {
            return divider;
        }
        let divider = self.place_divider(loaded);
        self.divider = Some(divider);
        divider
    }

    fn place_divider(&mut self, loaded: bool) -> Option<sheprd_chat_protocol::EntryId> {
        let brought = self.transcript.entries.iter().any(|entry| {
            matches!(
                entry.kind,
                sheprd_chat_protocol::EntryKind::User { .. }
                    | sheprd_chat_protocol::EntryKind::Agent { .. }
            )
        });
        if !loaded || !brought {
            return None;
        }
        let notice = self.projector.notice(
            NoticeLevel::Info,
            format!("Continued from {}'s earlier session", self.config.agent),
        );
        let Change::Push { entry } = &notice else {
            return None;
        };
        let id = entry.id;
        self.emit(notice);
        Some(id)
    }

    /// The agent that took over opened its session: prepare what it is
    /// handed with the next prompt, and say so.
    fn hand_over(&mut self, loaded: bool) {
        let Some(agent) = self.config.harness else {
            return;
        };
        // The thread's file holds the whole conversation, which the
        // transcript's window may not.
        let kept = self.kept_conversation();
        let tool = kept.is_some() && self.config.given.reads();
        let (entries, trimmed) = match &kept {
            Some(contents) => (contents.entries.as_slice(), contents.trimmed.as_slice()),
            None => (self.transcript.entries.as_slice(), &[][..]),
        };
        let Some((joining, handoff)) = self.thread.opened(agent, loaded, entries, tool, trimmed)
        else {
            return;
        };
        let from = self.thread.before();
        let handoff = self.projector.handoff(sheprd_chat_protocol::HandedOver {
            from,
            kept: handoff.kept,
            omitted: handoff.omitted,
            resumed: matches!(joining, super::thread::Joining::Resume { .. }),
            to: agent,
        });
        self.emit(handoff);
    }

    fn session_update(&mut self, mut params: Value) {
        self.watchdog.touch(std::time::Instant::now());
        let ours = params
            .get("sessionId")
            .and_then(Value::as_str)
            .is_some_and(|id| self.acp_session.as_ref().is_some_and(|ours| *ours.0 == *id));
        let update = params.get("update");
        if ours
            && update.and_then(|update| update.get("sessionUpdate"))
                == Some(&"config_option_update".into())
        {
            let options = project::options(update.and_then(|update| update.get("configOptions")));
            return self.emit(Change::Options { options });
        }
        if ours
            && self.config.harness == Some(Agent::Kimi)
            && let Some(update) = params.get_mut("update")
        {
            project::kimi::normalize(update);
        }
        // An update from a newer protocol revision may not decode; it is
        // skipped rather than ending the session.
        let Ok(notification) = serde_json::from_value::<wire::SessionNotification>(params) else {
            return;
        };
        if self.acp_session.as_ref() != Some(&notification.session_id) {
            return;
        }
        let mut update = notification.update;
        // A hook-steered prompt was already shown in the transcript when popped;
        // suppress a mid-turn echo if the agent replays the injected user step.
        if self.turn.is_some()
            && let wire::SessionUpdate::UserMessageChunk(chunk) = &update
            && let wire::ContentBlock::Text(content) = &chunk.content
            && self.hook_steer.consume_echo(&content.text)
        {
            return;
        }
        // A conversation the agent replays holds Sheprd's notes ahead of
        // the person's words: they are hidden, as when they were sent, and
        // say what the agent was already told.
        if let wire::SessionUpdate::UserMessageChunk(chunk) = &mut update
            && let wire::ContentBlock::Text(content) = &mut chunk.content
            && let Some((note, rest)) = crate::context::split(&content.text)
        {
            self.context.heard(note);
            self.replayed_note = Some(note.to_owned());
            if rest.is_empty() {
                return;
            }
            content.text = rest.to_owned();
        }
        self.commands.keep(&update);
        let mut changes = self.projector.update(&self.transcript, update, now_ms());
        // The note goes with the words that follow it, and with nothing
        // after something else began.
        for change in &mut changes {
            if let Change::Push { entry } = change {
                let note = self.replayed_note.take();
                if let sheprd_chat_protocol::EntryKind::User {
                    guest, note: kept, ..
                } = &mut entry.kind
                {
                    // A guest's words stay theirs when replayed.
                    *guest = note.as_deref().and_then(crate::context::guest_of);
                    *kept = note.map(project::bounded);
                }
            }
        }
        self.emit_all(changes);
    }

    fn agent_request(&mut self, id: wire::RequestId, method: &str, params: Value) {
        self.watchdog.touch(std::time::Instant::now());
        if method != "session/request_permission" {
            // The session advertises no file system, terminal, or elicitation
            // support, so the agent has nothing else to ask for.
            let _ = self
                .outbox
                .respond(&id, Err(wire::Error::method_not_found()));
            return;
        }
        let request = match serde_json::from_value::<wire::RequestPermissionRequest>(params) {
            Ok(request) if self.acp_session.as_ref() == Some(&request.session_id) => request,
            _ => {
                let _ = self.outbox.respond(&id, Err(wire::Error::invalid_params()));
                return;
            }
        };
        let call_id = request.tool_call.tool_call_id.0.to_string();
        let mut question = request
            .meta
            .as_ref()
            .and_then(|meta| meta.get(crate::harness::out::QUESTION))
            .and_then(|question| serde_json::from_value::<Question>(question.clone()).ok());
        if let Some(q) = &mut question {
            // A bridge can opt into file answers, but cannot choose or reuse a token.
            q.file_token = request
                .meta
                .as_ref()
                .is_some_and(|m| {
                    m.get(crate::harness::out::QUESTION_FILES) == Some(&Value::Bool(true))
                })
                .then(sheprd_chat_protocol::CommandId::random);
        }
        let fields = request.tool_call.fields;
        let title = fields.title.clone();
        let tool = self.projector.tool(&self.transcript, &call_id, |tool| {
            project::apply_fields(tool, fields);
        });
        let title = title
            .or_else(|| match &tool {
                Change::Push { entry } | Change::Replace { entry } => match &entry.kind {
                    sheprd_chat_protocol::EntryKind::Tool(tool) => Some(tool.title.clone()),
                    _ => None,
                },
                _ => None,
            })
            .unwrap_or_else(|| "The agent asks for permission".to_owned());
        self.emit(tool);
        self.next_permission += 1;
        let permission = PermissionId(self.next_permission);
        let options: Vec<PermissionOption> = request
            .options
            .into_iter()
            .map(|option| PermissionOption {
                id: option.option_id.0.to_string(),
                // An option only a person may choose is never an allow that
                // auto-accepting takes.
                kind: match option.kind {
                    _ if option.meta.as_ref().is_some_and(|meta| {
                        meta.get(crate::harness::out::MANUAL) == Some(&Value::Bool(true))
                    }) =>
                    {
                        PermissionKind::Other
                    }
                    wire::PermissionOptionKind::AllowOnce => PermissionKind::AllowOnce,
                    wire::PermissionOptionKind::AllowAlways => PermissionKind::AllowAlways,
                    wire::PermissionOptionKind::RejectOnce => PermissionKind::RejectOnce,
                    wire::PermissionOptionKind::RejectAlways => PermissionKind::RejectAlways,
                    _ => PermissionKind::Other,
                },
                name: option.name,
            })
            .collect();
        self.asked.insert(
            permission,
            Asked {
                options: options.iter().map(|option| option.id.clone()).collect(),
                request: id,
            },
        );
        self.emit(Change::PermissionAsked {
            permission: Permission {
                guest: None,
                call_id: Some(call_id),
                id: permission,
                options,
                question,
                title,
            },
        });
        self.auto_answer(permission);
    }

    /// Answers one permission request, with an option or as cancelled.
    pub(super) fn resolve(&mut self, permission: PermissionId, option: Option<&str>) {
        let outcome = match option {
            Some(option) => wire::RequestPermissionOutcome::Selected(
                wire::SelectedPermissionOutcome::new(option.to_owned()),
            ),
            None => wire::RequestPermissionOutcome::Cancelled,
        };
        self.respond(permission, outcome);
    }

    /// Answers a question with the person's choices or words, through the
    /// option the agent's bridge reads them from.
    pub(super) fn resolve_answers(&mut self, permission: PermissionId, answers: Vec<String>) {
        let mut meta = serde_json::Map::new();
        meta.insert(crate::harness::out::ANSWERS.to_owned(), answers.into());
        let selected =
            wire::SelectedPermissionOutcome::new(crate::harness::out::ANSWERS).meta(Some(meta));
        self.respond(
            permission,
            wire::RequestPermissionOutcome::Selected(selected),
        );
    }

    fn respond(&mut self, permission: PermissionId, outcome: wire::RequestPermissionOutcome) {
        let Some(asked) = self.asked.remove(&permission) else {
            return;
        };
        self.watchdog.touch(std::time::Instant::now());
        let response = wire::RequestPermissionResponse::new(outcome);
        let result = serde_json::to_value(response).map_err(|_| wire::Error::internal_error());
        if let Err(error) = self.outbox.respond(&asked.request, result) {
            self.fail(&error.to_string());
        }
        self.emit(Change::PermissionResolved { id: permission });
    }

    pub(super) fn resolve_all(&mut self) {
        let mut asked: Vec<PermissionId> = self.asked.keys().copied().collect();
        asked.sort();
        for permission in asked {
            self.resolve(permission, None);
        }
    }

    fn turn_ended(&mut self, id: i64, result: Result<Value, wire::Error>) {
        if self.turn != Some(id) {
            return;
        }
        self.turn = None;
        self.watchdog.clear();
        self.resolve_all();
        self.projector.close();
        let codex_turn = result.as_ref().ok().and_then(|value| {
            value
                .get("sheprdCodexTurn")?
                .as_str()?
                .parse::<uuid::Uuid>()
                .ok()
        });
        let tokens = result.as_ref().ok().and_then(project::tokens);
        let patch = result
            .as_ref()
            .ok()
            .and_then(|value| value.get("sheprdTurnPatch")?.as_str())
            .filter(|patch| patch.len() <= project::MAX_ENTRY_TEXT)
            .map(str::to_owned);
        let quota = result
            .as_ref()
            .err()
            .and_then(|e| e.data.as_ref())
            .filter(|data| {
                self.config.harness == Some(Agent::Codex) && data["sheprd_codex_limit"] == true
            })
            .map(|data| data["reset_ms"].as_u64());
        let (end, tokens, error, needs_auth) =
            match result.map(serde_json::from_value::<wire::PromptResponse>) {
                Ok(Ok(response)) => {
                    let end = match response.stop_reason {
                        wire::StopReason::EndTurn => TurnEnd::Done,
                        wire::StopReason::Cancelled => TurnEnd::Cancelled,
                        wire::StopReason::MaxTokens | wire::StopReason::MaxTurnRequests => {
                            TurnEnd::Limit
                        }
                        wire::StopReason::Refusal => TurnEnd::Refused,
                        _ => TurnEnd::Other,
                    };
                    // The agent answered, so it is signed in: elsewhere, if
                    // the prompt to do so is still open here.
                    if end == TurnEnd::Done && self.auth_runner.is_none() {
                        self.set_auth_prompt(None);
                    }
                    (end, tokens, None, false)
                }
                Ok(Err(_)) => (TurnEnd::Other, None, None, false),
                Err(error) if error.code == wire::Error::auth_required().code => (
                    TurnEnd::Failed,
                    None,
                    Some(self.auth_failed_message(&error)),
                    true,
                ),
                Err(error) => (TurnEnd::Failed, None, Some(error.message), false),
            };
        let ended =
            self.projector
                .direct_turn_ended(&self.transcript, now_ms(), end == TurnEnd::Done);
        self.emit_all(ended);
        // A turn the agent rejected may not have read the handoff it
        // carried, so the next prompt carries it again.
        let arrived = self.thread.turn_ended(end);
        if let Some(error) = error {
            if needs_auth {
                self.offer_agent_auth(error.clone());
            }
            let notice = self.projector.notice(NoticeLevel::Error, error);
            self.emit(notice);
        }
        let started = self
            .transcript
            .turn
            .map_or_else(now_ms, |turn| turn.started_ms);
        let ended = now_ms();
        let summary = self.projector.turn(TurnSummary {
            patch,
            duration_ms: ended.saturating_sub(started),
            ended_ms: Some(ended),
            end,
            tokens,
        });
        self.idle.finished(end);
        self.emit(summary);
        if end == TurnEnd::Done
            && self.config.harness == Some(Agent::Codex)
            && let Some(turn) = codex_turn
            && let Some(through) = self.transcript.last_entry_id()
            && let Some(session) = self
                .transcript
                .session
                .as_ref()
                .and_then(|s| s.id.parse().ok())
            && let Some(thread) = &mut self.transcript.thread
        {
            use sheprd_chat_protocol::thread::continuation::CodexPoint;
            let points = &mut thread.codex_points;
            points.push(CodexPoint {
                through,
                session,
                turn,
            });
            points.drain(
                ..points
                    .len()
                    .saturating_sub(sheprd_chat_protocol::thread::MAX_CODEX_POINTS),
            );
            self.thread_changed();
        }
        self.emit(Change::Turn { turn: None });
        if matches!(self.transcript.status, Status::Working) {
            self.status(Status::Idle);
        }
        self.keep_entries();
        if let Some(job) = arrived {
            self.finish_arrival(job);
        }
        self.turn_ended_steering();
        if let Some(reset) = quota {
            self.quota(reset, true);
        }
        if self.run_pending_switch(end == TurnEnd::Cancelled) {
            return;
        }
        self.next_queued();
    }

    pub(super) fn exited(&mut self, code: Option<i32>, stderr: &[String]) {
        let summary = match code {
            Some(5) if self.config.harness == Some(Agent::Muse) && self.acp_session.is_none() => {
                "Muse Code could not start ACP. Check `muse acp --help` on this host and verify ACP is enabled for your build.".to_owned()
            }
            Some(0) => format!("{} exited.", self.config.agent),
            Some(code) => format!("{} exited with status {code}.", self.config.agent),
            None => format!("{} was stopped.", self.config.agent),
        };
        let mut message = summary.clone();
        if !stderr.is_empty() && code != Some(0) {
            message.push('\n');
            message.push_str(&stderr.join("\n"));
        }
        self.asked.clear();
        self.drop_guests(sheprd_chat_protocol::Rejection::NotReady);
        let pending: Vec<PermissionId> = self.transcript.permissions.iter().map(|p| p.id).collect();
        for id in pending {
            self.emit(Change::PermissionResolved { id });
        }
        self.cancel_sign_in();
        self.pending.clear();
        self.pending_model = None;
        self.pending_switch = None;
        self.turn = None;
        self.watchdog.clear();
        self.ready = false;
        if self.transcript.turn.is_some() {
            self.emit(Change::Turn { turn: None });
        }
        self.clear_queue();
        let gone = project::kill_all(&self.transcript, now_ms());
        self.emit_all(gone);
        let level = if code == Some(0) {
            NoticeLevel::Info
        } else {
            NoticeLevel::Error
        };
        let notice = self.projector.notice(level, message);
        self.emit(notice);
        let restarts = self.restarts();
        self.status(Status::Exited {
            message: summary,
            restarts,
        });
        self.keep_entries();
    }
}

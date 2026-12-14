//! What clients ask for.

use acp::v1 as wire;
use sheprd_chat_protocol::{
    Attachment, Author, Change, Command, CommandId, Draft, MAX_ATTACHMENTS, MAX_PROMPT_SIZE,
    OptionValue, Origin, PermissionId, Queued, Rejection, Status, Turn,
};

use crate::project::STOP_METHOD;
use crate::session::{ConnId, Pending, Session, Update};

/// A prompt ready for the agent, and what the transcript shows of it.
#[derive(Debug)]
pub(super) struct Outgoing {
    pub(super) blocks: Vec<wire::ContentBlock>,
    pub(super) files: usize,
    /// Who wrote it, when the person allowed a guest's prompt.
    pub(super) guest: Option<sheprd_chat_protocol::Guest>,
    pub(super) handoff: Option<String>,
    /// Plain-text rendering of `blocks` with each prepared attachment bound to
    /// its own path, for hook-based steering.
    pub(super) hook_text: String,
    pub(super) images: Vec<sheprd_chat_protocol::Image>,
    pub(super) sent: Option<String>,
    pub(super) shown: String,
}

/// Prompts waiting behind a turn, and their text in bytes: the queue is
/// copied into every change and snapshot, so it stays well inside a frame.
const MAX_QUEUED: usize = 32;
const MAX_QUEUED_TEXT: usize = 1024 * 1024;

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn command(&mut self, conn: ConnId, id: CommandId, command: Command) {
        // A guest connection is one before anything else, so a resend
        // answered from `handled` cannot slip past it.
        if super::guests::relayed(&command).is_some() {
            self.guests.relays(conn);
        } else if self.guests.is_guest(conn) {
            // Not recorded: the refusal is the connection's, not the
            // command's.
            return self.send_to(
                conn,
                sheprd_chat_protocol::ServerMessage::Ack {
                    id,
                    rejected: Some(Rejection::GuestOnly),
                },
            );
        }
        if let Command::LoadHistory { before, limit } = command {
            self.load_history(conn, id, before, limit);
            self.send_to(
                conn,
                sheprd_chat_protocol::ServerMessage::Ack { id, rejected: None },
            );
            return;
        }
        if let Command::LoadMedia { id: media_id } = command {
            self.load_media(conn, id, media_id);
            return;
        }
        if let Command::LoadOutline { before } = command {
            self.load_outline(conn, id, before);
            self.send_to(
                conn,
                sheprd_chat_protocol::ServerMessage::Ack { id, rejected: None },
            );
            return;
        }
        if let Some((_, rejected)) = self.handled.iter().find(|(handled, _)| *handled == id) {
            let rejected = *rejected;
            return self.send_to(
                conn,
                sheprd_chat_protocol::ServerMessage::Ack { id, rejected },
            );
        }
        if let Command::SyncHandoff { thread, locked } = command {
            let result = self.sync_handoff(thread, locked);
            return self.ack(conn, id, result.err());
        }
        if self.transcript.read_only {
            return self.ack(conn, id, Some(Rejection::NotReady));
        }
        match self.guest_command(conn, id, &command) {
            Some(Some(rejected)) => return self.ack(conn, id, Some(rejected)),
            // The person decides; the outcome is acknowledged then.
            Some(None) => return,
            None => {}
        }
        let rejected = match command {
            Command::BoundPrompt {
                endpoint,
                key,
                idle_only,
                text,
            } => {
                // No other command can run between this check and prompt().
                // Also refuse mode changes awaiting an agent response.
                let binding =
                    sheprd_chat_protocol::automation::chat_key(&endpoint, &self.transcript);
                if binding.as_deref() != Some(key.as_str())
                    || self.pending_switch.is_some()
                    || self.pending.values().any(|p| {
                        matches!(
                            p,
                            Pending::SetMode(_) | Pending::SetOption | Pending::SetModel(_)
                        )
                    })
                    || self.transcript.auth.is_some()
                    || !self.ready
                    || self.carrying()
                    || !matches!(self.transcript.status, Status::Idle | Status::Working)
                {
                    Err(Rejection::NotReady)
                } else if idle_only
                    && (self.turn.is_some()
                        || self.transcript.status != Status::Idle
                        || self.transcript.is_blocked()
                        || !self.transcript.queued.is_empty())
                {
                    Err(Rejection::WatchBusy)
                } else {
                    self.prompt(id, text, vec![], None)
                }
            }
            Command::DeliverPrompt {
                target,
                draft_editor,
                text,
                attachments,
                origin,
            } => {
                if !target.matches(&self.transcript, self.cursor())
                    || text.trim_start().starts_with('/')
                {
                    Err(Rejection::NotReady)
                } else {
                    // Never clear a newer draft (including identical words
                    // typed by another client) on delayed delivery.
                    let clear = draft_editor.filter(|editor| {
                        self.transcript
                            .draft
                            .as_ref()
                            .is_some_and(|draft| draft.editor == *editor && draft.text == text)
                    });
                    let result = self.prompt(id, text, attachments, Some(origin));
                    if result.is_ok()
                        && let Some(editor) = clear
                    {
                        let _ = self.set_draft(String::new(), editor);
                    }
                    result
                }
            }
            Command::Inbox { edit } => self.edit_inbox(edit),
            Command::Prompt {
                text,
                attachments,
                origin,
            } => self.prompt(id, text, attachments, origin),
            Command::Cancel => self.cancel(),
            Command::Answer { option, permission } => self.answer(permission, &option),
            Command::AnswerQuestion {
                answers,
                permission,
            } => self.answer_question(permission, answers),
            Command::SetMode { id } => self.set_mode(id),
            Command::SetOption { id, value } => self.set_option(id, &value),
            Command::EditQueued {
                id,
                edit_token,
                text,
                keep,
                attachments,
            } => self.edit_queued(id, edit_token, text, &keep, attachments),
            Command::AnswerWithFile {
                permission,
                file_token,
                text,
                attachment,
            } => self.answer_with_file(permission, file_token, &text, &attachment),
            Command::Unqueue { id } => self.unqueue(id),
            Command::SendNow { id } => self.send_now(id),
            Command::SetAutoAccept { on } => {
                self.set_auto_accept(on);
                Ok(())
            }
            Command::StopActivity { call_id } => self.stop_activity(&call_id),
            Command::SetAgent { agent } => self.set_agent(agent),
            Command::SwitchAgent {
                agent,
                model,
                when_idle,
            } => self.switch_agent(agent, model, when_idle),
            Command::AddPullRequest { url } => self.add_pull_request(&url),
            Command::SetDraft { text, editor } => self.set_draft(text, editor),
            Command::StartAuth { method_id } => self.start_auth(method_id),
            Command::SubmitAuthCode { value } => self.submit_auth_code(value),
            Command::CancelAuth => self.cancel_auth(),
            Command::Restart => self.restart_stopped(),
            Command::ShowComponent { id, source } => self.show_component(&id, &source),
            Command::UpsertRailPanel { panel } => self.upsert_rail_panel(*panel),
            Command::RemoveRailPanel { id } => self.remove_rail_panel(&id),
            Command::UpsertWorktreeRailPanel { panel } => self.upsert_worktree_rail_panel(*panel),
            Command::RemoveWorktreeRailPanel { id } => self.remove_worktree_rail_panel(&id),
            Command::SyncHandoff { .. } => Err(Rejection::Unsupported),
            // Answered above.
            Command::LoadHistory { .. }
            | Command::LoadMedia { .. }
            | Command::LoadOutline { .. }
            | Command::GuestPrompt { .. } => Err(Rejection::Other),
        }
        .err();
        self.ack(conn, id, rejected);
    }

    fn sync_handoff(
        &mut self,
        id: sheprd_chat_protocol::thread::ThreadId,
        locked: bool,
    ) -> Result<(), Rejection> {
        use sheprd_chat_protocol::continuation::{self, Fence};
        if self.transcript.thread.as_ref().map(|t| t.id) != Some(id) {
            return Err(Rejection::NotReady);
        }
        let keep = self.keep.as_ref().ok_or(Rejection::NotReady)?;
        let fence = continuation::read(&keep.dir, id).map_err(|_| Rejection::NotReady)?;
        if locked
            != matches!(
                fence,
                Some(Fence::Preparing { .. } | Fence::Moved { .. } | Fence::Receiving { .. })
            )
        {
            return Err(Rejection::NotReady);
        }
        if let Some(Fence::Preparing { last, .. }) = fence {
            if !continuation::idle(&self.transcript)
                || self.transcript.last_entry_id() != Some(last)
                || !self.ready
                || self.carrying()
                || self.turn.is_some()
            {
                return Err(Rejection::NotReady);
            }
            self.keep_entries();
            if self.keep.is_none() {
                return Err(Rejection::NotReady);
            }
        }
        if self.transcript.read_only != locked {
            self.transcript.read_only = locked;
            self.replace_snapshot();
        }
        Ok(())
    }

    pub(super) fn prompt(
        &mut self,
        id: CommandId,
        text: String,
        attachments: Vec<Attachment>,
        origin: Option<Origin>,
    ) -> Result<(), Rejection> {
        if self.transcript.read_only {
            return Err(Rejection::NotReady);
        }
        if text.trim().is_empty() && attachments.is_empty() {
            return Err(Rejection::EmptyPrompt);
        }
        if attachments.len() > MAX_ATTACHMENTS {
            return Err(Rejection::TooManyAttachments);
        }
        if !attachments.iter().all(crate::files::readable) {
            return Err(Rejection::UnknownFile);
        }
        if text.len() > MAX_PROMPT_SIZE {
            return Err(Rejection::PromptTooLong);
        }
        if !self.transcript.status.accepts_prompts() {
            return Err(Rejection::NotReady);
        }
        self.wake();
        // The agent exited: it starts again, and the prompt waits for it.
        if matches!(self.transcript.status, Status::Exited { .. }) {
            if !self.restarts() {
                return Err(Rejection::NotReady);
            }
            self.restart();
        }
        if self.turn.is_some() || !self.ready || self.carrying() {
            let waiting = &self.transcript.queued;
            let text_size: usize = waiting.iter().map(|queued| queued.text.len()).sum();
            if waiting.len() >= MAX_QUEUED || text_size + text.len() > MAX_QUEUED_TEXT {
                return Err(Rejection::QueueFull);
            }
            let mut queued = self.transcript.queued.clone();
            queued.push(Queued {
                edit_token: origin
                    .as_ref()
                    .is_none_or(|o| o.guest.is_none())
                    .then(CommandId::random),
                guest: origin.as_ref().and_then(|origin| origin.guest.clone()),
                attachments,
                id,
                held: false,
                steered: false,
                text,
            });
            if let Some(origin) = origin {
                self.queued_origins.insert(id, origin);
            }
            self.queue_changed(queued);
            return Ok(());
        }
        self.send_prompt(&text, &attachments, origin);
        Ok(())
    }

    /// Sends a prompt with its files, read now, and shows it in the
    /// transcript.
    fn send_prompt(&mut self, text: &str, attachments: &[Attachment], origin: Option<Origin>) {
        if let Some(outgoing) = self.outgoing(text, attachments, origin, true) {
            self.send_outgoing(outgoing);
        }
    }

    /// A prompt as the agent gets it: the text with a line per file shown
    /// in the transcript, then the pictures. What Sheprd tells the agent
    /// besides goes first, and the transcript leaves it out. A prompt that
    /// starts a turn carries the conversation an agent that took over
    /// hears next; one steered into a running turn does not.
    pub(super) fn outgoing(
        &mut self,
        text: &str,
        attachments: &[Attachment],
        origin: Option<Origin>,
        starts_turn: bool,
    ) -> Option<Outgoing> {
        self.acp_session.as_ref()?;
        let prepared: Vec<_> = attachments
            .iter()
            .map(|attachment| {
                (
                    attachment.path.as_str(),
                    crate::files::prepare(attachment, self.accepts),
                )
            })
            .collect();
        let mut shown = text.to_owned();
        for attachment in attachments {
            if !shown.is_empty() {
                shown.push('\n');
            }
            shown.push_str(sheprd_chat_protocol::ATTACHED);
            shown.push_str(attachment.name());
        }
        let mut blocks = Vec::with_capacity(prepared.len() + 3);
        let mut hook_parts = Vec::with_capacity(prepared.len() + 3);
        self.context
            .running(crate::context::Running::of(&self.transcript));
        let guest = origin.as_ref().and_then(|origin| origin.guest.clone());
        // An agent runs one of its slash commands only when the prompt
        // starts with it: the note and handoff wait for the next prompt.
        // A guest's command keeps the note that marks it as a guest's.
        let command = guest.is_none() && self.runs_command(text);
        let note = if command {
            None
        } else {
            self.context.before_prompt(origin, text)
        };
        if let Some(note) = &note {
            let block = wire::ContentBlock::Text(wire::TextContent::new(note));
            if let Some(part) = crate::steer_hook::block_text(&block, None) {
                hook_parts.push(part);
            }
            blocks.push(block);
        }
        let handoff = (starts_turn && !command)
            .then(|| self.thread.take_handoff())
            .flatten();
        if let Some(handoff) = &handoff {
            let block = wire::ContentBlock::Text(wire::TextContent::new(handoff));
            if let Some(part) = crate::steer_hook::block_text(&block, None) {
                hook_parts.push(part);
            }
            blocks.push(block);
        }
        // The transcript keeps what went ahead of the person's words apart
        // from them, for a client to show when asked.
        let sent = [note.as_deref(), handoff.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let sent = (!sent.is_empty()).then(|| sent.join("\n\n"));
        if !text.trim().is_empty() {
            let text = match &guest {
                Some(guest) => self.context.guest_words(guest, text),
                None => text.to_owned(),
            };
            let block = wire::ContentBlock::Text(wire::TextContent::new(text));
            if let Some(part) = crate::steer_hook::block_text(&block, None) {
                hook_parts.push(part);
            }
            blocks.push(block);
        }
        let mut images = Vec::new();
        let mut by_path = Vec::new();
        for (path, item) in prepared {
            if item.image.is_none() {
                by_path.push(std::path::PathBuf::from(path));
            }
            images.extend(item.image);
            if let Some(part) = crate::steer_hook::block_text(&item.block, Some(path)) {
                hook_parts.push(part);
            }
            blocks.push(item.block);
        }
        self.share_files(by_path, text);
        Some(Outgoing {
            blocks,
            files: attachments.len(),
            guest,
            handoff,
            hook_text: hook_parts.join("\n\n"),
            images,
            sent,
            shown,
        })
    }

    /// Keeps the model and thinking level this turn runs with in the credit
    /// ledger, so what each costs in plan credit can be told apart later.
    fn record_turn_settings(&self, session: &wire::SessionId) {
        use sheprd_chat_protocol::OptionCategory;
        let choice = |category| self.transcript.current_choice(category).map(str::to_owned);
        crate::credit::record(sheprd_traces::credit::TurnSetting {
            at: i64::try_from(crate::session::now_ms()).unwrap_or(i64::MAX),
            agent: self.transcript.agent.clone(),
            session: session.0.to_string(),
            model: choice(OptionCategory::Model),
            effort: choice(OptionCategory::ThoughtLevel),
        });
    }

    /// Whether `text` runs one of the slash commands the agent offers.
    pub(super) fn runs_command(&self, text: &str) -> bool {
        let Some(rest) = text.trim_start().strip_prefix('/') else {
            return false;
        };
        let name = rest.split_whitespace().next().unwrap_or_default();
        !name.is_empty()
            && self
                .transcript
                .commands
                .iter()
                .any(|command| command.name == name)
    }

    /// Starts a turn with `outgoing`, shown in the transcript.
    pub(super) fn send_outgoing(&mut self, outgoing: Outgoing) {
        let Some(session) = self.acp_session.clone() else {
            if let Some(handoff) = outgoing.handoff {
                self.thread.restore_handoff(handoff);
            }
            return;
        };
        let Outgoing {
            blocks,
            files,
            guest,
            handoff,
            hook_text: _,
            images,
            sent,
            shown,
        } = outgoing;
        self.show_prompt(&shown, files, sent, images, guest.clone());
        let request = wire::PromptRequest::new(session.clone(), blocks);
        if self.request("session/prompt", &request, Pending::Prompt) {
            // Queueing starts the local record. Only the agent's response
            // can retire the durable copy of an incoming handoff.
            let handed_over = handoff.is_some();
            self.thread.prompted(&shown, guest.as_ref(), handoff);
            self.record_turn_settings(&session);
            self.keep_started(&shown);
            if handed_over {
                self.keep_entries();
            }
            (self.report)(Update::Prompt(shown));
            self.turn = Some(self.next_request);
            self.watchdog.start(std::time::Instant::now());
            self.emit(Change::Turn {
                turn: Some(Turn {
                    started_ms: crate::session::now_ms(),
                }),
            });
            self.status(Status::Working);
        } else if let Some(handoff) = handoff {
            self.thread.restore_handoff(handoff);
        }
    }

    /// Shows the prompt in the transcript: its text, then its pictures,
    /// naming the guest who wrote it, if one did.
    pub(super) fn show_prompt(
        &mut self,
        shown: &str,
        files: usize,
        sent: Option<String>,
        images: Vec<sheprd_chat_protocol::Image>,
        guest: Option<sheprd_chat_protocol::Guest>,
    ) {
        let mut prompt = self.projector.prompt(shown, files, sent);
        if let Change::Push { entry } = &mut prompt
            && let sheprd_chat_protocol::EntryKind::User { guest: by, .. } = &mut entry.kind
        {
            *by = guest;
        }
        self.emit(prompt);
        for image in images {
            let change = self.projector.image(Author::User, image, None);
            self.emit(change);
        }
    }

    /// Sends the oldest queued prompt once the agent is free; those held
    /// when a turn was stopped wait to be sent now.
    pub(super) fn next_queued(&mut self) {
        if self.turn.is_some() || !self.ready || self.carrying() {
            return;
        }
        let mut queued = self.transcript.queued.clone();
        let Some(index) = queued.iter().position(|queued| !queued.held) else {
            return;
        };
        let next = queued.remove(index);
        let origin = self.queued_origin(&next);
        // A prompt steered into a turn that ended without it goes as it was
        // sent: what it told the agent besides is not told again, and its
        // files as they were then. Taken before the queue changes, which
        // drops what prompts no longer waiting were prepared with.
        let sent = self.steering.remove(&next.id);
        self.queue_changed(queued);
        match sent {
            Some(outgoing) => self.send_outgoing(outgoing),
            None => self.send_prompt(&next.text, &next.attachments, origin),
        }
    }

    /// What a queued prompt was sent with. A guest's stays a guest's even
    /// once steering it, which keeps no origin, was undone.
    pub(super) fn queued_origin(&self, queued: &Queued) -> Option<Origin> {
        self.queued_origins
            .get(&queued.id)
            .cloned()
            .or_else(|| queued.guest.clone().map(Origin::guest))
    }

    fn cancel(&mut self) -> Result<(), Rejection> {
        let waiting = self.transcript.queued.iter().any(|queued| !queued.held);
        if self.turn.is_none() && !waiting {
            return Err(Rejection::NotWorking);
        }
        self.hold_queue();
        self.stop_turn()
    }

    /// Ends the running turn, declining what it asked.
    pub(super) fn stop_turn(&mut self) -> Result<(), Rejection> {
        self.resolve_all();
        self.watchdog.clear();
        if self.turn.is_some()
            && let Some(session) = self.acp_session.clone()
            && let Err(error) = self
                .outbox
                .notify("session/cancel", &wire::CancelNotification::new(session))
        {
            self.fail(&error.to_string());
            return Err(Rejection::AgentUnavailable);
        }
        Ok(())
    }

    /// Asks the bridge to end an activity. It reports how it ended like any
    /// other, so nothing here marks it stopped.
    fn stop_activity(&mut self, call_id: &str) -> Result<(), Rejection> {
        let stoppable = self
            .transcript
            .activity(call_id)
            .is_some_and(|activity| activity.is_running() && activity.stoppable);
        if !stoppable {
            return Err(Rejection::UnknownActivity);
        }
        if let Err(error) = self
            .outbox
            .notify(STOP_METHOD, &serde_json::json!({ "callId": call_id }))
        {
            self.fail(&error.to_string());
            return Err(Rejection::AgentUnavailable);
        }
        Ok(())
    }

    fn answer(&mut self, permission: PermissionId, option: &str) -> Result<(), Rejection> {
        if let Some(answered) = self.answer_guest(permission, option) {
            return answered;
        }
        let asked = self
            .asked
            .get(&permission)
            .ok_or(Rejection::UnknownPermission)?;
        if !asked.options.iter().any(|known| known == option) {
            return Err(Rejection::UnknownOption);
        }
        self.resolve(permission, Some(option));
        Ok(())
    }

    fn answer_question(
        &mut self,
        permission: PermissionId,
        answers: Vec<String>,
    ) -> Result<(), Rejection> {
        if !self.asked.contains_key(&permission) {
            return Err(Rejection::UnknownPermission);
        }
        self.transcript
            .permissions
            .iter()
            .find(|asked| asked.id == permission)
            .and_then(|asked| asked.question.as_ref())
            .ok_or(Rejection::UnknownOption)?
            .check(&answers)?;
        self.resolve_answers(permission, answers);
        Ok(())
    }

    pub(super) fn set_mode(&mut self, mode: String) -> Result<(), Rejection> {
        self.wake();
        if !self.ready {
            return self.defer_mode(mode);
        }
        let session = self.acp_session.clone().ok_or(Rejection::NotReady)?;
        let known = self
            .transcript
            .modes
            .as_ref()
            .is_some_and(|modes| modes.available.iter().any(|known| known.id == mode));
        if !known {
            return Err(Rejection::UnknownMode);
        }
        let request = wire::SetSessionModeRequest::new(session, mode.clone());
        if !self.request("session/set_mode", &request, Pending::SetMode(mode)) {
            return Err(Rejection::AgentUnavailable);
        }
        Ok(())
    }

    pub(super) fn set_option(&mut self, id: String, value: &OptionValue) -> Result<(), Rejection> {
        self.wake();
        if !self.ready {
            return self.defer_option(id, value.clone());
        }
        let session = self.acp_session.clone().ok_or(Rejection::NotReady)?;
        let known = self
            .transcript
            .options
            .iter()
            .any(|option| option.id == id && option.accepts(value));
        if !known {
            return Err(Rejection::UnknownSetting);
        }
        if self.legacy_model_option && id == crate::project::models::OPTION_ID {
            let OptionValue::Choice { id: model_id } = value else {
                return Err(Rejection::UnknownSetting);
            };
            let request = serde_json::json!({
                "sessionId": session,
                "modelId": model_id,
            });
            if !self.request(
                "session/set_model",
                &request,
                Pending::SetModel(model_id.clone()),
            ) {
                return Err(Rejection::AgentUnavailable);
            }
            return Ok(());
        }
        let request = wire::SetSessionConfigOptionRequest::new(
            session,
            id,
            crate::project::option_value(value),
        );
        if !self.request("session/set_config_option", &request, Pending::SetOption) {
            return Err(Rejection::AgentUnavailable);
        }
        Ok(())
    }

    /// Keeps a composer's unsent text for every client to show.
    fn set_draft(
        &mut self,
        text: String,
        editor: sheprd_chat_protocol::EditorId,
    ) -> Result<(), Rejection> {
        if !Draft::fits(&text) {
            return Err(Rejection::PromptTooLong);
        }
        let draft = Draft { text, editor };
        if self.transcript.draft.as_ref() != Some(&draft) {
            self.emit(Change::Draft { draft });
        }
        Ok(())
    }

    fn upsert_rail_panel(
        &mut self,
        panel: sheprd_chat_protocol::RailPanel,
    ) -> Result<(), Rejection> {
        if panel.validate().is_err() {
            return Err(Rejection::InvalidRailPanel);
        }
        let exists = self
            .transcript
            .rail_panels
            .iter()
            .any(|known| known.id == panel.id);
        if !exists && self.transcript.rail_panels.len() >= sheprd_chat_protocol::MAX_RAIL_PANELS {
            return Err(Rejection::TooManyRailPanels);
        }
        self.list_merge_targets(&panel)?;
        self.emit(Change::RailPanelUpsert {
            panel: Box::new(panel),
        });
        Ok(())
    }

    fn remove_rail_panel(&mut self, id: &str) -> Result<(), Rejection> {
        if !sheprd_chat_protocol::rail::valid_id(id) {
            return Err(Rejection::InvalidRailPanel);
        }
        if self
            .transcript
            .rail_panels
            .iter()
            .any(|panel| panel.id == id)
        {
            self.emit(Change::RailPanelRemove { id: id.to_owned() });
        }
        Ok(())
    }

    fn upsert_worktree_rail_panel(
        &mut self,
        panel: sheprd_chat_protocol::WorktreeRailPanel,
    ) -> Result<(), Rejection> {
        let panels = self.worktree_rail.upsert(&panel)?;
        if panels != self.transcript.worktree_rail_panels {
            self.emit(Change::WorktreeRailPanels { panels });
        }
        Ok(())
    }

    fn remove_worktree_rail_panel(&mut self, id: &str) -> Result<(), Rejection> {
        let panels = self.worktree_rail.remove(id)?;
        if panels != self.transcript.worktree_rail_panels {
            self.emit(Change::WorktreeRailPanels { panels });
        }
        Ok(())
    }

    /// Turns auto-accepting on or off; turning it on also answers the
    /// requests already waiting.
    pub(super) fn set_auto_accept(&mut self, on: bool) {
        if self.transcript.auto_accept != on {
            self.emit(Change::AutoAccept { on });
        }
        if on {
            let waiting: Vec<PermissionId> = self
                .transcript
                .permissions
                .iter()
                .map(|permission| permission.id)
                .collect();
            for permission in waiting {
                self.auto_answer(permission);
            }
        }
    }

    /// Answers `permission` with its allow option while auto-accepting;
    /// one that offers no way to allow it keeps waiting for a person.
    pub(super) fn auto_answer(&mut self, permission: PermissionId) {
        // Only the person lets a guest's words through.
        if !self.transcript.auto_accept || self.guests.waits(permission) {
            return;
        }
        let option = self
            .transcript
            .permissions
            .iter()
            .find(|asked| asked.id == permission)
            .and_then(|asked| asked.allow_option())
            .map(|option| option.id.clone());
        if let Some(option) = option {
            self.resolve(permission, Some(&option));
        }
    }

    fn answer_with_file(
        &mut self,
        permission: PermissionId,
        token: CommandId,
        text: &str,
        attachment: &Attachment,
    ) -> Result<(), Rejection> {
        let question = self
            .transcript
            .permissions
            .iter()
            .find(|p| p.id == permission)
            .and_then(|p| p.question.as_ref())
            .filter(|q| q.file_token == Some(token))
            .ok_or(Rejection::UnknownPermission)?;
        if question.options.iter().any(|o| o.label == text.trim()) {
            return Err(Rejection::InvalidAnswer);
        }
        if !crate::files::readable(attachment) {
            return Err(Rejection::UnknownFile);
        }
        let answer = format!("{}\nAttached file: {}", text.trim(), attachment.path);
        self.answer_question(permission, vec![answer.trim().to_owned()])
    }

    // Validate and publish in one session event. Never dequeue or start a
    // new turn, even if the original ran while the editor was open.
    fn edit_queued(
        &mut self,
        id: CommandId,
        token: CommandId,
        text: String,
        keep: &[usize],
        added: Vec<Attachment>,
    ) -> Result<(), Rejection> {
        let mut queued = self.transcript.queued.clone();
        let total: usize = queued.iter().map(|q| q.text.len()).sum();
        let row = queued
            .iter_mut()
            .find(|q| q.id == id && q.edit_token == Some(token) && !q.steered && q.guest.is_none())
            .ok_or(Rejection::UnknownQueued)?;
        if text.trim_start().starts_with('/') {
            return Err(Rejection::Unsupported);
        }
        if text.trim().is_empty() && keep.is_empty() && added.is_empty() {
            return Err(Rejection::EmptyPrompt);
        }
        if text.len() > MAX_PROMPT_SIZE {
            return Err(Rejection::PromptTooLong);
        }
        if total - row.text.len() + text.len() > MAX_QUEUED_TEXT {
            return Err(Rejection::QueueFull);
        }
        if keep.len() + added.len() > MAX_ATTACHMENTS {
            return Err(Rejection::TooManyAttachments);
        }
        if !keep.windows(2).all(|w| w[0] < w[1]) {
            return Err(Rejection::UnknownFile);
        }
        let mut files = keep
            .iter()
            .map(|&index| {
                row.attachments
                    .get(index)
                    .cloned()
                    .ok_or(Rejection::UnknownFile)
            })
            .collect::<Result<Vec<_>, _>>()?;
        files.extend(added);
        if !files.iter().all(crate::files::readable) {
            return Err(Rejection::UnknownFile);
        }
        row.attachments = files;
        row.text = text;
        row.edit_token = Some(CommandId::random());
        self.queue_changed(queued);
        Ok(())
    }

    fn unqueue(&mut self, id: CommandId) -> Result<(), Rejection> {
        let mut queued = self.transcript.queued.clone();
        // A steered prompt is already with the agent.
        let index = queued
            .iter()
            .position(|queued| queued.id == id && !queued.steered)
            .ok_or(Rejection::UnknownQueued)?;
        queued.remove(index);
        self.queue_changed(queued);
        Ok(())
    }
}

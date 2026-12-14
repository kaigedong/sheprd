//! What the window knows of one chat: the transcript as of its cursor, and
//! the commands the program has not acknowledged yet. Pure state, applied
//! from a link's messages, so ordering and fencing are tested without a
//! socket.

use super::{Error, MAX_PENDING, Result};
use sheprd_chat_protocol::{
    Change, ClientMessage, Command, CommandId, Cursor, EntryId, Image, OutlineTurn, Rejection,
    ServerMessage, Transcript, VERSION, valid_media_id,
};
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

/// Connections a command reaches before it is given up: a program that
/// drops the connection on a command it cannot read would otherwise get it
/// again on every reconnect and never come back. Only connections the
/// program greeted count, so an outage alone never drops a prompt.
const SENDS: u8 = 2;
/// The bit of a list key that says its agent message is still being
/// written; revisions count changes, so they never reach it.
pub(crate) const STREAMING: u64 = 1 << 63;
/// Recent command acknowledgements kept for callers waiting on a specific
/// `CommandId` (such as `sheprd chat switch`).
const MAX_ACKS: usize = 64;
/// Most concurrent `Command::LoadMedia` fetches in flight on one chat link so
/// visible images stay prioritized without flooding the stream.
const MAX_IN_FLIGHT_MEDIA: usize = 4;
/// Bounded queue of received `ServerMessage::Media` replies awaiting view handoff.
const MAX_RECEIVED_MEDIA: usize = 64;
/// Backoff before retrying `Command::LoadMedia` after a temporary server
/// refusal (such as hitting the server's per-second `MediaBudget`).
const MEDIA_RETRY_BACKOFF: Duration = Duration::from_millis(250);

/// A command sent and not yet acknowledged, resent on a new connection.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pending {
    command: Command,
    id: CommandId,
    /// Greeted connections it went out on.
    sends: u8,
}

/// Where paging older entries from the chat's kept thread stands.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum HistoryState {
    /// No older entries are known to exist before the first entry shown.
    #[default]
    Complete,
    /// Older entries may exist on disk and can be requested.
    Available,
    /// A `LoadHistory` request is in flight.
    Loading(CommandId),
    /// Older entries were trimmed and cannot be loaded further.
    Trimmed,
}

#[derive(Debug, Default)]
pub(crate) struct Session {
    /// Recent command acknowledgements, bounded by [`MAX_ACKS`].
    acks: VecDeque<(CommandId, Option<Rejection>)>,
    /// The agent the program greeted with, until a transcript names one.
    agent: String,
    /// An empty replay or agent restart must not turn a conversation back
    /// into a fresh chat, even if it briefly has no entries.
    conversation_started: bool,
    /// Turn ends and model or thinking level changes, for the credit ledger.
    credit: crate::usage::ledger::Boundary,
    /// The last change applied, or `None` when the next connection must
    /// start from a snapshot.
    cursor: Option<Cursor>,
    /// Whether this client has prepended older history from disk, which
    /// subsequent live `Change::Truncate` updates must not evict.
    history_loaded: bool,
    /// Current state of backward history pagination.
    history_state: HistoryState,
    /// In-flight `Command::LoadMedia` requests keyed by SHA-256 media id.
    in_flight_media: HashMap<String, CommandId>,
    /// Wall-clock timestamp of the most recent live turn update while the
    /// session is working; `None` when idle or not yet synced.
    last_activity_ms: Option<u64>,
    /// Earliest instant the next `Command::LoadMedia` may be sent after a
    /// temporary server refusal (e.g. per-second media rate limit).
    media_backoff_until: Option<Instant>,
    /// The prompts before the first entry held.
    outline: super::outline::Outline,
    pending: Vec<Pending>,
    /// Received `ServerMessage::Media` replies waiting to be handed to visuals.
    received_media: VecDeque<(String, Option<Image>)>,
    /// The last command the program refused, shown until the next one.
    rejection: Option<Rejection>,
    /// The revision each entry last changed at, so the view redraws only
    /// the entries that did.
    revisions: HashMap<EntryId, u64>,
    revision: u64,
    /// Snapshots applied, so the view starts its list over after one.
    snapshots: u64,
    /// Bumped only when the agent's visible title or live activity summary may
    /// have changed (not on streaming token appends or unrelated metadata).
    summary_revision: u64,
    /// Whether a snapshot brought a different last entry than the session
    /// held, until the view takes it.
    tail_changed: bool,
    transcript: Transcript,
    /// Whether the current connection has greeted.
    welcomed: bool,
}

impl Session {
    /// A new connection: it must greet before anything else counts.
    pub(crate) fn begin(&mut self) {
        self.welcomed = false;
    }

    /// Seeds the session with a cached transcript loaded from disk before the
    /// live connection finishes handshaking. The session becomes `synced()` so
    /// the view renders immediately, while remaining not `live()` until the
    /// live link greets and replays from `cursor`.
    pub(crate) fn seed_cached(
        &mut self,
        cursor: Cursor,
        transcript: Transcript,
        history_loaded: bool,
    ) {
        if self.snapshots > 0 {
            return;
        }
        self.agent = transcript.agent.clone();
        self.transcript = transcript;
        self.observe_conversation();
        self.cursor = Some(cursor);
        self.revisions.clear();
        self.snapshots = 1;
        self.summary_revision += 1;
        self.history_loaded = history_loaded;
        self.outline.clear();
        self.history_state = if self.transcript.truncated {
            HistoryState::Available
        } else {
            HistoryState::Complete
        };
        self.welcomed = false;
    }

    /// Whether older history has been paged in ahead of the live window.
    pub(crate) fn history_loaded(&self) -> bool {
        self.history_loaded
    }

    /// The connection ended. After a change that did not fit, the next one
    /// asks for a snapshot; the transcript stays on screen meanwhile.
    pub(crate) fn lost(&mut self, error: &Error) {
        self.welcomed = false;
        self.in_flight_media.clear();
        self.media_backoff_until = None;
        if matches!(self.history_state, HistoryState::Loading(_)) {
            self.history_state = HistoryState::Available;
        }
        self.outline.lost();
        if error.desynced() {
            self.cursor = None;
        }
    }

    /// Where the next connection resumes.
    pub(crate) fn since(&self) -> Option<Cursor> {
        self.cursor
    }

    /// Whether a transcript has arrived since the session began.
    pub(crate) fn synced(&self) -> bool {
        self.snapshots > 0
    }

    /// Whether this connection has delivered its protocol greeting.
    pub(super) fn welcomed(&self) -> bool {
        self.welcomed
    }

    /// Greeted, and holding the program's current transcript.
    pub(crate) fn live(&self) -> bool {
        self.welcomed && self.cursor.is_some()
    }

    fn observe_conversation(&mut self) {
        let t = &self.transcript;
        self.conversation_started |= !t.entries.is_empty()
            || t.truncated
            || t.turn.is_some()
            || !t.queued.is_empty()
            || t.status == sheprd_chat_protocol::Status::Working
            || t.session.as_ref().is_some_and(|s| s.continued.is_some());
    }

    pub(super) fn before_first_prompt(&self) -> bool {
        !self.conversation_started && !self.sending_prompt()
    }

    pub(super) fn sending_prompt(&self) -> bool {
        self.pending
            .iter()
            .any(|pending| matches!(pending.command, Command::Prompt { .. }))
    }

    /// A prompt can be in flight before either daemon reports work, and a
    /// shell or monitor can outlive the turn that started it.
    pub(crate) fn blocks_cleanup(&self) -> bool {
        let transcript = self.transcript();
        self.sending_prompt()
            || !transcript.queued.is_empty()
            || transcript.turn.is_some()
            || !matches!(
                transcript.standing(),
                sheprd_chat_protocol::Standing::Idle | sheprd_chat_protocol::Standing::Exited
            )
            || transcript.still_running() > 0
    }

    pub(crate) fn transcript(&self) -> &Transcript {
        &self.transcript
    }

    pub(crate) fn history_state(&self) -> HistoryState {
        self.history_state
    }

    /// Starts a backward history page request strictly before the oldest entry
    /// currently held, returning the wire message to send.
    pub(crate) fn request_history(&mut self, limit: u32) -> Option<ClientMessage> {
        if !self.welcomed || self.history_state != HistoryState::Available {
            return None;
        }
        let before = self.transcript.entries.first()?.id;
        let id = CommandId::random();
        self.history_state = HistoryState::Loading(id);
        Some(ClientMessage::Command {
            command: Command::LoadHistory { before, limit },
            id,
        })
    }

    /// The prompts before the first entry held, without their entries.
    pub(crate) fn outline(&self) -> &super::outline::Outline {
        &self.outline
    }

    /// The prompts of the conversation before the first entry held.
    pub(crate) fn older_prompts(&self) -> impl DoubleEndedIterator<Item = &OutlineTurn> {
        self.outline
            .before(self.transcript.entries.first().map(|entry| entry.id))
    }

    /// Whether every prompt of the conversation is known, loaded or not.
    pub(crate) fn prompts_known(&self) -> bool {
        self.history_state == HistoryState::Complete || self.outline.known()
    }

    /// Asks, once, for the prompts before the first entry held, when there
    /// may be some.
    pub(crate) fn request_outline(&mut self) -> Option<ClientMessage> {
        let older = matches!(
            self.history_state,
            HistoryState::Available | HistoryState::Loading(_)
        );
        if !self.live() || !older {
            return None;
        }
        self.outline.request(self.transcript.entries.first()?.id)
    }

    /// Takes back an outline request that could not be sent.
    pub(crate) fn cancel_outline_request(&mut self) {
        self.outline.lost();
    }

    /// Reverts an unsent history request back to [`HistoryState::Available`].
    pub(crate) fn cancel_history_request(&mut self) {
        if matches!(self.history_state, HistoryState::Loading(_)) {
            self.history_state = HistoryState::Available;
        }
    }

    /// Starts a deduplicated `Command::LoadMedia` request for `media_id` when
    /// connected, not in retry backoff, and within the in-flight cap.
    pub(crate) fn request_media(&mut self, media_id: &str) -> Option<ClientMessage> {
        self.request_media_at(media_id, Instant::now())
    }

    pub(crate) fn request_media_at(
        &mut self,
        media_id: &str,
        now: Instant,
    ) -> Option<ClientMessage> {
        if self.media_backoff_until.is_some_and(|until| now < until) {
            return None;
        }
        self.media_backoff_until = None;
        if !self.welcomed
            || !valid_media_id(media_id)
            || self.in_flight_media.contains_key(media_id)
            || self.in_flight_media.len() >= MAX_IN_FLIGHT_MEDIA
        {
            return None;
        }
        let id = CommandId::random();
        self.in_flight_media.insert(media_id.to_owned(), id);
        Some(ClientMessage::Command {
            command: Command::LoadMedia {
                id: media_id.to_owned(),
            },
            id,
        })
    }

    /// Cancels an unsent `Command::LoadMedia` slot.
    pub(crate) fn cancel_media_request(&mut self, media_id: &str) {
        self.in_flight_media.remove(media_id);
    }

    /// Drains received `ServerMessage::Media` replies for the view's visual pipeline.
    pub(crate) fn take_received_media(&mut self) -> Vec<(String, Option<Image>)> {
        self.received_media.drain(..).collect()
    }

    #[cfg(test)]
    pub(crate) fn in_flight_media_count(&self) -> usize {
        self.in_flight_media.len()
    }

    /// Wall-clock milliseconds when the running turn last received a live
    /// update, or `None` when no turn is running.
    pub(crate) fn last_activity_ms(&self) -> Option<u64> {
        self.last_activity_ms
    }

    /// A log observer cannot infer live execution state from historical text.
    /// Its daemon supplies status without changing the transcript wire cursor.
    pub(crate) fn set_observed_status(&mut self, status: sheprd_chat_protocol::Status) -> bool {
        if !self.transcript.read_only || self.transcript.status == status {
            return false;
        }
        self.transcript.status = status;
        self.summary_revision += 1;
        true
    }

    pub(crate) fn agent(&self) -> &str {
        if self.transcript.agent.is_empty() {
            &self.agent
        } else {
            &self.transcript.agent
        }
    }

    pub(crate) fn rejection(&self) -> Option<Rejection> {
        self.rejection
    }

    /// Takes the acknowledgement recorded for `id`, once the program answered
    /// (or after a resend gave up on it).
    pub(crate) fn take_ack(&mut self, id: CommandId) -> Option<Option<Rejection>> {
        let index = self.acks.iter().position(|(acked, _)| *acked == id)?;
        self.acks.remove(index).map(|(_, rejected)| rejected)
    }

    /// Whether the program refused the command `id`, leaving its answer
    /// for [`Self::take_ack`].
    pub(crate) fn refused(&self, id: CommandId) -> bool {
        self.acks
            .iter()
            .any(|(acked, rejected)| *acked == id && rejected.is_some())
    }

    fn record_ack(&mut self, id: CommandId, rejected: Option<Rejection>) {
        if self.acks.len() >= MAX_ACKS {
            self.acks.pop_front();
        }
        self.acks.push_back((id, rejected));
    }

    pub(crate) fn snapshots(&self) -> u64 {
        self.snapshots
    }

    /// Differs whenever the transcript may have changed: snapshots and
    /// changes applied.
    pub(crate) fn changes(&self) -> (u64, u64) {
        (self.snapshots, self.revision)
    }

    /// Cheap fingerprint of fields that affect an agent's hosted title or live
    /// activity summary, staying stable across streaming reply chunks.
    pub(crate) fn summary_revision(&self) -> u64 {
        self.summary_revision
    }

    /// Whether a snapshot changed the last entry since this was last asked.
    /// A snapshot drops the revisions, so only it can tell a reply that grew
    /// while the connection was down from the same reply sent again.
    pub(crate) fn take_tail_changed(&mut self) -> bool {
        std::mem::take(&mut self.tail_changed)
    }

    /// Each entry with the revision it last changed at. A sub-agent's call
    /// lists its steps, so it changes with the latest of them too. The agent
    /// message a running turn still writes carries [`STREAMING`], so it is
    /// prepared and measured again once the turn ends.
    pub(crate) fn keys(&self) -> Vec<(EntryId, u64)> {
        let revision = |id: &EntryId| self.revisions.get(id).copied().unwrap_or(0);
        let mut steps: HashMap<&str, u64> = HashMap::new();
        for entry in &self.transcript.entries {
            if let sheprd_chat_protocol::EntryKind::Tool(tool) = &entry.kind
                && let Some(parent) = &tool.parent
            {
                let latest = steps.entry(parent).or_default();
                *latest = (*latest).max(revision(&entry.id));
            }
        }
        let mut keys: Vec<(EntryId, u64)> = self
            .transcript
            .entries
            .iter()
            .map(|entry| {
                let own = revision(&entry.id);
                let steps = match &entry.kind {
                    sheprd_chat_protocol::EntryKind::Tool(tool) => {
                        steps.get(tool.call_id.as_str()).copied().unwrap_or(0)
                    }
                    _ => 0,
                };
                (entry.id, own.max(steps))
            })
            .collect();
        let writing = self.transcript.status == sheprd_chat_protocol::Status::Working;
        if writing
            && let Some(last) = self.transcript.entries.last()
            && matches!(last.kind, sheprd_chat_protocol::EntryKind::Agent { .. })
            && let Some((_, revision)) = keys.last_mut()
        {
            *revision |= STREAMING;
        }
        keys
    }

    /// The commands to send again on a new connection, in order. The
    /// program acknowledges one it already ran without running it twice.
    /// One that reached [`SENDS`] greeted connections, each of which ended
    /// without an answer, is given up and shown as refused.
    pub(crate) fn resend(&mut self) -> Vec<ClientMessage> {
        let mut dropped = Vec::new();
        self.pending.retain(|pending| {
            if pending.sends < SENDS {
                true
            } else {
                dropped.push(pending.id);
                false
            }
        });
        if !dropped.is_empty() {
            self.rejection = Some(Rejection::Unsupported);
            for id in dropped {
                self.record_ack(id, Some(Rejection::Unsupported));
            }
        }
        self.pending
            .iter()
            .map(|pending| ClientMessage::Command {
                command: pending.command.clone(),
                id: pending.id,
            })
            .collect()
    }

    /// The last mode requested, until the program accepts or rejects it.
    pub(super) fn pending_mode(&self) -> Option<&str> {
        self.pending
            .iter()
            .rev()
            .find_map(|pending| super::modes::chosen(&self.transcript, &pending.command))
    }

    /// Records `command` as waiting and returns the message that sends it.
    pub(crate) fn submit(&mut self, command: Command) -> Result<ClientMessage> {
        if self.transcript.read_only {
            return Err(Error::ReadOnly);
        }
        if self.pending.len() >= MAX_PENDING {
            return Err(Error::Busy);
        }
        let id = CommandId::random();
        self.rejection = None;
        self.pending.push(Pending {
            command: command.clone(),
            id,
            // Out now on a greeted connection, else with the next one's resends.
            sends: u8::from(self.welcomed),
        });
        Ok(ClientMessage::Command { command, id })
    }

    /// Applies one message, returning whether anything shown changed. An
    /// error ends the connection; the session keeps what it had.
    pub(crate) fn receive(&mut self, message: ServerMessage) -> Result<bool> {
        let changed = self.apply(message)?;
        if changed {
            self.observe_conversation();
            let _ = self.credit.observe(&self.transcript);
        }
        Ok(changed)
    }

    fn apply(&mut self, message: ServerMessage) -> Result<bool> {
        match message {
            ServerMessage::Welcome { agent, version, .. } => {
                if version != VERSION {
                    return Err(Error::Version(version));
                }
                self.agent = agent;
                self.welcomed = true;
                // The resends went out right after the greeting.
                for pending in &mut self.pending {
                    pending.sends = pending.sends.saturating_add(1);
                }
                Ok(true)
            }
            _ if !self.welcomed => Err(Error::Handshake),
            ServerMessage::Snapshot {
                cursor,
                mut transcript,
            } => {
                self.tail_changed |= self.transcript.entries.last() != transcript.entries.last();
                self.last_activity_ms = (transcript.status
                    == sheprd_chat_protocol::Status::Working)
                    .then(super::now_ms);
                let preserved = self.preserve_loaded_history(cursor, &mut transcript);
                self.transcript = *transcript;
                self.cursor = Some(cursor);
                self.revisions.clear();
                self.snapshots += 1;
                self.summary_revision += 1;
                if preserved {
                    if matches!(self.history_state, HistoryState::Loading(_)) {
                        self.history_state = HistoryState::Available;
                    }
                } else {
                    self.history_loaded = false;
                    self.outline.clear();
                    self.history_state = if self.transcript.truncated {
                        HistoryState::Available
                    } else {
                        HistoryState::Complete
                    };
                }
                Ok(true)
            }
            ServerMessage::DeltaSnapshot(delta) => {
                let valid_base = self.cursor.is_some_and(|after| {
                    after.epoch == delta.cursor.epoch
                        && after.seq == delta.base_seq
                        && delta.cursor.seq >= delta.base_seq
                });
                if !valid_base {
                    return Err(Error::Stream {
                        after: self.cursor,
                        got: delta.cursor,
                    });
                }
                let had_history =
                    self.history_loaded || matches!(self.history_state, HistoryState::Loading(_));
                // Only preserve paged history when the server's live window still
                // overlaps our held entries without a gap, matching `Snapshot`.
                let overlaps = match delta.truncated_before {
                    None => true,
                    Some(before) => self
                        .transcript
                        .entries
                        .last()
                        .is_some_and(|last| before <= last.id),
                };
                let preserve_history = had_history && overlaps;
                let prev_last = self.transcript.entries.last().cloned();
                self.transcript
                    .apply_delta(&delta, preserve_history)
                    .map_err(Error::Apply)?;
                if !preserve_history && delta.truncated_before.is_some() {
                    let entries = &self.transcript.entries;
                    self.revisions
                        .retain(|id, _| entries.binary_search_by_key(id, |entry| entry.id).is_ok());
                }
                self.revision += 1;
                for entry in &delta.entries {
                    if self
                        .transcript
                        .entries
                        .binary_search_by_key(&entry.id, |existing| existing.id)
                        .is_ok()
                    {
                        self.revisions.insert(entry.id, self.revision);
                    }
                }
                self.summary_revision += 1;
                self.tail_changed |= prev_last.as_ref() != self.transcript.entries.last();
                self.last_activity_ms = (self.transcript.status
                    == sheprd_chat_protocol::Status::Working)
                    .then(super::now_ms);
                if preserve_history {
                    if matches!(self.history_state, HistoryState::Loading(_)) {
                        self.history_state = HistoryState::Available;
                    }
                } else if had_history {
                    self.history_loaded = false;
                    self.history_state = if self.transcript.truncated {
                        HistoryState::Available
                    } else {
                        HistoryState::Complete
                    };
                } else if self.transcript.truncated
                    && (self.history_state == HistoryState::Complete
                        || delta.truncated_before.is_some())
                {
                    self.history_state = HistoryState::Available;
                }
                self.cursor = Some(delta.cursor);
                Ok(true)
            }
            ServerMessage::Change { change, cursor } => {
                let follows = self.cursor.is_some_and(|after| {
                    after.epoch == cursor.epoch && after.seq.checked_add(1) == Some(cursor.seq)
                });
                if !follows {
                    return Err(Error::Stream {
                        after: self.cursor,
                        got: cursor,
                    });
                }
                let below_window = (self.transcript.truncated
                    || self.history_state != HistoryState::Complete)
                    && self
                        .transcript
                        .entries
                        .first()
                        .is_some_and(|oldest| match &change {
                            Change::Replace { entry } => entry.id < oldest.id,
                            Change::Append { id, .. } => *id < oldest.id,
                            _ => false,
                        });
                if below_window {
                    self.cursor = Some(cursor);
                    return Ok(false);
                }
                if matches!(change, Change::Truncate { .. })
                    && (self.history_loaded
                        || matches!(self.history_state, HistoryState::Loading(_)))
                {
                    // Keep entries the user explicitly paged back into view, and
                    // keep the anchor boundary intact while a history request is
                    // in flight so the returning page joins without a gap.
                    self.transcript.truncated = true;
                } else {
                    if let Change::Truncate { before } = &change {
                        self.outline.keep(&self.transcript.entries, *before);
                    }
                    self.transcript.apply(&change).map_err(Error::Apply)?;
                    if matches!(change, Change::Truncate { .. })
                        && self.transcript.truncated
                        && self.history_state == HistoryState::Complete
                    {
                        self.history_state = HistoryState::Available;
                    }
                }
                self.cursor = Some(cursor);
                self.record_activity(&change);
                self.touch(&change);
                Ok(true)
            }
            ServerMessage::History {
                id,
                entries,
                has_more,
                trimmed,
            } => Ok(self.receive_history(id, entries, has_more, trimmed)),
            ServerMessage::Media {
                id,
                media_id,
                image,
            } => {
                self.in_flight_media
                    .retain(|key, cmd_id| *cmd_id != id && key != &media_id);
                self.media_backoff_until = None;
                if self.received_media.len() >= MAX_RECEIVED_MEDIA {
                    self.received_media.pop_front();
                }
                self.received_media.push_back((media_id, image));
                Ok(true)
            }
            ServerMessage::Outline { id, turns, gap } => Ok(self.outline.receive(id, turns, gap)),
            ServerMessage::Ack { id, rejected } => {
                if self.outline.refused(id) {
                    return Ok(false);
                }
                if self.history_state == HistoryState::Loading(id) {
                    self.history_state = if self.transcript.truncated {
                        HistoryState::Trimmed
                    } else {
                        HistoryState::Complete
                    };
                    return Ok(true);
                }
                if let Some(media_id) = self
                    .in_flight_media
                    .iter()
                    .find_map(|(media_id, cmd_id)| (*cmd_id == id).then(|| media_id.clone()))
                {
                    self.in_flight_media.remove(&media_id);
                    match rejected {
                        None => return Ok(false),
                        Some(Rejection::Unsupported | Rejection::GuestOnly) => {
                            if self.received_media.len() >= MAX_RECEIVED_MEDIA {
                                self.received_media.pop_front();
                            }
                            self.received_media.push_back((media_id, None));
                            return Ok(true);
                        }
                        Some(_) => {
                            // Temporary refusal (such as the server's per-second
                            // media rate limit): keep the visual queued and retry
                            // after a short backoff instead of failing it forever.
                            self.media_backoff_until = Some(Instant::now() + MEDIA_RETRY_BACKOFF);
                            return Ok(false);
                        }
                    }
                }
                // Even a successful acknowledgement clears the home’s pending label.
                let mut mode_changed = false;
                self.pending.retain(|pending| {
                    if pending.id != id {
                        return true;
                    }
                    if rejected.is_none() && matches!(pending.command, Command::Prompt { .. }) {
                        self.conversation_started = true;
                    }
                    mode_changed =
                        super::modes::chosen(&self.transcript, &pending.command).is_some();
                    false
                });
                self.record_ack(id, rejected);
                // Another client answering first is how a race ends, not
                // a failure worth showing.
                let shown = rejected.filter(|rejection| *rejection != Rejection::UnknownPermission);
                if shown.is_some() {
                    self.rejection = shown;
                }
                Ok(mode_changed || shown.is_some())
            }
            ServerMessage::Bye { reason } => Err(Error::Bye(reason)),
        }
    }

    /// Preserves already-paged entries across a same-epoch snapshot when the
    /// snapshot overlaps or meets the entries we already held without a gap.
    fn preserve_loaded_history(&self, cursor: Cursor, next: &mut Transcript) -> bool {
        if !self.history_loaded || !self.cursor.is_some_and(|cur| cur.epoch == cursor.epoch) {
            return false;
        }
        let (Some(first_next), Some(last_old)) = (
            next.entries.first().map(|entry| entry.id),
            self.transcript.entries.last().map(|entry| entry.id),
        ) else {
            return false;
        };
        if first_next > last_old {
            return false;
        }
        let mut prefix: Vec<_> = self
            .transcript
            .entries
            .iter()
            .take_while(|entry| entry.id < first_next)
            .cloned()
            .collect();
        if prefix.is_empty() {
            return false;
        }
        prefix.append(&mut next.entries);
        next.entries = prefix;
        true
    }

    /// Applies a `ServerMessage::History` page if it answers our in-flight
    /// request, keeping entries strictly ordered before the current oldest id.
    fn receive_history(
        &mut self,
        id: CommandId,
        entries: Vec<sheprd_chat_protocol::Entry>,
        has_more: bool,
        trimmed: bool,
    ) -> bool {
        if self.history_state != HistoryState::Loading(id) {
            return false;
        }
        let oldest = self.transcript.entries.first().map(|entry| entry.id);
        let mut valid = Vec::with_capacity(entries.len());
        let mut previous: Option<EntryId> = None;
        for entry in entries {
            if oldest.is_some_and(|first| entry.id >= first) {
                continue;
            }
            if previous.is_some_and(|prev| entry.id <= prev) {
                continue;
            }
            previous = Some(entry.id);
            valid.push(entry);
        }
        let added = valid.len();
        if added > 0 {
            valid.append(&mut self.transcript.entries);
            self.transcript.entries = valid;
            self.history_loaded = true;
            self.revision += 1;
        }
        self.history_state = if has_more && added > 0 {
            HistoryState::Available
        } else if trimmed {
            HistoryState::Trimmed
        } else {
            HistoryState::Complete
        };
        true
    }

    fn record_activity(&mut self, change: &Change) {
        if self.transcript.status != sheprd_chat_protocol::Status::Working {
            self.last_activity_ms = None;
            return;
        }
        let active = match change {
            Change::Push { entry } | Change::Replace { entry } => {
                !matches!(entry.kind, sheprd_chat_protocol::EntryKind::Notice { .. })
            }
            Change::Append { .. }
            | Change::Plan { .. }
            | Change::Usage { .. }
            | Change::PermissionAsked { .. }
            | Change::PermissionResolved { .. }
            | Change::Turn { turn: Some(_) }
            | Change::Status {
                status: sheprd_chat_protocol::Status::Working,
            } => true,
            _ => false,
        };
        if active {
            self.last_activity_ms = Some(super::now_ms());
        }
    }

    fn touch(&mut self, change: &Change) {
        self.revision += 1;
        if self.affects_summary(change) {
            self.summary_revision += 1;
        }
        let id = match change {
            Change::Push { entry } | Change::Replace { entry } => entry.id,
            Change::Append { id, .. } => *id,
            Change::Truncate { .. } => {
                let entries = &self.transcript.entries;
                self.revisions
                    .retain(|id, _| entries.binary_search_by_key(id, |entry| entry.id).is_ok());
                return;
            }
            _ => return,
        };
        self.revisions.insert(id, self.revision);
    }

    fn affects_summary(&self, change: &Change) -> bool {
        match change {
            Change::Push { entry } | Change::Replace { entry } => {
                !matches!(entry.kind, sheprd_chat_protocol::EntryKind::Notice { .. })
            }
            Change::Append { id, .. } => self.transcript.entry(*id).is_some_and(|entry| {
                matches!(entry.kind, sheprd_chat_protocol::EntryKind::User { .. })
            }),
            Change::Status { .. }
            | Change::PermissionAsked { .. }
            | Change::PermissionResolved { .. }
            | Change::Plan { .. }
            | Change::Turn { .. }
            | Change::Session { .. }
            | Change::Activity { .. } => true,
            _ => false,
        }
    }
}

//! DeepSeek-style unread reply & working indicator tracker for open Antigravity
//! chat tabs.

use std::collections::{HashMap, HashSet};

use sheprd_chat_protocol::{EntryKind, Status, Transcript};

/// Snapshot of live open/focused/indicator state for one render pass.
pub(super) struct LiveSessions<'a> {
    pub(super) open_ids: HashSet<&'a str>,
    pub(super) indicators: HashMap<&'a str, SessionIndicator>,
    pub(super) focused_id: Option<&'a str>,
}

/// Compact watermark of agent reply progress inside an open chat transcript.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ReplyWatermark {
    /// Highest `EntryId` of any non-user entry (agent reply, thought, tool, turn, notice).
    pub(super) last_non_user_entry_id: u64,
    /// Byte length of the latest `EntryKind::Agent` message (catches streaming growth).
    pub(super) last_agent_text_len: usize,
}

impl ReplyWatermark {
    pub(super) fn from_transcript(transcript: &Transcript) -> Self {
        let mut last_non_user_entry_id = 0;
        let mut last_agent_text_len = 0;
        let mut found_non_user = false;
        let mut found_agent = false;

        for entry in transcript.entries.iter().rev() {
            if !found_non_user && !matches!(entry.kind, EntryKind::User { .. }) {
                last_non_user_entry_id = entry.id.0;
                found_non_user = true;
            }
            if !found_agent && let EntryKind::Agent { text } = &entry.kind {
                last_agent_text_len = text.len();
                found_agent = true;
            }
            if found_non_user && found_agent {
                break;
            }
        }

        Self {
            last_non_user_entry_id,
            last_agent_text_len,
        }
    }
}

/// Visual status indicator shown to the left of a session row (DeepSeek style).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SessionIndicator {
    /// Read, idle, or closed historical session: no dot.
    #[default]
    None,
    /// Agent is currently working / starting a turn.
    Working,
    /// Agent produced a new reply while this session was not focused.
    Unread,
}

/// Tracks per-session read watermarks so unread dots only appear when an
/// unfocused session receives a new reply and disappear immediately on click
/// or focus.
#[derive(Debug, Default)]
pub(super) struct UnreadTracker {
    seen: HashMap<String, ReplyWatermark>,
}

impl UnreadTracker {
    pub(super) fn observe(
        &mut self,
        session_id: &str,
        status: &Status,
        watermark: ReplyWatermark,
        is_focused: bool,
    ) -> SessionIndicator {
        let is_starting = matches!(status, Status::Starting);
        let is_working = matches!(status, Status::Working | Status::Starting);

        if is_focused {
            if !(is_starting && watermark == ReplyWatermark::default()) {
                self.seen.insert(session_id.to_owned(), watermark);
            }
            return if is_working {
                SessionIndicator::Working
            } else {
                SessionIndicator::None
            };
        }

        // Wait until an initial empty `Starting` snapshot settles before
        // seeding, so resumed history replay in the background never flashes
        // a false unread dot.
        if is_starting
            && watermark == ReplyWatermark::default()
            && !self.seen.contains_key(session_id)
        {
            return SessionIndicator::Working;
        }

        let seen = *self.seen.entry(session_id.to_owned()).or_insert(watermark);

        if is_working {
            SessionIndicator::Working
        } else if watermark != seen {
            SessionIndicator::Unread
        } else {
            SessionIndicator::None
        }
    }

    pub(super) fn mark_seen(&mut self, session_id: &str, watermark: ReplyWatermark) {
        self.seen.insert(session_id.to_owned(), watermark);
    }

    pub(super) fn retain_open(&mut self, open_ids: &HashSet<&str>) {
        self.seen.retain(|id, _| open_ids.contains(id.as_str()));
    }
}

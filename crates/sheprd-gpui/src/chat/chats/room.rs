//! Which chats keep their place when a window has more than it attaches.
//!
//! The bound ([`crate::chat::discovery::bounded`]) attaches the panes on
//! screen first, then the ones the person saw most recently ([`Seen`]), so
//! the chat just left is not the one let go. A chat let go only for room
//! rests ([`Resting`]) with its transcript, list, and composer, but no
//! connection: coming back to it shows what it had at once, as a dropped
//! connection does, while it reconnects. Without this, going back to such
//! a chat showed its terminal until a new connection brought the whole
//! transcript again, which took seconds through a relay.

use super::ChatPane;
use crate::chat::{Error, Target};
use gpui::{Image, RenderImage};
use std::sync::Arc;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Chats kept resting at once, beyond the attached ones. Each holds a
/// transcript its program bounds, and no connection or thread. Sized to hold
/// active chats across multiple hosts so host switching stays instant.
pub(super) const MAX_RESTING: usize = 64;
/// Panes remembered as seen. Well above the chats a window attaches, so the
/// order holds however many the person moves between.
const MAX_SEEN: usize = 64;

/// Chats let go for room, oldest first.
#[derive(Default)]
pub(super) struct Resting {
    panes: VecDeque<(ChatPane, Instant)>,
}

/// What became of a chat set aside.
pub(super) enum Put {
    /// It rests, and pushed out the oldest, which is gone now.
    Kept(Option<ChatPane>),
    /// It had nothing to show yet, or cannot reconnect: it is gone.
    Refused(ChatPane),
}

impl Resting {
    /// Keeps `pane` without its connection, so it shows again at once.
    pub(super) fn put(&mut self, mut pane: ChatPane, now: Instant) -> Put {
        if !pane.available() {
            return Put::Refused(pane);
        }
        pane.rest();
        self.panes.retain(|(kept, _)| kept.target != pane.target);
        self.panes.push_back((pane, now));
        let out = (self.panes.len() > MAX_RESTING)
            .then(|| self.panes.pop_front().map(|(pane, _)| pane))
            .flatten();
        Put::Kept(out)
    }

    /// The resting chat of `target`, and how long it rested.
    pub(super) fn take(&mut self, target: &Target, now: Instant) -> Option<(ChatPane, Duration)> {
        let index = self
            .panes
            .iter()
            .position(|(pane, _)| pane.target == *target)?;
        let (pane, since) = self.panes.remove(index)?;
        Some((pane, now.saturating_duration_since(since)))
    }

    /// Forgets the chats whose program is no longer running.
    pub(super) fn retain(&mut self, known: &[Target]) {
        self.panes.retain(|(pane, _)| known.contains(&pane.target));
    }

    pub(super) fn len(&self) -> usize {
        self.panes.len()
    }

    pub(super) fn contains(&self, pane_id: &str) -> bool {
        self.panes
            .iter()
            .any(|(pane, _)| pane.target.pane_id == pane_id)
    }

    #[cfg(test)]
    pub(super) fn contains_target(&self, target: &Target) -> bool {
        self.panes.iter().any(|(pane, _)| pane.target == *target)
    }
}

/// Outcome of offering a detached pane to [`Resting`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Aside {
    /// Whether the offered pane was kept for reuse.
    rested: bool,
    /// Whether a pane was discarded (either refused or evicted as the oldest
    /// resting pane), and whether that discarded pane was remote.
    discarded_remote: Option<bool>,
}

impl super::Chats {
    /// Releases textures/pages of panes outside `targets`, resting those still
    /// in `known` and dropping the rest. Returns whether the pane count fell.
    pub(super) fn detach_unmatched(
        &mut self,
        targets: &[Target],
        known: &[Target],
        now: Instant,
    ) -> bool {
        let before = self.panes.len();
        let mut kept = Vec::with_capacity(before);
        let mut dropped = 0;
        let mut remote_dropped = 0;
        let mut rested = 0;
        for mut pane in std::mem::take(&mut self.panes) {
            if targets.contains(&pane.target) {
                kept.push(pane);
                continue;
            }
            pane.prepared.visuals.clear();
            // Pictures outside the transcript are read again when next opened.
            if let Some(viewer) = pane.viewer.take_if(|viewer| viewer.owns_picture()) {
                let (textures, thumbs) = viewer.into_released();
                pane.prepared.visuals.release(textures);
                self.released.thumbs.extend(thumbs);
            }
            self.released
                .textures
                .extend(pane.prepared.visuals.take_released());
            self.closed_pages
                .extend(pane.pages.drain(..).map(|page| page.id));
            self.flushed_shortcut_uses
                .append(&mut pane.pending_shortcut_uses);
            if known.contains(&pane.target) {
                self.queue_cache_write_for(&mut pane);
                let aside = self.set_aside(pane, now);
                if aside.rested {
                    rested += 1;
                }
                if let Some(remote) = aside.discarded_remote {
                    dropped += 1;
                    if remote {
                        remote_dropped += 1;
                    }
                }
            } else {
                dropped += 1;
                if !pane.target.is_local() {
                    remote_dropped += 1;
                }
            }
        }
        super::diagnostics::dropped(
            dropped,
            remote_dropped,
            rested,
            kept.len(),
            targets.len(),
            known.len(),
        );
        self.panes = kept;
        self.panes.len() != before
    }

    /// Sets aside `pane`, which the bound let go though its program still
    /// runs. One that cannot rest, or the oldest one it pushes out, gives
    /// its unsent files to [`super::Chats::parked`] instead.
    fn set_aside(&mut self, pane: ChatPane, now: Instant) -> Aside {
        let pane_id = pane.target.pane_id.clone();
        let transport = pane.target.route.transport_label();
        let (rested, gone) = match self.resting.put(pane, now) {
            Put::Kept(out) => {
                tracing::info!(
                    pane = %pane_id,
                    transport,
                    resting = self.resting.len(),
                    "Chat set aside to make room"
                );
                (true, out)
            }
            Put::Refused(pane) => {
                tracing::debug!(pane = %pane_id, transport, "Chat let go to make room");
                (false, Some(pane))
            }
        };
        let discarded_remote = gone.as_ref().map(|pane| !pane.target.is_local());
        if let Some(mut gone) = gone
            && !gone.attachments.is_empty()
        {
            self.parked
                .insert(gone.target.clone(), std::mem::take(&mut gone.attachments));
        }
        Aside {
            rested,
            discarded_remote,
        }
    }

    /// The pane for `target`, which was not attached: its resting chat,
    /// shown at once, or a new one holding the files kept for it.
    /// Whether the chat of `pane_id` rests.
    #[cfg(test)]
    pub(crate) fn resting(&self, pane_id: &str) -> bool {
        self.resting.contains(pane_id)
    }

    #[cfg(test)]
    pub(crate) fn resting_target(&self, target: &Target) -> bool {
        self.resting.contains_target(target)
    }

    pub(super) fn revive(&mut self, target: Target, now: Instant) -> ChatPane {
        if let Some((pane, rested)) = self.resting.take(&target, now) {
            // Layout, width, and code settings may have changed meanwhile;
            // the snapshot on its way prepares the text again.
            pane.list.remeasure();
            tracing::info!(
                pane = %pane.target.pane_id,
                transport = pane.target.route.transport_label(),
                rested_ms = u64::try_from(rested.as_millis()).unwrap_or(u64::MAX),
                "Chat back from rest, shown while it reconnects"
            );
            return pane;
        }
        tracing::debug!(
            pane = %target.pane_id,
            transport = target.route.transport_label(),
            "Chat attaching without a transcript"
        );
        let mut pane = ChatPane::new(target);
        pane.rail = !self.rail_starts_closed;
        if let Some(files) = self.parked.remove(&pane.target) {
            pane.attachments = files;
        }
        self.maybe_mark_cache_pending(&mut pane, now);
        pane
    }
}

impl ChatPane {
    /// Lets the connection go and keeps the rest, including the cursor so the
    /// next connection replays only missed changes (or receives a fresh
    /// snapshot if the gap exceeded the program's replay window) instead of
    /// re-downloading the entire transcript on every tab or host switch.
    fn rest(&mut self) {
        self.link = None;
        self.retry_at = None;
        self.failures = 0;
        self.dialed = None;
        self.loading_since = None;
        self.loading_shown = false;
        self.syncing = true;
        self.menu = None;
        self.menu_search = None;
        self.shortcuts.set(false, crate::motion::now(), false);
        self.session.lost(&Error::Closed);
        // Workers still running for it finish into a pane no longer
        // attached, so their tickets would never come back and would hold
        // its worker slots. A new generation drops their results instead;
        // the textures were already released when it was set aside.
        self.prepared.visuals = Default::default();
    }
}

/// What panes no longer attached drew, for the window to let go of.
#[derive(Default)]
pub(crate) struct Released {
    pub(crate) textures: Vec<Arc<RenderImage>>,
    /// Library thumbnails a picture viewer drew, by item.
    pub(crate) thumbs: Vec<(Uuid, Arc<Image>)>,
}

/// The panes on screen, most recently seen first.
#[derive(Default)]
pub(crate) struct Seen {
    panes: VecDeque<String>,
}

impl Seen {
    /// Notes `panes`, the ones on screen with the focused first, as the
    /// most recently seen.
    pub(crate) fn note<'a>(&mut self, panes: impl IntoIterator<Item = &'a str>) {
        let mut unique: Vec<&str> = Vec::new();
        for pane in panes {
            if !unique.contains(&pane) {
                unique.push(pane);
            }
        }
        let panes = unique;
        // Every tick notes the same panes; only a change moves the order.
        if self.panes.len() >= panes.len()
            && panes
                .iter()
                .zip(&self.panes)
                .all(|(pane, seen)| *pane == seen)
        {
            return;
        }
        self.panes.retain(|seen| !panes.contains(&seen.as_str()));
        for pane in panes.into_iter().rev() {
            self.panes.push_front(pane.to_owned());
        }
        self.panes.truncate(MAX_SEEN);
    }

    /// How recently `pane` was seen: `0` for the latest.
    fn recency(&self, pane: &str) -> Option<usize> {
        self.panes.iter().position(|seen| seen == pane)
    }

    /// Where the bound puts `pane`, lower first: the `focused` pane on
    /// screen, the others `on_screen`, those `holding` files for an unsent
    /// prompt, then the rest by how recently they were seen, and last those
    /// never seen.
    pub(crate) fn rank(
        &self,
        pane: &str,
        focused: Option<&str>,
        on_screen: &[String],
        holding: &[String],
    ) -> u8 {
        if focused == Some(pane) {
            0
        } else if on_screen.iter().any(|shown| shown == pane) {
            1
        } else if holding.iter().any(|held| held == pane) {
            2
        } else {
            self.recency(pane).map_or(u8::MAX, |at| {
                u8::try_from(at).map_or(u8::MAX - 1, |at| at.saturating_add(3).min(u8::MAX - 1))
            })
        }
    }
}

/// Compact row metadata read directly from an attached or resting chat
/// transcript in memory, matching the iOS home list preview.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct RowPreview {
    /// Waiting question title, else latest agent reply, else latest user prompt.
    pub(crate) text: Option<String>,
    /// Start timestamp (ms since Unix epoch) of an in-flight turn.
    pub(crate) turn_started_ms: Option<u64>,
    /// End timestamp (ms since Unix epoch) of the latest completed turn.
    pub(crate) last_turn_ended_ms: Option<u64>,
}

impl super::Chats {
    /// Lightweight revision of attached/resting chat transcripts so hosted
    /// layouts notice new agent replies without walking full transcripts.
    pub(crate) fn preview_revision(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for pane in self
            .panes
            .iter()
            .chain(self.resting.panes.iter().map(|(pane, _)| pane))
        {
            let t = pane.session.transcript();
            pane.target.pane_id.hash(&mut hasher);
            t.entries.len().hash(&mut hasher);
            t.entries.last().map(|e| e.id).hash(&mut hasher);
            t.permissions.len().hash(&mut hasher);
            t.turn.map(|turn| turn.started_ms).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Reads the latest preview text and turn timestamps for `pane_id` from
    /// memory (attached or resting chat panes only; zero I/O).
    pub(crate) fn row_preview(&self, pane_id: &str) -> Option<RowPreview> {
        let pane = self
            .panes
            .iter()
            .chain(self.resting.panes.iter().map(|(pane, _)| pane))
            .find(|pane| pane.target.pane_id == pane_id)?;
        let transcript = pane.session.transcript();
        let question = transcript
            .permissions
            .first()
            .map(|perm| sheprd_chat_protocol::excerpt::one_line(&perm.title, 220))
            .filter(|line| !line.is_empty());
        let last_agent = transcript
            .entries
            .iter()
            .rev()
            .find_map(|entry| match &entry.kind {
                sheprd_chat_protocol::EntryKind::Agent { text } => {
                    let line = sheprd_chat_protocol::excerpt::one_line(text, 220);
                    (!line.is_empty()).then_some(line)
                }
                _ => None,
            });
        let last_user = transcript
            .entries
            .iter()
            .rev()
            .find_map(|entry| match &entry.kind {
                sheprd_chat_protocol::EntryKind::User { text, .. } => {
                    let line = sheprd_chat_protocol::excerpt::one_line(text, 220);
                    (!line.is_empty()).then_some(line)
                }
                _ => None,
            });
        let last_turn_ended_ms = transcript
            .entries
            .iter()
            .rev()
            .find_map(|entry| match &entry.kind {
                sheprd_chat_protocol::EntryKind::Turn(turn) => Some(turn.ended_ms),
                _ => None,
            })
            .flatten();
        Some(RowPreview {
            text: question.or(last_agent).or(last_user),
            turn_started_ms: transcript.turn.map(|turn| turn.started_ms),
            last_turn_ended_ms,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

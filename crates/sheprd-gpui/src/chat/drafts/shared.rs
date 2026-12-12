//! Multi-device drafts: the draft a chat's program shares with every client
//! of the chat. What is typed here shows in the phone's composer and another
//! window's, and what they type shows here, so a message begun on one device
//! is finished on another. The rules are the protocol's [`DraftSync`]; the drafts kept on
//! this computer (`super`) still bring text back after a restart.

use std::time::Duration;

use gpui::Context;
use sheprd_chat_protocol::DraftSync;

use crate::SheprdWindow;

/// How often typing sends the draft at most, so a burst of keys is one
/// message to the program and every client it has.
const SEND_EVERY: Duration = Duration::from_millis(400);

/// One composer's share of its chat's draft; a new composer is a new editor.
#[derive(Debug, Default)]
pub(crate) struct SharedDraft {
    sync: DraftSync,
    /// A send waits out [`SEND_EVERY`].
    waiting: bool,
}

impl SharedDraft {
    /// The text a new composer opened with, kept on this computer.
    pub(crate) fn restored(&mut self, text: &str) {
        self.sync.restored(text);
    }
}

impl SheprdWindow {
    /// Shows a draft another client typed in each chat whose composer has
    /// no edit waiting to be sent, and sends what was typed here once no
    /// send waits. An attached chat only: a draft goes to the program now
    /// or not at all, and the next snapshot says where it stands.
    pub(in crate::chat) fn follow_shared_drafts(&mut self, cx: &mut Context<Self>) {
        for pane in self.chats.panes_mut() {
            let Some(composer) = pane.composer.clone() else {
                continue;
            };
            if !pane.attached() {
                continue;
            }
            let input = composer.read(cx);
            // Text being composed through an input method is left alone.
            if input.is_composing() {
                continue;
            }
            let typed = input.text().to_owned();
            let draft = pane.session.transcript().draft.as_ref();
            if let Some(text) = pane.shared_draft.sync.observe(draft, &typed) {
                // Kept on this computer too, as the composer reports it.
                composer.update(cx, |input, cx| input.set_text_at(&text, text.len(), cx));
                continue;
            }
            // A code or key the sign-in asked for stays on this computer.
            if pane.shared_draft.waiting || super::super::view::sign_in::wants_code(pane) {
                continue;
            }
            if let Some(command) = pane.shared_draft.sync.edited(&typed) {
                // The link writes commands in order, so one handed to it
                // arrives; should a draft taken meanwhile be older, the
                // edit coming back puts it right.
                let reached = pane
                    .send(command)
                    .inspect_err(|error| tracing::debug!(%error, "Cannot share a chat draft"))
                    .is_ok();
                pane.shared_draft.sync.delivered(&typed, reached);
            }
        }
    }

    /// The composer of the chat in `pane_id` changed: its draft is sent a
    /// moment later, with whatever else is typed by then.
    pub(in crate::chat) fn shared_draft_typed(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if std::mem::replace(&mut pane.shared_draft.waiting, true) {
            return;
        }
        let pane_id = pane_id.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEND_EVERY).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(pane) = this.chats.pane_mut(&pane_id) {
                    pane.shared_draft.waiting = false;
                }
                this.follow_shared_drafts(cx);
            });
        })
        .detach();
    }
}

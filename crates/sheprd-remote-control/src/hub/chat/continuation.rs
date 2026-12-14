//! The host needs thread identity for a reviewed move. Keep the phone
//! stream at its previous shape, including one change for every cursor.
use crate::hub::chat::{Chat, State, View, lock};
use sheprd_chat_protocol::{Change, Entry, EntryKind, Transcript, thread::ThreadId};

fn name_guest(text: &mut String, guest: &mut Option<sheprd_chat_protocol::Guest>) {
    if let Some(guest) = guest.take() {
        *text = format!("{}: {text}", guest.label());
    }
}

pub(super) fn for_phone(entry: &mut Entry) {
    if let EntryKind::User { text, guest, .. } = &mut entry.kind {
        name_guest(text, guest);
    }
    if let EntryKind::Handoff(handoff) = &entry.kind {
        entry.kind = handoff.as_notice();
    }
}

impl State {
    pub(super) fn phone_snapshot(&mut self, transcript: &mut Transcript) {
        self.thread = transcript.thread.take();
        for queued in &mut transcript.queued {
            name_guest(&mut queued.text, &mut queued.guest);
        }
        for entry in &mut transcript.entries {
            for_phone(entry)
        }
    }

    pub(super) fn phone_change(&mut self, mut change: Change) -> Change {
        match &mut change {
            Change::Thread { thread } => {
                self.thread = thread.validate().is_ok().then(|| thread.clone());
                Change::Clients {
                    count: self.transcript.clients,
                }
            }
            Change::Queue { queued } => {
                for item in queued {
                    name_guest(&mut item.text, &mut item.guest);
                }
                change
            }
            Change::Push { entry } | Change::Replace { entry } => {
                for_phone(entry);
                change
            }
            _ => change,
        }
    }
}

impl Chat {
    pub(crate) fn thread_id(&self) -> Option<ThreadId> {
        lock(&self.state).thread.as_ref().map(|t| t.id)
    }

    /// Match the recorder's session at the cursor the phone displayed.
    pub(crate) fn library_session(&self, epoch: uuid::Uuid, entry: u64) -> Option<String> {
        let state = lock(&self.state);
        if state.cursor?.epoch != epoch
            || !matches!(
                state
                    .transcript
                    .entry(sheprd_chat_protocol::EntryId(entry))?
                    .kind,
                EntryKind::Agent { .. }
            )
        {
            return None;
        }
        Some(match (&state.thread, &state.transcript.session) {
            (Some(thread), _) => thread.id.to_string(),
            (None, Some(session)) => session.id.clone(),
            (None, None) => epoch.to_string(),
        })
    }

    /// Read the transcript and its private thread at the same cursor.
    pub(crate) fn continuation_view(&self) -> View {
        let state = lock(&self.state);
        let mut transcript = state.transcript.clone();
        transcript.thread.clone_from(&state.thread);
        View {
            transcript,
            connected: state.connected,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hub::chat::continuation::*;
    use sheprd_chat_protocol::{Agent, Cursor, EntryId, HandedOver, ServerMessage, thread::Thread};

    #[test]
    fn library_session_checks_the_visible_reply_and_epoch() {
        let chat = Chat::dummy_for_test("core:fixture");
        let cursor = Cursor::new_epoch();
        let thread = Thread::new(ThreadId::random(), Agent::Codex);
        let transcript = Transcript {
            thread: Some(thread.clone()),
            entries: vec![Entry {
                id: EntryId(1),
                kind: EntryKind::Agent {
                    text: "clip".into(),
                },
            }],
            ..Default::default()
        };
        assert!(chat.receive(
            ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript)
            },
            &chat.all
        ));
        assert_eq!(
            chat.library_session(cursor.epoch, 1),
            Some(thread.id.to_string())
        );
        assert_eq!(chat.library_session(cursor.epoch, 2), None);
        assert_eq!(chat.library_session(Cursor::new_epoch().epoch, 1), None);
    }

    #[test]
    fn continuation_keeps_identity_on_host_without_sending_new_variants_to_phones() {
        let chat = Chat::dummy_for_test("core:fixture");
        let thread = Thread::new(ThreadId::random(), Agent::Codex);
        let mut cursor = Cursor::new_epoch();
        let entry = Entry {
            id: EntryId(1),
            kind: EntryKind::Handoff(HandedOver {
                from: None,
                kept: 1,
                omitted: 0,
                resumed: false,
                to: Agent::Codex,
            }),
        };
        let transcript = Transcript {
            thread: Some(thread.clone()),
            entries: vec![entry.clone()],
            ..Default::default()
        };
        assert!(chat.receive(
            ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript)
            },
            &chat.all
        ));
        assert_eq!(chat.thread_id(), Some(thread.id));
        assert_eq!(chat.summary().thread_id, Some(thread.id));
        assert!(chat.view().transcript.thread.is_none());
        assert!(matches!(
            chat.view().transcript.entries[0].kind,
            EntryKind::Notice { .. }
        ));
        let updated = Thread::new(ThreadId::random(), Agent::Claude);
        cursor.seq += 1;
        assert!(chat.receive(
            ServerMessage::Change {
                cursor,
                change: Change::Thread {
                    thread: updated.clone()
                }
            },
            &chat.all
        ));
        cursor.seq += 1;
        assert!(chat.receive(
            ServerMessage::Change {
                cursor,
                change: Change::Replace { entry }
            },
            &chat.all
        ));
        assert_eq!(chat.summary().thread_id, Some(updated.id));
        assert_eq!(chat.continuation_view().transcript.thread, Some(updated));
        let (phone, position) = chat.base();
        assert_eq!(position, Some(cursor));
        assert!(phone.thread.is_none());
        assert!(matches!(phone.entries[0].kind, EntryKind::Notice { .. }));
    }
}

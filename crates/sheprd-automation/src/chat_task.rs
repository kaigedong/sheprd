//! A literal checkout and (optionally) one native conversation. Never expand
//! trigger tokens in a destination or put an attach address in a script.
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{EndpointId, automation::endpoint_tag};
#[cfg(test)]
use sheprd_chat_protocol::{Transcript, automation::chat_key};
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watch {
    pub slug: String,
    pub number: u64,
    pub checks: bool,
    pub reviews: bool,
    pub conflicts: bool,
    pub merged: bool,
}

impl Watch {
    pub fn valid(&self) -> bool {
        self.number > 0
            && self.number <= i32::MAX as u64
            && self.slug.split_once('/').is_some_and(|(owner, name)| {
                [owner, name].iter().all(|part| {
                    !matches!(*part, "" | "." | "..")
                        && part.len() <= 100
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                })
            })
            && (self.checks || self.reviews || self.conflicts || self.merged)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ChatTask {
    pub cwd: String,
    pub branch: String,
    pub workspace: String,
    pub harness: String,
    pub chat: Option<String>,
    pub watch: Option<Watch>,
    pub prompt: String,
}

impl ChatTask {
    /// Filter terminal labels without attaching to unrelated conversations.
    /// The full key is verified again on the sending socket.
    pub fn matches_endpoint(&self, endpoint: &EndpointId) -> bool {
        self.chat
            .as_ref()
            .is_some_and(|key| key.ends_with(&endpoint_tag(endpoint)))
    }
}

impl fmt::Display for ChatTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "chat_task {} in {:?} ({:?}, workspace {:?})",
            self.harness, self.cwd, self.branch, self.workspace
        )?;
        if let Some(chat) = &self.chat {
            write!(f, ", continue chat {chat}")?;
        } else {
            write!(f, ", new chat each run")?;
        }
        if let Some(w) = &self.watch {
            write!(
                f,
                ", watch github.com/{}#{} across pushes, send status when idle on:",
                w.slug, w.number
            )?;
            for (enabled, name) in [
                (w.checks, "check failure or all passed"),
                (w.reviews, "new reviews"),
                (w.conflicts, "conflicts"),
                (w.merged, "merge"),
            ] {
                if enabled {
                    write!(f, " {name},")?;
                }
            }
            write!(f, " stop on merge or close")?;
        }
        Ok(())
    }
}

#[test]
fn bound_identity_changes_with_session_permissions_or_provider() {
    let id = EndpointId::random();
    let mut t = Transcript::new("Codex");
    assert!(chat_key(&id, &t).is_none());
    t.session = Some(sheprd_chat_protocol::SessionInfo {
        restored_entries: Default::default(),
        id: "synthetic".into(),
        cwd: None,
        title: None,
        continued: None,
        can_steer: false,
    });
    let original = chat_key(&id, &t);
    assert!(original.is_some());
    assert_ne!(original, chat_key(&EndpointId::random(), &t));
    t.auto_accept = true;
    assert_ne!(original, chat_key(&id, &t));
    t.auto_accept = false;
    t.agent = "Claude".into();
    assert_ne!(original, chat_key(&id, &t));
    t.read_only = true;
    assert!(chat_key(&id, &t).is_none());
}

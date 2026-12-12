//! Personal bots. Only the owner can see or change a profile. An invitation
//! snapshots a separate brief. Guest requests can never name an owner chat.
mod model;
mod store;
#[cfg(test)]
mod tests;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p256::ecdsa::VerifyingKey;
#[cfg(any(feature = "server", test))]
use p256::ecdsa::{Signature, signature::Verifier};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Could not save or read bot data")]
    Io(#[from] std::io::Error),
    #[error("Invalid bot data")]
    Json(#[from] serde_json::Error),
    #[error("Access expired, revoked or unavailable")]
    Denied,
    #[error("This changed on another device. Refresh before trying again.")]
    Conflict,
    #[error("Check the name, model, agent ID and text length")]
    Invalid,
    #[error("Check the recipient's device key")]
    Key,
    #[error("Limit reached. Daily requests reset at 00:00 UTC.")]
    Limit,
    #[error("Still answering. Refresh shortly.")]
    Busy,
    #[error("Local model unavailable. Check Ollama and the model name on this computer.")]
    Model,
    #[error("Could not verify the host clock")]
    Clock,
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    pub model: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub skill: String,
    #[serde(default)]
    pub memory: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bot {
    pub id: Uuid,
    pub profile: Profile,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Turn {
    pub id: Uuid,
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: Uuid,
    pub turns: Vec<Turn>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Invitation {
    pub id: Uuid,
    pub label: String,
    pub brief: String,
    pub expires: u64,
    pub accepted: bool,
    pub remaining: u8,
}

/// A single bot or a single grant. No canonical identifiers for other scopes.
#[derive(Default, Serialize)]
pub struct View {
    pub revision: u64,
    pub bots: Vec<Bot>,
    pub chats: Vec<Conversation>,
    pub invitations: Vec<Invitation>,
    pub remaining: u8,
    pub busy: bool,
    pub accepted: bool,
    pub expires: u64,
    pub address: String,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Owner {
    List,
    Read {
        bot: Uuid,
    },
    Create {
        profile: Profile,
        revision: u64,
    },
    Edit {
        bot: Uuid,
        profile: Profile,
        revision: u64,
    },
    Delete {
        bot: Uuid,
        revision: u64,
    },
    Invite {
        bot: Uuid,
        label: String,
        key: String,
        brief: String,
        revision: u64,
    },
    Revoke {
        bot: Uuid,
        grant: Uuid,
    },
    Chat {
        bot: Uuid,
        request: Chat,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Chat {
    Read,
    Check,
    Accept {
        revision: u64,
    },
    New {
        revision: u64,
    },
    Forget {
        chat: Uuid,
        revision: u64,
    },
    Stop {
        revision: u64,
    },
    Send {
        chat: Uuid,
        revision: u64,
        id: Uuid,
        text: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    pub grant: Uuid,
    pub nonce: Uuid,
    pub body: String,
    pub signature: String,
}

#[derive(Clone, Copy)]
enum Scope {
    Owner(Uuid),
    #[cfg_attr(not(any(feature = "server", test)), allow(dead_code))]
    Guest(Uuid),
}

fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| Error::Clock)
}

fn check(text: &str, max: usize) -> Result<()> {
    if text.len() > max
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

impl Profile {
    fn validate(&self) -> Result<()> {
        check(&self.name, 64)?;
        check(&self.folder, 2048)?;
        if self.folder.contains(['\n', '\t'])
            || self.agent.len() > 64
            || !self
                .agent
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err(Error::Invalid);
        }
        check(&self.instructions, 4096)?;
        check(&self.skill, 2048)?;
        check(&self.memory, 2048)?;
        if self.name.trim().is_empty()
            || self.name.contains(['\n', '\t'])
            || self.model.len() > 96
            || !self
                .model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./:".contains(&b))
            || self.model.contains("..")
            || self.model.to_ascii_lowercase().contains("cloud")
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

fn key(s: &str) -> Result<VerifyingKey> {
    let bytes = B64.decode(s).map_err(|_| Error::Key)?;
    if bytes.len() != 65 {
        return Err(Error::Key);
    }
    VerifyingKey::from_sec1_bytes(&bytes).map_err(|_| Error::Key)
}

/// Use a one-time server nonce. The web handler consumes it before this call.
/// No owner command can be decoded here, including via a forged op field.
#[cfg(any(feature = "server", test))]
pub(crate) fn recipient(dir: &Path, signed: Signed) -> Result<View> {
    let scope = Scope::Guest(signed.grant);
    store::read(dir, |db, at| {
        let g = db.grant(signed.grant, at)?;
        let bytes = B64.decode(&signed.signature).map_err(|_| Error::Denied)?;
        let signature = Signature::from_slice(&bytes).map_err(|_| Error::Denied)?;
        let message = format!(
            "sheprd-bot-v1\n{}\n{}\n{}",
            signed.grant, signed.nonce, signed.body
        );
        key(&g.key)?
            .verify(message.as_bytes(), &signature)
            .map_err(|_| Error::Denied)
    })?;
    let request = serde_json::from_str(&signed.body)?;
    if matches!(request, Chat::Check) {
        // The signature check above already verified current access. Never
        // re-send a transcript for a background liveness check.
        return Ok(View::default());
    }
    chat(dir, scope, request, model::answer)
}

pub fn owner(dir: &Path, action: Owner) -> Result<View> {
    match action {
        Owner::List => store::read(dir, |db, at| db.view(None, at)),
        Owner::Read { bot } => store::read(dir, |db, at| db.view(Some(Scope::Owner(bot)), at)),
        Owner::Chat { bot, request } => chat(dir, Scope::Owner(bot), request, model::answer),
        change => store::write(dir, |db, at| db.change(change, at)),
    }
}

fn chat(
    dir: &Path,
    scope: Scope,
    op: Chat,
    answer: impl FnOnce(&Profile, &[Turn], &str) -> Result<String>,
) -> Result<View> {
    let Chat::Send {
        chat,
        revision,
        id,
        text,
    } = op
    else {
        if matches!(op, Chat::Read) {
            return store::read(dir, |db, at| db.view(Some(scope), at));
        }
        return store::write(dir, |db, at| db.manage(scope, op, at));
    };
    check(&text, 4096)?;
    if text.trim().is_empty() {
        return Err(Error::Invalid);
    }
    let (profile, history, lease) =
        store::write(dir, |db, at| db.reserve(scope, chat, id, revision, at))?;
    // Never hold the store lock while waiting for a model. Re-check the
    // grant and the lease after inference, even on a successful response.
    let result = answer(&profile, &history, &text).and_then(|reply| {
        check(&reply, 8192)?;
        if reply.trim().is_empty() {
            return Err(Error::Model);
        }
        Ok(reply)
    });
    let view = store::write(dir, |db, at| {
        let session = db.session(scope, at)?;
        if session.lease != Some(lease) || lease.until <= at {
            return Err(Error::Conflict);
        }
        session.lease = None;
        if let Ok(reply) = &result {
            let thread = session.thread(chat)?;
            if thread.turns.len() >= 24 {
                thread.turns.remove(0);
            }
            thread.turns.push(Turn {
                id,
                question: text,
                answer: reply.clone(),
            });
        }
        session.revision += 1;
        db.view(Some(scope), at)
    })?;
    result.map(|_| view)
}

//! Personal bots. Only the owner can see or change a profile. An invitation
//! snapshots a separate brief and backend target. Guest requests can never name
//! an owner chat or see host endpoints, commands, or credentials.

mod acp;
mod credentials;
mod model;
mod proxy;
mod sandbox;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod sandbox_tests;
mod store;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p256::ecdsa::VerifyingKey;
#[cfg(any(feature = "server", test))]
use p256::ecdsa::{Signature, signature::Verifier};
use serde::{Deserialize, Serialize};
use std::{
    net::IpAddr,
    path::Path,
    str::FromStr,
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
    #[error("Check the name, backend, model, endpoint, command and text length")]
    Invalid,
    #[error("Check the recipient's device key")]
    Key,
    #[error("Limit reached. Daily requests reset at 00:00 UTC.")]
    Limit,
    #[error("Still answering. Refresh shortly.")]
    Busy,
    #[error(
        "Model or ACP agent unavailable on this computer. Check the backend settings and sign-in."
    )]
    Model,
    #[error(
        "API key required for this provider. Save it in Bots or set the provider environment variable on this computer."
    )]
    Credentials,
    #[error(
        "This computer cannot isolate an ACP agent for bot chats. Use Claude CLI or a direct model provider, or install bwrap on Linux."
    )]
    Sandbox,
    #[error("Could not verify the host clock")]
    Clock,
}

type Result<T> = std::result::Result<T, Error>;

/// Which inference backend answers text conversations and shared bot chats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    #[default]
    Ollama,
    Openai,
    Anthropic,
    Gemini,
    Openrouter,
    OpenaiCompatible,
    Acp,
}

impl Backend {
    pub const ALL: [Self; 7] = [
        Self::Ollama,
        Self::Openai,
        Self::Anthropic,
        Self::Gemini,
        Self::Openrouter,
        Self::OpenaiCompatible,
        Self::Acp,
    ];

    pub const PROVIDERS: [Self; 6] = [
        Self::Ollama,
        Self::Openai,
        Self::Anthropic,
        Self::Gemini,
        Self::Openrouter,
        Self::OpenaiCompatible,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::Openai => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::Openrouter => "openrouter",
            Self::OpenaiCompatible => "openai_compatible",
            Self::Acp => "acp",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::Openai => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Gemini",
            Self::Openrouter => "OpenRouter",
            Self::OpenaiCompatible => "OpenAI-compatible",
            Self::Acp => "ACP agent",
        }
    }

    pub const fn requires_key(self) -> bool {
        matches!(
            self,
            Self::Openai | Self::Anthropic | Self::Gemini | Self::Openrouter
        )
    }

    pub const fn accepts_key(self) -> bool {
        !matches!(self, Self::Acp)
    }

    pub const fn uses_endpoint(self) -> bool {
        matches!(self, Self::Ollama | Self::OpenaiCompatible)
    }

    pub const fn model_placeholder(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama model · optional for workspace agents, e.g. llama3.2",
            Self::Openai => "OpenAI model · e.g. gpt-4.1-mini",
            Self::Anthropic => "Anthropic model · e.g. claude-sonnet-4-20250514",
            Self::Gemini => "Gemini model · e.g. gemini-2.5-flash",
            Self::Openrouter => "OpenRouter model · e.g. anthropic/claude-sonnet-4",
            Self::OpenaiCompatible => "Model ID · e.g. qwen2.5-14b-instruct",
            Self::Acp => "Optional model override for the ACP agent",
        }
    }
}

impl FromStr for Backend {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|b| b.key() == s)
            .ok_or(Error::Invalid)
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub backend: Backend,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub acp_command: Vec<String>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderStatus {
    pub backend: Backend,
    pub configured: bool,
    pub saved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub installed: bool,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ProviderStatus>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<AgentInfo>,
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
    SetKey {
        provider: Backend,
        key: String,
        #[serde(default)]
        bot: Option<Uuid>,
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

/// Internal execution snapshot used during inference. Kept separate from
/// `View` so guest views never receive host endpoints or local command paths.
pub(super) struct Runtime {
    pub name: String,
    pub backend: Backend,
    pub model: String,
    pub endpoint: String,
    pub agent: String,
    pub acp_command: Vec<String>,
    pub instructions: String,
    pub skill: String,
    pub memory: String,
    pub is_guest: bool,
}

impl Runtime {
    pub(super) fn ready(&self) -> bool {
        match self.backend {
            Backend::Acp => !self.agent.is_empty() || !self.acp_command.is_empty(),
            Backend::OpenaiCompatible => !self.model.is_empty() && !self.endpoint.is_empty(),
            Backend::Ollama
            | Backend::Openai
            | Backend::Anthropic
            | Backend::Gemini
            | Backend::Openrouter => !self.model.is_empty(),
        }
    }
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

/// Whether `host` names this computer or one on its private network.
/// Rejects link-local (`169.254.0.0/16`, `fe80::/10`) to block cloud metadata.
fn local_host(host: &str) -> bool {
    let host = host
        .strip_prefix('[')
        .unwrap_or(host)
        .trim_end_matches(']')
        .trim_end_matches('.');
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            v4.is_loopback()
                || v4.octets()[0] == 10
                || (v4.octets()[0] == 172 && (16..=31).contains(&v4.octets()[1]))
                || v4.octets()[..2] == [192, 168]
        }
        Ok(IpAddr::V6(v6)) => {
            let first = v6.segments()[0];
            v6.is_loopback() || first & 0xfe00 == 0xfc00
        }
        Err(_) => false,
    }
}

pub(super) fn is_local_url(raw: &str) -> bool {
    url::Url::parse(raw.trim())
        .ok()
        .and_then(|u| u.host_str().map(local_host))
        .unwrap_or(false)
}

/// Validates a provider endpoint URL: HTTPS anywhere, plain HTTP only for
/// loopback or private LAN hosts, never with embedded credentials, query, or
/// fragment.
fn valid_endpoint(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return false;
    }
    let Ok(url) = url::Url::parse(trimmed) else {
        return false;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str().filter(|h| !h.is_empty()) else {
        return false;
    };
    match url.scheme() {
        "https" => !is_link_local(host),
        "http" => local_host(host),
        _ => false,
    }
}

fn is_link_local(host: &str) -> bool {
    let host = host
        .strip_prefix('[')
        .unwrap_or(host)
        .trim_end_matches(']')
        .trim_end_matches('.');
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_link_local(),
        Ok(IpAddr::V6(v6)) => (v6.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => false,
    }
}

impl Profile {
    /// Whether this profile can answer text chats and be shared via invitations.
    pub fn has_text_backend(&self) -> bool {
        match self.backend {
            Backend::Acp => !self.agent.is_empty() || !self.acp_command.is_empty(),
            Backend::OpenaiCompatible => !self.model.is_empty() && !self.endpoint.is_empty(),
            Backend::Ollama
            | Backend::Openai
            | Backend::Anthropic
            | Backend::Gemini
            | Backend::Openrouter => !self.model.is_empty(),
        }
    }

    /// Short human-readable summary of the configured backend for UI headers.
    pub fn backend_summary(&self) -> String {
        match self.backend {
            Backend::Acp => {
                let target = if !self.acp_command.is_empty() {
                    "custom ACP".to_owned()
                } else if let Ok(agent) = self.agent.parse::<sheprd_chat_protocol::Agent>() {
                    agent.display_name().to_owned()
                } else if !self.agent.is_empty() {
                    self.agent.clone()
                } else {
                    "ACP".to_owned()
                };
                if self.model.is_empty() {
                    format!("ACP · {target}")
                } else {
                    format!("ACP · {target} · {}", self.model)
                }
            }
            other => {
                if self.model.is_empty() {
                    other.label().to_owned()
                } else {
                    format!("{} · {}", other.label(), self.model)
                }
            }
        }
    }

    pub(super) fn same_runtime(&self, other: &Self) -> bool {
        self.backend == other.backend
            && self.model == other.model
            && self.endpoint == other.endpoint
            && self.acp_command == other.acp_command
            && (self.backend != Backend::Acp || self.agent == other.agent)
    }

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
            || self.model.len() > 128
            || !self
                .model
                .bytes()
                .all(|b| b.is_ascii_graphic() && !matches!(b, b'?' | b'&' | b'#'))
            || self.model.contains("..")
        {
            return Err(Error::Invalid);
        }
        if !self.endpoint.is_empty()
            && (!self.backend.uses_endpoint() || !valid_endpoint(&self.endpoint))
        {
            return Err(Error::Invalid);
        }
        if !self.acp_command.is_empty() {
            if self.backend != Backend::Acp || self.acp_command.len() > 16 {
                return Err(Error::Invalid);
            }
            for token in &self.acp_command {
                if token.is_empty() || token.len() > 256 || token.chars().any(char::is_control) {
                    return Err(Error::Invalid);
                }
            }
        }
        if self.backend == Backend::Acp && self.acp_command.is_empty() && !self.agent.is_empty() {
            self.agent
                .parse::<sheprd_chat_protocol::Agent>()
                .map_err(|_| Error::Invalid)?;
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
    let creds = credentials::Credentials::for_host(dir);
    recipient_with(dir, signed, &creds)
}

#[cfg(any(feature = "server", test))]
fn recipient_with(dir: &Path, signed: Signed, creds: &credentials::Credentials) -> Result<View> {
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
    chat(dir, scope, request, |runtime, turns, q| {
        model::answer(runtime, turns, q, creds)
    })
}

pub fn owner(dir: &Path, action: Owner) -> Result<View> {
    let creds = credentials::Credentials::for_host(dir);
    owner_with(dir, action, &creds)
}

fn owner_with(dir: &Path, action: Owner, creds: &credentials::Credentials) -> Result<View> {
    let mut view = match action {
        Owner::List => store::read(dir, |db, at| db.view(None, at))?,
        Owner::Read { bot } => store::read(dir, |db, at| db.view(Some(Scope::Owner(bot)), at))?,
        Owner::Chat { bot, request } => {
            chat(dir, Scope::Owner(bot), request, |runtime, turns, q| {
                model::answer(runtime, turns, q, creds)
            })?
        }
        Owner::SetKey { provider, key, bot } => {
            creds.set(provider, &key)?;
            match bot {
                Some(id) => store::read(dir, |db, at| db.view(Some(Scope::Owner(id)), at))?,
                None => store::read(dir, |db, at| db.view(None, at))?,
            }
        }
        change => store::write(dir, |db, at| db.change(change, at))?,
    };
    view.providers = creds.statuses();
    view.agents = acp::installed_agents();
    Ok(view)
}

fn chat(
    dir: &Path,
    scope: Scope,
    op: Chat,
    answer: impl FnOnce(&Runtime, &[Turn], &str) -> Result<String>,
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
    let (runtime, history, lease) =
        store::write(dir, |db, at| db.reserve(scope, chat, id, revision, at))?;
    // Never hold the store lock while waiting for a model or ACP agent.
    // Re-check the grant and the lease after inference, even on a successful response.
    let result = answer(&runtime, &history, &text).and_then(|reply| {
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

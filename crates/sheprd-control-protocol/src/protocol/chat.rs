//! The native views of `herdr-acp` chats over their panes.
use super::app::Switch;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChatOp {
    Inbox {
        pane: Option<String>,
        action: Option<sheprd_remote_control::control::inbox::Action>,
        until_ms: Option<u64>,
    },
    Status,
    /// Opens a tab running a `herdr-acp` chat with a built-in agent, by
    /// name, or with none, the caller's own chat's agent and settings.
    New {
        #[serde(default)]
        agent: Option<String>,
        /// The pane whose workspace and folder it starts in, else the
        /// caller's own, else the focused one.
        #[serde(default)]
        pane: Option<String>,
        /// A brief the chat starts with, sent as its first prompt and shown
        /// as another agent's, at most [`MAX_BRIEF`] bytes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    /// Start the chat as the only tab of a new background space.
    NewSpace {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    /// Moves a pane's terminal agent into a chat in the same pane and
    /// conversation: stops its CLI, then continues its session in the chat.
    Convert {
        /// The pane, else the caller's own, else the focused one.
        #[serde(default)]
        pane: Option<String>,
    },
    /// The person's text shortcuts, which every chat's composer offers.
    Shortcuts,
    /// Slash commands advertised by the active agent in this pane.
    Commands {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<String>,
    },
    /// Recent suggested prompts from the pane's loaded chat transcript.
    Suggestions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<String>,
    },
    /// Lists the earlier agent sessions of a project on this computer that
    /// a chat can continue, newest first, or continues one in a new chat
    /// tab, as a chat's `/resume` does. A session a chat already runs is
    /// never started twice.
    Resume {
        /// The project's folder, else the pane's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        /// The pane whose folder names the project and whose workspace a
        /// new chat opens in, else the caller's own, else the focused one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<String>,
        /// The agent's session id to continue; none lists the sessions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
        /// List every project's sessions, not only this one's.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        all: bool,
    },
    /// Stars (`on`) or unstars (`off`) a pane's agent, which the agents
    /// panel and phones then list first. Any agent, not only a chat's.
    Favorite {
        switch: Switch,
        /// The pane, else the caller's own, else the focused one.
        #[serde(default)]
        pane: Option<String>,
    },
    /// Marks a pane's agent unread (`on`), as if it had replied since anyone
    /// read it, or read (`off`), on every device its host's daemon serves.
    Unread {
        switch: Switch,
        /// The pane, else the caller's own, else the focused one.
        #[serde(default)]
        pane: Option<String>,
    },
    /// Shows the chat view over a pane (`on`), or its terminal (`off`).
    View {
        switch: Switch,
        /// The pane, else the caller's own, else the focused one.
        #[serde(default)]
        pane: Option<String>,
    },
    /// Lists a chat's available ACP agents and models (when both `agent` and
    /// `model` are absent), or switches its agent and/or model.
    Switch {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// The pane, else the caller's own, else the focused one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<String>,
    },
    /// Opens voice mode over a pane's chat (`on`), which listens on the
    /// microphone and reads the answers aloud, or ends it (`off`).
    Voice {
        switch: Switch,
        /// The pane, else the caller's own, else the focused one.
        #[serde(default)]
        pane: Option<String>,
    },
}

/// The longest model identifier or name `chat switch --model` takes, in bytes.
pub const MAX_MODEL_NAME: usize = 256;

/// Whether `model` is a valid non-empty, bounded model selector.
pub fn valid_model(model: &str) -> bool {
    let trimmed = model.trim();
    !trimmed.is_empty() && trimmed.len() <= MAX_MODEL_NAME
}

/// The longest brief `chat new` carries, in bytes: one of newlines, which
/// JSON doubles, still fits [`MAX_MESSAGE`](crate::protocol::MAX_MESSAGE),
/// and it is under the longest prompt a chat takes. A client checks the
/// encoded request as well, for text that escapes longer.
pub const MAX_BRIEF: usize = 96 * 1024;

/// How long `chat new` with a brief may take to answer: its file is written,
/// and for a chat on another host, copied there first, which can wait on an
/// SSH login or a cloud machine.
pub const BRIEF_WAIT_SECONDS: u64 = 90;

/// How long `chat switch` waits for the target chat to acknowledge the switch
/// command before timing out.
pub const SWITCH_WAIT_SECONDS: u64 = 5;

impl ChatOp {
    /// How long the request may take on purpose, beyond a plain answer.
    pub fn wait_seconds(&self) -> u64 {
        match self {
            Self::New {
                prompt: Some(_), ..
            } => BRIEF_WAIT_SECONDS,
            Self::NewSpace { prompt, .. } => {
                super::work::SPACE_CREATE_WAIT_SECONDS
                    + if prompt.is_some() {
                        BRIEF_WAIT_SECONDS
                    } else {
                        0
                    }
            }
            Self::Switch { agent: Some(_), .. } | Self::Switch { model: Some(_), .. } => {
                SWITCH_WAIT_SECONDS
            }
            _ => 0,
        }
    }
}

/// Whether `prompt` is a brief `chat new` may carry: not blank, and at most
/// [`MAX_BRIEF`] bytes.
pub fn valid_brief(prompt: &str) -> bool {
    !prompt.trim().is_empty() && prompt.len() <= MAX_BRIEF
}

/// Who owns input in the conversation pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    #[default]
    Chat,
    /// The running CLI's original editor is visible in the same pane.
    Terminal,
    ReadOnly,
}

/// One chat pane of the window's selected host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    pub pane_id: String,
    pub agent: String,
    /// "starting", "idle", "working", "blocked", "failed", or "exited".
    pub status: String,
    /// Connected to the program now, rather than reconnecting.
    pub attached: bool,
    /// The chat view stands over the pane; otherwise its terminal shows.
    pub shown: bool,
    /// Permission requests waiting for an answer.
    pub permissions: usize,
    /// Prompts waiting for the running turn.
    pub queued: usize,
    /// The model the agent says it uses, by name.
    #[serde(default)]
    pub model: Option<String>,
    /// How full the context window is, in percent, once the agent says.
    #[serde(default)]
    pub context: Option<u8>,
    #[serde(default)]
    pub input_mode: InputMode,
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    Inbox {
        pane_id: String,
        state: sheprd_remote_control::control::inbox::State,
    },
    Chats {
        chats: Vec<ChatInfo>,
    },
    View {
        pane_id: String,
        shown: bool,
    },
    /// Whether the pane's agent is a favorite now.
    Favorite {
        pane_id: String,
        favorite: bool,
    },
    /// Whether the pane's agent is unread now.
    Unread {
        pane_id: String,
        unread: bool,
    },
    /// Whether voice mode is open over the pane's chat now.
    Voice {
        pane_id: String,
        on: bool,
    },
    /// The chat's tab was asked for; it attaches once its program reports.
    Started {
        agent: String,
    },
    /// The first tab has opened and has a pane key.
    Space {
        space: Box<super::work::SpaceInfo>,
    },
    /// The agent is moving into a chat, which attaches once it has stopped
    /// and the program reports.
    Converting {
        agent: String,
        pane_id: String,
    },
    /// Earlier sessions a chat can continue, newest first.
    Resumable {
        sessions: Vec<ResumableInfo>,
    },
    /// The session already runs in the chat over `pane_id`; nothing started.
    AlreadyOpen {
        agent: String,
        pane_id: String,
    },
    Commands {
        pane_id: String,
        commands: Vec<sheprd_remote_control::control::SlashCommand>,
        complete: bool,
    },
    Suggestions {
        pane_id: String,
        suggestions: Vec<SuggestionInfo>,
    },
    /// The text shortcuts, pinned first and the rest ordered by `sort`.
    Shortcuts {
        shortcuts: Vec<ShortcutInfo>,
        /// How shortcuts are ordered within pinned and unpinned groups.
        #[serde(default)]
        sort: sheprd_remote_control::control::shortcuts::ShortcutSort,
        /// When the list was last edited, in milliseconds since the Unix
        /// epoch; 0 for a list never edited.
        updated_ms: u64,
        /// Every shortcut is listed: a reply stops short of
        /// [`MAX_SHORTCUT_BYTES`] encoded rather than exceed the message bound.
        complete: bool,
    },
    /// The chat's current ACP agent/model and the providers and models it can
    /// switch to.
    SwitchOptions(Box<SwitchOptionsInfo>),
    /// The chat switched (or scheduled a switch) to another agent and/or model.
    Switched {
        pane_id: String,
        agent: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// True when an agent switch was scheduled for the end of the running turn.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        scheduled: bool,
    },
}

/// One of the last 100 distinct suggestions, newest reply first. Shortcut
/// bodies stay in the shortcuts list so the answer fits one control frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionInfo {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    pub sent: bool,
}

/// The chat's current ACP agent/model and the providers and models it can
/// switch to (boxed in [`Reply::SwitchOptions`] to keep `Response` small).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchOptionsInfo {
    pub pane_id: String,
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    pub available_agents: Vec<SwitchAgentInfo>,
    pub models: Vec<ModelChoiceInfo>,
}

/// One built-in ACP agent/provider offered for switching.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchAgentInfo {
    pub name: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
    /// Cached model choices last reported for this agent on its host, if known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelChoiceInfo>,
}

/// One selectable model option of a chat agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoiceInfo {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub current: bool,
}

/// The most sessions a [`Reply::Resumable`] lists.
pub const MAX_RESUMABLE: usize = 50;
/// The most characters of a session's title a [`ResumableInfo`] carries.
pub const MAX_RESUMABLE_TITLE: usize = 200;

/// An earlier agent session a chat can continue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumableInfo {
    /// The agent's own session id, which `chat resume ID` takes.
    pub session_id: String,
    /// The agent, by name.
    pub agent: String,
    pub cwd: String,
    #[serde(default)]
    pub branch: Option<String>,
    /// At most [`MAX_RESUMABLE_TITLE`] characters.
    #[serde(default)]
    pub title: Option<String>,
    pub messages: i64,
    /// When it last changed, in milliseconds since the Unix epoch.
    #[serde(default)]
    pub updated_ms: Option<i64>,
    /// The pane of the chat that already runs it.
    #[serde(default)]
    pub open_in: Option<String>,
}

/// The most bytes a reply's shortcuts take encoded, escapes and all, well
/// within [`super::MAX_MESSAGE`].
pub const MAX_SHORTCUT_BYTES: usize = 160 * 1024;

/// One text shortcut.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutInfo {
    pub id: String,
    /// What a menu shows: its title, or the start of its text.
    pub label: String,
    /// Blank when the label is the start of the text.
    #[serde(default)]
    pub title: String,
    pub text: String,
    /// How many times the shortcut has been used; higher counts list first
    /// under `most_used` sort.
    #[serde(default)]
    pub uses: u64,
    /// Pinned shortcuts always stay at the top, whatever the sort order.
    #[serde(default)]
    pub pinned: bool,
}

/// `shortcuts` as a reply lists them: in order, until the next would take
/// them past [`MAX_SHORTCUT_BYTES`] as JSON, where a quote, backslash,
/// newline, or tab takes two bytes. Whether all of them fit.
pub fn bounded_shortcuts(
    shortcuts: impl IntoIterator<Item = ShortcutInfo>,
) -> (Vec<ShortcutInfo>, bool) {
    bounded_choices(shortcuts)
}

pub fn bounded_choices<T: Serialize>(choices: impl IntoIterator<Item = T>) -> (Vec<T>, bool) {
    let mut listed = Vec::new();
    let mut bytes = 0;
    for choice in choices {
        // One more for the comma between entries; one that cannot be
        // encoded is counted as too large to list.
        bytes = usize::saturating_add(
            bytes,
            serde_json::to_string(&choice).map_or(usize::MAX, |encoded| encoded.len() + 1),
        );
        if bytes > MAX_SHORTCUT_BYTES {
            return (listed, false);
        }
        listed.push(choice);
    }
    (listed, true)
}

#[cfg(test)]
mod tests;

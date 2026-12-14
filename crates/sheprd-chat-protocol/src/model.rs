//! The conversation a client draws, as the chat program projected it from ACP.
//!
//! Field order in these structs is not a wire contract: frames are JSON, read
//! by name, and every field a later version adds has a default.

use serde::{Deserialize, Serialize};

use crate::{Author, CommandId, Image};

mod activity;
mod pull_request;
mod question;
mod question_answers;
mod standing;
pub use activity::{
    Activity, ActivityKind, ActivityState, MAX_ACTIVITIES, MAX_ACTIVITY_TEXT, Running,
};
pub use pull_request::{MAX_PULL_REQUESTS, PullRequest, PullRequestAction};
pub use question::{MAX_ANSWER_TEXT, MAX_QUESTION_CHOICES, Question, QuestionOption};
pub use question_answers::{MAX_QUESTION_ANSWERS, MAX_QUESTION_TEXT, valid_question_answers};
pub use standing::Standing;

/// An entry's identity, assigned by the program in increasing order.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntryId(pub u64);

/// A permission request's identity, assigned by the program.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PermissionId(pub u64);

/// The service that owns a conversation when it runs independently of the pane.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatService {
    T3Code,
    #[serde(other)]
    Unknown,
}

/// Everything a client needs to draw the conversation.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    /// Sub-agents and background shells, running or ended, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activities: Vec<Activity>,
    /// The agent's display name, such as `Claude`.
    pub agent: String,
    /// Accepts guarded delivery from a phone's outbox.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prompt_delivery_v1: bool,
    /// Agent sign-in state when authentication is required or in progress (revision 9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<crate::AuthPrompt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inbox: Option<crate::inbox::State>,
    /// Permission requests are answered with their allow option as they
    /// come, without asking.
    #[serde(default)]
    pub auto_accept: bool,
    /// Prompts another agent wrote, oldest first (revision 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub briefs: Vec<crate::Brief>,
    /// Parent turn for the initial agent-authored brief.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<crate::brief::DelegatedTask>,
    /// How many attached clients watch, not counting the program's own view.
    #[serde(default)]
    pub clients: u32,
    /// Slash commands the agent offers.
    #[serde(default)]
    pub commands: Vec<SlashCommand>,
    /// The unsent text of the chat's composers; `None` from programs that
    /// keep no drafts, empty at first from those that do (revision 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<crate::Draft>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    /// The agents this chat may switch to while its agent is idle; `None`
    /// for a chat started without `--choose`. Programs before agents could
    /// change mid-conversation set it to `None` once a prompt reached the
    /// agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harnesses: Option<crate::Harnesses>,
    #[serde(default)]
    pub modes: Option<Modes>,
    /// Older chat programs omit the conversation service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ChatService>,
    /// The session's settings the agent lets a client change, such as the
    /// model and the thinking level.
    #[serde(default)]
    pub options: Vec<ConfigOption>,
    /// Permission requests still waiting for an answer, oldest first.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub plan: Vec<PlanEntry>,
    /// Pull requests the agent worked on in this chat, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pull_requests: Vec<PullRequest>,
    /// Agent-authored panels shown in the chat right sidebar (revision 10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rail_panels: Vec<crate::RailPanel>,
    /// Worktree-scoped panels shared across every chat in this worktree (revision 11).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktree_rail_panels: Vec<crate::WorktreeRailPanel>,
    /// Prompts waiting for the current turn to end, oldest first.
    #[serde(default)]
    pub queued: Vec<Queued>,
    /// A transcript viewer: prompts, permissions, and settings stay in the
    /// original agent terminal. The server refuses every command as well.
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub session: Option<SessionInfo>,
    #[serde(default)]
    pub status: Status,
    /// Older entries were dropped to keep the transcript bounded.
    #[serde(default)]
    pub truncated: bool,
    /// The thread this conversation is, and where each agent began; `None`
    /// for a chat that keeps no thread, and from programs before threads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<crate::thread::Thread>,
    /// The prompt turn running now.
    #[serde(default)]
    pub turn: Option<Turn>,
    #[serde(default)]
    pub usage: Option<Usage>,
}

impl Transcript {
    pub fn new(agent: impl Into<String>) -> Self {
        Self {
            agent: agent.into(),
            ..Self::default()
        }
    }

    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.position(id).map(|index| &self.entries[index])
    }

    /// The id of the current choice of the first select setting in
    /// `category`, such as the model or the thinking level.
    pub fn current_choice(&self, category: OptionCategory) -> Option<&str> {
        self.options
            .iter()
            .filter(|option| option.category == category)
            .find_map(|option| match &option.kind {
                OptionKind::Select { current, .. } => Some(current.as_str()),
                OptionKind::Toggle { .. } => None,
            })
    }

    pub fn last_entry_id(&self) -> Option<EntryId> {
        self.entries.last().map(|entry| entry.id)
    }

    /// The agent is waiting on the user to answer a permission request.
    pub fn is_blocked(&self) -> bool {
        !self.permissions.is_empty()
    }

    /// The first setting of `category`, such as the model.
    pub fn option(&self, category: OptionCategory) -> Option<&ConfigOption> {
        self.options
            .iter()
            .find(|option| option.category == category)
    }

    /// How many sub-agents and background shells still run.
    pub fn running(&self) -> Running {
        let mut running = Running::default();
        for activity in self
            .activities
            .iter()
            .filter(|activity| activity.is_running())
        {
            match activity.kind {
                ActivityKind::Subagent => running.subagents += 1,
                ActivityKind::Shell => running.shells += 1,
                ActivityKind::Monitor => running.monitors += 1,
                ActivityKind::Other => running.other += 1,
            }
        }
        running
    }

    /// How much work the agent started still runs while the agent is up to
    /// report it ending, as a list row's working mark counts it: none once
    /// the agent exited or failed, since its last count would never clear.
    /// It outlasts the turn, so a chat idle at its prompt can still run a
    /// background shell.
    pub fn still_running(&self) -> usize {
        match self.status {
            Status::Idle | Status::Working => self.running().total(),
            _ => 0,
        }
    }

    /// The activity a tool call started.
    pub fn activity(&self, call_id: &str) -> Option<&Activity> {
        self.activities
            .iter()
            .find(|activity| activity.call_id == call_id)
    }

    /// The pull request kept for the same repository and number as `pull`.
    pub fn pull_request(&self, pull: &PullRequest) -> Option<&PullRequest> {
        self.pull_requests.iter().find(|known| known.is(pull))
    }

    pub(crate) fn position(&self, id: EntryId) -> Option<usize> {
        self.entries
            .binary_search_by_key(&id, |entry| entry.id)
            .ok()
    }
}

/// Where the conversation is between turns.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Status {
    /// The agent is starting or its session is being created.
    #[default]
    Starting,
    /// Waiting for the user's next prompt.
    Idle,
    /// A prompt turn is running.
    Working,
    /// The session could not start or the agent stopped answering.
    Failed {
        message: String,
        /// Whether [`Command::Restart`](crate::Command::Restart) starts the
        /// agent again. A program that predates it leaves this out.
        #[serde(default, skip_serializing_if = "is_false")]
        restarts: bool,
    },
    /// The agent process ended.
    Exited {
        message: String,
        /// Whether a prompt starts the agent again, continuing its session.
        /// An earlier program never does, and leaves it out.
        #[serde(default, skip_serializing_if = "is_false")]
        restarts: bool,
    },
}

impl Status {
    pub fn accepts_prompts(&self) -> bool {
        matches!(
            self,
            Self::Idle | Self::Working | Self::Starting | Self::Exited { restarts: true, .. }
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: EntryId,
    pub kind: EntryKind,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum EntryKind {
    /// Something the user said; prompts sent from any client, or replayed history.
    User {
        text: String,
        /// How many lines at the end of `text` name the files the prompt
        /// carried, each starting with [`ATTACHED`]; the user typed the rest.
        #[serde(default, skip_serializing_if = "is_zero")]
        files: usize,
        /// What the chat program sent the agent ahead of `text` and leaves
        /// out of it: Sheprd's note, and on a live prompt the conversation
        /// a newly chosen agent is handed. Clients show it only when asked,
        /// to see what the agent was told; ones that predate it skip it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        /// Who wrote it, when the person allowed a guest's prompt rather
        /// than typing it (revision 6).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        guest: Option<crate::Guest>,
    },
    /// The agent's answer, streamed in chunks.
    Agent {
        text: String,
    },
    /// The agent's reasoning, streamed in chunks.
    Thought {
        text: String,
    },
    /// A picture the user or the agent put in the conversation.
    Image {
        author: Author,
        image: Image,
        /// What the picture shows, in at most [`crate::MAX_CAPTION`]
        /// characters: a title line, then any detail on the lines after it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
    },
    Tool(Tool),
    /// How a prompt turn ended: how long it took and what it used.
    Turn(TurnSummary),
    /// Another agent took over the conversation, and what it was handed.
    /// Clients before protocol revision 5 get a [`Self::Notice`] instead.
    Handoff(HandedOver),
    /// Something the program says about the session, or an imported system event.
    Notice {
        /// Historical questions and answers, never actionable permission requests.
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "question_answers::deserialize",
            serialize_with = "question_answers::serialize"
        )]
        answers: Vec<QuestionAnswer>,
        /// Optional source details, displayed only when the notice is expanded.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<String>,
        level: NoticeLevel,
        text: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    pub question: String,
    pub answer: String,
}

impl EntryKind {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::User { text, .. }
            | Self::Agent { text }
            | Self::Thought { text }
            | Self::Notice { text, .. } => Some(text),
            Self::Image { .. } | Self::Tool(_) | Self::Turn(_) | Self::Handoff(_) => None,
        }
    }

    pub(crate) fn text_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::User { text, .. }
            | Self::Agent { text }
            | Self::Thought { text }
            | Self::Notice { text, .. } => Some(text),
            Self::Image { .. } | Self::Tool(_) | Self::Turn(_) | Self::Handoff(_) => None,
        }
    }
}

/// An agent taking over the conversation: the divider clients draw where
/// it began.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HandedOver {
    /// The agent that held the conversation before, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<crate::Agent>,
    /// Entries handed over, in full or cut.
    pub kept: usize,
    /// Entries left out of the handoff for length.
    pub omitted: usize,
    /// It continued its own earlier session and was handed only what
    /// happened since it last took part.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resumed: bool,
    pub to: crate::Agent,
}

impl HandedOver {
    /// What a client before revision 5 shows instead, as a notice.
    pub fn notice_text(&self) -> String {
        let what = if self.resumed {
            "what happened since it last took part"
        } else {
            "the conversation so far"
        };
        let mut text = format!(
            "{} continues this conversation and gets {what} with your next prompt",
            self.to.display_name()
        );
        if self.omitted > 0 {
            text.push_str(&format!(
                ": {} entries, {} more left out for length.",
                self.kept, self.omitted
            ));
        } else {
            text.push('.');
        }
        text
    }

    /// The entry as a client before revision 5 reads it.
    pub fn as_notice(&self) -> EntryKind {
        EntryKind::Notice {
            answers: Vec::new(),
            details: None,
            level: NoticeLevel::Info,
            text: self.notice_text(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Info,
    Warning,
    Error,
}

/// A tool call, with everything its updates have said so far.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    /// The agent's identity for the call, unique within the session.
    pub call_id: String,
    #[serde(default)]
    pub content: Vec<ToolContent>,
    #[serde(default)]
    pub kind: ToolKind,
    /// Files the call touches.
    #[serde(default)]
    pub locations: Vec<String>,
    /// The sub-agent call this call is a step of, when a sub-agent made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// When the call was first seen unfinished (Unix time). Absent from
    /// older programs and from calls replayed already finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<u64>,
    #[serde(default)]
    pub status: ToolStatus,
    pub title: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    SwitchMode,
    /// A task delegated to a sub-agent, whose own steps name it as their
    /// parent.
    Subagent,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
    Failed,
}

/// The text an edit becomes when a side is too large to send whole: the
/// file changed, but by how much is not said. Clients that see it beside
/// other edits of the same call cannot total them.
pub const EDIT_OMITTED: &str = "Original edit context exceeds live preview limits.";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum ToolContent {
    Text {
        text: String,
    },
    /// A file change; `old` is absent for a new file.
    Diff {
        new: String,
        #[serde(default)]
        old: Option<String>,
        path: String,
    },
    /// A picture the tool returned, such as a screenshot or an image file read.
    Image {
        image: Image,
    },
    /// Output of a terminal the agent ran through the client; shown by id only.
    Terminal {
        id: String,
    },
}

/// A question the agent asked before running a tool call.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Permission {
    /// The tool call it is about, when the agent named one.
    #[serde(default)]
    pub call_id: Option<String>,
    pub id: PermissionId,
    pub options: Vec<PermissionOption>,
    /// The question in full, when the request is one the agent asked with
    /// choices; answered with [`Command::AnswerQuestion`](crate::Command::AnswerQuestion).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
    /// A guest's prompt waiting for the person, rather than a question
    /// from the agent; answered with its [`GUEST_ALLOW`](crate::GUEST_ALLOW)
    /// or [`GUEST_DENY`](crate::GUEST_DENY) option (revision 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guest: Option<Box<crate::GuestPrompt>>,
    pub title: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub id: String,
    #[serde(default)]
    pub kind: PermissionKind,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
    #[default]
    #[serde(other)]
    Other,
}

impl PermissionKind {
    pub fn allows(self) -> bool {
        matches!(self, Self::AllowOnce | Self::AllowAlways)
    }
}

impl Permission {
    /// The option auto-accepting picks: allowing this once, else always.
    /// None when the agent offers no way to allow it.
    pub fn allow_option(&self) -> Option<&PermissionOption> {
        [PermissionKind::AllowOnce, PermissionKind::AllowAlways]
            .into_iter()
            .find_map(|kind| self.options.iter().find(|option| option.kind == kind))
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanEntry {
    pub content: String,
    #[serde(default)]
    pub priority: PlanPriority,
    #[serde(default)]
    pub status: PlanStatus,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanPriority {
    High,
    Low,
    #[default]
    #[serde(other)]
    Medium,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    InProgress,
    Completed,
    #[default]
    #[serde(other)]
    Pending,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Modes {
    pub available: Vec<Mode>,
    pub current: String,
}

impl Modes {
    pub fn current(&self) -> Option<&Mode> {
        self.available.iter().find(|mode| mode.id == self.current)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Mode {
    #[serde(default)]
    pub description: Option<String>,
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Queued {
    /// Present on editable rows only. Rotated by the session on every edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edit_token: Option<CommandId>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    /// Who wrote it, for a guest's prompt the person allowed (revision 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guest: Option<crate::Guest>,
    /// Kept when the turn was stopped: it waits until sent now or
    /// withdrawn, and no later turn's end sends it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub held: bool,
    pub id: CommandId,
    /// Already sent into the running turn, waiting for the agent to take it
    /// at its next step; it can no longer be withdrawn.
    #[serde(default, skip_serializing_if = "is_false")]
    pub steered: bool,
    pub text: String,
}

/// Starts each line the transcript adds after a prompt's text, one per file
/// the prompt carried.
pub const ATTACHED: &str = "\u{1f4ce} ";

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// The most files one prompt carries.
pub const MAX_ATTACHMENTS: usize = 10;

/// A file sent with a prompt, by its absolute path on the machine the
/// program runs on; the program reads it when the prompt goes out.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub path: String,
}

impl Attachment {
    /// The file's name, for chips and transcript lines.
    pub fn name(&self) -> &str {
        self.path
            .rsplit(['/', '\\'])
            .find(|part| !part.is_empty())
            .unwrap_or(&self.path)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    /// Saved thread IDs to live transcript IDs for entries replayed at startup.
    /// Entries created in this session keep their own IDs.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub restored_entries: std::collections::BTreeMap<EntryId, EntryId>,
    /// The agent accepts a queued message inside its running turn.
    #[serde(default, skip_serializing_if = "is_false")]
    pub can_steer: bool,
    /// The notice that closes the conversation a continued session brought
    /// with it, such as a terminal agent's moved into this chat: entries up
    /// to it came before this chat, and a client may fold them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continued: Option<EntryId>,
    #[serde(default)]
    pub cwd: Option<String>,
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SlashCommand {
    #[serde(default)]
    pub description: String,
    /// What the command expects after its name, when it takes input.
    #[serde(default)]
    pub hint: Option<String>,
    pub name: String,
}

/// Context window use, in tokens, and what the session has cost so far.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub cost: Option<Cost>,
    pub size: u64,
    pub used: u64,
}

impl Usage {
    /// How full the context window is, from 0 to 100.
    pub fn percent(&self) -> u8 {
        if self.size == 0 {
            return 0;
        }
        let percent = self.used.saturating_mul(100) / self.size;
        u8::try_from(percent.min(100)).unwrap_or(100)
    }
}

/// An amount of money, in millionths of `currency`, so it compares exactly.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Cost {
    pub currency: String,
    pub micros: u64,
}

/// A prompt turn that is running, since `started_ms` (Unix time).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub started_ms: u64,
}

/// How one prompt turn ended.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TurnSummary {
    pub duration_ms: u64,
    /// When the turn ended (Unix time); absent from older programs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    pub end: TurnEnd,
    /// The provider's cumulative unified diff for this turn, when available.
    /// An empty patch means no net changes. Absent on older computers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<String>,
    /// Tokens the turn used, when the agent reports them.
    #[serde(default)]
    pub tokens: Option<Tokens>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnEnd {
    Done,
    Cancelled,
    /// The agent reached its output or turn limit.
    Limit,
    Refused,
    Failed,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Tokens {
    #[serde(default)]
    pub cached: u64,
    pub input: u64,
    pub output: u64,
    #[serde(default)]
    pub thought: u64,
    pub total: u64,
}

/// A setting of the session the agent lets clients change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConfigOption {
    #[serde(default)]
    pub category: OptionCategory,
    #[serde(default)]
    pub description: Option<String>,
    pub id: String,
    pub kind: OptionKind,
    pub name: String,
}

impl ConfigOption {
    /// The name of the current value, for a button to show.
    pub fn current_name(&self) -> String {
        match &self.kind {
            OptionKind::Select { choices, current } => choices
                .iter()
                .find(|choice| &choice.id == current)
                .map_or_else(|| current.clone(), |choice| choice.name.clone()),
            OptionKind::Toggle { current } => if *current { "On" } else { "Off" }.to_owned(),
        }
    }

    /// Whether `value` is one this setting takes.
    pub fn accepts(&self, value: &OptionValue) -> bool {
        match (&self.kind, value) {
            (OptionKind::Select { choices, .. }, OptionValue::Choice { id }) => {
                choices.iter().any(|choice| &choice.id == id)
            }
            (OptionKind::Toggle { .. }, OptionValue::Toggle { .. }) => true,
            _ => false,
        }
    }

    /// Finds a choice in a select option matching `query`: exact id first,
    /// then case-insensitive id, then case-insensitive display name.
    pub fn find_choice(&self, query: &str) -> Option<&Choice> {
        let query = query.trim();
        if query.is_empty() {
            return None;
        }
        let OptionKind::Select { choices, .. } = &self.kind else {
            return None;
        };
        choices
            .iter()
            .find(|choice| choice.id == query)
            .or_else(|| {
                choices
                    .iter()
                    .find(|choice| choice.id.eq_ignore_ascii_case(query))
            })
            .or_else(|| {
                choices
                    .iter()
                    .find(|choice| choice.name.eq_ignore_ascii_case(query))
            })
    }
}

/// What a setting is about, so clients can place it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionCategory {
    /// How the agent asks for permission.
    Mode,
    Model,
    /// A further setting of the model, such as a speed or a variant.
    ModelConfig,
    /// How long the model thinks.
    ThoughtLevel,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum OptionKind {
    Select {
        choices: Vec<Choice>,
        current: String,
    },
    Toggle {
        current: bool,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    #[serde(default)]
    pub description: Option<String>,
    /// The heading of the group the choice is listed under.
    #[serde(default)]
    pub group: Option<String>,
    pub id: String,
    pub name: String,
}

/// A new value for a setting.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum OptionValue {
    Choice { id: String },
    Toggle { value: bool },
}

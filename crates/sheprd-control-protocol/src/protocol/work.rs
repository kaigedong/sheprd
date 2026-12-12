//! Worktree notes, and the work flows that end in a dialog of the app's own:
//! restoring a checkpoint, running a worktree script, teleporting, and
//! fanning a prompt out. A command opens the flow already pointed at the
//! caller's checkout; the user still confirms it in the app.
use serde::{Deserialize, Serialize};

pub mod closed;
pub mod progress;
pub mod remote;

pub use closed::{ClosedFilter, ClosedForget, ClosedSpaceInfo, ClosedSpacePr};
pub use progress::{Progress, ProgressInfo, ProgressState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkOp {
    /// List the app-kept worktrees on the caller's host.
    KeptList {},
    ProjectGroups {},
    /// Open the new-worktree dialog, where the user confirms creation; with
    /// `yes`, create the worktree at once instead, without the dialog.
    KeptCreate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backend: Option<sheprd_backend::WorktreeBackend>,
        /// What to start from. The dialog preselects a local branch or
        /// `HEAD`; with `yes`, a remote branch, tag, or commit works too.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<String>,
        /// An absolute folder of the repository to branch, on the caller's
        /// host; absent, the caller's own workspace's repository.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        /// Create without the dialog, answering once the worktree's
        /// workspace is kept. Absent from older clients, which open it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        yes: bool,
    },
    /// Open the existing-checkout picker for the caller's repository.
    KeptOpen {},
    /// Open the caller's checkout deletion dialog.
    KeptDelete {},
    /// The closed spaces the window's hosts keep, filtered by `filter`.
    ClosedList {
        #[serde(default, skip_serializing_if = "ClosedFilter::is_empty")]
        filter: ClosedFilter,
    },
    /// Forget closed spaces, so their rows leave the sidebar. Deletes no
    /// folder; answers with those forgotten.
    ClosedForget(ClosedForget),
    /// Create a new space (workspace) on the caller's or selected host,
    /// picking the backend the user used last or most when none is named.
    SpaceCreate {
        /// Folder the space starts in; absent, the caller's or frontmost
        /// workspace folder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        /// Optional display name for the space; absent, derived from its
        /// folder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Explicit backend (`herdr`, `herdr-core`, or `tmux`); absent, pick
        /// the backend the user used last or most.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        backend: Option<sheprd_backend::TerminalBackend>,
        /// Switch the window to the new space; default false (background).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        focus: bool,
    },
    /// Every space (workspace) the app keeps on the caller's host, Git or
    /// not: the IDs `SpaceClose` takes.
    SpaceList {},
    /// Close spaces (workspaces) the app keeps on the caller's host, as
    /// each one's menu Close does: their tabs close and their terminals
    /// end. Never the caller's own; one with an agent working or waiting
    /// on the person only with `force`.
    SpaceClose {
        ids: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        force: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry_run: bool,
    },
    /// Every worktree note, most recently edited first.
    Notes,
    /// The note on the caller's checkout.
    Note,
    /// Replace the caller's checkout's note; empty text clears it.
    SetNote {
        text: String,
    },
    /// Whether the caller's workspace is muted.
    MuteStatus,
    /// Mute or unmute the caller's workspace.
    Mute {
        muted: bool,
    },
    /// The progress shown on the caller's space.
    ProgressStatus,
    /// Show progress on the caller's space; `None` clears it.
    SetProgress {
        progress: Option<Progress>,
    },
    /// Open the checkpoints of the caller's checkout, with `id` chosen to
    /// restore once the user confirms.
    Restore {
        #[serde(default)]
        id: Option<String>,
    },
    /// Run one of the caller's repository's worktree scripts in a new tab.
    /// An untrusted script still asks the user first.
    Script {
        kind: Script,
    },
    /// Open the teleport dialog for the caller's worktree, reviewing `host`.
    Teleport {
        host: String,
    },
    /// Open the fan-out dialog with this prompt and these agents.
    FanOut(FanOutRequest),
    /// Read-only listing of tabs strictly in the caller's workspace and host.
    Tabs {},
    /// Close only Herdr 2 terminal tabs in the caller's workspace and host
    /// proven definitively finished by authoritative lifecycle state.
    CloseFinishedTabs {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ids: Option<Vec<u64>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry_run: bool,
    },
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Script {
    Setup,
    Run,
    Archive,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FanOutRequest {
    pub prompt: String,
    /// Agent kinds by name (`claude`, `codex`, ...), each with how many.
    pub agents: Vec<(String, u8)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteInfo {
    pub host: String,
    pub repository: String,
    pub branch: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectGroupInfo {
    pub id: String,
    pub name: String,
    pub folded: bool,
}

/// The caller's workspace's mute.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MuteInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    pub host: String,
    pub workspace: String,
    /// The workspace itself is muted.
    pub muted: bool,
    /// Its whole host is muted, which silences it either way.
    pub host_muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    ProjectGroups {
        groups: Vec<ProjectGroupInfo>,
    },
    Worktrees {
        worktrees: Vec<WorktreeInfo>,
    },
    /// The most recent notes that fit one answer; `omitted` older ones did not.
    Notes {
        notes: Vec<NoteInfo>,
        #[serde(default)]
        omitted: usize,
    },
    Note {
        note: Option<NoteInfo>,
    },
    Mute {
        mute: MuteInfo,
    },
    Progress {
        progress: ProgressInfo,
    },
    /// Closed spaces listed, or those forgotten (or that would be, on a
    /// dry run).
    ClosedSpaces {
        spaces: Vec<ClosedSpaceInfo>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        forgotten: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry_run: bool,
        /// Selected spaces left out so the answer fits one message; a
        /// forget forgot them too.
        #[serde(default, skip_serializing_if = "is_zero")]
        omitted: usize,
    },
    /// A newly created space (`sheprd space create`).
    Space {
        space: Box<SpaceInfo>,
    },
    /// The spaces the app keeps on the caller's host (`sheprd space list`).
    KeptSpaces {
        spaces: Vec<KeptSpaceInfo>,
        /// Spaces left out so the answer fits one message.
        #[serde(default, skip_serializing_if = "is_zero")]
        omitted: usize,
    },
    /// What `sheprd space close` did to each space named, in order.
    SpacesClosed {
        spaces: Vec<SpaceCloseInfo>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry_run: bool,
    },
}

/// One space the app keeps on the caller's host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptSpaceInfo {
    pub workspace: String,
    pub label: String,
    /// Where its new terminals start.
    pub path: String,
    /// The caller's own space, which `space close` never closes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own: bool,
}

/// The most spaces one `space close` names.
pub const MAX_CLOSE_SPACES: usize = 128;

/// One space named by `sheprd space close`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceCloseInfo {
    pub workspace: String,
    /// Its label, when the app keeps it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub outcome: SpaceCloseOutcome,
    /// The terminals whose agents kept it open: working or blocked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub busy: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceCloseOutcome {
    Closed,
    /// A dry run would close it.
    WouldClose,
    /// The app keeps no space by that ID on the caller's host.
    NotFound,
    /// The caller's own space, which `space close` never closes.
    Caller,
    /// An agent in it works or waits on the person; `--force` closes it.
    Busy,
}

impl SpaceCloseOutcome {
    pub fn name(self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::WouldClose => "would close",
            Self::NotFound => "not found",
            Self::Caller => "caller's own",
            Self::Busy => "busy",
        }
    }

    /// Whether the space was, or on a dry run would be, closed.
    pub fn closes(self) -> bool {
        matches!(self, Self::Closed | Self::WouldClose)
    }
}

/// A space created by `sheprd space create`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceInfo {
    pub host: String,
    pub workspace: String,
    pub backend: sheprd_backend::TerminalBackend,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeInfo {
    pub host: String,
    pub workspace: String,
    pub path: String,
    pub branch: Option<String>,
    pub linked: bool,
    /// On a main checkout another workspace already works in: `checkout`,
    /// or `contended` while agents work in both at once. Absent otherwise,
    /// and from older apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_checkout: Option<String>,
}

/// How long a creation without the dialog may take before the app answers
/// that it timed out: Git may pull an existing checkout of the branch.
pub const CREATE_WAIT_SECONDS: u64 = 120;
/// A chat also waits for trusted setup, the agent and the first prompt's
/// acknowledgement. Reserve the full control request window for it.
pub const CHAT_CREATE_WAIT_SECONDS: u64 = super::MAX_WAIT_SECONDS;
/// How long `space create` may take to check a local folder or wait for a
/// Herdr 1 daemon reply.
pub const SPACE_CREATE_WAIT_SECONDS: u64 = 30;

impl WorkOp {
    /// How long the caller waits for the app's answer beyond the usual.
    pub fn wait_seconds(&self) -> u64 {
        match self {
            Self::KeptCreate {
                yes: true,
                agent: Some(_),
                ..
            } => CHAT_CREATE_WAIT_SECONDS,
            Self::KeptCreate { yes: true, .. } => CREATE_WAIT_SECONDS,
            Self::ClosedList { .. } | Self::ClosedForget(_) => closed::CHECK_WAIT_SECONDS,
            Self::SpaceCreate { .. } => SPACE_CREATE_WAIT_SECONDS,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests;

//! What the native app reads: the same layout, chat summaries, and pull
//! requests the web app's lists draw, as typed JSON instead of markup.
//! Chat types are `sheprd_chat_protocol`'s own; nothing here mirrors them.

use crate::web::labels::{self, Snapshot};
use crate::{
    ansi::{self, Color, Style},
    control::{
        favorites::Favorites,
        github::valid_login,
        pull_requests::{PullRequests, Tone, WorkspacePullRequest},
        recent_workspace::RecentWorkspace,
        tags::ComputerTags,
    },
    hub::{self, ChatRow, Layout, Summary},
    load::Load,
    native::github::{LentHost, checkouts::Checkout, hosts::Recognized},
};
use serde::{Deserialize, Serialize};
use sheprd_backend::TerminalBackend;
use sheprd_chat_protocol::{Cursor, Permission, Status, Transcript};
use sheprd_client::protocol::{AgentStatus, ClientShellWorktree};
use std::collections::{BTreeSet, HashMap};

/// What this daemon offers phones. Raised when the phone starts to rely on
/// something new; `Home.requiredAPI` in `SheprdRemoteCore` is what the
/// phone asks for. 1: chats take a `start`, and `/api/v2/update` exists.
pub(crate) const API_LEVEL: u32 = 1;

/// Every workspace of this computer, with its chats and terminal tabs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Home {
    /// What this daemon can do for a phone ([`API_LEVEL`]); older servers
    /// leave it out, which the phone reads as too old.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) api: Option<u32>,
    pub(crate) computer: String,
    pub(crate) fingerprint: String,
    /// Host-local standalone GitHub reads were explicitly enabled. Not a
    /// promise of network reachability or repository authorization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) github: Option<bool>,
    /// The GitHub accounts this computer would lend the device asking
    /// (`GET /api/v2/github/token`), one per host; none while its switch is
    /// off, and from older servers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) github_hosts: Vec<LentHost>,
    /// Whether the Herdr daemon is reachable now.
    pub(crate) connected: bool,
    /// Agents that need an answer or have a reply no one read: the app's badge.
    pub(crate) waiting: usize,
    /// This computer's CPU and memory; absent until first read, and from
    /// older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) load: Option<Load>,
    /// Agents working now, counted one by one; older servers leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) working: Option<usize>,
    /// The release serving, for a person to read; older servers leave it
    /// out. Compatibility goes by `api`, as releases come more often.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<String>,
    pub(crate) workspaces: Vec<Workspace>,
    /// The commits waiting for this device's signature, by id, which it then
    /// reads (`GET /api/v2/signing/requests`); none from older servers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) signatures: Vec<String>,
    /// The tags this computer carries; older servers leave them out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) tags: Option<ComputerTags>,
    /// When this computer's text shortcuts were last edited; a phone reads
    /// them (`/api/v2/shortcuts`) when it changes, so a home stays small.
    /// Older servers leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shortcuts_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) recap_seen: Option<u64>,
    /// What the last workspace a phone made here was made with, which the
    /// New Workspace form opens with; absent until one is made, and from
    /// older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) recent_workspace: Option<RecentWorkspace>,
    /// Active virtual machine sessions on or borrowed by this computer, and
    /// which chats are using them; older servers leave it out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) machines: Vec<super::machines::Machine>,
    /// Active remote host displays and ADB-connected Android devices; older servers leave it out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) displays: Vec<super::displays::Display>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) simulators: Vec<crate::control::device_live::Session>,
    /// Secrets that commands run in chats here ask for, which no transcript
    /// shows; a phone then reads them (`GET /api/v2/vault/requests`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) secrets: Vec<super::secrets::Secret>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Workspace {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) labels: Vec<String>,
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) branch: Option<String>,
    pub(crate) cwd: String,
    /// The repository checkout it is, as Herdr reports it: a phone lists a
    /// repository's linked worktrees under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) worktree: Option<ClientShellWorktree>,
    /// The Herdr 1 session it is in, which a phone groups a computer's
    /// workspaces by; older servers leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pull_request: Option<PullRequest>,
    /// Commits on its branch that no pull request carries yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) unopened_commits: Option<u64>,
    /// Its checkout has uncommitted changes, untracked files included;
    /// false from older apps and servers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) uncommitted: bool,
    /// The GitHub repository its checkout is on, for a phone to read
    /// GitHub itself; absent when its remote is not on a GitHub host, until
    /// first read, and from older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) github: Option<WorkspaceGitHub>,
    pub(crate) chats: Vec<Chat>,
    pub(crate) terminals: Vec<Terminal>,
    /// The desktop's browser tabs here; older servers leave them out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) browsers: Vec<super::browsers::Browser>,
}

/// The GitHub repository a checkout is on: its `upstream` remote's when
/// that is on a GitHub host, as a fork's pull requests live there, else its
/// `origin`'s.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct WorkspaceGitHub {
    pub(crate) host: String,
    pub(crate) owner: String,
    pub(crate) repo: String,
    /// Absent on a detached HEAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) branch: Option<String>,
    /// The commit checked out; absent before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) head: Option<String>,
    /// The owner of the repository the branch is pushed to, such as a
    /// fork's, so a phone can match a pull request's head; absent when it
    /// is `owner` or unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) head_owner: Option<String>,
}

impl WorkspaceGitHub {
    /// What `checkout` is on, when a remote is on a host `recognized`
    /// counts as GitHub's.
    pub(crate) fn of(checkout: &Checkout, recognized: &Recognized) -> Option<Self> {
        let repository = [&checkout.upstream, &checkout.origin]
            .into_iter()
            .flatten()
            .find(|repository| recognized.is_github(&repository.host))?;
        let head_owner = checkout
            .pushed()
            .filter(|pushed| pushed.host == repository.host)
            .map(|pushed| pushed.owner.as_str())
            .filter(|owner| valid_login(owner) && !owner.eq_ignore_ascii_case(&repository.owner))
            .map(str::to_owned);
        Some(Self {
            host: repository.host.clone(),
            owner: repository.owner.clone(),
            repo: repository.repo.clone(),
            branch: checkout.branch.clone(),
            head: checkout.head.clone(),
            head_owner,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct PullRequest {
    pub(crate) number: u64,
    pub(crate) url: String,
    pub(crate) tone: Tone,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Chat {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) label_target: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) labels: Vec<String>,
    pub(crate) pane: String,
    pub(crate) tab: String,
    pub(crate) title: String,
    pub(crate) agent: Option<String>,
    pub(crate) status: AgentStatus,
    /// Starred on some device (`control::favorites`); lists show it first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) favorite: bool,
    /// It replied since anyone last read it (`control::read`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) unread: bool,
    /// The terminal backend its pane runs on; older servers leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) backend: Option<TerminalBackend>,
    /// Absent until the daemon's connection to the chat is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) summary: Option<ChatSummary>,
}

/// What a list row shows of a chat's transcript.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ChatSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) epoch: Option<uuid::Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) thread_id: Option<sheprd_chat_protocol::thread::ThreadId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) inbox: Option<sheprd_chat_protocol::inbox::State>,
    pub(crate) connected: bool,
    pub(crate) status: Status,
    /// Where the chat stands: `starting`, `idle`, `working`, `asking`,
    /// `sign_in`, `failed`, or `exited`; absent from older computers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) standing: Option<sheprd_chat_protocol::Standing>,
    /// The oldest permission request waiting.
    pub(crate) question: Option<Permission>,
    pub(crate) questions: usize,
    pub(crate) last_text: Option<String>,
    /// The start of the first prompt, for a chat its agent has not titled;
    /// absent before one is sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) first_prompt: Option<String>,
    /// What the chat's agent said of where it stands, when the person asked
    /// (`POST /api/v2/chat/{pane}/summarize`); absent until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) row_summary: Option<hub::RowSummary>,
    pub(crate) turn_started_ms: Option<u64>,
    /// When the latest turn ended; absent from older chat programs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_turn_ended_ms: Option<u64>,
    pub(crate) usage_percent: Option<u8>,
    /// Work its agent started that still runs after its turn, such as a
    /// background shell, so its row keeps working; absent when none runs,
    /// and from older computers.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) running: usize,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Terminal {
    pub(crate) tab: String,
    pub(crate) label: String,
    pub(crate) cwd: Option<String>,
    pub(crate) zoomed: bool,
    /// What its menu may do besides closing: a Herdr desktop space's tab
    /// keeps its layout and names in that app. Older servers send none and
    /// allow every one.
    #[serde(default = "TabAction::all")]
    pub(crate) actions: Vec<TabAction>,
    pub(crate) panes: Vec<Pane>,
    /// The agent Herdr detects in the tab, the most pressing first.
    pub(crate) agent: Option<TerminalAgent>,
    /// What the tab's menu offers to move into a chat
    /// (`POST /api/v2/term/{pane}/convert`); absent when nothing can, and
    /// from older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) convert: Option<ConvertOffer>,
}

/// What a terminal tab's menu may do with it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TabAction {
    // keep-sorted start
    Rename,
    Split,
    Zoom,
    // keep-sorted end
}

impl TabAction {
    pub(crate) fn all() -> Vec<Self> {
        vec![Self::Rename, Self::Split, Self::Zoom]
    }

    /// What a phone may do with the tab `tab`.
    fn of(tab: &str) -> Vec<Self> {
        if hub::arrangeable(tab) {
            Self::all()
        } else {
            Vec::new()
        }
    }
}

/// A terminal agent a phone may move into a chat: its pane, and the agent
/// it is, which the request names back so a replaced agent is refused.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ConvertOffer {
    /// Herdr's name for the agent, such as `claude`.
    pub(crate) agent: String,
    pub(crate) pane: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pane {
    pub(crate) pane: String,
    pub(crate) label: Option<String>,
    pub(crate) cwd: Option<String>,
    pub(crate) focused: bool,
    /// What runs in front of its shell; absent when the computer's Herdr
    /// does not say, and from older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) job: Option<hub::Job>,
    /// Whether this pane runs an agent whose conversation opens as a
    /// read-only chat (`view: chat` on this pane); absent from older servers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) transcript: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct TerminalAgent {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) label_target: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) labels: Vec<String>,
    pub(crate) name: Option<String>,
    pub(crate) status: AgentStatus,
    /// Its pane was starred on some device (`control::favorites`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) favorite: bool,
    /// It finished since anyone last looked at it (`control::read`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) unread: bool,
    /// The pane it runs in; absent from older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pane: Option<String>,
    /// What it works on, from its terminal title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<String>,
    /// When the daemon saw it last change state; unknown until it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) changed_ms: Option<u64>,
    /// What it last said, read off its screen: its latest paragraph, one
    /// item to a line, bounded. Absent until read, and from older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) preview: Option<String>,
    /// Whether its conversation opens as a read-only chat (`view: chat`
    /// on its pane) beside the terminal; absent from older servers.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) transcript: bool,
}

/// A chat's whole transcript and the stream position it includes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ChatSnapshot {
    pub(crate) pane: String,
    /// Absent until the daemon has heard from the chat once.
    pub(crate) cursor: Option<Cursor>,
    pub(crate) connected: bool,
    pub(crate) transcript: Transcript,
}

/// One run of equally styled terminal text. Only the attributes that are
/// set are written.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Run {
    pub(crate) text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) bg: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) dim: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) underline: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) inverse: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) strike: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) hidden: bool,
}

/// Whether a flag is off, so it is left out; serde passes a reference.
fn is_false(value: &bool) -> bool {
    !*value
}

/// The 16 palette colors by name, normal then bright.
const COLOR_NAMES: [&str; 8] = [
    "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
];

fn color(color: Color) -> Option<String> {
    match color {
        Color::Default => None,
        Color::Named(index) => {
            let name = COLOR_NAMES[usize::from(index % 8)];
            Some(if index >= 8 {
                format!("bright_{name}")
            } else {
                name.to_owned()
            })
        }
        Color::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
    }
}

impl Run {
    fn new(style: &Style, text: String) -> Self {
        Self {
            text,
            fg: color(style.fg),
            bg: color(style.bg),
            bold: style.bold,
            dim: style.dim,
            italic: style.italic,
            underline: style.underline,
            inverse: style.reverse,
            strike: style.strike,
            hidden: style.hidden,
        }
    }
}

/// A screen read from Herdr as lines of runs, and its widest line.
pub(crate) fn screen(text: &str) -> (usize, Vec<Vec<Run>>) {
    let ansi::Screen { lines, columns } = ansi::parse(text);
    let rows = lines
        .into_iter()
        .map(|line| {
            line.into_iter()
                .map(|(style, text)| Run::new(&style, text))
                .collect()
        })
        .collect();
    (columns, rows)
}

/// The pull request Sheprd found for `workspace` in the same boot.
pub(super) fn pull_request<'a>(
    pull_requests: &'a PullRequests,
    boot: &str,
    workspace: &hub::Workspace,
) -> Option<&'a WorkspacePullRequest> {
    (pull_requests.boot_id == boot).then_some(())?;
    pull_requests
        .entries
        .iter()
        .find(|entry| workspace.matches_pull(entry))
}

/// The commits Sheprd found waiting for a pull request on `workspace` in the
/// same boot.
fn unopened_commits(
    pull_requests: &PullRequests,
    boot: &str,
    workspace: &hub::Workspace,
) -> Option<u64> {
    (pull_requests.boot_id == boot).then_some(())?;
    pull_requests
        .unopened
        .iter()
        .find(|entry| {
            entry.workspace_id == workspace.id
                && entry.cwd == workspace.cwd
                && Some(entry.branch.as_str()) == workspace.branch.as_deref()
        })
        .map(|entry| entry.commits)
}

/// Whether Sheprd found uncommitted changes in `workspace`'s checkout in
/// the same boot.
fn uncommitted(pull_requests: &PullRequests, boot: &str, workspace: &hub::Workspace) -> bool {
    pull_requests.boot_id == boot
        && pull_requests.uncommitted.iter().any(|entry| {
            entry.workspace_id == workspace.id
                && entry.cwd == workspace.cwd
                && Some(entry.branch.as_str()) == workspace.branch.as_deref()
        })
}

impl From<Summary> for ChatSummary {
    fn from(summary: Summary) -> Self {
        Self {
            connected: summary.connected,
            epoch: summary.epoch,
            thread_id: summary.thread_id,
            inbox: summary.inbox,
            standing: Some(summary.standing),
            status: summary.status,
            question: summary.question,
            questions: summary.questions,
            last_text: summary.last_text,
            first_prompt: summary.first_prompt,
            row_summary: summary.row_summary,
            turn_started_ms: summary.turn_started_ms,
            last_turn_ended_ms: summary.last_turn_ended_ms,
            usage_percent: summary.usage_percent,
            running: summary.running,
        }
    }
}

fn chat(
    row: &ChatRow,
    summaries: &mut HashMap<String, Summary>,
    favorites: &Favorites,
    labels: &Snapshot,
    unread: &BTreeSet<String>,
) -> Chat {
    let summary = summaries.remove(&row.pane);
    // Herdr may know an ACP chat only as `acp`, without the display name
    // `herdr-acp` reported; the chat's own transcript names its agent.
    let agent = summary
        .as_ref()
        .map(|summary| summary.agent.trim())
        .filter(|agent| !agent.is_empty())
        .map(str::to_owned)
        .or_else(|| row.agent.clone());
    // A chat no one named shows its first prompt over the tab's label.
    let title = summary
        .as_ref()
        .and_then(|summary| summary.first_prompt.clone())
        .filter(|_| !row.named)
        .unwrap_or_else(|| row.title.clone());
    let key = labels::chat_key(row.endpoint.as_str());
    Chat {
        label_target: labels::target_id(&key),
        labels: labels.get(&key).cloned().unwrap_or_default(),
        pane: row.pane.clone(),
        tab: row.tab.clone(),
        title,
        agent,
        status: row.status,
        favorite: favorites.contains(&row.pane),
        unread: unread.contains(&row.pane),
        backend: Some(hub::pane_backend(&row.pane)),
        summary: summary.map(ChatSummary::from),
    }
}

fn terminal(
    terminal: &hub::Terminal,
    favorites: &Favorites,
    labels: &Snapshot,
    unread: &BTreeSet<String>,
) -> Terminal {
    Terminal {
        tab: terminal.tab.clone(),
        label: terminal.label.clone(),
        cwd: terminal.cwd.clone(),
        zoomed: terminal.zoomed,
        actions: TabAction::of(&terminal.tab),
        panes: terminal
            .panes
            .iter()
            .map(|pane| Pane {
                pane: pane.pane.clone(),
                label: pane.label.clone(),
                cwd: pane.cwd.clone(),
                focused: pane.focused,
                job: pane.job.clone(),
                transcript: terminal
                    .agents
                    .iter()
                    .chain(terminal.agent.iter())
                    .any(|agent| {
                        agent.pane == pane.pane
                            && hub::observable(&agent.pane, agent.name.as_deref())
                    }),
            })
            .collect(),
        agent: terminal.agent.as_ref().map(|agent| {
            let key = labels::terminal_key(agent);
            TerminalAgent {
                label_target: labels::target_id(&key),
                labels: labels.get(&key).cloned().unwrap_or_default(),
                name: agent.name.clone(),
                status: agent.status,
                favorite: favorites.contains(&agent.pane),
                unread: unread.contains(&agent.pane),
                pane: Some(agent.pane.clone()),
                title: agent.title.clone(),
                changed_ms: agent.changed_ms,
                preview: None,
                transcript: hub::observable(&agent.pane, agent.name.as_deref()),
            }
        }),
        convert: terminal.convert.as_ref().map(|(pane, agent)| ConvertOffer {
            agent: agent.name().to_owned(),
            pane: pane.clone(),
        }),
    }
}

/// Where a home is drawn from; `summaries` holds the chats whose
/// connection is up, by pane.
pub(crate) struct Sources<'a> {
    /// What each folder's checkout is on, as last read.
    pub(crate) checkouts: &'a HashMap<String, Checkout>,
    pub(crate) computer: &'a str,
    pub(crate) favorites: &'a Favorites,
    pub(crate) fingerprint: &'a str,
    pub(crate) labels: &'a Snapshot,
    pub(crate) layout: &'a Layout,
    pub(crate) load: Option<Load>,
    pub(crate) summaries: HashMap<String, Summary>,
    pub(crate) pull_requests: &'a PullRequests,
    /// The hosts this computer counts as GitHub's.
    pub(crate) recognized: &'a Recognized,
    pub(crate) shortcuts_ms: u64,
    pub(crate) tags: ComputerTags,
    /// The panes with a reply no one read, from [`crate::web::State::seen`].
    pub(crate) unread: &'a BTreeSet<String>,
    pub(crate) version: &'a str,
    /// The panes wanting the user, from [`crate::web::State::attention`].
    pub(crate) waiting: usize,
}

impl Home {
    /// Gives each terminal tab's agent its preview from `previews`, by the
    /// pane it runs in.
    pub(crate) fn preview_terminals(&mut self, previews: &HashMap<String, String>) {
        let agents = self
            .workspaces
            .iter_mut()
            .flat_map(|workspace| &mut workspace.terminals)
            .filter_map(|terminal| terminal.agent.as_mut());
        for agent in agents {
            agent.preview = agent
                .pane
                .as_ref()
                .and_then(|pane| previews.get(pane))
                .cloned();
        }
    }

    pub(crate) fn project(sources: Sources<'_>) -> Self {
        let Sources {
            checkouts,
            computer,
            favorites,
            fingerprint,
            labels,
            layout,
            load,
            mut summaries,
            pull_requests,
            recognized,
            shortcuts_ms,
            tags,
            unread,
            version,
            waiting,
        } = sources;
        let workspaces = layout
            .workspaces
            .iter()
            .map(|workspace| Workspace {
                labels: labels::worktree_key(workspace)
                    .and_then(|key| labels.get(&key))
                    .cloned()
                    .unwrap_or_default(),
                id: workspace.id.clone(),
                label: workspace.label.clone(),
                branch: workspace.branch.clone(),
                cwd: workspace.cwd.clone(),
                worktree: workspace.worktree.clone(),
                session: workspace.session.clone(),
                pull_request: pull_request(pull_requests, &layout.boot, workspace).map(|pr| {
                    PullRequest {
                        number: pr.number,
                        url: pr.url.clone(),
                        tone: pr.tone,
                    }
                }),
                unopened_commits: unopened_commits(pull_requests, &layout.boot, workspace),
                uncommitted: uncommitted(pull_requests, &layout.boot, workspace),
                github: (!hub::in_wsl(&workspace.id))
                    .then(|| checkouts.get(&workspace.cwd))
                    .flatten()
                    .and_then(|checkout| WorkspaceGitHub::of(checkout, recognized)),
                chats: workspace
                    .chats
                    .iter()
                    .map(|row| chat(row, &mut summaries, favorites, labels, unread))
                    .collect(),
                terminals: workspace
                    .terminals
                    .iter()
                    .map(|row| terminal(row, favorites, labels, unread))
                    .collect(),
                browsers: Vec::new(),
            })
            .collect();
        Self {
            api: Some(API_LEVEL),
            computer: computer.to_owned(),
            fingerprint: fingerprint.to_owned(),
            github: None,
            github_hosts: Vec::new(),
            connected: layout.connected,
            waiting,
            signatures: Vec::new(),
            load,
            working: Some(layout.working),
            tags: Some(tags),
            shortcuts_ms: Some(shortcuts_ms),
            recap_seen: pull_requests
                .recap_seen
                .filter(|_| pull_requests.boot_id == layout.boot),
            recent_workspace: None,
            machines: Vec::new(),
            displays: Vec::new(),
            simulators: Vec::new(),
            secrets: Vec::new(),
            version: Some(version.to_owned()),
            workspaces,
        }
    }
}

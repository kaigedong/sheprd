//! What a mod reads about the app: hosts, workspaces, agents, focus, usage,
//! and the focused branch's pull request. The app fills it from what its
//! window already shows; a mod sees only the topics it watches, read-only,
//! and runs again only when one of them changes.

use crate::names::named;
use mlua::{Lua, Table};

/// The most entries of any list a mod is shown.
const MAX_ITEMS: usize = 512;

named! {
    pub enum Topic {
        Agents = "agents",
        Chat = "chat",
        Focus = "focus",
        Hosts = "hosts",
        PullRequest = "pull_request",
        Usage = "usage",
        Workspaces = "workspaces",
    }
}

named! {
    pub enum ChatPlanStatus {
        Pending = "pending",
        InProgress = "in_progress",
        Completed = "completed",
    }
}

named! {
    pub enum ChatActivityState {
        Running = "running",
        Finished = "finished",
        Failed = "failed",
        Killed = "killed",
    }
}

named! {
    pub enum AgentStatus {
        Idle = "idle",
        Working = "working",
        Blocked = "blocked",
        Done = "done",
    }
}

named! {
    /// Who keeps a workspace, and so carries out what is asked of it.
    pub enum Keeper {
        /// The Herdr 1 daemon, which owns its tabs and panes.
        Herdr = "herdr",
        /// Sheprd, for terminals herdr-core or tmux runs.
        Sheprd = "sheprd",
    }
}

named! {
    /// What runs a tab's or an agent's terminal.
    pub enum Backend {
        Herdr = "herdr",
        /// herdr-core (Herdr 2).
        Core = "core",
        Tmux = "tmux",
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub hosts: Vec<Host>,
    pub workspaces: Vec<Workspace>,
    pub agents: Vec<Agent>,
    pub focus: Option<Focus>,
    pub usage: Vec<Usage>,
    pub pull_request: Option<PullRequest>,
    pub chat: Option<Chat>,
}

/// The active chat's rail state: plan steps, background work, changed files,
/// and pull requests the agent worked on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chat {
    pub pane: String,
    pub busy: bool,
    pub read_only: bool,
    pub plan: Vec<ChatPlanItem>,
    pub subagents: Vec<ChatActivity>,
    pub shells: Vec<ChatActivity>,
    pub monitors: Vec<ChatActivity>,
    pub tasks: Vec<ChatActivity>,
    pub changed: Vec<ChatChangedFile>,
    pub pull_requests: Vec<ChatPullRequest>,
    pub reviews: Option<ChatReviews>,
    /// CI on the default branch, when the chat's checkout has it out.
    pub main_ci: Option<ChatMainCi>,
    pub labels: ChatLabels,
}

/// CI on the repository's default branch: its newest commit's checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatMainCi {
    /// The section's localized title, such as `CI on main`.
    pub title: String,
    /// The localized verdict, such as `2 failed` or `25/26 passed`.
    pub summary: String,
    /// `success`, `danger`, `accent`, or `muted`.
    pub tone: String,
    pub branch: String,
    pub headline: String,
    pub short_oid: String,
    /// The branch's Actions runs on GitHub.
    pub url: String,
    /// The checks that failed or still run, failures first.
    pub checks: Vec<ChatMainCiCheck>,
}

/// One check of [`ChatMainCi`] that needs a look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMainCiCheck {
    pub name: String,
    /// `danger` for a failure, `accent` while it runs.
    pub tone: String,
    pub url: Option<String>,
}

/// Code review and security findings from every enabled review service for
/// the chat's repo/PRs. Mods read it as `chat.reviews` (and, as before review
/// services, `chat.greptile`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatReviews {
    /// The best confidence score across services.
    pub confidence_score: Option<u8>,
    /// Each service in play, in Settings order.
    pub services: Vec<ChatReviewService>,
    pub pr_number: Option<u64>,
    /// True while a `trigger_code_review` request is currently in flight.
    pub triggering: bool,
    /// Whether a signed-in service can queue a review (the Review button).
    pub can_review: bool,
    /// Some finding reads failed: an empty list is not a clean review.
    pub incomplete: bool,
    /// Unified severity-sorted feed (P0..P2/Info, security prioritized per tier).
    pub findings: Vec<ChatReviewFinding>,
    pub review_findings: Vec<ChatReviewFinding>,
    pub security_findings: Vec<ChatReviewFinding>,
    /// Resolved on the chat's own pull requests, shown folded.
    pub resolved_findings: Vec<ChatReviewFinding>,
}

/// One review service in a chat's review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatReviewService {
    pub id: String,
    pub name: String,
    /// One or two letters tagging its findings.
    pub tag: String,
    pub confidence_score: Option<u8>,
}

/// One review finding rendered in a chat rail mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatReviewFinding {
    /// `service:finding`, what `draft_review` takes.
    pub id: String,
    /// Tags of the services reporting it, first one first.
    pub sources: Vec<String>,
    /// Their names joined for hover text.
    pub source_names: String,
    pub title: String,
    pub severity: String,
    pub tone: String,
    pub location: Option<String>,
    pub rule: Option<String>,
    pub url: Option<String>,
    pub is_security: bool,
}

/// Localized labels supplied by the host for chat rail sections and statuses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatLabels {
    pub plan: String,
    pub pull_requests: String,
    pub mentioned: String,
    pub subagents: String,
    pub shells: String,
    pub monitors: String,
    pub tasks: String,
    pub changed: String,
    pub working: String,
    pub running: String,
    pub watching: String,
    pub done: String,
    pub failed: String,
    pub stopped: String,
    pub subagents_summary: String,
    pub shells_summary: String,
    pub monitors_summary: String,
    pub tasks_summary: String,
    pub subagents_ended: String,
    pub shells_ended: String,
    pub monitors_ended: String,
    pub tasks_ended: String,
    pub plan_more: String,
    pub pull_requests_more: String,
    pub subagents_more: String,
    pub shells_more: String,
    pub monitors_more: String,
    pub tasks_more: String,
    pub changed_more: String,
    pub review_issues: String,
    pub review_open_count: String,
    pub review_footer: String,
    pub review_fix_all: String,
    pub review_refresh: String,
    pub review_trigger: String,
    pub review_triggering: String,
    pub review_more: String,
    /// `N resolved`, the fold over `resolved_findings`.
    pub review_resolved: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPlanItem {
    pub content: String,
    pub status: ChatPlanStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatActivity {
    pub call_id: String,
    pub label: String,
    pub detail: Option<String>,
    pub state: ChatActivityState,
    pub elapsed: String,
    pub stoppable: bool,
    pub stop_label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatChangedFile {
    pub path: String,
    pub short_path: String,
    pub added: Option<usize>,
    pub removed: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPullRequest {
    pub number: u64,
    pub title: String,
    pub repo: String,
    pub url: String,
    /// Optional theme tone (`success`, `accent`, `attention`, `muted`).
    pub tone: Option<String>,
    /// Not the one of the branch the chat's checkout has out.
    pub mentioned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
    pub host: String,
    pub name: String,
    pub focused: bool,
    pub keeper: Keeper,
    pub tabs: Vec<Tab>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub id: String,
    pub name: String,
    pub focused: bool,
    pub backend: Backend,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub host: String,
    pub workspace: String,
    pub name: String,
    pub status: AgentStatus,
    pub backend: Backend,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    pub host: String,
    pub workspace: Option<String>,
    pub tab: Option<String>,
    /// The focused workspace's name.
    pub name: Option<String>,
    /// The focused workspace's checkout or folder, on its host.
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    pub provider: String,
    pub label: String,
    /// From 0 to 1.
    pub used: f64,
    /// Unix seconds.
    pub resets_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `open`, `draft`, `merged`, or `closed`.
    pub state: String,
    /// `pending`, `passing`, or `failing`, when checks ran.
    pub checks: Option<String>,
}

impl State {
    /// Whether `topic` differs between two states.
    pub fn changed(&self, other: &Self, topic: Topic) -> bool {
        match topic {
            Topic::Agents => self.agents != other.agents,
            Topic::Chat => self.chat != other.chat,
            Topic::Focus => self.focus != other.focus,
            Topic::Hosts => self.hosts != other.hosts,
            Topic::PullRequest => self.pull_request != other.pull_request,
            Topic::Usage => self.usage != other.usage,
            Topic::Workspaces => self.workspaces != other.workspaces,
        }
    }

    /// The read-only `app` table a view gets, with only `topics` filled.
    pub(crate) fn to_lua(&self, lua: &Lua, topics: &[Topic]) -> mlua::Result<Table> {
        let app = lua.create_table()?;
        for topic in topics {
            let value = match topic {
                Topic::Agents => {
                    let agents = lua.create_table()?;
                    agents.raw_set("all", list(lua, &self.agents, agent)?)?;
                    for status in AgentStatus::ALL {
                        let matching = self.agents.iter().filter(|a| a.status == *status);
                        agents.raw_set(status.name(), list(lua, matching, agent)?)?;
                    }
                    frozen(agents)
                }
                Topic::Chat => match &self.chat {
                    Some(chat) => chat_table(lua, chat)?,
                    None => continue,
                },
                Topic::Focus => match &self.focus {
                    Some(focus) => {
                        let table = lua.create_table()?;
                        table.raw_set("host", focus.host.as_str())?;
                        table.raw_set("workspace", focus.workspace.as_deref())?;
                        table.raw_set("tab", focus.tab.as_deref())?;
                        table.raw_set("name", focus.name.as_deref())?;
                        table.raw_set("path", focus.path.as_deref())?;
                        frozen(table)
                    }
                    None => continue,
                },
                Topic::Hosts => list(lua, &self.hosts, |lua, host| {
                    let table = lua.create_table()?;
                    table.raw_set("id", host.id.as_str())?;
                    table.raw_set("name", host.name.as_str())?;
                    table.raw_set("connected", host.connected)?;
                    Ok(frozen(table))
                })?,
                Topic::PullRequest => match &self.pull_request {
                    Some(pr) => {
                        let table = lua.create_table()?;
                        table.raw_set("number", pr.number)?;
                        table.raw_set("title", pr.title.as_str())?;
                        table.raw_set("url", pr.url.as_str())?;
                        table.raw_set("state", pr.state.as_str())?;
                        table.raw_set("checks", pr.checks.as_deref())?;
                        frozen(table)
                    }
                    None => continue,
                },
                Topic::Usage => list(lua, &self.usage, |lua, usage| {
                    let table = lua.create_table()?;
                    table.raw_set("provider", usage.provider.as_str())?;
                    table.raw_set("label", usage.label.as_str())?;
                    table.raw_set("used", usage.used)?;
                    table.raw_set("resets_at", usage.resets_at)?;
                    Ok(frozen(table))
                })?,
                Topic::Workspaces => list(lua, &self.workspaces, |lua, workspace| {
                    let table = lua.create_table()?;
                    table.raw_set("id", workspace.id.as_str())?;
                    table.raw_set("host", workspace.host.as_str())?;
                    table.raw_set("name", workspace.name.as_str())?;
                    table.raw_set("focused", workspace.focused)?;
                    table.raw_set("keeper", workspace.keeper.name())?;
                    let tabs = list(lua, &workspace.tabs, |lua, tab| {
                        let table = lua.create_table()?;
                        table.raw_set("id", tab.id.as_str())?;
                        table.raw_set("name", tab.name.as_str())?;
                        table.raw_set("focused", tab.focused)?;
                        table.raw_set("backend", tab.backend.name())?;
                        Ok(frozen(table))
                    })?;
                    table.raw_set("tabs", tabs)?;
                    Ok(frozen(table))
                })?,
            };
            app.raw_set(topic.name(), value)?;
        }
        Ok(frozen(app))
    }
}

fn agent(lua: &Lua, agent: &Agent) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("id", agent.id.as_str())?;
    table.raw_set("host", agent.host.as_str())?;
    table.raw_set("workspace", agent.workspace.as_str())?;
    table.raw_set("name", agent.name.as_str())?;
    table.raw_set("status", agent.status.name())?;
    table.raw_set("backend", agent.backend.name())?;
    Ok(frozen(table))
}

fn chat_table(lua: &Lua, chat: &Chat) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("pane", chat.pane.as_str())?;
    table.raw_set("busy", chat.busy)?;
    table.raw_set("read_only", chat.read_only)?;
    table.raw_set(
        "plan",
        list(lua, &chat.plan, |lua, item| {
            let row = lua.create_table()?;
            row.raw_set("content", item.content.as_str())?;
            row.raw_set("status", item.status.name())?;
            Ok(frozen(row))
        })?,
    )?;
    table.raw_set("subagents", list(lua, &chat.subagents, chat_activity)?)?;
    table.raw_set("shells", list(lua, &chat.shells, chat_activity)?)?;
    table.raw_set("monitors", list(lua, &chat.monitors, chat_activity)?)?;
    table.raw_set("tasks", list(lua, &chat.tasks, chat_activity)?)?;
    table.raw_set(
        "changed",
        list(lua, &chat.changed, |lua, file| {
            let row = lua.create_table()?;
            row.raw_set("path", file.path.as_str())?;
            row.raw_set("short_path", file.short_path.as_str())?;
            row.raw_set("added", file.added)?;
            row.raw_set("removed", file.removed)?;
            Ok(frozen(row))
        })?,
    )?;
    table.raw_set(
        "pull_requests",
        list(lua, &chat.pull_requests, |lua, pr| {
            let row = lua.create_table()?;
            row.raw_set("number", pr.number)?;
            row.raw_set("title", pr.title.as_str())?;
            row.raw_set("repo", pr.repo.as_str())?;
            row.raw_set("url", pr.url.as_str())?;
            row.raw_set("tone", pr.tone.as_deref())?;
            row.raw_set("mentioned", pr.mentioned)?;
            Ok(frozen(row))
        })?,
    )?;
    if let Some(reviews) = &chat.reviews {
        let g = lua.create_table()?;
        g.raw_set("confidence_score", reviews.confidence_score)?;
        g.raw_set("pr_number", reviews.pr_number)?;
        g.raw_set("triggering", reviews.triggering)?;
        g.raw_set("can_review", reviews.can_review)?;
        g.raw_set("incomplete", reviews.incomplete)?;
        g.raw_set(
            "services",
            list(lua, &reviews.services, chat_review_service)?,
        )?;
        g.raw_set(
            "findings",
            list(lua, &reviews.findings, chat_review_finding)?,
        )?;
        g.raw_set(
            "review_findings",
            list(lua, &reviews.review_findings, chat_review_finding)?,
        )?;
        g.raw_set(
            "security_findings",
            list(lua, &reviews.security_findings, chat_review_finding)?,
        )?;
        g.raw_set(
            "resolved_findings",
            list(lua, &reviews.resolved_findings, chat_review_finding)?,
        )?;
        let g = frozen(g);
        table.raw_set("reviews", g.clone())?;
        // The name mods knew before review services.
        table.raw_set("greptile", g)?;
    }
    if let Some(ci) = &chat.main_ci {
        table.raw_set("main_ci", main_ci_table(lua, ci)?)?;
    }
    table.raw_set("labels", chat_labels(lua, &chat.labels)?)?;
    Ok(frozen(table))
}

fn main_ci_table(lua: &Lua, ci: &ChatMainCi) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("title", ci.title.as_str())?;
    table.raw_set("summary", ci.summary.as_str())?;
    table.raw_set("tone", ci.tone.as_str())?;
    table.raw_set("branch", ci.branch.as_str())?;
    table.raw_set("headline", ci.headline.as_str())?;
    table.raw_set("short_oid", ci.short_oid.as_str())?;
    table.raw_set("url", ci.url.as_str())?;
    table.raw_set(
        "checks",
        list(lua, &ci.checks, |lua, check| {
            let row = lua.create_table()?;
            row.raw_set("name", check.name.as_str())?;
            row.raw_set("tone", check.tone.as_str())?;
            row.raw_set("url", check.url.as_deref())?;
            Ok(frozen(row))
        })?,
    )?;
    Ok(frozen(table))
}

fn chat_review_service(lua: &Lua, item: &ChatReviewService) -> mlua::Result<Table> {
    let row = lua.create_table()?;
    row.raw_set("id", item.id.as_str())?;
    row.raw_set("name", item.name.as_str())?;
    row.raw_set("tag", item.tag.as_str())?;
    row.raw_set("confidence_score", item.confidence_score)?;
    Ok(frozen(row))
}

fn chat_review_finding(lua: &Lua, item: &ChatReviewFinding) -> mlua::Result<Table> {
    let row = lua.create_table()?;
    row.raw_set("id", item.id.as_str())?;
    let sources = lua.create_sequence_from(item.sources.iter().map(String::as_str))?;
    row.raw_set("sources", frozen(sources))?;
    row.raw_set("source_names", item.source_names.as_str())?;
    row.raw_set("title", item.title.as_str())?;
    row.raw_set("severity", item.severity.as_str())?;
    row.raw_set("tone", item.tone.as_str())?;
    row.raw_set("location", item.location.as_deref())?;
    row.raw_set("rule", item.rule.as_deref())?;
    row.raw_set("url", item.url.as_deref())?;
    row.raw_set("is_security", item.is_security)?;
    Ok(frozen(row))
}

fn chat_labels(lua: &Lua, labels: &ChatLabels) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("plan", labels.plan.as_str())?;
    table.raw_set("pull_requests", labels.pull_requests.as_str())?;
    table.raw_set("mentioned", labels.mentioned.as_str())?;
    table.raw_set("subagents", labels.subagents.as_str())?;
    table.raw_set("shells", labels.shells.as_str())?;
    table.raw_set("monitors", labels.monitors.as_str())?;
    table.raw_set("tasks", labels.tasks.as_str())?;
    table.raw_set("changed", labels.changed.as_str())?;
    table.raw_set("working", labels.working.as_str())?;
    table.raw_set("running", labels.running.as_str())?;
    table.raw_set("watching", labels.watching.as_str())?;
    table.raw_set("done", labels.done.as_str())?;
    table.raw_set("failed", labels.failed.as_str())?;
    table.raw_set("stopped", labels.stopped.as_str())?;
    table.raw_set("subagents_summary", labels.subagents_summary.as_str())?;
    table.raw_set("shells_summary", labels.shells_summary.as_str())?;
    table.raw_set("monitors_summary", labels.monitors_summary.as_str())?;
    table.raw_set("tasks_summary", labels.tasks_summary.as_str())?;
    table.raw_set("subagents_ended", labels.subagents_ended.as_str())?;
    table.raw_set("shells_ended", labels.shells_ended.as_str())?;
    table.raw_set("monitors_ended", labels.monitors_ended.as_str())?;
    table.raw_set("tasks_ended", labels.tasks_ended.as_str())?;
    table.raw_set("plan_more", labels.plan_more.as_str())?;
    table.raw_set("pull_requests_more", labels.pull_requests_more.as_str())?;
    table.raw_set("subagents_more", labels.subagents_more.as_str())?;
    table.raw_set("shells_more", labels.shells_more.as_str())?;
    table.raw_set("monitors_more", labels.monitors_more.as_str())?;
    table.raw_set("tasks_more", labels.tasks_more.as_str())?;
    table.raw_set("changed_more", labels.changed_more.as_str())?;
    table.raw_set("review_fix_all", labels.review_fix_all.as_str())?;
    // Each review label also under its name from before review services.
    for (key, value) in [
        ("issues", &labels.review_issues),
        ("open_count", &labels.review_open_count),
        ("footer", &labels.review_footer),
        ("refresh", &labels.review_refresh),
        ("trigger", &labels.review_trigger),
        ("triggering", &labels.review_triggering),
        ("more", &labels.review_more),
        ("resolved", &labels.review_resolved),
    ] {
        table.raw_set(format!("review_{key}"), value.as_str())?;
        table.raw_set(format!("greptile_{key}"), value.as_str())?;
    }
    Ok(frozen(table))
}

fn chat_activity(lua: &Lua, item: &ChatActivity) -> mlua::Result<Table> {
    let row = lua.create_table()?;
    row.raw_set("call_id", item.call_id.as_str())?;
    row.raw_set("label", item.label.as_str())?;
    row.raw_set("detail", item.detail.as_deref())?;
    row.raw_set("state", item.state.name())?;
    row.raw_set("elapsed", item.elapsed.as_str())?;
    row.raw_set("stoppable", item.stoppable)?;
    row.raw_set("stop_label", item.stop_label.as_str())?;
    Ok(frozen(row))
}

fn list<'a, T: 'a>(
    lua: &Lua,
    items: impl IntoIterator<Item = &'a T>,
    each: impl Fn(&Lua, &T) -> mlua::Result<Table>,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for item in items.into_iter().take(MAX_ITEMS) {
        table.raw_push(each(lua, item)?)?;
    }
    Ok(frozen(table))
}

fn frozen(table: Table) -> Table {
    table.set_readonly(true);
    table
}

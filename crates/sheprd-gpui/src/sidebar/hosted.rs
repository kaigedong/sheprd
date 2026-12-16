//! What a host's own layout draws in place of these regions: the sidebar,
//! activity bar and status bar's data as plain JSON, and the actions they send
//! back. It reads the same state the regions do, and goes through the same
//! commands, so a host's row behaves as the window's own.

mod actions;
mod agent_summary;
mod devices;
#[cfg(feature = "moonframe")]
mod group_actions;
#[cfg(feature = "moonframe")]
pub(crate) mod project_groups;

pub use actions::{Action, Drag, Menu, NewWorktreeEdit};

use super::{
    ActivityPanel, SidebarMetrics,
    agents::{listed::Listed, status_style, status_text},
    layout::{HeaderCase, Highlight},
    merged_hosts::MergedProjectMeta,
};
use crate::{
    config::Theme,
    preferences::AgentSort,
    window::{SheprdWindow, backend_label::WorkspaceBackend},
};
use gpui::App;
use serde_json::{Value, json};
use sheprd_backend::TerminalBackend;
use sheprd_client::protocol::{AgentStatus, ClientShellSnapshot};
use std::{collections::HashMap, sync::Arc};

/// Backgrounds below this relative luminance, about mid gray, take light text.
const DARK_LUMINANCE: f32 = 0.2;

/// The window's state for a host's layout, in the parts that change apart, so
/// a host can run only what reads the part that changed. Plain data: it holds
/// nothing a mod could not show.
#[derive(Clone, Debug, PartialEq)]
pub struct HostedState {
    /// The machine's load, which moves every few seconds.
    pub load: Value,
    /// Each listed device's load by its id, apart from `main` so that a
    /// new sample, every few seconds, runs only the views that show it.
    pub device_load: Value,
    /// Workspaces, agents, panels and the connection.
    pub main: Value,
    /// The colors and font, for a host's own widgets to follow.
    pub palette: Palette,
    /// The colors, which move only with the theme.
    pub theme: Value,
    /// The open new worktree dialog, for a layout that draws it; `null`
    /// otherwise. Apart from `main`, so typing in it runs only its view.
    pub new_worktree: Value,
}

/// Sheprd's theme and UI font, for a host's own widgets, so what it draws
/// around the window reads as part of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub accent: u32,
    pub active: u32,
    pub background: u32,
    pub cursor: u32,
    pub danger: u32,
    pub dark: bool,
    pub font_family: String,
    pub font_size: f32,
    pub foreground: u32,
    pub info: u32,
    pub muted: u32,
    pub sidebar: u32,
    /// The sidebar's own font, which the rows use rather than the UI's.
    pub sidebar_font_family: String,
    pub sidebar_font_size: f32,
    pub success: u32,
    pub surface: u32,
    pub warning: u32,
}

/// Explicit left-sidebar selection & hover-reveal state shared with 3-Pane
/// Moonframe layouts without altering the native Spaces sidebar's appearance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SidebarLink {
    /// Whether the Moonframe window is currently showing the 3-Pane layout.
    pub(crate) three_pane: bool,
    /// Workspace currently hovered in an external agent list (`(endpoint_id, workspace_id)`).
    pub(crate) hovered: Option<(String, String)>,
    /// Monotonic counter incremented when the user clicks a project or worktree
    /// in the native left Spaces sidebar.
    pub(crate) pick_seq: u64,
    /// Last explicit click in the native left Spaces sidebar.
    pub(crate) pick: Option<SidebarPick>,
}

impl SidebarLink {
    /// Whether the project `project_id` was picked: on `endpoint` when
    /// given, or across every host from the merged project list.
    pub(crate) fn is_project_picked(&self, endpoint: Option<&str>, project_id: &str) -> bool {
        matches!(
            &self.pick,
            Some(SidebarPick::Project { endpoint: picked, project_id: id, .. })
                if id == project_id && picked.as_deref() == endpoint
        )
    }
}

/// What the user explicitly clicked in the native left Spaces sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SidebarPick {
    /// A project header: under one host, or across every host in the
    /// merged project list (`endpoint` unset).
    Project {
        endpoint: Option<String>,
        project_id: String,
        label: String,
    },
    Workspace {
        endpoint: String,
        workspace: String,
        project_id: String,
        label: String,
        is_project: bool,
    },
}

/// What a host's state is built from that the window itself changes. Cheap to
/// read on every notification, which terminal output sends once a frame; equal
/// stamps say the state need not be built. What changes without the window
/// noticing, such as the machine's load, is not in it.
#[derive(Clone)]
pub struct Stamp {
    /// Fingerprint of live chat summaries and herdr-core terminal titles, so
    /// hosted agent rows refresh when an agent's title or current activity
    /// changes without rebuilding on streaming chunks or terminal output.
    agent_activity: u64,
    /// The unread agents, which each answer from a daemon replaces whole.
    agent_read: Arc<crate::agent_read::Sets>,
    agent_sort: AgentSort,
    agents_list: bool,
    /// What the attached chats show of their agents; see
    /// `chat_marks_stamp`.
    chat_marks: u64,
    /// The chats holding a draft, replaced only as one comes or goes.
    chat_drafts: Arc<crate::chat::drafts::Marks>,
    /// Revision of attached/resting chat transcripts for row preview text.
    chat_previews: u64,
    /// Revision of cached terminal agent previews for row preview text.
    terminal_previews: u64,
    /// The chat whose turns the layout shows; see `chat::turns`.
    chat_turns: Option<crate::chat::turns::TurnsStamp>,
    connected: bool,
    details_position: crate::preferences::DetailsPosition,
    /// The device footer, and the picker while it is open, as a host's
    /// layout reads them: small, and built only while the window changes.
    device_picker: Value,
    /// Every device's snapshot and folds; see `hosted_devices_stamp`.
    devices: u64,
    /// Active UI locale and pseudo-localization mode so translated labels republish on switch.
    locale: (Option<sheprd_i18n::Locale>, Option<sheprd_i18n::Pseudo>),
    /// Active `[sidebar] merge_hosts` mode (`ByHost`, `Merged`, or `HideHost`).
    merge_hosts: crate::config::MergeHosts,
    /// How many merged worktrees the sidebar's broom would remove.
    merged: usize,
    metrics: SidebarMetrics,
    /// Whether Back and Forward fit the left column's header.
    navigation: bool,
    moonframe_layouts: bool,
    moonframe_tools: bool,
    panel: ActivityPanel,
    /// Bumps when a background checkout activity scan completes with a change.
    project_activity: u64,
    /// Whether all pausable remote devices are currently paused, or `None` when none can pause.
    remote_paused: Option<bool>,
    section: bool,
    sidebar_pick_seq: u64,
    sidebar_visible: bool,
    snapshot: Option<Arc<ClientShellSnapshot>>,
    /// The status bar's connection message; see `connection_message`.
    status: Option<String>,
    /// Which of the status bar's buttons show, and how.
    status_bar: crate::config::status_bar::StatusBar,
    status_bar_visible: bool,
    theme: u32,
    /// The open new worktree dialog a layout draws; `null` while closed.
    new_worktree: Value,
}

impl PartialEq for Stamp {
    fn eq(&self, other: &Self) -> bool {
        let same_snapshot = match (&self.snapshot, &other.snapshot) {
            (Some(left), Some(right)) => Arc::ptr_eq(left, right),
            (None, None) => true,
            _ => false,
        };
        same_snapshot
            && self.agent_activity == other.agent_activity
            && Arc::ptr_eq(&self.agent_read, &other.agent_read)
            && self.agent_sort == other.agent_sort
            && self.agents_list == other.agents_list
            && self.chat_marks == other.chat_marks
            && Arc::ptr_eq(&self.chat_drafts, &other.chat_drafts)
            && self.chat_previews == other.chat_previews
            && self.terminal_previews == other.terminal_previews
            && self.chat_turns == other.chat_turns
            && self.connected == other.connected
            && self.details_position == other.details_position
            && self.device_picker == other.device_picker
            && self.devices == other.devices
            && self.locale == other.locale
            && self.merge_hosts == other.merge_hosts
            && self.merged == other.merged
            && self.metrics == other.metrics
            && self.moonframe_layouts == other.moonframe_layouts
            && self.moonframe_tools == other.moonframe_tools
            && self.navigation == other.navigation
            && self.panel == other.panel
            && self.project_activity == other.project_activity
            && self.remote_paused == other.remote_paused
            && self.section == other.section
            && self.sidebar_pick_seq == other.sidebar_pick_seq
            && self.sidebar_visible == other.sidebar_visible
            && self.status == other.status
            && self.status_bar == other.status_bar
            && self.status_bar_visible == other.status_bar_visible
            && self.theme == other.theme
            && self.new_worktree == other.new_worktree
    }
}

fn status_name(status: AgentStatus) -> &'static str {
    match status {
        AgentStatus::Blocked => "blocked",
        AgentStatus::Done => "done",
        AgentStatus::Idle => "idle",
        AgentStatus::Unknown => "unknown",
        AgentStatus::Working => "working",
    }
}

fn panel_id(panel: ActivityPanel) -> &'static str {
    match panel {
        ActivityPanel::Automations => "automations",
        ActivityPanel::Bots => "bots",
        ActivityPanel::Issues => "issues",
        ActivityPanel::Library => "library",
        ActivityPanel::Memory => "memory",
        ActivityPanel::Overview => "overview",
        ActivityPanel::Ports => "ports",
        ActivityPanel::PullRequests => "pull_requests",
        ActivityPanel::Security => "security",
        ActivityPanel::Tasks => "tasks",
        ActivityPanel::Usage => "usage",
        ActivityPanel::Traces => "traces",
        ActivityPanel::Workspaces => "workspaces",
    }
}

fn format_time_label(
    status: AgentStatus,
    preview: Option<&crate::chat::RowPreview>,
) -> Option<String> {
    let preview = preview?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    if status == AgentStatus::Working
        && let Some(started) = preview.turn_started_ms
    {
        let secs = now_ms.saturating_sub(started) / 1000;
        let mins = secs / 60;
        let rem = secs % 60;
        return Some(format!("{mins}:{rem:02}"));
    }
    let ended = preview.last_turn_ended_ms?;
    let secs = now_ms.saturating_sub(ended) / 1000;
    if secs < 60 {
        Some("now".into())
    } else if secs < 3600 {
        Some(format!("{}m", secs / 60))
    } else if secs < 86_400 {
        Some(format!("{}h", secs / 3600))
    } else {
        Some(format!("{}d", secs / 86_400))
    }
}

struct AgentRowMeta<'a> {
    status: AgentStatus,
    summary: agent_summary::AgentSummary,
    show_state: bool,
    unread: bool,
    drafted: bool,
    favorite: bool,
    recency: u64,
    preview: Option<&'a crate::chat::RowPreview>,
    endpoint: &'a str,
    host: Option<&'a str>,
    hide_host: bool,
    project: Option<&'a MergedProjectMeta>,
}

/// An agent as the window's agents list and Details panel label it: the place
/// it runs (its workspace, and its tab when that earns a place), its resolved
/// title and concise current activity, its pane's name, the word its
/// integration chose for its status, whether it has a reply no one read
/// (`crate::agent_read`), and whether its chat holds a draft not sent
/// (`crate::chat::drafts`).
fn agent_state(agent: &Listed<'_>, meta: AgentRowMeta<'_>) -> Value {
    let place = agent.place();
    let status_label = status_text(meta.status);
    let backend = meta.project.map(|p| p.backend).unwrap_or_else(|| {
        if !agent.is_core() {
            WorkspaceBackend::Single(TerminalBackend::Herdr)
        } else if sheprd_backend::TerminalId::new(agent.id()).is_ok_and(|id| id.is_tmux()) {
            WorkspaceBackend::Single(TerminalBackend::Tmux)
        } else {
            WorkspaceBackend::Single(TerminalBackend::Core)
        }
    });
    let time_label = format_time_label(meta.status, meta.preview);
    let mut row = json!({
        "activity": meta.summary.activity,
        "backend": backend.name(),
        "backend_label": backend.short_label(),
        "core": agent.is_core(),
        "drafted": meta.drafted,
        "endpoint": meta.endpoint,
        "focused": agent.focused(),
        "host": meta.host,
        "kind": agent.identity(),
        "name": agent.name(),
        "pane": agent.id(),
        "pane_name": agent.pane(),
        "project_id": meta.project.map(|p| p.project_id.as_str()),
        "project_name": meta.project.map(|p| p.project_name.as_str()),
        "show_backend": if meta.hide_host {
            Some(false)
        } else {
            meta.project.map(|p| p.show_backend)
        },
        "show_host": if meta.hide_host {
            Some(false)
        } else {
            meta.project.map(|p| p.show_host)
        },
        "state": meta.show_state.then(|| agent.state_label(&status_label)),
        "status": status_name(meta.status),
        "tab": place.and_then(|(_, tab)| tab),
        "title": meta.summary.title,
        "unread": meta.unread,
        "workspace": agent.workspace(),
        "workspace_label": place.map(|(workspace, _)| workspace),
    });
    if let Some(map) = row.as_object_mut() {
        if meta.recency > 0 {
            map.insert("recency".into(), json!(meta.recency));
        }
        if meta.favorite {
            map.insert("favorite".into(), json!(true));
        }
        if let Some(text) = meta.preview.and_then(|p| p.text.as_deref()) {
            map.insert("preview".into(), json!(text));
        }
        if let Some(label) = time_label {
            map.insert("time_label".into(), json!(label));
        }
    }
    row
}

/// Moonframe's named text sizes and their scale of its base, the UI size.
const TEXT_STEPS: [(&str, f32); 7] = [
    ("small", 0.85),
    ("normal", 1.0),
    ("large", 1.2),
    ("title", 1.5),
    ("headline", 1.75),
    ("display", 2.25),
    ("hero", 3.0),
];

/// The named size nearest `size` over Moonframe's `base`: how the sidebar's
/// own font size reaches Luau, which names sizes rather than pixels.
fn text_step(size: f32, base: f32) -> &'static str {
    let ratio = size / base;
    TEXT_STEPS
        .iter()
        .min_by(|(_, a), (_, b)| (a - ratio).abs().total_cmp(&(b - ratio).abs()))
        .map_or("normal", |(name, _)| name)
}

/// The configured layout's name and the spacing it and the config's
/// overrides select, as the window's own rows read them.
fn layout_state(name: &str, metrics: &SidebarMetrics) -> Value {
    json!({
        "child_details": metrics.child_details,
        "child_indent": metrics.child_indent,
        "card_indent": metrics.card_indent,
        "header_padding": metrics.header_padding,
        "footer_padding": metrics.footer_padding,
        "gap": metrics.gap,
        "name": name,
        // How far rows step in under a device's header, as several devices
        // list them; the sidebar has no tag sections to add theirs.
        "nest": metrics.nest,
        "outline": metrics.highlight == Highlight::Outline,
        "padding": metrics.padding,
        "pr_counts": metrics.pr_counts,
        "radius": metrics.radius,
        "row_padding": metrics.row_padding,
        "inset": metrics.inset,
        "spacing": metrics.spacing,
        "style_padding": metrics.style_padding,
        "title_case": metrics.header_case == HeaderCase::Title,
        "tree_lines": metrics.tree_lines,
        "workspace_details": metrics.workspace_details,
    })
}

/// Each status's color, as the window's status dots draw it.
fn status_colors(theme: &Theme) -> Value {
    let color = |status| hex(status_style(status, theme).2);
    json!({
        "blocked": color(AgentStatus::Blocked),
        "done": color(AgentStatus::Done),
        "idle": color(AgentStatus::Idle),
        "unknown": color(AgentStatus::Unknown),
        "working": color(AgentStatus::Working),
    })
}

/// `color` as `#rrggbb`, how a mod's style names one.
pub(crate) fn hex(color: u32) -> String {
    format!("#{:06x}", color & 0xff_ffff)
}

/// Whether `color` is a dark background.
fn is_dark(color: u32) -> bool {
    crate::contrast::luminance(color) < DARK_LUMINANCE
}

/// The build's worktree, when it was built from one, as the window's foot
/// names it: its branch and pull request.
fn build_state() -> Value {
    json!({
        "branch": env!("HERDR_BUILD_BRANCH"),
        "pr": Some(env!("HERDR_BUILD_PR")).filter(|pr| !pr.is_empty()),
        "worktree": env!("HERDR_BUILD_WORKTREE") == "1",
    })
}

impl SheprdWindow {
    /// Whether a host's state may have changed; see [`Stamp`].
    pub(crate) fn hosted_stamp(&self) -> Stamp {
        Stamp {
            agent_activity: self.hosted_agent_activity_stamp(),
            agent_read: self.agent_read.clone(),
            agent_sort: self.agent_sort,
            agents_list: self.hosted_agents_list(),
            chat_drafts: self.chat_drafts.clone(),
            chat_marks: self.chat_marks_stamp(),
            chat_previews: if self.config.features.moonframe_layouts {
                self.chats.preview_revision()
            } else {
                0
            },
            terminal_previews: if self.config.features.moonframe_layouts {
                self.core_terminals.previews.revision()
            } else {
                0
            },
            chat_turns: self.hosted_chat_turns_stamp(),
            connected: self.live.status.is_connected(),
            details_position: self.details_position,
            device_picker: self.hosted_device_picker(),
            devices: self.hosted_devices_stamp(),
            locale: (crate::i18n::shown_locale(), crate::i18n::shown_pseudo()),
            merge_hosts: if self.config.features.moonframe_layouts {
                self.config.sidebar_style.merge_hosts
            } else {
                crate::config::MergeHosts::ByHost
            },
            merged: self.merged_worktrees().len(),
            panel: self.activity_panel(),
            project_activity: self.project_activity.revision(),
            remote_paused: self.remote_devices_paused(),
            section: self.activity_section().is_some() || self.mod_app().is_some(),
            metrics: self.hosted_metrics(),
            moonframe_layouts: self.config.features.moonframe_layouts,
            moonframe_tools: self.config.features.moonframe_tools,
            navigation: self.navigation_fits_sidebar(self.viewport_width),
            sidebar_pick_seq: self.sidebar_link.pick_seq,
            sidebar_visible: self.sidebar_visible,
            snapshot: self.live.snapshot.clone(),
            status: self.connection_message(),
            status_bar: self.config.status_bar,
            status_bar_visible: self.status_bar_visible,
            theme: self.theme.background,
            new_worktree: self.hosted_new_worktree(),
        }
    }

    /// The configured layout's spacing, with the config's overrides and
    /// worktree guides, as the window's own sidebar lays out.
    fn hosted_metrics(&self) -> SidebarMetrics {
        SidebarMetrics::for_mode(self.config.layout.mode)
            .with(&self.config.sidebar_style.overrides)
            .with_guides(self.config.worktrees.sidebar)
    }

    /// Cheap fingerprint of live chat summaries and herdr-core terminal titles.
    /// Allocates nothing so it is safe to run on every window notification.
    fn hosted_agent_activity_stamp(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut stamp = self.core_terminals.titles_stamp();
        for pane in self.chats.panes() {
            let mut hasher = DefaultHasher::new();
            (
                pane.target.pane_id.as_str(),
                pane.session.synced(),
                pane.session.summary_revision(),
            )
                .hash(&mut hasher);
            stamp = stamp.wrapping_add(hasher.finish());
        }
        stamp
    }

    /// The user-assigned name of a `herdr-core` split pane, if any: first from
    /// the live tab's `shown.names`, falling back to its saved `Store` entry
    /// when the tab has not yet been opened in this window.
    fn hosted_core_pane_label(&self, agent: &Listed<'_>, cx: &App) -> Option<String> {
        let Listed::Core(core) = agent else {
            return None;
        };
        let tab = crate::browser::TabId::from(core.agent.tab.parse::<u64>().ok()?);
        let terminal = sheprd_backend::TerminalId::new(core.agent.pane.as_str()).ok()?;
        if let Some(name) = self.core_terminals.pane_name(tab, &terminal) {
            return Some(name.to_owned());
        }
        let store = cx.try_global::<crate::browser::Store>()?;
        let Some(crate::browser::Location::CoreTerminal { names, .. }) =
            store.get(tab)?.location.as_ref()
        else {
            return None;
        };
        names.get(&terminal).cloned()
    }

    /// Every listed device's agents in the order the agents list paints them,
    /// each with its device, and the device's name when several are listed.
    fn hosted_agents(
        &self,
        cx: &App,
        project_meta: &HashMap<(String, String), MergedProjectMeta>,
    ) -> Vec<Value> {
        let multi = self.endpoints.len() > 1;
        self.panel_agents()
            .into_iter()
            .filter_map(|(index, agent)| {
                let endpoint = self.endpoints.get(index)?;
                let shows = self
                    .config
                    .sidebar_layout
                    .agents
                    .shows_status_text(agent.identity());
                let host = multi.then_some(endpoint.label.as_str());
                let unread = agent
                    .favorite_key()
                    .is_some_and(|key| self.agent_read.contains(&endpoint.id, &key));
                let drafted = self.drafted(index, &agent);
                let favorite = self.favorite_agent(index, &agent);
                let recency = match &agent {
                    Listed::Herdr1 { agent, .. } => {
                        let live = if index == self.selected_endpoint {
                            &self.live
                        } else {
                            &endpoint.live
                        };
                        let stamp = live.agent_recency.of(&agent.pane_id);
                        if stamp > 0 {
                            stamp
                        } else {
                            agent.state_change_seq
                        }
                    }
                    Listed::Core(core) => self.core_agent_recency(index, &core.agent.pane),
                };
                let preview = (index == self.selected_endpoint)
                    .then(|| self.chats.row_preview(agent.id()))
                    .flatten()
                    .or_else(|| self.terminal_agent_preview(&endpoint.id, agent.id()));
                let project =
                    project_meta.get(&(endpoint.id.clone(), agent.workspace().to_owned()));
                let status = self.listed_status(index, &agent);
                let core_label = self.hosted_core_pane_label(&agent, cx);
                let transcript = self
                    .listed_chat_pane(index, &agent)
                    .filter(|pane| pane.session.synced())
                    .map(|pane| pane.session.transcript());
                let summary =
                    agent_summary::summarize(&agent, core_label.as_deref(), transcript, status);
                Some(agent_state(
                    &agent,
                    AgentRowMeta {
                        status,
                        summary,
                        show_state: shows,
                        unread,
                        drafted,
                        favorite,
                        recency,
                        preview: preview.as_ref(),
                        endpoint: &endpoint.id,
                        host,
                        hide_host: self.merge_hosts_hides_host(),
                        project,
                    },
                ))
            })
            .collect()
    }

    /// Whether the sidebar shows the agents list: agents shown, and listed
    /// apart rather than under their workspaces.
    fn hosted_agents_list(&self) -> bool {
        self.config.show_agents
            && self.config.agents_placement == crate::config::AgentsPlacement::Panel
    }

    /// Serializes the latest explicit native left-sidebar click for 3-Pane
    /// agent filtering.
    fn hosted_sidebar_pick(&self) -> Option<Value> {
        let pick = self.sidebar_link.pick.as_ref()?;
        let seq = self.sidebar_link.pick_seq;
        Some(match pick {
            SidebarPick::Project {
                endpoint,
                project_id,
                label,
            } => json!({
                "seq": seq,
                "kind": "project",
                "endpoint": endpoint,
                "project_id": project_id,
                "label": label,
            }),
            SidebarPick::Workspace {
                endpoint,
                workspace,
                project_id,
                label,
                is_project,
            } => json!({
                "seq": seq,
                "kind": if *is_project { "project" } else { "workspace" },
                "endpoint": endpoint,
                "workspace": workspace,
                "project_id": project_id,
                "label": label,
            }),
        })
    }

    /// Records an explicit workspace/project click in the native Spaces sidebar.
    pub(crate) fn record_sidebar_workspace_pick(
        &mut self,
        endpoint_id: &str,
        workspace_id: &str,
        is_project: bool,
        project_id: String,
        label: String,
    ) {
        self.sidebar_link.pick_seq = self.sidebar_link.pick_seq.saturating_add(1);
        self.sidebar_link.pick = Some(SidebarPick::Workspace {
            endpoint: endpoint_id.to_owned(),
            workspace: workspace_id.to_owned(),
            project_id,
            label,
            is_project,
        });
    }

    /// Records an explicit project header click in the native Spaces
    /// sidebar: under the host `endpoint`, or across every host when `None`.
    pub(crate) fn record_sidebar_project_pick(
        &mut self,
        endpoint: Option<String>,
        project_id: String,
        label: String,
    ) {
        self.sidebar_link.pick_seq = self.sidebar_link.pick_seq.saturating_add(1);
        self.sidebar_link.pick = Some(SidebarPick::Project {
            endpoint,
            project_id,
            label,
        });
    }

    /// The window's state for a host's layout.
    pub(crate) fn hosted_state(&self, cx: &App) -> HostedState {
        let counts = self.activity_counts(cx);
        let panels: Vec<Value> = ActivityPanel::ALL
            .iter()
            .copied()
            .filter(|panel| self.activity_panel_listed(*panel))
            .map(|panel| {
                json!({
                    "count": counts.of(panel).filter(|count| *count > 0),
                    // Drawn in the accent while it holds something unseen,
                    // as the window's own bubble is.
                    "unseen": self.activity.unseen(panel, counts.latest(panel)),
                    "id": panel_id(panel),
                    // Sheprd's own icon, as its bar draws it.
                    "icon": crate::icons::hosted::app_name(super::activity::icon(panel)),
                    "label": super::activity::label(panel).to_string(),
                })
            })
            .collect();
        let (workspaces, project_meta) = self.hosted_workspaces_and_meta(cx);
        let agents = self.hosted_agents(cx, &project_meta);
        let sidebar_pick = self.hosted_sidebar_pick();
        // CI on the default branch for the Details pane's worktree, when it
        // has that branch out; asking keeps it read.
        let folder = workspaces
            .iter()
            .find(|row| row["focused"] == true)
            .and_then(|row| row["local_folder"].as_str())
            .filter(|_| self.config.features.moonframe_tools && self.details_position.visible());
        let main_ci = self
            .main_ci
            .want(folder)
            .map(crate::chat::main_ci::json_view);
        let theme = &self.theme;
        let mut main = json!({
                "agents": agents,
                "antigravity_sessions_active": self.antigravity_sidebar.is_active_view(),
                "antigravity_sessions_count": self.antigravity_sidebar.visible_count(),
                "hide_host": self.merge_hosts_hides_host(),
                "merge_hosts": self.merge_hosts_active(),
                "moonframe_layouts": self.config.features.moonframe_layouts,
                "sidebar_title_height": self.activity_title_height(),
                "sidebar_header": {
                    "workspaces": crate::i18n::fl!("sidebar-activity-workspaces").to_string(),
                    "workspaces_desc": crate::i18n::fl!("sidebar-view-workspaces-desc").to_string(),
                    "project_groups": crate::i18n::fl!("sidebar-view-project-groups").to_string(),
                    "project_groups_desc": crate::i18n::fl!("sidebar-view-project-groups-desc").to_string(),
                    "sidebar_view": crate::i18n::fl!("sidebar-view-section").to_string(),
                    "host_grouping": crate::i18n::fl!("sidebar-host-grouping-section").to_string(),
                    "by_host": crate::i18n::fl!("sidebar-merge-hosts-by-host").to_string(),
                    "by_host_desc": crate::i18n::fl!("sidebar-host-grouping-by-host-desc").to_string(),
                    "merged": crate::i18n::fl!("sidebar-host-grouping-merged").to_string(),
                    "merged_desc": crate::i18n::fl!("sidebar-host-grouping-merged-desc").to_string(),
                    "hide_host": crate::i18n::fl!("sidebar-host-grouping-hide-host").to_string(),
                    "hide_host_desc": crate::i18n::fl!("sidebar-host-grouping-hide-host-desc").to_string(),
                    "switch_tooltip": crate::i18n::fl!("sidebar-view-switch-tooltip").to_string(),
                    "remove_merged": crate::i18n::fl!("merged-sweep-button").to_string(),
                    "collapse_all_hosts": crate::i18n::fl!("sidebar-collapse-all-hosts").to_string(),
                    "expand_all_hosts": crate::i18n::fl!("sidebar-expand-all-hosts").to_string(),
                    "pause_remote_hosts": crate::i18n::fl!("sidebar-pause-all-but-local").to_string(),
                    "resume_remote_hosts": crate::i18n::fl!("sidebar-resume-all-remote").to_string(),
                    "new_group": crate::i18n::fl!("sidebar-project-group-new").to_string(),
                    "group_name_placeholder": crate::i18n::fl!("sidebar-project-group-placeholder").to_string(),
                    "remove_group": crate::i18n::fl!("sidebar-project-group-remove").to_string(),
                    "cancel": crate::i18n::fl!("sidebar-project-group-cancel").to_string(),
                    "ungrouped": crate::i18n::fl!("sidebar-project-group-ungrouped").to_string(),
                    "empty_groups": crate::i18n::fl!("sidebar-project-group-empty").to_string(),
                    "toggle_sidebar": crate::i18n::fl!("titlebar-sidebar").to_string(),
                },
                "sidebar_line_height": super::line_height(&self.config.sidebar),
                "primary_label": crate::i18n::fl!("sidebar-primary").to_string(),
                "hosts_folded": self.hosts_folded(cx),
                "remote_paused": self.remote_devices_paused(),
                // Whether the sidebar lists agents in a list of their own,
                // as the window's own sidebar does.
                "agents_list": self.hosted_agents_list(),
                "agent_sort": match self.agent_sort {
                    AgentSort::Grouped => "grouped",
                    AgentSort::Priority => "priority",
                },
                "chat_turns": self.hosted_chat_turns(),
                // Merged worktrees the spaces heading's broom removes.
                "merged": self.merged_worktrees().len(),
                "layout": layout_state(self.config.layout.mode.name(), &self.hosted_metrics()),
                "connected": self.live.status.is_connected(),
                "moonframe_tools": self.config.features.moonframe_tools,
                "details_visible": self.details_position.visible(),
                "details_left": self.details_position == crate::preferences::DetailsPosition::Left,
                "panel": panel_id(self.activity_panel()),
                "panels": panels,
                "section": self.activity_section().is_some() || self.mod_app().is_some(),
                "navigation_in_header": self.navigation_fits_sidebar(self.viewport_width),
                "sidebar_visible": self.sidebar_visible,
                // The classic status bar's message, absent when it shows none.
                "status": self.connection_message(),
                // The Theme and Commands buttons: `label`, `icon` or `hidden`,
                // as `[status_bar] theme` and `shortcuts` set them.
                "status_bar": {
                    "commands": self.config.status_bar.shortcuts.name(),
                    "theme": self.config.status_bar.theme.name(),
                },
                "status_bar_visible": self.status_bar_visible,
                "usage": self.hosted_usage(),
                "workspaces": workspaces,
                "main_ci": main_ci,
                "devices": self.hosted_devices(cx),
                "device_picker": self.hosted_device_picker(),
                "multi": self.endpoints.len() > 1,
                "build": build_state(),
        });
        if let (Some(pick), Some(map)) = (sidebar_pick, main.as_object_mut()) {
            map.insert("sidebar_pick".into(), pick);
        }
        HostedState {
            load: self.hosted_load(),
            device_load: self.hosted_device_loads(),
            new_worktree: self.hosted_new_worktree(),
            palette: Palette {
                accent: theme.primary(),
                active: theme.active,
                background: theme.background,
                cursor: theme.cursor,
                danger: theme.palette[1],
                dark: is_dark(theme.background),
                font_family: self.config.ui.family.clone(),
                font_size: self.config.ui.size,
                foreground: theme.foreground,
                info: theme.palette[6],
                muted: theme.muted,
                sidebar: theme.sidebar_background(),
                sidebar_font_family: self.config.sidebar.family.clone(),
                sidebar_font_size: self.config.sidebar.size,
                success: theme.palette[2],
                surface: theme.surface,
                warning: theme.palette[3],
            },
            main,
            theme: json!({
                "accent": hex(self.theme.primary()),
                "active": hex(self.theme.active),
                "added": hex(self.theme.ink(self.theme.palette[2])),
                "background": hex(self.theme.background),
                "danger": hex(self.theme.palette[1]),
                // The uncommitted-work chip's hue, and its pencil's.
                "dirty": hex(self.theme.palette[3]),
                "dirty_ink": hex(self.theme.ink(self.theme.palette[3])),
                "foreground": hex(self.theme.foreground),
                "muted": hex(self.theme.muted),
                "on_accent": hex(self.theme.text_on(self.theme.primary())),
                "on_muted": hex(self.theme.text_on(self.theme.muted)),
                "removed": hex(self.theme.ink(self.theme.palette[1])),
                "sidebar": hex(self.theme.sidebar_background()),
                // The sidebar's font size, as Moonframe names sizes over the
                // UI size its text starts from.
                "sidebar_size": text_step(self.config.sidebar.size, self.config.ui.size),
                "subtext": hex(self.theme.subtext()),
                "success": hex(self.theme.palette[2]),
                "surface": hex(self.theme.surface),
                "status": status_colors(&self.theme),
                // The unread agent dot's, as the window's own rows draw it.
                "unread": hex(self.theme.palette[4]),
                "warning": hex(self.theme.palette[3]),
            }),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

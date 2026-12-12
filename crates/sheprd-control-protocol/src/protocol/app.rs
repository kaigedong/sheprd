//! The app, its windows, and their chrome.
use serde::{Deserialize, Serialize};

mod tour;
mod traces;
pub use tour::TourChapter;
pub use traces::{TaggedHost, TraceFilter, TracePeer, TraceSyncState};

/// What the window shows, picked on the bar. The bar lists them in
/// declaration order, so this order is what users see.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActivityPanel {
    #[default]
    Workspaces,
    Overview,
    PullRequests,
    Issues,
    Tasks,
    Security,
    Automations,
    Bots,
    Ports,
    Usage,
    Traces,
    Memory,
    Library,
}

impl ActivityPanel {
    pub const ALL: &[Self] = &[
        Self::Workspaces,
        Self::Overview,
        Self::PullRequests,
        Self::Issues,
        Self::Tasks,
        Self::Security,
        Self::Automations,
        Self::Bots,
        Self::Ports,
        Self::Usage,
        Self::Traces,
        Self::Memory,
        Self::Library,
    ];

    /// The name the CLI and the preferences file use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Workspaces => "workspaces",
            Self::PullRequests => "pull-requests",
            Self::Issues => "issues",
            Self::Tasks => "tasks",
            Self::Security => "security",
            Self::Automations => "automations",
            Self::Bots => "bots",
            Self::Ports => "ports",
            Self::Usage => "usage",
            Self::Traces => "traces",
            Self::Memory => "memory",
            Self::Library => "library",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|panel| panel.name() == name)
    }
}

/// `on`, `off`, or `toggle`, as several settings accept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    On,
    Off,
    #[default]
    Toggle,
}

impl Switch {
    /// The state after applying this to `current`.
    pub fn apply(self, current: bool) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Toggle => !current,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppOp {
    /// Bring the app and its window forward.
    Focus,
    Hide,
    /// Quit the app; Herdr and its terminals keep running.
    Quit,
    /// Bring the window forward and open or focus the workspace of a
    /// folder, as the palette's Open Project does. `path` is absolute and
    /// canonical, resolved by the caller, and checked again by the app.
    Open {
        path: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WindowOp {
    List,
    /// The alerts the window kept, newest first.
    Alerts,
    /// Another window of the first window's launch target, or of a named
    /// local session.
    New {
        #[serde(default)]
        session: Option<String>,
    },
    Focus,
    Fullscreen {
        switch: Switch,
    },
    /// Reports the window's size, or resizes its content when given one.
    /// GPUI cannot move a window, so there is no position to set.
    Size {
        #[serde(default)]
        size: Option<Size>,
    },
    /// Detach from the selected host; it keeps running.
    Detach,
    Reconnect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum FontSize {
    Larger,
    Smaller,
    /// Back to the size the config file sets.
    Reset,
    Points {
        points: u16,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum UiOp {
    /// Settings pages and row IDs, or navigation to one page.
    Settings {
        page: Option<String>,
    },
    /// Update persistent guidance; both absent clears it. A row ID opens its page.
    Guide {
        text: Option<String>,
        highlight: Option<String>,
    },
    /// Read the app's prepared trace-replication status without starting I/O.
    Traces {},
    TracesFilter {
        filter: TraceFilter,
    },
    Sidebar {
        switch: Switch,
    },
    StatusBar {
        switch: Switch,
    },
    /// The in-window menu bar; refused where the system draws the menus.
    MenuBar {
        switch: Switch,
    },
    FontSize {
        size: FontSize,
    },
    /// Shows an activity bar section.
    Panel {
        panel: ActivityPanel,
    },
    /// The agents panel's coordinator groups, and the one it shows.
    AgentGroups,
    /// Narrows the agents panel to a coordinator group; none lists them all.
    AgentGroup {
        #[serde(default)]
        name: Option<String>,
    },
    /// Opens the welcome tour, at its first chapter or at `chapter`.
    Tour {
        #[serde(default)]
        chapter: Option<TourChapter>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommandOp {
    /// A command by its `[keybindings]` name, as the palette runs it.
    Run { name: String },
}

/// What `status` reports about the running app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub version: String,
    pub protocol: u32,
    pub pid: u32,
    /// Whether pages show in tabs; otherwise they open in the system browser.
    pub browser_tabs: bool,
    pub windows: Vec<WindowInfo>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    pub active: bool,
    pub fullscreen: bool,
    pub width: f32,
    pub height: f32,
    /// The workspace the window shows on its selected host.
    pub workspace: Option<String>,
    pub hosts: Vec<HostInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostInfo {
    pub id: String,
    pub label: String,
    /// "online", "connecting", "reconnecting", "detached", "disabled", ...
    pub status: String,
    pub selected: bool,
    /// Its notifications are muted as a whole.
    #[serde(default)]
    pub muted: bool,
    /// What groups it in the sidebar.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The newer release Sheprd on that machine offers, which `host update`
    /// asks to install: `"newer"` when it does not say which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<String>,
    /// The transport currently used for a remote SSH host, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<HostRouteInfo>,
    /// All known routes for this host, ordered by latency / preference.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<RouteCandidateInfo>,
}

/// The active SSH transport for a host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRouteInfo {
    /// `"lan"`, `"tailscale"`, `"ssh"`, or `"relay"`.
    pub kind: String,
    pub target: String,
    pub auto: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One candidate SSH route discovered or saved for a host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteCandidateInfo {
    /// `"lan"`, `"tailscale"`, `"ssh"`, or `"relay"`.
    pub kind: String,
    pub target: String,
    pub active: bool,
    /// `"reachable"`, `"unreachable"`, `"probing"`, or `"unknown"`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// An alert a window kept, shown or held back. The text is the agent's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertInfo {
    /// The host's label.
    pub host: String,
    /// Whether the agent needs the user, rather than having finished.
    pub needs_attention: bool,
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub pane: Option<String>,
    /// Unix seconds.
    pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reply {
    SettingsTargets {
        pages: Vec<String>,
        rows: Vec<SettingsTarget>,
    },
    Traces {
        peers: Vec<TracePeer>,
        #[serde(default)]
        filter: TraceFilter,
        #[serde(default)]
        hosts: Vec<TaggedHost>,
    },
    Windows {
        windows: Vec<WindowInfo>,
    },
    Alerts {
        alerts: Vec<AlertInfo>,
    },
    Size {
        width: f32,
        height: f32,
    },
    FontSize {
        points: f32,
    },
    AgentGroups {
        current: Option<String>,
        groups: Vec<String>,
    },
}

#[cfg(test)]
mod tests;

/// A stable, discoverable Settings row an agent may point at, without changing it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsTarget {
    pub id: String,
    pub page: String,
    pub title: String,
}

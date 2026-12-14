//! GUI settings. The daemon's own config is read only where the GUI honors a
//! preference the user already expressed there, never written and never used
//! to change daemon behavior. Managed defaults are refreshed from the binary;
//! `config-gpui.local.toml` holds persistent user overrides.
// i18n: migrated
use crate::{
    Result,
    contrast::Contrast,
    keymap::{Binding, DaemonKeys, Keymap, PaneKeys},
};
mod accent;
mod agent_skill;
mod agents_placement;
mod automations;
mod azure;
pub(crate) mod backdrop;
mod bitmap_fonts;
mod boat;
mod boxd;
mod catalog;
pub(crate) mod chat;
mod cjk_fonts;
mod cloud;
mod code;
mod coder;
mod container;
pub(crate) mod corners;
mod daemon;
mod daytona;
mod devices;
mod diagnostic;
mod edge_light;
mod edit;
mod error;
pub(crate) mod favorite_themes;
mod features;
mod files;
mod font_weight;
mod fonts;
mod github;
mod herdr_2;
mod keybindings;
mod layout;
mod locks;
mod machine;
mod notifications;
mod omarchy;
mod opensandbox;
mod option_as_alt;
mod padding;
mod power;
pub(crate) mod preferences;
#[cfg(feature = "reviews")]
mod reviews;
pub(crate) use sheprd_remote_control::app::config as remote;
mod scrollbar;
mod settings;
pub(crate) mod sidebar;
mod sidebar_style;
mod sprites;
pub(crate) mod ssh_hosts;
pub(crate) mod status_bar;
mod status_icons;
mod tab_labels;
pub(crate) mod tab_layout;
#[cfg(any(
    feature = "azure",
    feature = "boat",
    feature = "boxd",
    feature = "coder",
    feature = "container",
    feature = "daytona",
    feature = "opensandbox",
    feature = "sprites"
))]
mod table;
pub(crate) use sidebar_style::parse_hex;
mod theme;
mod undo_close;
mod updates;
pub(crate) mod watch;
mod worktrees;
mod zen;

pub use accent::Accent;
pub(crate) use accent::follow_system as follow_system_accent;
pub use agent_skill::{AgentSkillConfig, SkillInstall};
pub use agents_placement::AgentsPlacement;
pub use automations::AutomationsConfig;
pub use backdrop::{Backdrop, Material};
pub(crate) use catalog::Setting;
pub use chat::{
    ChatAgents, ChatLauncher, ChatLayoutMode, ChatRailMode, ComponentLook, HtmlRender, PiProgram,
};
pub use cloud::CloudConfig;
#[cfg(test)]
use daemon::MAX_DAEMON_CONFIG_BYTES;
pub(crate) use daemon::daemon_config_path;
use daemon::{Daemon, daemon_settings};
use devices::MAX_DEVICES;
pub(crate) use devices::{DeviceSettings, KeybindingSource};
pub use edge_light::EdgeLight;
#[cfg(test)]
use edit::Layer;
pub(crate) use edit::parse_value;
pub(crate) use error::{Error, ThemeParseError};
pub use features::{Feature, Features};
use files::write_config;
pub use font_weight::bold as bold_font_weight;
pub(crate) use fonts::FontFace;
use fonts::FontSettings;
#[cfg(any(test, feature = "integration-test"))]
pub use fonts::symbol_fallbacks;
pub use fonts::{FONT_SIZE_RANGE, FONT_SIZE_STEP, FontConfig};
pub(crate) use github::MAX_ACCOUNTS;
pub use github::{EnterpriseAccount, GitHubAccount, GitHubConfig};
pub(crate) use herdr_2::HERDR_2_SCROLLBACK;
pub use layout::{Density, Layout, LayoutMode, Style};
pub use locks::LocksConfig;
pub use machine::MachineConfig;
pub(crate) use notifications::NotificationDelivery;
pub use notifications::{
    BellConfig, ClipboardToast, ClipboardToastPosition, NotificationConfig, QuietHours,
    SoundConfig, SoundTheme,
};
use notifications::{ClipboardToastSettings, NotificationSettings};
pub use option_as_alt::{OptionAsAlt, OptionKeys};
pub use padding::Padding;
pub(crate) use padding::{Axis, MAX_PADDING, Side, Sides};
pub use power::{Power, StillMotion};
pub use remote::RemoteConfig;
pub(crate) use scrollbar::{ScrollbarGrabWidth, ScrollbarWidth};
use serde::Deserialize;
pub use sheprd_backend::TerminalBackend;
pub use sheprd_orchestrator::azure::Config as AzureDevOpsConfig;
pub use sheprd_orchestrator::gitlab::Config as GitLabConfig;
pub use sheprd_remote::config::AzureConfig;
#[cfg(feature = "azure")]
pub(crate) use sheprd_remote::config::AzureFields;
pub use sheprd_remote::config::BoatConfig;
#[cfg(feature = "boat")]
pub(crate) use sheprd_remote::config::BoatFields;
pub use sheprd_remote::config::BoxdConfig;
#[cfg(feature = "boxd")]
pub(crate) use sheprd_remote::config::BoxdFields;
pub use sheprd_remote::config::CoderConfig;
#[cfg(feature = "coder")]
pub(crate) use sheprd_remote::config::CoderFields;
pub use sheprd_remote::config::ContainerConfig;
#[cfg(feature = "container")]
pub(crate) use sheprd_remote::config::ContainerFields;
pub use sheprd_remote::config::DaytonaConfig;
#[cfg(feature = "daytona")]
pub(crate) use sheprd_remote::config::DaytonaFields;
pub use sheprd_remote::config::OpenSandboxConfig;
#[cfg(feature = "opensandbox")]
pub(crate) use sheprd_remote::config::OpenSandboxFields;
pub use sheprd_remote::config::SpritesConfig;
#[cfg(feature = "sprites")]
pub(crate) use sheprd_remote::config::SpritesFields;
#[cfg(feature = "reviews")]
pub use sheprd_review::ReviewsConfig;
pub(crate) use sidebar::{
    AgentLayout, AgentToken, MAX_ROWS as MAX_SIDEBAR_ROWS, Rows, SidebarConfigError, SidebarLayout,
    SidebarScope, SpaceLayout, SpaceToken, TokenStyle,
};
pub(crate) use sidebar_style::{ChangeCounts, DeviceFooter};
pub use sidebar_style::{SelectMode, SidebarOverrides, SidebarStyle, WorkspaceGroups};
pub use ssh_hosts::SshConfig;
pub use status_bar::StatusBar;
pub use status_icons::StatusIcons;
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};
pub use tab_labels::TabLabels;
pub use tab_layout::TabLayoutMode;
pub use theme::Theme;
pub(crate) use theme::ThemeName;
pub(crate) use theme::mix;
pub use undo_close::UndoCloseTab;
pub use updates::{UpdateChannel, UpdatesConfig};
pub use zen::{Zen, ZenWidth};

const DEFAULT_CONFIG: &str = include_str!("../config-gpui.example.toml");
const MANAGED_HEADER: &str = sheprd_client::settings_files::MANAGED_HEADER;
/// Seeds the overrides file on first launch only.
const LOCAL_CONFIG: &str = sheprd_client::settings_files::OVERRIDES_SEED;

#[derive(Clone, Debug)]
pub struct Config {
    // keep-sorted start
    /// Where the app's own accent color comes from.
    pub accent: Accent,
    /// Snapshot a checkout's files each time one of its agents starts or
    /// finishes a turn, so they can be rolled back.
    pub agent_checkpoints: bool,
    /// Where the managed agent skill may go on its own.
    pub agent_skill: AgentSkillConfig,
    /// Where the sidebar lists agents while `show_agents` is on.
    pub agents_placement: AgentsPlacement,
    /// Periodically fetch remotes and fast-forward the main branch and all
    /// other local branches with a configured upstream when clean and idle.
    pub auto_pull: bool,
    /// Cross-host personal script sync and pinned sidebar droplets.
    pub automations: AutomationsConfig,
    /// What shows behind the main window's terminals and chrome.
    pub azure: AzureConfig,
    /// Where Azure DevOps tokens pasted in the account menu are saved.
    pub azure_devops: AzureDevOpsConfig,
    pub backdrop: Backdrop,
    pub bell: BellConfig,
    pub boat: BoatConfig,
    /// The boxd account whose machines are devices.
    pub boxd: BoxdConfig,
    /// What chats started from the app run with.
    pub chat: chat::ChatConfig,
    /// Only the keys this GUI's own file sets, so Settings can tell an
    /// override from the Herdr value it shadows.
    pub(crate) clipboard_overrides: ClipboardToastSettings,
    pub clipboard_toast: ClipboardToast,
    /// What a new cloud device runs the first time it connects.
    pub cloud: CloudConfig,
    pub code: CodeConfig,
    pub coder: CoderConfig,
    pub confirm_close_pane: bool,
    pub confirm_close_tab: bool,
    /// Whether a workspace close shows its dialog when the check finds no
    /// unpublished work. Uncommitted or unpushed work always asks.
    pub confirm_close_workspace: bool,
    /// How new containers on this computer's Docker or Podman engine are made.
    pub container: ContainerConfig,
    /// How far the app's own marks and labels stand off its chrome.
    pub contrast: Contrast,
    pub daytona: DaytonaConfig,
    /// Per saved device, by catalog profile ID.
    pub(crate) devices: BTreeMap<String, DeviceSettings>,
    pub edge_light: EdgeLight,
    /// A bar on the leading edge of each working, blocked, or done row,
    /// whichever status icons are drawn.
    pub edge_rail: bool,
    /// How the editor starts; the pane's `$VISUAL` or `$EDITOR` when unset.
    pub(crate) editor_command: Option<crate::editor::EditorCommand>,
    /// Themes starred in the Color Scheme picker, which lists them first.
    pub favorite_themes: Vec<String>,
    pub features: Features,
    /// Focus the split terminal pane under the pointer without clicking.
    pub focus_follows_mouse: bool,
    pub github: GitHubConfig,
    /// Where GitLab tokens pasted in the account menu are saved.
    pub gitlab: GitLabConfig,
    /// Lines of output each Herdr 2 terminal keeps to scroll back through.
    pub herdr_2_scrollback: usize,
    /// New tabs run in herdr-core (Herdr 2) rather than Herdr 1, for their
    /// native panes. Off by default while Herdr 1 holds the user's sessions;
    /// without Herdr 1 installed, terminals are Herdr 2's anyway.
    pub herdr_2_terminals: bool,
    /// Font resolution searched for an icon font for the terminal and found
    /// none installed, so Private Use Area glyphs draw as missing-glyph boxes.
    /// Never set when the config names the terminal's `fallback` itself.
    pub(crate) icon_font_missing: bool,
    /// Whether a terminal selection stays highlighted, and readable by
    /// selection tools, after it is copied.
    pub keep_selection_after_copy: bool,
    /// The `[keybindings]` table `keybindings` was built from, kept so a
    /// device's server keys can be layered under the same GUI overrides.
    pub(crate) keybinding_overrides: BTreeMap<String, Binding>,
    pub keybindings: Keymap,
    /// The language the app shows: `system`, or a BCP 47 tag (docs/i18n.md).
    pub language: sheprd_i18n::Language,
    pub layout: Layout,
    pub(crate) link_handlers: crate::link_handlers::Handlers,
    pub(crate) link_plugins: Vec<crate::link_handlers::Plugin>,
    /// Path-scoped tab file locks and automatic agent tool hooks.
    pub locks: LocksConfig,
    /// Lending virtual Macs to the user's other computers, and borrowing.
    pub machine: MachineConfig,
    /// Configured families, sorted, that font resolution found no installed
    /// family for; `diagnostic` reports them.
    pub(crate) missing_fonts: Vec<String>,
    /// The terminal's configured weight, when its family has no face at it.
    pub(crate) missing_weight: Option<font_weight::MissingWeight>,
    pub mods: crate::mods::Config,
    pub(crate) notification_overrides: NotificationSettings,
    pub notifications: NotificationConfig,
    /// Where a link-modifier click on a printed file path opens it.
    pub open_files_in: FileTarget,
    pub open_links_in: LinkTarget,
    /// The self-hosted OpenSandbox server whose sandboxes are devices.
    pub opensandbox: OpenSandboxConfig,
    pub option_as_alt: OptionAsAlt,
    pub palette: crate::palette::PaletteConfig,
    /// The `[pane_keys]` table `keybindings` was built from, for the same
    /// reason.
    pub(crate) pane_keys: PaneKeys,
    pub power: Power,
    pub(crate) px0: crate::px0::Config,
    /// Record each connected host's CPU and memory for the 90 days of history
    /// the Usage section's Machines page shows, keeping hosts sampled even
    /// with `show_system_load` off. Unset, it follows `show_system_load`, so
    /// turning that off still stops all sampling.
    pub record_capacity: bool,
    /// Remote control from a phone, through the `herdr-remote-control` daemon.
    pub remote: RemoteConfig,
    /// Whether a linked worktree whose pull request is merged is removed, and
    /// its workspace closed, without asking. The focused workspace still asks.
    pub remove_merged_worktrees: bool,
    /// Review services (Greptile, a self-hosted reviewer, or any compatible
    /// server) whose findings the chat's right pane shows.
    #[cfg(feature = "reviews")]
    pub reviews: ReviewsConfig,
    pub(crate) scrollbar_grab_width: ScrollbarGrabWidth,
    pub(crate) scrollbar_width: ScrollbarWidth,
    pub show_agents: bool,
    /// The "Agents" title row above the agents list, which also holds the sort
    /// toggle. The sort then follows Herdr's `ui.agent_panel_sort` unless it
    /// was toggled earlier, unless a plugin sets the agent view, which keeps the
    /// header visible. Set in Settings > Sidebar or with
    /// `sheprd config set show_agents_header false`.
    pub show_agents_header: bool,
    /// The right-hand panel of changed files, beside the terminals.
    pub show_changes_panel: bool,
    /// The mark before a device's name in the sidebar, in the layouts that
    /// draw one: where the device runs and how it is reached.
    pub show_device_icons: bool,
    /// The selected host's home disk space in the status bar. Off by default.
    pub show_disk_space: bool,
    /// The selected host's GPU and video memory in the status bar. Off by
    /// default; see [`Self::gpu_sampled`].
    pub show_gpu_load: bool,
    /// Ports each workspace listens on, in the sidebar and the status bar.
    pub show_listening_ports: bool,
    pub show_menu_bar: bool,
    /// Latency and loss from this machine, by timed TCP connects, in the status bar.
    pub show_network_quality: bool,
    /// The repository owner's avatar, or the GitHub mark, before a space's name.
    pub show_repository_icons: bool,
    /// Each host's home disk space on a sidebar line under its load. Off by
    /// default.
    pub show_sidebar_disk_space: bool,
    /// Each host's GPU and video memory on a sidebar line under its CPU and
    /// memory. Off by default; see [`Self::gpu_sampled`].
    pub show_sidebar_gpu_load: bool,
    /// The search field at the top of the sidebar's spaces list.
    pub show_sidebar_search: bool,
    /// CPU and memory of the selected host in the status bar.
    pub show_system_load: bool,
    /// Draw minimize, maximize, and close buttons in the menu bar on Linux.
    /// When true the window needs no title bar from the window manager.
    pub show_window_controls: bool,
    pub sidebar: FontConfig,
    /// Daemon sidebar rows, falling back to defaults when invalid.
    pub sidebar_layout: SidebarLayout,
    /// How the Moonframe sidebar shows each host's load: shares beside its
    /// name, or lines under it with the sparklines and meters. Compact by
    /// default.
    pub sidebar_load: status_bar::Detail,
    /// Spacing overrides, host colours, and selection marking for the sidebar.
    pub sidebar_style: SidebarStyle,
    /// Wheel scrollback draws panes between rows, following the OS deltas.
    pub smooth_scroll: bool,
    /// How loud agent notification sounds play.
    pub sound: SoundConfig,
    /// The Fly Sprites account whose sprites are devices.
    pub sprites: SpritesConfig,
    /// SSH hosts whose host keys the user chose not to verify.
    pub ssh: SshConfig,
    /// Which status bar items show, and how compactly.
    pub status_bar: StatusBar,
    /// The set agent status is drawn with.
    pub status_icons: StatusIcons,
    /// Which suggestions the app offers outside any prompt.
    pub suggestions: crate::suggestions::SuggestionsConfig,
    /// What a tab with no name of its own is called.
    pub tab_labels: TabLabels,
    /// How tab strips draw their tabs, from View > Tab Layout.
    pub tab_layout: TabLayoutMode,
    pub tabs: FontConfig,
    pub terminal: FontConfig,
    pub terminal_backend: TerminalBackend,
    /// Blank space around every terminal's cells.
    pub terminal_padding: Padding,
    pub theme: String,
    pub ui: FontConfig,
    pub undo_close_tab: UndoCloseTab,
    /// Keys the file names that this build does not know, sorted. They are
    /// ignored, as Herdr ignores its own, so a config written by a newer
    /// build or with a typo still loads; `diagnostic` reports them.
    pub unknown_keys: Vec<String>,
    /// Which releases the in-app updater offers.
    pub updates: UpdatesConfig,
    pub usage: crate::usage::UsageConfig,
    /// Prefer XWayland for embedded browser tabs at Linux startup.
    pub use_xwayland: bool,
    /// How linked worktrees are marked apart from their main checkout.
    pub worktrees: crate::worktree_identity::Worktrees,
    /// What Toggle Zen Mode does beyond hiding the chrome.
    pub zen: Zen,
    // keep-sorted end
}

/// Where a link-modifier click on a terminal's web link opens it. Holding
/// Alt (Option on macOS) as well opens it in the other one.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum LinkTarget {
    #[default]
    System,
    /// A browser tab in the workspace, where the build can show pages.
    BrowserTab,
}

/// VS Code as a tab of a space's editor groups, served by
/// `code serve-web`. Each space that shows it gets
/// its own page, which starts at the server's address and then goes
/// wherever it navigates.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CodeConfig {
    /// Where the server comes from. Unset, it is `address` when `url` is
    /// set, as before there was a choice, else `start` once VS Code is found.
    pub(crate) mode: Option<CodeMode>,
    /// The server to use in `address` mode. `None` leaves the panel empty,
    /// with a hint to set it.
    pub(crate) url: Option<crate::browser::WebUrl>,
    /// The port of the server the app starts, picked once and kept: VS Code
    /// keeps its settings in the storage of the page's origin.
    pub(crate) port: Option<std::num::NonZeroU16>,
    /// The user accepted VS Code's server license in the app. Until then
    /// the app starts nothing, since it would accept it for them.
    pub(crate) license_accepted: bool,
    /// A file holding `url`'s connection token, such as the
    /// `~/.vscode/cli/serve-web-token` that `code serve-web` keeps, so the
    /// token stays out of this file. Read at load.
    pub(crate) token_file: Option<PathBuf>,
    #[serde(skip)]
    pub(crate) file_token: code::FileToken,
}

/// Where VS Code tabs' server comes from.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CodeMode {
    /// The app starts `code serve-web` itself.
    Start,
    /// A server the user runs, at `url`.
    Address,
}

/// One change to the `[code]` table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CodeEdit {
    /// Sets the address, or removes it with `None`.
    Url(Option<crate::browser::WebUrl>),
    Mode(CodeMode),
    Port(std::num::NonZeroU16),
    AcceptLicense,
}
/// Where a clicked file path opens. Alt-click (Option on macOS) opens it in
/// the other one.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FileTarget {
    /// The terminal editor, in a pane beside the one that printed the path.
    /// Folders, images, and PDFs still open in the system's application.
    #[default]
    Editor,
    /// The system's default application.
    System,
}

impl Default for Config {
    fn default() -> Self {
        let fonts::DefaultFonts {
            monospace,
            sans: ui,
            ..
        } = fonts::PLATFORM_FONTS;
        let font = |family: &str, size| FontConfig {
            family: family.into(),
            size,
            fallbacks: None,
            line_height_multiple: None,
            weight: gpui::FontWeight::NORMAL,
        };
        Self {
            // keep-sorted start
            accent: Accent::default(),
            agent_checkpoints: true,
            agent_skill: AgentSkillConfig::default(),
            agents_placement: AgentsPlacement::default(),
            auto_pull: false,
            automations: AutomationsConfig::default(),
            azure: AzureConfig::default(),
            azure_devops: AzureDevOpsConfig::default(),
            backdrop: Backdrop::default(),
            bell: BellConfig::default(),
            boat: BoatConfig::default(),
            boxd: BoxdConfig::default(),
            chat: chat::ChatConfig::default(),
            clipboard_overrides: ClipboardToastSettings::default(),
            clipboard_toast: ClipboardToast::default(),
            cloud: CloudConfig::default(),
            code: CodeConfig::default(),
            coder: CoderConfig::default(),
            confirm_close_pane: true,
            confirm_close_tab: true,
            confirm_close_workspace: true,
            container: ContainerConfig::default(),
            contrast: Contrast::default(),
            daytona: DaytonaConfig::default(),
            devices: BTreeMap::new(),
            edge_light: EdgeLight::default(),
            edge_rail: false,
            editor_command: None,
            favorite_themes: Vec::new(),
            features: Features::default(),
            focus_follows_mouse: true,
            github: GitHubConfig::default(),
            gitlab: GitLabConfig::default(),
            herdr_2_scrollback: HERDR_2_SCROLLBACK,
            herdr_2_terminals: false,
            icon_font_missing: false,
            keep_selection_after_copy: true,
            keybinding_overrides: BTreeMap::new(),
            keybindings: Keymap::default(),
            language: sheprd_i18n::Language::default(),
            layout: Layout::default(),
            link_handlers: crate::link_handlers::Handlers::default(),
            link_plugins: Vec::new(),
            locks: LocksConfig::default(),
            machine: MachineConfig::default(),
            missing_fonts: Vec::new(),
            missing_weight: None,
            mods: crate::mods::Config::default(),
            notification_overrides: NotificationSettings::default(),
            notifications: NotificationConfig::default(),
            open_files_in: FileTarget::default(),
            open_links_in: LinkTarget::default(),
            opensandbox: OpenSandboxConfig::default(),
            option_as_alt: OptionAsAlt::default(),
            palette: crate::palette::PaletteConfig::default(),
            pane_keys: PaneKeys::new(),
            power: Power::default(),
            px0: crate::px0::Config::default(),
            record_capacity: true,
            remote: RemoteConfig::default(),
            remove_merged_worktrees: false,
            #[cfg(feature = "reviews")]
            reviews: ReviewsConfig::default(),
            scrollbar_grab_width: ScrollbarGrabWidth::default(),
            scrollbar_width: ScrollbarWidth::default(),
            show_agents: true,
            show_agents_header: true,
            show_changes_panel: false,
            show_device_icons: true,
            show_disk_space: false,
            show_gpu_load: false,
            show_listening_ports: true,
            show_menu_bar: true,
            show_network_quality: false,
            show_repository_icons: true,
            show_sidebar_disk_space: false,
            show_sidebar_gpu_load: false,
            show_sidebar_search: true,
            show_system_load: true,
            show_window_controls: cfg!(target_os = "linux"),
            sidebar: font(monospace, 12.0),
            sidebar_layout: SidebarLayout::default(),
            sidebar_load: status_bar::Detail::Compact,
            sidebar_style: SidebarStyle::default(),
            smooth_scroll: true,
            sound: SoundConfig::default(),
            sprites: SpritesConfig::default(),
            ssh: SshConfig::default(),
            status_bar: StatusBar::default(),
            status_icons: StatusIcons::default(),
            suggestions: crate::suggestions::SuggestionsConfig::default(),
            tab_labels: TabLabels::default(),
            tab_layout: TabLayoutMode::default(),
            // Tabs are terminal chrome, so they read in the monospace face the
            // sidebar and terminal use, as they do in the reference UI.
            tabs: font(monospace, 12.0),
            terminal: font(monospace, 14.0),
            terminal_backend: TerminalBackend::Herdr,
            terminal_padding: Padding::default(),
            theme: "Default".into(), // i18n: data
            ui: font(ui, 12.0),
            undo_close_tab: UndoCloseTab::default(),
            unknown_keys: Vec::new(),
            updates: UpdatesConfig::default(),
            usage: crate::usage::UsageConfig::default(),
            use_xwayland: false,
            worktrees: crate::worktree_identity::Worktrees::default(),
            zen: Zen::default(),
            // keep-sorted end
        }
    }
}

use settings::Settings;

/// Windows sets `USERPROFILE` rather than `HOME`, and upstream Herdr reads both.
pub(crate) fn home() -> Result<PathBuf> {
    sheprd_client::local_path::home_dir().ok_or(crate::Error::MissingHome)
}

/// The directory holding `sheprd` (and sibling `herdr`) configuration
/// directories, including the login shell's `XDG_CONFIG_HOME` for a launch
/// that did not inherit it.
fn config_root() -> Result<PathBuf> {
    use sheprd_client::local_path::PathError;
    sheprd_client::local_path::config_root().map_err(|error| match error {
        PathError::MissingHome => crate::Error::MissingHome,
        PathError::RelativeConfigRoot => crate::Error::RelativeConfigRoot,
    })
}

/// Sheprd's own configuration directory (`<config_root>/sheprd`).
fn config_dir() -> Result<PathBuf> {
    Ok(config_root()?.join(sheprd_client::local_path::CONFIG_DIR_NAME))
}

impl Config {
    /// Whether hosts' GPUs are read: while the status bar or the sidebar
    /// shows them. The Overview and Devices pages then show them too; with
    /// both off no GPU tool runs on any host.
    pub(crate) fn gpu_sampled(&self) -> bool {
        self.show_gpu_load || self.show_sidebar_gpu_load
    }

    /// Whether hosts' home disk space is shown in the status bar or sidebar,
    /// so system load stays sampled even with CPU and memory hidden.
    pub(crate) fn disk_shown(&self) -> bool {
        self.show_disk_space || self.show_sidebar_disk_space
    }

    /// The provider tables `herdr-remote` reads, from a full load.
    pub(crate) fn load_remote()
    -> std::result::Result<sheprd_remote::config::Sections, sheprd_remote::config::LoadError> {
        let config = Self::load()?;
        Ok(sheprd_remote::config::Sections {
            azure: config.azure,
            boat: config.boat,
            boxd: config.boxd,
            coder: config.coder,
            container: config.container,
            daytona: config.daytona,
            opensandbox: config.opensandbox,
            sprites: config.sprites,
        })
    }

    pub fn path() -> Result<PathBuf> {
        Ok(config_dir()?.join("config-gpui.toml"))
    }

    /// Where mods live, one folder each (`docs/mods-plan.md`). Kept under
    /// `gpui-mods` so it does not collide with Moonframe's `mods/` folder.
    pub fn mods_dir() -> Result<PathBuf> {
        Ok(config_dir()?.join("gpui-mods"))
    }

    pub fn local_path() -> Result<PathBuf> {
        Ok(Self::path()?.with_extension("local.toml"))
    }

    pub fn load() -> Result<Self> {
        Self::load_path(
            &Self::path()?,
            &daemon_config_path(sheprd_client::local_var),
        )
    }

    /// First-frame settings only: no lock, migration, writes, or fsync. The
    /// background load performs maintenance after the window has appeared.
    pub(crate) fn load_startup() -> Result<Self> {
        Self::load_startup_path(
            &Self::path()?,
            &daemon_config_path(sheprd_client::local_var),
        )
    }

    fn load_startup_path(path: &Path, daemon: &Path) -> Result<Self> {
        let (text, source) = Self::overrides_text(path)?;
        Self::parse_layers([DEFAULT_CONFIG, &text], &daemon_settings(daemon))
            .map_err(|error| error.at_path(&source))
            .map(|config| config.with_desktop_defaults(&text).with_code_token())
    }

    /// `daemon` is the herdr config whose settings this GUI also honors. It is
    /// read for those keys alone and never written; a missing one is normal.
    fn load_path(path: &Path, daemon: &Path) -> Result<Self> {
        let base = daemon_settings(daemon);
        let (_lock, local) = Self::prepare_files(path)?;
        let text = fs::read_to_string(&local)
            .map_err(|error| crate::Error::from(error).at_path(&local))?;
        // Validate the override independently so bad types/unknown keys cannot
        // disappear inside the merge. Empty arrays explicitly replace defaults.
        Self::parse_over(&text, &base).map_err(|error| error.at_path(&local))?;
        Self::parse_layers([DEFAULT_CONFIG, &text], &base)
            .map_err(|error| error.at_path(&local))
            .map(|config| config.with_desktop_defaults(&text).with_code_token())
    }

    fn with_code_token(mut self) -> Self {
        self.code.read_token_file(home().ok().as_deref());
        self
    }

    /// Without a home directory there are no desktop defaults to detect.
    /// Tests use a temporary home to avoid picking up the host desktop.
    fn with_desktop_defaults(mut self, overrides: &str) -> Self {
        if !cfg!(test)
            && let Ok(home) = home()
        {
            self.follow_omarchy(overrides, &home);
        }
        self
    }

    /// The GUI file on its own, with nothing layered under it: the shape the
    /// tests below read, since loading also consults the daemon's config.
    #[cfg(test)]
    fn parse(text: &str) -> Result<Self> {
        Self::parse_over(text, &Daemon::default())
    }

    /// `base` is what the daemon's own config asked for, which every key this
    /// file names overrides.
    fn parse_over(text: &str, base: &Daemon) -> Result<Self> {
        Self::parse_layers([text], base)
    }

    /// The files layered as loading layers them, later ones over earlier.
    fn merged<'a>(texts: impl IntoIterator<Item = &'a str>) -> Result<toml::Value> {
        let mut builder = config_loader::Config::builder();
        for text in texts {
            builder = builder.add_source(config_loader::File::from_str(
                text,
                config_loader::FileFormat::Toml,
            ));
        }
        let loaded = builder.build()?;
        // Config's typed deserializer coerces strings/numbers. Preserve TOML
        // types so existing strict font and theme validation remains intact.
        Ok(loaded.try_deserialize()?)
    }

    fn parse_layers<'a>(texts: impl IntoIterator<Item = &'a str>, base: &Daemon) -> Result<Self> {
        let mut value = Self::merged(texts)?;
        features::rename_legacy_keys(&mut value);
        let mut unknown_keys = Vec::new();
        let mut settings: Settings = serde_ignored::deserialize(value, |path| {
            unknown_keys.push(path.to_string());
        })?;
        settings.keybindings.retain(|name, _| {
            let known = crate::controls::COMMANDS
                .iter()
                .any(|info| info.name == name);
            if !known {
                unknown_keys.push(format!("keybindings.{name}"));
            }
            known
        });
        unknown_keys.extend(settings.usage.retain_known());
        // Only catalog profile IDs name a device; anything else is ignored
        // and reported like any other unknown key.
        settings.devices.retain(|id, _| {
            let known = sheprd_client::valid_profile_id(id);
            if !known {
                unknown_keys.push(format!("devices.{id}"));
            }
            known
        });
        // Only the terminal grid takes a line height or weight. The other
        // faces draw fixed chrome whose emphasis sets its own weights, so
        // there both are ignored like any other unknown key.
        unknown_keys.extend(
            [
                ("sidebar", &mut settings.sidebar.font),
                ("tabs", &mut settings.tabs),
                ("ui", &mut settings.ui),
            ]
            .into_iter()
            .flat_map(|(name, face)| face.reject_terminal_keys(name)),
        );
        // Unknown keys are ignored, but a credential pasted into the file,
        // `[github]` or one of its accounts, is refused so it is noticed and
        // removed rather than left on disk.
        if let Some(name) = ["client_secret", "private_key", "token"]
            .into_iter()
            .find(|name| {
                unknown_keys.iter().any(|key| {
                    key.strip_prefix("github.")
                        .is_some_and(|rest| rest.rsplit('.').next() == Some(*name))
                })
            })
        {
            return Err(crate::Error::GitHubSecretInConfig(name));
        }
        // A newer build may keep more accounts or owners than this one.
        unknown_keys.extend(settings.github.limit_accounts());
        unknown_keys.extend(settings.cloud.retain_known());
        unknown_keys.sort();
        unknown_keys.dedup();
        let mut config = Self {
            unknown_keys,
            ..Self::default()
        };
        settings.github.client_id_with_override(None)?;
        settings.github.check_accounts()?;
        config.github = settings.github;
        config.azure_devops = settings.azure_devops;
        config.gitlab = settings.gitlab;
        #[cfg(feature = "reviews")]
        {
            let reviews = settings.reviews.take().unwrap_or_else(|| {
                settings
                    .greptile
                    .take()
                    .map(sheprd_review::LegacyGreptileConfig::into_reviews)
                    .unwrap_or_default()
            });
            reviews.check()?;
            config.reviews = reviews;
        }
        #[cfg(feature = "azure")]
        settings.azure.check()?;
        config.azure = settings.azure;
        #[cfg(feature = "boat")]
        settings.boat.settings_with(|_| None)?;
        config.boat = settings.boat;
        #[cfg(feature = "boxd")]
        settings.boxd.settings_with(|_| None)?;
        config.boxd = settings.boxd;
        settings.chat.check()?;
        config.chat = settings.chat;
        settings.cloud.check()?;
        config.cloud = settings.cloud;
        // Check what the file says so a bad value is reported at load; the
        // environment may still fill or override keys when Coder is used.
        #[cfg(feature = "coder")]
        settings.coder.check()?;
        config.coder = settings.coder;
        #[cfg(feature = "container")]
        settings.container.settings()?;
        config.container = settings.container;
        #[cfg(feature = "daytona")]
        settings.daytona.settings_with(|_| None)?;
        config.daytona = settings.daytona;
        #[cfg(feature = "opensandbox")]
        settings.opensandbox.settings_with(|_| None)?;
        config.opensandbox = settings.opensandbox;
        #[cfg(feature = "sprites")]
        settings.sprites.settings_with(|_| None)?;
        config.sprites = settings.sprites;
        config.favorite_themes = settings.favorite_themes;
        // A hand-edited list may name a theme twice; it is starred once.
        let mut starred = std::collections::HashSet::new();
        config
            .favorite_themes
            .retain(|name| starred.insert(name.clone()));
        config.features = settings.features;
        config.notification_overrides = settings.notifications.with_legacy(base.legacy_delivery);
        config.notifications = notifications::resolve(&config.notification_overrides);
        config.clipboard_overrides = settings.clipboard_toast;
        config.clipboard_toast = settings.clipboard_toast.resolve(base.clipboard_toast);
        config.bell = settings.bell;
        config.sound = settings.sound;
        config.updates = settings.updates;
        config.sidebar_layout = base.sidebar_layout.clone();
        let (padding_x, padding_y) = settings.terminal.take_padding();
        config.terminal_padding = Padding::resolve(
            padding_x.as_ref(),
            padding_y.as_ref(),
            settings.layout.legacy_sidebar_gap,
        )?;
        config.layout = settings.layout;
        config.language = settings.language.unwrap_or_default();
        config.sidebar_style = settings.sidebar.style()?;
        config.automations = settings.automations;
        config.keybindings =
            Keymap::with_overrides(&settings.keybindings, &settings.pane_keys, &base.keys)?;
        config.keybinding_overrides = settings.keybindings;
        config.pane_keys = settings.pane_keys;
        if settings.devices.len() > MAX_DEVICES {
            return Err(Error::TooManyDevices(MAX_DEVICES).into());
        }
        for (id, device) in &settings.devices {
            device.validate(id)?;
        }
        config.devices = settings.devices;
        settings.palette.validate()?;
        config.palette = settings.palette;
        if let Some(theme) = settings.theme {
            if theme.trim().is_empty() {
                return Err(Error::EmptyTheme.into());
            }
            ThemeName::parse(&theme)?;
            config.theme = theme;
        }
        // keep-sorted start
        config.agent_checkpoints = settings.agent_checkpoints.unwrap_or(true);
        config.auto_pull = settings.auto_pull.unwrap_or(false);
        config.confirm_close_pane = settings.confirm_close_pane.unwrap_or(true);
        config.confirm_close_tab = settings.confirm_close_tab.unwrap_or(true);
        config.confirm_close_workspace = settings.confirm_close_workspace.unwrap_or(true);
        config.focus_follows_mouse = settings.focus_follows_mouse.unwrap_or(true);
        config.record_capacity = settings
            .record_capacity
            .or(settings.show_system_load)
            .unwrap_or(true);
        config.remove_merged_worktrees = settings.remove_merged_worktrees.unwrap_or(false);
        config.scrollbar_grab_width = settings.scrollbar_grab_width;
        config.scrollbar_width = settings.scrollbar_width;
        config.show_agents = settings.show_agents.unwrap_or(true);
        config.show_agents_header = settings.show_agents_header.unwrap_or(true);
        config.show_changes_panel = settings.show_changes_panel.unwrap_or(false);
        config.show_device_icons = settings.show_device_icons.unwrap_or(true);
        config.show_disk_space = settings.show_disk_space.unwrap_or(false);
        config.show_gpu_load = settings.show_gpu_load.unwrap_or(false);
        config.show_listening_ports = settings.show_listening_ports.unwrap_or(true);
        config.show_menu_bar = settings.show_menu_bar.unwrap_or(true);
        config.show_network_quality = settings.show_network_quality.unwrap_or(false);
        config.show_repository_icons = settings.show_repository_icons.unwrap_or(true);
        config.show_sidebar_disk_space = settings.show_sidebar_disk_space.unwrap_or(false);
        config.show_sidebar_gpu_load = settings.show_sidebar_gpu_load.unwrap_or(false);
        config.show_sidebar_search = settings.show_sidebar_search.unwrap_or(true);
        config.show_system_load = settings.show_system_load.unwrap_or(true);
        config.show_window_controls = settings
            .show_window_controls
            .unwrap_or(cfg!(target_os = "linux"));
        config.sidebar_load = settings.sidebar_load.unwrap_or(status_bar::Detail::Compact);
        config.smooth_scroll = settings.smooth_scroll.unwrap_or(true);
        // keep-sorted end
        settings.mods.validate()?;
        config.mods = settings.mods;
        config.status_bar = settings.status_bar;
        config.suggestions = settings.suggestions;
        config.tab_labels = settings.tab_labels;
        config.tab_layout = settings.tab_layout;
        settings.ssh.check()?;
        config.ssh = settings.ssh;
        let (status_icons, legacy_rail) = status_icons::SavedIcons::resolve(settings.status_icons);
        config.status_icons = status_icons;
        config.edge_light = settings.edge_light;
        config.power = settings.power;
        config.edge_rail = settings.edge_rail.unwrap_or(legacy_rail);
        config.zen = settings.zen.try_into()?;
        config.undo_close_tab = settings.undo_close_tab.try_into()?;
        config.worktrees = settings.worktrees.resolve()?;
        settings.backdrop.validate()?;
        config.backdrop = settings.backdrop;
        config.accent = settings.accent;
        config.contrast = settings.contrast;
        config.agents_placement = settings.agents_placement;
        config.agent_skill = settings.agent_skill;
        config.usage = settings.usage;
        config.use_xwayland = settings.use_xwayland;
        config.option_as_alt = settings.option_as_alt;
        config.open_links_in = settings.open_links_in;
        config.link_handlers = crate::link_handlers::Handlers::compile(settings.link_handlers)?;
        crate::link_handlers::validate_plugins(&settings.link_plugins)?;
        config.link_plugins = settings.link_plugins;
        config.locks = settings.locks.resolved();
        config.machine = settings.machine;
        config.code = settings.code;
        settings.px0.check()?;
        config.px0 = settings.px0;
        settings.remote.check()?;
        config.remote = settings.remote;
        config.open_files_in = settings.open_files_in;
        config.editor_command = settings.editor_command;
        config.keep_selection_after_copy = settings.keep_selection_after_copy.unwrap_or(true);
        config.terminal_backend = TerminalBackend::selected(
            settings.terminal_backend,
            settings.herdr_2_terminals.unwrap_or(false),
            cfg!(feature = "tmux"),
        );
        config.herdr_2_terminals = config.terminal_backend == TerminalBackend::Core;
        config.herdr_2_scrollback = herdr_2::scrollback(settings.herdr_2_scrollback);
        for (name, font, settings) in [
            ("sidebar", &mut config.sidebar, settings.sidebar.font),
            ("tabs", &mut config.tabs, settings.tabs),
            ("terminal", &mut config.terminal, settings.terminal),
            ("ui", &mut config.ui, settings.ui),
        ] {
            settings.apply(name, font)?;
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests;

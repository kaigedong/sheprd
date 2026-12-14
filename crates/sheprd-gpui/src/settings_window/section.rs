//! The Settings panes (macOS-style sidebar destinations) and the leaf
//! sections (pages and drill-down sub-pages) they organize.
// i18n: migrated
use crate::i18n;

/// One top-level destination in the Settings sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    General,
    Appearance,
    Workspace,
    Agents,
    Code,
    #[cfg(feature = "mcp")]
    Mcp,
    Providers,
    Notifications,
    Sound,
    #[cfg(feature = "cloud")]
    Cloud,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Machines,
    Remote,
    Fleet,
    Labs,
    Configuration,
}

impl Pane {
    /// Sidebar order: grouped into four logical clusters separated by subtle
    /// dividers (Core, Agents & Tools, Machines & Remote, System).
    pub(super) const ALL: &[Self] = &[
        Self::General,
        Self::Appearance,
        Self::Workspace,
        Self::Agents,
        Self::Code,
        #[cfg(feature = "mcp")]
        Self::Mcp,
        Self::Providers,
        Self::Notifications,
        Self::Sound,
        #[cfg(feature = "cloud")]
        Self::Cloud,
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Self::Machines,
        Self::Remote,
        Self::Fleet,
        Self::Labs,
        Self::Configuration,
    ];

    /// The leaf page shown when clicking this pane directly.
    pub(super) const fn root(self) -> Section {
        match self {
            Self::General => Section::General,
            Self::Appearance => Section::Theme,
            Self::Workspace => Section::Sidebar,
            Self::Agents => Section::Chat,
            Self::Code => Section::Code,
            #[cfg(feature = "mcp")]
            Self::Mcp => Section::Mcp,
            Self::Providers => Section::Providers,
            Self::Notifications => Section::Notifications,
            Self::Sound => Section::Sound,
            #[cfg(feature = "cloud")]
            Self::Cloud => Section::CloudDevices,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => Section::Machines,
            Self::Remote => Section::RemoteControl,
            Self::Fleet => Section::Fleet,
            Self::Labs => Section::Labs,
            Self::Configuration => Section::Configuration,
        }
    }

    /// Logical sidebar cluster (0..=3); a thin divider renders when the
    /// cluster changes between consecutive panes.
    pub(super) const fn cluster(self) -> u8 {
        match self {
            Self::General | Self::Appearance | Self::Workspace => 0,
            #[cfg(feature = "mcp")]
            Self::Mcp => 1,
            Self::Agents | Self::Code | Self::Providers | Self::Notifications | Self::Sound => 1,
            #[cfg(feature = "cloud")]
            Self::Cloud => 2,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => 2,
            Self::Remote | Self::Fleet => 2,
            Self::Labs | Self::Configuration => 3,
        }
    }

    pub(super) fn label(self) -> String {
        i18n::message(self.message(), &[])
    }

    pub(super) const fn message(self) -> &'static str {
        match self {
            Self::General => "settings-section-general",
            Self::Appearance => "settings-pane-appearance",
            Self::Workspace => "settings-pane-workspace",
            Self::Agents => "settings-pane-agents",
            Self::Code => "settings-pane-code",
            #[cfg(feature = "mcp")]
            Self::Mcp => "settings-section-mcp",
            Self::Providers => "settings-section-providers",
            Self::Notifications => "settings-section-notifications",
            Self::Sound => "settings-section-sound",
            #[cfg(feature = "cloud")]
            Self::Cloud => "settings-section-cloud-devices",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => "settings-section-machines",
            Self::Remote => "settings-section-remote-control",
            Self::Fleet => "settings-fleet-section",
            Self::Labs => "settings-section-labs",
            Self::Configuration => "settings-section-configuration",
        }
    }

    pub(super) const fn icon(self) -> &'static str {
        match self {
            Self::General => "icons/settings.svg",
            Self::Appearance => "icons/theme.svg",
            Self::Workspace => "icons/panel-left.svg",
            Self::Agents => "icons/chat.svg",
            Self::Code => "icons/vscode.svg",
            #[cfg(feature = "mcp")]
            Self::Mcp => "icons/link.svg",
            Self::Providers => "icons/plug.svg",
            Self::Notifications => "icons/bell.svg",
            Self::Sound => "icons/waveform.svg",
            #[cfg(feature = "cloud")]
            Self::Cloud => "icons/globe.svg",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => "icons/computer.svg",
            Self::Remote => "icons/phone.svg",
            Self::Fleet => "icons/link.svg",
            Self::Labs => "icons/sparkles.svg",
            Self::Configuration => "icons/file.svg",
        }
    }

    /// macOS-inspired saturated squircle fill color for this pane's icon badge.
    pub(super) const fn squircle_color(self) -> u32 {
        match self {
            Self::General => 0x6e6e73,
            Self::Appearance => 0x9b51e0,
            Self::Workspace => 0x0a84ff,
            Self::Agents => 0x5e5ce6,
            Self::Code => 0x0284c7,
            #[cfg(feature = "mcp")]
            Self::Mcp => 0x0e7490,
            Self::Providers => 0x059669,
            Self::Notifications => 0xe11d48,
            Self::Sound => 0x0d9488,
            #[cfg(feature = "cloud")]
            Self::Cloud => 0xea580c,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => 0x0891b2,
            Self::Remote => 0x16a34a,
            Self::Fleet => 0x7c3aed,
            Self::Labs => 0xd97706,
            Self::Configuration => 0x475569,
        }
    }

    pub(super) fn selector(self) -> String {
        self.root().selector()
    }

    /// Child index in `#settings-sections`, accounting for inter-cluster
    /// divider elements so `scroll_to_item` lands directly on this pane.
    pub(super) fn nav_item(self) -> usize {
        let mut item = 0;
        let mut prev_cluster = None;
        for &pane in Self::ALL {
            if let Some(prev) = prev_cluster
                && prev != pane.cluster()
            {
                item += 1;
            }
            if pane == self {
                return item;
            }
            item += 1;
            prev_cluster = Some(pane.cluster());
        }
        item
    }
}

/// One addressable Settings page or drill-down sub-page. Every existing page
/// stays directly addressable by CLI (`sheprd ui settings <name>`), agent
/// guidance, and search while the sidebar presents the consolidated panes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Section {
    General,
    #[default]
    Theme,
    Fonts,
    Sidebar,
    Tabs,
    StatusBar,
    Indicators,
    Chat,
    Voice,
    TextShortcuts,
    Code,
    Integrations,
    Plugins,
    #[cfg(feature = "mcp")]
    Mcp,
    Providers,
    Notifications,
    Sound,
    #[cfg(feature = "cloud")]
    CloudDevices,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Machines,
    RemoteControl,
    ServerDeploy,
    Fleet,
    Labs,
    Configuration,
}

impl Section {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Fleet => "fleet",
            Self::ServerDeploy => "server-deploy",
            Self::Tabs => "tabs",
            Self::TextShortcuts => "text-shortcuts",
            _ => self
                .message()
                .strip_prefix("settings-section-")
                .unwrap_or(self.message()),
        }
    }

    /// Every addressable Settings page, grouped under its owning [`Pane`].
    pub(super) const ALL: &[Self] = &[
        Self::General,
        Self::Theme,
        Self::Fonts,
        Self::Sidebar,
        Self::Tabs,
        Self::StatusBar,
        Self::Indicators,
        Self::Chat,
        Self::Voice,
        Self::TextShortcuts,
        Self::Code,
        Self::Integrations,
        Self::Plugins,
        #[cfg(feature = "mcp")]
        Self::Mcp,
        Self::Providers,
        Self::Notifications,
        Self::Sound,
        #[cfg(feature = "cloud")]
        Self::CloudDevices,
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Self::Machines,
        Self::RemoteControl,
        Self::ServerDeploy,
        Self::Fleet,
        Self::Labs,
        Self::Configuration,
    ];

    /// The top-level sidebar [`Pane`] that owns this section.
    pub(super) const fn pane(self) -> Pane {
        match self {
            Self::General => Pane::General,
            Self::Theme | Self::Fonts => Pane::Appearance,
            Self::Sidebar | Self::Tabs | Self::StatusBar | Self::Indicators => Pane::Workspace,
            Self::Chat | Self::Voice | Self::TextShortcuts => Pane::Agents,
            Self::Code | Self::Integrations | Self::Plugins => Pane::Code,
            #[cfg(feature = "mcp")]
            Self::Mcp => Pane::Mcp,
            Self::Providers => Pane::Providers,
            Self::Notifications => Pane::Notifications,
            Self::Sound => Pane::Sound,
            #[cfg(feature = "cloud")]
            Self::CloudDevices => Pane::Cloud,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => Pane::Machines,
            Self::RemoteControl | Self::ServerDeploy => Pane::Remote,
            Self::Fleet => Pane::Fleet,
            Self::Labs => Pane::Labs,
            Self::Configuration => Pane::Configuration,
        }
    }

    /// Whether this section is the root view of its owning sidebar [`Pane`].
    pub(super) fn is_pane_root(self) -> bool {
        self.pane().root() == self
    }

    pub(super) fn label(self) -> String {
        i18n::message(self.message(), &[])
    }

    /// The message naming the page, which search also matches.
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Theme => "settings-section-theme",
            Self::Sidebar => "settings-section-sidebar",
            Self::Indicators => "settings-section-indicators",
            Self::Fonts => "settings-section-fonts",
            Self::StatusBar => "settings-section-status-bar",
            Self::General => "settings-section-general",
            Self::Tabs => "settings-section-tabs-and-panes",
            Self::Chat => "settings-section-chat",
            Self::Code => "settings-section-code",
            Self::Notifications => "settings-section-notifications",
            Self::Sound => "settings-section-sound",
            Self::Voice => "settings-section-voice",
            Self::TextShortcuts => "settings-text-shortcuts-section",
            Self::Integrations => "settings-section-integrations",
            Self::Plugins => "settings-section-plugins",
            #[cfg(feature = "mcp")]
            Self::Mcp => "settings-section-mcp",
            Self::Providers => "settings-section-providers",
            #[cfg(feature = "cloud")]
            Self::CloudDevices => "settings-section-cloud-devices",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => "settings-section-machines",
            Self::RemoteControl => "settings-section-remote-control",
            Self::ServerDeploy => "server-deploy-section",
            Self::Fleet => "settings-fleet-section",
            Self::Labs => "settings-section-labs",
            Self::Configuration => "settings-section-configuration",
        }
    }

    pub(super) fn lead(self) -> Option<String> {
        let id = match self {
            Self::General => "settings-lead-general",
            Self::Theme => "settings-lead-theme",
            Self::Sidebar => "settings-lead-sidebar",
            Self::Indicators => "settings-lead-indicators",
            Self::Fonts => "settings-lead-fonts",
            Self::StatusBar => "settings-lead-status-bar",
            Self::Chat => "settings-lead-chat",
            Self::Code => "settings-lead-code",
            Self::Integrations => "settings-lead-integrations",
            Self::Plugins => "settings-lead-plugins",
            #[cfg(feature = "mcp")]
            Self::Mcp => "settings-lead-mcp",
            Self::Providers => "settings-lead-providers",
            Self::Voice => "settings-voice-lead",
            Self::TextShortcuts => "settings-text-shortcuts-lead",
            #[cfg(feature = "cloud")]
            Self::CloudDevices => "settings-lead-cloud-devices",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => "settings-lead-machines",
            Self::RemoteControl => "settings-lead-remote-control",
            Self::ServerDeploy => "server-deploy-lead",
            Self::Fleet => "settings-fleet-lead",
            Self::Labs => "settings-lead-labs",
            Self::Configuration => "settings-lead-configuration",
            Self::Tabs | Self::Notifications => return None,
            Self::Sound => "settings-sound-lead",
        };
        Some(i18n::message(id, &[]))
    }

    pub(super) const fn icon(self) -> &'static str {
        match self {
            Self::Theme => "icons/theme.svg",
            Self::Sidebar => "icons/panel-left.svg",
            Self::Indicators => "icons/pulse.svg",
            Self::Fonts => "icons/pencil.svg",
            Self::StatusBar => "icons/status-bar.svg",
            Self::General => "icons/settings.svg",
            Self::Tabs => "icons/tabs.svg",
            Self::Chat => "icons/chat.svg",
            Self::Code => "icons/vscode.svg",
            Self::Notifications => "icons/bell.svg",
            Self::Sound => "icons/waveform.svg",
            Self::Voice => "icons/pulse.svg",
            Self::TextShortcuts => "icons/note.svg",
            Self::Integrations => "icons/agent-generic.svg",
            Self::Plugins => "icons/plug.svg",
            #[cfg(feature = "mcp")]
            Self::Mcp => "icons/link.svg",
            Self::Providers => "icons/plug.svg",
            #[cfg(feature = "cloud")]
            Self::CloudDevices => "icons/globe.svg",
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Machines => "icons/computer.svg",
            Self::RemoteControl => "icons/phone.svg",
            Self::ServerDeploy => "icons/globe.svg",
            Self::Fleet => "icons/link.svg",
            Self::Labs => "icons/sparkles.svg",
            Self::Configuration => "icons/file.svg",
        }
    }

    pub(super) const fn squircle_color(self) -> u32 {
        self.pane().squircle_color()
    }

    /// The page's selector, the same in every language: its message ID.
    pub(super) fn selector(self) -> String {
        self.message().to_owned()
    }

    /// The owning pane's index in `#settings-sections`.
    pub(super) fn nav_item(self) -> usize {
        self.pane().nav_item()
    }
}

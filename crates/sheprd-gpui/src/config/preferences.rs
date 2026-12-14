//! Targeted native preference edits, serialized by the managed-config lock.
use super::*;
use sheprd_client::protocol::ToastHerdrPosition;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Preference {
    AgentsPlacement(AgentsPlacement),
    /// `[chat] agent_modals`: whether agents can trigger persistent window modals.
    ChatAgentModals(bool),
    /// `[chat] agents`: the installed agents local chats are offered with.
    ChatAgents(ChatAgents),
    /// `[chat.host_agents]`: the installed agents a remote host offers.
    ChatHostAgents {
        host: String,
        agents: ChatAgents,
    },
    /// `[chat] auto_convert`: whether new terminal agents move into chats.
    ChatAutoConvert(bool),
    /// `[chat] auto_rename_spaces`: whether unnamed spaces are renamed in the background after an agent round trip (retrying up to 3 when context is insufficient).
    ChatAutoRenameSpaces(bool),
    /// `[chat] code_line_numbers`: whether code blocks number their lines.
    ChatCodeLineNumbers(bool),
    /// `[chat] code_stripes`: whether code blocks alternate line backgrounds.
    ChatCodeStripes(bool),
    /// `[chat] link_previews`: whether shared links' social cards are fetched.
    ChatLinkPreviews(bool),
    /// `[chat] glide`: whether chats scroll smoothly to new output.
    ChatGlide(bool),
    /// `[chat] global_modals`: whether urgent agent modals float over all apps.
    ChatGlobalModals(bool),
    /// Whether desktop chats show message effects.
    ChatMessageEffects(bool),
    /// `[chat] pi_program`: which pi-family program Pi chats start.
    ChatPiProgram(PiProgram),
    /// `[chat] progress_pill`: whether long agent runs show the floating progress pill.
    ChatProgressPill(bool),
    /// `[chat] launcher`: where tab strips offer one-click chats.
    ChatLauncher(ChatLauncher),
    /// `[chat] long_paste_as_file`: whether a long paste attaches as a file.
    ChatLongPaste(bool),
    /// `[chat] long_paste_chars`: characters that make a paste long.
    ChatLongPasteChars(u32),
    /// `[chat] long_paste_lines`: lines that make a paste long.
    ChatLongPasteLines(u32),
    /// `[chat] long_message_as_file`: whether a long message shows as a file.
    ChatLongMessage(bool),
    /// `[chat] long_message_chars`: characters that make a message long.
    ChatLongMessageChars(u32),
    /// `[chat] long_message_lines`: lines that make a message long.
    ChatLongMessageLines(u32),
    /// `[chat] layout`: how chat views draw.
    ChatLayout(ChatLayoutMode),
    /// `[chat] max_width`: the reading column, or zero for full width.
    ChatMaxWidth(u16),
    /// `[chat] rail`: what draws the right-hand pane beside a chat.
    /// `[chat] component_look`: how agents' cards look.
    ChatComponentLook(ComponentLook),
    ChatRail(ChatRailMode),
    /// `[chat] render_html`: how an agent's HTML fence starts out.
    ChatRenderHtml(HtmlRender),
    /// `[chat] wrap_code`: whether code blocks wrap long lines.
    ChatWrapCode(bool),
    /// `[chat] wizz_shake`: how far a wizz shakes the chat, in percent.
    ChatWizzShake(u8),
    ConfirmCloseTab(bool),
    /// `language`: `system` or the BCP 47 tag the windows show.
    Language(sheprd_i18n::Language),
    ConfirmClosePane(bool),
    ConfirmCloseWorkspace(bool),
    RemoveMergedWorktrees(bool),
    /// `auto_pull`: periodically fetch remotes and fast-forward local branches.
    AutoPull(bool),
    ShowSystemLoad(bool),
    ShowNetworkQuality(bool),
    ShowGpuLoad(bool),
    ShowSidebarGpuLoad(bool),
    ShowDiskSpace(bool),
    ShowSidebarDiskSpace(bool),
    /// `sidebar_load`: each host's load in the Moonframe sidebar, compact or detailed.
    SidebarLoad(status_bar::Detail),
    AgentCheckpoints(bool),
    ShowListeningPorts(bool),
    ShowAgentsHeader(bool),
    ShowChangesPanel(bool),
    /// The terminal backend used when creating a tab.
    TerminalBackend(TerminalBackend),
    /// `herdr_2_scrollback`: lines each Herdr 2 terminal keeps.
    Herdr2Scrollback(u32),
    ShowSidebarSearch(bool),
    ShowRepositoryIcons(bool),
    ShowMenuBar(bool),
    ShowWindowControls(bool),
    UseXwayland(bool),
    /// `status_icons`: the set agent status is drawn with.
    StatusIcons(StatusIcons),
    /// `[tab_labels] agent_title`: unnamed tabs show their agent's title.
    TabAgentTitle(bool),
    /// `[tab_labels] backend`: tabs draw their backend in a corner.
    TabBackend(bool),
    /// `tab_layout`: how tab strips draw their tabs.
    TabLayout(TabLayoutMode),
    /// `[undo_close_tab] enabled`: closed tabs wait before Herdr closes them.
    UndoCloseTab(bool),
    /// `[edge_light] enabled`: whether the perimeter light draws at all.
    EdgeLightEnabled(bool),
    EdgeLightColor(Option<u32>),
    EdgeLightWidth(u8),
    EdgeLightTrail(u8),
    /// `edge_rail`: the bar on busy and finished rows.
    EdgeRail(bool),
    ShowDeviceIcons(bool),
    SmoothScroll(bool),
    FocusFollowsMouse(bool),
    /// `[notifications] delivery`: Sheprd's own, never Herdr's shared
    /// setting; `None` removes the key.
    NotificationDelivery(Option<NotificationDelivery>),
    /// `[notifications] when_closed`: whether `sheprd-notify` posts while no
    /// window runs.
    NotificationWhenClosed(bool),
    NotificationDelay(Option<u64>),
    NotificationPosition(Option<ToastHerdrPosition>),
    /// `[notifications] finished`: GUI-only, so there is no shared value to follow.
    NotificationFinished(bool),
    /// `[notifications] quiet_hours`: GUI-only; `None` removes the window.
    NotificationQuietHours(Option<QuietHours>),
    ClipboardEnabled(Option<bool>),
    ClipboardPosition(Option<ClipboardToastPosition>),
    /// `[terminal] padding_x` or `padding_y`: both sides of one axis.
    TerminalPadding(Axis, Sides),
    SoundEnabled(bool),
    SoundTheme(SoundTheme),
    /// `[sound] volume`, in percent.
    SoundVolume(u8),
    StatusBar(status_bar::Edit),
    /// One `[remote]` key.
    Remote(remote::Edit),
    /// `[usage] inline`: whether the sidebar draws the daemon's configured rows.
    UsageInline(bool),
    /// One `[suggestions]` switch.
    Suggestions(crate::suggestions::Switch, bool),
    /// `[updates] auto_update`: whether the updater installs and restarts into new releases on its own.
    AutoUpdate(bool),
    /// `[updates] channel`: whether the updater also offers beta releases.
    UpdateChannel(UpdateChannel),
    /// One `[features]` flag.
    Feature(Feature, bool),
    /// `None` removes the override so the layout preset's value applies.
    SidebarIndent(Option<f32>),
    SidebarRowPadding(Option<f32>),
    SidebarRowGap(Option<f32>),
    SidebarHostGap(Option<f32>),
    SidebarSelect(SelectMode),
    /// `[sidebar] activity_bar`: whether the icon column leads the window.
    SidebarActivityBar(bool),
    /// `[sidebar] automations`: whether the bar shows Automations.
    SidebarAutomations(bool),
    /// `[sidebar] ports_count`: whether the bar counts the servers this
    /// computer's user runs on the Ports icon.
    SidebarPortsCount(bool),
    /// `[sidebar] auto_workspace_groups`: whether open folders group the Git
    /// projects open beneath them without being listed.
    SidebarAutoWorkspaceGroups(bool),
    /// `[sidebar] merge_hosts`: whether workspaces group by unique project
    /// across all visible hosts and backends.
    SidebarMergeHosts(bool),
    /// `[sidebar] device_footer`: when the sidebar draws its device footer.
    SidebarDeviceFooter(DeviceFooter),
    SidebarAgentTabNames(bool),
    /// `[sidebar] change_counts`: whose line counts a worktree row shows.
    SidebarChangeCounts(ChangeCounts),
    /// `None` removes the host's colour.
    HostColor {
        host: String,
        color: Option<u32>,
    },
}

/// A `[sidebar]` metric key, checked against the parser's band table.
fn sidebar_metric(
    key: &'static str,
    value: Option<f32>,
) -> Result<(Option<&'static str>, &'static str, Option<toml_edit::Value>)> {
    if let Some(value) = value {
        let max = SidebarOverrides::BANDS
            .iter()
            .find_map(|(name, max)| (*name == key).then_some(*max))
            .unwrap_or(0.);
        if !value.is_finite() || !(0.0..=max).contains(&value) {
            return Err(Error::InvalidSidebarMetric { key, max }.into());
        }
    }
    Ok((
        Some("sidebar"),
        key,
        value.map(|value| toml_edit::Value::from(f64::from(value))),
    ))
}

impl Config {
    pub(crate) fn save_preference(edit: Preference) -> Result<()> {
        let (_lock, local) = Self::prepare_files(&Self::path()?)?;
        Self::save_preference_path(edit, &local)
    }

    pub(super) fn save_preference_path(edit: Preference, path: &Path) -> Result<()> {
        let result = (|| -> Result<()> {
            let text = match fs::read_to_string(path) {
                Ok(text) => text,
                Err(error) if error.kind() == ErrorKind::NotFound => LOCAL_CONFIG.into(),
                Err(error) => return Err(error.into()),
            };
            let mut document = text.parse::<toml_edit::DocumentMut>()?;
            let (table, key, value) = match edit {
                Preference::AgentsPlacement(placement) => {
                    (None, "agents_placement", Some(placement.as_str().into()))
                }
                Preference::ChatAgentModals(value) => {
                    (Some("chat"), "agent_modals", Some(value.into()))
                }
                Preference::ChatAgents(agents) => (Some("chat"), "agents", agents.value()),
                Preference::ChatHostAgents { host, agents } => {
                    let chat = document
                        .entry("chat")
                        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
                        .as_table_like_mut()
                        .ok_or(crate::herdr_settings::Error::Table("chat"))?;
                    match agents.value() {
                        Some(mut value) => {
                            let hosts = chat
                                .entry("host_agents")
                                .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
                                .as_table_like_mut()
                                .ok_or(crate::herdr_settings::Error::Table("chat.host_agents"))?;
                            if let Some(previous) =
                                hosts.get(&host).and_then(toml_edit::Item::as_value)
                            {
                                *value.decor_mut() = previous.decor().clone();
                            }
                            hosts.insert(&host, toml_edit::Item::Value(value));
                        }
                        None => {
                            if let Some(hosts) = chat
                                .get_mut("host_agents")
                                .and_then(toml_edit::Item::as_table_like_mut)
                            {
                                hosts.remove(&host);
                                if hosts.is_empty() {
                                    chat.remove("host_agents");
                                }
                            }
                        }
                    }
                    return write_config(path, &document.to_string());
                }
                Preference::ChatAutoConvert(value) => {
                    (Some("chat"), "auto_convert", Some(value.into()))
                }
                Preference::ChatAutoRenameSpaces(value) => {
                    (Some("chat"), "auto_rename_spaces", Some(value.into()))
                }
                Preference::ChatCodeLineNumbers(value) => {
                    (Some("chat"), "code_line_numbers", Some(value.into()))
                }
                Preference::ChatCodeStripes(value) => {
                    (Some("chat"), "code_stripes", Some(value.into()))
                }
                Preference::ChatLinkPreviews(value) => {
                    (Some("chat"), "link_previews", Some(value.into()))
                }
                Preference::ChatGlobalModals(value) => {
                    (Some("chat"), "global_modals", Some(value.into()))
                }
                Preference::ChatMessageEffects(value) => {
                    (Some("chat"), "message_effects", Some(value.into()))
                }
                Preference::ChatProgressPill(value) => {
                    (Some("chat"), "progress_pill", Some(value.into()))
                }
                Preference::ChatGlide(value) => (Some("chat"), "glide", Some(value.into())),
                Preference::ChatLauncher(launcher) => {
                    (Some("chat"), "launcher", Some(launcher.name().into()))
                }
                Preference::ChatLayout(mode) => (Some("chat"), "layout", Some(mode.name().into())),
                Preference::ChatPiProgram(program) => {
                    (Some("chat"), "pi_program", Some(program.name().into()))
                }
                Preference::ChatLongPaste(value) => {
                    (Some("chat"), "long_paste_as_file", Some(value.into()))
                }
                Preference::ChatLongMessage(value) => {
                    (Some("chat"), "long_message_as_file", Some(value.into()))
                }
                Preference::ChatLongPasteChars(value)
                | Preference::ChatLongPasteLines(value)
                | Preference::ChatLongMessageChars(value)
                | Preference::ChatLongMessageLines(value) => {
                    let (key, range) = match edit {
                        Preference::ChatLongPasteChars(_) => {
                            ("long_paste_chars", chat::LONG_TEXT_CHARS)
                        }
                        Preference::ChatLongPasteLines(_) => {
                            ("long_paste_lines", chat::LONG_TEXT_LINES)
                        }
                        Preference::ChatLongMessageChars(_) => {
                            ("long_message_chars", chat::LONG_TEXT_CHARS)
                        }
                        _ => ("long_message_lines", chat::LONG_TEXT_LINES),
                    };
                    chat::check_long_text(&range, value)?;
                    (Some("chat"), key, Some(i64::from(value).into()))
                }
                Preference::ChatMaxWidth(width) => {
                    chat::check_max_width(width)?;
                    (Some("chat"), "max_width", Some(i64::from(width).into()))
                }
                Preference::ChatComponentLook(look) => {
                    (Some("chat"), "component_look", Some(look.name().into()))
                }
                Preference::ChatRail(mode) => (Some("chat"), "rail", Some(mode.name().into())),
                Preference::ChatRenderHtml(mode) => {
                    (Some("chat"), "render_html", Some(mode.name().into()))
                }
                Preference::ChatWrapCode(value) => (Some("chat"), "wrap_code", Some(value.into())),
                Preference::ChatWizzShake(value) => {
                    chat::check_wizz_shake(value)?;
                    (Some("chat"), "wizz_shake", Some(i64::from(value).into()))
                }
                Preference::ConfirmCloseTab(value) => {
                    (None, "confirm_close_tab", Some(value.into()))
                }
                Preference::Language(language) => {
                    (None, "language", Some(language.to_string().into()))
                }
                Preference::ConfirmClosePane(value) => {
                    (None, "confirm_close_pane", Some(value.into()))
                }
                Preference::ConfirmCloseWorkspace(value) => {
                    (None, "confirm_close_workspace", Some(value.into()))
                }
                Preference::RemoveMergedWorktrees(value) => {
                    (None, "remove_merged_worktrees", Some(value.into()))
                }
                Preference::AutoPull(value) => (None, "auto_pull", Some(value.into())),
                Preference::ShowSystemLoad(value) => (None, "show_system_load", Some(value.into())),
                Preference::ShowNetworkQuality(value) => {
                    (None, "show_network_quality", Some(value.into()))
                }
                Preference::ShowGpuLoad(value) => (None, "show_gpu_load", Some(value.into())),
                Preference::ShowSidebarGpuLoad(value) => {
                    (None, "show_sidebar_gpu_load", Some(value.into()))
                }
                Preference::ShowDiskSpace(value) => (None, "show_disk_space", Some(value.into())),
                Preference::ShowSidebarDiskSpace(value) => {
                    (None, "show_sidebar_disk_space", Some(value.into()))
                }
                Preference::SidebarLoad(detail) => {
                    (None, "sidebar_load", Some(detail.name().into()))
                }
                Preference::AgentCheckpoints(value) => {
                    (None, "agent_checkpoints", Some(value.into()))
                }
                Preference::ShowListeningPorts(value) => {
                    (None, "show_listening_ports", Some(value.into()))
                }
                Preference::ShowAgentsHeader(value) => {
                    (None, "show_agents_header", Some(value.into()))
                }
                Preference::ShowChangesPanel(value) => {
                    (None, "show_changes_panel", Some(value.into()))
                }
                Preference::TerminalBackend(value) => {
                    (None, "terminal_backend", Some(value.name().into()))
                }
                Preference::Herdr2Scrollback(lines) => {
                    (None, "herdr_2_scrollback", Some(i64::from(lines).into()))
                }
                Preference::ShowSidebarSearch(value) => {
                    (None, "show_sidebar_search", Some(value.into()))
                }
                Preference::ShowRepositoryIcons(value) => {
                    (None, "show_repository_icons", Some(value.into()))
                }
                Preference::ShowDeviceIcons(value) => {
                    (None, "show_device_icons", Some(value.into()))
                }
                Preference::ShowMenuBar(value) => (None, "show_menu_bar", Some(value.into())),
                Preference::ShowWindowControls(value) => {
                    (None, "show_window_controls", Some(value.into()))
                }
                Preference::UseXwayland(value) => (None, "use_xwayland", Some(value.into())),
                Preference::SmoothScroll(value) => (None, "smooth_scroll", Some(value.into())),
                Preference::StatusIcons(value) => {
                    (None, "status_icons", Some(value.as_str().into()))
                }
                Preference::EdgeLightEnabled(value) => {
                    (Some("edge_light"), "enabled", Some(value.into()))
                }
                Preference::EdgeLightColor(color) => (
                    Some("edge_light"),
                    "color",
                    color.map(|rgb| format!("#{rgb:06X}").into()),
                ),
                Preference::EdgeLightWidth(value) => {
                    (Some("edge_light"), "width", Some(i64::from(value).into()))
                }
                Preference::EdgeLightTrail(value) => {
                    (Some("edge_light"), "trail", Some(i64::from(value).into()))
                }
                Preference::EdgeRail(value) => (None, "edge_rail", Some(value.into())),
                Preference::TabAgentTitle(value) => {
                    (Some("tab_labels"), "agent_title", Some(value.into()))
                }
                Preference::TabBackend(value) => {
                    (Some("tab_labels"), "backend", Some(value.into()))
                }
                Preference::TabLayout(mode) => (None, "tab_layout", Some(mode.name().into())),
                Preference::UndoCloseTab(value) => {
                    (Some("undo_close_tab"), "enabled", Some(value.into()))
                }
                Preference::FocusFollowsMouse(value) => {
                    (None, "focus_follows_mouse", Some(value.into()))
                }
                Preference::NotificationDelivery(value) => (
                    Some("notifications"),
                    "delivery",
                    value.map(|value| value.name().into()),
                ),
                Preference::NotificationWhenClosed(value) => {
                    (Some("notifications"), "when_closed", Some(value.into()))
                }
                Preference::NotificationDelay(value) => {
                    if value.is_some_and(|value| value > 3600) {
                        return Err(crate::herdr_settings::Error::ToastDelay.into());
                    }
                    (
                        Some("notifications"),
                        "delay_seconds",
                        value.map(|value| toml_edit::Value::from(value as i64)),
                    )
                }
                Preference::NotificationPosition(value) => (
                    Some("notifications"),
                    "position",
                    value.map(|value| {
                        toml_edit::Value::from(match value {
                            ToastHerdrPosition::TopLeft => "top-left",
                            ToastHerdrPosition::TopRight => "top-right",
                            ToastHerdrPosition::BottomLeft => "bottom-left",
                            ToastHerdrPosition::BottomRight => "bottom-right",
                        })
                    }),
                ),
                Preference::NotificationFinished(value) => {
                    (Some("notifications"), "finished", Some(value.into()))
                }
                Preference::NotificationQuietHours(value) => (
                    Some("notifications"),
                    "quiet_hours",
                    value.map(|hours| hours.to_string().into()),
                ),
                Preference::ClipboardEnabled(value) => {
                    (Some("clipboard_toast"), "enabled", value.map(Into::into))
                }
                Preference::ClipboardPosition(value) => (
                    Some("clipboard_toast"),
                    "position",
                    value.map(|value| {
                        toml_edit::Value::from(match value {
                            ClipboardToastPosition::TopLeft => "top-left",
                            ClipboardToastPosition::TopCenter => "top-center",
                            ClipboardToastPosition::TopRight => "top-right",
                            ClipboardToastPosition::BottomLeft => "bottom-left",
                            ClipboardToastPosition::BottomCenter => "bottom-center",
                            ClipboardToastPosition::BottomRight => "bottom-right",
                        })
                    }),
                ),
                Preference::SidebarIndent(value) => sidebar_metric("indent", value)?,
                Preference::SidebarRowPadding(value) => sidebar_metric("row_padding", value)?,
                Preference::SidebarRowGap(value) => sidebar_metric("gap", value)?,
                Preference::SidebarHostGap(value) => sidebar_metric("host_gap", value)?,
                Preference::SidebarSelect(mode) => (
                    Some("sidebar"),
                    "select",
                    Some(toml_edit::Value::from(match mode {
                        SelectMode::Row => "row",
                        SelectMode::Group => "group",
                        SelectMode::GroupDim => "group-dim",
                    })),
                ),
                Preference::SidebarActivityBar(value) => {
                    (Some("sidebar"), "activity_bar", Some(value.into()))
                }
                Preference::SidebarAutomations(value) => {
                    (Some("sidebar"), "automations", Some(value.into()))
                }
                Preference::SidebarPortsCount(value) => {
                    (Some("sidebar"), "ports_count", Some(value.into()))
                }
                Preference::SidebarAutoWorkspaceGroups(value) => {
                    (Some("sidebar"), "auto_workspace_groups", Some(value.into()))
                }
                Preference::SidebarMergeHosts(value) => {
                    (Some("sidebar"), "merge_hosts", Some(value.into()))
                }
                Preference::SidebarDeviceFooter(footer) => (
                    Some("sidebar"),
                    "device_footer",
                    Some(toml_edit::Value::from(footer.as_str())),
                ),
                Preference::SidebarAgentTabNames(value) => {
                    (Some("sidebar"), "show_agent_tab_names", Some(value.into()))
                }
                Preference::SidebarChangeCounts(counts) => (
                    Some("sidebar"),
                    "change_counts",
                    Some(toml_edit::Value::from(counts.as_str())),
                ),
                Preference::HostColor { host, color } => {
                    if let Some(color) = color.filter(|color| *color > 0xFF_FFFF) {
                        return Err(Error::InvalidHostColor {
                            host,
                            value: format!("#{color:x}"),
                        }
                        .into());
                    }
                    let sidebar = document
                        .entry("sidebar")
                        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
                        .as_table_like_mut()
                        .ok_or(crate::herdr_settings::Error::Table("sidebar"))?;
                    let hosts = sidebar
                        .entry("hosts")
                        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
                        .as_table_like_mut()
                        .ok_or(crate::herdr_settings::Error::Table("sidebar.hosts"))?;
                    match color {
                        Some(color) => {
                            let mut value = toml_edit::Value::from(format!("#{color:06x}"));
                            // A comment on the old colour stays with the new one.
                            if let Some(previous) =
                                hosts.get(&host).and_then(toml_edit::Item::as_value)
                            {
                                *value.decor_mut() = previous.decor().clone();
                            }
                            hosts.insert(&host, toml_edit::Item::Value(value));
                        }
                        None => {
                            hosts.remove(&host);
                        }
                    }
                    return write_config(path, &document.to_string());
                }
                Preference::StatusBar(edit) => {
                    let (key, value) = edit.entry();
                    (Some("status_bar"), key, Some(value))
                }
                Preference::Remote(edit) => {
                    let (key, value) = edit.entry()?;
                    (Some("remote"), key, Some(value))
                }
                Preference::SoundEnabled(enabled) => {
                    (Some("sound"), "enabled", Some(enabled.into()))
                }
                Preference::SoundTheme(theme) => {
                    (Some("sound"), "theme", Some(theme.as_str().into()))
                }
                Preference::SoundVolume(value) => {
                    if value > SoundConfig::MAX_VOLUME {
                        return Err(Error::InvalidSoundVolume.into());
                    }
                    (Some("sound"), "volume", Some(i64::from(value).into()))
                }
                Preference::UsageInline(value) => (Some("usage"), "inline", Some(value.into())),
                Preference::Suggestions(switch, value) => {
                    (Some("suggestions"), switch.key(), Some(value.into()))
                }
                Preference::AutoUpdate(value) => {
                    (Some("updates"), "auto_update", Some(value.into()))
                }
                Preference::UpdateChannel(channel) => {
                    (Some("updates"), "channel", Some(channel.as_str().into()))
                }
                Preference::Feature(feature, value) => {
                    (Some("features"), feature.key(), Some(value.into()))
                }
                Preference::TerminalPadding(axis, sides) => {
                    // The deprecated gap only stands in for an unset
                    // horizontal padding, so the key replacing it removes it
                    // and the file names the value once.
                    if axis == Axis::X
                        && let Some(layout) = document
                            .get_mut("layout")
                            .and_then(toml_edit::Item::as_table_like_mut)
                    {
                        layout.remove("sidebar_gap");
                    }
                    // Whole pixels stay integers, as a person would write them.
                    let pixels = |side: f32| {
                        if side.fract() == 0. {
                            toml_edit::Value::from(side as i64)
                        } else {
                            toml_edit::Value::from(f64::from(side))
                        }
                    };
                    // Sides that agree are one number; a pair names each.
                    let value = if sides.start() == sides.end() {
                        pixels(sides.start())
                    } else {
                        toml_edit::Value::Array(
                            [sides.start(), sides.end()]
                                .map(pixels)
                                .into_iter()
                                .collect(),
                        )
                    };
                    (Some("terminal"), axis.key(), Some(value))
                }
            };
            let target: &mut dyn toml_edit::TableLike = if let Some(table) = table {
                document
                    .entry(table)
                    .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
                    .as_table_like_mut()
                    .ok_or(crate::herdr_settings::Error::Table(table))?
            } else {
                document.as_table_mut()
            };
            if let Some(mut value) = value {
                if let Some(previous) = target.get(key).and_then(toml_edit::Item::as_value) {
                    *value.decor_mut() = previous.decor().clone();
                }
                target.insert(key, toml_edit::Item::Value(value));
            } else {
                target.remove(key);
            }
            write_config(path, &document.to_string())
        })();
        result.map_err(|error| error.at_path(path))
    }
}

#[cfg(test)]
mod tests;

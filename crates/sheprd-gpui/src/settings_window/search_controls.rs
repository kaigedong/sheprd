//! Inline search controls and default-diff detection for Settings search.
//! Lets users toggle common settings directly inside search results and filter
//! to rows whose current value differs from [`Config::default`].
// i18n: migrated
use super::{SettingsWindow, ui};
use crate::config::{
    Axis, Config, Feature, Side, preferences::Preference, remote::Edit as RemoteEdit,
};
use crate::contrast::Contrast;
use crate::herdr_settings::TabBarPosition;
use gpui::{prelude::*, *};

impl SettingsWindow {
    /// Whether the setting identified by `id` currently differs from default.
    #[cfg(test)]
    pub(super) fn is_modified(&self, id: &str) -> bool {
        self.is_modified_against(id, &Config::default())
    }

    /// Whether the setting identified by `id` differs from `d`.
    pub(super) fn is_modified_against(&self, id: &str, d: &Config) -> bool {
        let c = &self.config;
        let shared = self.shared.as_ref();
        if let Some(&feature) = Feature::ALL.iter().find(|f| f.setting_id() == id) {
            return c.features.enabled(feature) != d.features.enabled(feature);
        }
        match id {
            "theme-mode" | "theme-side" => c.theme != d.theme,
            "theme-follow" => c.theme == super::themes::FOLLOW,
            "theme-contrast" => c.contrast != d.contrast,
            "theme-backdrop" => c.backdrop != d.backdrop,
            "theme-padding-left" => {
                c.terminal_padding.axis(Axis::X).side(Side::Start)
                    != d.terminal_padding.axis(Axis::X).side(Side::Start)
            }
            "theme-padding-right" => {
                c.terminal_padding.axis(Axis::X).side(Side::End)
                    != d.terminal_padding.axis(Axis::X).side(Side::End)
            }
            "theme-padding-top" => {
                c.terminal_padding.axis(Axis::Y).side(Side::Start)
                    != d.terminal_padding.axis(Axis::Y).side(Side::Start)
            }
            "theme-padding-bottom" => {
                c.terminal_padding.axis(Axis::Y).side(Side::End)
                    != d.terminal_padding.axis(Axis::Y).side(Side::End)
            }
            "sidebar-layout" => c.layout.mode != d.layout.mode,
            "sidebar-select" => c.sidebar_style.select != d.sidebar_style.select,
            "sidebar-device-footer" => {
                c.sidebar_style.device_footer != d.sidebar_style.device_footer
            }
            "sidebar-change-counts" => {
                c.sidebar_style.change_counts != d.sidebar_style.change_counts
            }
            "sidebar-show-agents" => c.show_agents != d.show_agents,
            "sidebar-agents-placement" => c.agents_placement != d.agents_placement,
            "sidebar-agent-tab-names" => c.sidebar_style.show_agent_tab_names,
            "sidebar-show-agents-header" => c.show_agents_header != d.show_agents_header,
            "sidebar-show-search" => c.show_sidebar_search != d.show_sidebar_search,
            "sidebar-repository-icons" => c.show_repository_icons != d.show_repository_icons,
            "sidebar-device-icons" => c.show_device_icons != d.show_device_icons,
            "sidebar-gpu-load" => c.show_sidebar_gpu_load != d.show_sidebar_gpu_load,
            "sidebar-disk-space" => c.show_sidebar_disk_space != d.show_sidebar_disk_space,
            "sidebar-load" => c.sidebar_load != d.sidebar_load,
            "sidebar-indent" => c.sidebar_style.overrides.indent.is_some(),
            "sidebar-row-padding" => c.sidebar_style.overrides.row_padding.is_some(),
            "sidebar-row-gap" => c.sidebar_style.overrides.gap.is_some(),
            "sidebar-host-gap" => c.sidebar_style.overrides.host_gap.is_some(),
            "sidebar-host-colours" => !c.sidebar_style.hosts.is_empty(),
            "indicators-edge-rail" => c.edge_rail != d.edge_rail,
            "indicators-edge-light-enabled" => c.edge_light.enabled != d.edge_light.enabled,
            "indicators-edge-light-color" => c.edge_light.color != d.edge_light.color,
            "indicators-edge-light-width" => c.edge_light.width != d.edge_light.width,
            "indicators-edge-light-trail" => c.edge_light.trail != d.edge_light.trail,
            "indicators-sets" => c.status_icons != d.status_icons,
            "fonts-terminal" => c.terminal != d.terminal,
            "fonts-sidebar" => c.sidebar != d.sidebar,
            "fonts-tabs" => c.tabs != d.tabs,
            "fonts-ui" => c.ui != d.ui,
            "status-usage" => {
                c.usage.show != d.usage.show || c.status_bar.usage != d.status_bar.usage
            }
            "status-system-load" => {
                c.show_system_load != d.show_system_load
                    || c.status_bar.system_load != d.status_bar.system_load
            }
            "status-gpu" => {
                c.show_gpu_load != d.show_gpu_load
                    || c.status_bar.gpu_detail != d.status_bar.gpu_detail
            }
            "status-disk" => {
                c.show_disk_space != d.show_disk_space
                    || c.status_bar.disk_detail != d.status_bar.disk_detail
            }
            "status-network-quality" => c.show_network_quality != d.show_network_quality,
            "status-hosts" => c.status_bar.hosts != d.status_bar.hosts,
            "status-device-tags" => c.status_bar.device_tags != d.status_bar.device_tags,
            "status-keep-awake" => {
                c.status_bar.keep_awake != d.status_bar.keep_awake
                    || c.status_bar.keep_awake_scope != d.status_bar.keep_awake_scope
            }
            "status-keep-awake-on-launch" => {
                c.status_bar.keep_awake_on_launch != d.status_bar.keep_awake_on_launch
            }
            "status-theme" => c.status_bar.theme != d.status_bar.theme,
            "status-shortcuts" => c.status_bar.shortcuts != d.status_bar.shortcuts,
            "status-report-issue" => c.status_bar.report_issue != d.status_bar.report_issue,
            "general-language" => c.language != d.language,
            "general-ports" => c.show_listening_ports != d.show_listening_ports,
            "general-checkpoints" => c.agent_checkpoints != d.agent_checkpoints,
            "general-smooth-scroll" => c.smooth_scroll != d.smooth_scroll,
            "general-copy-on-select" => shared.is_some_and(|s| !s.copy_on_select),
            "general-copied-toast" => c.clipboard_overrides.enabled().is_some(),
            "general-clipboard-position" => c.clipboard_overrides.position().is_some(),
            "general-merged-worktrees" => c.remove_merged_worktrees != d.remove_merged_worktrees,
            "general-auto-pull" => c.auto_pull != d.auto_pull,
            "general-auto-update" => c.updates.auto_update != d.updates.auto_update,
            "general-update-beta" => c.updates.channel != d.updates.channel,
            "tabs-layout" => c.tab_layout != d.tab_layout,
            "tabs-position" => {
                shared.is_some_and(|s| s.tab_bar_position != TabBarPosition::default())
            }
            "tabs-agent-title" => c.tab_labels.agent_title != d.tab_labels.agent_title,
            "tabs-backend-label" => c.tab_labels.backend != d.tab_labels.backend,
            "tabs-hide-single" => shared.is_some_and(|s| s.hide_tab_bar_when_single_tab),
            "tabs-confirm-tab" => c.confirm_close_tab != d.confirm_close_tab,
            "tabs-confirm-pane" => c.confirm_close_pane != d.confirm_close_pane,
            "tabs-confirm-workspace" => c.confirm_close_workspace != d.confirm_close_workspace,
            "tabs-undo-close" => c.undo_close_tab.enabled != d.undo_close_tab.enabled,
            "tabs-focus-follows-mouse" => c.focus_follows_mouse != d.focus_follows_mouse,
            "tabs-herdr-2-scrollback" => c.herdr_2_scrollback != d.herdr_2_scrollback,
            "tabs-pane-history" => shared.is_some_and(|s| s.pane_history),
            "chat-layout" => c.chat.layout != d.chat.layout,
            "chat-rail" => c.chat.rail != d.chat.rail,
            "chat-full-width" | "chat-width" => c.chat.max_width != d.chat.max_width,
            "chat-agents" => c.chat.agents != d.chat.agents || !c.chat.host_agents.is_empty(),
            "chat-launcher" => c.chat.launcher != d.chat.launcher,
            "chat-auto-convert" => c.chat.auto_convert != d.chat.auto_convert,
            "chat-auto-rename-spaces" => c.chat.auto_rename_spaces != d.chat.auto_rename_spaces,
            "chat-glide" => c.chat.glide != d.chat.glide,
            "chat-message-effects" => c.chat.message_effects != d.chat.message_effects,
            "chat-wizz-shake" => c.chat.wizz_shake != d.chat.wizz_shake,
            "chat-component-look" => c.chat.component_look != d.chat.component_look,
            "chat-agent-modals" => c.chat.agent_modals != d.chat.agent_modals,
            "chat-global-modals" => c.chat.global_modals != d.chat.global_modals,
            "chat-progress-pill" => c.chat.progress_pill != d.chat.progress_pill,
            "chat-wrap-code" => c.chat.wrap_code != d.chat.wrap_code,
            "chat-code-line-numbers" => c.chat.code_line_numbers != d.chat.code_line_numbers,
            "chat-code-stripes" => c.chat.code_stripes != d.chat.code_stripes,
            "chat-link-previews" => c.chat.link_previews != d.chat.link_previews,
            "chat-render-html" => c.chat.render_html != d.chat.render_html,
            "code-mode" => c.code.mode != d.code.mode || c.code.url != d.code.url,
            "notif-delivery" => {
                c.notification_overrides.delivery()
                    != crate::config::NotificationDelivery::default()
            }
            "notif-when-closed" => !c.notification_overrides.when_closed(),
            "notif-finished" => c.notifications.finished != d.notifications.finished,
            "notif-quiet-hours" => c.notifications.quiet_hours != d.notifications.quiet_hours,
            "notif-delay" => c.notification_overrides.delay_seconds().is_some(),
            "notif-position" => c.notification_overrides.position().is_some(),
            "notif-sound" => shared.is_some_and(|s| !s.sound_enabled),
            "sound-enabled" => c.sound.enabled != d.sound.enabled,
            "sound-theme" => c.sound.theme != d.sound.theme,
            "notif-volume" => c.sound.volume != d.sound.volume,
            "remote-enabled" => c.remote.enabled != d.remote.enabled,
            "remote-keep-running" => c.remote.keep_running != d.remote.keep_running,
            "remote-port" => c.remote.port != d.remote.port,
            "remote-bind" => c.remote.bind != d.remote.bind,
            "remote-certificate" => c.remote.certificate != d.remote.certificate,
            "remote-notifications" => c.remote.notifications != d.remote.notifications,
            "remote-push-relay" => c.remote.push_relay != d.remote.push_relay,
            "remote-idle" => c.remote.device_idle_days != d.remote.device_idle_days,
            _ => false,
        }
    }

    /// An inline interactive toggle for search rows that represent a simple
    /// boolean preference, stopping row-click propagation so toggling never
    /// navigates away from search results.
    pub(super) fn inline_search_control(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let control_id = format!("search-inline-{id}");
        if let Some(&feature) = Feature::ALL.iter().find(|f| f.setting_id() == id) {
            let on = self.config.features.enabled(feature);
            return Some(self.stop_row_click(self.preference_toggle(
                control_id,
                on,
                Preference::Feature(feature, !on),
                cx,
            )));
        }
        let c = &self.config;
        let toggle = match id {
            "sound-enabled" => self.preference_toggle(
                control_id,
                c.sound.enabled,
                Preference::SoundEnabled(!c.sound.enabled),
                cx,
            ),
            "theme-contrast" => {
                let high = c.contrast == Contrast::High;
                ui::toggle(&self.theme, control_id, high, true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let contrast = if high {
                            Contrast::Standard
                        } else {
                            Contrast::High
                        };
                        this.save_native(move || Config::save_contrast(contrast), cx);
                    },
                ))
            }
            "sidebar-show-agents" => {
                let on = c.show_agents;
                ui::toggle(&self.theme, control_id, on, true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.save_native(move || Config::save_show_agents(!on), cx);
                    },
                ))
            }
            "status-usage" => {
                let on = c.usage.show;
                ui::toggle(&self.theme, control_id, on, true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.save_native(move || Config::save_usage_visibility(!on), cx);
                    },
                ))
            }
            _ => {
                let (checked, preference) = match id {
                    "general-ports" => (
                        c.show_listening_ports,
                        Preference::ShowListeningPorts(!c.show_listening_ports),
                    ),
                    "general-checkpoints" => (
                        c.agent_checkpoints,
                        Preference::AgentCheckpoints(!c.agent_checkpoints),
                    ),
                    "general-smooth-scroll" => {
                        (c.smooth_scroll, Preference::SmoothScroll(!c.smooth_scroll))
                    }
                    "general-merged-worktrees" => (
                        c.remove_merged_worktrees,
                        Preference::RemoveMergedWorktrees(!c.remove_merged_worktrees),
                    ),
                    "general-auto-pull" => (c.auto_pull, Preference::AutoPull(!c.auto_pull)),
                    "general-auto-update" => (
                        c.updates.auto_update,
                        Preference::AutoUpdate(!c.updates.auto_update),
                    ),
                    "general-update-beta" => {
                        let beta = c.updates.channel == crate::config::UpdateChannel::Beta;
                        (
                            beta,
                            Preference::UpdateChannel(if beta {
                                crate::config::UpdateChannel::Stable
                            } else {
                                crate::config::UpdateChannel::Beta
                            }),
                        )
                    }
                    "sidebar-show-agents-header" => (
                        c.show_agents_header,
                        Preference::ShowAgentsHeader(!c.show_agents_header),
                    ),
                    "sidebar-show-search" => (
                        c.show_sidebar_search,
                        Preference::ShowSidebarSearch(!c.show_sidebar_search),
                    ),
                    "sidebar-repository-icons" => (
                        c.show_repository_icons,
                        Preference::ShowRepositoryIcons(!c.show_repository_icons),
                    ),
                    "sidebar-device-icons" => (
                        c.show_device_icons,
                        Preference::ShowDeviceIcons(!c.show_device_icons),
                    ),
                    "sidebar-gpu-load" => (
                        c.show_sidebar_gpu_load,
                        Preference::ShowSidebarGpuLoad(!c.show_sidebar_gpu_load),
                    ),
                    "sidebar-disk-space" => (
                        c.show_sidebar_disk_space,
                        Preference::ShowSidebarDiskSpace(!c.show_sidebar_disk_space),
                    ),
                    "indicators-edge-rail" => (c.edge_rail, Preference::EdgeRail(!c.edge_rail)),
                    "indicators-edge-light-enabled" => (
                        c.edge_light.enabled,
                        Preference::EdgeLightEnabled(!c.edge_light.enabled),
                    ),
                    "status-system-load" => (
                        c.show_system_load,
                        Preference::ShowSystemLoad(!c.show_system_load),
                    ),
                    "status-gpu" => (c.show_gpu_load, Preference::ShowGpuLoad(!c.show_gpu_load)),
                    "status-disk" => (
                        c.show_disk_space,
                        Preference::ShowDiskSpace(!c.show_disk_space),
                    ),
                    "status-network-quality" => (
                        c.show_network_quality,
                        Preference::ShowNetworkQuality(!c.show_network_quality),
                    ),
                    "status-hosts" => (
                        c.status_bar.hosts,
                        Preference::StatusBar(crate::config::status_bar::Edit::Hosts(
                            !c.status_bar.hosts,
                        )),
                    ),
                    "status-device-tags" => (
                        c.status_bar.device_tags,
                        Preference::StatusBar(crate::config::status_bar::Edit::DeviceTags(
                            !c.status_bar.device_tags,
                        )),
                    ),
                    "status-keep-awake" => (
                        c.status_bar.keep_awake,
                        Preference::StatusBar(crate::config::status_bar::Edit::KeepAwake(
                            !c.status_bar.keep_awake,
                        )),
                    ),
                    "status-keep-awake-on-launch" => (
                        c.status_bar.keep_awake_on_launch,
                        Preference::StatusBar(crate::config::status_bar::Edit::KeepAwakeOnLaunch(
                            !c.status_bar.keep_awake_on_launch,
                        )),
                    ),
                    "tabs-agent-title" => (
                        c.tab_labels.agent_title,
                        Preference::TabAgentTitle(!c.tab_labels.agent_title),
                    ),
                    "tabs-backend-label" => (
                        c.tab_labels.backend,
                        Preference::TabBackend(!c.tab_labels.backend),
                    ),
                    "tabs-confirm-tab" => (
                        c.confirm_close_tab,
                        Preference::ConfirmCloseTab(!c.confirm_close_tab),
                    ),
                    "tabs-confirm-pane" => (
                        c.confirm_close_pane,
                        Preference::ConfirmClosePane(!c.confirm_close_pane),
                    ),
                    "tabs-confirm-workspace" => (
                        c.confirm_close_workspace,
                        Preference::ConfirmCloseWorkspace(!c.confirm_close_workspace),
                    ),
                    "tabs-undo-close" => (
                        c.undo_close_tab.enabled,
                        Preference::UndoCloseTab(!c.undo_close_tab.enabled),
                    ),
                    "tabs-focus-follows-mouse" => (
                        c.focus_follows_mouse,
                        Preference::FocusFollowsMouse(!c.focus_follows_mouse),
                    ),
                    "chat-auto-convert" => (
                        c.chat.auto_convert,
                        Preference::ChatAutoConvert(!c.chat.auto_convert),
                    ),
                    "chat-auto-rename-spaces" => (
                        c.chat.auto_rename_spaces,
                        Preference::ChatAutoRenameSpaces(!c.chat.auto_rename_spaces),
                    ),
                    "chat-glide" => (c.chat.glide, Preference::ChatGlide(!c.chat.glide)),
                    "chat-message-effects" => (
                        c.chat.message_effects,
                        Preference::ChatMessageEffects(!c.chat.message_effects),
                    ),
                    "chat-agent-modals" => (
                        c.chat.agent_modals,
                        Preference::ChatAgentModals(!c.chat.agent_modals),
                    ),
                    "chat-global-modals" => (
                        c.chat.global_modals,
                        Preference::ChatGlobalModals(!c.chat.global_modals),
                    ),
                    "chat-progress-pill" => (
                        c.chat.progress_pill,
                        Preference::ChatProgressPill(!c.chat.progress_pill),
                    ),
                    "chat-wrap-code" => (
                        c.chat.wrap_code,
                        Preference::ChatWrapCode(!c.chat.wrap_code),
                    ),
                    "chat-code-line-numbers" => (
                        c.chat.code_line_numbers,
                        Preference::ChatCodeLineNumbers(!c.chat.code_line_numbers),
                    ),
                    "chat-code-stripes" => (
                        c.chat.code_stripes,
                        Preference::ChatCodeStripes(!c.chat.code_stripes),
                    ),
                    "chat-link-previews" => (
                        c.chat.link_previews,
                        Preference::ChatLinkPreviews(!c.chat.link_previews),
                    ),
                    "notif-finished" => (
                        c.notifications.finished,
                        Preference::NotificationFinished(!c.notifications.finished),
                    ),
                    "remote-enabled" => (
                        c.remote.enabled,
                        Preference::Remote(RemoteEdit::Enabled(!c.remote.enabled)),
                    ),
                    "remote-keep-running" => (
                        c.remote.keep_running,
                        Preference::Remote(RemoteEdit::KeepRunning(!c.remote.keep_running)),
                    ),
                    _ => return None,
                };
                self.preference_toggle(control_id, checked, preference, cx)
            }
        };
        Some(self.stop_row_click(toggle))
    }

    fn stop_row_click(&self, control: Stateful<Div>) -> AnyElement {
        div()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(control)
            .into_any_element()
    }
}

//! Building a window: its effects run in a fixed order before the fields,
//! which stay sorted so parallel additions land on different lines.
// i18n: migrated

use super::{SheprdWindow, SurfaceSignal, function_keys, prefix};
#[cfg(feature = "integration-test")]
use crate::smoke;
use crate::{
    WINDOW_TITLE, avatars, endpoint, git, log_window, menu, preferences, sessions, sidebar,
    state::LiveState,
    terminal::{Selection, WheelAccumulator},
    updater,
};
use gpui::{prelude::*, *};
use sheprd_client::{ConnectOptions, ConnectTarget};
#[cfg(feature = "integration-test")]
use std::sync::Arc;
use std::time::Duration;

impl SheprdWindow {
    /// Runs [`Self::tick`] about once per frame, for as long as the view lives.
    pub(super) fn tick_every_frame(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let timer = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                timer.timer(Duration::from_millis(16)).await;
                // An update also fails while the window or app is busy, as in
                // a nested run loop: skip that tick, and stop only once the
                // view is gone.
                if this
                    .update_in(cx, |this, window, cx| this.tick(window, cx))
                    .is_err()
                    && this.upgrade().is_none()
                {
                    break;
                }
            }
        })
    }

    pub(crate) fn new(
        target: ConnectTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
        #[cfg(feature = "integration-test")] sidebar_test: bool,
    ) -> Self {
        #[cfg(feature = "integration-test")]
        let target = if sidebar_test {
            ConnectTarget::Socket("/unused-sidebar-fixture.sock".into())
        } else {
            target
        };
        // Found by what looks for main windows, whatever the window's root.
        super::main_window::MainWindow::register(window, cx);
        #[cfg(target_os = "linux")]
        crate::browser::linux::observe_window(window);
        let update_window = crate::update_panel::Panel::new(window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Created by the first window; each later one shares its PR answers.
        cx.default_global::<crate::pull_request::Shared>();
        let weak = cx.weak_entity();
        let (initial_theme, initial_icons, initial_rail) = cx
            .try_global::<crate::app::InitialAppearance>()
            .map(|appearance| {
                (
                    appearance.theme.clone(),
                    appearance.config.status_icons,
                    appearance.config.edge_rail,
                )
            })
            .unwrap_or_default();
        let indicators = sidebar::Indicators::new(
            None,
            initial_icons,
            initial_rail,
            matches!(
                cx.window_appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            ),
            &initial_theme,
        );
        let sidebar_view = cx.new(|_| sidebar::SidebarView::new(weak, indicators));
        let hosts = vec![cx.entity_id(), sidebar_view.entity_id()];
        let mark_layer = cx.new(|cx| crate::mark_layer::MarkLayer::new(window, hosts, cx));
        let poll = Self::tick_every_frame(window, cx);
        let appearance = cx
            .try_global::<crate::app::InitialAppearance>()
            .cloned()
            .unwrap_or_default();
        let crate::app::InitialAppearance {
            config,
            theme,
            error,
        } = appearance;
        // Effects run here in a fixed order, so the fields below can stay sorted.
        let configured_terminal_size = config.terminal.size;
        let menu_bar_visible = config.show_menu_bar;
        let status_bar_visible = config.status_bar.show;
        let mut gui_config_diagnostic = crate::config_diagnostic::ConfigDiagnostic::default();
        gui_config_diagnostic.sync_own(config.diagnostic().as_deref());
        let catalog = endpoint::Catalog::new(&target);
        let menu = menu::MenuState::new(cx);
        // Starts the thread that reads and saves the marks file.
        let teleport_marks = crate::teleport::Marks::start();
        let sidebar_search = sidebar::SidebarSearch::new(cx);
        let antigravity_sidebar = sidebar::antigravity::AntigravitySidebar::new(cx);
        let local_ports_search = crate::local_ports::LocalPortsSearch::new(cx);
        let security_search = crate::security::SecuritySearch::new(cx);
        let surface_signal = cx.new(|_| SurfaceSignal);
        let sidebar_invalidation = Self::invalidate_sidebar(cx);
        let host_theme = Self::observe_host_theme(cx);
        let browser = crate::browser::Browser::new(cx);
        let core_terminals = crate::core_terminals::CoreTerminals::shared(cx);
        // Another window, or an agent, may open or close a tab.
        let browser_tabs = cx.observe_global::<crate::browser::Store>(|_, cx| cx.notify());
        let agent_favorites = crate::agent_favorites::AgentFavorites::current(cx);
        let agent_favorites_changed = Self::observe_agent_favorites(cx);
        let agent_read = crate::agent_read::AgentRead::current(cx);
        let agent_read_changed = Self::observe_agent_read(cx);
        let chat_drafts = crate::chat::drafts::Drafts::current(cx);
        let chat_drafts_changed = Self::observe_chat_drafts(cx);
        let device_tags = crate::device_tags::DeviceTags::current(cx);
        let device_tags_changed = Self::observe_device_tags(cx);
        let worktree_notes = Self::observe_worktree_notes(window, cx);
        let notification_mutes = Self::observe_notification_mutes(cx);
        let space_progress = Self::observe_space_progress(cx);
        let prefix_interceptor = Self::intercept_prefix(window, cx);
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.active = window.is_window_active();
            if this.active {
                this.publish_server_keymap(cx);
                // Checkouts removed while another app was in front.
                this.recheck_removed_closed_projects(cx);
            } else {
                if this.menu.application.is_some() {
                    this.dismiss_menu(window, cx);
                }
                this.shift_taps.cancel();
                this.recent_panes.finish();
                this.disarm_prefix();
                this.cancel_terminal_mouse(cx);
                // A drag cut short is dropped; a selection kept for an
                // explicit copy outlives a trip to another window.
                if this.selection.as_ref().is_some_and(Selection::dragging) {
                    this.selection = None;
                }
                this.pressed_terminal_link = None;
            }
            this.report_focus();
            cx.notify();
        });
        let appearance_change = cx.observe_window_appearance(window, |this, _, cx| {
            this.apply_shared_theme(cx);
            this.apply_system_theme(cx);
            cx.notify();
        });
        let window_closed = Self::give_back_torn_tabs(cx);
        let terminal_focus = Self::leave_region_with_terminal(&focus, window, cx);
        let agent_guidance = cx.new(|_| crate::agent_guidance::State::default());
        let agent_guidance_changed = cx.observe(&agent_guidance, |_, _, cx| cx.notify());
        let mut this = Self {
            // keep-sorted start
            _activation: activation,
            _agent_favorites: agent_favorites_changed,
            _agent_guidance: agent_guidance_changed,
            _agent_read: agent_read_changed,
            _appearance: appearance_change,
            _browser_tabs: browser_tabs,
            _chat_drafts: chat_drafts_changed,
            _device_tags: device_tags_changed,
            _host_theme: host_theme,
            _notification_mutes: notification_mutes,
            _poll: poll,
            _prefix_interceptor: prefix_interceptor,
            _sidebar_invalidation: sidebar_invalidation,
            _space_progress: space_progress,
            _terminal_focus: terminal_focus,
            _window_closed: window_closed,
            _worktree_notes: worktree_notes,
            activation_deadline: None,
            active: window.is_window_active(),
            activity: Default::default(),
            agent_favorites,
            agent_group: None,
            agent_guidance,
            agent_read,
            agent_sort: preferences::AgentSort::default(),
            agent_sort_modified: false,
            announcement_scroll: ScrollHandle::default(),
            antigravity_sidebar,
            arrival: None,
            auto_rename: Default::default(),
            automations: Default::default(),
            avatars: None,
            backdrop: Default::default(),
            bell: crate::bell::Bell::default(),
            bots: Default::default(),
            bounds: Bounds::default(),
            browser,
            catalog,
            cell_width: 9.,
            chat_button_expiry: Default::default(),
            chat_drafts,
            chat_rail_folded: Vec::new(),
            chat_rail_hidden: Vec::new(),
            chat_rail_order: Vec::new(),
            chat_rail_width: crate::panel_resize::CHAT_RAIL,
            chat_turns: Default::default(),
            chats: Default::default(),
            checkpoints: Default::default(),
            chrome_region: None,
            ci_steps: Default::default(),
            #[cfg(feature = "cloud")]
            cloud_jobs: Default::default(),
            #[cfg(feature = "cloud")]
            cloud_setup: None,
            code_indexes: Default::default(),
            code_views: Default::default(),
            collapsed_repos: Default::default(),
            config,
            config_load: None,
            config_load_revision: 0,
            config_watch: None,
            configured_terminal_size,
            copy_mode: None,
            core_terminals,
            creations: Default::default(),
            daemon_text: Default::default(),
            deliveries: Default::default(),
            demo_journal: Default::default(),
            details_position: Default::default(),
            device_drag: None,
            device_filter: Default::default(),
            device_order: Vec::new(),
            device_tag_filter: None,
            device_tag_folds: Default::default(),
            device_tags,
            device_themes: Default::default(),
            devices_overview: Default::default(),
            dispatch_job: None,
            dispatch_setups: Default::default(),
            editor_open: None,
            editor_panes: Vec::new(),
            editor_returns: Vec::new(),
            endpoints: vec![endpoint::Endpoint::new(
                endpoint::LOCAL.into(),
                // i18n: data
                "Local".into(),
                target,
                true,
            )],
            fan_out: None,
            file_transfer: None,
            find: None,
            find_memory: Default::default(),
            finder_starting: false,
            flash: None,
            flash_motion: Default::default(),
            focus,
            front_watch: Default::default(),
            git: git::Git::default(),
            git_anchor: Default::default(),
            gui_config_diagnostic,
            held_keys: Default::default(),
            host_drops: sidebar::HostDrops::default(),
            hosted: false,
            hosted_full_header: None,
            hosted_menu_bar: false,
            hosted_menu_bar_seen: Default::default(),
            hosted_panel: false,
            hosted_panel_seen: Default::default(),
            hosts_popover: false,
            hover: None,
            hover_menu: None,
            hovered_terminal_link: false,
            icon_font_notice: Default::default(),
            #[cfg(feature = "integration-test")]
            input_probe: smoke::InputProbe::default(),
            install_warning_shown: false,
            integrations: Default::default(),
            kept_removals: Vec::new(),
            kept_scripts: Default::default(),
            kept_worktree_done: Vec::new(),
            key_layout: prefix::current_layout,
            key_press: function_keys::current_press,
            last_input: None,
            last_pointer: None,
            last_queued_options: None,
            last_typed: None,
            library: Default::default(),
            link_complaint: None,
            links: Default::default(),
            listening_ports: Default::default(),
            live: LiveState::default(),
            local_error: error,
            local_ports: Default::default(),
            local_ports_search,
            luau_new_worktree: false,
            machines: Default::default(),
            main_ci: Default::default(),
            mark_layer,
            marked: String::new(),
            marked_selection: None,
            memory: Default::default(),
            menu,
            menu_bar_visible,
            merged_cleanup: Default::default(),
            mod_panel_width: crate::panel_resize::MOD_PANEL,
            mods: Default::default(),
            nav_history: Default::default(),
            #[cfg(feature = "integration-test")]
            navigations: Default::default(),
            network_quality_seen: 0,
            next_orchestrator: 0,
            notes_width: crate::panel_resize::NOTES,
            notice_overflow: Default::default(),
            options: ConnectOptions::default(),
            orchestrator_events: Vec::new(),
            orchestrator_live: Default::default(),
            orchestrator_sampling: false,
            orchestrators: Default::default(),
            overview: crate::overview::Page::new(cx),
            painter: Default::default(),
            pane_carry: None,
            pending_images: Vec::new(),
            pending_input: Default::default(),
            pending_navigation: None,
            pending_releases: Vec::new(),
            pending_resize: None,
            pending_toast: None,
            port_forwards: Default::default(),
            pr_actions: Default::default(),
            prefix_armed: false,
            presentation: Default::default(),
            pressed_terminal_link: None,
            project_activity: Default::default(),
            rail_merge: Default::default(),
            rail_pulls: Default::default(),
            recent_panes: Default::default(),
            regions: Vec::new(),
            remote_browser: Vec::new(),
            remote_updates: Default::default(),
            remote_work: Default::default(),
            removal: None,
            resize_mode: false,
            review_files_width: crate::panel_resize::REVIEW_FILES,
            #[cfg(feature = "reviews")]
            review_services: Default::default(),
            reviews: Default::default(),
            route_prober: Default::default(),
            #[cfg(feature = "cloud")]
            sandbox_image_builds: Default::default(),
            scrollbar_drag: None,
            security: Default::default(),
            security_search,
            selected_endpoint: 0,
            selected_generation: 0,
            selection: None,
            selection_epoch: 0,
            selection_follow: Default::default(),
            sent_focus: None,
            server_keys: None,
            sessions: sessions::Sessions::default(),
            sessions_anchor: Default::default(),
            settings: Default::default(),
            shift_taps: Default::default(),
            sidebar_cull: Default::default(),
            sidebar_drag: None,
            sidebar_folded: Default::default(),
            sidebar_link: Default::default(),
            sidebar_modified: false,
            sidebar_nested_reveal: Default::default(),
            sidebar_nested_tab_reorder: Default::default(),
            sidebar_pin_reveal: Default::default(),
            sidebar_preferences: None,
            sidebar_revealed: Default::default(),
            sidebar_scroll: Default::default(),
            sidebar_search,
            sidebar_slide: Default::default(),
            sidebar_split: None,
            sidebar_split_modified: false,
            sidebar_start_pending: true,
            sidebar_view,
            sidebar_visible: true,
            sidebar_width: None,
            sound: Default::default(),
            space_selection: Default::default(),
            split_cursor: None,
            split_drag: None,
            status_bar_visible,
            status_overflow: Default::default(),
            strip_navigation_fits: true,
            suggestions: Default::default(),
            surface_signal,
            system_load: Default::default(),
            tab_drag: None,
            teleport: None,
            teleport_follow: None,
            teleport_marks,
            terminal_mouse: None,
            terminal_notes: Default::default(),
            theme,
            theme_light: crate::app::light_appearance(cx),
            title: WINDOW_TITLE.to_owned(),
            titlebar_width: 0.,
            toast_motion: Default::default(),
            toasts_hidden: false,
            tour: crate::tour::Tour::new(cx.focus_handle()),
            traces: Default::default(),
            tunnels: Default::default(),
            update_window,
            updater: updater::Updater::default(),
            usage: Default::default(),
            usage_activity: Default::default(),
            usage_you: Default::default(),
            version_notice_shown: false,
            viewer: Default::default(),
            viewport_width: 0.,
            wake: endpoint::WakeClock::now(),
            wheel: WheelAccumulator::default(),
            workspace_drag: None,
            worktree_origins: Default::default(),
            worktree_script: None,
            wsl_paste: None,
            zen: Default::default(),
            // keep-sorted end
        };
        // Quitting need not drop this window, so its SSH children (port
        // forwards and listening-port tunnels) are killed here rather than
        // left forwarding after the app is gone.
        cx.on_app_quit(|this, cx| {
            this.port_forwards.stop_all();
            this.tunnels.close_all();
            this.flush_undo_close();
            let memory_flush = this.flush_memory_on_quit(cx);
            async move {
                memory_flush.await;
            }
        })
        .detach();
        // Closing the window, the tabs it hid for undo still close, and any
        // staged memory deletions commit before app exit.
        cx.on_release(|this, cx| {
            this.flush_undo_close();
            this.flush_memory_on_release(cx);
        })
        .detach();
        #[cfg(feature = "integration-test")]
        if sidebar_test {
            this._poll = Task::ready(());
            this.live.snapshot = Some(Arc::new(sidebar::layout_tests::snapshot(40)));
            this.endpoints[0].live = this.live.clone();
            if let Ok(mut inbox) = this.endpoints[0].connection.inbox.lock() {
                *inbox = this.live.clone();
            }
            return this;
        }
        // GPUI's `TestScheduler` rejects waking a foreground task from an
        // OS thread; tests drive endpoint updates explicitly via `tick()`.
        if !cx.is_test() {
            let (wake_tx, wake_rx) = crate::wake::pair();
            this.catalog.set_surface_wake(wake_tx.clone());
            this.endpoints[0].connection.set_notifier(wake_tx);
            cx.spawn_in(window, async move |this, cx| {
                while wake_rx.recv().await {
                    if this
                        .update_in(cx, |this, window, cx| {
                            if this
                                .endpoints
                                .iter()
                                .any(|endpoint| endpoint.connection.has_update())
                                || this.group_terminals_updated()
                            {
                                this.tick(window, cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        this.sidebar_preferences = this.endpoints[0]
            .connection
            .target
            .socket_path()
            .ok()
            .map(|path| preferences::Preferences::new(&path));
        this.avatars = Some(avatars::Avatars::new());
        this.reconnect(cx);
        log_window::set_appearance(&this.config, &this.theme, cx);
        this.load_gui_config(cx);
        this.load_shared_settings(cx);
        this.watch_gui_config(cx);
        this
    }
}

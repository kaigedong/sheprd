//! Top-level rendering for [`SettingsWindow`].

use super::*;

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.caption.sync(window, &self.theme);
        let guide = self
            .source
            .upgrade()
            .map(|source| source.read(cx).agent_guidance.clone());
        if self._guidance.is_none()
            && let Some(guide) = &guide
        {
            self._guidance = Some(cx.observe(guide, |_, _, cx| cx.notify()));
        }
        let searching = self.showing_search();
        let heading = if searching {
            fl!("settings-results")
        } else {
            self.section.label()
        };
        self.viewport_width = f32::from(window.viewport_size().width);
        let content = if searching {
            self.render_search_results(cx)
        } else {
            match self.section {
                Section::Theme => self.render_theme(window, cx),
                Section::Integrations => self.render_integration_controls(cx),
                Section::Plugins => self.render_plugin_controls(cx),
                Section::Providers => self.render_providers(cx),
                Section::Code => self.render_code_controls(window, cx),
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                Section::Machines => self.render_machines(cx),
                Section::RemoteControl => self.render_remote_control(cx),
                Section::ServerDeploy => self.render_server_deploy(cx),
                Section::Fleet => self.render_fleet(cx),
                #[cfg(feature = "cloud")]
                Section::CloudDevices => self.render_cloud_devices(cx),
                _ => self.render_controls(window, cx),
            }
        };
        let body_toolbar = self.body_toolbar(cx);
        let hero = (!searching).then(|| {
            let title = if self.section.is_pane_root() {
                self.section.pane().label()
            } else {
                self.section.label()
            };
            ui::hero(
                &self.theme,
                self.section.icon(),
                self.section.squircle_color(),
                title,
                self.section.lead(),
            )
        });
        let navigation = self.navigation(cx);
        let font_picker = self.render_control_font_picker(window, cx);
        let this = cx.entity().downgrade();
        let header = crate::titlebar::header(&self.theme, window, move |window, cx| {
            let _ = this.update(cx, |view, cx| view.close(window, cx));
        });
        let theme = &self.theme;
        let root = div()
            .key_context("SettingsWindow")
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::settings_key))
            .on_action(cx.listener(|this, action: &crate::RunCommand, window, cx| {
                match action.command {
                    // Its own close path, which saves pending edits first.
                    crate::controls::Command::CloseWindow => this.close(window, cx),
                    command if crate::window::run_window_command(command, window, cx) => {}
                    crate::controls::Command::Settings => window.activate_window(),
                    crate::controls::Command::NewWindow => {
                        if let Some(target) = this.additional_window_target(cx) {
                            crate::app::open_additional_window(target, cx);
                        }
                    }
                    _ => {}
                }
                // Session commands never cross from this independent root to
                // the integration source, even when it is still alive.
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|this, _: &Close, window, cx| {
                cx.stop_propagation();
                this.close(window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_font(&self.config.ui)
            .text_size(px(12.))
            .line_height(px(18.))
            .bg(rgb(theme.background))
            .text_color(rgb(theme.foreground))
            .text_start()
            .children(header)
            .child(
                div().flex_none().h(px(guide
                    .as_ref()
                    .map_or(0., |guide| 92. * guide.read(cx).shown()))),
            )
            .child(
                div().flex_1().min_h_0().row().child(navigation).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(body_toolbar)
                        .child(
                            self.scroll_area(
                                scrollbar::Pane::Body,
                                div()
                                    .id("settings-body")
                                    .debug_selector(|| "settings-body".into())
                                    .role(Role::TabPanel)
                                    .aria_label(heading.clone())
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.body_scroll)
                                    .px(px(24.))
                                    .py(px(18.))
                                    .children(hero)
                                    .child(content),
                                cx,
                            ),
                        ),
                ),
            )
            .child(self.footer(cx))
            .children(font_picker);
        let root = root.children(self.guidance_highlight(guide.as_ref(), cx));
        let root = root.children(
            guide
                .as_ref()
                .and_then(|guide| crate::agent_guidance::banner(guide, &self.theme, window, cx)),
        );
        let root = root.children(self.voice_sheet(window, cx));
        let border = self.theme.active;
        crate::titlebar::frame(window, border, false, root)
    }
}

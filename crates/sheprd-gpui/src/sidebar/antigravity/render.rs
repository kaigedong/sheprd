//! GPUI rendering for the DeepSeek-style Antigravity sessions sidebar view.
//! Session rows, hover actions, and inline rename live in [`super::row`].

use chrono::Utc;
use gpui::{prelude::*, *};

use crate::{SheprdWindow, config::corners, fonts::StyledFont as _, sidebar::line_height};

use super::{
    EXPAND_PAGE_SIZE, INITIAL_VISIBLE_PER_WORKSPACE, LiveSessions, RefreshMode, SessionIndicator,
    store::{SessionFilter, WorkspaceGroupIdx},
};

/// Shared theme tokens and timestamp passed down the sidebar render tree.
#[derive(Clone, Copy)]
pub(super) struct SidebarPalette<'a> {
    pub(super) theme: &'a crate::config::Theme,
    pub(super) hover_bg: Rgba,
    pub(super) soft_hover: Rgba,
    pub(super) accent: u32,
    pub(super) working_color: u32,
    pub(super) unread_color: u32,
    pub(super) subtext: u32,
    pub(super) font_size: f32,
    pub(super) now_unix: i64,
}

impl SheprdWindow {
    /// Compact single-row title trigger placed inside `panel_title` so the
    /// sidebar keeps a single clean header row (`工作区 ▾` ↔ `Antigravity 会话 ▾`).
    pub(crate) fn render_antigravity_title_switch(
        &self,
        workspaces_label: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let active = self.antigravity_sidebar.is_active_view();
        let hover_bg = rgba((theme.active << 8) | 0x90);
        let accent = theme.primary();
        let subtext = theme.subtext();
        let title_text = if active {
            SharedString::new_static("Antigravity 会话")
        } else {
            SharedString::from(workspaces_label.to_uppercase())
        };

        div().flex_1().min_w_0().flex().items_center().child(
            div()
                .id("ag-title-view-switch")
                .px(px(6.))
                .py(px(3.))
                .ml(px(-6.))
                .rounded(px(6.))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(5.))
                .max_w_full()
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_antigravity_sessions_view(!active, cx);
                }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(if active { theme.foreground } else { subtext }))
                        .child(title_text),
                )
                .child(
                    svg()
                        .path("icons/chevron-down.svg")
                        .size(px(11.))
                        .flex_none()
                        .text_color(rgb(if active { accent } else { subtext })),
                ),
        )
    }

    /// Flex-growing wrapper used inside `render_sidebar` when active.
    pub(crate) fn render_antigravity_sessions_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex_1()
            .min_h_0()
            .child(self.render_antigravity_sessions_region(window, cx))
    }

    /// Renders the Antigravity Sessions sidebar region mounted by Moonframe's
    /// `worktrees` mod or by `render_sidebar` when the Antigravity view is active.
    pub(crate) fn render_antigravity_sessions_region(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.maybe_schedule_antigravity_refresh(cx);

        // Only sync SearchInput appearance when that input is actually mounted.
        if self.antigravity_sidebar.search_open {
            let font = self.config.sidebar.clone();
            let theme = self.theme.clone();
            self.antigravity_sidebar
                .search_input
                .clone()
                .update(cx, |field, cx| {
                    field.set_appearance(font, theme, cx);
                });
        }
        if self.antigravity_sidebar.renaming_session_id.is_some() {
            let font = self.config.sidebar.clone();
            let theme = self.theme.clone();
            self.antigravity_sidebar
                .rename_input
                .clone()
                .update(cx, |field, cx| {
                    field.set_appearance(font, theme, cx);
                });
        }
        if self.antigravity_sidebar.adding_remote_ws {
            let font = self.config.sidebar.clone();
            let theme = self.theme.clone();
            self.antigravity_sidebar
                .remote_ws_input
                .clone()
                .update(cx, |field, cx| {
                    field.set_appearance(font, theme, cx);
                });
        }

        let theme = &self.theme;
        let font = &self.config.sidebar;
        let focused_session_id = self
            .focused_core_key(window, cx)
            .or_else(|| {
                self.live
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.focused_pane_id.clone())
            })
            .and_then(|pane_id| {
                self.chats
                    .pane(&pane_id)
                    .filter(|pane| self.pane_matches_active_antigravity_endpoint(pane))
                    .and_then(|pane| pane.session.transcript().session.as_ref())
                    .map(|info| info.id.as_str())
            });
        let live = self.live_antigravity_sessions(focused_session_id, cx);

        let indicators = crate::sidebar::Indicators::new(
            self.settings.shared.as_ref(),
            self.config.status_icons,
            self.config.edge_rail,
            matches!(
                cx.window_appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            ),
            theme,
        );
        let total_visible = self.antigravity_sidebar.visible_count();
        let palette = SidebarPalette {
            theme,
            // Opaque fill so the right-edge hover overlay (⋯ / archive / pin)
            // completely masks title text underneath without bleed-through.
            hover_bg: rgba((theme.active << 8) | 0xFF),
            soft_hover: rgba((theme.active << 8) | 0x7A),
            accent: theme.primary(),
            working_color: indicators.color(sheprd_client::protocol::AgentStatus::Working),
            unread_color: theme.ink(theme.palette[4]),
            subtext: theme.subtext(),
            font_size: font.size,
            now_unix: Utc::now().timestamp(),
        };

        let toolbar = self.render_ag_toolbar(total_visible, palette, cx);
        let search_bar = self
            .antigravity_sidebar
            .search_open
            .then(|| self.render_ag_search_bar(palette, cx));
        let filter_bar = self
            .antigravity_sidebar
            .filter_open
            .then(|| self.render_ag_filter_bar(palette, cx));
        let remote_ws_bar = self
            .antigravity_sidebar
            .adding_remote_ws
            .then(|| self.render_ag_remote_ws_bar(palette, cx));

        let list = self
            .antigravity_sidebar
            .with_grouped_indices(&live.open_ids, |groups| {
                let mut list = div()
                    .id("antigravity-sessions-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.antigravity_sidebar.scroll)
                    .px(px(6.))
                    .py(px(4.))
                    .gap(px(2.));

                if self.antigravity_sidebar.loading && groups.is_empty() {
                    let msg = if self.antigravity_sidebar.is_remote() {
                        format!(
                            "正在加载远程主机 {} 的 Antigravity 会话…",
                            self.antigravity_sidebar.active_endpoint_label
                        )
                    } else {
                        "正在加载本地 Antigravity 会话…".to_owned()
                    };
                    list = list.child(
                        div()
                            .px(px(10.))
                            .py(px(16.))
                            .text_color(rgb(palette.subtext))
                            .child(msg),
                    );
                } else if let Some(err) = &self.antigravity_sidebar.error {
                    list = list.child(
                        div()
                            .px(px(10.))
                            .py(px(12.))
                            .text_color(rgb(theme.palette[1]))
                            .child(format!("读取会话失败: {err}")),
                    );
                } else if groups.is_empty() {
                    let empty_msg = if !self.antigravity_sidebar.query.trim().is_empty() {
                        "没有匹配的 Antigravity 会话"
                    } else if self.antigravity_sidebar.filter == SessionFilter::Archived {
                        "还没有已归档的会话"
                    } else {
                        "暂无本地 Antigravity 会话"
                    };
                    list = list.child(
                        div()
                            .px(px(10.))
                            .py(px(16.))
                            .text_color(rgb(palette.subtext))
                            .child(empty_msg),
                    );
                } else {
                    for (ws_idx, group) in groups.iter().enumerate() {
                        list = list.child(
                            self.render_ag_workspace_group(ws_idx, group, &live, palette, cx),
                        );
                    }
                }
                list
            });

        let footer_label = if self.antigravity_sidebar.is_remote() {
            let host = &self.antigravity_sidebar.active_endpoint_label;
            format!("远程 {host} · {total_visible} 个会话")
        } else {
            format!("Antigravity · {total_visible} 个本地会话")
        };
        let footer_dot = if self.antigravity_sidebar.is_remote() {
            palette.unread_color
        } else {
            theme.palette[2]
        };
        let footer = div()
            .flex_none()
            .h(px(28.))
            .px(px(10.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .flex()
            .items_center()
            .justify_between()
            .text_size(px((font.size - 1.5).max(10.5)))
            .text_color(rgb(palette.subtext))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .child(
                        div()
                            .size(px(6.))
                            .flex_none()
                            .rounded_full()
                            .bg(rgb(footer_dot)),
                    )
                    .child(div().min_w_0().truncate().child(footer_label)),
            )
            .child(div().flex_none().child("ACP resume"));

        div()
            .id("antigravity-sessions-region")
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .text_font(font)
            .text_size(px(font.size))
            .line_height(px(line_height(font)))
            .text_color(rgb(theme.foreground))
            .bg(self.fill().panel(theme.sidebar_background()))
            .child(toolbar)
            .children(search_bar)
            .children(filter_bar)
            .children(remote_ws_bar)
            .child(list)
            .child(footer)
            .into_any_element()
    }

    fn render_ag_toolbar(
        &self,
        total_visible: usize,
        p: SidebarPalette<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        let search_open = self.antigravity_sidebar.search_open;
        let filter_open = self.antigravity_sidebar.filter_open;
        let filter_active = self.antigravity_sidebar.filter != SessionFilter::All;

        div()
            .flex_none()
            .px(px(10.))
            .py(px(5.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px((p.font_size - 1.).max(11.)))
                    .text_color(rgb(p.subtext))
                    .child(format!("工作区 ({total_visible})")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("ag-toggle-search")
                            .size(px(24.))
                            .rounded(px(corners::SMALL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(search_open, |el| el.bg(p.soft_hover))
                            .hover(move |s| s.bg(p.soft_hover))
                            .child(
                                svg().path("icons/search.svg").size(px(13.)).text_color(rgb(
                                    if search_open { p.accent } else { p.subtext },
                                )),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.antigravity_sidebar.search_open =
                                    !this.antigravity_sidebar.search_open;
                                if this.antigravity_sidebar.search_open {
                                    let focus = this
                                        .antigravity_sidebar
                                        .search_input
                                        .read(cx)
                                        .focus
                                        .clone();
                                    window.focus(&focus, cx);
                                } else {
                                    this.antigravity_sidebar.query.clear();
                                    this.antigravity_sidebar.fts_hits = None;
                                    this.antigravity_sidebar
                                        .search_input
                                        .update(cx, |input, cx| input.clear(cx));
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("ag-toggle-filter")
                            .size(px(24.))
                            .rounded(px(corners::SMALL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .when(filter_open || filter_active, |el| el.bg(p.soft_hover))
                            .hover(move |s| s.bg(p.soft_hover))
                            .child(
                                svg()
                                    .path("icons/sessions.svg")
                                    .size(px(13.))
                                    .text_color(rgb(if filter_open || filter_active {
                                        p.accent
                                    } else {
                                        p.subtext
                                    })),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.antigravity_sidebar.filter_open =
                                    !this.antigravity_sidebar.filter_open;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("ag-refresh")
                            .size(px(24.))
                            .rounded(px(corners::SMALL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.soft_hover))
                            .child(
                                svg()
                                    .path("icons/refresh.svg")
                                    .size(px(13.))
                                    .text_color(rgb(p.subtext)),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_antigravity_sessions(RefreshMode::Force, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("ag-add-workspace")
                            .size(px(24.))
                            .rounded(px(corners::SMALL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.soft_hover))
                            .child(
                                svg()
                                    .path("icons/folder-plus.svg")
                                    .size(px(14.))
                                    .text_color(rgb(p.theme.foreground)),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.prompt_add_antigravity_workspace(window, cx);
                            })),
                    ),
            )
    }

    fn render_ag_search_bar(&self, p: SidebarPalette<'_>, cx: &mut Context<Self>) -> Div {
        let has_query = !self.antigravity_sidebar.query.is_empty();
        div().flex_none().px(px(10.)).pb(px(6.)).child(
            div()
                .px(px(8.))
                .py(px(4.))
                .rounded(px(7.))
                .bg(rgb(p.theme.surface))
                .border_1()
                .border_color(rgb(p.theme.active))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    svg()
                        .path("icons/search.svg")
                        .size(px(12.))
                        .flex_none()
                        .text_color(rgb(p.subtext)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.antigravity_sidebar.search_input.clone()),
                )
                .when(has_query, |el| {
                    el.child(
                        div()
                            .id("ag-clear-search")
                            .cursor_pointer()
                            .px(px(3.))
                            .text_color(rgb(p.subtext))
                            .child("×")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.antigravity_sidebar.query.clear();
                                this.antigravity_sidebar.fts_hits = None;
                                this.antigravity_sidebar
                                    .search_input
                                    .update(cx, |input, cx| input.clear(cx));
                                cx.notify();
                            })),
                    )
                }),
        )
    }

    fn render_ag_filter_bar(&self, p: SidebarPalette<'_>, cx: &mut Context<Self>) -> Div {
        let current = self.antigravity_sidebar.filter;
        let chips = [
            (SessionFilter::All, "全部"),
            (SessionFilter::Open, "已打开"),
            (SessionFilter::Closed, "已关闭"),
            (SessionFilter::Archived, "已归档"),
        ];
        let mut row = div()
            .flex_none()
            .px(px(10.))
            .pb(px(6.))
            .flex()
            .flex_wrap()
            .gap(px(4.));
        for (idx, (mode, label)) in chips.into_iter().enumerate() {
            let active = current == mode;
            row = row.child(
                div()
                    .id(("ag-filter", idx))
                    .px(px(8.))
                    .py(px(2.))
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px((p.font_size - 1.5).max(10.5)))
                    .border_1()
                    .border_color(rgb(if active { p.accent } else { p.theme.active }))
                    .bg(if active {
                        rgba((p.accent << 8) | 0x22)
                    } else {
                        rgba(0)
                    })
                    .text_color(rgb(if active { p.accent } else { p.subtext }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.antigravity_sidebar.filter = mode;
                        cx.notify();
                    })),
            );
        }
        row
    }

    fn render_ag_remote_ws_bar(&self, p: SidebarPalette<'_>, cx: &mut Context<Self>) -> Div {
        div().flex_none().px(px(10.)).pb(px(6.)).child(
            div()
                .px(px(8.))
                .py(px(4.))
                .rounded(px(7.))
                .bg(rgb(p.theme.surface))
                .border_1()
                .border_color(rgb(p.accent))
                .flex()
                .items_center()
                .gap(px(6.))
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    match event.keystroke.key.as_str() {
                        "enter" => {
                            cx.stop_propagation();
                            this.commit_add_remote_workspace(cx);
                        }
                        "escape" => {
                            cx.stop_propagation();
                            this.cancel_add_remote_workspace(cx);
                        }
                        _ => {}
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.antigravity_sidebar.remote_ws_input.clone()),
                )
                .child(
                    div()
                        .id("ag-remote-ws-add")
                        .cursor_pointer()
                        .text_size(px((p.font_size - 1.5).max(10.5)))
                        .text_color(rgb(p.accent))
                        .child("添加")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit_add_remote_workspace(cx);
                        })),
                )
                .child(
                    div()
                        .id("ag-remote-ws-cancel")
                        .cursor_pointer()
                        .text_size(px((p.font_size - 1.5).max(10.5)))
                        .text_color(rgb(p.subtext))
                        .child("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_add_remote_workspace(cx);
                        })),
                ),
        )
    }

    fn render_ag_workspace_group(
        &self,
        ws_idx: usize,
        group: &WorkspaceGroupIdx,
        live: &LiveSessions<'_>,
        p: SidebarPalette<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        let sessions = &self.antigravity_sidebar.sessions;
        let searching = !self.antigravity_sidebar.query.trim().is_empty();
        let collapsed = !searching
            && self
                .antigravity_sidebar
                .prefs
                .collapsed_workspaces
                .contains(&group.key);
        let has_open = group
            .session_indices
            .iter()
            .any(|&i| live.open_ids.contains(sessions[i].id.as_str()));
        let has_unread = group.session_indices.iter().any(|&i| {
            live.indicators.get(sessions[i].id.as_str()).copied() == Some(SessionIndicator::Unread)
        });
        let ws_key = group.key.clone();
        let ws_new_key = group.key.clone();
        let ws_empty_key = group.key.clone();
        let ws_remove_key = group.key.clone();
        let ws_path = group.path.clone();
        let ws_empty_path = group.path.clone();
        let is_empty_added = group.session_indices.is_empty()
            && self
                .antigravity_sidebar
                .prefs
                .added_workspaces
                .iter()
                .any(|ws| ws.path.to_string_lossy() == group.key);
        let fg = p.theme.foreground;
        let folder_color = if !collapsed || has_open {
            p.accent
        } else {
            p.subtext
        };

        let header = div()
            .id(("ag-ws-row", ws_idx))
            .group(group.group_name.clone())
            .px(px(6.))
            .py(px(5.))
            .rounded(px(8.))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(4.))
            .hover(move |s| s.bg(p.soft_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_antigravity_workspace_fold(&ws_key, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .flex_1()
                    .child(
                        svg()
                            .path(if collapsed {
                                "icons/chevron-right.svg"
                            } else {
                                "icons/chevron-down.svg"
                            })
                            .size(px(11.))
                            .flex_none()
                            .text_color(rgb(p.subtext)),
                    )
                    .child(
                        svg()
                            .path("icons/folder.svg")
                            .size(px(14.))
                            .flex_none()
                            .text_color(rgb(folder_color)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(group.name.clone()),
                    )
                    .when(collapsed && has_unread, |el| {
                        el.child(
                            div()
                                .size(px(7.))
                                .flex_none()
                                .rounded_full()
                                .bg(rgb(p.unread_color)),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .opacity(0.)
                    .group_hover(group.group_name.clone(), |s| s.opacity(1.))
                    .when(is_empty_added, |el| {
                        el.child(
                            div()
                                .id(("ag-ws-rm", ws_idx))
                                .size(px(22.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(rgb(p.subtext))
                                .hover(move |s| s.bg(p.hover_bg).text_color(rgb(fg)))
                                .child("×")
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_added_antigravity_workspace(&ws_remove_key, cx);
                                })),
                        )
                    })
                    .child(
                        div()
                            .id(("ag-ws-new", ws_idx))
                            .size(px(22.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |s| s.bg(p.hover_bg))
                            .child(
                                svg()
                                    .path("icons/plus.svg")
                                    .size(px(13.))
                                    .text_color(rgb(fg)),
                            )
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.start_new_antigravity_chat_in(
                                    Some(&ws_new_key),
                                    ws_path.clone(),
                                    cx,
                                );
                            })),
                    ),
            );

        let mut col = div().flex().flex_col().gap(px(1.)).child(header);
        if collapsed {
            return col;
        }

        if group.session_indices.is_empty() {
            return col.child(
                div()
                    .id(("ag-ws-empty-new", ws_idx))
                    .pl(px(38.))
                    .pr(px(8.))
                    .py(px(5.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_size(px((p.font_size - 1.).max(11.)))
                    .text_color(rgb(p.subtext))
                    .hover(move |s| s.bg(p.soft_hover).text_color(rgb(fg)))
                    .child("暂无会话 · 点击新建")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_new_antigravity_chat_in(
                            Some(&ws_empty_key),
                            ws_empty_path.clone(),
                            cx,
                        );
                    })),
            );
        }

        let limit = if searching {
            group.session_indices.len().min(EXPAND_PAGE_SIZE * 2)
        } else {
            self.antigravity_sidebar
                .expanded_limits
                .get(&group.key)
                .copied()
                .unwrap_or(INITIAL_VISIBLE_PER_WORKSPACE)
        };
        let visible_len = group.session_indices.len().min(limit);
        let hidden_count = group.session_indices.len().saturating_sub(visible_len);

        for &session_idx in group.session_indices.iter().take(visible_len) {
            col = col.child(self.render_ag_session_row(
                session_idx,
                &sessions[session_idx],
                live,
                p,
                cx,
            ));
        }

        if hidden_count > 0 {
            let expand_key = group.key.clone();
            let next_limit = visible_len + EXPAND_PAGE_SIZE;
            let fg = p.theme.foreground;
            let label = if hidden_count <= EXPAND_PAGE_SIZE {
                format!("展开其余 {hidden_count} 个会话")
            } else {
                format!("展开更多 {EXPAND_PAGE_SIZE} 个（剩余 {hidden_count}）")
            };
            col = col.child(
                div()
                    .id(("ag-more", ws_idx))
                    .pl(px(34.))
                    .pr(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px((p.font_size - 1.).max(11.)))
                    .text_color(rgb(p.subtext))
                    .hover(move |s| s.bg(p.soft_hover).text_color(rgb(fg)))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.antigravity_sidebar
                            .expanded_limits
                            .insert(expand_key.clone(), next_limit);
                        cx.notify();
                    })),
            );
        }

        col
    }
}

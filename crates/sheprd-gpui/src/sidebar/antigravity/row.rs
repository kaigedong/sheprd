//! Session row, DeepSeek-style hover action overlay, inline menu, and inline
//! rename row for the Antigravity sidebar. Uses tuple `ElementId`s and
//! precomputed `SharedString`s to avoid per-frame `format!` heap allocations.

use std::time::Duration;

use gpui::{prelude::*, *};

use crate::SheprdWindow;

use super::{
    LiveSessions, SessionIndicator,
    render::SidebarPalette,
    store::{AntigravitySession, format_relative_time},
};

impl SheprdWindow {
    pub(super) fn render_ag_session_row(
        &self,
        session_idx: usize,
        session: &AntigravitySession,
        live: &LiveSessions<'_>,
        p: SidebarPalette<'_>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id_str = session.id.as_str();
        let is_open = live.open_ids.contains(id_str);
        let is_focused = live.focused_id == Some(id_str);
        let indicator = live
            .indicators
            .get(id_str)
            .copied()
            .unwrap_or(SessionIndicator::None);
        let is_unread = indicator == SessionIndicator::Unread;
        let is_pinned = self.antigravity_sidebar.prefs.pinned.contains(id_str);
        let is_archived = self.antigravity_sidebar.prefs.archived.contains(id_str);
        let menu_open = self.antigravity_sidebar.menu_session_id.as_deref() == Some(id_str);
        let moving = self.antigravity_sidebar.moving_session_id.as_deref() == Some(id_str);
        let renaming = self.antigravity_sidebar.renaming_session_id.as_deref() == Some(id_str);

        if renaming {
            return self.render_ag_rename_row(p, cx);
        }

        let title = session.display_title_shared(&self.antigravity_sidebar.prefs);
        let rel_time = format_relative_time(session.last_modified_unix, p.now_unix);
        let row_group = session.row_group.clone();
        let fg = p.theme.foreground;
        let action_hover_bg = rgba((fg << 8) | 0x16);

        // DeepSeek-style left indicator:
        // - Unread reply (unfocused session with new output): solid blue dot.
        // - Working / starting: smooth rotating orbit arc matching Sheprd's
        //   native working status color (warm amber/gold by default).
        // - Read / idle / closed: clean empty slot (no dot).
        let status_mark: Option<AnyElement> = match indicator {
            SessionIndicator::Unread => Some(
                div()
                    .size(px(7.5))
                    .rounded_full()
                    .bg(rgb(p.unread_color))
                    .into_any_element(),
            ),
            SessionIndicator::Working => Some(
                svg()
                    .path("icons/status-orbit.svg")
                    .size(px(13.))
                    .flex_none()
                    .text_color(rgb(p.working_color))
                    .with_animation(
                        ("ag-working-orbit", session_idx),
                        Animation::new(crate::motion::duration(Duration::from_millis(900)))
                            .repeat_synced()
                            .with_max_fps(crate::mark_layer::MAX_FPS),
                        |icon, delta| {
                            icon.with_transformation(Transformation::rotate(percentage(delta)))
                        },
                    )
                    .into_any_element(),
            ),
            SessionIndicator::None => None,
        };

        let more_id = session.id.clone();
        let archive_id = session.id.clone();
        let pin_id = session.id.clone();

        let row =
            div()
                .id(("ag-session", session_idx))
                .group(row_group.clone())
                .relative()
                .pl(px(16.))
                .pr(px(8.))
                .py(px(6.))
                .rounded(px(9.))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(is_focused || menu_open, |el| el.bg(p.hover_bg))
                .group_hover(row_group.clone(), move |s| s.bg(p.hover_bg))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_or_resume_antigravity_session(session_idx, window, cx);
                }))
                // Left status indicator: fades out cleanly on hover (matches DeepSeek).
                .child(
                    div()
                        .size(px(14.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(menu_open, |el| el.opacity(0.))
                        .group_hover(row_group.clone(), |s| s.opacity(0.))
                        .children(status_mark),
                )
                // Title gets full width when unhovered (no 74px reservation eating title space).
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(if is_open || is_focused || is_unread {
                            fg
                        } else {
                            p.subtext
                        }))
                        .when(is_focused || is_unread, |el| {
                            el.font_weight(FontWeight::MEDIUM)
                        })
                        .group_hover(row_group.clone(), move |s| s.text_color(rgb(fg)))
                        .child(title.clone()),
                )
                // Natural-width relative time + pin mark, hidden on hover.
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .when(menu_open, |el| el.opacity(0.))
                        .group_hover(row_group.clone(), |s| s.opacity(0.))
                        .when(is_pinned, |el| {
                            el.child(
                                svg()
                                    .path("icons/pin.svg")
                                    .size(px(11.))
                                    .text_color(rgb(p.accent)),
                            )
                        })
                        .child(
                            div()
                                .text_size(px((p.font_size - 1.5).max(10.5)))
                                .text_color(rgb(p.subtext))
                                .child(rel_time),
                        ),
                )
                // Hover overlay capsule pinned to the right edge: ⋯ | Archive | Pin.
                // Uses opaque `p.hover_bg` matching the hovered row fill so title
                // text underneath is cleanly masked with zero bleed-through.
                .child(
                    div()
                        .absolute()
                        .right(px(6.))
                        .top(px(2.))
                        .bottom(px(2.))
                        .pl(px(10.))
                        .pr(px(2.))
                        .rounded(px(7.))
                        .bg(p.hover_bg)
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .when(!menu_open, |el| el.opacity(0.))
                        .group_hover(row_group, |s| s.opacity(1.))
                        .child(
                            div()
                                .id(("ag-more-btn", session_idx))
                                .size(px(22.))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(action_hover_bg))
                                .child(
                                    svg()
                                        .path("icons/more.svg")
                                        .size(px(13.))
                                        .text_color(rgb(fg)),
                                )
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this.antigravity_sidebar.menu_session_id.as_deref()
                                        == Some(more_id.as_str())
                                    {
                                        this.antigravity_sidebar.menu_session_id = None;
                                    } else {
                                        this.antigravity_sidebar.menu_session_id =
                                            Some(more_id.clone());
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id(("ag-archive-btn", session_idx))
                                .size(px(22.))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(action_hover_bg))
                                .child(svg().path("icons/archive.svg").size(px(13.)).text_color(
                                    rgb(if is_archived { p.accent } else { p.subtext }),
                                ))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_archive_antigravity_session(&archive_id, cx);
                                })),
                        )
                        .child(
                            div()
                                .id(("ag-pin-btn", session_idx))
                                .size(px(22.))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(action_hover_bg))
                                .child(
                                    svg().path("icons/pin.svg").size(px(13.)).text_color(rgb(
                                        if is_pinned { p.accent } else { p.subtext },
                                    )),
                                )
                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_pin_antigravity_session(&pin_id, cx);
                                })),
                        ),
                );

        if !menu_open {
            return div().child(row);
        }

        let rename_id = session.id.clone();
        let rename_title = title.to_string();
        let copy_id = session.id.clone();
        let move_toggle_id = session.id.clone();
        let arch_id = session.id.clone();

        let action_bar = div()
            .ml(px(26.))
            .mr(px(8.))
            .mt(px(2.))
            .mb(px(4.))
            .px(px(6.))
            .py(px(4.))
            .rounded(px(8.))
            .bg(rgb(p.theme.surface))
            .border_1()
            .border_color(rgb(p.theme.active))
            .flex()
            .flex_wrap()
            .gap(px(4.))
            .text_size(px((p.font_size - 1.5).max(10.5)))
            .child(
                div()
                    .id(("ag-act-rename", session_idx))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.soft_hover))
                    .child("重命名")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.begin_rename_antigravity_session(
                            &rename_id,
                            &rename_title,
                            window,
                            cx,
                        );
                    })),
            )
            .child(
                div()
                    .id(("ag-act-move", session_idx))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(moving, |el| el.text_color(rgb(p.accent)))
                    .hover(move |s| s.bg(p.soft_hover))
                    .child("移动工作区")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.antigravity_sidebar.moving_session_id.as_deref()
                            == Some(move_toggle_id.as_str())
                        {
                            this.antigravity_sidebar.moving_session_id = None;
                        } else {
                            this.antigravity_sidebar.moving_session_id =
                                Some(move_toggle_id.clone());
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id(("ag-act-copy", session_idx))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.soft_hover))
                    .child("复制 ID")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.copy_antigravity_session_id(&copy_id, cx);
                    })),
            )
            .child(
                div()
                    .id(("ag-act-open", session_idx))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.soft_hover))
                    .child(if is_open {
                        "切到会话"
                    } else {
                        "恢复会话"
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_or_resume_antigravity_session(session_idx, window, cx);
                    })),
            )
            .child(
                div()
                    .id(("ag-act-arch", session_idx))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .text_color(rgb(p.subtext))
                    .hover(move |s| s.bg(p.soft_hover))
                    .child(if is_archived {
                        "取消归档"
                    } else {
                        "归档"
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_archive_antigravity_session(&arch_id, cx);
                    })),
            );

        let mut container = div().flex().flex_col().child(row).child(action_bar);
        if moving {
            let targets = self.antigravity_move_targets();
            let mut picker = div()
                .ml(px(26.))
                .mr(px(8.))
                .mb(px(4.))
                .px(px(6.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(rgb(p.theme.surface))
                .border_1()
                .border_color(rgb(p.theme.active))
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .text_size(px((p.font_size - 1.5).max(10.5)));
            for (t_idx, target) in targets.into_iter().enumerate() {
                let sid = session.id.clone();
                let label = target.name.clone();
                picker = picker.child(
                    div()
                        .id(("ag-mv-dst", session_idx * 128 + t_idx))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.soft_hover))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.move_antigravity_session_workspace(&sid, Some(target.clone()), cx);
                        })),
                );
            }
            if self
                .antigravity_sidebar
                .prefs
                .workspace_overrides
                .contains_key(id_str)
            {
                let sid = session.id.clone();
                picker = picker.child(
                    div()
                        .id(("ag-mv-reset", session_idx))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_color(rgb(p.subtext))
                        .hover(move |s| s.bg(p.soft_hover))
                        .child("恢复默认")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.move_antigravity_session_workspace(&sid, None, cx);
                        })),
                );
            }
            container = container.child(picker);
        }
        container
    }

    fn render_ag_rename_row(&self, p: SidebarPalette<'_>, cx: &mut Context<Self>) -> Div {
        div().px(px(14.)).py(px(4.)).child(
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
                            this.commit_rename_antigravity_session(cx);
                        }
                        "escape" => {
                            cx.stop_propagation();
                            this.cancel_rename_antigravity_session(cx);
                        }
                        _ => {}
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.antigravity_sidebar.rename_input.clone()),
                )
                .child(
                    div()
                        .id("ag-rename-save")
                        .cursor_pointer()
                        .text_size(px((p.font_size - 1.5).max(10.5)))
                        .text_color(rgb(p.accent))
                        .child("保存")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit_rename_antigravity_session(cx);
                        })),
                )
                .child(
                    div()
                        .id("ag-rename-cancel")
                        .cursor_pointer()
                        .text_size(px((p.font_size - 1.5).max(10.5)))
                        .text_color(rgb(p.subtext))
                        .child("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_rename_antigravity_session(cx);
                        })),
                ),
        )
    }
}

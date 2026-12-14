//! The status bar's suggestions chip: how many suggestions wait, shown
//! only while some do, and on a click their list.

use crate::{SheprdWindow, config::corners, direction::Logical, i18n::fl, motion};
use gpui::{prelude::*, *};
use std::time::Duration;

const WIGGLE: Duration = Duration::from_millis(720);

/// Two and a half swings, damping to rest. None stops requesting frames.
pub(super) fn wiggle(elapsed: Duration, reduced: bool) -> Option<f32> {
    if reduced || elapsed >= WIGGLE {
        return None;
    }
    let t = elapsed.as_secs_f32() / WIGGLE.as_secs_f32();
    Some(-21_f32.to_radians() * (5. * std::f32::consts::PI * t).sin() * (1. - t))
}

/// The tallest the list grows before it scrolls.
const LIST_HEIGHT: f32 = 360.;
const LIST_WIDTH: f32 = 420.;

impl SheprdWindow {
    /// The chip, while suggestions wait.
    pub(crate) fn render_suggestions_chip(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let count = self.suggestion_count(cx);
        if count == 0 || !self.config.status_bar.suggestions {
            return None;
        }
        let theme = &self.theme;
        let label = fl!("suggestions-chip", count = count);
        let open = self.suggestions.popover;
        let returned = self.suggestions.returned;
        let ink = theme.ink(if returned.is_some() {
            theme.palette[3]
        } else {
            theme.primary()
        });
        let angle = returned.and_then(|start| {
            wiggle(
                motion::now().saturating_duration_since(start),
                cx.reduce_motion(),
            )
        });
        Some(
            div()
                .id("suggestions-chip")
                .debug_selector(|| "suggestions-chip".into())
                .role(Role::Button)
                .aria_label(label.clone())
                .map(|control| {
                    self.chrome_stop(crate::window::chrome_focus::Region::StatusBar, control)
                })
                .relative()
                .flex_none()
                .row()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .h_full()
                .cursor_pointer()
                .text_color(rgb(ink))
                .hover(|style| style.bg(rgb(theme.active)))
                .when(!open, |chip| chip.tooltip(self.suggestion_hint(label)))
                .child(
                    svg()
                        .path("icons/lightbulb.svg")
                        .size(px(14.))
                        .flex_none()
                        .text_color(rgb(ink))
                        .when_some(angle, |icon, angle| {
                            window.request_animation_frame();
                            // Pivot near the socket, keeping the count still.
                            icon.with_transformation(
                                Transformation::rotate(radians(angle))
                                    .with_translation(point(px(5. * angle.sin()), px(0.))),
                            )
                        }),
                )
                .child(count.to_string())
                // On press, with the state this frame drew, as the hosts
                // item does: a press on the chip while open also closes the
                // list as a press outside it, and must not open it again.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if open {
                            this.close_suggestions(cx);
                        } else {
                            this.open_suggestions(cx);
                        }
                    }),
                )
                .when(open, |chip| {
                    chip.child(
                        deferred(
                            anchored()
                                .anchor(Anchor::BottomRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(motion::pop_in(
                                    self.suggestions_list(cx),
                                    "suggestions-list",
                                )),
                        )
                        .with_priority(1),
                    )
                }),
        )
    }

    /// `suggest show` still works with the bulb or the whole bar hidden.
    pub(crate) fn unanchored_suggestions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.suggestions.popover
            || (self.status_bar_visible && !self.zen_layout() && self.config.status_bar.suggestions)
        {
            return None;
        }
        Some(
            div()
                .absolute()
                .bottom_2()
                .right_2()
                .child(motion::pop_in(
                    self.suggestions_list(cx),
                    "suggestions-list",
                ))
                .into_any_element(),
        )
    }

    fn suggestions_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = &self.theme;
        let rows: Vec<_> = self
            .shown_suggestions(cx)
            .iter()
            .map(|suggestion| self.suggestion_row(suggestion, cx))
            .collect();
        div()
            .id("suggestions-list")
            .debug_selector(|| "suggestions-list".into())
            .occlude()
            .relative()
            .children(self.overlay_probe(crate::browser::Overlay::Suggestions))
            .mb_1()
            .w(px(LIST_WIDTH))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.close_suggestions(cx);
            }))
            .child(
                div()
                    .px_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("suggestions-list-title")),
            )
            .child(
                div()
                    .id("suggestions-list-rows")
                    .flex()
                    .flex_col()
                    .max_h(px(LIST_HEIGHT))
                    .track_scroll(&self.suggestions.scroll)
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
}

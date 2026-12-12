//! A live screen drawn in a chat like an image: what the Android, desktop,
//! and virtual machine viewers share. Each adds its own caption line.

use super::machine::ripple::{RIPPLE_DURATION, paint_click_ripple};
use crate::{
    SheprdWindow,
    config::corners,
    machine::live::{ActionKind, MachineAction},
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use std::{sync::Arc, time::Duration};

/// Screen heights, compact and expanded. The width follows the screen.
const COMPACT_HEIGHT: f32 = 320.;
const TALL_HEIGHT: f32 = 600.;
const MIN_WIDTH: f32 = 120.;
pub(super) const CAPTION_HEIGHT: f32 = 28.;
/// How long the pill naming an agent's action stays over the screen.
pub(super) const ACTION_PILL_DURATION: Duration = Duration::from_secs(3);

pub(super) struct LiveScreen<'a> {
    pub(super) selector: &'static str,
    pub(super) frame: Option<Arc<RenderImage>>,
    /// Pixels of the screen itself, or zeros before its first frame.
    pub(super) frame_size: (u32, u32),
    /// Width over height to take before the first frame.
    pub(super) aspect: f32,
    pub(super) tall: bool,
    /// Shown in place of a frame while there is none.
    pub(super) placeholder: SharedString,
    /// Shown over the last frame, such as why no newer one comes.
    pub(super) notice: Option<String>,
    pub(super) action: Option<&'a MachineAction>,
    /// A colored ring around the screen, such as while it streams live;
    /// `None` keeps the quiet one-pixel border.
    pub(super) ring: Option<u32>,
}

impl LiveScreen<'_> {
    fn height(&self) -> f32 {
        if self.tall {
            TALL_HEIGHT
        } else {
            COMPACT_HEIGHT
        }
    }

    pub(super) fn width(&self) -> f32 {
        let aspect = match self.frame_size {
            (w, h) if w > 0 && h > 0 => w as f32 / h as f32,
            _ => self.aspect,
        };
        (self.height() * aspect).max(MIN_WIDTH)
    }
}

impl SheprdWindow {
    pub(super) fn render_live_screen(&self, screen: LiveScreen<'_>) -> Div {
        let theme = &self.theme;
        let accent = crate::menu::accent(theme);
        let (width, height) = (screen.width(), screen.height());
        let LiveScreen {
            selector,
            frame,
            frame_size,
            placeholder,
            notice,
            action,
            ring,
            ..
        } = screen;
        let pill = action
            .filter(|action| action.at.elapsed() < ACTION_PILL_DURATION)
            .map(|action| action.label.clone());
        let ripple = action.and_then(|action| {
            let elapsed = action.at.elapsed();
            match action.kind {
                ActionKind::Click { x, y, count }
                    if elapsed < RIPPLE_DURATION && frame_size.0 > 0 && frame_size.1 > 0 =>
                {
                    Some((x, y, count, elapsed))
                }
                _ => None,
            }
        });
        let body = match frame {
            // Sized outright: an image laid out at the full width takes its
            // own aspect for its height and overflows the screen's box.
            Some(frame) => img(frame)
                .w_full()
                .h(px(height))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px(px(12.))
                .text_center()
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.muted))
                .child(placeholder)
                .into_any_element(),
        };
        div()
            .debug_selector(move || selector.into())
            .w(px(width))
            .max_w_full()
            .h(px(height))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(corners::CONTROL))
            .map(|screen| match ring {
                Some(color) => screen.border_2().border_color(rgb(color)),
                None => screen.border_1().border_color(rgb(theme.active)),
            })
            .bg(rgb(theme.surface))
            .child(body)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, _| {
                        if let Some((x, y, count, elapsed)) = ripple {
                            paint_click_ripple(
                                bounds,
                                frame_size,
                                x,
                                y,
                                count,
                                elapsed,
                                accent.into(),
                                window,
                            );
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .when_some(notice, |screen, text| {
                screen.child(
                    div()
                        .absolute()
                        .top(px(8.))
                        .left(px(10.))
                        .right(px(10.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(corners::SMALL))
                        .bg(rgb(theme.surface))
                        .text_size(self.chat_small_text())
                        .text_color(rgb(theme.muted))
                        .child(safe_text(&text, 120)),
                )
            })
            .when_some(pill, |screen, label| {
                screen.child(
                    div()
                        .absolute()
                        .bottom(px(8.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(999.))
                                .bg(rgb(theme.surface))
                                .border_1()
                                .border_color(rgb(theme.active))
                                .text_size(self.chat_small_text())
                                .text_color(rgb(theme.foreground))
                                .child(div().size(px(6.)).rounded_full().bg(accent))
                                .child(safe_text(&label, 48)),
                        ),
                )
            })
    }

    /// The chip beside a live screen's name saying whether it streams:
    /// filled with `color` and a solid dot, so it reads at a glance on any
    /// theme. It stays still; a pulse would redraw the window forever.
    pub(super) fn live_screen_chip(&self, label: impl Into<SharedString>, color: u32) -> Div {
        let ink = self.theme.text_on(color);
        div()
            .debug_selector(|| "live-screen-chip".into())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .h(px(20.))
            .rounded_full()
            .bg(rgb(color))
            .text_color(rgb(ink))
            .text_size(self.chat_small_text())
            .font_weight(FontWeight::BOLD)
            .child(div().flex_none().size(px(6.)).rounded_full().bg(rgb(ink)))
            .child(label.into())
    }

    /// The pill under a live screen holding its controls.
    pub(super) fn live_screen_dock(&self) -> Div {
        let theme = &self.theme;
        div()
            .debug_selector(|| "live-screen-dock".into())
            .max_w_full()
            .flex()
            .items_center()
            .gap(px(6.))
            .p(px(3.))
            .pl(px(4.))
            .rounded_full()
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.active))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.muted))
    }

    /// One side of a live screen's two-way switch, such as Live or Eco.
    pub(super) fn live_screen_segment(
        &self,
        id: SharedString,
        label: String,
        on: bool,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let fill = theme.primary();
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .px(px(10.))
            .h(px(22.))
            .rounded_full()
            .text_size(self.chat_small_text())
            .cursor_pointer()
            .when(on, |segment| {
                segment
                    .bg(rgb(fill))
                    .text_color(rgb(theme.text_on(fill)))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!on, |segment| {
                segment
                    .text_color(rgb(theme.subtext()))
                    .hover(|segment| segment.text_color(rgb(theme.foreground)))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(label)
    }

    /// A small text or icon button of a live screen's caption.
    pub(super) fn live_screen_button(&self, id: SharedString) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .h(px(22.))
            .rounded(px(corners::CONTROL))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.subtext()))
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme.active)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
}

#[cfg(test)]
mod tests;

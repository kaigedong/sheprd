//! The live display drawn in a chat like an image, centered: the device's
//! name and a chip saying it streams above its screen, which a colored ring
//! marks while live, and a dock of its controls below.

use super::{STREAM_LEASE_TTL, stream_spec, target_icon, viewer_id, watch, watch_mut};
use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        view::{
            Hues,
            live_screen::{ACTION_PILL_DURATION, CAPTION_HEIGHT, LiveScreen},
        },
    },
    display::{actions, discovery, live, stream},
    i18n::fl,
    machine::{live::StreamMode, picture, stream::StreamStatus},
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::screen::{DisplayDescriptor, DisplayKind};
use std::time::{Duration, Instant};

/// Width over height of the screen before its first frame: what discovery
/// said, else a typical phone or desktop.
fn aspect(active: &DisplayDescriptor) -> f32 {
    let known = active
        .width
        .zip(active.height)
        .filter(|&(w, h)| w > 0 && h > 0);
    match (known, active.kind) {
        (Some((w, h)), _) => w as f32 / h as f32,
        (None, DisplayKind::AndroidDevice) => 9. / 19.5,
        (None, DisplayKind::HostDisplay) => 16. / 10.,
    }
}

/// What the chip beside a streamed device's name says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chip {
    Paused,
    Unauthorized,
    Offline,
    /// Streaming, but no new frame for a while.
    Idle,
    Live,
}

impl Chip {
    fn of(mode: StreamMode, online: bool, state: &str, idle: bool) -> Self {
        match (mode, online) {
            (StreamMode::Paused, _) => Self::Paused,
            (_, false) if state == "unauthorized" => Self::Unauthorized,
            (_, false) => Self::Offline,
            (_, true) if idle => Self::Idle,
            (_, true) => Self::Live,
        }
    }

    /// Whether the screen gets the colored ring that marks a live stream.
    fn streaming(self) -> bool {
        matches!(self, Self::Idle | Self::Live)
    }
}

/// What the stream costs and how it is read, shown beside the Live/Eco
/// switch: the last frame's size while it streams, then the backend.
fn details(mode: StreamMode, frame_bytes: usize, backend: Option<String>) -> String {
    let size = (frame_bytes > 0 && mode != StreamMode::Paused)
        .then(|| fl!("chat-vm-frame-size", kb = frame_bytes.div_ceil(1024)));
    [size, backend]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

impl SheprdWindow {
    /// The viewer for `chat`'s open display, or `None` when it has none.
    pub(super) fn render_display_viewer(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let detected = actions::latest_from_transcript(chat.session.transcript());
        let (route, available, active) =
            self.resolve_chat_displays(chat, detected.as_ref(), true, cx)?;
        let pane_id = chat.target.pane_id.clone();
        if let Some(w) = watch_mut(&pane_id, cx) {
            w.drawn = Some(Instant::now());
        }
        let recent_action = live::last_action(&route, &active.id, cx);

        let (
            tall,
            mode,
            resume_mode,
            mut frame,
            mut frame_size,
            mut frame_bytes,
            mut backend,
            mut problem,
        ) = {
            let watch = watch(&pane_id, cx).filter(|w| w.open)?;
            (
                watch.tall,
                watch.mode,
                watch.resume_mode,
                watch.picture.current(),
                watch.frame_size,
                watch.frame_bytes,
                watch.backend.clone(),
                watch.problem.clone(),
            )
        };
        let schedule_pill_clear = recent_action.as_ref().is_some_and(|action| {
            action.at.elapsed() < ACTION_PILL_DURATION
                && watch_mut(&pane_id, cx).is_some_and(|w| {
                    let new = action.seq > w.last_pill_timer_seq;
                    w.last_pill_timer_seq = w.last_pill_timer_seq.max(action.seq);
                    new
                })
        });
        if schedule_pill_clear {
            let handle = cx.entity().downgrade();
            cx.spawn(async move |_, cx: &mut AsyncApp| {
                cx.background_executor().timer(ACTION_PILL_DURATION).await;
                let _ = handle.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }

        let mut idle = false;
        if mode != StreamMode::Paused && active.online {
            self.ensure_display_lease_timer(&pane_id, cx);
            let (snap, detected_backend) = stream::subscribe(
                &viewer_id(&pane_id),
                &route,
                &active.id,
                stream_spec(mode, tall),
                STREAM_LEASE_TTL,
                cx,
            );
            if detected_backend.is_some() {
                backend = detected_backend;
            }
            match snap.status {
                StreamStatus::Streaming | StreamStatus::Connecting => {
                    if let Some(streamed) = snap.frame {
                        frame = Some(streamed.texture.clone());
                        frame_size = (streamed.width, streamed.height);
                        frame_bytes = streamed.jpeg.len();
                        problem = None;
                        idle = streamed.received_at.elapsed() > Duration::from_secs(2);
                        // Kept so pausing freezes the last image.
                        let released = watch_mut(&pane_id, cx).and_then(|w| {
                            w.frame_size = frame_size;
                            w.frame_bytes = frame_bytes;
                            w.backend = backend.clone();
                            w.problem = None;
                            w.picture.show(streamed.texture.clone())
                        });
                        picture::release(released, cx);
                    }
                }
                StreamStatus::Unsupported => {
                    problem = Some(fl!("chat-display-update-acp"));
                }
                StreamStatus::Failed(msg) => {
                    problem = Some(msg);
                }
                StreamStatus::Stopped => {}
            }
        } else if !active.online {
            problem = Some(if active.state == "unauthorized" {
                fl!(
                    "chat-display-unauthorized",
                    name = safe_text(&active.label, 32)
                )
            } else {
                fl!("chat-display-offline", name = safe_text(&active.label, 32))
            });
        }

        let theme = &self.theme;
        let hues = Hues::of(theme);
        let chip = Chip::of(mode, active.online, &active.state, idle);
        let (chip_text, chip_color) = match chip {
            Chip::Paused => (fl!("chat-vm-paused"), theme.muted),
            Chip::Unauthorized => (safe_text(&active.state, 20), hues.yellow),
            Chip::Offline => (safe_text(&active.state, 20), theme.muted),
            Chip::Idle => (fl!("chat-vm-idle"), hues.blue),
            Chip::Live => (fl!("chat-vm-live"), hues.green),
        };
        // The chip's own color, which already reads on this theme's
        // background: a blend toward the border faded out on dark themes.
        let ring = chip.streaming().then_some(chip_color);
        let details = details(mode, frame_bytes, backend);

        let small_btn = |id: SharedString| self.live_screen_button(id);
        let hint = |text: String| {
            let (foreground, surface) = (theme.foreground, theme.surface);
            let text = SharedString::from(text);
            move |_: &mut Window, cx: &mut App| {
                cx.new(|_| crate::menu::SettingsHint {
                    text: text.clone(),
                    foreground,
                    surface,
                })
                .into()
            }
        };
        let icon = |path: &'static str| {
            svg()
                .path(path)
                .size(px(12.))
                .text_color(rgb(theme.subtext()))
        };

        let switcher: Vec<AnyElement> = if available.len() > 1 {
            available
                .iter()
                .take(4)
                .map(|item| {
                    let selected = item.id == active.id;
                    let sw_pane = pane_id.clone();
                    let sw_route = route.clone();
                    let sw_id = item.id.clone();
                    small_btn(SharedString::from(format!(
                        "chat-disp-sw-{pane_id}-{}",
                        item.id
                    )))
                    .when(selected, |b| {
                        b.bg(rgb(theme.active))
                            .text_color(rgb(theme.foreground))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(svg().path(target_icon(item.kind)).size(px(12.)).text_color(
                        if selected {
                            crate::menu::accent(theme)
                        } else {
                            rgb(theme.subtext())
                        },
                    ))
                    .child(safe_text(&item.label, 16))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_chat_display_panel(
                            &sw_pane,
                            sw_route.clone(),
                            sw_id.clone(),
                            true,
                            cx,
                        );
                    }))
                    .into_any_element()
                })
                .collect()
        } else {
            Vec::new()
        };

        // Live and Eco side by side; while paused, the one it resumes in.
        let shown_mode = if mode == StreamMode::Paused {
            resume_mode
        } else {
            mode
        };
        let segment = |target: StreamMode, label: String| {
            let seg_pane = pane_id.clone();
            let id = match target {
                StreamMode::Slow => "eco",
                StreamMode::Live | StreamMode::Paused => "live",
            };
            self.live_screen_segment(
                SharedString::from(format!("chat-disp-{id}-{pane_id}")),
                label,
                shown_mode == target,
            )
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(w) = watch_mut(&seg_pane, cx) {
                    w.mode = target;
                    w.resume_mode = target;
                }
                cx.notify();
            }))
        };
        let speed_switch = div()
            .flex_none()
            .flex()
            .p(px(2.))
            .rounded_full()
            .bg(rgb(theme.active))
            .child(segment(StreamMode::Live, fl!("chat-vm-mode-live")))
            .child(segment(StreamMode::Slow, fl!("chat-vm-mode-slow")));

        let pause_pane = pane_id.clone();
        let pause_route = route.clone();
        let pause_target = active.id.clone();
        let (pause_icon, pause_hint) = if mode == StreamMode::Paused {
            ("icons/play.svg", fl!("chat-vm-resume"))
        } else {
            ("icons/pause.svg", fl!("chat-vm-pause"))
        };
        let pause_btn = small_btn(SharedString::from(format!("chat-disp-pause-{pane_id}")))
            .child(icon(pause_icon))
            .tooltip(hint(pause_hint))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let mut paused_now = false;
                if let Some(w) = watch_mut(&pause_pane, cx) {
                    if w.mode == StreamMode::Paused {
                        w.mode = w.resume_mode;
                    } else {
                        w.resume_mode = w.mode;
                        w.mode = StreamMode::Paused;
                        w.lease_task_running = false;
                        paused_now = true;
                    }
                }
                if paused_now {
                    stream::unsubscribe(&viewer_id(&pause_pane), &pause_route, &pause_target, cx);
                } else {
                    this.ensure_display_lease_timer(&pause_pane, cx);
                }
                cx.notify();
            }));

        let size_pane = pane_id.clone();
        let (size_icon, size_hint) = if tall {
            ("icons/collapse-all.svg", fl!("chat-vm-compact"))
        } else {
            ("icons/expand-all.svg", fl!("chat-vm-expand"))
        };
        let size_btn = small_btn(SharedString::from(format!("chat-disp-size-{pane_id}")))
            .child(icon(size_icon))
            .tooltip(hint(size_hint))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let anchor = watch_mut(&size_pane, cx).and_then(|w| {
                    w.tall = !w.tall;
                    w.anchor
                });
                this.remeasure_display_rows(&size_pane, [anchor, None]);
                cx.notify();
            }));

        let refresh_route = route.clone();
        let refresh_btn = small_btn(SharedString::from(format!("chat-disp-ref-{pane_id}")))
            .child(icon("icons/refresh.svg"))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                discovery::refresh_route(refresh_route.clone(), true, cx);
            }));

        let close_pane = pane_id.clone();
        let close_btn = small_btn(SharedString::from(format!("chat-disp-close-{pane_id}")))
            .child(icon("icons/close.svg"))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.close_chat_display_panel(&close_pane, cx);
            }));

        let screen = self.render_live_screen(LiveScreen {
            selector: "chat-display-screen",
            frame,
            frame_size,
            aspect: aspect(&active),
            tall,
            placeholder: problem
                .unwrap_or_else(|| fl!("chat-vm-connecting", name = safe_text(&active.label, 40)))
                .into(),
            notice: None,
            action: recent_action.as_ref(),
            ring,
        });

        // The device's name, large enough to notice, and the chip saying
        // it streams; with several devices, the switcher in its place.
        let title = div()
            .debug_selector(|| "chat-display-title".into())
            .max_w_full()
            .min_h(px(CAPTION_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .when(switcher.is_empty(), |title| {
                title
                    .child(
                        svg()
                            .flex_none()
                            .path(target_icon(active.kind))
                            .size(px(15.))
                            .text_color(rgb(theme.foreground)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(self.chat_text_size() + 1.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme.foreground))
                            .child(safe_text(&active.label, 40)),
                    )
            })
            .children(switcher)
            .child(self.live_screen_chip(chip_text, chip_color));

        let divider = || div().flex_none().w(px(1.)).h(px(16.)).bg(rgb(theme.active));
        let dock = self
            .live_screen_dock()
            .child(speed_switch)
            .when(!details.is_empty(), |dock| {
                dock.child(div().min_w_0().truncate().child(details))
            })
            .child(divider())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(refresh_btn)
                    .child(pause_btn)
                    .child(size_btn)
                    .child(close_btn),
            );

        Some(
            div()
                .debug_selector(|| "chat-display-panel".into())
                .w_full()
                .py(px(4.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(title)
                .child(screen)
                .child(dock)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests;

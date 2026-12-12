//! The machine's screen drawn in a chat like a screenshot, with a caption line
//! naming it, offering the chat's other machines, and holding its controls.

use super::{ChatMachineWatches, STREAM_LEASE_TTL, stream_spec, viewer_id};
use crate::{
    SheprdWindow,
    chat::{
        chats::ChatPane,
        view::{
            Hues,
            live_screen::{ACTION_PILL_DURATION, CAPTION_HEIGHT, LiveScreen},
        },
    },
    config::corners,
    i18n::fl,
    machine::{
        live::{self, StreamMode},
        picture,
        stream::{self, StreamStatus},
    },
    notifications::safe_text,
};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};

/// Width over height before the first frame.
const DEFAULT_ASPECT: f32 = 16. / 10.;
/// Room for the caption's controls under a narrow screen.
const MIN_CAPTION_WIDTH: f32 = 440.;

impl SheprdWindow {
    /// The viewer for `chat`'s machine, or `None` while it is closed.
    pub(super) fn render_machine_viewer(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let bound = self.chat_bound_machine(chat, cx)?;
        let pane_id = chat.target.pane_id.clone();
        let host_id = bound.remote.as_ref().map(|(id, _)| id.as_str());
        let recent_action = live::last_action(&bound.name, host_id, cx);

        let (
            tall,
            mode,
            mut frame,
            mut frame_size,
            mut frame_bytes,
            mut problem,
            mut unchanged_streak,
            was_running,
            schedule_pill_clear,
        ) = {
            let watches = cx.default_global::<ChatMachineWatches>();
            let watch = watches.0.get_mut(&pane_id)?;
            if !watch.open {
                return None;
            }
            let schedule_pill_clear = recent_action.as_ref().is_some_and(|a| {
                a.at.elapsed() < ACTION_PILL_DURATION && a.seq > watch.last_pill_timer_seq
            });
            if schedule_pill_clear && let Some(a) = recent_action.as_ref() {
                watch.last_pill_timer_seq = a.seq;
            }
            (
                watch.tall,
                watch.cadence.mode,
                watch.picture.current(),
                watch.frame_size,
                watch.frame_bytes,
                watch.problem.clone(),
                watch.cadence.unchanged_streak,
                watch.running,
                schedule_pill_clear,
            )
        };
        // Schedule a one-shot refresh when the floating action pill expires so
        // it clears cleanly even when the VM screen is completely idle.
        if schedule_pill_clear {
            let handle = cx.entity().downgrade();
            cx.spawn(async move |_, cx: &mut AsyncApp| {
                cx.background_executor().timer(ACTION_PILL_DURATION).await;
                let _ = handle.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }

        // For local running VMs, subscribe to the persistent binary push stream
        // (20 fps damage-driven on macOS; fast wake-on-action on Linux).
        // Fall back to the adaptive polling loop for remote borrowed VMs or
        // older guest agents that do not support `op: "stream"`.
        let mut use_polling = bound.remote.is_some();
        if bound.remote.is_none() && mode != StreamMode::Paused && bound.state == "running" {
            let snap = stream::subscribe(
                &viewer_id(&pane_id),
                &bound.name,
                stream_spec(mode, tall),
                STREAM_LEASE_TTL,
                cx,
            );
            match snap.status {
                StreamStatus::Streaming | StreamStatus::Connecting => {
                    if let Some(streamed) = snap.frame {
                        frame = Some(streamed.texture.clone());
                        frame_size = (streamed.width, streamed.height);
                        frame_bytes = streamed.jpeg.len();
                        problem = None;
                        unchanged_streak =
                            if streamed.received_at.elapsed() > Duration::from_secs(2) {
                                2
                            } else {
                                0
                            };
                        // Persist pushed frame in `Watch` so pausing freezes the last image.
                        if let Some(watch) = cx
                            .default_global::<ChatMachineWatches>()
                            .0
                            .get_mut(&pane_id)
                        {
                            let retired = watch.picture.show(streamed.texture.clone());
                            watch.frame_size = frame_size;
                            watch.frame_bytes = frame_bytes;
                            watch.hash = Some(streamed.hash.clone());
                            watch.problem = None;
                            picture::release(retired, cx);
                        }
                    }
                }
                StreamStatus::Unsupported => {
                    use_polling = true;
                }
                StreamStatus::Failed(msg) => {
                    if let Some(streamed) = snap.frame {
                        frame = Some(streamed.texture.clone());
                        frame_size = (streamed.width, streamed.height);
                        frame_bytes = streamed.jpeg.len();
                        if let Some(watch) = cx
                            .default_global::<ChatMachineWatches>()
                            .0
                            .get_mut(&pane_id)
                        {
                            let retired = watch.picture.show(streamed.texture.clone());
                            watch.frame_size = frame_size;
                            watch.frame_bytes = frame_bytes;
                            picture::release(retired, cx);
                        }
                    }
                    problem = Some(msg);
                }
                StreamStatus::Stopped => {}
            }
        }

        if use_polling && !was_running && mode != StreamMode::Paused {
            let touch_pane = pane_id.clone();
            let touch_name = bound.name.clone();
            let touch_remote = bound.remote.clone();
            let handle = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |view, cx| {
                    view.resume_chat_machine_watch(&touch_pane, touch_name, touch_remote, cx);
                });
            });
        }

        let theme = &self.theme;
        let hues = Hues::of(theme);
        let status_dot = match (mode, bound.state.as_str()) {
            (StreamMode::Paused, _) => theme.muted,
            (_, "running") if unchanged_streak >= 2 => hues.blue,
            (_, "running") => hues.green,
            (_, "starting") => hues.yellow,
            _ => theme.muted,
        };
        let status_text = match (mode, bound.state.as_str()) {
            (StreamMode::Paused, _) => fl!("chat-vm-paused"),
            (_, "starting") => fl!("chat-vm-starting"),
            (_, state) if state != "running" => fl!("chat-vm-stopped"),
            (StreamMode::Slow, _) => {
                if frame_bytes > 0 {
                    fl!("chat-vm-slow-size", kb = frame_bytes.div_ceil(1024))
                } else {
                    fl!("chat-vm-slow")
                }
            }
            (StreamMode::Live, _) => {
                if unchanged_streak >= 2 {
                    fl!("chat-vm-idle")
                } else if frame_bytes > 0 {
                    fl!("chat-vm-live-size", kb = frame_bytes.div_ceil(1024))
                } else {
                    fl!("chat-vm-live")
                }
            }
        };

        let small_btn = |id: SharedString| self.live_screen_button(id);
        // Steady places, so frames and turns of the agent do not move them.
        let choices = live::machines_of(&pane_id, cx);
        let switcher: Vec<AnyElement> = if choices.len() > 1 {
            choices
                .into_iter()
                .map(|choice| {
                    let selected = choice.name == bound.name && choice.remote == bound.remote;
                    let pane = pane_id.clone();
                    let host_id = choice.remote.map(|(id, _)| id);
                    let name = choice.name;
                    let key = host_id.as_deref().unwrap_or_default();
                    small_btn(format!("chat-vm-sw-{pane_id}-{key}-{name}").into())
                        .debug_selector({
                            let name = name.clone();
                            move || format!("chat-vm-sw-{name}")
                        })
                        .min_w_0()
                        .flex_shrink(1.)
                        .when(selected, |button| {
                            button
                                .bg(rgb(theme.active))
                                .text_color(rgb(theme.foreground))
                        })
                        .child(div().truncate().child(safe_text(&name, 20)))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            live::pick_machine(&pane, &name, host_id.as_deref(), cx);
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect()
        } else {
            vec![
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.subtext()))
                    .child(safe_text(&bound.name, 32))
                    .into_any_element(),
            ]
        };

        let speed_pane = pane_id.clone();
        let speed_label = match mode {
            StreamMode::Slow => fl!("chat-vm-mode-slow"),
            StreamMode::Live | StreamMode::Paused => fl!("chat-vm-mode-live"),
        };
        let speed_btn = small_btn(SharedString::from(format!("chat-vm-speed-{pane_id}")))
            .debug_selector(|| "chat-vm-speed".into())
            .child(speed_label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_chat_machine_speed(&speed_pane, cx);
            }));

        let pause_pane = pane_id.clone();
        let pause_label = if mode == StreamMode::Paused {
            fl!("chat-vm-resume")
        } else {
            fl!("chat-vm-pause")
        };
        let pause_btn = small_btn(SharedString::from(format!("chat-vm-pause-{pane_id}")))
            .debug_selector(|| "chat-vm-pause".into())
            .child(pause_label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_chat_machine_pause(&pause_pane, cx);
            }));

        let size_pane = pane_id.clone();
        let size_label = if tall {
            fl!("chat-vm-compact")
        } else {
            fl!("chat-vm-expand")
        };
        let size_btn = small_btn(SharedString::from(format!("chat-vm-size-{pane_id}")))
            .debug_selector(|| "chat-vm-size".into())
            .child(size_label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.remeasure_machine_row(&size_pane, cx);
                if let Some(watch) = cx
                    .default_global::<ChatMachineWatches>()
                    .0
                    .get_mut(&size_pane)
                {
                    watch.tall = !watch.tall;
                    watch.cadence.unchanged_streak = 0;
                }
                cx.notify();
            }));

        let open_name = bound.name.clone();
        let open_remote = bound.remote.clone();
        let open_tab_btn = small_btn(SharedString::from(format!("chat-vm-open-{pane_id}")))
            .debug_selector(|| "chat-vm-open-tab".into())
            .child(fl!("chat-vm-open-tab"))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_chat_bound_machine(&open_name, open_remote.as_ref(), window, cx);
            }));

        let close_pane = pane_id.clone();
        let close_btn = small_btn(SharedString::from(format!("chat-vm-close-{pane_id}")))
            .debug_selector(|| "chat-vm-close".into())
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(10.))
                    .text_color(rgb(theme.subtext())),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.close_chat_machine_panel(&close_pane, cx);
            }));

        let host_badge = bound.remote.as_ref().map(|(_, label)| {
            div()
                .px(px(6.))
                .py(px(1.))
                .rounded(px(corners::SMALL))
                .bg(rgb(theme.active))
                .text_size(self.chat_small_text())
                .text_color(rgb(theme.subtext()))
                .child(safe_text(label, 24))
        });

        let screen = LiveScreen {
            selector: "chat-vm-screen",
            frame,
            frame_size,
            aspect: DEFAULT_ASPECT,
            tall,
            placeholder: problem
                .clone()
                .unwrap_or_else(|| fl!("chat-vm-connecting", name = safe_text(&bound.name, 40)))
                .into(),
            notice: problem.filter(|_| frame_bytes > 0),
            action: recent_action.as_ref(),
            ring: None,
        };
        let caption_width = screen.width().max(MIN_CAPTION_WIDTH);
        let drawn_pane = pane_id.clone();
        let screen = self.render_live_screen(screen).child(
            canvas(
                move |_, _, cx| {
                    let watches = cx.default_global::<ChatMachineWatches>();
                    if let Some(watch) = watches.0.get_mut(&drawn_pane) {
                        watch.drawn = Instant::now();
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full(),
        );

        let caption = div()
            .w(px(caption_width))
            .max_w_full()
            .h(px(CAPTION_HEIGHT))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(self.chat_small_text())
            .text_color(rgb(theme.muted))
            .child(
                div()
                    .flex_none()
                    .size(px(6.))
                    .rounded_full()
                    .bg(rgb(status_dot)),
            )
            .children(switcher)
            .children(host_badge)
            // Takes the room left, so its changing text moves no button.
            .child(div().flex_1().min_w_0().truncate().child(status_text))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(speed_btn)
                    .child(pause_btn)
                    .child(size_btn)
                    .child(open_tab_btn)
                    .child(close_btn),
            );

        Some(
            div()
                .debug_selector(|| "chat-vm-panel".into())
                .w_full()
                .flex()
                .flex_col()
                .child(screen)
                .child(caption)
                .into_any_element(),
        )
    }
}

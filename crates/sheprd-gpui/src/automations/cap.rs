//! The header's meter of tokens agents used today, which is also the slider
//! that sets each host's daily cap. Dragging or scrolling it shows the new
//! cap at once; the host writes it once the slider rests, and the daemon
//! applies it from its next scan.

use super::{Action, HostState, Machine, format};
use crate::{SheprdWindow, config::corners, i18n::fl};
use gpui::{prelude::*, *};
use std::time::Duration;

/// The caps the slider stops at, evenly spaced along it: fine steps where
/// caps usually sit, coarse ones beyond.
const STOPS: [u64; 18] = [
    1_000_000,
    2_000_000,
    3_000_000,
    5_000_000,
    7_500_000,
    10_000_000,
    15_000_000,
    20_000_000,
    25_000_000,
    30_000_000,
    40_000_000,
    50_000_000,
    75_000_000,
    100_000_000,
    150_000_000,
    200_000_000,
    300_000_000,
    500_000_000,
];
/// How long the slider rests before the new cap is written.
const SETTLE: Duration = Duration::from_millis(500);
/// The track's width.
const TRACK: f32 = 120.;
/// The thumb's diameter.
const THUMB: f32 = 12.;

/// Where `tokens` sits along the track, from 0 to 1, between the stops it
/// falls between.
pub(super) fn fraction(tokens: u64) -> f32 {
    let last = STOPS.len() - 1;
    let Some(upper) = STOPS.iter().position(|stop| *stop >= tokens) else {
        return 1.;
    };
    if upper == 0 {
        return 0.;
    }
    let (low, high) = (STOPS[upper - 1] as f32, STOPS[upper] as f32);
    let within = (tokens as f32 - low) / (high - low);
    (upper as f32 - 1. + within) / last as f32
}

/// The stop nearest `fraction` along the track.
pub(super) fn stop_at(fraction: f32) -> u64 {
    let last = STOPS.len() - 1;
    let index = (fraction.clamp(0., 1.) * last as f32).round() as usize;
    STOPS[index.min(last)]
}

/// The stop `steps` away from the one nearest `tokens`.
pub(super) fn step(tokens: u64, steps: i32) -> u64 {
    let nearest = (fraction(tokens) * (STOPS.len() - 1) as f32).round() as i32;
    let index = (nearest + steps).clamp(0, STOPS.len() as i32 - 1) as usize;
    STOPS[index]
}

/// The drag of one host's slider.
#[derive(Clone)]
struct CapDrag(Machine);

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl SheprdWindow {
    /// The meter, one per host that answered, each a slider for its cap.
    pub(super) fn automations_caps(&self, cx: &mut Context<Self>) -> Option<Div> {
        let hosts: Vec<&HostState> = self
            .automations
            .hosts
            .iter()
            .filter(|host| host.status().is_some())
            .collect();
        if hosts.is_empty() {
            return None;
        }
        let many = hosts.len() > 1;
        let mut row = div().flex_none().flex().items_center().gap_4();
        for (index, host) in hosts.into_iter().enumerate() {
            row = row.child(self.automation_cap(index, host, many, cx));
        }
        Some(row)
    }

    /// The cap shown for `machine`: what the slider was moved to, while the
    /// host has not yet reported it, else the host's own.
    fn automation_cap_of(&self, host: &HostState) -> u64 {
        self.automations
            .cap_pending
            .get(&host.machine)
            .copied()
            .or_else(|| host.status().map(|status| status.caps.max_tokens_per_day))
            .unwrap_or_default()
    }

    fn automation_cap(
        &self,
        index: usize,
        host: &HostState,
        many: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let used = host.status().map_or(0, |status| status.today.total());
        let cap = self.automation_cap_of(host);
        let share = if cap == 0 {
            1.
        } else {
            (used as f32 / cap as f32).clamp(0., 1.)
        };
        let fill = if share >= 0.9 {
            theme.ink(theme.palette[1])
        } else {
            theme.primary()
        };
        let at = fraction(cap);
        let used_at = fraction(used.min(cap)).min(at);
        let machine = host.machine.clone();
        let (dragged, scrolled) = (machine.clone(), machine.clone());
        let track = div()
            .id(("automations-cap", index))
            .debug_selector(move || format!("automations-cap-{index}"))
            .relative()
            .w(px(TRACK))
            .h(px(16.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgb(theme.active))
                    .child(
                        div()
                            .w(px(TRACK * used_at))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(fill)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px((16. - THUMB) / 2.))
                    .left(px(TRACK * at - THUMB / 2.))
                    .size(px(THUMB))
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(theme.primary()))
                    .bg(rgb(theme.background)),
            )
            .on_drag(CapDrag(machine), |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<CapDrag>, _, cx| {
                    if event.drag(cx).0 != dragged {
                        return;
                    }
                    let bounds = event.bounds;
                    let width = f32::from(bounds.size.width).max(1.);
                    let x = f32::from(event.event.position.x) - f32::from(bounds.left());
                    this.preview_automation_cap(&dragged, stop_at(x / width), cx);
                }),
            )
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                let towards = f32::from(delta.y) + f32::from(delta.x);
                if towards == 0. {
                    return;
                }
                let Some(host) = this.automations.host(&scrolled) else {
                    return;
                };
                let now = this.automation_cap_of(host);
                let next = step(now, if towards > 0. { 1 } else { -1 });
                this.preview_automation_cap(&scrolled, next, cx);
            }));
        div()
            .debug_selector(move || format!("automations-meter-{index}"))
            .flex()
            .items_center()
            .gap_2()
            .text_size(self.automation_small())
            .text_color(rgb(theme.muted))
            .when(many, |row| {
                row.child(
                    div()
                        .text_color(rgb(theme.subtext()))
                        .child(host.label.clone()),
                )
            })
            .child(track)
            .child(
                div()
                    .debug_selector(move || format!("automations-meter-text-{index}"))
                    .px(px(4.))
                    .rounded(px(corners::SMALL))
                    .child(fl!(
                        "automations-meter",
                        used = format::tokens(used),
                        cap = format::tokens(cap)
                    )),
            )
    }

    /// Shows `tokens` as `machine`'s cap now, and writes it once the slider
    /// has rested for [`SETTLE`].
    pub(super) fn preview_automation_cap(
        &mut self,
        machine: &Machine,
        tokens: u64,
        cx: &mut Context<Self>,
    ) {
        if self.automations.cap_pending.get(machine) == Some(&tokens) {
            return;
        }
        self.automations.cap_pending.insert(machine.clone(), tokens);
        self.schedule_automation_cap(machine.clone(), cx);
        cx.notify();
    }

    fn schedule_automation_cap(&mut self, machine: Machine, cx: &mut Context<Self>) {
        let timer = cx.background_executor().timer(SETTLE);
        let key = machine.clone();
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| this.commit_automation_cap(machine, cx));
        });
        // Replacing only this host's timer leaves another host's save alone.
        self.automations.cap_commit.insert(key, task);
    }

    fn commit_automation_cap(&mut self, machine: Machine, cx: &mut Context<Self>) {
        let Some(&tokens) = self.automations.cap_pending.get(&machine) else {
            return;
        };
        match self.automations.host(&machine) {
            // Another command is running there: try again once it settles.
            Some(host) if host.busy.is_some() => self.schedule_automation_cap(machine, cx),
            Some(_) => {
                self.automations.cap_commit.remove(&machine);
                self.automation_action(&machine, Action::SetTokensPerDay { tokens }, cx);
            }
            None => {
                self.automations.cap_pending.remove(&machine);
                self.automations.cap_commit.remove(&machine);
            }
        }
    }
}

//! The `Automations` section of the chat right sidebar:
//! 1. Runs attached to this chat tab/agent — triggered from the composer's
//!    automations icon (`self.automations.chats.runs`) or directly targeting
//!    this pane (`status.runs`).
//! 2. Upcoming scheduled automations that will run on this worktree or agent
//!    (sorted soonest first, with countdown badges such as `in 5 min` and a
//!    quick Run action).

use super::{Heading, chat_rail_badge};
use crate::{
    SheprdWindow,
    automations::{
        Action, ChatAutomation, Machine, Mark, Opened, Outcome, automate_pane, belongs, chat_strip,
        find_run, format_until, last_run, machine_of, run_look, unix_now,
    },
    chat::{chats::ChatPane, rail_folds::RailSection, view::Hues, view::automations::chat_cwd},
    config::corners,
    i18n::fl,
    notifications::safe_text,
    sidebar::ActivityPanel,
};
use gpui::{prelude::*, *};
use sheprd_automation::report::{
    InputKind, ItemRef, RunInput, RunState, RunSummary, ScriptState, Status,
};
use std::collections::HashSet;

/// Most upcoming scheduled automations shown directly in the rail.
const MAX_SCHEDULED: usize = 6;
/// Most daemon-reported pane-targeted runs shown besides the composer run.
const MAX_PANE_RUNS: usize = 3;
/// Countdown threshold (seconds) highlighted as firing soon.
const SOON_SECONDS: i64 = 15 * 60;
/// Estimated row height for fold animation sizing.
const ROW_HEIGHT: f32 = 46.;

/// What target scope a scheduled automation applies to relative to this chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScheduleScope {
    Agent,
    Pr,
    Worktree,
    Global,
}

impl ScheduleScope {
    fn label(self) -> String {
        match self {
            Self::Agent => fl!("chat-rail-automations-scope-agent"),
            Self::Pr => fl!("chat-rail-automations-scope-pr"),
            Self::Worktree => fl!("chat-rail-automations-scope-worktree"),
            Self::Global => fl!("chat-rail-automations-scope-global"),
        }
    }
}

/// One scheduled trigger applicable to this chat's worktree or agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ScheduledEntry {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) trigger: String,
    pub(super) index: usize,
    pub(super) kind: Option<InputKind>,
    pub(super) scope: ScheduleScope,
    pub(super) schedule: String,
    pub(super) next: i64,
    pub(super) running: Option<i64>,
    pub(super) running_step: Option<(u32, u32)>,
    pub(super) last_run: Option<i64>,
    pub(super) paused_all: bool,
}

/// Scheduled active triggers in `status` that apply to a chat running in `cwd`,
/// sorted with currently running scripts first and soonest next firing first.
pub(super) fn scheduled_for_chat(status: &Status, cwd: Option<&str>) -> Vec<ScheduledEntry> {
    let mut entries = Vec::new();
    for script in &status.scripts {
        if script.state != ScriptState::Active {
            continue;
        }
        let repo_ok = match (cwd, script.repo.as_deref()) {
            (_, None) => true,
            (Some(cwd), Some(repo)) => belongs(repo, cwd),
            (None, Some(_)) => true,
        };
        if !repo_ok {
            continue;
        }
        let matching: Vec<_> = script
            .triggers
            .iter()
            .filter(|trigger| {
                trigger.next.is_some()
                    && !matches!(trigger.for_each, Some(InputKind::Issue | InputKind::File))
            })
            .collect();
        let several = matching.len() > 1;
        let running_step = script.running.and_then(|id| {
            let run = find_run(status, id)?;
            let current = run.current_step?;
            Some((current, run.steps.max(current)))
        });
        let latest = last_run(status, script);
        for trigger in matching {
            let Some(next) = trigger.next else {
                continue;
            };
            let name = if let Some(title) = &trigger.title {
                title.clone()
            } else {
                match (&trigger.name, several) {
                    (Some(trigger_name), true) => format!("{} · {trigger_name}", script.name),
                    _ => script.name.clone(),
                }
            };
            let scope = match trigger.for_each {
                Some(InputKind::Pane) => ScheduleScope::Agent,
                Some(InputKind::Pr) => ScheduleScope::Pr,
                Some(InputKind::Space | InputKind::Repo) => ScheduleScope::Worktree,
                None if script.repo.is_some() => ScheduleScope::Worktree,
                None => ScheduleScope::Global,
                Some(InputKind::Issue | InputKind::File) => continue,
            };
            entries.push(ScheduledEntry {
                path: script.path.clone(),
                name,
                trigger: trigger
                    .name
                    .clone()
                    .unwrap_or_else(|| (trigger.index + 1).to_string()),
                index: trigger.index,
                kind: trigger.for_each,
                scope,
                schedule: trigger.schedule.clone(),
                next,
                running: script.running,
                running_step,
                last_run: latest,
                paused_all: status.daemon.paused_all,
            });
        }
    }
    entries.sort_by(|a, b| {
        a.running
            .is_none()
            .cmp(&b.running.is_none())
            .then_with(|| a.next.cmp(&b.next))
            .then_with(|| a.name.cmp(&b.name))
    });
    entries
}

/// Whether `run` was explicitly targeted at `pane` (either as a `pane` action
/// or a `pr` run scoped to that pane's agent).
pub(super) fn run_targets_pane(run: &RunSummary, pane: &str) -> bool {
    let Some(input) = &run.input else {
        return false;
    };
    input.items.iter().any(|item| match item {
        ItemRef::Pane { id } => id == pane,
        ItemRef::Pr {
            pane: Some(target), ..
        } => target == pane,
        _ => false,
    })
}

/// Active or newest-per-script recent runs in `status.runs` explicitly
/// targeting `pane`, excluding `exclude_run` (already shown as the tab's
/// composer-triggered run) and any user-dismissed run IDs. Running jobs are
/// always selected before finished jobs fill remaining slots.
pub(super) fn pane_runs_for_chat<'a>(
    status: &'a Status,
    pane: &str,
    exclude_run: Option<i64>,
    dismissed: &[i64],
) -> Vec<&'a RunSummary> {
    let eligible = |run: &&RunSummary| {
        Some(run.id) != exclude_run && !dismissed.contains(&run.id) && run_targets_pane(run, pane)
    };
    let mut matched: Vec<&RunSummary> = status
        .runs
        .iter()
        .filter(|run| run.state == RunState::Running && eligible(run))
        .take(MAX_PANE_RUNS)
        .collect();
    if matched.len() < MAX_PANE_RUNS {
        let mut seen_scripts: HashSet<&str> = HashSet::new();
        for run in status
            .runs
            .iter()
            .filter(|run| run.state != RunState::Running && eligible(run))
        {
            if seen_scripts.insert(run.script.as_str()) {
                matched.push(run);
                if matched.len() >= MAX_PANE_RUNS {
                    break;
                }
            }
        }
    }
    matched
}

fn chat_run_scope_label(input: Option<&RunInput>) -> String {
    match input {
        Some(input) => match input.kind {
            InputKind::Pane | InputKind::Pr => fl!("chat-rail-automations-this-tab"),
            InputKind::Space | InputKind::Repo => fl!("chat-rail-automations-this-worktree"),
            InputKind::Issue | InputKind::File => fl!("chat-rail-automations-this-tab"),
        },
        None => fl!("chat-rail-automations-all-prs"),
    }
}

impl SheprdWindow {
    pub(super) fn chat_rail_has_automations(&self, chat: &ChatPane) -> bool {
        if self
            .automations
            .chats
            .runs
            .contains_key(&chat.target.pane_id)
        {
            return true;
        }
        let Some(machine) = machine_of(&chat.target.route) else {
            return false;
        };
        let Some(status) = self.automations.host(&machine).and_then(|h| h.status()) else {
            return false;
        };
        let pane_target = automate_pane(&chat.target);
        let dismissed = self.automations.chats.dismissed(&chat.target.pane_id);
        if !pane_runs_for_chat(status, &pane_target, None, dismissed).is_empty() {
            return true;
        }
        !scheduled_for_chat(status, chat_cwd(chat)).is_empty()
    }

    pub(super) fn render_chat_rail_automations(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let pane_id = &chat.target.pane_id;
        let attached = self.automations.chats.runs.get(pane_id);
        let dismissed = self.automations.chats.dismissed(pane_id);
        let machine = machine_of(&chat.target.route);
        let status = machine
            .as_ref()
            .and_then(|m| self.automations.host(m))
            .and_then(|h| h.status());
        let pane_target = automate_pane(&chat.target);
        let pane_runs = status
            .map(|status| {
                pane_runs_for_chat(
                    status,
                    &pane_target,
                    attached.and_then(|r| r.run),
                    dismissed,
                )
            })
            .unwrap_or_default();
        let scheduled = status
            .map(|status| scheduled_for_chat(status, chat_cwd(chat)))
            .unwrap_or_default();

        if attached.is_none() && pane_runs.is_empty() && scheduled.is_empty() {
            return None;
        }

        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let now = unix_now();
        let host_busy = machine
            .as_ref()
            .is_some_and(|m| self.chat_automation_busy(m));

        // Count running items across attached runs and matched scheduled scripts.
        let mut running_count = 0usize;
        let mut folded_label: Option<String> = None;
        if let Some(run) = attached {
            let strip = chat_strip(run);
            if matches!(strip.outcome, Outcome::Starting | Outcome::Running) {
                running_count += 1;
                folded_label = Some(safe_text(&run.name, 48));
            }
        }
        for run in &pane_runs {
            if run.state == RunState::Running {
                running_count += 1;
                if folded_label.is_none() {
                    folded_label = Some(safe_text(&run.name, 48));
                }
            }
        }
        for entry in &scheduled {
            if entry.running.is_some()
                && attached.is_none_or(|run| run.run != entry.running)
                && pane_runs.iter().all(|run| Some(run.id) != entry.running)
            {
                running_count += 1;
                if folded_label.is_none() {
                    folded_label = Some(safe_text(&entry.name, 48));
                }
            }
        }

        let paused_all = status.is_some_and(|s| s.daemon.paused_all);
        let soonest = scheduled.iter().find(|entry| entry.running.is_none());
        let (summary, badge_color) = if running_count > 0 {
            (
                fl!("chat-rail-automations-running", count = running_count),
                crate::menu::accent(theme),
            )
        } else if let Some(entry) = soonest {
            if folded_label.is_none() {
                folded_label = Some(safe_text(&entry.name, 48));
            }
            if paused_all {
                (fl!("chat-rail-automations-paused"), rgb(theme.muted))
            } else {
                let left = entry.next - now;
                let color = if left <= SOON_SECONDS {
                    crate::menu::accent(theme)
                } else {
                    rgb(theme.muted)
                };
                (format_until(entry.next, now), color)
            }
        } else {
            let count = usize::from(attached.is_some()) + pane_runs.len();
            let color = if let Some(run) = attached {
                match chat_strip(run).outcome {
                    Outcome::Passed => rgb(hues.green),
                    Outcome::Prompted | Outcome::Failed => rgb(hues.red),
                    Outcome::Starting | Outcome::Running => rgb(hues.yellow),
                }
            } else {
                rgb(theme.muted)
            };
            (count.to_string(), color)
        };

        let open = self
            .chat_rail_fold(chat, RailSection::Automations)
            .is_open();
        let folded_step = if open { None } else { folded_label };

        let has_attached = attached.is_some() || !pane_runs.is_empty();
        let has_scheduled = !scheduled.is_empty();
        let show_subheadings = has_attached && has_scheduled;

        let mut body = div()
            .debug_selector(|| "chat-rail-automations".into())
            .flex()
            .flex_col()
            .gap(px(6.));

        if has_attached {
            if show_subheadings {
                body = body.child(self.render_rail_automation_subheading(
                    fl!("chat-rail-automations-attached-heading"),
                    small,
                ));
            }
            if let Some(run) = attached {
                body = body.child(self.render_rail_attached_chat_run(pane_id, run, cx));
            }
            if let Some(machine) = &machine {
                for (idx, run) in pane_runs.iter().enumerate() {
                    body = body.child(self.render_rail_pane_run(idx, pane_id, machine, run, cx));
                }
            }
        }

        if has_scheduled {
            if show_subheadings {
                body = body.child(self.render_rail_automation_subheading(
                    fl!("chat-rail-automations-scheduled-heading"),
                    small,
                ));
            }
            let shown = scheduled.len().min(MAX_SCHEDULED);
            for (idx, entry) in scheduled.iter().take(shown).enumerate() {
                if let Some(machine) = &machine {
                    body = body.child(self.render_rail_scheduled_row(
                        idx, pane_id, machine, entry, now, host_busy, cx,
                    ));
                }
            }
            if scheduled.len() > MAX_SCHEDULED {
                body = body.child(
                    div()
                        .text_size(small)
                        .text_color(rgb(theme.muted))
                        .child(fl!("chat-more", count = scheduled.len() - MAX_SCHEDULED)),
                );
            }
        }

        let item_count = usize::from(attached.is_some())
            + pane_runs.len()
            + scheduled.len().min(MAX_SCHEDULED)
            + usize::from(show_subheadings);
        Some(self.render_chat_rail_section(
            chat,
            RailSection::Automations,
            Heading {
                badge_color,
                action: None,
                below_header: None,
                full: (item_count.max(1) as f32) * ROW_HEIGHT + 24.,
                step: folded_step,
                summary,
                title: fl!("chat-rail-automations"),
            },
            body,
            cx,
        ))
    }

    fn render_rail_automation_subheading(&self, label: String, small: Pixels) -> Div {
        div()
            .pt(px(2.))
            .text_size(small * 0.9)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(self.theme.muted))
            .child(label)
    }

    fn render_rail_attached_chat_run(
        &self,
        pane_id: &str,
        run: &crate::automations::ChatRun,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let small = self.chat_small_text();
        let strip = chat_strip(run);
        let going = matches!(strip.outcome, Outcome::Starting | Outcome::Running);
        let stoppable = going && run.run.is_some();
        let (badge_text, tone) = match strip.outcome {
            Outcome::Starting => (fl!("chat-rail-automations-starting"), rgb(hues.yellow)),
            Outcome::Running => {
                let text = run
                    .summary
                    .as_ref()
                    .and_then(|s| {
                        s.current_step.map(|current| {
                            fl!(
                                "chat-rail-automations-step",
                                current = current,
                                total = s.steps.max(current)
                            )
                        })
                    })
                    .unwrap_or_else(|| fl!("chat-rail-automations-running-state"));
                (text, crate::menu::accent(theme))
            }
            Outcome::Passed => (fl!("chat-rail-automations-passed"), rgb(hues.green)),
            Outcome::Prompted => (fl!("chat-rail-automations-prompted"), rgb(hues.red)),
            Outcome::Failed => (fl!("chat-rail-automations-failed"), rgb(hues.red)),
        };
        let progress_ratio = going.then(|| {
            run.summary.as_ref().and_then(|s| {
                let current = s.current_step?;
                let total = s.steps.max(current).max(1);
                Some((current.saturating_sub(1) as f32 / total as f32).clamp(0.08, 1.))
            })
        });
        let progress_ratio = progress_ratio.flatten();

        let pane_open = pane_id.to_owned();
        let pane_action = pane_id.to_owned();
        let (action_id, action_icon, action_hint) = if stoppable {
            (
                "chat-rail-automation-stop",
                "icons/stop.svg",
                fl!("chat-automations-stop"),
            )
        } else {
            (
                "chat-rail-automation-dismiss",
                "icons/close.svg",
                fl!("chat-automations-dismiss"),
            )
        };
        let action_hint = SharedString::from(action_hint);
        let (fg, surface, active) = (theme.foreground, theme.surface, theme.active);
        let scope_label = chat_run_scope_label(run.input.as_ref());

        let header = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(
                svg()
                    .flex_none()
                    .path("icons/automations.svg")
                    .size(px(11.))
                    .text_color(tone),
            )
            .child(
                div()
                    .id("chat-rail-automation-attached-open")
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(small)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_chat_automation_run(Some(&pane_open), window, cx);
                    }))
                    .child(safe_text(&run.name, 80)),
            )
            .child(chat_rail_badge(badge_text, tone, small * 0.9))
            .child(
                div()
                    .id(action_id)
                    .debug_selector(move || action_id.into())
                    .flex_none()
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .hover(move |b| b.bg(rgb(active)))
                    .tooltip(move |_, cx| {
                        cx.new(|_| crate::menu::SettingsHint {
                            text: action_hint.clone(),
                            foreground: fg,
                            surface,
                        })
                        .into()
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if stoppable {
                            this.stop_chat_automation_run(&pane_action, cx);
                        } else {
                            this.dismiss_chat_automation_run(&pane_action, cx);
                        }
                    }))
                    .child(
                        svg()
                            .path(action_icon)
                            .size(px(10.))
                            .text_color(rgb(theme.muted)),
                    ),
            );

        let meta = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(4.))
            .child(chat_rail_badge(scope_label, rgb(theme.muted), small * 0.85))
            .children(strip.pr.as_ref().map(|pr| {
                chat_rail_badge(safe_text(pr, 24), crate::menu::accent(theme), small * 0.85)
            }));

        let checks = strip
            .checks
            .iter()
            .map(|check| {
                let (icon, color) = match check.mark {
                    Mark::Pass => ("icons/check.svg", hues.green),
                    Mark::Fail => ("icons/close.svg", hues.red),
                    Mark::Wait => ("icons/refresh.svg", hues.yellow),
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .text_size(small * 0.92)
                    .child(
                        svg()
                            .flex_none()
                            .path(icon)
                            .size(px(10.))
                            .text_color(rgb(color)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .child(safe_text(&check.label, 48)),
                    )
                    .when(!check.detail.is_empty(), |row| {
                        row.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(theme.subtext()))
                                .child(safe_text(&check.detail, 90)),
                        )
                    })
            })
            .collect::<Vec<_>>();

        div()
            .debug_selector(|| "chat-rail-automation-attached".into())
            .p(px(7.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(header)
            .child(meta)
            .children(progress_ratio.map(|ratio| {
                div()
                    .w_full()
                    .h(px(3.5))
                    .rounded_full()
                    .bg(rgb(theme.active))
                    .child(div().h_full().w(relative(ratio)).rounded_full().bg(tone))
            }))
            .when(!checks.is_empty(), |card| {
                card.child(div().flex().flex_col().gap(px(2.)).children(checks))
            })
            .children(strip.detail.as_ref().filter(|_| !going).map(|detail| {
                div()
                    .truncate()
                    .text_size(small * 0.92)
                    .text_color(rgb(theme.subtext()))
                    .child(safe_text(detail, 140))
            }))
    }

    fn render_rail_pane_run(
        &self,
        index: usize,
        pane_id: &str,
        machine: &Machine,
        run: &RunSummary,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let look = run_look(run.state);
        let color = rgb(look.color(theme));
        let running = run.state == RunState::Running;
        let badge = if running {
            run.current_step
                .map(|current| {
                    fl!(
                        "chat-rail-automations-step",
                        current = current,
                        total = run.steps.max(current)
                    )
                })
                .unwrap_or_else(|| fl!("chat-rail-automations-running-state"))
        } else {
            match run.state {
                RunState::Completed => fl!("chat-rail-automations-passed"),
                RunState::Interrupted => fl!("chat-rail-automations-paused"),
                RunState::Stopped | RunState::Halted | RunState::Failed => {
                    fl!("chat-rail-automations-failed")
                }
                RunState::Running => fl!("chat-rail-automations-running-state"),
            }
        };
        let progress_ratio = running.then(|| {
            let current = run.current_step?;
            let total = run.steps.max(current).max(1);
            Some((current.saturating_sub(1) as f32 / total as f32).clamp(0.08, 1.))
        });
        let progress_ratio = progress_ratio.flatten();

        let open_machine = machine.clone();
        let open_path = run.script.clone();
        let run_id = run.id;
        let stop_machine = machine.clone();
        let pane_dismiss = pane_id.to_owned();
        let active = theme.active;

        div()
            .debug_selector(move || format!("chat-rail-automation-pane-run-{index}"))
            .p(px(7.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        svg()
                            .flex_none()
                            .path(look.icon())
                            .size(px(11.))
                            .text_color(color),
                    )
                    .child(
                        div()
                            .id(("chat-rail-automation-pane-open", index))
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(small)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.show_activity_panel(ActivityPanel::Automations, window, cx);
                                this.open_automation(
                                    Opened::Run {
                                        machine: open_machine.clone(),
                                        path: open_path.clone(),
                                        run: run_id,
                                    },
                                    cx,
                                );
                            }))
                            .child(safe_text(&run.name, 80)),
                    )
                    .child(chat_rail_badge(badge, color, small * 0.9))
                    .child(
                        div()
                            .id((
                                if running {
                                    "chat-rail-automation-pane-stop"
                                } else {
                                    "chat-rail-automation-pane-dismiss"
                                },
                                index,
                            ))
                            .debug_selector(move || {
                                if running {
                                    format!("chat-rail-automation-pane-stop-{index}")
                                } else {
                                    format!("chat-rail-automation-pane-dismiss-{index}")
                                }
                            })
                            .flex_none()
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(corners::SMALL))
                            .cursor_pointer()
                            .hover(move |b| b.bg(rgb(active)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                if running {
                                    this.automation_action(
                                        &stop_machine,
                                        Action::Stop { run: run_id },
                                        cx,
                                    );
                                } else {
                                    this.dismiss_pane_automation_run(&pane_dismiss, run_id, cx);
                                }
                            }))
                            .child(
                                svg()
                                    .path(if running {
                                        "icons/stop.svg"
                                    } else {
                                        "icons/close.svg"
                                    })
                                    .size(px(10.))
                                    .text_color(rgb(theme.muted)),
                            ),
                    ),
            )
            .children(progress_ratio.map(|ratio| {
                div()
                    .w_full()
                    .h(px(3.5))
                    .rounded_full()
                    .bg(rgb(theme.active))
                    .child(div().h_full().w(relative(ratio)).rounded_full().bg(color))
            }))
            .children(run.detail.as_ref().filter(|_| !running).map(|detail| {
                div()
                    .truncate()
                    .text_size(small * 0.92)
                    .text_color(rgb(theme.subtext()))
                    .child(safe_text(detail, 140))
            }))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_rail_scheduled_row(
        &self,
        index: usize,
        pane_id: &str,
        machine: &Machine,
        entry: &ScheduledEntry,
        now: i64,
        host_busy: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let active = theme.active;
        let is_running = entry.running.is_some();
        let (countdown_text, countdown_color) = if is_running {
            let text = entry
                .running_step
                .map(|(cur, total)| fl!("chat-rail-automations-step", current = cur, total = total))
                .unwrap_or_else(|| fl!("chat-rail-automations-running-state"));
            (text, crate::menu::accent(theme))
        } else if entry.paused_all {
            (fl!("chat-rail-automations-paused"), rgb(theme.muted))
        } else {
            let left = entry.next - now;
            let color = if left <= SOON_SECONDS {
                crate::menu::accent(theme)
            } else {
                rgb(theme.subtext())
            };
            (format_until(entry.next, now), color)
        };
        let icon_path = if is_running {
            "icons/status-solid-working.svg"
        } else {
            "icons/automations.svg"
        };
        let icon_color = if is_running || (!entry.paused_all && entry.next - now <= SOON_SECONDS) {
            crate::menu::accent(theme)
        } else {
            rgb(theme.muted)
        };

        let open_machine = machine.clone();
        let open_path = entry.path.clone();
        let open_run = entry.running;
        let can_run = !is_running && !host_busy;

        let run_button = can_run.then(|| {
            let pane = pane_id.to_owned();
            let run_machine = machine.clone();
            let entry_clone = entry.clone();
            let hint = SharedString::from(fl!("chat-automations-run"));
            let (fg, surface) = (theme.foreground, theme.surface);
            div()
                .id(("chat-rail-automation-run", index))
                .debug_selector(move || format!("chat-rail-automation-run-{index}"))
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .hover(move |b| b.bg(rgb(active)))
                .tooltip(move |_, cx| {
                    cx.new(|_| crate::menu::SettingsHint {
                        text: hint.clone(),
                        foreground: fg,
                        surface,
                    })
                    .into()
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(kind) = entry_clone.kind {
                        let chat_auto = ChatAutomation {
                            path: entry_clone.path.clone(),
                            name: entry_clone.name.clone(),
                            trigger: entry_clone.trigger.clone(),
                            index: entry_clone.index,
                            kind,
                            last_run: entry_clone.last_run,
                            schedule: entry_clone.schedule.clone(),
                            running: false,
                        };
                        this.start_chat_automation(&pane, run_machine.clone(), &chat_auto, cx);
                    } else {
                        this.automation_action(
                            &run_machine,
                            Action::RunNow {
                                path: entry_clone.path.clone(),
                                trigger: Some(entry_clone.trigger.clone()),
                                input: None,
                            },
                            cx,
                        );
                    }
                }))
                .child(
                    svg()
                        .path("icons/play.svg")
                        .size(px(9.))
                        .text_color(rgb(theme.subtext())),
                )
        });

        let subtitle = format!("{} · {}", entry.scope.label(), entry.schedule);

        div()
            .debug_selector(move || format!("chat-rail-automation-scheduled-{index}"))
            .px(px(6.))
            .py(px(5.))
            .rounded(px(corners::SMALL))
            .bg(rgb(theme.surface))
            .border_1()
            .border_color(rgb(theme.active))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        svg()
                            .flex_none()
                            .path(icon_path)
                            .size(px(10.))
                            .text_color(icon_color),
                    )
                    .child(
                        div()
                            .id(("chat-rail-automation-scheduled-open", index))
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(small)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.show_activity_panel(ActivityPanel::Automations, window, cx);
                                let opened = match open_run {
                                    Some(run) => Opened::Run {
                                        machine: open_machine.clone(),
                                        path: open_path.clone(),
                                        run,
                                    },
                                    None => Opened::Script {
                                        machine: open_machine.clone(),
                                        path: open_path.clone(),
                                    },
                                };
                                this.open_automation(opened, cx);
                            }))
                            .child(safe_text(&entry.name, 72)),
                    )
                    .child(chat_rail_badge(
                        countdown_text,
                        countdown_color,
                        small * 0.88,
                    ))
                    .children(run_button),
            )
            .child(
                div()
                    .pl(px(15.))
                    .truncate()
                    .text_size(small * 0.88)
                    .text_color(rgb(theme.muted))
                    .child(safe_text(&subtitle, 96)),
            )
    }
}

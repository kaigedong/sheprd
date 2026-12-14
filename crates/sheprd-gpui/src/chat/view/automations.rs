//! The composer's Automations popover: the automations the
//! chat can start on its pull request (approved `for_each = "pr"`
//! triggers), a switch between this chat's PR and every open one, and a
//! Run button each. The run then shows in the strip over the composer
//! ([`strip`]).

mod strip;

use super::super::chats::{ChatPane, Menu};
use crate::automations::{ChatAutomation, ChatScope, Machine};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, notifications::safe_text};
use gpui::{prelude::*, *};

/// Maximum width in a wide split.
const WIDTH: f32 = 400.;

/// Where the chat runs, which picks the automations of its repository.
pub(crate) fn chat_cwd(chat: &ChatPane) -> Option<&str> {
    chat.session
        .transcript()
        .session
        .as_ref()
        .and_then(|session| session.cwd.as_deref())
}

impl SheprdWindow {
    /// The popover over the composer while [`Menu::Automations`] is open.
    pub(super) fn render_chat_automations(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if chat.menu != Some(Menu::Automations) {
            return None;
        }
        let (machine, offered) = self.chat_automations(&chat.target, chat_cwd(chat))?;
        let theme = &self.theme;
        let small = self.chat_small_text();
        let pane_id = chat.target.pane_id.clone();
        let scope = self.automations.chats.scope(&pane_id);
        let busy = self.chat_automation_busy(&machine);
        let pull = chat.session.transcript().worked_pull_requests().next_back();
        let title = pull.map_or_else(
            || fl!("chat-automations-no-pr"),
            |pull| fl!("chat-automations-pr", number = pull.number),
        );
        let place = pull
            .map(|pull| pull.repo.clone())
            .or_else(|| chat_cwd(chat).map(str::to_owned))
            .unwrap_or_default();
        let header = div()
            .px(px(8.))
            .pt(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                svg()
                    .flex_none()
                    .path("icons/pull-request.svg")
                    .size(px(13.))
                    .text_color(rgb(theme.ink(theme.palette[2]))),
            )
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(safe_text(&title, 80)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(safe_text(&place, 200)),
            );
        let segment = |id: &'static str, label: String, value: ChatScope| {
            let on = scope == value;
            let pane = pane_id.clone();
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_1()
                .py(px(3.))
                .flex()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .text_size(small)
                .when(on, |segment| {
                    segment
                        .bg(rgb(theme.background))
                        .font_weight(FontWeight::MEDIUM)
                })
                .text_color(rgb(if on {
                    theme.foreground
                } else {
                    theme.subtext()
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.set_chat_automation_scope(&pane, value, cx);
                }))
                .child(label)
        };
        let has_pr_trigger = offered
            .iter()
            .any(|a| a.kind == sheprd_automation::report::ForEach::Pr);
        let switch = has_pr_trigger.then(|| {
            div()
                .debug_selector(|| "chat-automations-scope".into())
                .m(px(4.))
                .p(px(2.))
                .flex()
                .rounded(px(corners::CONTROL))
                .bg(rgb(theme.active))
                .child(segment(
                    "chat-automations-scope-pane",
                    fl!("chat-automations-scope-pane"),
                    ChatScope::Pane,
                ))
                .child(segment(
                    "chat-automations-scope-all",
                    fl!("chat-automations-scope-all"),
                    ChatScope::All,
                ))
        });
        let rows = offered
            .into_iter()
            .enumerate()
            .map(|(index, automation)| {
                self.render_chat_automation_row(index, &pane_id, &machine, automation, busy, cx)
            })
            .collect::<Vec<_>>();
        let footer = div()
            .id("chat-automations-open")
            .debug_selector(|| "chat-automations-open".into())
            .mt(px(4.))
            .px(px(8.))
            .py(px(5.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .text_size(small)
            .text_color(rgb(theme.subtext()))
            .cursor_pointer()
            .hover(|row| row.bg(rgb(theme.active)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click({
                let pane = pane_id.clone();
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.toggle_chat_menu(&pane, Menu::Automations, window, cx);
                    this.open_chat_automation_run(None, window, cx);
                })
            })
            .child(svg().path("icons/settings.svg").size(px(11.)))
            .child(div().flex_none().child(fl!("chat-automations-open")))
            .child(div().flex_1())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(fl!("chat-automations-footer")),
            );
        Some(
            div()
                .absolute()
                .when(chat.long_form.open, |frame| frame.bottom(px(66.)))
                .when(!chat.long_form.open, |frame| frame.bottom(relative(1.)))
                .left(px(12.))
                .right(px(12.))
                .max_w(px(WIDTH))
                .child(
                    div()
                        .id("chat-automations-popover")
                        .debug_selector(|| "chat-automations-popover".into())
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .p(px(4.))
                        .rounded(px(corners::CONTROL))
                        .border_1()
                        .border_color(rgb(theme.active))
                        .bg(rgb(theme.surface))
                        .shadow_md()
                        .child(header)
                        .children(switch)
                        .child(
                            div()
                                .id("chat-automations-rows")
                                .flex()
                                .flex_col()
                                .max_h(px(300.))
                                .overflow_y_scroll()
                                .children(rows),
                        )
                        .child(footer),
                )
                .into_any_element(),
        )
    }

    /// One automation: its name, its schedule, and Run.
    fn render_chat_automation_row(
        &self,
        index: usize,
        pane_id: &str,
        machine: &Machine,
        automation: ChatAutomation,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let blocked = busy || automation.running;
        let label = if automation.running {
            fl!("chat-automations-already-running")
        } else {
            fl!("chat-automations-run")
        };
        let primary = index == 0 && !blocked;
        let pane = pane_id.to_owned();
        let machine = machine.clone();
        let (name, schedule) = (automation.name.clone(), automation.schedule.clone());
        let run = div()
            .id(("chat-automation-run", index))
            .debug_selector(move || format!("chat-automation-run-{index}"))
            .flex_none()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(corners::CONTROL))
            .text_size(small)
            .when(primary, |button| {
                button
                    .bg(rgb(theme.primary()))
                    .text_color(rgb(theme.text_on(theme.primary())))
            })
            .when(!primary, |button| {
                button
                    .border_1()
                    .border_color(rgb(theme.active))
                    .text_color(rgb(if blocked {
                        theme.muted
                    } else {
                        theme.subtext()
                    }))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(!blocked, |button| {
                button.cursor_pointer().on_click(cx.listener(
                    move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.toggle_chat_menu(&pane, Menu::Automations, window, cx);
                        this.start_chat_automation(&pane, machine.clone(), &automation, cx);
                    },
                ))
            })
            .child(label);
        div()
            .debug_selector(move || format!("chat-automation-{index}"))
            .px(px(8.))
            .py(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(corners::SMALL))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(safe_text(&name, 80)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(small)
                            .text_color(rgb(theme.subtext()))
                            .child(safe_text(&schedule, 120)),
                    ),
            )
            .child(run)
            .into_any_element()
    }
}

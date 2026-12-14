//! What sits between the entries and the composer: permission requests,
//! and queued prompts.

use crate::chat::{chats::ChatPane, view::Hues};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, PermissionKind};

/// Queued prompts in view at once; the list scrolls past them.
const QUEUE_ROWS: f32 = 3.5;
/// Characters of a queued prompt shown.
const QUEUED: usize = 160;

impl SheprdWindow {
    pub(super) fn render_chat_permissions(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        chat.session
            .transcript()
            .permissions
            .iter()
            .map(|permission| {
                let buttons = permission
                    .options
                    .iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let color = match option.kind {
                            kind if kind.allows() => hues.green,
                            PermissionKind::RejectOnce | PermissionKind::RejectAlways => hues.red,
                            _ => theme.foreground,
                        };
                        let pane_id = chat.target.pane_id.clone();
                        let command = Command::Answer {
                            option: option.id.clone(),
                            permission: permission.id,
                        };
                        div()
                            .id(("chat-answer", permission.id.0 * 64 + index as u64))
                            .debug_selector(move || format!("chat-answer-{index}"))
                            .flex_none()
                            .px(px(10.))
                            .py(px(3.))
                            .rounded(px(corners::CONTROL))
                            .border_1()
                            .border_color(rgb(color))
                            .text_color(rgb(color))
                            .cursor_pointer()
                            .hover(|button| button.bg(rgb(theme.active)))
                            .child(safe_text(&option.name, 60))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.chat_send(&pane_id, command.clone(), cx);
                            }))
                    });
                div()
                    .debug_selector(|| "chat-permission".into())
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .mx(px(12.))
                    .mb(px(6.))
                    .p(px(8.))
                    .rounded(px(corners::CONTROL))
                    .border_1()
                    .border_color(rgb(hues.yellow))
                    .bg(rgb(theme.surface))
                    .child(match &permission.guest {
                        Some(prompt) => self.render_chat_guest_ask(permission.id.0, prompt),
                        None => div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(safe_text(&permission.title, 400)),
                    })
                    .child(div().flex().flex_wrap().gap(px(6.)).children(buttons))
            })
            .collect()
    }

    pub(super) fn render_chat_queue(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let transcript = chat.session.transcript();
        let queued = &transcript.queued;
        let steer = transcript.turn.is_some()
            && transcript
                .session
                .as_ref()
                .is_some_and(|session| session.can_steer);
        if queued.is_empty() {
            return None;
        }
        let rows: Vec<Div> = queued
            .iter()
            .enumerate()
            .map(|(index, queued)| {
                let pane_id = chat.target.pane_id.clone();
                let id = queued.id;
                // A steered prompt is already with the agent, waiting for
                // its next step, so it cannot be withdrawn or sent again.
                // One held by a stop waits until sent now.
                let label = if queued.steered {
                    fl!("chat-steering")
                } else if queued.held {
                    fl!("chat-held")
                } else {
                    fl!("chat-queued")
                };
                let send_pane = pane_id.clone();
                let send_now = (!queued.steered).then(|| {
                    let action = if steer { "chat-steer" } else { "chat-send-now" };
                    div()
                        .id((action, index))
                        .debug_selector(move || format!("{action}-{index}"))
                        .role(Role::Button)
                        .flex_none()
                        .rounded(px(corners::SMALL))
                        .cursor_pointer()
                        .text_color(rgb(theme.primary()))
                        .hover(|button| button.bg(rgb(theme.active)))
                        .when(steer, |button| {
                            let (foreground, surface) = (theme.foreground, theme.surface);
                            let hint = SharedString::from(fl!("chat-steer-hint"));
                            button
                                .aria_label(hint.clone())
                                .size(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    svg()
                                        .path("icons/steer.svg")
                                        .size(px(15.))
                                        .text_color(rgb(theme.primary())),
                                )
                                .tooltip(move |_, cx| {
                                    cx.new(|_| crate::menu::SettingsHint {
                                        text: hint.clone(),
                                        foreground,
                                        surface,
                                    })
                                    .into()
                                })
                        })
                        .when(!steer, |button| {
                            button.px(px(6.)).child(fl!("chat-send-now"))
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.chat_send(&send_pane, Command::SendNow { id }, cx);
                        }))
                });
                let withdraw = (!queued.steered).then(|| {
                    div()
                        .id(("chat-unqueue", index))
                        .debug_selector(move || format!("chat-unqueue-{index}"))
                        .flex_none()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(corners::SMALL))
                        .cursor_pointer()
                        .hover(|button| button.bg(rgb(theme.active)))
                        .child(
                            svg()
                                .path("icons/close.svg")
                                .size(px(10.))
                                .text_color(rgb(theme.foreground)),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.chat_send(&pane_id, Command::Unqueue { id }, cx);
                        }))
                });
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mx(px(12.))
                    .mb(px(4.))
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(corners::SMALL))
                    .bg(rgb(theme.surface))
                    .child(div().flex_none().text_color(rgb(theme.muted)).child(label))
                    .children(queued.guest.as_ref().map(|guest| {
                        div()
                            .flex_none()
                            .text_color(rgb(hues.purple))
                            .child(safe_text(&guest.label(), 100))
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(safe_text(&queued.text, QUEUED)),
                    )
                    .children(send_now)
                    .children(withdraw)
            })
            .collect();
        // A height-limited list that scrolls, so a long queue keeps every
        // prompt's withdraw button and never pushes the composer out.
        let row = self.chat_text_size() * 1.5 + 10.;
        Some(
            div()
                .id("chat-queue")
                .debug_selector(|| "chat-queue".into())
                .flex_none()
                .flex()
                .flex_col()
                .max_h(px(row * QUEUE_ROWS))
                .overflow_y_scroll()
                .children(rows),
        )
    }
}

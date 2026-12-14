//! The agent's suggested next messages (`::next`) as chips above the
//! composer: a click sends one as a prompt, an Option-click puts it in the
//! composer to edit, and ✕ puts them all away until the next reply. The
//! one chip to continue with has no ✕: typing puts it away. A suggestion
//! naming a text shortcut shows its title and sends its text.

use crate::chat::{
    chats::{ChatPane, Menu},
    next_steps::{Chip, chips, offer},
    view::shortcuts::TEXT_SHORTCUT_ICON,
};
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, EntryId};

impl SheprdWindow {
    /// The chips, while the chat offers suggestions and the composer is empty.
    pub(super) fn render_chat_next_steps(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if matches!(chat.menu, Some(Menu::Suggestions(_))) {
            return None;
        }
        let empty = chat
            .composer
            .as_ref()
            .is_some_and(|input| input.read(cx).text().is_empty());
        // Files still copying belong to the next typed prompt, not a chip's.
        if !empty || !chat.attachments.is_empty() || chat.uploading > 0 {
            return None;
        }
        let offer = offer(chat.session.transcript(), chat.next_dismissed)?;
        let chips = chips(offer.steps, &crate::text_shortcuts::Store::current(cx));
        if chips.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let small = self.chat_small_text();
        let pane_id = chat.target.pane_id.clone();
        let dismissed_in = pane_id.clone();
        let entry = offer.entry;
        let continues = offer.continues;
        let chips = chips.into_iter().enumerate().map(|(index, chip)| {
            let main = index == 0;
            let (fill, border, ink) = if main {
                let fill = theme.primary();
                (fill, fill, theme.text_on(fill))
            } else {
                (theme.surface, theme.active, theme.foreground)
            };
            let pane_id = pane_id.clone();
            div()
                .id(("chat-next", index))
                .debug_selector(move || format!("chat-next-{index}"))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(4.))
                .max_w(px(420.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(border))
                .bg(rgb(fill))
                .text_size(small)
                .text_color(rgb(ink))
                .cursor_pointer()
                .hover(|chip| chip.border_color(rgb(theme.primary())))
                .when(chip.shortcut.is_some(), |button| {
                    button.child(
                        svg()
                            .path(TEXT_SHORTCUT_ICON)
                            .id("shortcut-icon")
                            .debug_selector(move || format!("chat-next-shortcut-{index}"))
                            .role(Role::Image)
                            .aria_label(fl!("chat-shortcuts-button"))
                            .flex_none()
                            .size(small)
                            .text_color(rgb(ink)),
                    )
                })
                .child(div().min_w_0().child(safe_text(&chip.label, 200)))
                .child(
                    svg()
                        .flex_none()
                        .path("icons/arrow-up.svg")
                        .size(px(10.))
                        .text_color(rgb(ink)),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if event.modifiers().alt {
                        this.edit_chat_next_step(&pane_id, &chip.text, window, cx);
                    } else {
                        this.send_chat_next_step(&pane_id, entry, &chip, cx);
                    }
                }))
        });
        let dismiss = div()
            .id("chat-next-dismiss")
            .debug_selector(|| "chat-next-dismiss".into())
            .flex_none()
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|button| button.bg(rgb(theme.active)))
            .child(
                svg()
                    .path("icons/close.svg")
                    .size(px(9.))
                    .text_color(rgb(theme.subtext())),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.dismiss_chat_next_steps(&dismissed_in, entry, cx);
            }));
        let row = div()
            .debug_selector(|| "chat-next-steps".into())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(4.));
        // Continuing sits alone over the send button, as the prompt it
        // sends would; typing anything puts it away, so it needs no ✕.
        if continues {
            return Some(row.justify_end().children(chips));
        }
        Some(
            row.child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("chat-next-label")),
            )
            .children(chips)
            .child(dismiss)
            .child(
                div()
                    .text_size(small)
                    .text_color(rgb(theme.muted))
                    .child(fl!("chat-next-hint")),
            ),
        )
    }

    /// Sends `chip`, one of `entry`'s suggestions, as the next prompt, as
    /// if typed and sent, counting a use of the shortcut it names. Once
    /// sent, `entry`'s chips go away at once, before the prompt reaches the
    /// transcript, so a second click sends nothing.
    pub(in crate::chat) fn send_chat_next_step(
        &mut self,
        pane_id: &str,
        entry: EntryId,
        chip: &Chip,
        cx: &mut Context<Self>,
    ) {
        let text = chip.text.as_str();
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if pane.next_dismissed == Some(entry) || pane.uploading > 0 {
            return;
        }
        pane.history.push(text, pane.session.transcript());
        let mut origin = pane.target.origin(cx);
        // The agent hears the order this use makes; the count itself is
        // saved only once the prompt went.
        if let Some(id) = &chip.shortcut {
            origin.shortcuts = crate::text_shortcuts::Store::hints_after_use(cx, id);
        }
        let origin = Some(origin);
        pane.error = match pane.send(Command::Prompt {
            attachments: Vec::new(),
            origin,
            text: text.to_owned(),
        }) {
            Ok(_) => {
                pane.next_dismissed = Some(entry);
                if let Some(id) = &chip.shortcut {
                    crate::text_shortcuts::Store::record_use(cx, id);
                }
                None
            }
            Err(error) => Some(crate::i18n::Localize::localize(&error)),
        };
        cx.notify();
    }

    /// Puts `text` in the composer and focuses it, to edit before sending.
    pub(super) fn edit_chat_next_step(
        &mut self,
        pane_id: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.composer.clone())
        else {
            return;
        };
        input.update(cx, |input, cx| {
            input.clear(cx);
            input.replace_text_in_range(None, text, window, cx);
        });
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Hides `entry`'s suggestions in `pane_id` until another reply.
    fn dismiss_chat_next_steps(&mut self, pane_id: &str, entry: EntryId, cx: &mut Context<Self>) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.next_dismissed = Some(entry);
            cx.notify();
        }
    }
}

//! The desktop composer's `/suggestions` picker. Like Option-clicking a
//! chip, picking an older suggestion leaves it in the draft for review.

use super::super::{
    chats::{ChatInput, ChatPane, Menu},
    next_steps::{self, Suggestion},
};
use crate::{SheprdWindow, config::corners, i18n::fl, notifications::safe_text};
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(in crate::chat) fn open_chat_suggestions(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let Some(input) = pane.composer.clone() else {
            return;
        };
        // A stale click must never replace a draft that has moved on.
        let draft = input.read(cx).text().trim();
        let offered = (pane.menu == Some(Menu::Shortcuts) && draft.is_empty())
            || draft
                .strip_prefix('/')
                .is_some_and(|typed| next_steps::COMMAND.starts_with(typed));
        if pane.input() != ChatInput::Composer || super::sign_in::wants_code(pane) || !offered {
            return;
        }
        let rows = next_steps::history(
            pane.session.transcript(),
            &crate::text_shortcuts::Store::current(cx),
        );
        pane.completion = 0;
        pane.history.stop();
        // The picker sits above the composer and needs the editor's space.
        if pane.long_form.open {
            self.toggle_chat_long_form(pane_id, window, cx);
        }
        input.update(cx, |input, cx| input.clear(cx));
        self.toggle_chat_menu(pane_id, Menu::Suggestions(rows.into()), window, cx);
    }

    pub(in crate::chat) fn pick_chat_suggestion(
        &mut self,
        pane_id: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        let Some(menu @ Menu::Suggestions(_)) = pane.menu.clone() else {
            return;
        };
        if pane.input() != ChatInput::Composer
            || super::sign_in::wants_code(pane)
            || pane
                .composer
                .as_ref()
                .is_none_or(|input| !input.read(cx).text().is_empty())
        {
            return;
        }
        self.toggle_chat_menu(pane_id, menu, window, cx);
        self.edit_chat_next_step(pane_id, text, window, cx);
    }

    pub(super) fn chat_suggestion_rows(
        &self,
        chat: &ChatPane,
        suggestions: &[Suggestion],
        query: &str,
        rows: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let theme = &self.theme;
        for (index, suggestion) in next_steps::matching(suggestions, query).enumerate() {
            let pane = chat.target.pane_id.clone();
            let text = suggestion.chip.text.clone();
            rows.push(
                div()
                    .id(("chat-suggestion", index))
                    .debug_selector(move || format!("chat-suggestion-{index}"))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(corners::SMALL))
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(theme.active)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(safe_text(&suggestion.chip.label, 200)),
                    )
                    .when(suggestion.sent, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_size(self.chat_small_text())
                                .text_color(rgb(theme.muted))
                                .child(fl!("chat-suggestions-sent")),
                        )
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.pick_chat_suggestion(&pane, &text, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if suggestions.is_empty() {
            Some(fl!("chat-suggestions-empty"))
        } else if rows.is_empty() {
            Some(fl!("chat-suggestions-no-match"))
        } else {
            None
        }
    }
}

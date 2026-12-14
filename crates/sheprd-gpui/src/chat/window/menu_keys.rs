//! Keys in the search field of a menu open over a chat's composer: Enter
//! takes the selection, Escape closes the menu.

use super::super::chats;
use crate::{SheprdWindow, search_input::SearchInput};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::Command;

impl SheprdWindow {
    /// Enter in a menu's search field picks the selection (Cmd/Ctrl+Enter
    /// stages a shortcut with a trailing newline while keeping the popover
    /// open); Escape closes the menu.
    pub(super) fn chat_menu_search_key(
        &mut self,
        pane_id: &str,
        search: &Entity<SearchInput>,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if search.read(cx).is_composing() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        let secondary_only = crate::keymap::secondary(&modifiers)
            && !modifiers.shift
            && !modifiers.alt
            && !modifiers.function
            && if cfg!(target_os = "macos") {
                !modifiers.control
            } else {
                !modifiers.platform
            };
        if modifiers.modified() && !secondary_only {
            return;
        }
        let Some(pane) = self.chats.pane(pane_id) else {
            return;
        };
        let Some(menu) = pane.menu.clone() else {
            return;
        };
        match event.keystroke.key.as_str() {
            key @ ("enter" | "tab" | "up" | "down" | "escape")
                if menu == chats::Menu::Shortcuts && (!secondary_only || key == "enter") =>
            {
                let picked = self.chat_palette_key(pane_id, key, secondary_only, window, cx);
                if picked && secondary_only {
                    search.update(cx, |input, cx| input.clear(cx));
                }
            }
            "enter" if !secondary_only && let chats::Menu::Suggestions(rows) = &menu => {
                let query = search.read(cx).text().to_owned();
                if let Some(row) = super::super::next_steps::matching(rows, &query).next() {
                    self.pick_chat_suggestion(pane_id, &row.chip.text, window, cx);
                }
            }
            "enter" if !secondary_only && menu == chats::Menu::Resume => {
                let query = search.read(cx).text().to_owned();
                self.pick_first_chat_resume(pane_id, &query, window, cx);
            }
            "enter" if !secondary_only => {
                let query = search.read(cx).text().to_owned();
                let picked = match &menu {
                    chats::Menu::Setting(id) => pane
                        .session
                        .transcript()
                        .options
                        .iter()
                        .find(|option| &option.id == id),
                    _ => None,
                }
                .and_then(|option| match &option.kind {
                    sheprd_chat_protocol::OptionKind::Select { choices, .. } => {
                        super::super::view::matching(choices, &query)
                            .next()
                            .map(|(_, choice)| Command::SetOption {
                                id: option.id.clone(),
                                value: sheprd_chat_protocol::OptionValue::Choice {
                                    id: choice.id.clone(),
                                },
                            })
                    }
                    sheprd_chat_protocol::OptionKind::Toggle { .. } => None,
                });
                self.toggle_chat_menu(pane_id, menu, window, cx);
                if let Some(command) = picked {
                    self.chat_send(pane_id, command, cx);
                }
            }
            "escape" if !secondary_only => self.toggle_chat_menu(pane_id, menu, window, cx),
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }
}

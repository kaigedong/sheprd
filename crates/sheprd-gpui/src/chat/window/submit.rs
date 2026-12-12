//! Sending what the composer holds: a prompt for the agent, or the code
//! or key a sign-in in progress asked for.

use super::super::chats;
use crate::{
    SheprdWindow,
    i18n::{Localize, fl},
    multiline_input::MultilineInput,
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Attachment, Command, MAX_PROMPT_SIZE};

impl SheprdWindow {
    /// Sends what the composer holds, as Enter does.
    pub(in crate::chat) fn send_chat_composer(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(input) = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.composer.clone())
        else {
            return;
        };
        self.submit_chat_prompt(pane_id, &input, cx);
        cx.notify();
    }

    pub(in crate::chat) fn submit_chat_prompt(
        &mut self,
        pane_id: &str,
        input: &Entity<MultilineInput>,
        cx: &mut Context<Self>,
    ) {
        // A code or key the sign-in asked for goes to the sign-in, never to
        // the agent or the prompt history.
        if self.submit_chat_sign_in_code(pane_id, input, cx) {
            return;
        }
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let text = input.read(cx).text().to_owned();
        if text.trim().is_empty() && pane.attachments.is_empty() && pane.uploading == 0 {
            return;
        }
        // Files still copying to an SSH host belong to this prompt; sending
        // now would leave them for the next one.
        if pane.uploading > 0 {
            pane.error = Some(fl!("chat-files-copying"));
            return;
        }
        if text.len() > MAX_PROMPT_SIZE {
            pane.error = Some(fl!("chat-prompt-too-long"));
            return;
        }
        if self.route_home_prompt(pane_id, &text, cx) {
            return;
        }
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if !text.trim().is_empty() {
            pane.history.push(&text, pane.session.transcript());
        }
        let attachments = pane
            .attachments
            .iter()
            .map(|path| Attachment {
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        let origin = Some(pane.target.origin(cx));
        match pane.send(Command::Prompt {
            attachments,
            origin,
            text,
        }) {
            Ok(_) => {
                pane.error = None;
                pane.attachments.clear();
                if pane.menu == Some(chats::Menu::Shortcuts) {
                    pane.menu = None;
                    pane.menu_search = None;
                    pane.shortcuts.set(false, crate::motion::now(), false);
                }
                let used = std::mem::take(&mut pane.pending_shortcut_uses);
                input.update(cx, |input, cx| input.clear(cx));
                if !used.is_empty() {
                    crate::text_shortcuts::Store::record_uses(cx, &used);
                }
            }
            Err(error) => pane.error = Some(error.localize()),
        }
    }
}

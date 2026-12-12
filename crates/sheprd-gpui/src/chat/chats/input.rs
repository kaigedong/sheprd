//! What takes a chat's typing, and what its composer's round button does.

/// What takes the user's typing in a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChatInput {
    /// The chat's own composer, which sends prompts.
    Composer,
    /// Nothing: the transcript takes no prompts, and an inert focus keeps
    /// keys from reaching the terminal beneath the chat.
    ReadOnly,
    /// An observed live agent's own editor, in its terminal below the
    /// conversation. Its mirrored transcript is read-only as well.
    Terminal,
}

/// The composer's round button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SendButton {
    /// Nothing to send: shown, but does nothing.
    Off,
    /// Sends the prompt, queued behind a running turn.
    Send,
    /// Cancels the running turn.
    Stop,
}

impl super::ChatPane {
    /// What the composer's round button does with `text` in the field: as in
    /// the phone app, it stops a running turn while nothing is written or
    /// attached, and sends only once something is.
    pub(crate) fn send_button(&self, text: &str) -> SendButton {
        let drafted = !text.trim().is_empty() || !self.attachments.is_empty() || self.uploading > 0;
        let status = &self.session.transcript().status;
        match (drafted, status) {
            (false, sheprd_chat_protocol::Status::Working) => SendButton::Stop,
            (true, status) if status.accepts_prompts() => SendButton::Send,
            (true, _) if crate::chat::view::sign_in::wants_code(self) => SendButton::Send,
            _ => SendButton::Off,
        }
    }
}

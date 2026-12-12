//! The window's side of signing a chat's agent in (`view::sign_in`):
//! starting and cancelling the login, sending the code it asks for, and
//! opening its page, with the one-time code copied, once the login gives it.
//!
//! The page and the code come from the chat's program, which may run on
//! another computer, so only a page on the agent's own sign-in sites opens
//! by itself, and the code is copied only alongside such a page.

use super::super::{chats::ChatPane, view::sign_in::wants_code};
use crate::{SheprdWindow, i18n::fl, multiline_input::MultilineInput};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Agent, AuthPrompt, AuthState, Command};
use std::time::{Duration, Instant};

/// A sign-in started from this window, watched until its page has opened
/// and its code has been copied, or it went another way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Started {
    method: String,
    /// What the card showed when the click started it: until the program
    /// answers the start, the transcript still says this, which is no news.
    /// Cleared once anything else shows, so the same state coming back is
    /// the answer.
    before: Option<AuthState>,
    /// When a start the transcript still has not answered is let go, so a
    /// start that failed just as before is not watched for ever.
    answer_by: Instant,
    opened: bool,
    copied: bool,
}

/// How long a start may go unanswered in the transcript.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);

impl Started {
    pub(in crate::chat) fn new(method: &str, before: Option<&AuthPrompt>, now: Instant) -> Self {
        Self {
            method: method.to_owned(),
            before: before.map(|auth| auth.state.clone()),
            answer_by: now + ANSWER_WITHIN,
            opened: false,
            copied: false,
        }
    }

    #[cfg(test)]
    pub(in crate::chat) fn method(&self) -> &str {
        &self.method
    }
}

/// A chat pane's sign-in, as this window follows it.
#[derive(Debug, Default)]
pub(crate) struct Here {
    /// A sign-in started from this window, until it is let go.
    started: Option<Started>,
    /// Whether the sign-in asked for a code or key at the last poll: what
    /// the composer holds meanwhile is sign-in input, never a prompt.
    asking: bool,
    /// The unsent message the composer held when the sign-in began asking,
    /// set aside so the box takes only the code or key, and put back once
    /// the sign-in stops asking.
    held: Option<String>,
}

impl Here {
    /// The message set aside while the sign-in asks, which the drafts kept
    /// on this computer hold meanwhile.
    pub(in crate::chat) fn held(&self) -> &str {
        self.held.as_deref().unwrap_or_default()
    }

    #[cfg(test)]
    pub(in crate::chat) fn started(&self) -> Option<&Started> {
        self.started.as_ref()
    }
}

/// `code` if it has the shape of a one-time device code (letters, digits,
/// and dashes), the only code shown, copied, or offered to copy: the chat's
/// program names it and may run on another computer.
pub(in crate::chat) fn device_code(code: &str) -> Option<&str> {
    let shaped = (1..=40).contains(&code.len())
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    shaped.then_some(code)
}

/// What to do now for a sign-in started here.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::chat) struct Step {
    /// A page to open.
    pub(in crate::chat) open: Option<String>,
    /// A code to copy, before the page opens.
    pub(in crate::chat) copy: Option<String>,
    /// Whether to keep watching.
    pub(in crate::chat) keep: bool,
}

/// Whether `url` is a sign-in page of the agent named `agent`.
pub(in crate::chat) fn trusted(agent: &str, url: &str) -> bool {
    agent
        .parse::<Agent>()
        .is_ok_and(|agent| sheprd_client::agent_manage::auth::is_allowed_auth_url(agent, url))
}

/// Moves `started` on with the transcript's `auth`.
pub(in crate::chat) fn step(
    started: &mut Started,
    auth: Option<&AuthPrompt>,
    now: Instant,
) -> Step {
    let Some(auth) = auth else {
        return Step::default();
    };
    if started.before.as_ref() == Some(&auth.state) {
        return Step {
            keep: now < started.answer_by,
            ..Step::default()
        };
    }
    // The program answered; the old state showing again is news now.
    started.before = None;
    let AuthState::InProgress {
        method_id,
        url,
        user_code,
        ..
    } = &auth.state
    else {
        return Step::default();
    };
    if *method_id != started.method {
        return Step::default();
    }
    let mut step = Step {
        keep: true,
        ..Step::default()
    };
    // Nothing happens on this computer until the page is the agent's own.
    let Some(url) = url.as_ref().filter(|url| trusted(&auth.agent, url)) else {
        return step;
    };
    if !started.opened {
        started.opened = true;
        step.open = Some(url.clone());
    }
    if let Some(code) = user_code.as_deref().and_then(device_code)
        && !started.copied
    {
        started.copied = true;
        step.copy = Some(code.to_owned());
    }
    step
}

impl SheprdWindow {
    /// Starts signing in with `method`; its page opens here once known.
    pub(in crate::chat) fn chat_start_sign_in(
        &mut self,
        pane_id: &str,
        method: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            let started = Started::new(
                method,
                pane.session.transcript().auth.as_ref(),
                Instant::now(),
            );
            pane.sign_in.started = Some(started);
        }
        self.chat_send(
            pane_id,
            Command::StartAuth {
                method_id: method.to_owned(),
            },
            cx,
        );
    }

    pub(in crate::chat) fn chat_cancel_sign_in(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.sign_in.started = None;
        }
        self.chat_send(pane_id, Command::CancelAuth, cx);
    }

    /// Follows each chat's sign-in: opens the page of one started here once
    /// its login gives one, copying the code to enter there as soon as it
    /// is known. While the sign-in asks for a code or key, the composer's
    /// unsent message waits aside; once it stops asking, a code or key left
    /// in the box is cleared, so the next Enter cannot send it to the agent,
    /// and the message comes back.
    pub(in crate::chat) fn follow_chat_sign_ins(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut steps = Vec::new();
        let mut texts = Vec::new();
        for pane in self.chats.panes_mut() {
            let asking = wants_code(pane);
            let was_asking = std::mem::replace(&mut pane.sign_in.asking, asking);
            if let Some(composer) = pane.composer.clone()
                && was_asking != asking
            {
                let typed = composer.read(cx).text().to_owned();
                if asking {
                    pane.sign_in.held = Some(typed).filter(|typed| !typed.is_empty());
                    texts.push((composer, String::new()));
                } else {
                    if !typed.is_empty() {
                        pane.error = Some(fl!("chat-sign-in-cleared"));
                    }
                    let held = pane.sign_in.held.take().unwrap_or_default();
                    texts.push((composer, held));
                }
            }
            let ChatPane {
                sign_in, session, ..
            } = pane;
            let Some(started) = sign_in.started.as_mut() else {
                continue;
            };
            let step = step(started, session.transcript().auth.as_ref(), now);
            if !step.keep {
                sign_in.started = None;
            }
            steps.push(step);
        }
        for (composer, text) in texts {
            composer.update(cx, |input, cx| input.set_text_at(&text, text.len(), cx));
        }
        for step in steps {
            if let Some(code) = step.copy {
                cx.write_to_clipboard(ClipboardItem::new_string(code));
            }
            if let Some(url) = step.open {
                cx.open_url(&url);
            }
        }
    }

    /// Sends the composer's text to the sign-in when it asked for a code or
    /// key, clearing the composer; `false` when it did not ask.
    pub(super) fn submit_chat_sign_in_code(
        &mut self,
        pane_id: &str,
        input: &Entity<MultilineInput>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.chats.pane(pane_id).is_some_and(wants_code) {
            return false;
        }
        let value = input.read(cx).text().trim().to_owned();
        if value.is_empty() {
            return true;
        }
        self.chat_send(pane_id, Command::SubmitAuthCode { value }, cx);
        if self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.error.is_none())
        {
            input.update(cx, |input, cx| input.clear(cx));
        }
        true
    }
}

#[cfg(test)]
mod tests;

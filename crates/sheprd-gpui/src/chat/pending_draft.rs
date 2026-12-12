//! Text waiting for a chat that is still starting, to put in its message box
//! once it attaches: unsent, for the person to read, change, and send. A
//! draft is keyed by the [`EndpointId`] the new chat's program will
//! advertise, which the start fixes beforehand, so it lands in that chat in
//! whichever window shows it. A chat that never attaches drops its draft
//! after [`KEEP`].

use crate::SheprdWindow;
use gpui::{App, Context, Global, Window};
use sheprd_chat_protocol::EndpointId;
use std::time::{Duration, Instant};

use super::ChatInput;

/// How long a draft waits for its chat: past a start's own deadline and its
/// agent's first answer.
pub(crate) const KEEP: Duration = Duration::from_secs(120);
/// Drafts waiting at once; the oldest goes first.
const MAX_PENDING: usize = 16;

struct Draft {
    endpoint: EndpointId,
    text: String,
    since: Instant,
}

/// The drafts waiting, app-wide since a chat may show in any window.
#[derive(Default)]
struct Pending(Vec<Draft>);

impl Global for Pending {}

/// Holds `text` for the chat that will advertise `endpoint`.
pub(crate) fn hold(endpoint: EndpointId, text: String, cx: &mut App) {
    let pending = &mut cx.default_global::<Pending>().0;
    pending.retain(|draft| draft.endpoint != endpoint);
    if pending.len() >= MAX_PENDING {
        pending.remove(0);
    }
    pending.push(Draft {
        endpoint,
        text,
        since: Instant::now(),
    });
}

/// Whether a draft still waits for `endpoint`.
#[cfg(test)]
pub(crate) fn waiting(endpoint: &EndpointId, cx: &App) -> bool {
    cx.try_global::<Pending>()
        .is_some_and(|pending| pending.0.iter().any(|draft| draft.endpoint == *endpoint))
}

impl SheprdWindow {
    /// Runs every tick: puts each waiting draft in its chat's message box
    /// once that chat in this window is attached with one, and drops those
    /// waiting past [`KEEP`] as of `now`.
    pub(crate) fn apply_pending_drafts(
        &mut self,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !cx
            .try_global::<Pending>()
            .is_some_and(|pending| !pending.0.is_empty())
        {
            return;
        }
        let drafts = std::mem::take(&mut cx.global_mut::<Pending>().0);
        let mut left = Vec::new();
        for draft in drafts {
            if now.saturating_duration_since(draft.since) >= KEEP {
                tracing::info!("A draft's chat never attached; dropped it");
                continue;
            }
            let composer = self
                .chats
                .panes()
                .find(|pane| pane.target.endpoint == draft.endpoint)
                .filter(|pane| pane.available() && pane.input() == ChatInput::Composer)
                .and_then(|pane| pane.composer.clone());
            let Some(composer) = composer else {
                left.push(draft);
                continue;
            };
            let existing = composer.read(cx).text().trim().to_owned();
            let text = if existing.is_empty() {
                draft.text
            } else {
                format!("{existing}\n\n{}", draft.text)
            };
            composer.update(cx, |input, cx| input.set_text_at(&text, text.len(), cx));
            let focus = composer.read(cx).focus.clone();
            window.focus(&focus, cx);
            cx.notify();
        }
        // Drafts another window held meanwhile stay too.
        cx.global_mut::<Pending>().0.extend(left);
    }
}

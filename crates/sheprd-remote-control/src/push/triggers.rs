//! When a chat change is worth a push, and what it says. Pure: the daemon
//! passes each change with the transcript it applies to, before applying it.

use super::{
    EventId, Message, Urgency,
    directives::{next_steps, without_directives, wizzes},
    plain::{plain, verdict},
};
use crate::control::shortcuts::TextShortcuts;
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{
    Change, EntryKind, NoticeLevel, Permission, Status, Transcript, TurnEnd, TurnSummary,
    next_step, shortcut_hint,
};

/// The most characters of chat text an excerpt shows.
pub(super) const EXCERPT_CHARS: usize = 120;

/// Which chat a change belongs to, as the phone names it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Chat<'a> {
    /// The agent's display name, such as `Claude`.
    pub agent: &'a str,
    pub pane: &'a str,
    pub title: &'a str,
    /// The workspace, such as `herdr-gpui`.
    pub workspace: &'a str,
}

/// How much of the conversation a push may carry. Push services relay only
/// ciphertext, but a notification shows on a locked screen.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Privacy {
    /// Only a meaningful workspace name and the status.
    Generic,
    /// Also a short excerpt: the question, the error, or the answer's end.
    #[default]
    Excerpt,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    // keep-sorted start
    Error,
    PrReady,
    Question,
    /// A commit or tag waits for this device's signature.
    Signature,
    /// An agent in a plain terminal waits for the user.
    TerminalAsking,
    /// An agent in a plain terminal finished what it was doing.
    TerminalDone,
    /// One the user sent from the phone to see notifications arrive.
    Test,
    TurnEnded,
    // keep-sorted end
}

impl Kind {
    /// Whether it asks the user something, so it may not wait.
    pub(crate) fn asks(self) -> bool {
        matches!(
            self,
            Self::Question | Self::Signature | Self::TerminalAsking
        )
    }

    /// Whether it is about a terminal tab rather than a chat.
    pub(crate) fn is_terminal(self) -> bool {
        matches!(self, Self::TerminalAsking | Self::TerminalDone)
    }
}

/// A push to send for one chat.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Notification {
    pub body: String,
    /// Closes the chat's notification instead of showing one: its last
    /// question was answered, from whichever client.
    pub clear: bool,
    /// This decision's id, the same in every copy of the push.
    pub event: EventId,
    pub kind: Kind,
    /// The messages the agent suggested the person send next (`::next`),
    /// main first, for the native app's actions: only a finished turn's own
    /// answer under excerpt privacy. The Web Push message leaves them out.
    pub next: Vec<String>,
    pub pane: String,
    /// The permission request a question is, for the native app's answer
    /// buttons; the Web Push message leaves it out.
    pub permission: Option<Permission>,
    /// The pull request a finished turn created or pushed to, for the
    /// native app's Open PR action; the Web Push message leaves it out.
    pub pr: Option<String>,
    /// Optional extra context for a signature or pull request.
    pub subtitle: String,
    /// One per chat, so a newer push replaces the older one.
    pub tag: String,
    pub title: String,
    /// Whether a terminal agent's conversation opens as a read-only chat on
    /// its pane, beside the terminal.
    pub transcript: bool,
    pub urgency: Urgency,
    /// The agent asked for the person's attention with `::wizz`: the
    /// alert interrupts as a question does, and the phone buzzes.
    pub wizz: bool,
}

impl Notification {
    pub(super) fn outcome(chat: &Chat<'_>, kind: Kind, headline: &str, status: &str) -> Self {
        let (title, body) = summary(chat.workspace, headline, status);
        Self {
            body,
            clear: false,
            event: EventId::new(),
            kind,
            next: Vec::new(),
            pane: chat.pane.to_owned(),
            permission: None,
            pr: None,
            subtitle: String::new(),
            tag: tag(chat.pane),
            title,
            transcript: false,
            urgency: if kind.asks() {
                Urgency::High
            } else {
                Urgency::Normal
            },
            wizz: false,
        }
    }

    fn clear(chat: &Chat<'_>) -> Self {
        Self::cleared(chat.pane)
    }

    /// Closes `pane`'s notification, and moves the badge with it.
    pub(crate) fn cleared(pane: &str) -> Self {
        Self {
            body: String::new(),
            clear: true,
            event: EventId::new(),
            kind: Kind::Question,
            next: Vec::new(),
            pane: pane.to_owned(),
            permission: None,
            pr: None,
            subtitle: String::new(),
            tag: tag(pane),
            title: String::new(),
            transcript: false,
            urgency: Urgency::High,
            wizz: false,
        }
    }

    /// With `pr`, the pull request its turn created or pushed to
    /// ([`super::TurnPull`]), when it is a finished turn's.
    pub(crate) fn with_pr(self, pr: Option<String>) -> Self {
        if self.kind != Kind::TurnEnded || self.clear {
            return self;
        }
        Self { pr, ..self }
    }

    /// With each suggestion that names a text shortcut (`::next
    /// shortcut:ID`) replaced by the text of the one in `shortcuts`, which
    /// a notification's button sends: dropped when this computer holds no
    /// such shortcut or its text is too long for a button.
    pub(crate) fn with_shortcuts(mut self, shortcuts: &TextShortcuts) -> Self {
        self.next = next_step::collect(self.next.iter().filter_map(|step| {
            if shortcut_hint::shortcut_id(step).is_some() {
                shortcuts
                    .named_by(step)
                    .map(|shortcut| shortcut.text.trim())
            } else {
                Some(step.as_str())
            }
        }));
        self
    }

    /// A commit or tag waits for this device's signature: request `id` on
    /// `computer`. It names no pane, so the request stands in for one.
    pub(crate) fn signature(id: &str, computer: &str, subject: Option<&str>, place: &str) -> Self {
        let pane = signature_pane(id);
        Self {
            body: subject.map(excerpt).unwrap_or_default(),
            clear: false,
            kind: Kind::Signature,
            subtitle: place.to_owned(),
            title: format!("{computer} needs a signature"),
            ..Self::cleared(&pane)
        }
    }

    /// Closes request `id`'s notification: it was answered or is gone.
    pub(crate) fn signature_cleared(id: &str) -> Self {
        Self {
            kind: Kind::Signature,
            ..Self::cleared(&signature_pane(id))
        }
    }

    /// Moves the badge alone: no pane has this notification to close.
    pub(crate) fn badge() -> Self {
        Self::cleared("")
    }

    /// The payload the service worker receives, with `badge` agents
    /// wanting the user.
    pub(crate) fn message(&self, badge: u32) -> Message {
        Message {
            badge,
            body: [self.subtitle.as_str(), self.body.as_str()]
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            clear: self.clear,
            kind: self.kind,
            tag: self.tag.clone(),
            title: self.title.clone(),
            url: format!(
                "/{}/{}",
                if self.kind.is_terminal() {
                    "term"
                } else {
                    "chat"
                },
                path_segment(&self.pane)
            ),
        }
    }
}

/// `text` percent-encoded as one URL path segment: only unreserved
/// characters stay as they are.
fn path_segment(text: &str) -> String {
    let mut segment = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            segment.push(char::from(byte));
        } else {
            segment.push_str(&format!("%{byte:02X}"));
        }
    }
    segment
}

fn signature_pane(id: &str) -> String {
    format!("sign:{id}")
}

/// The notification tag for the chat in `pane`.
pub(crate) fn tag(pane: &str) -> String {
    format!("chat-{pane}")
}

/// The push `change` calls for, given the transcript `before` it applies.
pub(crate) fn decide(
    chat: &Chat<'_>,
    before: &Transcript,
    change: &Change,
    privacy: Privacy,
) -> Option<Notification> {
    let shown = privacy == Privacy::Excerpt;
    match change {
        Change::PermissionAsked { permission } => {
            // Answered by itself at once; nobody needs to look.
            if before.auto_accept {
                return None;
            }
            let (question, status) = match &permission.question {
                Some(question) => (question.text.as_str(), "Needs an answer"),
                None => (permission.title.as_str(), "Needs approval"),
            };
            let mut alert = Notification::outcome(
                chat,
                Kind::Question,
                if shown { question } else { "" },
                status,
            );
            let mut permission = permission.clone();
            if !shown {
                permission.title.clear();
                permission.question = None;
            }
            alert.permission = Some(permission);
            Some(alert)
        }
        Change::PermissionResolved { id } => {
            let last = matches!(before.permissions.as_slice(), [only] if only.id == *id);
            last.then(|| Notification::clear(chat))
        }
        Change::Push { entry } => match &entry.kind {
            EntryKind::Turn(summary) => turn_ended(chat, before, summary, privacy),
            EntryKind::Notice {
                level: NoticeLevel::Error,
                text,
                ..
            } => {
                let headline = if shown { plain(text) } else { String::new() };
                Some(Notification::outcome(
                    chat,
                    Kind::Error,
                    &headline,
                    "Failed",
                ))
            }
            _ => None,
        },
        Change::Status { status } if *status != before.status => {
            let (state, message) = match status {
                Status::Failed { message, .. } => ("Failed", message),
                // An agent that quits while it waits on a question leaves it
                // unanswerable; any other exit is the user's doing.
                Status::Exited { message, .. } if before.is_blocked() => {
                    ("Stopped while asking", message)
                }
                _ => return None,
            };
            Some(Notification::outcome(
                chat,
                Kind::Error,
                if shown { message } else { "" },
                state,
            ))
        }
        _ => None,
    }
}

fn turn_ended(
    chat: &Chat<'_>,
    before: &Transcript,
    summary: &TurnSummary,
    privacy: Privacy,
) -> Option<Notification> {
    let status = match summary.end {
        TurnEnd::Cancelled => return None,
        TurnEnd::Done if before.inbox.is_some_and(|s| s.deferred()) => return None,
        TurnEnd::Done => "Done",
        TurnEnd::Failed => "Failed",
        TurnEnd::Refused => "Refused",
        TurnEnd::Limit => "Limit reached",
        TurnEnd::Other => "Stopped",
    };
    let shown = privacy == Privacy::Excerpt;
    let this_turn = this_turns_answer(before);
    let wizz = this_turn.is_some_and(wizzes);
    let next = this_turn
        .filter(|_| shown)
        .map(next_steps)
        .unwrap_or_default();
    let answer = this_turn
        .filter(|_| shown)
        .map(|text| verdict(&without_directives(text)))
        .unwrap_or_default();
    let headline = if shown && answer.is_empty() {
        chat.task_title()
    } else {
        &answer
    };
    let ended = Notification {
        next,
        ..Notification::outcome(chat, Kind::TurnEnded, headline, status)
    };
    // Whether it asked is no part of what was said: a generic push buzzes too.
    Some(if wizz {
        Notification {
            urgency: Urgency::High,
            wizz: true,
            ..ended
        }
    } else {
        ended
    })
}

/// The agent's last answer since the user last spoke, if the turn that
/// ends wrote one.
fn this_turns_answer(transcript: &Transcript) -> Option<&str> {
    transcript
        .entries
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry.kind, EntryKind::User { .. } | EntryKind::Turn(_)))
        .find_map(|entry| match &entry.kind {
            EntryKind::Agent { text } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
}

impl Chat<'_> {
    pub(super) fn task_title(&self) -> &str {
        let title = self.title.trim();
        if title.eq_ignore_ascii_case(self.agent)
            || sheprd_chat_protocol::naming::generated_workspace(title)
        {
            return "";
        }
        title
    }
}

/// Keep status visible even when the workspace is long. A private or
/// empty result falls back to the workspace and status alone.
pub(super) fn summary(workspace: &str, headline: &str, status: &str) -> (String, String) {
    let workspace = workspace.trim();
    let name = if sheprd_chat_protocol::naming::generated_workspace(workspace) {
        String::new()
    } else {
        sheprd_chat_protocol::naming::prompt_title(workspace, 32).unwrap_or_default()
    };
    let title = sentences(headline);
    if title.is_empty() || title == name || title.eq_ignore_ascii_case(status) {
        return if name.is_empty() {
            (status.to_owned(), String::new())
        } else {
            (name, status.to_owned())
        };
    }
    let body = if name.is_empty() {
        status.to_owned()
    } else {
        format!("{name} · {status}")
    };
    (title, body)
}

/// `text` on one line, at most [`EXCERPT_CHARS`] characters, ending in `…`
/// when cut. The phone cuts a Live Activity's question the same way
/// (`ActivityAnswer.excerpt`) to match an answer to it, so the two must not
/// drift apart.
pub(crate) fn excerpt(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    if line.chars().count() <= EXCERPT_CHARS {
        return line;
    }
    let mut cut: String = line.chars().take(EXCERPT_CHARS - 1).collect();
    cut.truncate(cut.trim_end().len());
    cut.push('\u{2026}');
    cut
}

/// `line`, longer than [`EXCERPT_CHARS`], cut to fit at a word's end where
/// one is near, ending in `…`.
fn word_cut(line: &str) -> String {
    let cut: String = line.chars().take(EXCERPT_CHARS - 1).collect();
    // The cut lands inside a word unless a space follows it.
    let whole = line[cut.len()..].starts_with(' ');
    let mut cut = match cut.rfind(' ') {
        Some(space) if !whole && space >= cut.len() / 2 => cut[..space].to_owned(),
        _ => cut,
    };
    cut.truncate(cut.trim_end().len());
    cut.push('\u{2026}');
    cut
}

/// What an agent wrote on one line, at most [`EXCERPT_CHARS`] characters,
/// ending with a whole sentence when the sentences that fit fill at least
/// half the space: a lock screen then reads complete thoughts. Otherwise
/// cut at a word's end, with `…`.
pub(crate) fn sentences(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= EXCERPT_CHARS {
        return line;
    }
    let room: String = line.chars().take(EXCERPT_CHARS).collect();
    let end = room
        .char_indices()
        .filter(|(at, ch)| {
            matches!(ch, '.' | '!' | '?') && line[at + ch.len_utf8()..].starts_with(' ')
        })
        .map(|(at, ch)| at + ch.len_utf8())
        .next_back();
    match end {
        Some(end) if room[..end].chars().count() >= EXCERPT_CHARS / 2 => room[..end].to_owned(),
        _ => word_cut(&line),
    }
}

//! Read terminal excerpts and run a fresh naming session on a worker.

use crate::naming::Error;
use crate::teleport::Host;
use sheprd_backend::TerminalId;
use sheprd_chat_protocol::{Agent, excerpt::MAX_INPUT_CHARS, naming};
use sheprd_client::one_shot;
use sheprd_core_client::CoreBackend;
use std::sync::atomic::{AtomicBool, Ordering};

/// Lines of a Herdr 1 pane's recent output read.
const TERMINAL_LINES: &str = "120";
/// The most of one source the agent reads, in characters, the end kept.
const MAX_SOURCE_CHARS: usize = 4_000;

/// How a terminal is reached.
#[derive(Clone)]
pub(super) enum Reach {
    /// A Herdr 1 pane, through the `herdr` CLI on its host.
    Herdr { host: Host, pane: String },
    /// A herdr-core terminal, through its host's core.
    Core {
        backend: CoreBackend,
        terminal: TerminalId,
    },
}

impl std::fmt::Debug for Reach {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Herdr { host, pane } => f
                .debug_struct("Herdr")
                .field("host", host)
                .field("pane", pane)
                .finish(),
            // The core's connection has nothing to show.
            Self::Core { terminal, .. } => {
                f.debug_struct("Core").field("terminal", terminal).finish()
            }
        }
    }
}

/// A terminal of the subject, and the agent running in it, if any.
#[derive(Clone, Debug)]
pub(super) struct Terminal {
    /// What the agent is called on a button and in messages.
    pub(super) agent: Option<String>,
    pub(super) reach: Reach,
}

/// What the agent reads: each chat's agent and excerpt, and the terminals.
#[derive(Debug, Default)]
pub(super) struct Reading {
    pub(super) chats: Vec<(String, String)>,
    pub(super) terminals: Vec<Terminal>,
}

/// Blocking: `terminal`'s recent text.
fn read(terminal: &Terminal, cancelled: &AtomicBool) -> Result<String, Error> {
    match &terminal.reach {
        Reach::Herdr { host, pane } => {
            let line = Host::herdr_line(&[
                "pane",
                "read",
                pane,
                "--source",
                "recent",
                "--lines",
                TERMINAL_LINES,
                "--format",
                "text",
            ]);
            let bytes = host.capture(&line, cancelled).map_err(Error::Script)?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        }
        Reach::Core {
            backend, terminal, ..
        } => backend
            .core()
            .read(terminal.as_str())
            .map(|read| read.text)
            .map_err(Error::Core),
    }
}

/// Blocking: `agent`'s answer to `prompt`, naming `agent` in its failures.
fn answer(agent: Agent, prompt: &str, cancelled: &AtomicBool) -> Result<String, Error> {
    one_shot::ask_agent(agent, prompt, cancelled)
        .map_err(|failure| unanswered(agent, failure.error))
}

/// `error` as told for `agent`: [`one_shot::Error`] speaks of Claude.
pub(super) fn unanswered(agent: Agent, error: one_shot::Error) -> Error {
    let name = || agent.display_name().to_owned();
    match error {
        error if agent == Agent::Claude => Error::Claude(error),
        one_shot::Error::Cancelled => Error::Gone,
        one_shot::Error::TimedOut => Error::TimedOut { agent: name() },
        _ => Error::NoName { agent: name() },
    }
}

/// Blocking: `agent`'s name for what `reading` holds. A terminal that cannot
/// be read is left out; when nothing at all could be, its failure is told.
pub(super) fn ask(agent: Agent, reading: Reading, cancelled: &AtomicBool) -> Result<String, Error> {
    let input = reading_input(reading, cancelled)?;
    let prompt = format!("{}\n\n{input}", naming::TITLE_PROMPT);
    let answer = answer(agent, &prompt, cancelled)?;
    naming::title_from(&answer).ok_or_else(|| unanswered(agent, one_shot::Error::Empty))
}

/// Blocking: `agent`'s name for a space, using the customizable
/// `~/.config/sheprd/chat-prompts/space-name.md` prompt (or the built-in
/// [`naming::SPACE_PROMPT`]) with `{{ context }}` filled from `reading`.
pub(super) fn ask_for_space(
    agent: Agent,
    reading: Reading,
    cancelled: &AtomicBool,
) -> Result<String, Error> {
    match ask_for_space_name(agent, reading, cancelled)? {
        naming::SpaceName::Name(name) => Ok(name),
        naming::SpaceName::NotEnoughContext | naming::SpaceName::Empty => {
            Err(unanswered(agent, one_shot::Error::Empty))
        }
    }
}

/// Blocking: [`ask_for_space`] preserving [`naming::SpaceName::NotEnoughContext`]
/// when the background agent replies `NONE` so automatic naming can wait for
/// another round trip.
pub(super) fn ask_for_space_name(
    agent: Agent,
    reading: Reading,
    cancelled: &AtomicBool,
) -> Result<naming::SpaceName, Error> {
    let context = reading_input(reading, cancelled)?;
    let template = crate::naming::prompt::load();
    let prompt = naming::render_space_prompt(&template, &context);
    let answer = answer(agent, &prompt, cancelled)?;
    Ok(naming::space_title_from(&answer))
}

/// Blocking: the bounded session context built from `reading`'s chats and
/// terminals.
fn reading_input(reading: Reading, cancelled: &AtomicBool) -> Result<String, Error> {
    let mut parts = Vec::new();
    for (agent, excerpt) in reading.chats {
        if !excerpt.is_empty() {
            parts.push(format!("Chat with {agent}:\n{}", tail(&excerpt)));
        }
    }
    let mut failure = None;
    for terminal in &reading.terminals {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Gone);
        }
        match read(terminal, cancelled) {
            Ok(text) if !text.trim().is_empty() => {
                let heading = terminal.agent.as_deref().map_or_else(
                    || "Terminal".to_owned(),
                    |agent| format!("Terminal running {agent}"),
                );
                parts.push(format!("{heading}:\n{}", tail(text.trim())));
            }
            Ok(_) => {}
            Err(error) => failure = failure.or(Some(error)),
        }
    }
    let input = bounded(parts);
    if input.is_empty() {
        return Err(failure.unwrap_or(Error::Empty));
    }
    if cancelled.load(Ordering::Acquire) {
        return Err(Error::Gone);
    }
    Ok(input)
}

/// The end of `text`, at most [`MAX_SOURCE_CHARS`].
pub(super) fn tail(text: &str) -> &str {
    let count = text.chars().count();
    match text
        .char_indices()
        .nth(count.saturating_sub(MAX_SOURCE_CHARS))
    {
        Some((start, _)) if count > MAX_SOURCE_CHARS => &text[start..],
        _ => text,
    }
}

/// `parts` joined, as many as fit in [`MAX_INPUT_CHARS`], first kept.
pub(super) fn bounded(parts: Vec<String>) -> String {
    let mut input = String::new();
    let mut left = MAX_INPUT_CHARS;
    for part in parts {
        let size = part.chars().count() + 2;
        if size > left {
            break;
        }
        left -= size;
        if !input.is_empty() {
            input.push_str("\n\n");
        }
        input.push_str(&part);
    }
    input
}

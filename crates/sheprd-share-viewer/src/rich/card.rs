//! An interaction block (`:::progress Title` … `:::`) as the guest page draws
//! it: the fields a card shows, read as the desktop chat reads them
//! (`crates/sheprd-gpui/src/agent_interactions/parse.rs`), with the same
//! bounds.
//!
//! A guest only watches, so a card shows what the agent asked for, never a
//! sign-in link, a code, or where a secret goes: OAuth, one-time code, and
//! secret blocks keep their title and prose and drop their settings.

use serde::Serialize;
use sheprd_chat_protocol::directive::Interaction;

/// The most choices a question offers, steps a checklist holds, and
/// characters its prose keeps, as the desktop draws them.
const MAX_CHOICES: usize = 8;
const MAX_STEPS: usize = 32;
const MAX_TITLE: usize = 200;
const MAX_BODY: usize = 4 * 1024;

/// One interaction block.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Card {
    pub kind: &'static str,
    pub title: String,
    /// Its prose, or a diff's lines.
    pub body: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    /// A progress card's current step, or a spotlight's step label.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub step: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
    /// What a drop accepts, the file a diff changes, or what a spotlight
    /// points at.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// A checklist step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    pub label: String,
    /// The person does it, rather than the agent.
    pub human: bool,
    pub done: bool,
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn yes(value: &str) -> bool {
    matches!(value, "true" | "1" | "yes")
}

fn header(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
        .then(|| (key, value.trim()))
}

fn step(line: &str) -> Option<Step> {
    let rest = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))?;
    let (done, rest) = match rest
        .strip_prefix("[x] ")
        .or_else(|| rest.strip_prefix("[X] "))
    {
        Some(after) => (true, after),
        None => (false, rest.strip_prefix("[ ] ")?),
    };
    let (human, label) = if let Some(after) = rest
        .strip_prefix("you:")
        .or_else(|| rest.strip_prefix("human:"))
    {
        (true, after.trim())
    } else if let Some(after) = rest.strip_prefix("agent:") {
        (false, after.trim())
    } else {
        (true, rest.trim())
    };
    (!label.is_empty()).then(|| Step {
        label: clip(label, 180),
        human,
        done,
    })
}

fn default_title(kind: Interaction) -> &'static str {
    match kind {
        Interaction::Modal => "Agent needs your attention",
        Interaction::Urgent => "Action required",
        Interaction::Countdown => "Confirm scheduled action",
        Interaction::Otp => "Enter 2FA code",
        Interaction::Oauth => "Complete sign-in",
        Interaction::Secret => "Provide secret securely",
        Interaction::Progress => "Working…",
        Interaction::Runbook => "Shared checklist",
        Interaction::Drop => "Drop a file for the agent",
        Interaction::Diff => "Approve change?",
        Interaction::Spotlight => "Agent highlight",
    }
}

/// Reads the block `kind` opened with `title`, whose lines are `inner`.
pub fn read(kind: Interaction, title: &str, inner: &str) -> Card {
    let mut card = Card {
        kind: kind.name(),
        title: match title.trim() {
            "" => default_title(kind).to_owned(),
            title => clip(title, MAX_TITLE),
        },
        seconds: (kind == Interaction::Countdown).then_some(15),
        ..Card::default()
    };
    let mut body = Vec::new();
    let mut headers = true;
    for raw in inner.lines() {
        let line = raw.trim();
        if kind == Interaction::Runbook
            && let Some(parsed) = step(line)
        {
            if card.steps.len() < MAX_STEPS {
                card.steps.push(parsed);
            }
            headers = false;
            continue;
        }
        if headers && let Some((key, value)) = header(line) {
            let known = match (kind, key) {
                (Interaction::Modal | Interaction::Urgent, "choices") => {
                    card.choices = value
                        .split('|')
                        .map(str::trim)
                        .filter(|choice| !choice.is_empty())
                        .take(MAX_CHOICES)
                        .map(|choice| clip(choice, 80))
                        .collect();
                    true
                }
                (Interaction::Countdown, "seconds") => {
                    if let Ok(seconds) = value.parse::<u32>() {
                        card.seconds = Some(seconds.clamp(1, 300));
                    }
                    true
                }
                (Interaction::Progress, "percent") => {
                    if let Ok(percent) = value.trim_end_matches('%').parse::<u8>() {
                        card.percent = Some(percent.min(100));
                    }
                    true
                }
                (Interaction::Progress, "step") => {
                    card.step = clip(value, 160);
                    true
                }
                (Interaction::Spotlight, "step") => {
                    card.step = clip(value, 32);
                    true
                }
                (Interaction::Progress, "done") => {
                    card.done = yes(value);
                    true
                }
                (Interaction::Drop, "accept") => {
                    card.detail = clip(value, 120);
                    true
                }
                (Interaction::Diff, "file") => {
                    card.detail = clip(value, 256);
                    true
                }
                (Interaction::Spotlight, "target") => {
                    card.detail = clip(value, 160);
                    true
                }
                // Settings every block takes, and those a guest never sees.
                (
                    _,
                    "scope" | "spaces" | "cue" | "auto_clear" | "preset" | "reply" | "quick_reply"
                    | "url" | "code" | "key" | "dest" | "save_keychain" | "choices" | "seconds"
                    | "percent" | "step" | "done" | "accept" | "file" | "target",
                ) => true,
                _ => false,
            };
            if known {
                continue;
            }
        }
        if !line.is_empty() {
            headers = false;
        }
        body.push(raw);
    }
    card.body = clip(body.join("\n").trim(), MAX_BODY);
    card
}

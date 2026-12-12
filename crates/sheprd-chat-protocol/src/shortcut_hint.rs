//! The person's text shortcuts as the agent hears of them, so it can
//! suggest one as the next message (`docs/rich-chat.md`, Suggested next
//! message):
//!
//! ```text
//! Tests pass and the branch is pushed.
//! ::next shortcut:3F2A…
//! ```
//!
//! A client that shows such a suggestion as the shortcut's own chip sends
//! the few shortcuts the person uses most with each prompt
//! ([`crate::Origin::shortcuts`]): their ids and titles, never their text.
//! The chip shows the shortcut's title and sends its whole text, which the
//! client looks up in its own copy of the list, and counts as a use. A
//! suggestion naming a shortcut the client does not hold is left out.

use serde::{Deserialize, Serialize};

/// How a `::next` suggestion names a shortcut, ahead of its id.
pub const SHORTCUT_PREFIX: &str = "shortcut:";
/// The most shortcuts a prompt names; later ones are dropped.
pub const MAX_SHORTCUT_HINTS: usize = 10;
/// The longest id a hint keeps, in characters: the phones' are UUIDs.
pub const MAX_HINT_ID_CHARS: usize = 64;
/// The longest title a hint keeps, in characters; a longer one is cut.
pub const MAX_HINT_TITLE_CHARS: usize = 60;

/// One shortcut as the agent hears of it.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ShortcutHint {
    /// The shortcut's id, which a suggestion names.
    pub id: String,
    /// What the chip shows: its title, or the start of its text.
    pub title: String,
}

impl ShortcutHint {
    /// The hint for shortcut `id` titled `title`, when the id is one a
    /// suggestion can name: 1 to [`MAX_HINT_ID_CHARS`] letters, digits,
    /// `-`, `_`, or `.`. The title is one line of at most
    /// [`MAX_HINT_TITLE_CHARS`] characters, the id when blank.
    pub fn new(id: &str, title: &str) -> Option<Self> {
        if !valid_id(id) {
            return None;
        }
        let words = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let words: String = words
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_HINT_TITLE_CHARS)
            .collect();
        Some(Self {
            id: id.to_owned(),
            title: if words.is_empty() {
                id.to_owned()
            } else {
                words
            },
        })
    }
}

/// `hints` as a prompt may carry them: each one [`ShortcutHint::new`]
/// keeps, repeated ids dropped, the first [`MAX_SHORTCUT_HINTS`] kept.
pub fn bounded(hints: impl IntoIterator<Item = ShortcutHint>) -> Vec<ShortcutHint> {
    let mut kept: Vec<ShortcutHint> = Vec::new();
    for hint in hints {
        if kept.len() == MAX_SHORTCUT_HINTS {
            break;
        }
        if let Some(hint) = ShortcutHint::new(&hint.id, &hint.title)
            && !kept.iter().any(|seen| seen.id == hint.id)
        {
            kept.push(hint);
        }
    }
    kept
}

/// The shortcut id `step`, a `::next` suggestion, names: `shortcut:ID`
/// with a valid id and nothing else. `None` for a suggestion in words.
pub fn shortcut_id(step: &str) -> Option<&str> {
    step.strip_prefix(SHORTCUT_PREFIX)
        .map(str::trim)
        .filter(|id| valid_id(id))
}

fn valid_id(id: &str) -> bool {
    (1..=MAX_HINT_ID_CHARS).contains(&id.chars().count())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

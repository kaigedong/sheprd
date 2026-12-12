//! The composer's text shortcuts: prompts a person sends often, such as
//! asking the agent to carry on. Each computer's own daemon keeps them
//! (`edited`), so the phone, the iPad, and Sheprd on the desktop share
//! one list, and an edit on any of them reaches the rest.

use super::edited::Edited;
use serde::{Deserialize, Serialize};

/// The most shortcuts one computer keeps.
pub const MAX_SHORTCUTS: usize = 64;
/// The longest title, in characters.
pub const MAX_TITLE_CHARS: usize = 60;
/// The longest text, in characters.
pub const MAX_TEXT_CHARS: usize = 4_000;
/// The longest id, in characters: the phone's are UUIDs.
pub const MAX_ID_CHARS: usize = 64;

/// The most bytes a whole list takes as JSON, with room to spare: every
/// bound at once, in four-byte characters. Requests that carry shortcuts
/// allow this much.
pub const MAX_WIRE_BYTES: usize = 2 * 1024 * 1024;

/// The id of the phones' "Issue worktree prompt": the template, with
/// `{number}`, `{repository}`, and `{url}` placeholders, a phone fills in
/// when it makes a worktree from a GitHub issue. It syncs and is kept like
/// any shortcut, but is no prompt to pick: menus, lists, and counts leave
/// it out, and every edit keeps it.
pub const ISSUE_PROMPT_ID: &str = "sheprd-issue-prompt";

/// How text shortcuts are ordered below any pinned shortcuts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutSort {
    /// Most used first; recent use breaks ties.
    #[default]
    MostUsed,
    /// Kept in the person's own order.
    Manual,
}

impl ShortcutSort {
    fn is_default(&self) -> bool {
        *self == Self::MostUsed
    }
}

/// One shortcut: what the menu shows, and what the chat gets.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TextShortcut {
    /// Stable across edits, so a rename keeps the shortcut's place.
    pub id: String,
    /// Blank shows the start of the text instead.
    #[serde(default)]
    pub title: String,
    pub text: String,
    /// How many times the shortcut has been used; higher counts list first
    /// under [`ShortcutSort::MostUsed`].
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uses: u64,
    /// Pinned shortcuts always stay at the top, whatever the sort order.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

fn is_zero(uses: &u64) -> bool {
    *uses == 0
}

/// A computer's shortcuts, with pinned shortcuts at the top and the rest
/// ordered by [`ShortcutSort`], and when they were last edited.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TextShortcuts {
    pub shortcuts: Vec<TextShortcut>,
    /// Milliseconds since the Unix epoch; 0 for shortcuts never edited.
    pub updated_ms: u64,
    /// How shortcuts are ordered within pinned and unpinned groups.
    #[serde(default, skip_serializing_if = "ShortcutSort::is_default")]
    pub sort: ShortcutSort,
}

impl TextShortcuts {
    /// `shortcuts` within bounds under [`ShortcutSort::MostUsed`]: a one-line
    /// title, text cut to [`MAX_TEXT_CHARS`], and none without text, without a
    /// plain id, or repeating an id, at most [`MAX_SHORTCUTS`] of them, with
    /// pinned shortcuts first and the most used first within each group.
    pub fn new(shortcuts: impl IntoIterator<Item = TextShortcut>, updated_ms: u64) -> Self {
        Self::with_sort(shortcuts, ShortcutSort::MostUsed, updated_ms)
    }

    /// Like [`Self::new`], ordered according to `sort` while keeping pinned
    /// shortcuts at the top.
    pub fn with_sort(
        shortcuts: impl IntoIterator<Item = TextShortcut>,
        sort: ShortcutSort,
        updated_ms: u64,
    ) -> Self {
        let mut kept: Vec<TextShortcut> = Vec::new();
        for shortcut in shortcuts {
            if kept.len() == MAX_SHORTCUTS {
                break;
            }
            let Some(shortcut) = tidied(shortcut) else {
                continue;
            };
            if !kept.iter().any(|other| other.id == shortcut.id) {
                kept.push(shortcut);
            }
        }
        sort_in_place(&mut kept, sort);
        Self {
            shortcuts: kept,
            updated_ms,
            sort,
        }
    }

    /// Whether `self` and `other` hold the same shortcuts and sort mode,
    /// ignoring `updated_ms`.
    pub fn same_content(&self, other: &Self) -> bool {
        self.sort == other.sort && self.shortcuts == other.shortcuts
    }

    /// The shortcuts a person picks from and edits: all but the reserved
    /// ones ([`TextShortcut::is_reserved`]).
    pub fn visible(&self) -> impl Iterator<Item = &TextShortcut> {
        self.shortcuts
            .iter()
            .filter(|shortcut| !shortcut.is_reserved())
    }

    /// What a prompt tells the agent of these shortcuts, so it can suggest
    /// one as the next message (`sheprd_chat_protocol::shortcut_hint`):
    /// the visible ones, pinned first and then most used, ties in list
    /// order, as many as a prompt carries.
    pub fn hints(&self) -> Vec<sheprd_chat_protocol::ShortcutHint> {
        let mut visible: Vec<&TextShortcut> = self.visible().collect();
        visible.sort_by_key(|shortcut| (!shortcut.pinned, std::cmp::Reverse(shortcut.uses)));
        sheprd_chat_protocol::shortcut_hint::bounded(visible.into_iter().filter_map(|shortcut| {
            sheprd_chat_protocol::ShortcutHint::new(&shortcut.id, &shortcut.label())
        }))
    }

    /// The visible shortcut whose id `step`, a `::next` suggestion, names
    /// (`::next shortcut:ID`); `None` for a suggestion in words or a
    /// shortcut this list does not hold.
    pub fn named_by(&self, step: &str) -> Option<&TextShortcut> {
        let id = sheprd_chat_protocol::shortcut_hint::shortcut_id(step)?;
        self.visible().find(|shortcut| shortcut.id == id)
    }

    /// Whether this list carries any metadata (`uses`, `pinned`, or non-default
    /// `sort`) that an older daemon would drop when round-tripping JSON.
    pub fn has_metadata(&self) -> bool {
        self.sort != ShortcutSort::MostUsed
            || self
                .shortcuts
                .iter()
                .any(|shortcut| shortcut.uses > 0 || shortcut.pinned)
    }
}

fn sort_in_place(shortcuts: &mut [TextShortcut], sort: ShortcutSort) {
    match sort {
        ShortcutSort::MostUsed => {
            shortcuts.sort_by_key(|shortcut| (!shortcut.pinned, std::cmp::Reverse(shortcut.uses)));
        }
        ShortcutSort::Manual => {
            shortcuts.sort_by_key(|shortcut| !shortcut.pinned);
        }
    }
}

/// `shortcuts` after recording one use of the shortcut whose id is `id`:
/// its use count rises by one. Under [`ShortcutSort::MostUsed`], it moves
/// ahead of shortcuts in the same pin group used no more often (recent use
/// breaks ties); under [`ShortcutSort::Manual`], order is preserved.
/// Returns `None` when no shortcut has `id`, or when it is reserved, as a
/// reserved shortcut is never picked.
pub fn record_use(
    shortcuts: &[TextShortcut],
    sort: ShortcutSort,
    id: &str,
) -> Option<Vec<TextShortcut>> {
    let index = shortcuts
        .iter()
        .position(|own| own.id == id && !own.is_reserved())?;
    let mut next = shortcuts.to_vec();
    match sort {
        ShortcutSort::Manual => {
            next[index].uses = next[index].uses.saturating_add(1);
            sort_in_place(&mut next, sort);
        }
        ShortcutSort::MostUsed => {
            let mut used = next.remove(index);
            used.uses = used.uses.saturating_add(1);
            let place = next
                .iter()
                .position(|own| own.pinned == used.pinned && own.uses <= used.uses)
                .unwrap_or_else(|| {
                    if used.pinned {
                        next.iter()
                            .position(|own| !own.pinned)
                            .unwrap_or(next.len())
                    } else {
                        next.len()
                    }
                });
            next.insert(place, used);
            sort_in_place(&mut next, sort);
        }
    }
    Some(next)
}

/// `shortcuts` with the pinned state of `id` flipped, placed at the top
/// (pinned) or below pinned shortcuts (unpinned) according to `sort`.
/// Returns `None` when no shortcut has `id`.
pub fn toggle_pin(
    shortcuts: &[TextShortcut],
    sort: ShortcutSort,
    id: &str,
) -> Option<Vec<TextShortcut>> {
    let index = shortcuts.iter().position(|own| own.id == id)?;
    let mut next = shortcuts.to_vec();
    let mut item = next.remove(index);
    item.pinned = !item.pinned;
    // Boundary between pinned and unpinned: pinning joins the end of pinned,
    // unpinning joins the top of unpinned (before sort ranks under MostUsed).
    let boundary = next
        .iter()
        .position(|own| !own.pinned)
        .unwrap_or(next.len());
    next.insert(boundary, item);
    sort_in_place(&mut next, sort);
    Some(next)
}

/// `shortcuts` with `id` moved one place earlier (`up`) or later within its
/// own pinned/unpinned group; unchanged at either end of the group. Reserved
/// shortcuts are not shown, so `id` trades places with the nearest shortcut
/// that is, and reserved ones neither move nor are moved.
pub fn move_shortcut(shortcuts: &[TextShortcut], id: &str, up: bool) -> Vec<TextShortcut> {
    let mut next = shortcuts.to_vec();
    let Some(index) = next
        .iter()
        .position(|own| own.id == id && !own.is_reserved())
    else {
        return next;
    };
    let shown = |other: &usize| !next[*other].is_reserved();
    let other = if up {
        (0..index).rev().find(shown)
    } else {
        (index + 1..next.len()).find(shown)
    };
    if let Some(other) = other
        && next[other].pinned == next[index].pinned
    {
        next.swap(index, other);
    }
    next
}

/// Whether `remote` holds the same shortcuts and sort as `local`, or the same
/// entries in the same order with `uses`, `pinned`, and `sort` stripped by an
/// older daemon that does not keep them yet. Callers should only treat
/// stripped entries as equal once the peer has been proven to drop metadata.
pub fn same_or_stripped(remote: &TextShortcuts, local: &TextShortcuts) -> bool {
    if remote.same_content(local) {
        return true;
    }
    !remote.has_metadata()
        && remote.shortcuts.len() == local.shortcuts.len()
        && remote
            .shortcuts
            .iter()
            .zip(&local.shortcuts)
            .all(|(a, b)| a.id == b.id && a.title == b.title && a.text == b.text)
}

impl Edited for TextShortcuts {
    fn updated_ms(&self) -> u64 {
        self.updated_ms
    }

    fn bounded(self, updated_ms: u64) -> Self {
        Self::with_sort(self.shortcuts, self.sort, updated_ms)
    }
}

impl TextShortcut {
    /// Whether this shortcut is kept for the app's own use, such as
    /// [`ISSUE_PROMPT_ID`]: synced and kept, never listed or picked.
    pub fn is_reserved(&self) -> bool {
        self.id == ISSUE_PROMPT_ID
    }

    /// The title, or the start of the text when the title is blank, as the
    /// phone shows it.
    pub fn label(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        let line = self
            .text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default();
        let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if words.chars().count() > MAX_TITLE_CHARS {
            let cut: String = words.chars().take(MAX_TITLE_CHARS - 1).collect();
            format!("{}…", cut.trim_end())
        } else {
            words
        }
    }
}

fn tidied(shortcut: TextShortcut) -> Option<TextShortcut> {
    let id_ok = !shortcut.id.is_empty()
        && shortcut.id.chars().count() <= MAX_ID_CHARS
        && shortcut
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !id_ok {
        return None;
    }
    // Newlines and tabs belong in a prompt; other control characters do not.
    let text: String = shortcut
        .text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(MAX_TEXT_CHARS)
        .collect();
    if text.trim().is_empty() {
        return None;
    }
    let title: String = shortcut
        .title
        .split_whitespace()
        .filter(|word| !word.chars().any(char::is_control))
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect();
    Some(TextShortcut {
        id: shortcut.id,
        title: title.trim_end().to_owned(),
        text,
        uses: shortcut.uses,
        pinned: shortcut.pinned,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

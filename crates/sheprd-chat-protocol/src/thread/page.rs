//! Bounded backward pagination over a thread's on-disk transcript file.
//!
//! Each page stays well inside [`crate::MAX_FRAME_SIZE`] while guaranteeing
//! forward progress: even a single large entry (up to [`super::file::MAX_LINE`])
//! is returned on its own page so pagination never stalls.

use std::collections::BTreeSet;

use super::file::Contents;
use crate::{Entry, EntryId, EntryKind, ToolContent};

/// The most entries one history page returns.
pub const MAX_HISTORY_PAGE_ENTRIES: usize = 200;
/// The most entry text one history page carries, keeping interactive pages
/// snappy to transfer and lay out within a frame budget.
pub const MAX_HISTORY_PAGE_BYTES: usize = 1024 * 1024;
/// The most image data one history page carries, apart from its text.
pub const MAX_HISTORY_PAGE_MEDIA: usize = 8 * 1024 * 1024;

/// One page of older entries read from a thread's transcript file.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize)]
pub struct HistoryPage {
    /// Entries strictly older than the requested boundary, in ascending id order.
    pub entries: Vec<Entry>,
    /// Whether entries older than those returned remain on disk.
    pub has_more: bool,
    /// Whether entries before the requested boundary were trimmed from the file
    /// itself (only reported once no older entries remain on disk).
    pub trimmed: bool,
}

impl Contents {
    /// Returns up to `limit` entries strictly older than `before`, skipping any
    /// id in `exclude`, bounded by [`MAX_HISTORY_PAGE_ENTRIES`],
    /// [`MAX_HISTORY_PAGE_BYTES`], and [`MAX_HISTORY_PAGE_MEDIA`].
    ///
    /// A `limit` of `0` uses [`MAX_HISTORY_PAGE_ENTRIES`].
    pub fn page_before(
        &self,
        before: EntryId,
        limit: usize,
        exclude: &BTreeSet<EntryId>,
    ) -> HistoryPage {
        let cap = if limit == 0 {
            MAX_HISTORY_PAGE_ENTRIES
        } else {
            limit.min(MAX_HISTORY_PAGE_ENTRIES)
        };
        let end = self.entries.partition_point(|entry| entry.id < before);
        let mut taken = Vec::new();
        let mut text = 0usize;
        let mut media = 0usize;
        let mut has_more = false;

        for entry in self.entries[..end].iter().rev() {
            if exclude.contains(&entry.id) {
                continue;
            }
            let entry_text = entry_text_bytes(entry);
            let entry_media = entry_media_bytes(entry);
            if !taken.is_empty()
                && (taken.len() >= cap
                    || text.saturating_add(entry_text) > MAX_HISTORY_PAGE_BYTES
                    || media.saturating_add(entry_media) > MAX_HISTORY_PAGE_MEDIA)
            {
                has_more = true;
                break;
            }
            text = text.saturating_add(entry_text);
            media = media.saturating_add(entry_media);
            taken.push(entry.clone());
        }

        taken.reverse();
        let trimmed = !has_more && self.trimmed.iter().any(|range| range.from < before);
        HistoryPage {
            entries: taken,
            has_more,
            trimmed,
        }
    }
}

/// Roughly how many text bytes an entry adds to a wire frame.
pub(super) fn entry_text_bytes(entry: &Entry) -> usize {
    match &entry.kind {
        EntryKind::Notice {
            answers,
            details,
            text,
            ..
        } => {
            text.len()
                + details.as_ref().map_or(0, String::len)
                + answers
                    .iter()
                    .map(|answer| answer.question.len() + answer.answer.len())
                    .sum::<usize>()
        }
        EntryKind::Tool(tool) => {
            tool.title.len()
                + tool.locations.iter().map(String::len).sum::<usize>()
                + tool
                    .content
                    .iter()
                    .map(|content| match content {
                        ToolContent::Text { text } => text.len(),
                        ToolContent::Diff { new, old, path } => {
                            new.len() + old.as_ref().map_or(0, String::len) + path.len()
                        }
                        ToolContent::Terminal { id } => id.len(),
                        ToolContent::Image { .. } => 0,
                    })
                    .sum::<usize>()
        }
        EntryKind::Turn(summary) => 32 + summary.patch.as_ref().map_or(0, String::len),
        EntryKind::User { text, note, .. } => text.len() + note.as_ref().map_or(0, String::len),
        kind => kind.text().map_or(0, str::len),
    }
}

/// The image payload bytes an entry adds to a wire frame.
pub(super) fn entry_media_bytes(entry: &Entry) -> usize {
    match &entry.kind {
        EntryKind::Image { image, .. } => image.data.len(),
        EntryKind::Tool(tool) => tool
            .content
            .iter()
            .map(|content| match content {
                ToolContent::Image { image } => image.data.len(),
                _ => 0,
            })
            .sum(),
        _ => 0,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

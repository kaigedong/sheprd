//! A browser completion is a standalone agent line with one quoted title.

use std::cell::LazyCell;

/// A code span can start and end on different lines. Ask Markdown for the
/// original source ranges once, and only for messages with a candidate.
pub(super) fn title_parser(text: &str) -> impl Fn(&str) -> Option<String> + '_ {
    let protected = LazyCell::new(|| crate::chat::rich::protected_ranges(text));
    move |line| {
        let quoted = line
            .trim_end()
            .strip_prefix("::browser-complete{title=")?
            .strip_suffix('}')?;
        let start = text.substr_range(line)?.start;
        let index = protected.partition_point(|range| range.end <= start);
        if protected
            .get(index)
            .is_some_and(|range| range.contains(&start))
        {
            return None;
        }
        let title: String = serde_json::from_str(quoted).ok()?;
        let title = crate::notifications::safe_text(title.trim(), super::TOOL_HEADER);
        (!title.trim().is_empty()).then_some(title)
    }
}

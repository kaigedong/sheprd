//! Whether a draft reads as light work a cheaper model handles, or deep
//! work a stronger one does better. Plain rules on the words and the size of
//! the draft: a suggestion the person takes or leaves, never a switch.

use serde::{Deserialize, Serialize};

/// What a draft seems to ask for.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    Light,
    Deep,
}

/// Drafts shorter than this, without deep words, are light.
const SHORT: usize = 80;
/// Drafts up to this long with a light verb are light.
const BRIEF: usize = 200;
/// Drafts longer than this are deep work.
const LONG: usize = 1_500;

/// Work a smaller model does as well: mechanical edits and lookups.
const LIGHT: &[&str] = &[
    "rename",
    "typo",
    "spelling",
    "format",
    "reformat",
    "commit",
    "push",
    "rebase",
    "bump",
    "lint",
    "list ",
    "show me",
    "what is",
    "what's",
    "where is",
    "translate",
    "summarize",
    "summarise",
    "fix the import",
    "add a comment",
    "update the changelog",
    "run the tests",
];
/// Work that rewards a stronger model: reasoning across code.
const DEEP: &[&str] = &[
    "architect",
    "design",
    "investigate",
    "root cause",
    "why does",
    "why is",
    "refactor",
    "race condition",
    "deadlock",
    "concurren",
    "security",
    "audit",
    "performance",
    "optimi",
    "migrate",
    "plan ",
    "strategy",
    "trade-off",
    "tradeoff",
    "debug",
    "memory leak",
];

/// What `draft` seems to ask for, or `None` when it says too little.
pub fn need(draft: &str) -> Option<Need> {
    let text = draft.trim();
    if text.is_empty() || text.starts_with('/') {
        return None;
    }
    let lower = text.to_lowercase();
    let deep = DEEP.iter().any(|word| lower.contains(word));
    let light = LIGHT.iter().any(|word| lower.contains(word));
    let code = text.contains("```");
    let chars = text.chars().count();
    if chars > LONG || (deep && !light) {
        return Some(Need::Deep);
    }
    if !deep && !code && (chars < SHORT || (light && chars <= BRIEF)) && !text.contains('\n') {
        return Some(Need::Light);
    }
    None
}

//! Token usage: what each model reply of a session consumed, by token type,
//! kept one row per reply so a rescan or a replicated copy adds it once.
//! [`price`] estimates what it would cost at API prices, [`summary`]
//! folds a range of it into what the Usage screens show, and `card` draws
//! that as an image to post, with [`share`]'s words.

#[cfg(feature = "card")]
pub mod card;
pub mod price;
pub mod share;
pub mod summary;

use serde::{Deserialize, Serialize};

/// The longest model name kept, in bytes.
pub(crate) const MAX_MODEL: usize = 128;

/// How fast the provider served a reply. Fast mode costs a premium.
#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    #[default]
    Standard,
    Fast,
}

impl Speed {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Fast => "fast",
        }
    }

    pub fn parse(name: &str) -> Self {
        match name {
            "fast" => Self::Fast,
            _ => Self::Standard,
        }
    }
}

/// Tokens of one reply, or a sum of them, by how they are billed. `input`
/// is only input read neither from nor into the cache; `reasoning` is part
/// of `output`, not added to it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tokens {
    pub input: i64,
    pub cache_write_5m: i64,
    pub cache_write_1h: i64,
    pub cache_read: i64,
    pub output: i64,
    pub reasoning: i64,
}

impl Tokens {
    /// Every token the model read or wrote.
    pub fn processed(&self) -> i64 {
        self.input
            .saturating_add(self.cache_write())
            .saturating_add(self.cache_read)
            .saturating_add(self.output)
    }

    pub fn cache_write(&self) -> i64 {
        self.cache_write_5m.saturating_add(self.cache_write_1h)
    }

    pub fn is_empty(&self) -> bool {
        self.processed() == 0
    }

    pub fn add(&mut self, other: &Self) {
        self.input = self.input.saturating_add(other.input);
        self.cache_write_5m = self.cache_write_5m.saturating_add(other.cache_write_5m);
        self.cache_write_1h = self.cache_write_1h.saturating_add(other.cache_write_1h);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.output = self.output.saturating_add(other.output);
        self.reasoning = self.reasoning.saturating_add(other.reasoning);
    }

    /// Counts a file wrote are never negative; a corrupt one reads as none.
    pub(crate) fn clamped(self) -> Self {
        Self {
            input: self.input.max(0),
            cache_write_5m: self.cache_write_5m.max(0),
            cache_write_1h: self.cache_write_1h.max(0),
            cache_read: self.cache_read.max(0),
            output: self.output.max(0),
            reasoning: self.reasoning.max(0).min(self.output.max(0)),
        }
    }
}

/// One model reply's usage. `seq` is unique within its session and stays
/// the same when the file is read again.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub seq: i64,
    /// Unix milliseconds.
    pub at: i64,
    pub model: String,
    pub speed: Speed,
    pub tokens: Tokens,
}

/// The project a working directory belongs to: the repository of a
/// worktree under a `worktrees/<repo>/` directory, else its last component.
pub fn project(cwd: &str) -> String {
    let parts: Vec<&str> = cwd
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect();
    if let Some(index) = parts.iter().rposition(|part| *part == "worktrees")
        && let Some(repo) = parts.get(index + 1)
    {
        return (*repo).to_owned();
    }
    parts
        .last()
        .map_or_else(String::new, |last| (*last).to_owned())
}

#[cfg(test)]
mod tests;

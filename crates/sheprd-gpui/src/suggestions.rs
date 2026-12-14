//! Suggestions: what the app proposes to do next outside any prompt, each
//! with why it is offered and one action. Back after hours away, it offers
//! an agent that says what needs the person; on a day of unusual usage, the
//! Usage section; and whatever scripts and agents offer through
//! `sheprd suggest add`. They wait behind the status bar's lightbulb
//! until the person opens the list.
//!
//! The list is the app's, shared by its windows; only when the person was
//! last seen, and what they dismissed lately, outlive a restart.
// i18n: migrated

mod chip;
#[cfg(feature = "integration-test")]
pub(crate) mod native;
mod row;
mod store;
mod usage;
mod view;

#[cfg(test)]
mod tests;

use serde::Deserialize;
use std::time::Duration;

pub(crate) use crate::control::protocol::suggest::{SuggestAction as Action, SuggestKind as Kind};
pub(crate) use store::{Store, Suggestion};
pub(crate) use view::Shown;

/// The longest absence a person can ask to wait for, in hours.
const MAX_AWAY_HOURS: f32 = 24. * 7.;
/// The ratio of today's usage to a usual day's below which nothing is a
/// spike, whatever the setting says.
const MIN_USAGE_RATIO: f32 = 1.2;

/// `[suggestions]`: which suggestions the app offers.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct SuggestionsConfig {
    /// Offer suggestions at all.
    pub enabled: bool,
    /// Offer an agent that says what needs the person after an absence.
    pub away: bool,
    /// How long an absence is, in hours.
    pub away_hours: f32,
    /// The prompt that agent starts with; a built-in one when unset.
    pub away_prompt: Option<String>,
    /// Offer the Usage section on a day of unusual usage.
    pub usage_spike: bool,
    /// How many times a usual day's tokens makes a day unusual.
    pub usage_ratio: f32,
    /// Offer what scripts and agents add with `sheprd suggest add`.
    pub commands: bool,
}

impl Default for SuggestionsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            away: true,
            away_hours: 4.,
            away_prompt: None,
            usage_spike: true,
            usage_ratio: 2.,
            commands: true,
        }
    }
}

/// A `[suggestions]` switch Settings turns on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Switch {
    Enabled,
    Away,
    UsageSpike,
    Commands,
}

impl Switch {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Away => "away",
            Self::UsageSpike => "usage_spike",
            Self::Commands => "commands",
        }
    }

    pub(crate) fn get(self, config: &SuggestionsConfig) -> bool {
        match self {
            Self::Enabled => config.enabled,
            Self::Away => config.away,
            Self::UsageSpike => config.usage_spike,
            Self::Commands => config.commands,
        }
    }
}

impl SuggestionsConfig {
    /// How long the person must be gone to get a return suggestion, or `None`
    /// when absences offer nothing.
    pub(crate) fn away_after(&self) -> Option<Duration> {
        let hours = self.away_hours;
        (self.enabled && self.away && hours.is_finite() && hours > 0.)
            .then(|| Duration::from_secs_f32(hours.min(MAX_AWAY_HOURS) * 3600.))
    }

    /// The ratio that makes a day unusual, or `None` when usage offers
    /// nothing.
    pub(crate) fn spike_ratio(&self) -> Option<f32> {
        let ratio = self.usage_ratio;
        (self.enabled && self.usage_spike && ratio.is_finite()).then(|| ratio.max(MIN_USAGE_RATIO))
    }

    /// Whether suggestions of `kind` are offered.
    pub(crate) fn offers(&self, kind: Kind) -> bool {
        self.enabled
            && match kind {
                Kind::Away => self.away,
                Kind::UsageSpike => self.usage_spike,
                Kind::Command => self.commands,
            }
    }

    /// The prompt the agent offered after an absence starts with.
    pub(crate) fn away_prompt(&self) -> String {
        self.away_prompt
            .as_deref()
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty())
            .map_or_else(
                || crate::i18n::fl!("suggestions-away-prompt"),
                str::to_owned,
            )
    }
}

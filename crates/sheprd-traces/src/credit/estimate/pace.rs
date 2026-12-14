//! Plan budget pace: how fast a provider's budget window (usually weekly, else
//! monthly, daily, or session) is being spent compared to an even pace across
//! the window.

use super::{HOUR_MS, RESET_SLACK_MS};
use crate::credit::PlanRead;
use serde::{Deserialize, Serialize};

const SESSION_S: i64 = 5 * 3600;
const DAY_S: i64 = 86_400;
const WEEK_S: i64 = 7 * DAY_S;
const MONTH_S: i64 = 30 * DAY_S;
const MIN_AGE_MS: i64 = 20 * 60 * 1000;
const MAX_AGE_MS: i64 = 2 * HOUR_MS;
/// Only report a `runs_out_s` estimate once pace rounds above `1.0×`, so a
/// window right on pace never warns about running out minutes before reset.
const OVER_PACE_RATIO: f64 = 1.05;

/// Which plan limit window [`WindowPace`] measures.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaceWindow {
    Weekly,
    Monthly,
    Daily,
    Session,
}

impl PaceWindow {
    /// Standard length of this window in seconds, when a read omits `length_s`.
    fn default_length_s(self) -> i64 {
        match self {
            Self::Weekly => WEEK_S,
            Self::Monthly => MONTH_S,
            Self::Daily => DAY_S,
            Self::Session => SESSION_S,
        }
    }

    /// Classifies a named window (such as Gemini's per-model daily quota) by
    /// its reported length in seconds.
    fn from_length_s(seconds: i64) -> Self {
        if seconds <= 6 * 3600 {
            Self::Session
        } else if seconds <= 2 * DAY_S {
            Self::Daily
        } else if seconds <= 14 * DAY_S {
            Self::Weekly
        } else {
            Self::Monthly
        }
    }
}

/// How fast a provider's budget window is being used compared to an even pace
/// across it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindowPace {
    pub window: PaceWindow,
    /// Actual use divided by what an even spend would have used by now (`1.5`
    /// means using credit 1.5× faster than the window allows).
    pub ratio: f64,
    /// Percent of the window used in the latest read (`0..=100`).
    pub used: f64,
    /// Seconds until the window runs out at this pace, when ahead of pace and
    /// not yet spent.
    pub runs_out_s: Option<i64>,
    /// Seconds until the window resets.
    pub resets_in_s: i64,
}

/// Computes `name`'s budget pace at `now` from its local reads for `account`.
///
/// Prefers the longest recurring budget window (`weekly`, then `monthly`,
/// `daily`, `session`). Once a standard window has a current read, it decides
/// the provider's pace — even during its first 1% when pace is still `None` —
/// so a fresh weekly window never flips temporarily to the 5-hour window. If
/// no standard window is present (for example Gemini's per-model daily limits),
/// falls back to the tightest current named window with a known length.
pub(super) fn window_pace(
    name: &str,
    account: Option<&Option<String>>,
    reads: &[PlanRead],
    now: i64,
) -> Option<WindowPace> {
    let matches = |read: &&PlanRead| {
        read.provider == name
            && read.host == "local"
            && account.is_none_or(|account| &read.account == account)
    };
    for (id, kind) in [
        ("weekly", PaceWindow::Weekly),
        ("monthly", PaceWindow::Monthly),
        ("daily", PaceWindow::Daily),
        ("session", PaceWindow::Session),
    ] {
        if let Some(read) = reads
            .iter()
            .rev()
            .find(|read| matches(read) && read.window == id)
            && is_current(read, Some(kind.default_length_s()), now)
        {
            return pace_of(kind, read, now);
        }
    }
    // Fallback for providers whose limits are named windows (e.g. Gemini).
    // Take the latest read per distinct window name and pick the fullest
    // current one with a known length.
    let mut seen: Vec<&str> = Vec::new();
    let mut best: Option<(PaceWindow, &PlanRead)> = None;
    for read in reads.iter().rev().filter(matches) {
        if seen.contains(&read.window.as_str()) {
            continue;
        }
        seen.push(&read.window);
        let Some(length_s) = read.length_s.filter(|&seconds| seconds > 0) else {
            continue;
        };
        if !is_current(read, Some(length_s), now) {
            continue;
        }
        let kind = PaceWindow::from_length_s(length_s);
        if best.is_none_or(|(_, prev)| read.used > prev.used) {
            best = Some((kind, read));
        }
    }
    best.and_then(|(kind, read)| pace_of(kind, read, now))
}

fn is_current(read: &PlanRead, fallback_length_s: Option<i64>, now: i64) -> bool {
    let Some(resets_at) = read.resets_at else {
        return false;
    };
    if resets_at <= now || read.at > now + RESET_SLACK_MS {
        return false;
    }
    let Some(length_ms) = read
        .length_s
        .filter(|&seconds| seconds > 0)
        .or(fallback_length_s)
        .and_then(|seconds| seconds.checked_mul(1000))
    else {
        return false;
    };
    let max_age_ms = (length_ms / 10).clamp(MIN_AGE_MS, MAX_AGE_MS);
    now.saturating_sub(read.at) <= max_age_ms
}

fn pace_of(window: PaceWindow, read: &PlanRead, now: i64) -> Option<WindowPace> {
    let length_s = read
        .length_s
        .filter(|&seconds| seconds > 0)
        .unwrap_or_else(|| window.default_length_s());
    let length_ms = length_s.checked_mul(1000)?;
    let resets_at = read.resets_at?;
    if resets_at <= now {
        return None;
    }
    let at = read.at.min(now);
    let left_at_read_ms = resets_at.checked_sub(at)?;
    let elapsed_ms = length_ms.checked_sub(left_at_read_ms)?;
    // Same 1% guard as `sheprd_usage::model::Window::pace`: early bursts in a
    // brand-new window swing too far to be useful.
    if elapsed_ms < length_ms / 100 {
        return None;
    }
    let used = read.used.clamp(0., 100.);
    if used <= 0. {
        return None;
    }
    let expected = (elapsed_ms as f64 / length_ms as f64) * 100.;
    let ratio = used / expected;
    let resets_in_s = (resets_at - now).max(0) / 1000;
    let runs_out_s = if used < 100. && ratio >= OVER_PACE_RATIO {
        let rate_per_s = used / (elapsed_ms as f64 / 1000.);
        let full_from_read_s = (100. - used) / rate_per_s;
        let since_read_s = (now - at).max(0) as f64 / 1000.;
        let remaining_s = (full_from_read_s - since_read_s).max(0.).round() as i64;
        (remaining_s < resets_in_s && resets_in_s - remaining_s >= 60).then_some(remaining_s)
    } else {
        None
    };
    Some(WindowPace {
        window,
        ratio,
        used,
        runs_out_s,
        resets_in_s,
    })
}

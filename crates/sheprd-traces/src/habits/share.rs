//! What a person posts about their use: a one-word persona read from the
//! summary, and the post's text. Both hold only totals, never a project,
//! model, or prompt, so sharing them tells no more than the numbers.

use super::{Range, Summary};

/// Where X opens a new post with its text filled in.
pub const INTENT: &str = "https://x.com/intent/post";
/// The address every post links to.
pub const SITE: &str = "https://sheprd.org";

/// The span as a post says it.
pub fn period(range: Range) -> &'static str {
    match range {
        Range::Week => "week",
        Range::Month => "last 30 days",
        Range::Quarter => "last 90 days",
        Range::Year => "year",
    }
}

/// Share of prompts in the local hours `from..to`, wrapping past midnight.
fn share(summary: &Summary, hours: impl Fn(usize) -> bool) -> f64 {
    let total: i64 = summary.hours.iter().sum();
    if total <= 0 {
        return 0.;
    }
    let part: i64 = summary
        .hours
        .iter()
        .enumerate()
        .filter(|(hour, _)| hours(*hour))
        .map(|(_, count)| count)
        .sum();
    part as f64 / total as f64
}

/// Prompts between 10 pm and 5 am, as a share of all.
pub fn night_share(summary: &Summary) -> f64 {
    share(summary, |hour| !(5..22).contains(&hour))
}

/// The persona the summary reads as, the first that fits.
pub fn persona(summary: &Summary) -> &'static str {
    let totals = &summary.totals;
    let phone = if totals.prompts > 0 {
        totals.phone_prompts as f64 / totals.prompts as f64
    } else {
        0.
    };
    if totals.prompts == 0 {
        "Just getting started"
    } else if totals.leverage().is_some_and(|leverage| leverage >= 4.) {
        "The Conductor"
    } else if night_share(summary) >= 0.3 {
        "Night Owl"
    } else if share(summary, |hour| (5..9).contains(&hour)) >= 0.25 {
        "Early Bird"
    } else if phone >= 0.2 {
        "Couch Commander"
    } else if summary.streak.current >= 14 {
        "On a Streak"
    } else {
        "The Builder"
    }
}

/// `1,284`.
pub fn grouped(value: i64) -> String {
    let digits = value.max(0).to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Whole hours, at least one when there was any time at all.
pub fn hours(ms: i64) -> i64 {
    if ms <= 0 { 0 } else { (ms / 3_600_000).max(1) }
}

/// A daily average as people say it: `3.4 h`, or `25 min` under an hour.
pub fn per_day(ms: i64) -> String {
    let minutes = ms.max(0) / 60_000;
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{:.1} h", ms as f64 / 3_600_000.)
    }
}

/// The post: the span, prompts, leverage when known, the daily average,
/// the streak, a link.
pub fn text(summary: &Summary) -> String {
    let totals = &summary.totals;
    let mut parts = vec![format!("{} prompts", grouped(totals.prompts))];
    if let Some(leverage) = totals.leverage() {
        parts.push(format!(
            "{leverage:.1}× leverage ({} agent hours to my {})",
            grouped(hours(totals.agent_ms)),
            grouped(hours(totals.active_ms))
        ));
    }
    if summary.daily.days > 0 && summary.daily.active_ms >= 60_000 {
        parts.push(format!("{} a day", per_day(summary.daily.active_ms)));
    }
    if summary.streak.current > 1 {
        parts.push(format!("a {}-day streak", summary.streak.current));
    }
    format!(
        "My {} with Sheprd: {}. {}",
        period(summary.range),
        parts.join(", "),
        SITE
    )
}

/// X's new-post address with [`text`] filled in.
pub fn intent(summary: &Summary) -> String {
    post(&text(summary))
}

/// X's new-post address with `text` filled in.
pub fn post(text: &str) -> String {
    let mut url = format!("{INTENT}?text=");
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                url.push(char::from(byte));
            }
            byte => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

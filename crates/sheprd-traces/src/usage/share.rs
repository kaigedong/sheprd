//! What a person posts about what their tokens cost: the numbers as the
//! cost cards and the post say them, a one-word persona, and the post's
//! text. The post names the top model, never a project or session.

use super::summary::{Range, Summary};
use crate::habits::share::{SITE, grouped, post};

/// The span as a post says it.
pub fn period(range: Range) -> &'static str {
    match range {
        Range::Day => "last 24 hours",
        Range::Week => "last 7 days",
        Range::Month => "last 30 days",
        Range::Quarter => "last 90 days",
    }
}

/// US dollars as people say them: `$4.27` under a hundred, `$1,234`
/// under ten million, `$12.3M` above.
pub fn dollars(value: f64) -> String {
    let value = if value.is_finite() { value.max(0.) } else { 0. };
    if value < 100. {
        format!("${value:.2}")
    } else if value < 10_000_000. {
        format!("${}", grouped(value.round() as i64))
    } else {
        format!("${:.1}M", value / 1_000_000.)
    }
}

/// A count of tokens, short: `950`, `12.4K`, `182M`, `9.9B`.
pub fn compact(value: i64) -> String {
    let value = value.max(0);
    let short = |scaled: f64, unit: &str| {
        if scaled < 100. {
            format!("{:.1}{unit}", (scaled * 10.).floor() / 10.).replace(".0", "")
        } else {
            format!("{}{unit}", scaled.floor() as i64)
        }
    };
    match value {
        0..1_000 => value.to_string(),
        1_000..1_000_000 => short(value as f64 / 1e3, "K"),
        1_000_000..1_000_000_000 => short(value as f64 / 1e6, "M"),
        1_000_000_000..1_000_000_000_000 => short(value as f64 / 1e9, "B"),
        _ => short(value as f64 / 1e12, "T"),
    }
}

/// A model id as people say it: `claude-opus-4-5-20251101` is
/// `Claude Opus 4.5`, `gpt-5-codex` is `GPT-5 Codex`.
pub fn model_name(id: &str) -> String {
    let id = id.split_once('/').map_or(id, |(_, name)| name);
    let id = id.split(['@', '[']).next().unwrap_or(id).trim();
    let mut words: Vec<String> = Vec::new();
    let parts = id.split(['-', '_', ' ']).filter(|part| !part.is_empty());
    for part in parts {
        let numeric = part.chars().all(|c| c.is_ascii_digit());
        // A date ends the name: `20251101`, or `2025` `11` `01`.
        if numeric && part.len() >= 4 {
            break;
        }
        let lower = part.to_ascii_lowercase();
        match words.last_mut() {
            Some(last) if numeric && last.ends_with(|c: char| c.is_ascii_digit()) => {
                last.push('.');
                last.push_str(part);
            }
            Some(last) if last == "GPT" && part.starts_with(|c: char| c.is_ascii_digit()) => {
                last.push('-');
                last.push_str(part);
            }
            _ if lower == "gpt" => words.push("GPT".into()),
            _ if lower.starts_with('o') && lower[1..].chars().all(|c| c.is_ascii_digit()) => {
                words.push(lower)
            }
            _ => {
                let mut chars = part.chars();
                let first = chars.next().map(|c| c.to_ascii_uppercase());
                words.push(first.into_iter().chain(chars).collect());
            }
        }
    }
    let name = words.join(" ");
    if name.is_empty() { id.to_owned() } else { name }
}

/// [`model_name`] without the maker where the family says enough:
/// `Opus 4.5` rather than `Claude Opus 4.5`.
pub fn short_model(id: &str) -> String {
    let name = model_name(id);
    match name.strip_prefix("Claude ") {
        Some(rest) if !rest.is_empty() => rest.to_owned(),
        _ => name,
    }
}

/// An agent's name as the cards show it: `claude` is `Claude`.
pub fn agent_name(agent: &str) -> String {
    let mut chars = agent.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The persona the spend reads as, the first that fits.
pub fn persona(summary: &Summary) -> &'static str {
    let totals = &summary.totals;
    let cost = totals.cost.total();
    if totals.processed <= 0 {
        "Just getting started"
    } else if cost >= 1_000. {
        "Token Tycoon"
    } else if cost > 0. && totals.fast_cost / cost >= 0.25 {
        "Speed Runner"
    } else if summary.agents.len() >= 3 {
        "Polyglot"
    } else if cost > 0. && totals.cache_savings >= cost {
        "Cache Whisperer"
    } else {
        "The Builder"
    }
}

/// The post: the span, the cost and tokens, sessions, the top model, a
/// link.
pub fn text(summary: &Summary) -> String {
    let totals = &summary.totals;
    let mut line = format!(
        "My {} with Sheprd: {} of tokens ({})",
        period(summary.range),
        dollars(totals.cost.total()),
        compact(totals.processed)
    );
    if totals.sessions > 0 {
        line.push_str(&format!(" across {} sessions", grouped(totals.sessions)));
    }
    if let Some(model) = summary.models.first() {
        line.push_str(&format!(", mostly {}", model_name(&model.label)));
    }
    format!("{line}. {SITE}")
}

/// X's new-post address with [`text`] filled in.
pub fn intent(summary: &Summary) -> String {
    post(&text(summary))
}

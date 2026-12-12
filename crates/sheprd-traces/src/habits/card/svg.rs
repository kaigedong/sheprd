//! The card laid out as SVG: the span and persona, the hero number and
//! what it means, six tiles, and a bar per day. Every string is made here
//! from numbers and fixed words, so nothing needs escaping.

use super::{HEIGHT, WIDTH};
use crate::card::mark;
use crate::habits::{
    Day, Summary,
    share::{grouped, hours, night_share, per_day, period, persona},
};
use std::fmt::Write;

const CANVAS: &str = "#0f1117";
const TILE: &str = "#181b24";
const HAIRLINE: &str = "#262a36";
const INK: &str = "#e6e9f2";
const MUTED: &str = "#8b91a5";
const YOU: &str = "#5ed6c9";
const AGENTS: &str = "#9b7ee8";

pub(super) fn draw(summary: &Summary) -> String {
    let mut out = String::with_capacity(16 * 1024);
    let _ = write!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}" font-family="sans-serif">
<defs>
<radialGradient id="glow" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#5b45c4" stop-opacity="0.55"/><stop offset="1" stop-color="#5b45c4" stop-opacity="0"/></radialGradient>
<radialGradient id="glow2" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#127a72" stop-opacity="0.45"/><stop offset="1" stop-color="#127a72" stop-opacity="0"/></radialGradient>
<linearGradient id="hero" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="{AGENTS}"/><stop offset="1" stop-color="{YOU}"/></linearGradient>
</defs>
<rect width="{WIDTH}" height="{HEIGHT}" fill="{CANVAS}"/>
<circle cx="80" cy="40" r="420" fill="url(#glow)"/>
<circle cx="1160" cy="660" r="380" fill="url(#glow2)"/>
"##
    );
    header(&mut out, summary);
    hero(&mut out, summary);
    tiles(&mut out, summary);
    days(&mut out, summary);
    let _ = write!(
        out,
        r#"<text x="64" y="646" font-size="17" fill="{MUTED}">Hours are estimates from session history</text><text x="1136" y="646" font-size="19" font-weight="700" fill="{INK}" text-anchor="end">sheprd.org</text></svg>"#
    );
    out
}

/// Sheprd's mark and name, the span, and the persona.
fn header(out: &mut String, summary: &Summary) {
    mark(out, (78., 68., 13.), INK, 3.2);
    let _ = write!(
        out,
        r#"<text x="104" y="76" font-size="24" font-weight="700" fill="{INK}">Sheprd</text><text x="196" y="76" font-size="24" fill="{MUTED}">· my {}</text>"#,
        period(summary.range)
    );
    let label = persona(summary).to_uppercase();
    let width = 28. + label.chars().count() as f32 * 11.2;
    let _ = write!(
        out,
        r#"<rect x="{}" y="48" width="{width}" height="36" rx="18" fill="none" stroke="{AGENTS}" stroke-width="2"/><text x="{}" y="72" font-size="16" font-weight="700" letter-spacing="1.5" fill="{AGENTS}" text-anchor="middle">{label}</text>"#,
        1136. - width,
        1136. - width / 2.,
    );
}

/// Leverage when both hours are known, else the prompts sent.
fn hero(out: &mut String, summary: &Summary) {
    let totals = &summary.totals;
    let (label, value, line) = match totals.leverage() {
        Some(leverage) => (
            "LEVERAGE",
            format!("{leverage:.1}×"),
            format!(
                "Agents worked {} h while I worked {} h",
                grouped(hours(totals.agent_ms)),
                grouped(hours(totals.active_ms))
            ),
        ),
        None => (
            "PROMPTS SENT",
            grouped(totals.prompts),
            format!("Across {} sessions", grouped(totals.sessions)),
        ),
    };
    let _ = write!(
        out,
        r#"<text x="64" y="166" font-size="18" font-weight="700" letter-spacing="2" fill="{MUTED}">{label}</text><text x="58" y="300" font-size="150" font-weight="800" fill="url(#hero)">{value}</text><text x="64" y="352" font-size="26" fill="{INK}">{line}</text>"#
    );
}

/// Six totals, two rows of three, beside the hero.
fn tiles(out: &mut String, summary: &Summary) {
    let totals = &summary.totals;
    let streak = summary.streak.current;
    let night = (night_share(summary) * 100.).round() as i64;
    let sixth = if summary.app.since.is_some() && summary.app.clicks > 0 {
        (
            grouped(i64::try_from(summary.app.clicks).unwrap_or(i64::MAX)),
            "clicks in Sheprd",
        )
    } else {
        (format!("{night}%"), "late-night prompts")
    };
    let items = [
        (grouped(totals.prompts), "prompts sent"),
        (
            format!("{streak} {}", if streak == 1 { "day" } else { "days" }),
            "current streak",
        ),
        (grouped(totals.worktrees), "new worktrees"),
        if summary.daily.days > 0 {
            (per_day(summary.daily.active_ms), "a day with Sheprd")
        } else {
            (grouped(totals.active_days), "active days")
        },
        (grouped(totals.phone_prompts), "from my phone"),
        sixth,
    ];
    for (index, (value, label)) in items.iter().enumerate() {
        let x = 640. + (index % 3) as f32 * 168.;
        let y = 134. + (index / 3) as f32 * 128.;
        let _ = write!(
            out,
            r#"<rect x="{x}" y="{y}" width="156" height="114" rx="16" fill="{TILE}" stroke="{HAIRLINE}"/><text x="{}" y="{}" font-size="34" font-weight="800" fill="{INK}">{value}</text><text x="{}" y="{}" font-size="16" fill="{MUTED}">{label}</text>"#,
            x + 18.,
            y + 56.,
            x + 18.,
            y + 88.,
        );
    }
}

/// The span's days from its first with work, keeping at least 30, so a
/// long span begun midway still fills the width.
pub(super) fn worked_days(summary: &Summary) -> &[Day] {
    let first = if summary.days.len() > 30 {
        summary
            .days
            .iter()
            .position(|day| day.active_ms + day.agent_ms > 0)
            .unwrap_or(0)
            .min(summary.days.len().saturating_sub(30))
    } else {
        0
    };
    summary.days.get(first..).unwrap_or_default()
}

/// A bar per day: your hours under your agents'. A long span starts at its
/// first day with work, so a year begun midway still fills the width.
fn days(out: &mut String, summary: &Summary) {
    let (left, right, base, tall) = (64., 1136., 600., 168.);
    let shown = worked_days(summary);
    let count = shown.len().max(1);
    let step = (right - left) / count as f32;
    let gap = if count > 120 { 0. } else { step * 0.25 };
    let peak = shown
        .iter()
        .map(|day| day.active_ms + day.agent_ms)
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    let _ = write!(
        out,
        r#"<line x1="{left}" y1="{base}" x2="{right}" y2="{base}" stroke="{HAIRLINE}" stroke-width="2"/>"#
    );
    for (index, day) in shown.iter().enumerate() {
        let x = left + index as f32 * step;
        let width = (step - gap).max(0.8);
        let you = day.active_ms as f32 / peak * tall;
        let agents = day.agent_ms as f32 / peak * tall;
        if you > 0. {
            let _ = write!(
                out,
                r#"<rect x="{x:.1}" y="{:.1}" width="{width:.1}" height="{you:.1}" fill="{YOU}"/>"#,
                base - you
            );
        }
        if agents > 0. {
            let _ = write!(
                out,
                r#"<rect x="{x:.1}" y="{:.1}" width="{width:.1}" height="{agents:.1}" fill="{AGENTS}" fill-opacity="0.85"/>"#,
                base - you - agents
            );
        }
    }
}

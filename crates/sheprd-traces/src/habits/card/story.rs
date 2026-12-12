//! The story: a portrait card for phone stories, the persona and leverage
//! large over a warm gradient, with snow when the span ends in December.
//! Every string is made here from numbers and fixed words, so nothing
//! needs escaping.

use crate::card::mark;
use crate::habits::{
    Range, Summary, date,
    share::{grouped, hours, per_day, period, persona},
};
use std::fmt::Write;

const W: f32 = 1080.;
const H: f32 = 1920.;
const LEFT: f32 = 84.;

pub(super) fn draw(summary: &Summary) -> String {
    let mut out = String::with_capacity(16 * 1024);
    let _ = write!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" font-family="sans-serif">
<defs>
<linearGradient id="sky" x1="0" y1="0" x2="0.6" y2="1"><stop offset="0" stop-color="#ff5f6d"/><stop offset="0.38" stop-color="#c2185b"/><stop offset="0.78" stop-color="#3b1d8f"/><stop offset="1" stop-color="#140b33"/></linearGradient>
<radialGradient id="sun" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#ffd27a" stop-opacity="0.55"/><stop offset="1" stop-color="#ffd27a" stop-opacity="0"/></radialGradient>
</defs>
<rect width="{W}" height="{H}" fill="url(#sky)"/>
<circle cx="980" cy="260" r="520" fill="url(#sun)"/>
"##
    );
    if december(summary) {
        snow(&mut out);
    }
    for index in 0..5 {
        let width = (W - 2. * 60. - 4. * 12.) / 5.;
        let opacity = if index < 2 { 1. } else { 0.35 };
        let _ = write!(
            out,
            r#"<rect x="{:.1}" y="64" width="{width:.1}" height="6" rx="3" fill="white" fill-opacity="{opacity}"/>"#,
            60. + index as f32 * (width + 12.)
        );
    }
    mark(&mut out, (LEFT + 22., 170., 22.), "white", 5.);
    let _ = write!(
        out,
        r#"<text x="{}" y="184" font-size="38" font-weight="800" fill="white">Sheprd</text>"#,
        LEFT + 64.
    );
    let title = match summary.range {
        Range::Year => format!(
            "WRAPPED · {}",
            date(summary.until, summary.offset)
                .get(..4)
                .unwrap_or_default()
        ),
        range => format!("MY {}", period(range).to_uppercase()),
    };
    let label = persona(summary);
    let size = (1800 / label.chars().count().max(1)).min(120);
    let _ = write!(
        out,
        r#"<text x="{LEFT}" y="330" font-size="32" font-weight="700" letter-spacing="6" fill="white" fill-opacity="0.85">{title}</text><text x="{LEFT}" y="470" font-size="64" fill="white">I was</text><text x="{LEFT}" y="600" font-size="{size}" font-weight="800" fill="white">{label}</text>"#
    );
    let totals = &summary.totals;
    let (value, first, second) = match totals.leverage() {
        Some(leverage) => (
            format!("{leverage:.1}×"),
            format!("my agents worked {} hours", grouped(hours(totals.agent_ms))),
            format!("while I put in {}", grouped(hours(totals.active_ms))),
        ),
        None => (
            grouped(totals.prompts),
            "prompts sent".to_owned(),
            format!("across {} sessions", grouped(totals.sessions)),
        ),
    };
    let _ = write!(
        out,
        r#"<text x="{}" y="900" font-size="280" font-weight="800" fill="white">{value}</text><text x="{LEFT}" y="980" font-size="40" fill="white" fill-opacity="0.9">{first}</text><text x="{LEFT}" y="1032" font-size="40" fill="white" fill-opacity="0.9">{second}</text>"#,
        LEFT - 10.
    );
    let streak = summary.streak.current;
    let mut rows = vec![(grouped(totals.prompts), "prompts sent")];
    if summary.daily.days > 0 {
        rows.push((per_day(summary.daily.active_ms), "a day with Sheprd"));
    }
    rows.push((
        format!("{streak} {}", if streak == 1 { "day" } else { "days" }),
        "current streak",
    ));
    rows.push((grouped(totals.worktrees), "new worktrees"));
    for (index, (value, label)) in rows.iter().enumerate() {
        let y = 1190. + index as f32 * 136.;
        let _ = write!(
            out,
            r#"<text x="{LEFT}" y="{y}" font-size="76" font-weight="800" fill="white">{value}</text><text x="{LEFT}" y="{}" font-size="30" fill="white" fill-opacity="0.8">{label}</text>"#,
            y + 42.
        );
    }
    let _ = write!(
        out,
        r#"<rect x="{}" y="1752" width="360" height="84" rx="42" fill="white" fill-opacity="0.16"/><text x="{}" y="1806" font-size="34" font-weight="700" fill="white" text-anchor="middle">sheprd.org</text></svg>"#,
        W / 2. - 180.,
        W / 2.
    );
    out
}

/// Whether the span's last day is in December, where it was read.
fn december(summary: &Summary) -> bool {
    date(summary.until, summary.offset).get(5..7) == Some("12")
}

/// Flakes at fixed places, so the same span always draws the same card.
fn snow(out: &mut String) {
    let mut seed: u32 = 0x5eed;
    let mut next = move || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    for _ in 0..70 {
        let (x, y, r, opacity) = (
            next() * W,
            next() * H,
            2. + next() * 6.,
            0.2 + next() * 0.45,
        );
        let _ = write!(
            out,
            r#"<circle cx="{x:.0}" cy="{y:.0}" r="{r:.1}" fill="white" fill-opacity="{opacity:.2}"/>"#
        );
    }
}

//! The grid: a square per day, darker the more prompts it had, a column
//! per week like a contribution graph, over the span's main totals. Every
//! string is made here from numbers and fixed words, so nothing needs
//! escaping.

use super::{HEIGHT, WIDTH, svg::worked_days};
use crate::card::mark;
use crate::habits::{
    Summary,
    share::{grouped, per_day, period},
};
use std::fmt::Write;

const CANVAS: &str = "#0d1117";
const INK: &str = "#e6edf3";
const MUTED: &str = "#8b949e";
/// Empty, then four levels of green.
const LEVELS: [&str; 5] = ["#1b222c", "#0e4429", "#006d32", "#26a641", "#39d353"];
const DAY: i64 = 24 * 60 * 60 * 1000;

pub(super) fn draw(summary: &Summary) -> String {
    let mut out = String::with_capacity(48 * 1024);
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}" font-family="sans-serif"><rect width="{WIDTH}" height="{HEIGHT}" fill="{CANVAS}"/>"#
    );
    mark(&mut out, (78., 68., 13.), INK, 3.2);
    let totals = &summary.totals;
    let _ = write!(
        out,
        r#"<text x="104" y="76" font-size="24" font-weight="700" fill="{INK}">Sheprd</text><text x="196" y="76" font-size="24" fill="{MUTED}">· my {} in prompts</text><text x="1136" y="76" font-size="24" font-weight="700" fill="{INK}" text-anchor="end">{} prompts</text>"#,
        period(summary.range),
        grouped(totals.prompts)
    );
    squares(&mut out, summary);
    let leverage = totals
        .leverage()
        .map_or_else(|| "–".to_owned(), |leverage| format!("{leverage:.1}×"));
    let longest = summary.streak.longest;
    let mut stats = vec![
        (grouped(totals.active_days), "active days"),
        (
            format!("{longest} {}", if longest == 1 { "day" } else { "days" }),
            "longest streak",
        ),
    ];
    if summary.daily.days > 0 {
        stats.push((per_day(summary.daily.active_ms), "a day with Sheprd"));
    }
    stats.push((grouped(totals.worktrees), "new worktrees"));
    stats.push((leverage, "leverage"));
    let step = (1136. - 64.) / stats.len() as f32;
    for (index, (value, label)) in stats.iter().enumerate() {
        let x = 64. + index as f32 * step;
        let _ = write!(
            out,
            r#"<text x="{x}" y="574" font-size="40" font-weight="800" fill="{INK}">{value}</text><text x="{x}" y="604" font-size="17" fill="{MUTED}">{label}</text>"#
        );
    }
    let _ = write!(
        out,
        r#"<text x="64" y="650" font-size="16" fill="{MUTED}">Hours are estimates from session history</text><text x="1136" y="650" font-size="19" font-weight="700" fill="{INK}" text-anchor="end">sheprd.org</text></svg>"#
    );
    out
}

/// The days in week columns, Monday on top, centred in their box.
fn squares(out: &mut String, summary: &Summary) {
    let shown = worked_days(summary);
    let Some(first) = shown.first() else {
        return;
    };
    // 1970-01-01 was a Thursday: three days after a Monday.
    let weekday = |at: i64| ((at + summary.offset).div_euclid(DAY) + 3).rem_euclid(7) as usize;
    let lead = weekday(first.at);
    let columns = (lead + shown.len()).div_ceil(7);
    let (left, top, width, height) = (64., 120., 1072., 360.);
    let cell = (width / columns as f32).min(height / 7.).min(64.);
    let gap = cell * 0.18;
    let x0 = left + (width - cell * columns as f32) / 2.;
    let y0 = top + (height - cell * 7.) / 2.;
    let peak = shown
        .iter()
        .map(|day| day.prompts)
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    for (index, day) in shown.iter().enumerate() {
        let slot = lead + index;
        let level = if day.prompts <= 0 {
            0
        } else {
            1 + ((day.prompts as f32 / peak * 4.).ceil() as usize - 1).min(3)
        };
        let _ = write!(
            out,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{:.1}" fill="{}"/>"#,
            x0 + (slot / 7) as f32 * cell,
            y0 + (slot % 7) as f32 * cell,
            cell - gap,
            cell - gap,
            (cell - gap) * 0.2,
            LEVELS[level]
        );
    }
    let legend_y = y0 + cell * 7. + 14.;
    let size = 14.;
    // "More" at the right edge, the five levels before it, "Less" first.
    let squares = 1136. - 52. - 5. * (size + 4.);
    for (index, color) in LEVELS.iter().enumerate() {
        let _ = write!(
            out,
            r#"<rect x="{}" y="{legend_y}" width="{size}" height="{size}" rx="3" fill="{color}"/>"#,
            squares + index as f32 * (size + 4.)
        );
    }
    let _ = write!(
        out,
        r#"<text x="{}" y="{}" font-size="15" fill="{MUTED}" text-anchor="end">Less</text><text x="1136" y="{}" font-size="15" fill="{MUTED}" text-anchor="end">More</text>"#,
        squares - 8.,
        legend_y + 12.,
        legend_y + 12.
    );
}

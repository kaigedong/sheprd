//! The receipt: a till slip itemizing the span on paper, totalling its
//! leverage, with a barcode drawn from its days. Every string is made here
//! from numbers and fixed words, so nothing needs escaping.

use super::svg::worked_days;
use crate::card::{mark, paper};
use crate::habits::{
    Summary, date,
    share::{grouped, hours, per_day, period, persona},
};
use std::fmt::Write;

const W: f32 = 1080.;
const H: f32 = 1350.;
const DESK: &str = "#17181d";
const PAPER: &str = "#f5f2ea";
const INK: &str = "#1c1c1f";
const MUTED: &str = "#6d6a63";
const LEFT: f32 = 150.;
const RIGHT: f32 = 930.;
const TEXT_LEFT: f32 = 200.;
const TEXT_RIGHT: f32 = 880.;

pub(super) fn draw(summary: &Summary) -> String {
    let mut out = String::with_capacity(24 * 1024);
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" font-family="monospace"><rect width="{W}" height="{H}" fill="{DESK}"/><path d="{}" fill="{PAPER}"/>"#,
        paper((LEFT, RIGHT), (60., 1290.))
    );
    let totals = &summary.totals;
    mark(&mut out, (W / 2., 140., 26.), INK, 5.);
    centered(&mut out, 222., 46, true, "SHEPRD");
    centered(
        &mut out,
        266.,
        22,
        false,
        &format!("RECEIPT · MY {}", period(summary.range).to_uppercase()),
    );
    let span = format!(
        "{} → {}",
        date(summary.since, summary.offset),
        date(summary.until, summary.offset)
    );
    let _ = write!(
        out,
        r#"<text x="{}" y="302" font-size="20" fill="{MUTED}" text-anchor="middle">{span}</text>"#,
        W / 2.
    );
    rule(&mut out, 336.);
    let longest = summary.streak.longest;
    let items = [
        ("PROMPTS SENT", grouped(totals.prompts)),
        ("FROM MY PHONE", grouped(totals.phone_prompts)),
        ("SESSIONS", grouped(totals.sessions)),
        ("NEW WORKTREES", grouped(totals.worktrees)),
        ("WORDS TYPED", grouped(totals.words)),
        ("ACTIVE DAYS", grouped(totals.active_days)),
        (
            "LONGEST STREAK",
            format!("{longest} {}", if longest == 1 { "DAY" } else { "DAYS" }),
        ),
    ];
    for (index, (label, value)) in items.iter().enumerate() {
        line(&mut out, 384. + index as f32 * 44., 26, false, label, value);
    }
    rule(&mut out, 692.);
    line(
        &mut out,
        740.,
        26,
        false,
        "MY HOURS",
        &format!("{} H", grouped(hours(totals.active_ms))),
    );
    line(
        &mut out,
        784.,
        26,
        false,
        "AGENT HOURS",
        &format!("{} H", grouped(hours(totals.agent_ms))),
    );
    if summary.daily.days > 0 {
        line(
            &mut out,
            828.,
            26,
            false,
            "A DAY WITH SHEPRD",
            &per_day(summary.daily.active_ms).to_uppercase(),
        );
    }
    rule(&mut out, 866.);
    rule(&mut out, 874.);
    let (label, value) = match totals.leverage() {
        Some(leverage) => ("TOTAL LEVERAGE", format!("{leverage:.1}×")),
        None => ("TOTAL PROMPTS", grouped(totals.prompts)),
    };
    let _ = write!(
        out,
        r#"<text x="{TEXT_LEFT}" y="944" font-size="34" font-weight="700" fill="{INK}">{label}</text><text x="{TEXT_RIGHT}" y="948" font-size="60" font-weight="700" fill="{INK}" text-anchor="end">{value}</text>"#
    );
    centered(
        &mut out,
        1004.,
        22,
        false,
        &format!("SERVED BY: {}", persona(summary).to_uppercase()),
    );
    barcode(&mut out, summary, 1036., 104.);
    centered(&mut out, 1196., 26, true, "THANK YOU FOR SHIPPING");
    let _ = write!(
        out,
        r#"<text x="{}" y="1236" font-size="22" fill="{MUTED}" text-anchor="middle">sheprd.org</text></svg>"#,
        W / 2.
    );
    out
}

fn centered(out: &mut String, y: f32, size: u32, bold: bool, text: &str) {
    let weight = if bold { "700" } else { "400" };
    let _ = write!(
        out,
        r#"<text x="{}" y="{y}" font-size="{size}" font-weight="{weight}" letter-spacing="2" fill="{INK}" text-anchor="middle">{text}</text>"#,
        W / 2.
    );
}

fn line(out: &mut String, y: f32, size: u32, bold: bool, label: &str, value: &str) {
    let weight = if bold { "700" } else { "400" };
    let _ = write!(
        out,
        r#"<text x="{TEXT_LEFT}" y="{y}" font-size="{size}" font-weight="{weight}" fill="{INK}">{label}</text><text x="{TEXT_RIGHT}" y="{y}" font-size="{size}" font-weight="{weight}" fill="{INK}" text-anchor="end">{value}</text>"#
    );
}

fn rule(out: &mut String, y: f32) {
    let _ = write!(
        out,
        r#"<line x1="{TEXT_LEFT}" y1="{y}" x2="{TEXT_RIGHT}" y2="{y}" stroke="{MUTED}" stroke-width="2" stroke-dasharray="8 7"/>"#
    );
}

/// A bar per worked day, thicker the more prompts it had.
fn barcode(out: &mut String, summary: &Summary, top: f32, tall: f32) {
    let shown = worked_days(summary);
    let (left, right) = (250., 830.);
    let step = (right - left) / shown.len().max(1) as f32;
    let peak = shown
        .iter()
        .map(|day| day.prompts)
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    for (index, day) in shown.iter().enumerate() {
        if day.prompts <= 0 {
            continue;
        }
        let width = (step * (0.25 + 0.7 * day.prompts as f32 / peak)).max(1.5);
        let _ = write!(
            out,
            r#"<rect x="{:.1}" y="{top}" width="{width:.1}" height="{tall}" fill="{INK}"/>"#,
            left + index as f32 * step
        );
    }
}

//! The token receipt: a till slip in the You receipt's family itemizing
//! the span's models with their tokens and cost, then input, output, and
//! cache subtotals and the total, with a barcode drawn from the series.
//! Names from the summary are escaped and cut to their column.

use super::{costs, finite};
use crate::card::{escape, fit_mono, mark, paper};
use crate::habits::{date, share::grouped};
use crate::usage::{
    share::{compact, dollars, model_name, period, persona},
    summary::{Bucket, Share, Summary},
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
/// Where the tokens column ends.
const TOKENS_RIGHT: f32 = 712.;
/// The most models itemized; more fold into one line.
const ITEMS: usize = 6;
/// Characters a model's name may take at the line items' size.
const NAME_CELLS: usize = 22;
const ROW: f32 = 44.;

pub(super) fn draw(summary: &Summary) -> String {
    let mut out = String::with_capacity(24 * 1024);
    let _ = write!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" font-family="monospace"><rect width="{W}" height="{H}" fill="{DESK}"/><path d="{}" fill="{PAPER}"/>"#,
        paper((LEFT, RIGHT), (60., 1290.))
    );
    let totals = &summary.totals;
    mark(&mut out, (W / 2., 140., 26.), INK, 5.);
    centered(&mut out, 222., 46, true, INK, "SHEPRD");
    centered(
        &mut out,
        266.,
        22,
        false,
        INK,
        &format!(
            "TOKEN RECEIPT · MY {}",
            period(summary.range).to_uppercase()
        ),
    );
    let offset = offset(summary);
    let span = format!(
        "{} → {}",
        date(summary.since, offset),
        date(summary.until, offset)
    );
    centered(&mut out, 302., 20, false, MUTED, &span);
    rule(&mut out, 336.);
    let _ = write!(
        out,
        r#"<g font-size="18" fill="{MUTED}" letter-spacing="2"><text x="{TEXT_LEFT}" y="378">MODEL</text><text x="{TOKENS_RIGHT}" y="378" text-anchor="end">TOKENS</text><text x="{TEXT_RIGHT}" y="378" text-anchor="end">COST</text></g>"#
    );
    let mut y = 424.;
    for (name, tokens, cost) in items(&summary.models) {
        item(&mut out, y, &name, tokens, cost);
        y += ROW;
    }
    if summary.models.is_empty() {
        item(&mut out, y, "NO MODELS YET", 0, 0.);
        y += ROW;
    }
    rule(&mut out, y - 8.);
    y += 40.;
    let (tokens, cost) = (&totals.tokens, &totals.cost);
    let cache = tokens.cache_write().saturating_add(tokens.cache_read);
    for (label, tokens, cost) in [
        ("INPUT", tokens.input, cost.input),
        ("OUTPUT", tokens.output, cost.output),
        ("CACHE", cache, cost.cache_write + cost.cache_read),
    ] {
        item(&mut out, y, label, tokens, cost);
        y += ROW;
    }
    rule(&mut out, y - 8.);
    rule(&mut out, y);
    let total = dollars(totals.cost.total());
    let size = if total.chars().count() > 9 { 48 } else { 60 };
    let _ = write!(
        out,
        r#"<text x="{TEXT_LEFT}" y="{}" font-size="34" font-weight="700" fill="{INK}">TOTAL</text><text x="{TEXT_RIGHT}" y="{}" font-size="{size}" font-weight="700" fill="{INK}" text-anchor="end">{total}</text>"#,
        y + 66.,
        y + 70.,
    );
    centered(
        &mut out,
        y + 126.,
        22,
        false,
        INK,
        &format!(
            "{} TOKENS · {} SESSIONS",
            compact(totals.processed),
            grouped(totals.sessions)
        ),
    );
    centered(
        &mut out,
        y + 162.,
        22,
        false,
        INK,
        &format!("SERVED BY: {}", persona(summary).to_uppercase()),
    );
    // Many models push the barcode down; it keeps its foot.
    let top = (y + 200.).max(1036.);
    barcode(&mut out, summary, top, 1140. - top);
    centered(&mut out, 1196., 26, true, INK, "THANK YOU FOR SHIPPING");
    centered(
        &mut out,
        1236.,
        20,
        false,
        MUTED,
        "sheprd.org · costs estimated at API prices",
    );
    out.push_str("</svg>");
    out
}

/// The viewer's offset from UTC, read from a daily series starting at
/// their midnight; an hourly one says nothing of it.
fn offset(summary: &Summary) -> i64 {
    const DAY: i64 = 24 * 3_600_000;
    if summary.bucket != Bucket::Day {
        return 0;
    }
    let offset = (DAY - summary.since.rem_euclid(DAY)) % DAY;
    if offset > 14 * 3_600_000 {
        offset - DAY
    } else {
        offset
    }
}

/// The line items: the heaviest models, then the rest as one.
fn items(models: &[Share]) -> Vec<(String, i64, f64)> {
    let shown = if models.len() > ITEMS {
        ITEMS - 1
    } else {
        ITEMS
    };
    let mut items: Vec<(String, i64, f64)> = models
        .iter()
        .take(shown)
        .map(|model| {
            (
                model_name(&model.label).to_uppercase(),
                model.tokens,
                finite(model.cost),
            )
        })
        .collect();
    let rest = models.get(shown..).unwrap_or_default();
    if !rest.is_empty() {
        items.push((
            format!("{} MORE MODELS", rest.len()),
            rest.iter()
                .fold(0, |sum, model| sum.saturating_add(model.tokens)),
            rest.iter().map(|model| finite(model.cost)).sum(),
        ));
    }
    items
}

/// A line: the name cut to its column, the tokens, the cost.
fn item(out: &mut String, y: f32, name: &str, tokens: i64, cost: f64) {
    let _ = write!(
        out,
        r#"<g font-size="26" fill="{INK}"><text x="{TEXT_LEFT}" y="{y}">{}</text><text x="{TOKENS_RIGHT}" y="{y}" text-anchor="end">{}</text><text x="{TEXT_RIGHT}" y="{y}" text-anchor="end">{}</text></g>"#,
        escape(&fit_mono(name, NAME_CELLS)),
        compact(tokens),
        dollars(cost),
    );
}

fn centered(out: &mut String, y: f32, size: u32, bold: bool, fill: &str, text: &str) {
    let weight = if bold { "700" } else { "400" };
    let _ = write!(
        out,
        r#"<text x="{}" y="{y}" font-size="{size}" font-weight="{weight}" letter-spacing="2" fill="{fill}" text-anchor="middle">{text}</text>"#,
        W / 2.
    );
}

fn rule(out: &mut String, y: f32) {
    let _ = write!(
        out,
        r#"<line x1="{TEXT_LEFT}" y1="{y}" x2="{TEXT_RIGHT}" y2="{y}" stroke="{MUTED}" stroke-width="2" stroke-dasharray="8 7"/>"#
    );
}

/// A bar per point of the series, thicker the more it cost.
fn barcode(out: &mut String, summary: &Summary, top: f32, tall: f32) {
    let costs = costs(summary);
    let (left, right) = (250., 830.);
    let step = (right - left) / costs.len().max(1) as f32;
    let peak = costs.iter().copied().fold(0., f64::max);
    if peak <= 0. {
        return;
    }
    for (index, cost) in costs.iter().enumerate() {
        if *cost <= 0. {
            continue;
        }
        let width = (step * (0.25 + 0.7 * (cost / peak) as f32)).max(1.5);
        let _ = write!(
            out,
            r#"<rect x="{:.1}" y="{top}" width="{width:.1}" height="{tall}" fill="{INK}"/>"#,
            left + index as f32 * step
        );
    }
}

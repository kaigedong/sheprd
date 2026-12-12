//! The classic cost card laid out as SVG, in the You card's family: the
//! span and persona, the estimated cost large, six tiles, and a bar per
//! point of the series stacked by agent. Names from the summary are
//! escaped and fitted to their room.

use super::{costs, finite};
use crate::card::{escape, fit_sans, mark};
use crate::habits::share::grouped;
use crate::usage::{
    share::{agent_name, compact, dollars, period, persona, short_model},
    summary::{Bucket, Summary},
};
use std::fmt::Write;

const WIDTH: f32 = 1200.;
const HEIGHT: f32 = 675.;
const CANVAS: &str = "#0f1117";
const TILE: &str = "#181b24";
const HAIRLINE: &str = "#262a36";
const INK: &str = "#e6e9f2";
const MUTED: &str = "#8b91a5";
const GOLD: &str = "#f2c46d";
const TEAL: &str = "#5ed6c9";
/// The heaviest agents' colours, then the rest's.
const AGENTS: [&str; 3] = ["#9b7ee8", "#5ed6c9", "#f2a65e"];
const REST: &str = "#596079";
/// Where the hero ends and the tiles begin.
const TILES_LEFT: f32 = 640.;

pub(super) fn draw(summary: &Summary) -> String {
    let mut out = String::with_capacity(24 * 1024);
    let _ = write!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}" font-family="sans-serif">
<defs>
<radialGradient id="glow" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#8a6420" stop-opacity="0.5"/><stop offset="1" stop-color="#8a6420" stop-opacity="0"/></radialGradient>
<radialGradient id="glow2" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#127a72" stop-opacity="0.45"/><stop offset="1" stop-color="#127a72" stop-opacity="0"/></radialGradient>
<linearGradient id="hero" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="{GOLD}"/><stop offset="1" stop-color="{TEAL}"/></linearGradient>
</defs>
<rect width="{WIDTH}" height="{HEIGHT}" fill="{CANVAS}"/>
<circle cx="80" cy="40" r="420" fill="url(#glow)"/>
<circle cx="1160" cy="660" r="380" fill="url(#glow2)"/>
"##
    );
    header(&mut out, summary);
    hero(&mut out, summary);
    tiles(&mut out, summary);
    bars(&mut out, summary);
    let _ = write!(
        out,
        r#"<text x="64" y="646" font-size="17" fill="{MUTED}">Cost estimated at API prices</text><text x="1136" y="646" font-size="19" font-weight="700" fill="{INK}" text-anchor="end">sheprd.org</text></svg>"#
    );
    out
}

/// Sheprd's mark and name, the span, and the persona.
fn header(out: &mut String, summary: &Summary) {
    mark(out, (78., 68., 13.), INK, 3.2);
    let _ = write!(
        out,
        r#"<text x="104" y="76" font-size="24" font-weight="700" fill="{INK}">Sheprd</text><text x="196" y="76" font-size="24" fill="{MUTED}">· my token spend</text>"#
    );
    let label = persona(summary).to_uppercase();
    let width = 28. + label.chars().count() as f32 * 11.2;
    let _ = write!(
        out,
        r#"<rect x="{}" y="48" width="{width}" height="36" rx="18" fill="none" stroke="{GOLD}" stroke-width="2"/><text x="{}" y="72" font-size="16" font-weight="700" letter-spacing="1.5" fill="{GOLD}" text-anchor="middle">{label}</text>"#,
        1136. - width,
        1136. - width / 2.,
    );
}

/// The estimated cost, as large as fits beside the tiles.
fn hero(out: &mut String, summary: &Summary) {
    let value = dollars(summary.totals.cost.total());
    let (size, value) = fit_sans(&value, TILES_LEFT - 58. - 32., 150., 60.);
    let _ = write!(
        out,
        r#"<text x="64" y="166" font-size="18" font-weight="700" letter-spacing="2" fill="{MUTED}">ESTIMATED COST</text><text x="58" y="300" font-size="{size}" font-weight="800" fill="url(#hero)">{value}</text><text x="64" y="352" font-size="26" fill="{INK}">spent on tokens · my {}</text>"#,
        period(summary.range)
    );
}

/// Six totals, two rows of three, beside the hero.
fn tiles(out: &mut String, summary: &Summary) {
    let totals = &summary.totals;
    let points = summary.series.len().max(1) as f64;
    let plural = |count: usize, one: &'static str, many: &'static str| {
        (grouped(count as i64), if count == 1 { one } else { many })
    };
    let top = summary
        .models
        .first()
        .map_or_else(|| "—".to_owned(), |model| short_model(&model.label));
    let items = [
        (compact(totals.processed), "tokens processed"),
        (
            grouped(totals.sessions),
            if totals.sessions == 1 {
                "session"
            } else {
                "sessions"
            },
        ),
        (top, "top model"),
        plural(summary.agents.len(), "agent", "agents"),
        plural(summary.hosts.len(), "machine", "machines"),
        (
            dollars(totals.cost.total() / points),
            match summary.bucket {
                Bucket::Hour => "an hour",
                Bucket::Day => "a day",
            },
        ),
    ];
    for (index, (value, label)) in items.iter().enumerate() {
        let x = TILES_LEFT + (index % 3) as f32 * 168.;
        let y = 134. + (index / 3) as f32 * 128.;
        let (size, value) = fit_sans(value, 156. - 36., 34., 18.);
        let _ = write!(
            out,
            r#"<rect x="{x}" y="{y}" width="156" height="114" rx="16" fill="{TILE}" stroke="{HAIRLINE}"/><text x="{}" y="{}" font-size="{size}" font-weight="800" fill="{INK}">{}</text><text x="{}" y="{}" font-size="16" fill="{MUTED}">{label}</text>"#,
            x + 18.,
            y + 56.,
            escape(&value),
            x + 18.,
            y + 88.,
        );
    }
}

/// The agents to colour, heaviest first; the rest share one colour.
fn coloured(summary: &Summary) -> Vec<&str> {
    let mut agents: Vec<&str> = summary
        .agents
        .iter()
        .filter(|share| finite(share.cost) > 0.)
        .map(|share| share.key.as_str())
        .take(AGENTS.len())
        .collect();
    if agents.is_empty() {
        agents = summary
            .agents
            .iter()
            .map(|share| share.key.as_str())
            .take(AGENTS.len())
            .collect();
    }
    agents
}

/// A bar per point of the series, its cost stacked by agent, and a key
/// when more than one agent spent.
fn bars(out: &mut String, summary: &Summary) {
    let (left, right, base, tall) = (64., 1136., 600., 168.);
    let colours = coloured(summary);
    let colour = |agent: &str| {
        colours
            .iter()
            .position(|known| *known == agent)
            .and_then(|index| AGENTS.get(index))
            .copied()
            .unwrap_or(REST)
    };
    let costs = costs(summary);
    let count = costs.len().max(1);
    let step = (right - left) / count as f32;
    let gap = if count > 120 { 0. } else { step * 0.25 };
    let peak = costs.iter().copied().fold(0., f64::max);
    let _ = write!(
        out,
        r#"<line x1="{left}" y1="{base}" x2="{right}" y2="{base}" stroke="{HAIRLINE}" stroke-width="2"/>"#
    );
    if peak > 0. {
        for (index, point) in summary.series.iter().enumerate() {
            let x = left + index as f32 * step;
            let width = (step - gap).max(0.8);
            let mut parts: Vec<(&str, f64)> = point
                .agents
                .iter()
                .map(|agent| (colour(&agent.agent), finite(agent.cost)))
                .filter(|(_, cost)| *cost > 0.)
                .collect();
            parts.sort_by_key(|(fill, _)| AGENTS.iter().position(|known| known == fill));
            let mut top = base;
            for (fill, cost) in parts {
                let height = (cost / peak) as f32 * tall;
                top -= height;
                let _ = write!(
                    out,
                    r#"<rect x="{x:.1}" y="{top:.1}" width="{width:.1}" height="{height:.1}" fill="{fill}"/>"#
                );
            }
        }
    }
    if colours.len() > 1 {
        key(out, &colours, summary.agents.len() > colours.len());
    }
}

/// The agents' colours, right-aligned above the bars.
fn key(out: &mut String, agents: &[&str], rest: bool) {
    let mut entries: Vec<(String, &str)> = agents
        .iter()
        .zip(AGENTS)
        .map(|(agent, fill)| (agent_name(agent), fill))
        .collect();
    if rest {
        entries.push(("Others".into(), REST));
    }
    // Widths are estimates that err wide, so laid out from the right with
    // each name beside its swatch, any error widens the gap between them.
    let mut x = 1136.;
    for (name, fill) in entries.iter().rev() {
        let (_, name) = fit_sans(name, 140., 16., 16.);
        x -= crate::card::sans_width(&name, 16.);
        let _ = write!(
            out,
            r#"<rect x="{}" y="399" width="12" height="12" rx="3" fill="{fill}"/><text x="{x}" y="412" font-size="16" fill="{MUTED}">{}</text>"#,
            x - 18.,
            escape(&name)
        );
        x -= 18. + 24.;
    }
}

//! What every share card is drawn with: the system's fonts, SVG to PNG,
//! Sheprd's mark, the receipt's torn paper, and fitting text that comes
//! from a posted summary (a model's name) into the room it has. The You
//! cards ([`crate::habits::card`]) and the cost cards
//! ([`crate::usage::card`]) build their SVG on these.

use resvg::{
    tiny_skia::Pixmap,
    usvg::{self, fontdb},
};
use std::{
    fmt::Write,
    sync::{Arc, OnceLock},
};

/// Monospaced families the receipts try in order.
const MONO: &[&str] = &[
    "SF Mono",
    "Menlo",
    "JetBrains Mono",
    "Cascadia Mono",
    "Consolas",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
    "Courier New",
];

/// Families tried in order; the first installed with a bold face is used.
const SANS: &[&str] = &[
    "Inter",
    "SF Pro Display",
    "SF Pro",
    "Helvetica Neue",
    "Segoe UI",
    "Roboto",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Arial",
];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("this computer has no fonts to draw the card with")]
    NoFonts,
    #[error("could not draw the card: {0}")]
    Draw(String),
}

fn fonts() -> Result<Arc<fontdb::Database>, Error> {
    static FONTS: OnceLock<Option<Arc<fontdb::Database>>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = fontdb::Database::new();
            db.load_system_fonts();
            let first = db.faces().next()?.families.first()?.0.clone();
            let pick = |names: &[&str]| {
                names
                    .iter()
                    .find(|name| {
                        let (mut regular, mut bold) = (false, false);
                        for face in db
                            .faces()
                            .filter(|face| face.families.iter().any(|(family, _)| family == **name))
                        {
                            regular |= face.weight.0 < 500;
                            bold |= face.weight.0 >= 600;
                        }
                        regular && bold
                    })
                    .map(|name| (*name).to_owned())
            };
            let sans = pick(SANS).unwrap_or(first);
            let mono = pick(MONO).unwrap_or_else(|| sans.clone());
            db.set_sans_serif_family(sans);
            db.set_monospace_family(mono);
            Some(Arc::new(db))
        })
        .clone()
        .ok_or(Error::NoFonts)
}

/// `svg` drawn as a PNG of `width` by `height`. Blocking: reads the
/// system's fonts once, then draws.
pub(crate) fn png(svg: &str, (width, height): (u32, u32)) -> Result<Vec<u8>, Error> {
    let options = usvg::Options {
        fontdb: fonts()?,
        ..usvg::Options::default()
    };
    let tree =
        usvg::Tree::from_str(svg, &options).map_err(|error| Error::Draw(error.to_string()))?;
    let mut pixmap = Pixmap::new(width, height).ok_or_else(|| Error::Draw("no pixmap".into()))?;
    resvg::render(&tree, usvg::Transform::default(), &mut pixmap.as_mut());
    pixmap
        .encode_png()
        .map_err(|error| Error::Draw(error.to_string()))
}

/// Sheprd's mark, an eight-armed star of radius `r` centred on `x`, `y`.
pub(crate) fn mark(out: &mut String, (x, y, r): (f32, f32, f32), color: &str, stroke: f32) {
    let d = r * std::f32::consts::FRAC_1_SQRT_2;
    let _ = write!(
        out,
        r#"<g stroke="{color}" stroke-width="{stroke}" stroke-linecap="round"><line x1="{x}" y1="{}" x2="{x}" y2="{}"/><line x1="{}" y1="{y}" x2="{}" y2="{y}"/><line x1="{}" y1="{}" x2="{}" y2="{}"/><line x1="{}" y1="{}" x2="{}" y2="{}"/></g>"#,
        y - r,
        y + r,
        x - r,
        x + r,
        x - d,
        y - d,
        x + d,
        y + d,
        x - d,
        y + d,
        x + d,
        y - d,
    );
}

/// A receipt's outline from `left` to `right`: straight sides, torn
/// (zigzag) top and bottom.
pub(crate) fn paper((left, right): (f32, f32), (top, bottom): (f32, f32)) -> String {
    let (tooth, depth) = (20., 12.);
    let mut path = format!("M{left} {}", top + depth);
    let mut x = left;
    while x < right {
        let _ = write!(
            path,
            " L{} {top} L{} {}",
            x + tooth / 2.,
            x + tooth,
            top + depth
        );
        x += tooth;
    }
    let _ = write!(path, " L{right} {}", bottom - depth);
    let mut x = right;
    while x > left {
        let _ = write!(
            path,
            " L{} {bottom} L{} {}",
            x - tooth / 2.,
            x - tooth,
            bottom - depth
        );
        x -= tooth;
    }
    path.push_str(" Z");
    path
}

/// `text` safe inside an SVG element or attribute.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// How wide a character of a bold sans-serif face is, in ems, erring wide
/// so an estimate never overflows.
fn sans_em(c: char) -> f32 {
    match c {
        '.' | ',' | ':' | ';' | '\'' | '|' | '!' | 'i' | 'j' | 'l' | 'I' | ' ' => 0.32,
        'f' | 't' | 'r' | '(' | ')' | '[' | ']' | '-' | '/' => 0.42,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.92,
        '0'..='9' | '$' => 0.64,
        'A'..='Z' => 0.72,
        c if c.is_ascii() => 0.6,
        _ => 1.,
    }
}

/// The estimated width of `text` in a bold sans-serif face of `size`.
pub(crate) fn sans_width(text: &str, size: f32) -> f32 {
    text.chars().map(sans_em).sum::<f32>() * size
}

/// The font size, at most `size` and at least `least`, at which `text`
/// fits `room` in a bold sans-serif face, and the text, cut with an
/// ellipsis when even `least` is too large.
pub(crate) fn fit_sans(text: &str, room: f32, size: f32, least: f32) -> (f32, String) {
    let wide = sans_width(text, 1.);
    if wide <= 0. {
        return (size, String::new());
    }
    let fitted = (room / wide).min(size);
    if fitted >= least {
        return (fitted.floor(), text.to_owned());
    }
    let mut cut = String::new();
    for c in text.chars() {
        if sans_width(&cut, least) + (sans_em(c) + sans_em('…')) * least > room {
            break;
        }
        cut.push(c);
    }
    cut.push('…');
    (least, cut)
}

/// `text` cut with an ellipsis to at most `cells` characters of a
/// monospaced face, counting a character outside ASCII as two.
pub(crate) fn fit_mono(text: &str, cells: usize) -> String {
    let width = |c: char| if c.is_ascii() { 1 } else { 2 };
    if text.chars().map(width).sum::<usize>() <= cells {
        return text.to_owned();
    }
    let mut used = 1;
    let mut cut = String::new();
    for c in text.chars() {
        used += width(c);
        if used > cells {
            break;
        }
        cut.push(c);
    }
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_a_summary_is_escaped_and_fitted() {
        assert_eq!(escape("<a & \"b\">\u{7}"), "&lt;a &amp; &quot;b&quot;&gt;");
        assert_eq!(fit_mono("short", 10), "short");
        let cut = fit_mono("a-very-long-model-name", 10);
        assert_eq!(cut.chars().count(), 10);
        assert!(cut.ends_with('…'));
        let (size, text) = fit_sans("Opus 4.5", 400., 34., 20.);
        assert_eq!((size, text.as_str()), (34., "Opus 4.5"));
        let (size, text) = fit_sans(&"W".repeat(80), 120., 34., 20.);
        assert_eq!(size, 20.);
        assert!(text.ends_with('…'));
        assert!(sans_width(&text, size) <= 120.);
    }
}

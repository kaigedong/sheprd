//! The image a person posts about their use, in one of several designs:
//! landscape cards X shows whole in a timeline, and portrait ones for
//! phone stories. One renderer draws them for the desktop, the command
//! line, and the phones (which fetch them from their computer), so every
//! platform shares the same cards. They hold only totals and the days'
//! prompt counts, never a project, model, or prompt.

mod grid;
mod receipt;
mod story;
mod svg;

use super::Summary;
pub use crate::card::Error;

/// The landscape cards' size, the shape X shows whole in a timeline.
pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 675;

/// How a card looks. The first is the default.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum Design {
    /// Leverage, six tiles, and a bar per day.
    #[default]
    Classic,
    /// A till receipt itemizing the span, with a barcode of its days.
    Receipt,
    /// A portrait story: the persona and leverage, large.
    Story,
    /// A square per day, like a contribution graph.
    Grid,
}

impl Design {
    pub const ALL: [Self; 4] = [Self::Classic, Self::Receipt, Self::Story, Self::Grid];

    /// Its name in URLs and on the command line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Receipt => "receipt",
            Self::Story => "story",
            Self::Grid => "grid",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|design| design.as_str() == text)
    }

    /// Width and height in pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Classic | Self::Grid => (WIDTH, HEIGHT),
            Self::Receipt => (1080, 1350),
            Self::Story => (1080, 1920),
        }
    }
}

/// The card as SVG, for tests and tools that draw it themselves.
pub fn svg(summary: &Summary, design: Design) -> String {
    match design {
        Design::Classic => svg::draw(summary),
        Design::Receipt => receipt::draw(summary),
        Design::Story => story::draw(summary),
        Design::Grid => grid::draw(summary),
    }
}

/// The card as PNG. Blocking: reads the system's fonts once, then draws.
pub fn png(summary: &Summary, design: Design) -> Result<Vec<u8>, Error> {
    crate::card::png(&svg(summary, design), design.size())
}

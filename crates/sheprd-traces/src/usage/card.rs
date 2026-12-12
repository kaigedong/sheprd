//! The image a person posts about what their tokens cost, in one of two
//! designs: a landscape card X shows whole in a timeline, and a till
//! receipt itemizing models. One renderer draws them for the command line
//! and the phones (which post the summary they show to their computer), so
//! every platform shares the same cards. They hold totals, the series, and
//! model and agent names, never a project or session; a name comes from
//! the summary, so every one is escaped and fitted before it is drawn.

mod classic;
mod receipt;

use super::summary::Summary;
pub use crate::card::Error;

/// How a cost card looks. The first is the default.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum Design {
    /// The estimated cost, six tiles, and a bar per point of the series.
    #[default]
    Classic,
    /// A till receipt itemizing models, with a barcode of the series.
    Receipt,
}

impl Design {
    pub const ALL: [Self; 2] = [Self::Classic, Self::Receipt];

    /// Its name in URLs and on the command line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Receipt => "receipt",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|design| design.as_str() == text)
    }

    /// Width and height in pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            Self::Classic => (1200, 675),
            Self::Receipt => (1080, 1350),
        }
    }
}

/// The card as SVG, for tests and tools that draw it themselves.
pub fn svg(summary: &Summary, design: Design) -> String {
    match design {
        Design::Classic => classic::draw(summary),
        Design::Receipt => receipt::draw(summary),
    }
}

/// The card as PNG. Blocking: reads the system's fonts once, then draws.
pub fn png(summary: &Summary, design: Design) -> Result<Vec<u8>, Error> {
    crate::card::png(&svg(summary, design), design.size())
}

/// Each point's cost, oldest first.
fn costs(summary: &Summary) -> Vec<f64> {
    summary
        .series
        .iter()
        .map(|point| {
            point
                .agents
                .iter()
                .map(|agent| finite(agent.cost))
                .sum::<f64>()
        })
        .collect()
}

/// A cost from a posted summary, never negative or infinite.
fn finite(value: f64) -> f64 {
    if value.is_finite() { value.max(0.) } else { 0. }
}

#[cfg(test)]
mod tests;

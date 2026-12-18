//! Fonts and text (`docs/ARCHITECTURE.md` §6.3, `TECHNOLOGY_ASSESSMENT.md` §4).
//!
//! Text is measured and shaped exactly once, here, for every consumer: the
//! layout places what this module returns, and the PDF writer and the raster
//! preview draw the resulting glyph ids and advances without shaping again.
//!
//! - [`FontFace`]: one TrueType or CFF font loaded from bytes, with its
//!   embedding permission (OS/2 `fsType`), charmap, metrics and outlines
//!   (skrifa) and OpenType shaping (harfrust).
//! - [`wrap`]: text runs with bold switching, broken into lines at spaces and
//!   newlines, aligned left, centred or right.
//!
//! Rules (decided in the M0 review):
//! - A font that may not be embedded (restricted licence, bitmap only) is
//!   rejected when it is loaded: every font ends up in a PDF/A file, which
//!   must embed it.
//! - A character the font has no glyph for is an error naming the character
//!   and the font. There is no fallback font and no `.notdef` box.
//! - Text is shaped left to right only. Right-to-left characters are
//!   rejected instead of being printed in the wrong order (no bidi in v1).
//! - Bold is a separate font file; there is no synthetic bold.
//!
//! Measurements are exact integers: shaping works in font units, and font
//! units become lengths with integer arithmetic only, so every platform
//! breaks the same text into the same lines (guarantee G2).
//!
//! This module imports no sibling module except `geometry`
//! (`tools/layer-check`).

mod font;
mod shape;
mod wrap;

use std::fmt;

use serde::{Deserialize, Serialize};

pub use font::{
    DescriptorMetrics, Embedding, EmbeddingRestriction, FontError, FontFace, GlyphOutlines,
    OutlineFormat, OutlineSink, VerticalMetrics,
};
pub use shape::{ShapedGlyph, check_direction};
pub use wrap::{
    Alignment, FontPair, LineRun, PositionedGlyph, Span, TextBlock, TextLine, TextWarning, wrap,
};

/// A glyph index in one font.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct GlyphId(u16);

impl GlyphId {
    /// The `.notdef` glyph, which is never placed.
    pub const NOTDEF: Self = Self(0);

    /// A glyph index.
    pub const fn new(index: u16) -> Self {
        Self(index)
    }

    /// The index.
    pub const fn index(self) -> u16 {
        self.0
    }
}

/// A font size in thousandths of a point (1 pt = 1/72 inch).
///
/// Theme sizes such as `10.5` pt are decimals; storing millipoints keeps
/// them exact.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct FontSize(u32);

impl FontSize {
    /// From thousandths of a point.
    pub const fn from_millipoints(millipoints: u32) -> Self {
        Self(millipoints)
    }

    /// From whole points.
    pub const fn from_points(points: u32) -> Self {
        Self(points.saturating_mul(1000))
    }

    /// Thousandths of a point.
    pub const fn millipoints(self) -> u32 {
        self.0
    }

    /// Points, for back ends that need a float.
    pub fn to_points(self) -> f64 {
        f64::from(self.0) / 1000.0
    }
}

/// Why text could not be shaped or set.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextError {
    /// The font has no glyph for a character of the text.
    MissingGlyph {
        /// The character.
        character: char,
        /// The font's PostScript name (or family name).
        font: String,
    },
    /// The text contains a right-to-left character; v1 has no bidi layout.
    RightToLeft {
        /// The first right-to-left character.
        character: char,
    },
    /// The shaper failed (a malformed font).
    Shaping {
        /// The font's PostScript name (or family name).
        font: String,
        /// The shaper's message.
        message: String,
    },
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingGlyph { character, font } => write!(
                f,
                "font {font} has no glyph for {} (U+{:04X})",
                character.escape_debug(),
                u32::from(*character)
            ),
            Self::RightToLeft { character } => write!(
                f,
                "right-to-left text is not supported (U+{:04X} {})",
                u32::from(*character),
                character.escape_debug()
            ),
            Self::Shaping { font, message } => {
                write!(f, "cannot shape text with font {font}: {message}")
            }
        }
    }
}

impl std::error::Error for TextError {}

/// Converts a distance in font units at a font size to nanometres, rounded
/// half away from zero. Integer arithmetic only (guarantee G2).
///
/// 1 pt = 25.4 / 72 mm, so `nm = units / upem × size_pt × 25 400 000 / 72`
/// `= units × millipoints × 25 400 / (72 × upem)`.
pub(crate) fn units_to_nm(units: i64, size: FontSize, units_per_em: u16) -> i64 {
    let numerator = i128::from(units) * i128::from(size.millipoints()) * 25_400;
    let denominator = 72 * i128::from(units_per_em.max(1));
    let rounded = if numerator >= 0 {
        (numerator * 2 + denominator) / (denominator * 2)
    } else {
        (numerator * 2 - denominator) / (denominator * 2)
    };
    i64::try_from(rounded).unwrap_or(if rounded < 0 { i64::MIN } else { i64::MAX })
}

/// Nanometres to the display list's micrometre grid, rounded half away from
/// zero and saturated to its range.
pub(crate) fn nm_to_length(nm: i64) -> crate::geometry::Length {
    let rounded = if nm >= 0 {
        (nm + 500) / 1000
    } else {
        (nm - 500) / 1000
    };
    let um = i32::try_from(rounded).unwrap_or(if rounded < 0 { i32::MIN } else { i32::MAX });
    crate::geometry::Length::from_um(um)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_conversion_is_exact_and_rounds_half_away_from_zero() {
        // 1000 units at 1000 upem and 72 pt = one inch = 25.4 mm.
        assert_eq!(
            units_to_nm(1000, FontSize::from_points(72), 1000),
            25_400_000
        );
        // 500 units at 2000 upem, 10 pt: 0.25 em × 10 pt = 2.5 pt = 881 944.4 nm.
        assert_eq!(units_to_nm(500, FontSize::from_points(10), 2000), 881_944);
        assert_eq!(units_to_nm(-500, FontSize::from_points(10), 2000), -881_944);
        assert_eq!(nm_to_length(881_944).um(), 882);
        assert_eq!(nm_to_length(1_500).um(), 2);
        assert_eq!(nm_to_length(-1_500).um(), -2);
        assert_eq!(nm_to_length(1_499).um(), 1);
    }
}

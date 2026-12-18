//! Set text → display-list glyph runs. The bridge between [`crate::text`]
//! and [`crate::display`]; the M5 layout engine places text boxes with it.

use crate::display::{FontSet, Item, Length, Point, Primitive, Rgb, SourceTag};
use crate::text::{FontPair, FontSize, TextBlock};

/// Where and how a [`TextBlock`] is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextPlacement {
    /// Top-left corner of the text box (the block's lines were wrapped to
    /// its width).
    pub origin: Point,
    /// Font size the block was wrapped at.
    pub size: FontSize,
    /// Distance from one baseline to the next.
    pub line_height: Length,
    /// Text colour.
    pub color: Rgb,
    /// Distance from the top of the box to the first baseline; `None` =
    /// the regular face's ascender.
    pub first_baseline: Option<Length>,
}

impl TextPlacement {
    /// A placement.
    pub fn new(origin: Point, size: FontSize, line_height: Length, color: Rgb) -> Self {
        Self {
            origin,
            size,
            line_height,
            color,
            first_baseline: None,
        }
    }

    /// The same placement with the first baseline at `offset` below the
    /// top of the box (themes: `baseline` of a text style).
    pub fn with_first_baseline(mut self, offset: Length) -> Self {
        self.first_baseline = Some(offset);
        self
    }
}

/// One glyph run per line run. The first baseline lies the placement's
/// `first_baseline` (by default the regular face's ascender) below the top
/// of the box; each further line one `line_height` lower. Faces are added to
/// `font_set`.
pub fn text_items(
    block: &TextBlock,
    fonts: FontPair<'_>,
    placement: TextPlacement,
    font_set: &mut FontSet,
    source: &SourceTag,
) -> Vec<Item> {
    let ascender = match placement.first_baseline {
        Some(offset) => i64::from(offset.um()) * 1000,
        None => fonts.regular.units_to_nm(
            i64::from(fonts.regular.vertical_metrics().ascender),
            placement.size,
        ),
    };
    let first_baseline_nm = i64::from(placement.origin.y.um()) * 1000 + ascender;
    let mut items = Vec::new();
    for (line_index, line) in block.lines.iter().enumerate() {
        let line_offset = i64::try_from(line_index)
            .unwrap_or(i64::MAX)
            .saturating_mul(i64::from(placement.line_height.um()) * 1000);
        let baseline = nm_to_um(first_baseline_nm.saturating_add(line_offset));
        for run in &line.runs {
            let font = font_set.insert(fonts.face(run.bold));
            let x = placement.origin.x.um().saturating_add(run.x.um());
            items.push(Item::new(
                source.clone(),
                Primitive::GlyphRun {
                    font,
                    size: placement.size,
                    color: placement.color,
                    origin: Point::new(Length::from_um(x), baseline),
                    glyphs: run.glyphs.clone(),
                },
            ));
        }
    }
    items
}

fn nm_to_um(nm: i64) -> Length {
    let rounded = if nm >= 0 {
        (nm + 500) / 1000
    } else {
        (nm - 500) / 1000
    };
    Length::from_um(i32::try_from(rounded).unwrap_or(if rounded < 0 { i32::MIN } else { i32::MAX }))
}

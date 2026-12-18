//! Hit testing: which items lie under a point. Works on the display list in
//! millimetres, independent of any scale, so a GUI converts a click to
//! millimetres once and asks.

use composer_core::display::{
    LaidOutDocument, Length, Page, PathSegment, Point, Primitive, Rect, SourceTag,
};

use crate::RasterError;

/// An axis-aligned box in millimetres: left, top, right, bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bounds {
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
}

impl Bounds {
    fn of_rect(rect: Rect) -> Self {
        let left = rect.origin.x.to_mm();
        let top = rect.origin.y.to_mm();
        Self {
            left,
            top,
            right: left + rect.size.width.to_mm(),
            bottom: top + rect.size.height.to_mm(),
        }
    }

    fn of_points(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        let mut bounds: Option<Self> = None;
        for p in points {
            let (x, y) = (p.x.to_mm(), p.y.to_mm());
            bounds = Some(match bounds {
                None => Self {
                    left: x,
                    top: y,
                    right: x,
                    bottom: y,
                },
                Some(b) => Self {
                    left: b.left.min(x),
                    top: b.top.min(y),
                    right: b.right.max(x),
                    bottom: b.bottom.max(y),
                },
            });
        }
        bounds
    }

    fn inflate(self, by: f64) -> Self {
        Self {
            left: self.left - by,
            top: self.top - by,
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }

    fn contains(self, x: f64, y: f64) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

fn half(width: Length) -> f64 {
    width.to_mm() / 2.0
}

/// The box around what a primitive draws, in millimetres. `None` for a
/// primitive that draws nothing or that this version does not know.
pub(crate) fn primitive_bounds(
    document: &LaidOutDocument,
    primitive: &Primitive,
) -> Result<Option<Bounds>, RasterError> {
    Ok(match primitive {
        Primitive::Rect { rect, fill, stroke } => {
            let bounds = Bounds::of_rect(*rect);
            match (fill, stroke) {
                (_, Some(stroke)) => Some(bounds.inflate(half(stroke.width))),
                (Some(_), None) => Some(bounds),
                (None, None) => None,
            }
        }
        Primitive::Line { from, to, stroke } => {
            Bounds::of_points([*from, *to]).map(|b| b.inflate(half(stroke.width)))
        }
        Primitive::Path {
            segments,
            fill,
            stroke,
        } => {
            if fill.is_none() && stroke.is_none() {
                return Ok(None);
            }
            let points = segments.iter().flat_map(|segment| match *segment {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => vec![p],
                PathSegment::CubicTo(a, b, c) => vec![a, b, c],
                _ => Vec::new(),
            });
            Bounds::of_points(points).map(|b| b.inflate(stroke.map_or(0.0, |s| half(s.width))))
        }
        Primitive::Image { rect, .. } => Some(Bounds::of_rect(*rect)),
        Primitive::GlyphRun {
            font,
            size,
            origin,
            glyphs,
            ..
        } => {
            let face = document
                .fonts
                .get(*font)
                .ok_or(RasterError::UnknownFont(*font))?;
            if glyphs.is_empty() {
                return Ok(None);
            }
            let mm_per_unit =
                size.to_points() * 25.4 / 72.0 / f64::from(face.units_per_em().max(1));
            let metrics = face.vertical_metrics();
            let mut pen: i64 = 0;
            let (mut start, mut end) = (i64::MAX, i64::MIN);
            for glyph in glyphs {
                let x = pen + i64::from(glyph.x_offset);
                start = start.min(x);
                end = end.max(x + i64::from(glyph.x_advance));
                pen += i64::from(glyph.x_advance);
            }
            let (x, y) = (origin.x.to_mm(), origin.y.to_mm());
            Some(Bounds {
                left: x + start as f64 * mm_per_unit,
                right: x + end as f64 * mm_per_unit,
                top: y - f64::from(metrics.ascender) * mm_per_unit,
                bottom: y - f64::from(metrics.descender) * mm_per_unit,
            })
        }
        _ => None,
    })
}

pub(crate) fn hit_test(
    document: &LaidOutDocument,
    page: &Page,
    x: f64,
    y: f64,
) -> Result<Vec<SourceTag>, RasterError> {
    let mut hits: Vec<SourceTag> = Vec::new();
    let paper = Bounds::of_rect(Rect::new(Point::default(), page.size));
    if !x.is_finite() || !y.is_finite() || !paper.contains(x, y) {
        return Ok(hits);
    }
    for item in page.items.iter().rev() {
        let inside = Bounds::of_rect(item.source.rect).contains(x, y)
            || primitive_bounds(document, &item.primitive)?.is_some_and(|b| b.contains(x, y));
        if inside && !hits.contains(&item.source) {
            hits.push(item.source.clone());
        }
    }
    Ok(hits)
}

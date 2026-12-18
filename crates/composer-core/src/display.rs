//! The display list: pages of positioned primitives (`docs/ARCHITECTURE.md` §6.2).
//!
//! The single source of truth for both outputs. The layout engine (M5)
//! produces it; the PDF writer (M3) and the raster preview (M4) consume it and
//! never lay anything out themselves. In M1 these are data types only.
//!
//! Coordinates are millimetres with the origin at the top left and y pointing
//! down, stored as whole micrometres ([`Length`]). Storing the quantised value
//! makes guarantee G2 (identical display lists on every platform, §6.6) a
//! property of the type: there is no float noise to compare.
//!
//! More primitives (`GlyphRun` in M2, `Path` and `Image` with M3–M5) are added
//! as variants of the non-exhaustive [`Primitive`].

use serde::{Deserialize, Serialize};

use crate::model::LanguageTag;

/// A length on the 1/1000 mm grid. Geometry only, never money.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Length(i32);

impl Length {
    /// Zero.
    pub const ZERO: Self = Self(0);

    /// From whole micrometres.
    pub const fn from_um(micrometres: i32) -> Self {
        Self(micrometres)
    }

    /// Whole micrometres.
    pub const fn um(self) -> i32 {
        self.0
    }

    /// Millimetres, for back ends that need a float.
    pub fn to_mm(self) -> f64 {
        f64::from(self.0) / 1000.0
    }
}

/// A point on the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Point {
    /// Distance from the left edge.
    pub x: Length,
    /// Distance from the top edge.
    pub y: Length,
}

impl Point {
    /// A point.
    pub const fn new(x: Length, y: Length) -> Self {
        Self { x, y }
    }
}

/// A width and a height.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Size {
    /// Width.
    pub width: Length,
    /// Height.
    pub height: Length,
}

impl Size {
    /// A size.
    pub const fn new(width: Length, height: Length) -> Self {
        Self { width, height }
    }

    /// A4 portrait, 210 × 297 mm.
    pub const A4: Self = Self::new(Length::from_um(210_000), Length::from_um(297_000));
}

/// An axis-aligned rectangle: top-left corner and size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Rect {
    /// Top-left corner.
    pub origin: Point,
    /// Width and height.
    pub size: Size,
}

impl Rect {
    /// A rectangle.
    pub const fn new(origin: Point, size: Size) -> Self {
        Self { origin, size }
    }
}

/// An sRGB colour, 8 bits per channel. No CMYK or spot colours in v1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// A colour.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// An outline: colour and line width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Stroke {
    /// Line colour.
    pub color: Rgb,
    /// Line width.
    pub width: Length,
}

impl Stroke {
    /// A stroke.
    pub const fn new(color: Rgb, width: Length) -> Self {
        Self { color, width }
    }
}

/// A fully laid-out document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LaidOutDocument {
    /// The pages, in order.
    pub pages: Vec<Page>,
    /// Document metadata for the PDF.
    pub metadata: DocumentMetadata,
}

impl LaidOutDocument {
    /// A document with the given pages and empty metadata.
    pub fn new(pages: Vec<Page>) -> Self {
        Self {
            pages,
            metadata: DocumentMetadata::default(),
        }
    }
}

/// Document-level metadata, written to the PDF's XMP and Info.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DocumentMetadata {
    /// Title.
    pub title: Option<String>,
    /// Author.
    pub author: Option<String>,
    /// Subject.
    pub subject: Option<String>,
    /// Document language.
    pub language: Option<LanguageTag>,
}

/// One page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Page {
    /// Page size.
    pub size: Size,
    /// Items in painting order.
    pub items: Vec<Item>,
}

impl Page {
    /// An empty page.
    pub fn new(size: Size) -> Self {
        Self {
            size,
            items: Vec::new(),
        }
    }
}

/// A primitive with the place in the theme and data it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Item {
    /// Where it came from (hit testing, overlays).
    pub source: SourceTag,
    /// What to draw.
    pub primitive: Primitive,
}

impl Item {
    /// An item.
    pub fn new(source: SourceTag, primitive: Primitive) -> Self {
        Self { source, primitive }
    }
}

/// Something to draw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Primitive {
    /// A rectangle, filled and/or outlined.
    Rect {
        /// Position and size.
        rect: Rect,
        /// Fill colour.
        fill: Option<Rgb>,
        /// Outline.
        stroke: Option<Stroke>,
    },
    /// A straight line.
    Line {
        /// Start.
        from: Point,
        /// End.
        to: Point,
        /// Line style.
        stroke: Stroke,
    },
}

/// Origin of an item: the theme element, the data it shows, and the
/// element's laid-out rectangle. The PDF writer ignores it; the preview uses it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SourceTag {
    /// Theme element id, e.g. `recipient`.
    pub element: String,
    /// Data path, e.g. `positions[3].description`.
    pub data_path: Option<String>,
    /// The element's rectangle.
    pub rect: Rect,
}

impl SourceTag {
    /// A tag without data path.
    pub fn new(element: impl Into<String>, rect: Rect) -> Self {
        Self {
            element: element.into(),
            data_path: None,
            rect,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_list_round_trips_through_json() {
        let mm = |v: i32| Length::from_um(v * 1000);
        let rect = Rect::new(Point::new(mm(20), mm(30)), Size::new(mm(50), mm(10)));
        let mut page = Page::new(Size::A4);
        page.items.push(Item::new(
            SourceTag::new("totals", rect),
            Primitive::Rect {
                rect,
                fill: Some(Rgb::new(224, 224, 224)),
                stroke: None,
            },
        ));
        page.items.push(Item::new(
            SourceTag::new("rule", rect),
            Primitive::Line {
                from: Point::new(mm(20), mm(40)),
                to: Point::new(mm(190), mm(40)),
                stroke: Stroke::new(Rgb::new(176, 176, 176), Length::from_um(250)),
            },
        ));
        let document = LaidOutDocument::new(vec![page]);
        let json = serde_json::to_string(&document).unwrap();
        let back: LaidOutDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(back, document);
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
        assert_eq!(Length::from_um(1500).to_mm(), 1.5);
    }
}

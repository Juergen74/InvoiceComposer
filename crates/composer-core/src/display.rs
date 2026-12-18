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
//! Text arrives as [`Primitive::GlyphRun`]: glyph ids and advances, already
//! shaped by [`crate::text`]. The fonts are in the document's [`FontSet`], so
//! the PDF writer embeds and the preview draws exactly the faces the layout
//! measured with. More primitives (`Path` and `Image` with M3–M5) are added
//! as variants of the non-exhaustive [`Primitive`].

use serde::ser::SerializeSeq;
use serde::{Deserialize, Serialize, Serializer};

pub use crate::geometry::Length;
use crate::model::LanguageTag;
use crate::text::{FontFace, OutlineFormat};
pub use crate::text::{FontSize, GlyphId, PositionedGlyph};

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
///
/// Serialises to JSON for golden dumps (guarantee G2); fonts appear as
/// descriptors. It cannot be read back from JSON, because the font bytes
/// are not in the dump.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct LaidOutDocument {
    /// The pages, in order.
    pub pages: Vec<Page>,
    /// The faces that glyph runs refer to by [`FontId`].
    pub fonts: FontSet,
    /// Document metadata for the PDF.
    pub metadata: DocumentMetadata,
}

impl LaidOutDocument {
    /// A document with the given pages, no fonts and empty metadata.
    pub fn new(pages: Vec<Page>) -> Self {
        Self {
            pages,
            fonts: FontSet::default(),
            metadata: DocumentMetadata::default(),
        }
    }
}

/// Index of a face in a document's [`FontSet`].
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct FontId(u32);

impl FontId {
    /// The index in the font set.
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// The faces of a document, in first-use order. Shared by both back ends.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontSet {
    faces: Vec<FontFace>,
}

impl FontSet {
    /// Adds a face, or finds it if an equal face (same bytes) is present.
    pub fn insert(&mut self, face: &FontFace) -> FontId {
        let index = match self.faces.iter().position(|known| known == face) {
            Some(index) => index,
            None => {
                self.faces.push(face.clone());
                self.faces.len() - 1
            }
        };
        FontId(u32::try_from(index).unwrap_or(u32::MAX))
    }

    /// The face for an id.
    pub fn get(&self, id: FontId) -> Option<&FontFace> {
        self.faces.get(id.index())
    }

    /// All faces with their ids.
    pub fn iter(&self) -> impl Iterator<Item = (FontId, &FontFace)> {
        self.faces
            .iter()
            .enumerate()
            .map(|(index, face)| (FontId(u32::try_from(index).unwrap_or(u32::MAX)), face))
    }

    /// Number of faces.
    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// Whether there are no faces.
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }
}

/// One face in a dump: enough to tell which file was used.
#[derive(Serialize)]
struct FontDescriptor<'a> {
    postscript_name: &'a str,
    family: &'a str,
    format: &'static str,
    units_per_em: u16,
    glyph_count: u32,
    bytes: usize,
    fnv1a: String,
}

impl Serialize for FontSet {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.faces.len()))?;
        for face in &self.faces {
            seq.serialize_element(&FontDescriptor {
                postscript_name: face.postscript_name(),
                family: face.family_name(),
                format: match face.outline_format() {
                    OutlineFormat::TrueType => "truetype",
                    OutlineFormat::Cff => "cff",
                },
                units_per_em: face.units_per_em(),
                glyph_count: face.glyph_count(),
                bytes: face.data().len(),
                fnv1a: format!("{:016x}", face.fingerprint()),
            })?;
        }
        seq.end()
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
    /// Shaped text in one face, size and colour, on one baseline.
    ///
    /// Glyph `i` is drawn at `origin.x + (sum of the advances before it +
    /// x_offset) × size / units_per_em`, and `y_offset` above the baseline;
    /// advances and offsets are font units of the run's face. Back ends never
    /// shape or measure text again.
    GlyphRun {
        /// The face, in the document's font set.
        font: FontId,
        /// Font size.
        size: FontSize,
        /// Text colour.
        color: Rgb,
        /// Start of the baseline.
        origin: Point,
        /// The glyphs, left to right.
        glyphs: Vec<PositionedGlyph>,
    },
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
        page.items.push(Item::new(
            SourceTag::new("title", rect),
            Primitive::GlyphRun {
                font: FontId::default(),
                size: FontSize::from_millipoints(10_500),
                color: Rgb::new(0, 75, 135),
                origin: Point::new(mm(20), mm(35)),
                glyphs: vec![PositionedGlyph {
                    glyph: GlyphId::new(36),
                    x_advance: 937,
                    x_offset: 0,
                    y_offset: 0,
                    text: "T".into(),
                }],
            },
        ));
        // Pages round-trip; the whole document only serialises (its fonts
        // appear as descriptors, without bytes).
        let json = serde_json::to_string(&page).unwrap();
        let back: Page = serde_json::from_str(&json).unwrap();
        assert_eq!(back, page);
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
        assert!(json.contains(
            r#"{"glyph_run":{"font":0,"size":10500,"color":{"r":0,"g":75,"b":135},"origin":{"x":20000,"y":35000},"glyphs":[{"glyph":36,"x_advance":937,"text":"T"}]}}"#
        ));
        let document = LaidOutDocument::new(vec![page]);
        let json = serde_json::to_string(&document).unwrap();
        assert!(json.contains(r#""fonts":[]"#));
        assert_eq!(Length::from_um(1500).to_mm(), 1.5);
    }
}

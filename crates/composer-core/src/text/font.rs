//! [`FontFace`]: one font file, the single source of glyphs and metrics for
//! layout, PDF and preview.
//!
//! skrifa and harfrust are used only inside this module and `shape`, so an
//! update of either crate touches nothing else (`TECHNOLOGY_ASSESSMENT.md` §10).

use std::fmt;
use std::sync::Arc;

use skrifa::raw::{FontRef, TableProvider, types::Tag};
use skrifa::{DrawMemory, Font, PathSink, ScalerFont};

use super::{FontSize, GlyphId, units_to_nm};

/// Which outlines a font has. Both are embedded in PDF as CID fonts (M3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutlineFormat {
    /// `glyf` outlines (TrueType, `.ttf`).
    TrueType,
    /// `CFF ` outlines (OpenType/CFF, `.otf`).
    Cff,
}

/// What the font's licence allows for embedding (OS/2 `fsType`).
///
/// Only fonts that may be embedded can be loaded; the variants are the
/// permitted levels. PDF/A embedding is allowed by all three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Embedding {
    /// `fsType` 0, or no OS/2 table: no restriction.
    Installable,
    /// Editable embedding (`fsType` bit 3).
    Editable,
    /// Preview & print embedding (`fsType` bit 2), e.g. InvoiceTool's Rotis.
    PreviewAndPrint,
}

/// Ascender, descender and line gap in font units (y up, descender
/// negative).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct VerticalMetrics {
    /// Height above the baseline.
    pub ascender: i32,
    /// Depth below the baseline (negative).
    pub descender: i32,
    /// Extra space between lines recommended by the font.
    pub line_gap: i32,
    /// Height of capital letters, if the font states it.
    pub cap_height: Option<i32>,
    /// Height of lowercase `x`, if the font states it.
    pub x_height: Option<i32>,
}

/// Values a PDF font descriptor needs, in font units where they are lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct DescriptorMetrics {
    /// Font bounding box from `head`: x min, y min, x max, y max.
    pub bbox: [i16; 4],
    /// Italic angle from `post` as 16.16 fixed point (degrees,
    /// counter-clockwise from vertical; negative for right-leaning italics).
    pub italic_angle: i32,
    /// OS/2 `usWeightClass` (400 regular, 700 bold); 400 without OS/2.
    pub weight_class: u16,
    /// Whether `post` marks the font as monospaced.
    pub fixed_pitch: bool,
    /// Whether OS/2 `fsSelection` or `head.macStyle` marks it italic.
    pub italic: bool,
}

/// Why a font could not be loaded or read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontError {
    /// The bytes are not a font this crate reads.
    Unreadable {
        /// What is wrong.
        reason: String,
    },
    /// A font collection (`.ttc`/`.otc`); supply the single font file.
    Collection,
    /// A variable font; v1 supports static fonts only.
    Variable {
        /// The font's PostScript name (or family name).
        font: String,
    },
    /// Neither `glyf` nor `CFF ` outlines (e.g. CFF2 or bitmap-only fonts).
    UnsupportedOutlines {
        /// The font's PostScript name (or family name).
        font: String,
    },
    /// The licence does not allow embedding (OS/2 `fsType`). PDF/A requires
    /// every font to be embedded, so the font cannot be used.
    NotEmbeddable {
        /// The font's PostScript name (or family name).
        font: String,
        /// The `fsType` value.
        fs_type: u16,
        /// Which restriction applies.
        restriction: EmbeddingRestriction,
    },
    /// A glyph outline could not be read.
    Outline {
        /// The font's PostScript name (or family name).
        font: String,
        /// The glyph.
        glyph: GlyphId,
        /// What went wrong.
        message: String,
    },
}

/// Why `fsType` forbids embedding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmbeddingRestriction {
    /// Restricted licence embedding (`fsType` = 2): must not be embedded.
    RestrictedLicence,
    /// Bitmap embedding only (bit 9): outlines must not be embedded.
    BitmapOnly,
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { reason } => write!(f, "not a readable font: {reason}"),
            Self::Collection => f.write_str(
                "font collections (.ttc/.otc) are not supported; use a single font file",
            ),
            Self::Variable { font } => write!(
                f,
                "font {font} is a variable font; use a static instance (.ttf/.otf per style)"
            ),
            Self::UnsupportedOutlines { font } => write!(
                f,
                "font {font} has neither TrueType (glyf) nor CFF outlines"
            ),
            Self::NotEmbeddable {
                font,
                fs_type,
                restriction,
            } => {
                let what = match restriction {
                    EmbeddingRestriction::RestrictedLicence => "restricted licence embedding",
                    EmbeddingRestriction::BitmapOnly => "bitmap embedding only",
                };
                write!(
                    f,
                    "font {font} may not be embedded ({what}, fsType {fs_type:#06x}); \
                     PDF/A requires embedded fonts"
                )
            }
            Self::Outline {
                font,
                glyph,
                message,
            } => write!(
                f,
                "cannot read outline of glyph {} in font {font}: {message}",
                glyph.index()
            ),
        }
    }
}

impl std::error::Error for FontError {}

/// Receives a glyph outline in font units, y up.
///
/// The preview (M4) turns these calls into a path; skrifa's own sink type
/// stays inside this module.
pub trait OutlineSink {
    /// Starts a contour.
    fn move_to(&mut self, x: f32, y: f32);
    /// A straight segment.
    fn line_to(&mut self, x: f32, y: f32);
    /// A quadratic Bézier segment (TrueType).
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32);
    /// A cubic Bézier segment (CFF).
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32);
    /// Closes the contour.
    fn close(&mut self);
}

/// A loaded font: TrueType or CFF, static, embeddable.
///
/// Cloning is cheap (shared). Two faces are equal when their bytes are.
#[derive(Clone)]
pub struct FontFace {
    inner: Arc<Inner>,
}

struct Inner {
    data: Arc<Vec<u8>>,
    font: Font,
    family: String,
    postscript_name: String,
    format: OutlineFormat,
    embedding: Embedding,
    subsetting_allowed: bool,
    units_per_em: u16,
    glyph_count: u32,
    vertical: VerticalMetrics,
    descriptor: DescriptorMetrics,
    fingerprint: u64,
}

impl FontFace {
    /// Loads a font from the bytes of a `.ttf` or `.otf` file.
    ///
    /// Rejects collections, variable fonts, fonts without TrueType or CFF
    /// outlines, and fonts whose licence forbids embedding (OS/2 `fsType`
    /// restricted licence or bitmap only). Preview & print and editable
    /// embedding are accepted.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, FontError> {
        if data.starts_with(b"ttcf") {
            return Err(FontError::Collection);
        }
        let data = Arc::new(data);
        let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
        let font = Font::new(shared, 0).ok_or_else(|| FontError::Unreadable {
            reason: "no TrueType or OpenType font found".into(),
        })?;
        let raw = FontRef::new(&data).map_err(|error| FontError::Unreadable {
            reason: error.to_string(),
        })?;
        let tables = font.tables();
        let has = |tag: &[u8; 4]| raw.data_for_tag(Tag::new(tag)).is_some();
        if !has(b"head") || !has(b"cmap") || !has(b"hmtx") || !has(b"hhea") {
            return Err(FontError::Unreadable {
                reason: "a required table (head, cmap, hhea, hmtx) is missing".into(),
            });
        }
        let (family, postscript_name) = names(&font);
        let label = if postscript_name.is_empty() {
            family.clone()
        } else {
            postscript_name.clone()
        };
        if has(b"fvar") {
            return Err(FontError::Variable { font: label });
        }
        let format = if has(b"glyf") && has(b"loca") {
            OutlineFormat::TrueType
        } else if has(b"CFF ") {
            OutlineFormat::Cff
        } else {
            return Err(FontError::UnsupportedOutlines { font: label });
        };
        let fs_type = tables.os2().map(|os2| os2.fs_type()).unwrap_or(0);
        let embedding = embedding(fs_type).map_err(|restriction| FontError::NotEmbeddable {
            font: label.clone(),
            fs_type,
            restriction,
        })?;
        let units_per_em = font.units_per_em();
        if !(16..=16384).contains(&units_per_em) {
            return Err(FontError::Unreadable {
                reason: format!("unitsPerEm {units_per_em} is outside 16..=16384"),
            });
        }
        let glyph_count = font.num_glyphs();
        if glyph_count == 0 || glyph_count > u32::from(u16::MAX) + 1 {
            return Err(FontError::Unreadable {
                reason: format!("glyph count {glyph_count} is invalid"),
            });
        }
        let vertical = vertical_metrics(&font);
        let descriptor = descriptor_metrics(&font);
        let fingerprint = fnv1a(&data);
        Ok(Self {
            inner: Arc::new(Inner {
                data,
                font,
                family,
                postscript_name,
                format,
                embedding,
                subsetting_allowed: fs_type & 0x0100 == 0,
                units_per_em,
                glyph_count,
                vertical,
                descriptor,
                fingerprint,
            }),
        })
    }

    /// The font file's bytes, for embedding in the PDF.
    pub fn data(&self) -> &[u8] {
        &self.inner.data
    }

    /// The family name (name ID 1).
    pub fn family_name(&self) -> &str {
        &self.inner.family
    }

    /// The PostScript name (name ID 6); empty if the font has none.
    pub fn postscript_name(&self) -> &str {
        &self.inner.postscript_name
    }

    /// The name used in messages: the PostScript name, else the family name.
    pub fn display_name(&self) -> &str {
        if self.inner.postscript_name.is_empty() {
            &self.inner.family
        } else {
            &self.inner.postscript_name
        }
    }

    /// TrueType or CFF outlines.
    pub fn outline_format(&self) -> OutlineFormat {
        self.inner.format
    }

    /// The embedding permission from OS/2 `fsType`.
    pub fn embedding(&self) -> Embedding {
        self.inner.embedding
    }

    /// Whether the licence allows embedding a subset (`fsType` bit 8 clear).
    /// If not, the PDF writer embeds the whole font.
    pub fn subsetting_allowed(&self) -> bool {
        self.inner.subsetting_allowed
    }

    /// The em size in font units.
    pub fn units_per_em(&self) -> u16 {
        self.inner.units_per_em
    }

    /// Number of glyphs.
    pub fn glyph_count(&self) -> u32 {
        self.inner.glyph_count
    }

    /// Ascender, descender, line gap, cap and x height, in font units.
    pub fn vertical_metrics(&self) -> VerticalMetrics {
        self.inner.vertical
    }

    /// Bounding box, italic angle, weight and style for a PDF font
    /// descriptor.
    pub fn descriptor_metrics(&self) -> DescriptorMetrics {
        self.inner.descriptor
    }

    /// Checks the embedding permission again, from the font's own bytes.
    ///
    /// [`FontFace::from_bytes`] already rejects fonts that may not be
    /// embedded; the PDF writer calls this once more before it embeds a face
    /// (decided in the M0 review: export always verifies embedding rights),
    /// so the check does not depend on how the face reached the writer.
    pub fn check_embedding(&self) -> Result<Embedding, FontError> {
        let fs_type = self
            .inner
            .font
            .tables()
            .os2()
            .map(|os2| os2.fs_type())
            .unwrap_or(0);
        embedding(fs_type).map_err(|restriction| FontError::NotEmbeddable {
            font: self.display_name().to_owned(),
            fs_type,
            restriction,
        })
    }

    /// A 64-bit FNV-1a hash of the bytes. Identifies the font in display
    /// list dumps; not a security property.
    pub fn fingerprint(&self) -> u64 {
        self.inner.fingerprint
    }

    /// The glyph the charmap gives for a character, if any.
    pub fn glyph_for_char(&self, character: char) -> Option<GlyphId> {
        let glyph = self.inner.font.charmap().map_unicode(character)?;
        let index = u16::try_from(glyph.to_u32()).ok()?;
        (index != 0).then_some(GlyphId::new(index))
    }

    /// The horizontal advance of a glyph from `hmtx`, in font units.
    pub fn advance(&self, glyph: GlyphId) -> Option<i32> {
        if u32::from(glyph.index()) >= self.inner.glyph_count {
            return None;
        }
        let hmtx = self.inner.font.tables().hmtx().ok()?;
        let hhea = self.inner.font.tables().hhea().ok()?;
        let long = usize::from(hhea.number_of_h_metrics());
        let metrics = hmtx.h_metrics();
        let index = usize::from(glyph.index());
        let record = metrics.get(index.min(long.checked_sub(1)?))?;
        Some(i32::from(record.advance()))
    }

    /// `units` font units at `size`, in nanometres.
    pub fn units_to_nm(&self, units: i64, size: FontSize) -> i64 {
        units_to_nm(units, size, self.inner.units_per_em)
    }

    /// An outline reader for this face, for drawing many glyphs.
    pub fn outlines(&self) -> GlyphOutlines {
        GlyphOutlines {
            face: self.clone(),
            scaler: ScalerFont::force_unhinted(self.inner.font.clone(), None),
        }
    }

    /// The skrifa font, for the shaper.
    pub(super) fn font(&self) -> &Font {
        &self.inner.font
    }
}

impl PartialEq for FontFace {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner) || self.inner.data == other.inner.data
    }
}

impl Eq for FontFace {}

impl fmt::Debug for FontFace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontFace")
            .field("postscript_name", &self.inner.postscript_name)
            .field("family", &self.inner.family)
            .field("format", &self.inner.format)
            .field("embedding", &self.inner.embedding)
            .field("units_per_em", &self.inner.units_per_em)
            .field("glyph_count", &self.inner.glyph_count)
            .field("bytes", &self.inner.data.len())
            .finish()
    }
}

/// Draws glyph outlines of one face in font units, unhinted.
pub struct GlyphOutlines {
    face: FontFace,
    scaler: ScalerFont,
}

impl GlyphOutlines {
    /// Sends the outline of `glyph` to `sink`. A glyph without outline
    /// (such as the space) draws nothing.
    pub fn draw(&self, glyph: GlyphId, sink: &mut dyn OutlineSink) -> Result<(), FontError> {
        let id = skrifa::GlyphId::new(u32::from(glyph.index()));
        if u32::from(glyph.index()) >= self.face.glyph_count() {
            return Err(FontError::Outline {
                font: self.face.display_name().to_owned(),
                glyph,
                message: "glyph index out of range".into(),
            });
        }
        let Some(outline) = self.scaler.outline(id) else {
            return Ok(());
        };
        let mut adapter = Adapter(sink);
        outline
            .draw(DrawMemory::Scratch, &mut adapter)
            .map(|_| ())
            .map_err(|error| FontError::Outline {
                font: self.face.display_name().to_owned(),
                glyph,
                message: error.to_string(),
            })
    }
}

impl fmt::Debug for GlyphOutlines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GlyphOutlines")
            .field("face", &self.face.display_name())
            .finish()
    }
}

struct Adapter<'a>(&'a mut dyn OutlineSink);

impl PathSink for Adapter<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(cx0, cy0, x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to(cx0, cy0, cx1, cy1, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// Interprets OS/2 `fsType` (OpenType spec, OS/2 table). Bits 0–3 are the
/// usage permission; older fonts may set several, and then the least
/// restrictive applies. Bit 8: no subsetting; bit 9: bitmap embedding only.
fn embedding(fs_type: u16) -> Result<Embedding, EmbeddingRestriction> {
    if fs_type & 0x0200 != 0 {
        return Err(EmbeddingRestriction::BitmapOnly);
    }
    let usage = fs_type & 0x000F;
    if usage & 0x0008 != 0 {
        Ok(Embedding::Editable)
    } else if usage & 0x0004 != 0 {
        Ok(Embedding::PreviewAndPrint)
    } else if usage & 0x0002 != 0 {
        Err(EmbeddingRestriction::RestrictedLicence)
    } else {
        Ok(Embedding::Installable)
    }
}

fn names(font: &Font) -> (String, String) {
    use skrifa::raw::types::NameId;
    let names = font.names();
    let get = |id: NameId| -> String {
        names
            .get(id)
            .and_then(|name| name.english_or_first())
            .map(|localized| localized.name().chars().collect())
            .unwrap_or_default()
    };
    let family = get(NameId::TYPOGRAPHIC_FAMILY_NAME);
    let family = if family.is_empty() {
        get(NameId::FAMILY_NAME)
    } else {
        family
    };
    (family, get(NameId::POSTSCRIPT_NAME))
}

/// The OS/2 typographic metrics when the font asks for them
/// (`USE_TYPO_METRICS`), else `hhea`, as browsers and HarfBuzz do.
fn vertical_metrics(font: &Font) -> VerticalMetrics {
    let tables = font.tables();
    let os2 = tables.os2().ok();
    let (mut ascender, mut descender, mut line_gap) = tables
        .hhea()
        .map(|hhea| {
            (
                i32::from(hhea.ascender().to_i16()),
                i32::from(hhea.descender().to_i16()),
                i32::from(hhea.line_gap().to_i16()),
            )
        })
        .unwrap_or((0, 0, 0));
    let mut cap_height = None;
    let mut x_height = None;
    if let Some(os2) = &os2 {
        let use_typo = os2.fs_selection().bits() & 0x0080 != 0;
        if use_typo || (ascender == 0 && descender == 0) {
            ascender = i32::from(os2.s_typo_ascender());
            descender = i32::from(os2.s_typo_descender());
            line_gap = i32::from(os2.s_typo_line_gap());
        }
        cap_height = os2.s_cap_height().map(i32::from).filter(|&v| v != 0);
        x_height = os2.sx_height().map(i32::from).filter(|&v| v != 0);
    }
    VerticalMetrics {
        ascender,
        descender,
        line_gap,
        cap_height,
        x_height,
    }
}

fn descriptor_metrics(font: &Font) -> DescriptorMetrics {
    let tables = font.tables();
    let head = tables.head().ok();
    let post = tables.post().ok();
    let os2 = tables.os2().ok();
    let bbox = head
        .as_ref()
        .map(|head| [head.x_min(), head.y_min(), head.x_max(), head.y_max()])
        .unwrap_or_default();
    let italic_angle = post
        .as_ref()
        .map(|post| post.italic_angle().to_bits())
        .unwrap_or(0);
    let fixed_pitch = post.as_ref().is_some_and(|post| post.is_fixed_pitch() != 0);
    let italic = os2
        .as_ref()
        .is_some_and(|os2| os2.fs_selection().bits() & 0x0001 != 0)
        || head.is_some_and(|head| head.mac_style().bits() & 0x0002 != 0);
    let weight_class = os2.map(|os2| os2.us_weight_class()).unwrap_or(400);
    DescriptorMetrics {
        bbox,
        italic_angle,
        weight_class,
        fixed_pitch,
        italic,
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs_type_is_interpreted_as_specified() {
        assert_eq!(embedding(0), Ok(Embedding::Installable));
        assert_eq!(embedding(2), Err(EmbeddingRestriction::RestrictedLicence));
        assert_eq!(embedding(4), Ok(Embedding::PreviewAndPrint));
        assert_eq!(embedding(8), Ok(Embedding::Editable));
        // Older fonts may combine bits: the least restrictive wins.
        assert_eq!(embedding(2 | 4), Ok(Embedding::PreviewAndPrint));
        assert_eq!(embedding(2 | 8), Ok(Embedding::Editable));
        assert_eq!(embedding(0x0104), Ok(Embedding::PreviewAndPrint));
        assert_eq!(embedding(0x0200), Err(EmbeddingRestriction::BitmapOnly));
        assert_eq!(embedding(0x0208), Err(EmbeddingRestriction::BitmapOnly));
    }

    #[test]
    fn non_fonts_and_collections_are_rejected() {
        assert!(matches!(
            FontFace::from_bytes(b"not a font".to_vec()),
            Err(FontError::Unreadable { .. })
        ));
        assert_eq!(
            FontFace::from_bytes(b"ttcf\0\x01\0\0".to_vec()),
            Err(FontError::Collection)
        );
    }
}

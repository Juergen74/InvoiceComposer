//! Font embedding (`docs/ARCHITECTURE.md` §8.2).
//!
//! Every face that glyph runs use is subsetted to its glyphs (subsetter) and
//! embedded as a CID-keyed `Type0` font with `Identity-H` encoding:
//! `CIDFontType2` + `FontFile2` for TrueType outlines, `CIDFontType0` +
//! `FontFile3 /CIDFontType0C` for CFF outlines. The subsetter numbers the kept
//! glyphs 1, 2, 3, … in ascending order of their original ids, makes CFF fonts
//! CID-keyed, and maps glyph to CID one to one, so the new glyph id is the CID
//! in the content stream (`CIDToGIDMap /Identity` for TrueType).
//!
//! The `W` array holds the advance widths of the font program (`hmtx`), which
//! PDF/A requires; kerning and other shaping adjustments are written as
//! positioning in the text itself. `ToUnicode` maps each CID to the text of
//! the cluster it begins, so copied text matches the input. `ToUnicode` holds
//! one text per glyph; where a font draws two characters with one glyph
//! (space and no-break space in many fonts), the first text seen goes into
//! `ToUnicode` and the content stream wraps the other uses in an
//! `/ActualText` span (tracked limitation L1, see `content.rs`).
//!
//! The embedding permission (OS/2 `fsType`) is checked again before a face is
//! embedded. A face whose licence forbids subsetting (`fsType` bit 8) is
//! embedded with all its glyphs (still converted to the CID form).

use std::collections::BTreeMap;

use composer_core::display::FontId;
use composer_core::text::{FontFace, GlyphId, OutlineFormat};
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Chunk, Filter, Finish, Name, Rect, Ref, Str};

use crate::PdfError;
use crate::hash::{Fnv128, subset_tag};
use crate::units::quantise;

/// The glyphs a document uses from one face, with the text each stands for.
#[derive(Debug, Clone, Default)]
pub(crate) struct GlyphUsage {
    /// Original glyph id → text of the cluster it begins ("" for glyphs
    /// inside a cluster). The first text seen for a glyph wins.
    glyphs: BTreeMap<GlyphId, String>,
}

impl GlyphUsage {
    pub(crate) fn add(&mut self, glyph: GlyphId, text: &str) {
        let entry = self.glyphs.entry(glyph).or_default();
        if entry.is_empty() {
            text.clone_into(entry);
        }
    }
}

/// A face prepared for embedding: its glyph mapping, ready to be written.
#[derive(Debug)]
pub(crate) struct EmbeddedFont {
    /// Resource name, `F0`, `F1`, …
    pub(crate) resource: String,
    /// Original glyph id → CID.
    cids: BTreeMap<GlyphId, u16>,
    face: FontFace,
    usage: GlyphUsage,
}

impl EmbeddedFont {
    /// Checks the face and assigns CIDs.
    pub(crate) fn new(id: FontId, face: &FontFace, usage: GlyphUsage) -> Result<Self, PdfError> {
        face.check_embedding().map_err(|error| PdfError::Font {
            font: face.display_name().to_owned(),
            message: error.to_string(),
        })?;
        for glyph in usage.glyphs.keys() {
            if u32::from(glyph.index()) >= face.glyph_count() {
                return Err(PdfError::Font {
                    font: face.display_name().to_owned(),
                    message: format!("glyph {} does not exist", glyph.index()),
                });
            }
        }
        // `.notdef` is always glyph 0 of the subset.
        let kept: Vec<GlyphId> = if face.subsetting_allowed() {
            std::iter::once(GlyphId::NOTDEF)
                .chain(usage.glyphs.keys().copied())
                .collect()
        } else {
            let count = u16::try_from(face.glyph_count()).unwrap_or(u16::MAX);
            (0..count).map(GlyphId::new).collect()
        };
        let mut cids = BTreeMap::new();
        for glyph in kept {
            let next = u16::try_from(cids.len()).unwrap_or(u16::MAX);
            cids.entry(glyph).or_insert(next);
        }
        Ok(Self {
            resource: format!("F{}", id.index()),
            cids,
            face: face.clone(),
            usage,
        })
    }

    /// The CID of a glyph this font was prepared for.
    pub(crate) fn cid(&self, glyph: GlyphId) -> Option<u16> {
        self.cids.get(&glyph).copied()
    }

    /// The text `ToUnicode` maps a glyph to ("" if none).
    pub(crate) fn unicode_text(&self, glyph: GlyphId) -> &str {
        self.usage.glyphs.get(&glyph).map_or("", String::as_str)
    }

    /// The font program advance of a glyph, in font units.
    pub(crate) fn advance(&self, glyph: GlyphId) -> i32 {
        self.face.advance(glyph).unwrap_or(0)
    }

    /// Units per em.
    pub(crate) fn units_per_em(&self) -> u16 {
        self.face.units_per_em()
    }

    /// Writes the font objects; `type0` is the reference the pages use.
    pub(crate) fn write(
        &self,
        chunk: &mut Chunk,
        type0: Ref,
        next: &mut Ref,
    ) -> Result<(), PdfError> {
        let face = &self.face;
        let font_error = |message: String| PdfError::Font {
            font: face.display_name().to_owned(),
            message,
        };
        let mut remapper = subsetter::GlyphRemapper::new();
        for glyph in self.cids.keys() {
            remapper.remap(glyph.index());
        }
        let subset = subsetter::subset(face.data(), 0, &remapper)
            .map_err(|error| font_error(format!("subsetting failed: {error}")))?;
        for (glyph, &cid) in &self.cids {
            if remapper.get(glyph.index()) != Some(cid) {
                return Err(font_error(format!(
                    "subsetter numbered glyph {} differently",
                    glyph.index()
                )));
            }
        }
        let program = match face.outline_format() {
            OutlineFormat::TrueType => subset,
            OutlineFormat::Cff => sfnt_table(&subset, b"CFF ")
                .ok_or_else(|| font_error("subset has no CFF table".into()))?
                .to_vec(),
        };

        let mut tag_hash = Fnv128::new();
        tag_hash.write(&face.fingerprint().to_be_bytes());
        for glyph in self.cids.keys() {
            tag_hash.write(&glyph.index().to_be_bytes());
        }
        let base_name = base_font_name(face);
        let base_font = format!("{}+{}", subset_tag(tag_hash.digest()), base_name);

        let cid_font = next.bump();
        let descriptor = next.bump();
        let to_unicode = next.bump();
        let font_file = next.bump();

        let system_info = SystemInfo {
            registry: Str(b"Adobe"),
            ordering: Str(b"Identity"),
            supplement: 0,
        };

        chunk
            .type0_font(type0)
            .base_font(Name(base_font.as_bytes()))
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid_font)
            .to_unicode(to_unicode);

        let upem = f64::from(face.units_per_em());
        let to_thousandths = |units: i32| quantise(f64::from(units), 1000.0 / upem);
        let mut cid = chunk.cid_font(cid_font);
        cid.subtype(match face.outline_format() {
            OutlineFormat::TrueType => CidFontType::Type2,
            OutlineFormat::Cff => CidFontType::Type0,
        })
        .base_font(Name(base_font.as_bytes()))
        .system_info(system_info)
        .font_descriptor(descriptor)
        .default_width(0.0);
        // CIDs are 0, 1, 2, … in ascending glyph order: one run of widths.
        cid.widths().consecutive(
            0,
            self.cids
                .keys()
                .map(|&glyph| to_thousandths(self.advance(glyph))),
        );
        if face.outline_format() == OutlineFormat::TrueType {
            cid.cid_to_gid_map_predefined(Name(b"Identity"));
        }
        cid.finish();

        let metrics = face.descriptor_metrics();
        let vertical = face.vertical_metrics();
        let [x_min, y_min, x_max, y_max] = metrics.bbox.map(i32::from);
        let mut flags = FontFlags::SYMBOLIC;
        if metrics.fixed_pitch {
            flags |= FontFlags::FIXED_PITCH;
        }
        if metrics.italic {
            flags |= FontFlags::ITALIC;
        }
        // StemV is not stored in OpenType fonts; estimate it from the weight
        // class, as common PDF producers do.
        let stem_v = 10.0 + 220.0 * (f64::from(metrics.weight_class.clamp(50, 950)) - 50.0) / 900.0;
        let mut descriptor_writer = chunk.font_descriptor(descriptor);
        descriptor_writer
            .name(Name(base_font.as_bytes()))
            .flags(flags)
            .bbox(Rect::new(
                to_thousandths(x_min),
                to_thousandths(y_min),
                to_thousandths(x_max),
                to_thousandths(y_max),
            ))
            .italic_angle(quantise(f64::from(metrics.italic_angle), 1.0 / 65_536.0))
            .ascent(to_thousandths(vertical.ascender))
            .descent(to_thousandths(vertical.descender))
            .cap_height(to_thousandths(
                vertical.cap_height.unwrap_or(vertical.ascender),
            ))
            .stem_v(quantise(stem_v, 1.0));
        match face.outline_format() {
            OutlineFormat::TrueType => descriptor_writer.font_file2(font_file),
            OutlineFormat::Cff => descriptor_writer.font_file3(font_file),
        };
        descriptor_writer.finish();

        let compressed = crate::deflate(&program);
        let mut stream = chunk.stream(font_file, &compressed);
        stream.filter(Filter::FlateDecode);
        match face.outline_format() {
            OutlineFormat::TrueType => {
                stream.pair(
                    Name(b"Length1"),
                    i32::try_from(program.len()).unwrap_or(i32::MAX),
                );
            }
            OutlineFormat::Cff => {
                stream.pair(Name(b"Subtype"), Name(b"CIDFontType0C"));
            }
        }
        stream.finish();

        let mut cmap = UnicodeCmap::new(Name(b"Custom"), system_info);
        for (glyph, text) in &self.usage.glyphs {
            if text.is_empty() {
                continue;
            }
            if let Some(cid_number) = self.cid(*glyph) {
                cmap.pair_with_multiple(cid_number, text.chars());
            }
        }
        let cmap = crate::deflate(cmap.finish().as_slice());
        let mut cmap_writer = chunk.cmap(to_unicode, &cmap);
        cmap_writer.name(Name(b"Custom")).system_info(system_info);
        cmap_writer.filter(Filter::FlateDecode);
        Ok(())
    }
}

/// The PostScript name, else the family name, reduced to characters that
/// are safe in a PDF name and a font name.
fn base_font_name(face: &FontFace) -> String {
    let name: String = face
        .display_name()
        .chars()
        .filter(|c| c.is_ascii_graphic() && !"[](){}<>/%#".contains(*c))
        .take(63 - 7)
        .collect();
    if name.is_empty() {
        "Font".to_owned()
    } else {
        name
    }
}

/// The bytes of one table of an SFNT (OpenType) font.
fn sfnt_table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let read_u16 = |at: usize| -> Option<usize> {
        font.get(at..at + 2)
            .map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
    };
    let read_u32 = |at: usize| -> Option<usize> {
        font.get(at..at + 4)
            .and_then(|b| usize::try_from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok())
    };
    let tables = read_u16(4)?;
    for record in 0..tables {
        let at = 12 + record * 16;
        if font.get(at..at + 4)? == tag {
            let offset = read_u32(at + 8)?;
            let length = read_u32(at + 12)?;
            return font.get(offset..offset.checked_add(length)?);
        }
    }
    None
}

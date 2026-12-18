//! M2 acceptance for fonts and shaping, with two OFL fonts: Lato (TrueType)
//! and Source Sans 3 (CFF).
//!
//! Expected values were read independently of this crate: advances from
//! `hmtx` and from the CFF charstrings with fontTools, shaped advances and
//! glyph ids with HarfBuzz (uharfbuzz), which harfrust ports.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{font_bytes, lato, source_sans, source_sans_bold, with_fs_type};
use composer_core::text::{
    Embedding, EmbeddingRestriction, FontError, FontFace, GlyphId, OutlineFormat, OutlineSink,
    TextError,
};

#[test]
fn both_fonts_load_with_their_properties() {
    let lato = lato();
    assert_eq!(lato.outline_format(), OutlineFormat::TrueType);
    assert_eq!(lato.postscript_name(), "Lato-Regular");
    assert_eq!(lato.family_name(), "Lato");
    assert_eq!(lato.units_per_em(), 2000);
    assert_eq!(lato.embedding(), Embedding::Installable);
    assert!(lato.subsetting_allowed());
    let v = lato.vertical_metrics();
    assert_eq!((v.ascender, v.descender, v.line_gap), (1974, -426, 0));
    assert_eq!(v.cap_height, Some(1433));
    let d = lato.descriptor_metrics();
    assert_eq!(d.bbox, [-1093, -537, 2685, 2157]);
    assert_eq!((d.italic_angle, d.weight_class), (0, 400));
    assert!(!d.fixed_pitch && !d.italic);

    let sans = source_sans();
    assert_eq!(sans.outline_format(), OutlineFormat::Cff);
    assert_eq!(sans.postscript_name(), "SourceSans3-Regular");
    assert_eq!(sans.family_name(), "Source Sans 3");
    assert_eq!(sans.units_per_em(), 1000);
    let v = sans.vertical_metrics();
    assert_eq!((v.ascender, v.descender, v.line_gap), (1000, -326, 0));
    assert_eq!(v.cap_height, Some(660));

    let bold = source_sans_bold().descriptor_metrics();
    assert_eq!(bold.bbox, [-644, -316, 2157, 987]);
    assert_eq!(bold.weight_class, 700);

    assert_ne!(sans, source_sans_bold());
    assert_eq!(sans, source_sans());
    assert_ne!(sans.fingerprint(), source_sans_bold().fingerprint());
}

/// (character, glyph id, advance). For the CFF font the advance is the
/// same in `hmtx` and in the charstring width; both were checked.
const LATO_ADVANCES: &[(char, u16, i32)] = &[
    ('H', 15, 1527),
    ('o', 111, 1134),
    ('n', 109, 1116),
    ('A', 3, 1354),
    ('V', 40, 1354),
    ('€', 360, 1160),
    ('ß', 122, 1160),
];
const SOURCE_SANS_ADVANCES: &[(char, u16, i32)] = &[
    ('H', 9, 652),
    ('o', 42, 542),
    ('n', 41, 547),
    ('A', 2, 544),
    ('V', 23, 515),
    ('€', 2118, 497),
    ('ß', 508, 576),
];
const SOURCE_SANS_BOLD_ADVANCES: &[(char, u16, i32)] = &[
    ('H', 9, 674),
    ('o', 42, 555),
    ('n', 41, 572),
    ('A', 2, 573),
    ('V', 23, 556),
    ('€', 2118, 528),
    ('ß', 508, 632),
];

fn check_advances(face: &FontFace, expected: &[(char, u16, i32)]) {
    for &(character, glyph, advance) in expected {
        let id = face.glyph_for_char(character).unwrap();
        assert_eq!(id, GlyphId::new(glyph), "{character} in {face:?}");
        assert_eq!(face.advance(id), Some(advance), "hmtx {character}");
        // A single character is shaped to its nominal glyph and advance.
        let shaped = face.shape(&character.to_string()).unwrap();
        assert_eq!(shaped.len(), 1);
        assert_eq!(shaped[0].glyph, id);
        assert_eq!(shaped[0].x_advance, advance, "shaped {character}");
    }
}

#[test]
fn advances_match_hmtx_and_cff_widths() {
    check_advances(&lato(), LATO_ADVANCES);
    check_advances(&source_sans(), SOURCE_SANS_ADVANCES);
    check_advances(&source_sans_bold(), SOURCE_SANS_BOLD_ADVANCES);
}

fn shaped(face: &FontFace, text: &str) -> (Vec<u16>, Vec<i32>) {
    let glyphs = face.shape(text).unwrap();
    (
        glyphs.iter().map(|g| g.glyph.index()).collect(),
        glyphs.iter().map(|g| g.x_advance).collect(),
    )
}

#[test]
fn kerning_pairs_are_applied() {
    // HarfBuzz results; the unkerned advance of the first glyph is in the
    // comment.
    let lato = lato();
    assert_eq!(shaped(&lato, "AV"), (vec![3, 40], vec![1246, 1354])); // A 1354
    assert_eq!(shaped(&lato, "To"), (vec![36, 111], vec![937, 1134])); // T 1181
    assert_eq!(shaped(&lato, "Wa"), (vec![41, 45], vec![1958, 994])); // W 2071

    let sans = source_sans();
    assert_eq!(shaped(&sans, "AV"), (vec![2, 23], vec![530, 515])); // A 544
    assert_eq!(shaped(&sans, "Yo"), (vec![26, 42], vec![435, 542])); // Y 476
    assert_eq!(shaped(&sans, "VA"), (vec![23, 2], vec![501, 544])); // V 515

    let bold = source_sans_bold();
    assert_eq!(shaped(&bold, "To"), (vec![21, 42], vec![480, 555])); // T 556
}

#[test]
fn standard_ligatures_are_applied() {
    let lato = lato();
    let glyphs = lato.shape("office").unwrap();
    let ids: Vec<u16> = glyphs.iter().map(|g| g.glyph.index()).collect();
    let clusters: Vec<usize> = glyphs.iter().map(|g| g.cluster).collect();
    let advances: Vec<i32> = glyphs.iter().map(|g| g.x_advance).collect();
    assert_eq!(ids, [111, 76, 49, 59]); // o, ffi, c, e
    assert_eq!(clusters, [0, 1, 4, 5]);
    assert_eq!(advances, [1112, 1775, 937, 1056]);
    // Source Sans 3 has an "ff" ligature but no "fl".
    assert_eq!(shaped(&source_sans(), "fl").0, [33, 39]);
    assert_eq!(shaped(&source_sans(), "ffi").0, [687, 36]);
}

#[test]
fn missing_glyph_names_the_character_and_font() {
    assert_eq!(
        lato().shape("Snow ☃ man"),
        Err(TextError::MissingGlyph {
            character: '☃',
            font: "Lato-Regular".into()
        })
    );
    let error = source_sans().shape("Preis: क").unwrap_err();
    assert_eq!(
        error,
        TextError::MissingGlyph {
            character: 'क',
            font: "SourceSans3-Regular".into()
        }
    );
    assert_eq!(
        error.to_string(),
        "font SourceSans3-Regular has no glyph for क (U+0915)"
    );
}

#[test]
fn right_to_left_text_is_rejected() {
    assert_eq!(
        lato().shape("Rechnung שלום"),
        Err(TextError::RightToLeft { character: 'ש' })
    );
}

#[test]
fn restricted_licence_font_is_rejected() {
    for (name, data) in [
        ("TrueType", font_bytes("Lato-Regular.ttf")),
        ("CFF", font_bytes("SourceSans3-Regular.otf")),
    ] {
        let error = FontFace::from_bytes(with_fs_type(data.clone(), 2)).unwrap_err();
        assert!(
            matches!(
                error,
                FontError::NotEmbeddable {
                    fs_type: 2,
                    restriction: EmbeddingRestriction::RestrictedLicence,
                    ..
                }
            ),
            "{name}: {error:?}"
        );
        assert!(error.to_string().contains("may not be embedded"));
        assert!(matches!(
            FontFace::from_bytes(with_fs_type(data.clone(), 0x0200)),
            Err(FontError::NotEmbeddable {
                restriction: EmbeddingRestriction::BitmapOnly,
                ..
            })
        ));
        // Preview & print (InvoiceTool's Rotis) and editable are allowed.
        let face = FontFace::from_bytes(with_fs_type(data.clone(), 4)).unwrap();
        assert_eq!(face.embedding(), Embedding::PreviewAndPrint);
        // The PDF writer's second check reads the same answer from the bytes.
        assert_eq!(face.check_embedding(), Ok(Embedding::PreviewAndPrint));
        let face = FontFace::from_bytes(with_fs_type(data.clone(), 0x0108)).unwrap();
        assert_eq!(face.embedding(), Embedding::Editable);
        assert!(!face.subsetting_allowed());
    }
}

#[derive(Default)]
struct Recorder {
    contours: usize,
    curves: usize,
    min_y: f32,
    max_y: f32,
}

impl Recorder {
    fn point(&mut self, y: f32) {
        self.min_y = self.min_y.min(y);
        self.max_y = self.max_y.max(y);
    }
}

impl OutlineSink for Recorder {
    fn move_to(&mut self, _x: f32, y: f32) {
        self.contours += 1;
        self.point(y);
    }
    fn line_to(&mut self, _x: f32, y: f32) {
        self.point(y);
    }
    fn quad_to(&mut self, _cx: f32, _cy: f32, _x: f32, y: f32) {
        self.curves += 1;
        self.point(y);
    }
    fn curve_to(&mut self, _a: f32, _b: f32, _c: f32, _d: f32, _x: f32, y: f32) {
        self.curves += 1;
        self.point(y);
    }
    fn close(&mut self) {}
}

#[test]
fn outlines_are_drawn_in_font_units() {
    // Heights of "H" from fontTools' bounds pen.
    for (face, height) in [(lato(), 1433.0), (source_sans(), 656.0)] {
        let outlines = face.outlines();
        let mut h = Recorder::default();
        outlines
            .draw(face.glyph_for_char('H').unwrap(), &mut h)
            .unwrap();
        assert_eq!(h.contours, 1, "{face:?}");
        assert_eq!((h.min_y, h.max_y), (0.0, height), "{face:?}");
        let mut o = Recorder::default();
        outlines
            .draw(face.glyph_for_char('o').unwrap(), &mut o)
            .unwrap();
        assert_eq!(o.contours, 2);
        assert!(o.curves > 0);
        let mut space = Recorder::default();
        outlines
            .draw(face.glyph_for_char(' ').unwrap(), &mut space)
            .unwrap();
        assert_eq!(space.contours, 0);
        assert!(outlines.draw(GlyphId::new(u16::MAX), &mut space).is_err());
    }
}

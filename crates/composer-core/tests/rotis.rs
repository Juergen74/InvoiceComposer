//! Local test with the user's own Rotis fonts (InvoiceTool's
//! `resources/fonts/RotisSemiSansStd.otf` and `RotisSemiSansStd-Bold.otf`).
//! Rotis is a commercial font: it is **never committed**, so this test is
//! ignored by default and needs the folder that holds the two files:
//!
//! ```text
//! INVOICECOMPOSER_ROTIS_DIR=/path/to/InvoiceTool/resources/fonts \
//!     cargo test -p composer-core --test rotis -- --ignored
//! ```
//!
//! It checks no font-specific numbers, only that the faces load (CFF,
//! preview & print embedding is accepted), shape with kerning, set every demo
//! text without a missing glyph, and draw outlines.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};

use composer_core::display::Length;
use composer_core::model::v1::RichText;
use composer_core::text::{
    Alignment, Embedding, FontFace, FontPair, FontSize, OutlineFormat, OutlineSink, Span, wrap,
};

fn rotis_dir() -> PathBuf {
    let Some(dir) = std::env::var_os("INVOICECOMPOSER_ROTIS_DIR") else {
        panic!(
            "set INVOICECOMPOSER_ROTIS_DIR to the folder with RotisSemiSansStd.otf and \
             RotisSemiSansStd-Bold.otf (see the comment at the top of tests/rotis.rs)"
        );
    };
    PathBuf::from(dir)
}

fn load(dir: &Path, name: &str) -> FontFace {
    let bytes = std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    FontFace::from_bytes(bytes).unwrap_or_else(|e| panic!("{name}: {e}"))
}

struct Count(usize);

impl OutlineSink for Count {
    fn move_to(&mut self, _: f32, _: f32) {
        self.0 += 1;
    }
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

#[test]
#[ignore = "needs the user's Rotis fonts: INVOICECOMPOSER_ROTIS_DIR=… cargo test -p composer-core --test rotis -- --ignored"]
fn rotis_faces_work() {
    let dir = rotis_dir();
    let regular = load(&dir, "RotisSemiSansStd.otf");
    let bold = load(&dir, "RotisSemiSansStd-Bold.otf");
    for face in [&regular, &bold] {
        assert_eq!(face.outline_format(), OutlineFormat::Cff, "{face:?}");
        // Rotis allows preview & print embedding, which PDF/A accepts.
        assert_ne!(face.embedding(), Embedding::Editable, "{face:?}");

        // Unkerned single glyphs advance by their hmtx width.
        for character in "HInoaeüß€0123456789".chars() {
            let glyph = face.glyph_for_char(character).unwrap();
            let shaped = face.shape(&character.to_string()).unwrap();
            assert_eq!(
                Some(shaped[0].x_advance),
                face.advance(glyph),
                "{character}"
            );
        }
        // A kerning pair is applied: "T" before "o" moves less than its width.
        let to = face.shape("To").unwrap();
        let t_width = face.advance(to[0].glyph).unwrap();
        assert!(to[0].x_advance < t_width, "no kerning for To in {face:?}");

        let mut count = Count(0);
        let outlines = face.outlines();
        outlines
            .draw(face.glyph_for_char('B').unwrap(), &mut count)
            .unwrap();
        assert!(count.0 >= 2, "{face:?}");
    }

    // Every demo text sets without a missing glyph.
    let fonts = FontPair::new(&regular, &bold);
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo");
    let mut lines = 0;
    for entry in std::fs::read_dir(demo).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let document =
            composer_core::model::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut texts: Vec<&RichText> = document.positions.iter().map(|p| &p.description).collect();
        let t = &document.texts;
        texts.extend(
            [&t.introduction, &t.closing, &t.additional]
                .into_iter()
                .flatten(),
        );
        for text in texts {
            let spans: Vec<Span<'_>> = text
                .runs
                .iter()
                .map(|run| Span {
                    text: &run.text,
                    bold: run.bold,
                })
                .collect();
            let block = wrap(
                &spans,
                fonts,
                FontSize::from_points(10),
                Length::from_um(170_000),
                Alignment::Left,
            )
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            lines += block.lines.len();
        }
    }
    assert!(lines > 50);
}

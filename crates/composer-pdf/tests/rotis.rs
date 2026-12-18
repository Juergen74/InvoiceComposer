//! Spike item 2 with the user's own Rotis fonts (InvoiceTool's
//! `resources/fonts/RotisSemiSansStd.otf` and `RotisSemiSansStd-Bold.otf`,
//! CFF, `fsType` 4 = preview & print). Rotis is a commercial font: it is
//! **never committed**, so this test is ignored by default and needs the
//! folder that holds the two files:
//!
//! ```text
//! INVOICECOMPOSER_ROTIS_DIR=/path/to/InvoiceTool/resources/fonts \
//!     cargo test -p composer-pdf --test rotis -- --ignored
//! ```
//!
//! Add `INVOICECOMPOSER_PDF_OUT=<dir>` to keep the PDF for a viewer. It
//! contains a Rotis subset: do not commit or share it beyond what the font
//! licence allows.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::path::PathBuf;

use common::pdf::{extract_runs, objects};
use common::{
    SAMPLE_TEXT, assert_compliant, expected_runs, factur_x_options, keep, load_font, rect, text,
};
use composer_core::display::{FontSet, LaidOutDocument, Page, Size};
use composer_core::text::{Embedding, FontPair, FontSize, OutlineFormat, Span};

fn rotis_dir() -> PathBuf {
    let Some(dir) = std::env::var_os("INVOICECOMPOSER_ROTIS_DIR") else {
        panic!(
            "set INVOICECOMPOSER_ROTIS_DIR to the folder with RotisSemiSansStd.otf and \
             RotisSemiSansStd-Bold.otf (see the comment at the top of tests/rotis.rs)"
        );
    };
    PathBuf::from(dir)
}

#[test]
#[ignore = "needs the user's Rotis fonts: INVOICECOMPOSER_ROTIS_DIR=… cargo test -p composer-pdf --test rotis -- --ignored"]
fn rotis_is_embedded_as_a_compliant_cff_subset() {
    let dir = rotis_dir();
    let regular = load_font(&dir.join("RotisSemiSansStd.otf"));
    let bold = load_font(&dir.join("RotisSemiSansStd-Bold.otf"));
    for face in [&regular, &bold] {
        assert_eq!(face.outline_format(), OutlineFormat::Cff);
        assert_eq!(face.check_embedding(), Ok(Embedding::PreviewAndPrint));
    }
    let mut fonts = FontSet::default();
    let items = text(
        FontPair::new(&regular, &bold),
        &[Span::bold("Rechnung\n"), Span::regular(SAMPLE_TEXT)],
        FontSize::from_millipoints(10_500),
        rect(20, 20, 170, 60),
        &mut fonts,
        "text",
    );
    let mut page = Page::new(Size::A4);
    page.items = items;
    let mut document = LaidOutDocument::new(vec![page]);
    document.fonts = fonts;
    document.metadata.title = Some("Rotis".to_owned());

    let bytes = common::write(&document, &factur_x_options());
    keep("rotis", &bytes);
    assert_compliant("rotis", &bytes);
    assert_eq!(extract_runs(&bytes), expected_runs(&document));
    let again = common::write(&document, &factur_x_options());
    assert!(bytes == again, "two runs differ");

    let objects = objects(&bytes);
    let programs: Vec<_> = objects
        .values()
        .filter(|o| o.text.contains("/Subtype /CIDFontType0C"))
        .collect();
    assert_eq!(programs.len(), 2, "one CFF program per face");
    for (program, face) in programs.iter().zip([&regular, &bold]) {
        assert!(program.data().len() < face.data().len(), "not subsetted");
    }
}

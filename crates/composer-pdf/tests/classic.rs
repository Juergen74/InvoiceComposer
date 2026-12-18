//! M5 acceptance, end to end: invoice JSON + the Classic theme → layout →
//! PDF/A-3b with the Factur-X attachment, `Compliant` according to
//! StrictPDF, text extractable (no-break spaces included), byte-identical
//! across runs and platforms (guarantee G1).
//!
//! The Classic theme is set in Source Sans 3 here, standing in for Rotis
//! (see `testdata/themes/classic.rs`). The expected files are rewritten with
//! `INVOICECOMPOSER_BLESS=1 cargo test -p composer-pdf --test classic`;
//! `INVOICECOMPOSER_PDF_OUT=<dir>` also writes them there for a viewer.
//! With `INVOICECOMPOSER_ROTIS_DIR` set, the ignored test checks the real
//! Rotis files the same way (never committed).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

#[path = "../../../testdata/themes/classic.rs"]
mod classic;

use std::path::Path;

use common::pdf::extract_runs;
use common::{assert_compliant, factur_x_options, keep, write};
use composer_core::display::{LaidOutDocument, Primitive};
use composer_core::layout::layout;
use composer_core::theme::Theme;

const DEMOS: [&str; 2] = ["domestic", "international"];

fn lay_out(name: &str, theme: &Theme) -> LaidOutDocument {
    layout(&classic::demo(name), theme)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .document
}

#[test]
fn classic_invoices_are_compliant_and_byte_identical() {
    let theme = classic::classic();
    let bless = std::env::var_os("INVOICECOMPOSER_BLESS").is_some();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected");
    for name in DEMOS {
        let document = lay_out(name, &theme);
        let bytes = write(&document, &factur_x_options());
        let again = write(&lay_out(name, &classic::classic()), &factur_x_options());
        assert!(bytes == again, "{name}: two runs differ");
        let file = format!("classic-{name}");
        keep(&file, &bytes);
        assert_compliant(&file, &bytes);
        let path = dir.join(format!("{file}.pdf"));
        if bless {
            std::fs::write(&path, &bytes).unwrap();
        } else {
            let expected = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("{}: {e} (bless to create it)", path.display()));
            assert!(
                bytes == expected,
                "{name}: output differs from {}",
                path.display()
            );
        }
    }
}

#[test]
fn classic_text_is_extracted_as_laid_out() {
    let theme = classic::classic();
    for name in DEMOS {
        let document = lay_out(name, &theme);
        let bytes = write(&document, &factur_x_options());
        let runs = extract_runs(&bytes);
        assert_eq!(runs, common::expected_runs(&document), "{name}");
    }
    let runs = extract_runs(&write(&lay_out("domestic", &theme), &factur_x_options()));
    // Amounts keep their no-break space before the currency (L1).
    assert!(runs.iter().any(|r| r == "2.238,59\u{a0}€"), "{runs:?}");
    assert!(runs.iter().any(|r| r == "á 0,118\u{a0}€"), "{runs:?}");
}

#[test]
fn classic_artwork_is_vector_paths_and_one_image() {
    let document = lay_out("domestic", &classic::classic());
    let count = |element: &str, path: bool| {
        document.pages[0]
            .items
            .iter()
            .filter(|item| item.source.element == element)
            .filter(|item| matches!(item.primitive, Primitive::Path { .. }) == path)
            .count()
    };
    assert!(count("logo", true) > 50);
    assert_eq!(count("logo", false), 0);
    assert!(count("sidebar", true) > 10);
    assert_eq!(
        document.images.len(),
        1,
        "only the cursor's shadow is a raster image"
    );
}

#[test]
#[ignore = "needs the Rotis files: INVOICECOMPOSER_ROTIS_DIR=<folder>"]
fn classic_with_rotis_is_compliant() {
    let theme = classic::classic_with_rotis().expect("INVOICECOMPOSER_ROTIS_DIR is not set");
    for name in DEMOS {
        let bytes = write(&lay_out(name, &theme), &factur_x_options());
        keep(&format!("classic-{name}-rotis"), &bytes);
        assert_compliant(name, &bytes);
    }
}

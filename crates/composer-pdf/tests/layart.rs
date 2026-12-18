//! M5 acceptance, end to end: invoice JSON + the LayArt theme → layout →
//! PDF/A-3b with the Factur-X attachment, `Compliant` according to
//! StrictPDF, text extractable (no-break spaces included), byte-identical
//! across runs and platforms (guarantee G1).
//!
//! The LayArt theme is set in Source Sans 3 here, standing in for Rotis
//! (see `testdata/themes/layart.rs`). The expected files are rewritten with
//! `INVOICECOMPOSER_BLESS=1 cargo test -p composer-pdf --test layart`;
//! `INVOICECOMPOSER_PDF_OUT=<dir>` also writes them there for a viewer.
//! With `INVOICECOMPOSER_ROTIS_DIR` set, the ignored test checks the real
//! Rotis files the same way (never committed).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

#[path = "../../../testdata/themes/layart.rs"]
mod layart;

use std::path::Path;

use common::pdf::extract_runs;
use common::{assert_compliant, factur_x_options, keep, write};
use composer_core::display::{LaidOutDocument, Primitive};
use composer_core::layout::layout;
use composer_core::theme::Theme;

const DEMOS: [&str; 2] = ["domestic", "international"];

fn lay_out(name: &str, theme: &Theme) -> LaidOutDocument {
    layout(&layart::demo(name), theme)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .document
}

#[test]
fn layart_invoices_are_compliant_and_byte_identical() {
    let theme = layart::layart();
    let bless = std::env::var_os("INVOICECOMPOSER_BLESS").is_some();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected");
    for name in DEMOS {
        let document = lay_out(name, &theme);
        let bytes = write(&document, &factur_x_options());
        let again = write(&lay_out(name, &layart::layart()), &factur_x_options());
        assert!(bytes == again, "{name}: two runs differ");
        let file = format!("layart-{name}");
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
fn layart_text_is_extracted_as_laid_out() {
    let theme = layart::layart();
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
fn layart_artwork_is_vector_paths_and_one_embedded_image() {
    let document = lay_out("domestic", &layart::layart());
    let count = |element: &str, path: bool| {
        document.pages[0]
            .items
            .iter()
            .filter(|item| item.source.element == element)
            .filter(|item| matches!(item.primitive, Primitive::Path { .. }) == path)
            .count()
    };
    // Jonny's own files, as Affinity exports them (M7): the logo with
    // the cursor's shadow as a PNG inside the SVG, the services as outlines.
    assert!(count("logo", true) > 50);
    assert_eq!(count("logo", false), 1, "the cursor's shadow");
    assert!(count("services", true) > 50);
    assert_eq!(count("services", false), 0);
    assert_eq!(document.images.len(), 1);
}

#[test]
#[ignore = "needs the Rotis files: INVOICECOMPOSER_ROTIS_DIR=<folder>"]
fn layart_with_rotis_is_compliant() {
    let theme = layart::layart_with_rotis().expect("INVOICECOMPOSER_ROTIS_DIR is not set");
    for name in DEMOS {
        let bytes = write(&lay_out(name, &theme), &factur_x_options());
        keep(&format!("layart-{name}-rotis"), &bytes);
        assert_compliant(name, &bytes);
    }
}

//! M6 acceptance, end to end: every demo document with every bundled theme
//! (LayArt, Classic, Modern) → paginated layout → one PDF/A-3b with the
//! Factur-X attachment. Every page of every file is checked by StrictPDF
//! (`Compliant`), the PDF has the layout's pages, the text extracts as laid
//! out, and two runs are byte-identical (guarantee G1). Two multi-page
//! files are also kept as golden PDFs (`tests/expected/pages-*.pdf`;
//! `INVOICECOMPOSER_BLESS=1` rewrites them, `INVOICECOMPOSER_PDF_OUT=<dir>`
//! writes every file there for a viewer).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

#[path = "../../../testdata/themes/bundled.rs"]
mod bundled;

use std::path::Path;

use bundled::{DEMOS, THEMES, demo, theme};
use common::pdf::{extract_runs, objects};
use common::{assert_compliant, factur_x_options, keep, write};
use composer_core::layout::layout;

#[test]
fn every_demo_with_every_theme_is_compliant_on_every_page() {
    for theme_name in THEMES {
        let loaded = theme(theme_name);
        for name in DEMOS {
            let at = format!("{theme_name}-{name}");
            let document = layout(&demo(name), &loaded)
                .unwrap_or_else(|e| panic!("{at}: {e}"))
                .document;
            let bytes = write(&document, &factur_x_options());
            keep(&at, &bytes);
            assert_compliant(&at, &bytes);
            let pages = objects(&bytes)
                .values()
                .filter(|object| object.value("Type").as_deref() == Some("/Page"))
                .count();
            assert_eq!(pages, document.pages.len(), "{at}");
            assert_eq!(
                extract_runs(&bytes),
                common::expected_runs(&document),
                "{at}"
            );
            let again = layout(&demo(name), &theme(theme_name)).unwrap().document;
            assert!(
                bytes == write(&again, &factur_x_options()),
                "{at}: two runs differ"
            );
        }
    }
}

#[test]
fn multi_page_invoices_are_byte_identical() {
    let bless = std::env::var_os("INVOICECOMPOSER_BLESS").is_some();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected");
    for (theme_name, name) in [("classic", "sixty-positions"), ("layart", "mixed-tax")] {
        let document = layout(&demo(name), &theme(theme_name)).unwrap().document;
        assert!(document.pages.len() > 1);
        let bytes = write(&document, &factur_x_options());
        let path = dir.join(format!("pages-{theme_name}-{name}.pdf"));
        if bless {
            std::fs::write(&path, &bytes).unwrap();
            continue;
        }
        let expected = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{}: {e} (bless to create it)", path.display()));
        assert!(
            bytes == expected,
            "{theme_name}-{name}: differs from {}",
            path.display()
        );
    }
}

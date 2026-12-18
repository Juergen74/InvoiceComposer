//! Fixtures for the M3 spike and exporter tests: the shared display lists
//! (`testdata/display/fixtures.rs`, one per spike item plus a combined
//! invoice-like page) with the PDF options they are written with, the
//! Factur-X attachment (`tests/assets`) and PDF helpers.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod pdf;

#[path = "../../../../testdata/display/fixtures.rs"]
mod display_fixtures;
pub use display_fixtures::*;

use std::path::{Path, PathBuf};

use composer_core::display::{LaidOutDocument, Primitive};
use composer_core::model::Date;
use composer_pdf::{
    AssociatedFile, FacturXDocumentType, PdfOptions, Timestamp, XmpExtension, write_pdf,
};

pub fn factur_x_xml() -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets/factur-x.xml");
    std::fs::read(path).unwrap()
}

pub fn timestamp() -> Timestamp {
    Timestamp::utc(Date::parse("2026-12-18").unwrap(), 12, 30, 0).unwrap()
}

/// The options InvoiceTool passes for a Factur-X EN 16931 invoice.
pub fn factur_x_options() -> PdfOptions {
    let mut options = PdfOptions::default();
    options.attachment = Some(AssociatedFile::factur_x(factur_x_xml(), timestamp()));
    options.xmp_extension = Some(XmpExtension::FacturX {
        document_type: FacturXDocumentType::Invoice,
        version: "1.0".to_owned(),
        conformance_level: "EN 16931".to_owned(),
    });
    options.timestamp = Some(timestamp());
    options
}

/// Every fixture with the options it is written with.
pub fn fixtures() -> Vec<(&'static str, LaidOutDocument, PdfOptions)> {
    let mut dated = PdfOptions::default();
    dated.timestamp = Some(timestamp());
    vec![
        ("truetype", truetype(), dated.clone()),
        ("cff", cff(), dated.clone()),
        ("png", png(), dated.clone()),
        ("paths", paths(), PdfOptions::default()),
        ("two-pages", two_pages(), dated.clone()),
        ("combined", combined(), factur_x_options()),
        ("nbsp", nbsp(), dated),
    ]
}

pub fn write(document: &LaidOutDocument, options: &PdfOptions) -> Vec<u8> {
    write_pdf(document, options).unwrap_or_else(|e| panic!("{e}"))
}

/// Asserts a StrictPDF `Compliant` verdict, listing the findings otherwise.
pub fn assert_compliant(name: &str, bytes: &[u8]) {
    let report = strictpdf::validate_pdfa3b(bytes);
    if !report.is_compliant() {
        let findings: Vec<String> = report.findings.iter().map(|f| f.to_string()).collect();
        panic!(
            "{name}: StrictPDF says {}\n{}",
            report.status,
            findings.join("\n")
        );
    }
}

/// Writes `bytes` to `$INVOICECOMPOSER_PDF_OUT/<name>.pdf` when that
/// variable is set, for looking at the files in a viewer.
pub fn keep(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("INVOICECOMPOSER_PDF_OUT") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.pdf")), bytes).unwrap();
    }
}

/// The plain text of the glyph runs of a document, line by line (one line
/// per run), as a reader of the PDF should extract it.
pub fn expected_runs(document: &LaidOutDocument) -> Vec<String> {
    let mut runs = Vec::new();
    for page in &document.pages {
        for item in &page.items {
            if let Primitive::GlyphRun { glyphs, .. } = &item.primitive {
                runs.push(glyphs.iter().map(|g| g.text.as_str()).collect());
            }
        }
    }
    runs
}

//! Documents to preview a theme with: the demo invoices that ship with
//! InvoiceComposer, or an invoice exported by InvoiceTool as a print
//! document in its JSON form (`docs/INTEGRATION.md` §6).

use std::io::Read;
use std::path::Path;

use invoicecomposer::{PrintDocument, TotalRole};

use crate::StudioError;

/// Largest document file read, in bytes.
pub const MAX_DOCUMENT_BYTES: u64 = 16 << 20;

/// The demo documents: name and JSON.
pub const DEMOS: [(&str, &str); 8] = [
    ("domestic", include_str!("../../../demo/domestic.json")),
    (
        "international",
        include_str!("../../../demo/international.json"),
    ),
    (
        "single-position",
        include_str!("../../../demo/single-position.json"),
    ),
    (
        "twelve-positions",
        include_str!("../../../demo/twelve-positions.json"),
    ),
    (
        "sixty-positions",
        include_str!("../../../demo/sixty-positions.json"),
    ),
    (
        "many-positions",
        include_str!("../../../demo/many-positions.json"),
    ),
    ("mixed-tax", include_str!("../../../demo/mixed-tax.json")),
    ("long-texts", include_str!("../../../demo/long-texts.json")),
];

/// The demo that has a side image.
const WITH_SIDE_IMAGE: &str = "single-position";

/// A demo document by name, as InvoiceTool would send it. All of them show
/// the sample side image, so that its place in the theme is visible with
/// each (only one of the files has it), and none has the amount still to
/// pay, which InvoiceTool does not send.
pub fn demo(name: &str) -> Result<PrintDocument, StudioError> {
    let mut document = parse_demo(name)?;
    if document.images.side_image.is_none() {
        document.images.side_image = parse_demo(WITH_SIDE_IMAGE)?.images.side_image;
    }
    document.totals.retain(|line| line.role != TotalRole::Due);
    Ok(document)
}

fn parse_demo(name: &str) -> Result<PrintDocument, StudioError> {
    let (_, json) = DEMOS
        .iter()
        .find(|(demo, _)| *demo == name)
        .ok_or_else(|| StudioError::Refused(format!("no demo document `{name}`")))?;
    Ok(invoicecomposer::parse_document(json)?)
}

/// Reads a document file (an InvoiceTool JSON export), validated.
pub fn load(path: &Path) -> Result<PrintDocument, StudioError> {
    let io = |error: std::io::Error| StudioError::io(path, &error);
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(io)?
        .take(MAX_DOCUMENT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err(StudioError::Refused(format!(
            "{} is larger than {MAX_DOCUMENT_BYTES} bytes",
            path.display()
        )));
    }
    let json = String::from_utf8(bytes).map_err(|_| StudioError::Io {
        path: path.display().to_string(),
        message: "not UTF-8 text".into(),
    })?;
    Ok(invoicecomposer::parse_document(&json)?)
}

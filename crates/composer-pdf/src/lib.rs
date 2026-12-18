//! Display list → PDF/A-3b bytes (`docs/ARCHITECTURE.md` §8). **No stability
//! promise**: use the `invoicecomposer` facade.
//!
//! Writes PDF/A-3b with `pdf-writer` (chosen in the M3 spike, see
//! `docs/M3_PDF_BACKEND_DECISION.md`): CID fonts subsetted with `subsetter`,
//! `ToUnicode` maps, Flate images with soft masks, vector paths, an sRGB
//! output intent, a hand-written XMP packet with the Factur-X extension
//! schema, and the associated XML file. Conformance is not claimed by the
//! writer; the tests verify every generated file with StrictPDF.
//!
//! Output is byte-identical for identical input on every platform
//! (guarantee G1): fixed object order, quantised numbers, caller-supplied
//! dates, content-derived `/ID` and subset tags, and a fixed compression
//! level of the pure-Rust `miniz_oxide`.
//!
//! Must not depend on `composer-raster` or any GUI crate (`tools/layer-check`).

mod content;
mod font;
mod hash;
mod image;
mod units;
mod writer;
mod xmp;

use std::fmt;

use composer_core::display::{FontId, ImageId, LaidOutDocument};
use composer_core::model::Date;

/// Options for writing a PDF.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct PdfOptions {
    /// The associated file (the Factur-X XML), if any.
    pub attachment: Option<AssociatedFile>,
    /// The XMP extension schema for the attachment, if any.
    pub xmp_extension: Option<XmpExtension>,
    /// Creation and modification time written to XMP and Info. Supplied by
    /// the caller so output is reproducible (guarantee G1); `None` writes none.
    pub timestamp: Option<Timestamp>,
}

/// A file embedded as a PDF/A-3 associated file.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AssociatedFile {
    /// File name, e.g. `factur-x.xml`.
    pub file_name: String,
    /// MIME type, e.g. `text/xml`.
    pub mime_type: String,
    /// The `/AFRelationship`.
    pub relationship: AfRelationship,
    /// Optional `/Desc`.
    pub description: Option<String>,
    /// The bytes, embedded unchanged.
    pub data: Vec<u8>,
    /// `/ModDate`, supplied by the caller for determinism.
    pub modified: Timestamp,
}

impl AssociatedFile {
    /// The Factur-X/ZUGFeRD XML as InvoiceTool embeds it today:
    /// `factur-x.xml`, `text/xml`, `/AFRelationship /Alternative`.
    pub fn factur_x(xml: Vec<u8>, modified: Timestamp) -> Self {
        Self {
            file_name: "factur-x.xml".to_owned(),
            mime_type: "text/xml".to_owned(),
            relationship: AfRelationship::Alternative,
            description: None,
            data: xml,
            modified,
        }
    }
}

/// PDF/A-3 `/AFRelationship` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AfRelationship {
    /// `/Source`
    Source,
    /// `/Data`
    Data,
    /// `/Alternative` (Factur-X)
    Alternative,
    /// `/Supplement`
    Supplement,
    /// `/Unspecified`
    Unspecified,
}

/// An XMP extension schema describing the attachment. The values are passed
/// in, so InvoiceComposer does not hard-code an e-invoice profile; it owns the
/// correct form of the schema description.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum XmpExtension {
    /// The Factur-X `fx:` properties.
    FacturX {
        /// `fx:DocumentType`.
        document_type: FacturXDocumentType,
        /// `fx:Version`, e.g. `1.0`.
        version: String,
        /// `fx:ConformanceLevel`, e.g. `EN 16931`.
        conformance_level: String,
    },
}

/// `fx:DocumentType` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FacturXDocumentType {
    /// `INVOICE`
    Invoice,
    /// `ORDER`
    Order,
    /// `ORDER_RESPONSE`
    OrderResponse,
    /// `ORDER_CHANGE`
    OrderChange,
}

/// A UTC point in time with second precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    date: Date,
    hour: u8,
    minute: u8,
    second: u8,
}

impl Timestamp {
    /// A UTC time; `None` if hour, minute or second is out of range.
    pub fn utc(date: Date, hour: u8, minute: u8, second: u8) -> Option<Self> {
        (hour < 24 && minute < 60 && second < 60).then_some(Self {
            date,
            hour,
            minute,
            second,
        })
    }

    /// The date.
    pub fn date(self) -> Date {
        self.date
    }

    /// Hour, minute and second.
    pub fn time(self) -> (u8, u8, u8) {
        (self.hour, self.minute, self.second)
    }
}

/// Writes the display list as PDF/A-3b.
///
/// Every face is checked for its embedding permission again before it is
/// embedded. The same document and options always give the same bytes.
pub fn write_pdf(document: &LaidOutDocument, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    writer::write(document, options)
}

/// Why a PDF could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PdfError {
    /// The document has no pages.
    NoPages,
    /// A glyph run refers to a font that is not in the document's font set.
    UnknownFont(FontId),
    /// An image item refers to an image that is not in the document's image
    /// set.
    UnknownImage(ImageId),
    /// A font cannot be embedded: its licence forbids it, a glyph does not
    /// exist, or subsetting failed.
    Font {
        /// The font's PostScript name (or family name).
        font: String,
        /// What went wrong.
        message: String,
    },
    /// A path does not start with a move.
    InvalidPath {
        /// The theme element it came from.
        element: String,
    },
    /// A primitive this writer does not know (added to the display list
    /// after this writer was built).
    UnsupportedPrimitive {
        /// The theme element it came from.
        element: String,
    },
    /// The attachment or its XMP extension is not usable.
    InvalidAttachment {
        /// What is wrong.
        reason: String,
    },
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPages => f.write_str("the document has no pages"),
            Self::UnknownFont(id) => write!(f, "font {} is not in the font set", id.index()),
            Self::UnknownImage(id) => write!(f, "image {} is not in the image set", id.index()),
            Self::Font { font, message } => write!(f, "font {font}: {message}"),
            Self::InvalidPath { element } => {
                write!(f, "path of element {element} does not start with a move")
            }
            Self::UnsupportedPrimitive { element } => write!(
                f,
                "element {element} uses a primitive the PDF writer does not support"
            ),
            Self::InvalidAttachment { reason } => write!(f, "attachment: {reason}"),
        }
    }
}

/// Zlib-compresses with a fixed level (pure Rust, identical everywhere).
fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

impl std::error::Error for PdfError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_without_pages_is_an_error() {
        let error = write_pdf(&LaidOutDocument::default(), &PdfOptions::default()).unwrap_err();
        assert_eq!(error, PdfError::NoPages);
    }

    #[test]
    fn timestamps_are_checked() {
        let date = Date::parse("2026-12-18").unwrap();
        assert!(Timestamp::utc(date, 23, 59, 59).is_some());
        assert!(Timestamp::utc(date, 24, 0, 0).is_none());
        let file =
            AssociatedFile::factur_x(b"<x/>".to_vec(), Timestamp::utc(date, 12, 0, 0).unwrap());
        assert_eq!(file.relationship, AfRelationship::Alternative);
        assert_eq!(file.file_name, "factur-x.xml");
    }
}

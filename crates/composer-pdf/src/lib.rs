//! Display list → PDF/A-3b bytes (`docs/ARCHITECTURE.md` §8). **No stability
//! promise**: use the `invoicecomposer` facade.
//!
//! M1 defines the option types the caller passes (attachment, Factur-X XMP
//! extension, timestamps) and the signature of [`write_pdf`], which returns
//! [`PdfError::NotImplemented`] until M3. The PDF library (`pdf-writer`, or
//! `krilla` as the alternative) is chosen by the M3 spike.
//!
//! Must not depend on `composer-raster` or any GUI crate (`tools/layer-check`).

use std::fmt;

use composer_core::NotImplemented;
use composer_core::display::LaidOutDocument;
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

/// Writes the display list as PDF/A-3b. Implemented in M3.
pub fn write_pdf(document: &LaidOutDocument, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    let _ = (document, options);
    Err(PdfError::NotImplemented(NotImplemented::new(
        "PDF writing",
        "M3",
    )))
}

/// Why a PDF could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PdfError {
    /// PDF writing is not implemented yet.
    NotImplemented(NotImplemented),
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented(missing) => missing.fmt(f),
        }
    }
}

impl std::error::Error for PdfError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_pdf_is_a_typed_not_implemented_error() {
        let error = write_pdf(&LaidOutDocument::default(), &PdfOptions::default()).unwrap_err();
        assert_eq!(
            error,
            PdfError::NotImplemented(NotImplemented::new("PDF writing", "M3"))
        );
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

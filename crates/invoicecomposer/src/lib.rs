//! InvoiceComposer: turns invoice data from InvoiceTool and a theme folder
//! into a PDF/A-3b invoice with an embedded XML attachment, and into pixel
//! previews of the same layout.
//!
//! This crate is the **only stable API**; the `composer-*` crates behind it
//! carry no stability promise.
//!
//! # Status (milestone M4)
//!
//! Available now:
//! - the versioned integration model ([`model::v1`], re-exported at the crate
//!   root) with its JSON form: [`parse_document`], [`document_to_json`],
//!   [`validate_document`];
//! - the display-list data types ([`display`]), including shaped text
//!   ([`display::Primitive::GlyphRun`]), vector paths and PNG images
//!   ([`display::RasterImage`]);
//! - font loading with the embedding-permission check ([`text::FontFace`]);
//! - [`write_pdf`]: a display list as PDF/A-3b with the Factur-X XML
//!   attachment ([`AssociatedFile`], [`XmpExtension`]), byte-identical for
//!   identical input;
//! - [`render_page`] / [`render_page_with`]: the same display list as RGBA
//!   pixels, with inspection overlays ([`RenderOptions`]), and [`hit_test`]
//!   from a point back to the element and data it shows. The preview draws
//!   the glyphs and primitives the PDF writer writes; it never lays out or
//!   shapes text itself. Within the pixel tolerance of guarantee G3
//!   ([`tolerance::G3`]) on every platform;
//! - the final signatures of [`layout`] and [`compose_pdf`], which return a
//!   typed "not implemented" error until M5. Nothing panics.
//!
//! # Calculation contract
//!
//! InvoiceTool supplies final, calculated and rounded display amounts.
//! InvoiceComposer never performs monetary arithmetic and never rounds:
//! [`Decimal`] has no arithmetic operations (`docs/INTEGRATION.md` §4.3).
//!
//! ```
//! let json = include_str!("../../../demo/domestic.json");
//! let document = invoicecomposer::parse_document(json).unwrap();
//! assert_eq!(document.info.number, "26120007");
//! assert_eq!(invoicecomposer::document_to_json(&document).unwrap(), json);
//! ```

use std::fmt;

/// The integration model, by version. The crate root re-exports the current
/// version.
pub mod model {
    pub use composer_core::model::v1;
    pub use composer_core::model::{
        CountryCode, CurrencyCode, Date, Decimal, DocumentError, LanguageTag, OtherTaxCode,
        TaxCategory, ValueError, ValueKind, limits,
    };
}

/// The display list: pages of positioned primitives shared by the PDF
/// writer and the preview.
pub mod display {
    pub use composer_core::display::{
        DocumentMetadata, Fill, FillRule, FontId, FontSet, FontSize, GlyphId, ImageColor, ImageId,
        ImageSet, Item, LaidOutDocument, Length, Page, PathSegment, Point, PositionedGlyph,
        Primitive, RasterImage, Rect, Rgb, Size, SourceTag, Stroke,
    };
    pub use composer_core::image::ImageError;
}

/// Fonts and text: loading a font file with its embedding permission, and
/// the errors and warnings of setting text. Themes (M5) load their fonts
/// through this.
pub mod text {
    pub use composer_core::text::{
        Embedding, EmbeddingRestriction, FontError, FontFace, OutlineFormat, TextError, TextWarning,
    };
}

pub use composer_core::NotImplemented;
pub use composer_core::layout::LayoutError;
pub use composer_core::model::v1::{
    Address, Adjustment, BankAccount, Contacts, CustomField, DocumentKind, FooterEntry,
    InvoiceDocument, InvoiceInfo, Party, Payment, Position, RenderStatus, RichText, ServiceDate,
    ServicePeriod, TaxId, TaxIdKind, TextRun, Texts, Totals, VatLine,
};
pub use composer_core::model::{
    CountryCode, CurrencyCode, Date, Decimal, DocumentError, LanguageTag, OtherTaxCode,
    TaxCategory, ValueError, ValueKind,
};
pub use composer_core::theme::{Theme, ThemeError};
pub use composer_pdf::{
    AfRelationship, AssociatedFile, FacturXDocumentType, PdfError, PdfOptions, Timestamp,
    XmpExtension,
};
pub use composer_raster::{Margins, Overlays, RasterError, RenderOptions, RgbaImage};

/// Comparing renderings within a pixel tolerance: guarantee G3 for previews
/// across platforms. For tests of applications that show the preview.
pub mod tolerance {
    pub use composer_raster::tolerance::{Comparison, G3, Tolerance, check, compare};
}

use display::{LaidOutDocument, SourceTag};

/// Parses and validates a document from its JSON form (any supported model
/// version; converted to the current one).
pub fn parse_document(json: &str) -> Result<InvoiceDocument, DocumentError> {
    composer_core::model::from_json(json)
}

/// Validates a document and returns its canonical JSON form. Parsing that
/// text and writing it again gives the same bytes.
pub fn document_to_json(document: &InvoiceDocument) -> Result<String, DocumentError> {
    composer_core::model::to_json(document)
}

/// Checks the structure of a document built in code (`docs/INTEGRATION.md`
/// §4.4). Does not check that amounts add up.
pub fn validate_document(document: &InvoiceDocument) -> Result<(), DocumentError> {
    composer_core::model::v1::validate(document)
}

/// Validates the document and lays it out with the theme. Layout arrives in M5.
pub fn layout(document: &InvoiceDocument, theme: &Theme) -> Result<LaidOutDocument, ComposeError> {
    validate_document(document)?;
    Ok(composer_core::layout::layout(document, theme)?)
}

/// Validates, lays out and writes a PDF/A-3b in memory. Layout arrives in M5;
/// until then this returns the layout's "not implemented" error.
pub fn compose_pdf(
    document: &InvoiceDocument,
    theme: &Theme,
    options: &PdfOptions,
) -> Result<Vec<u8>, ComposeError> {
    let laid_out = layout(document, theme)?;
    Ok(write_pdf(&laid_out, options)?)
}

/// Writes an already laid-out document as PDF/A-3b (see
/// [`composer_pdf::write_pdf`]).
pub fn write_pdf(laid_out: &LaidOutDocument, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    composer_pdf::write_pdf(laid_out, options)
}

/// Draws one page at `px_per_mm` pixels per millimetre (150 dpi ≈ 5.906),
/// white paper, no overlays. A4 at 150 dpi is 1240 × 1754 pixels.
pub fn render_page(
    laid_out: &LaidOutDocument,
    page: usize,
    px_per_mm: f32,
) -> Result<RgbaImage, RasterError> {
    composer_raster::render_page(laid_out, page, px_per_mm)
}

/// Draws one page with the scale and inspection overlays of `options`.
pub fn render_page_with(
    laid_out: &LaidOutDocument,
    page: usize,
    options: &RenderOptions,
) -> Result<RgbaImage, RasterError> {
    composer_raster::render_page_with(laid_out, page, options)
}

/// The source tags at a point of a page (millimetres from the top left),
/// topmost first, each once (see [`composer_raster::hit_test`]).
pub fn hit_test(
    laid_out: &LaidOutDocument,
    page: usize,
    x_mm: f32,
    y_mm: f32,
) -> Result<Vec<SourceTag>, RasterError> {
    composer_raster::hit_test(laid_out, page, x_mm, y_mm)
}

/// Why composing failed, by stage.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ComposeError {
    /// The document is invalid.
    Document(DocumentError),
    /// The theme could not be loaded or resolved.
    Theme(ThemeError),
    /// The document could not be laid out (e.g. overflow).
    Layout(LayoutError),
    /// The PDF could not be written.
    Pdf(PdfError),
}

impl fmt::Display for ComposeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => write!(f, "invalid document: {error}"),
            Self::Theme(error) => write!(f, "theme: {error}"),
            Self::Layout(error) => write!(f, "layout: {error}"),
            Self::Pdf(error) => write!(f, "PDF: {error}"),
        }
    }
}

impl std::error::Error for ComposeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Document(error) => Some(error),
            Self::Theme(error) => Some(error),
            Self::Layout(error) => Some(error),
            Self::Pdf(error) => Some(error),
        }
    }
}

impl From<DocumentError> for ComposeError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<ThemeError> for ComposeError {
    fn from(error: ThemeError) -> Self {
        Self::Theme(error)
    }
}

impl From<LayoutError> for ComposeError {
    fn from(error: LayoutError) -> Self {
        Self::Layout(error)
    }
}

impl From<PdfError> for ComposeError {
    fn from(error: PdfError) -> Self {
        Self::Pdf(error)
    }
}

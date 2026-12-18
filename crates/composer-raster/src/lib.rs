//! Display list → RGBA pixels and hit testing (`docs/ARCHITECTURE.md` §7).
//! **No stability promise**: use the `invoicecomposer` facade.
//!
//! M1 defines the signatures; [`render_page`] and [`hit_test`] return
//! [`RasterError::NotImplemented`] until M4.
//!
//! Must not depend on `composer-pdf` or any GUI crate (`tools/layer-check`).

use std::fmt;

use composer_core::NotImplemented;
use composer_core::display::{LaidOutDocument, SourceTag};

/// An RGBA8 image, rows top to bottom, not premultiplied.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

/// Draws one page at `px_per_mm` pixels per millimetre. Implemented in M4.
pub fn render_page(
    document: &LaidOutDocument,
    page: usize,
    px_per_mm: f32,
) -> Result<RgbaImage, RasterError> {
    let _ = (document, page, px_per_mm);
    Err(RasterError::NotImplemented(NotImplemented::new(
        "raster preview",
        "M4",
    )))
}

/// The source tags of the items at a point of a page, topmost first.
/// Implemented in M4.
pub fn hit_test(
    document: &LaidOutDocument,
    page: usize,
    x_mm: f32,
    y_mm: f32,
) -> Result<Vec<SourceTag>, RasterError> {
    let _ = (document, page, x_mm, y_mm);
    Err(RasterError::NotImplemented(NotImplemented::new(
        "hit testing",
        "M4",
    )))
}

/// Why a page could not be rendered or queried.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RasterError {
    /// Not implemented yet.
    NotImplemented(NotImplemented),
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented(missing) => missing.fmt(f),
        }
    }
}

impl std::error::Error for RasterError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stubs_return_typed_not_implemented_errors() {
        let document = LaidOutDocument::default();
        assert!(matches!(
            render_page(&document, 0, 5.9),
            Err(RasterError::NotImplemented(_))
        ));
        assert!(matches!(
            hit_test(&document, 0, 10.0, 10.0),
            Err(RasterError::NotImplemented(_))
        ));
    }
}

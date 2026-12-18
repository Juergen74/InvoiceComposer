//! The layout engine (`docs/ARCHITECTURE.md` §2.3). Placeholder until M5,
//! except [`text`], which turns set text into glyph runs (M2).

pub mod text;

use std::fmt;

use crate::NotImplemented;
use crate::display::LaidOutDocument;
use crate::model::v1::InvoiceDocument;
use crate::theme::Theme;

/// Lays out a document with a theme. Implemented in M5.
pub fn layout(document: &InvoiceDocument, theme: &Theme) -> Result<LaidOutDocument, LayoutError> {
    let _ = (document, theme);
    Err(LayoutError::NotImplemented(NotImplemented::new(
        "layout", "M5",
    )))
}

/// Why a document could not be laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutError {
    /// Layout is not implemented yet.
    NotImplemented(NotImplemented),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented(missing) => missing.fmt(f),
        }
    }
}

impl std::error::Error for LayoutError {}

//! InvoiceComposer internals. **No stability promise**: use the
//! `invoicecomposer` facade crate, the only public API.
//!
//! Modules import one way only (`docs/ARCHITECTURE.md` §3):
//! `model` ← `theme` ← `layout` → `display`, with `text` (fonts, shaping,
//! line breaking) below `theme`, `layout` and `display`, and `geometry` (the
//! length unit) below everything. `model`, `text` and `geometry` import no
//! sibling module except `geometry`; `display` uses `model`, `text` and
//! `geometry` types only. This is checked by `tools/layer-check`.
//!
//! M1 contains the integration model with its JSON form and validation, and
//! the display-list data types. M2 adds `text` and the `GlyphRun` primitive.
//! M3 adds `image` (PNG decoding) and the `Path` and `Image` primitives.
//! `theme` and `layout` are placeholders that return [`NotImplemented`]
//! errors until M5; only `layout::text` (set text → glyph runs) exists.

pub mod display;
pub mod geometry;
pub mod image;
pub mod layout;
pub mod model;
pub mod text;
pub mod theme;

use std::fmt;

/// A capability that a later milestone implements.
///
/// Returned instead of panicking (no `todo!()`), so callers can already be
/// written against the final signatures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NotImplemented {
    /// What is missing, e.g. `"layout"`.
    pub feature: &'static str,
    /// The milestone that adds it, e.g. `"M5"`.
    pub milestone: &'static str,
}

impl NotImplemented {
    /// A missing capability.
    pub const fn new(feature: &'static str, milestone: &'static str) -> Self {
        Self { feature, milestone }
    }
}

impl fmt::Display for NotImplemented {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} is not implemented yet (planned for milestone {})",
            self.feature, self.milestone
        )
    }
}

impl std::error::Error for NotImplemented {}

//! InvoiceComposer internals. **No stability promise**: use the
//! `invoicecomposer` facade crate, the only public API.
//!
//! Modules import one way only (`docs/ARCHITECTURE.md` §3):
//! `model` ← `theme` ← `layout` → `display`. `model` and `display` import no
//! sibling module except that `display` uses `model` value types; this is
//! checked by `tools/layer-check`.
//!
//! M1 contains the integration model with its JSON form and validation, and
//! the display-list data types. `theme` and `layout` are placeholders that
//! return [`NotImplemented`] errors until M5.

pub mod display;
pub mod layout;
pub mod model;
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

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
//! `model` is the print document with its JSON form and validation, `theme`
//! the theme folders (JSON, fonts, PNG and SVG), `layout` turns both into the
//! display list of `display`.

pub mod display;
pub mod geometry;
pub mod image;
pub mod layout;
pub mod model;
pub mod text;
pub mod theme;

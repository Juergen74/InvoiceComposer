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
//! M5 adds `theme` (theme folders: JSON, fonts, PNG and SVG assets) and
//! `layout` (document + theme → display list).

pub mod display;
pub mod geometry;
pub mod image;
pub mod layout;
pub mod model;
pub mod text;
pub mod theme;

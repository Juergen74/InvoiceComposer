//! The themes that ship with InvoiceComposer (`themes/`), and the demo
//! documents (`demo/`), for tests.
//!
//! Classic and Modern ship their fonts (SIL Open Font License); LayArt
//! names Rotis, which the user supplies: tests use the stand-ins of
//! `layart.rs`.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use composer_core::theme::{Theme, ThemeOptions};

#[path = "layart.rs"]
pub mod layart;

pub use layart::{demo, workspace_dir};

/// The bundled themes, by folder name.
pub const THEMES: [&str; 3] = ["layart", "classic", "modern"];

/// Every valid demo document, by file name without `.json`.
pub const DEMOS: [&str; 8] = [
    "domestic",
    "international",
    "long-texts",
    "many-positions",
    "mixed-tax",
    "single-position",
    "twelve-positions",
    "sixty-positions",
];

/// A bundled theme (LayArt with the stand-in fonts).
pub fn theme(name: &str) -> Theme {
    if name == "layart" {
        return layart::layart();
    }
    let dir = workspace_dir().join("themes").join(name);
    Theme::load_with(&dir, &ThemeOptions::new()).unwrap_or_else(|e| panic!("{name}: {e}"))
}

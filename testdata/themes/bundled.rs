//! The themes that ship with InvoiceComposer (`themes/`), and the demo
//! documents (`demo/`), for tests.
//!
//! Classic and Modern ship their fonts (SIL Open Font License).

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};

use composer_core::model::v1::InvoiceDocument;
use composer_core::theme::{Theme, ThemeOptions};

/// The bundled themes, by folder name.
pub const THEMES: [&str; 2] = ["classic", "modern"];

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

pub fn workspace_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The folder of a bundled theme.
pub fn theme_dir(name: &str) -> PathBuf {
    workspace_dir().join("themes").join(name)
}

/// A bundled theme.
pub fn theme(name: &str) -> Theme {
    Theme::load_with(&theme_dir(name), &ThemeOptions::new())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// A demo document from `demo/`.
pub fn demo(name: &str) -> InvoiceDocument {
    let path = workspace_dir().join("demo").join(format!("{name}.json"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    composer_core::model::from_json(&json).unwrap_or_else(|e| panic!("{name}: {e}"))
}

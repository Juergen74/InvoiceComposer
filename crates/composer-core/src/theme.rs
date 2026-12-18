//! Themes (`docs/ARCHITECTURE.md` §5). Placeholder until M5: the type exists
//! so the facade signatures are final, but no theme can be loaded yet.

use std::fmt;
use std::path::Path;

use crate::NotImplemented;

/// A loaded and validated theme folder.
///
/// In M1 no value of this type can be created: [`Theme::load`] always returns
/// [`ThemeError::NotImplemented`].
#[derive(Debug)]
pub struct Theme {
    _private: (),
}

impl Theme {
    /// Loads a theme folder (`theme.json`, `fonts/`, `assets/`). Implemented in M5.
    pub fn load(folder: &Path) -> Result<Self, ThemeError> {
        let _ = folder;
        Err(ThemeError::NotImplemented(NotImplemented::new(
            "theme loading",
            "M5",
        )))
    }
}

/// Why a theme could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ThemeError {
    /// Theme loading is not implemented yet.
    NotImplemented(NotImplemented),
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented(missing) => missing.fmt(f),
        }
    }
}

impl std::error::Error for ThemeError {}

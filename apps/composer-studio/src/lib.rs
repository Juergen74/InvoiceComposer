//! The theme designer's working parts, without a window: a theme being
//! edited ([`Project`]) with its edit commands ([`Edit`]) and undo history,
//! saving a theme folder atomically, export and import as a folder or a
//! zip archive (font files left out unless the user confirms the right to
//! distribute them), the bundled templates and the demo documents.
//!
//! The window (`src/main.rs`, egui) only shows this state and the preview
//! the library draws: it never lays out, measures or renders anything
//! itself. Everything here runs in tests without a display, on every CI
//! platform (`docs/M7_THEME_DESIGNER.md`).
//!
//! Every edit is checked by resolving the whole theme
//! ([`invoicecomposer::Theme::from_spec`]), exactly as loading a folder
//! checks it. An edit that makes the theme invalid is refused with the
//! composer's error text and leaves the theme unchanged.

pub mod archive;
pub mod bundled;
pub mod columns;
pub mod documents;
pub mod folder;
pub mod project;

use std::fmt;

pub use project::{Block, Edit, ExportFormat, ExportReport, Face, FontSource, FontStatus, Project};

/// Why a designer operation failed. The text is meant for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StudioError {
    /// The theme (or an edit of it) is invalid: the composer's own error.
    Theme(invoicecomposer::ThemeError),
    /// A document could not be read.
    Document(invoicecomposer::DocumentError),
    /// Laying out or writing the PDF failed.
    Compose(invoicecomposer::ComposeError),
    /// A file or folder could not be read or written.
    Io {
        /// The file or folder.
        path: String,
        /// The system's message.
        message: String,
    },
    /// A zip archive is not a theme or is unsafe to unpack.
    Archive(String),
    /// The operation is not allowed, e.g. saving over a folder that is not
    /// empty and not a theme.
    Refused(String),
}

impl StudioError {
    pub(crate) fn io(path: &std::path::Path, error: &std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            message: error.to_string(),
        }
    }
}

impl fmt::Display for StudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Theme(error) => write!(f, "{error}"),
            Self::Document(error) => write!(f, "invalid document: {error}"),
            Self::Compose(error) => write!(f, "{error}"),
            Self::Io { path, message } => write!(f, "{path}: {message}"),
            Self::Archive(message) | Self::Refused(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for StudioError {}

impl From<invoicecomposer::ThemeError> for StudioError {
    fn from(error: invoicecomposer::ThemeError) -> Self {
        Self::Theme(error)
    }
}

impl From<invoicecomposer::DocumentError> for StudioError {
    fn from(error: invoicecomposer::DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<invoicecomposer::ComposeError> for StudioError {
    fn from(error: invoicecomposer::ComposeError) -> Self {
        Self::Compose(error)
    }
}

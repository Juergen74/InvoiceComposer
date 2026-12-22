//! The print document and its JSON form: [`v1`], the only version so far.

mod base64;
mod language;
pub mod v1;

use std::fmt;

use serde::Deserialize;

pub use language::{LanguageTag, LanguageTagError};

/// Limits that protect against hostile or broken input.
pub mod limits {
    /// Largest accepted JSON document, in bytes (16 MiB).
    pub const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
    /// Longest accepted text value, in characters.
    pub const MAX_TEXT_CHARS: usize = 10_000;
    /// Most entries in any one list (positions, totals, runs, lines, …).
    pub const MAX_ITEMS: usize = 10_000;
    /// Largest image file accepted, in bytes (4 MiB).
    pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
}

/// Why a document was rejected.
///
/// | Input problem | Error |
/// |---|---|
/// | larger than [`limits::MAX_INPUT_BYTES`] | [`DocumentError::TooLarge`] |
/// | not JSON | [`DocumentError::Syntax`] |
/// | `"model"` missing or not `"invoicecomposer-print"` | [`DocumentError::UnsupportedModel`] |
/// | `"model_version"` missing or not a supported version | [`DocumentError::UnsupportedVersion`] |
/// | unknown or missing field, unknown label name, wrong JSON type | [`DocumentError::Data`] |
/// | blank amount | [`DocumentError::EmptyField`] |
/// | text too long / list too long / control character | [`DocumentError::TooLong`] / [`DocumentError::TooManyItems`] / [`DocumentError::ControlCharacter`] |
/// | not exactly one net and one gross total, or two paid or due amounts | [`DocumentError::TotalRows`] |
/// | a brace in the page label that is not `{page}` or `{pages}` | [`DocumentError::PageLabel`] |
/// | image larger than [`limits::MAX_IMAGE_BYTES`] | [`DocumentError::ImageTooLarge`] |
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentError {
    /// The input exceeds [`limits::MAX_INPUT_BYTES`].
    TooLarge {
        /// Input size in bytes.
        size: usize,
        /// The limit.
        limit: usize,
    },
    /// The input is not well-formed JSON.
    Syntax {
        /// 1-based line.
        line: usize,
        /// 1-based column.
        column: usize,
        /// Parser message.
        message: String,
    },
    /// The `"model"` header is missing or names another format.
    UnsupportedModel {
        /// The value found, as JSON, if any.
        found: Option<String>,
    },
    /// The `"model_version"` header is missing or not supported.
    UnsupportedVersion {
        /// The value found, as JSON, if any.
        found: Option<String>,
    },
    /// Well-formed JSON that does not fit the model: unknown or missing
    /// field, unknown label name, wrong JSON type, or an invalid value.
    Data {
        /// 1-based line.
        line: usize,
        /// 1-based column.
        column: usize,
        /// What is wrong, e.g. ``unknown field `discount` ``.
        message: String,
    },
    /// A field that must not be empty is empty or blank.
    EmptyField {
        /// Field path, e.g. `totals[0].amount`.
        path: String,
    },
    /// A text exceeds [`limits::MAX_TEXT_CHARS`].
    TooLong {
        /// Field path.
        path: String,
        /// Length in characters.
        length: usize,
        /// The limit.
        limit: usize,
    },
    /// A list exceeds [`limits::MAX_ITEMS`].
    TooManyItems {
        /// Field path.
        path: String,
        /// Number of entries.
        count: usize,
        /// The limit.
        limit: usize,
    },
    /// A text contains a control character other than newline or tab.
    ControlCharacter {
        /// Field path.
        path: String,
    },
    /// The totals need exactly one net and one gross row, and at most one
    /// paid and one due row.
    TotalRows {
        /// The role that is missing or repeated.
        role: v1::TotalRole,
        /// How many rows have it.
        count: usize,
    },
    /// The page label contains a brace that is not part of `{page}` or
    /// `{pages}`.
    PageLabel {
        /// The label.
        value: String,
    },
    /// An image exceeds [`limits::MAX_IMAGE_BYTES`].
    ImageTooLarge {
        /// Field path.
        path: String,
        /// Its size in bytes.
        size: usize,
        /// The limit.
        limit: usize,
    },
    /// Serialising the document failed (not expected for valid documents).
    Serialize {
        /// Serializer message.
        message: String,
    },
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { size, limit } => {
                write!(
                    f,
                    "document is {size} bytes, more than the limit of {limit}"
                )
            }
            Self::Syntax {
                line,
                column,
                message,
            } => write!(
                f,
                "not valid JSON at line {line}, column {column}: {message}"
            ),
            Self::UnsupportedModel { found: None } => {
                write!(f, "missing \"model\": expected \"{}\"", v1::MODEL_NAME)
            }
            Self::UnsupportedModel { found: Some(found) } => write!(
                f,
                "unsupported model {found}: expected \"{}\"",
                v1::MODEL_NAME
            ),
            Self::UnsupportedVersion { found: None } => {
                write!(f, "missing \"model_version\": supported is 1")
            }
            Self::UnsupportedVersion { found: Some(found) } => {
                write!(f, "unsupported model_version {found}: supported is 1")
            }
            Self::Data {
                line,
                column,
                message,
            } => write!(f, "{message} (line {line}, column {column})"),
            Self::EmptyField { path } => write!(f, "{path} must not be empty"),
            Self::TooLong {
                path,
                length,
                limit,
            } => write!(
                f,
                "{path} has {length} characters, more than the limit of {limit}"
            ),
            Self::TooManyItems { path, count, limit } => {
                write!(
                    f,
                    "{path} has {count} entries, more than the limit of {limit}"
                )
            }
            Self::ControlCharacter { path } => write!(
                f,
                "{path} contains a control character (only newline and tab are allowed)"
            ),
            Self::TotalRows { role, count: 0 } => {
                write!(f, "totals have no `{}` row", role.name())
            }
            Self::TotalRows { role, count } => {
                write!(
                    f,
                    "totals have {count} `{}` rows, one is allowed",
                    role.name()
                )
            }
            Self::PageLabel { value } => write!(
                f,
                "labels.page {value:?} may contain only the placeholders {{page}} and {{pages}}"
            ),
            Self::ImageTooLarge { path, size, limit } => {
                write!(f, "{path} is {size} bytes, more than the limit of {limit}")
            }
            Self::Serialize { message } => write!(f, "cannot serialise document: {message}"),
        }
    }
}

impl std::error::Error for DocumentError {}

/// The header fields, read leniently before the strict parse so that another
/// model or version gets its own error instead of "unknown field".
#[derive(Deserialize)]
struct Header {
    model: Option<serde_json::Value>,
    model_version: Option<serde_json::Value>,
}

/// Parses and validates a document.
pub fn from_json(json: &str) -> Result<v1::PrintDocument, DocumentError> {
    if json.len() > limits::MAX_INPUT_BYTES {
        return Err(DocumentError::TooLarge {
            size: json.len(),
            limit: limits::MAX_INPUT_BYTES,
        });
    }
    let header: Header = serde_json::from_str(json).map_err(json_error)?;
    match &header.model {
        Some(serde_json::Value::String(model)) if model == v1::MODEL_NAME => {}
        other => {
            return Err(DocumentError::UnsupportedModel {
                found: other.as_ref().map(ToString::to_string),
            });
        }
    }
    match &header.model_version {
        Some(version) if version.as_u64() == Some(u64::from(v1::MODEL_VERSION)) => {}
        other => {
            return Err(DocumentError::UnsupportedVersion {
                found: other.as_ref().map(ToString::to_string),
            });
        }
    }
    let document: v1::PrintDocument = serde_json::from_str(json).map_err(json_error)?;
    v1::validate(&document)?;
    Ok(document)
}

/// Validates a document and writes its canonical JSON form: `serde_json`'s
/// pretty form (two-space indentation) plus a final newline. Parsing this text
/// and writing it again gives the same bytes.
pub fn to_json(document: &v1::PrintDocument) -> Result<String, DocumentError> {
    v1::validate(document)?;
    let mut text =
        serde_json::to_string_pretty(document).map_err(|error| DocumentError::Serialize {
            message: error.to_string(),
        })?;
    text.push('\n');
    Ok(text)
}

fn json_error(error: serde_json::Error) -> DocumentError {
    let (line, column) = (error.line(), error.column());
    // serde_json appends " at line L column C"; the fields carry it instead.
    let message = error.to_string();
    let message = message
        .rsplit_once(" at line ")
        .map_or(message.as_str(), |(head, _)| head)
        .to_owned();
    match error.classify() {
        serde_json::error::Category::Data => DocumentError::Data {
            line,
            column,
            message,
        },
        _ => DocumentError::Syntax {
            line,
            column,
            message,
        },
    }
}

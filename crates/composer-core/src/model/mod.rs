//! The versioned integration model and its JSON form.
//!
//! [`v1`] is the current version. A breaking change adds `v2`; older versions
//! stay readable (converted) for at least one release.

pub mod v1;
mod value;

use std::fmt;

use serde::Deserialize;

pub use value::{
    CountryCode, CurrencyCode, Date, Decimal, LanguageTag, OtherTaxCode, TaxCategory, ValueError,
    ValueKind,
};

/// Limits that protect against hostile or broken input.
pub mod limits {
    /// Largest accepted JSON document, in bytes (16 MiB).
    pub const MAX_INPUT_BYTES: usize = 16 * 1024 * 1024;
    /// Longest accepted text value, in characters.
    pub const MAX_TEXT_CHARS: usize = 10_000;
    /// Most entries in any one list (positions, VAT rows, runs, lines, …).
    pub const MAX_ITEMS: usize = 10_000;
}

/// Why a document was rejected.
///
/// | Input problem | Error |
/// |---|---|
/// | larger than [`limits::MAX_INPUT_BYTES`] | [`DocumentError::TooLarge`] |
/// | not JSON | [`DocumentError::Syntax`] |
/// | `"model"` missing or not `"invoicecomposer-invoice"` | [`DocumentError::UnsupportedModel`] |
/// | `"model_version"` missing or not a supported version | [`DocumentError::UnsupportedVersion`] |
/// | unknown or missing field, wrong JSON type, invalid decimal, date or code | [`DocumentError::Data`] |
/// | empty invoice number | [`DocumentError::EmptyField`] |
/// | text too long / list too long / control character | [`DocumentError::TooLong`] / [`DocumentError::TooManyItems`] / [`DocumentError::ControlCharacter`] |
/// | two VAT rows with the same (tax category, rate) | [`DocumentError::DuplicateVatEntry`] |
/// | service period ending before it starts | [`DocumentError::InvalidPeriod`] |
/// | bad or repeated custom field key | [`DocumentError::InvalidCustomFieldKey`] / [`DocumentError::DuplicateCustomFieldKey`] |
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
    /// field, wrong JSON type, or an invalid value (decimal, date, code).
    Data {
        /// 1-based line.
        line: usize,
        /// 1-based column.
        column: usize,
        /// What is wrong, e.g. `invalid decimal "1,5": …`.
        message: String,
    },
    /// A field that must not be empty is empty or blank.
    EmptyField {
        /// Field path, e.g. `info.number`.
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
    /// Two VAT breakdown rows have the same tax category and rate.
    DuplicateVatEntry {
        /// Index of the second row in `totals.vat`.
        index: usize,
        /// Index of the first row with the same key.
        first_index: usize,
        /// The tax category code, if any.
        tax_category: Option<String>,
        /// The rate, as given in the second row.
        rate: String,
    },
    /// A service period ends before it starts.
    InvalidPeriod {
        /// Field path.
        path: String,
    },
    /// A custom field key is not 1–64 of `a-z`, `0-9`, `_`.
    InvalidCustomFieldKey {
        /// Field path.
        path: String,
    },
    /// Two custom fields have the same key.
    DuplicateCustomFieldKey {
        /// Index of the second field.
        index: usize,
        /// Index of the first field with the key.
        first_index: usize,
        /// The key.
        key: String,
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
            Self::DuplicateVatEntry {
                index,
                first_index,
                tax_category,
                rate,
            } => write!(
                f,
                "totals.vat[{index}] repeats tax category {} with rate {rate} of totals.vat[{first_index}]; \
                 InvoiceTool must supply one row per (tax category, rate)",
                tax_category.as_deref().unwrap_or("(none)")
            ),
            Self::InvalidPeriod { path } => write!(f, "{path} ends before it starts"),
            Self::InvalidCustomFieldKey { path } => {
                write!(f, "{path} must be 1-64 characters of a-z, 0-9 and _")
            }
            Self::DuplicateCustomFieldKey {
                index,
                first_index,
                key,
            } => write!(
                f,
                "custom_fields[{index}] repeats key \"{key}\" of custom_fields[{first_index}]"
            ),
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

/// Parses and validates a document in any supported version.
///
/// Returns the current version's type; older versions are converted (only v1
/// exists so far).
pub fn from_json(json: &str) -> Result<v1::InvoiceDocument, DocumentError> {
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
    let document: v1::InvoiceDocument = serde_json::from_str(json).map_err(json_error)?;
    v1::validate(&document)?;
    Ok(document)
}

/// Validates a document and writes its canonical JSON form: `serde_json`'s
/// pretty form (two-space indentation) plus a final newline. Parsing this text
/// and writing it again gives the same bytes.
pub fn to_json(document: &v1::InvoiceDocument) -> Result<String, DocumentError> {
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

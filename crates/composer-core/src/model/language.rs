//! [`LanguageTag`]: the language of a document, for the PDF's metadata.

use std::fmt;
use std::str::FromStr;

use serde::de;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A language tag such as `de`, `en` or `de-CH` (simplified BCP 47 shape: a
/// primary language of 2–3 lowercase letters, then subtags of 1–8 ASCII
/// letters or digits separated by `-`). Kept as given.
///
/// It only tells PDF readers (for example screen readers) which language the
/// text is in. It chooses no wording and no format.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LanguageTag(String);

/// A string that is not a language tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageTagError {
    value: String,
    reason: &'static str,
}

impl LanguageTagError {
    /// Longest part of the rejected input kept in the error (hostile input).
    const MAX_ECHO: usize = 40;

    fn new(value: &str, reason: &'static str) -> Self {
        let mut echo: String = value.chars().take(Self::MAX_ECHO).collect();
        if echo.len() < value.len() {
            echo.push('…');
        }
        Self {
            value: echo,
            reason,
        }
    }
}

impl fmt::Display for LanguageTagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid language tag {:?}: {}", self.value, self.reason)
    }
}

impl std::error::Error for LanguageTagError {}

impl LanguageTag {
    /// Validates the shape of `text`.
    pub fn parse(text: &str) -> Result<Self, LanguageTagError> {
        let err = |reason| Err(LanguageTagError::new(text, reason));
        if text.len() > 35 {
            return err("longer than 35 characters");
        }
        let mut parts = text.split('-');
        let primary = parts.next().unwrap_or("");
        if !(2..=3).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_lowercase()) {
            return err("expected a primary language of 2-3 lowercase letters, like \"de\"");
        }
        if !parts
            .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return err("expected subtags of 1-8 letters or digits, like \"de-CH\"");
        }
        Ok(Self(text.to_owned()))
    }

    /// The tag as given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LanguageTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for LanguageTag {
    type Err = LanguageTagError;

    fn from_str(text: &str) -> Result<Self, LanguageTagError> {
        Self::parse(text)
    }
}

impl Serialize for LanguageTag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for LanguageTag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        assert!(LanguageTag::parse("de").is_ok());
        assert!(LanguageTag::parse("de-CH").is_ok());
        assert!(LanguageTag::parse("DE").is_err());
        assert!(LanguageTag::parse("de_CH").is_err());
        let error = LanguageTag::parse(&"x".repeat(1000)).unwrap_err();
        assert!(error.to_string().len() < 120);
    }
}

//! Value types shared by all versions of the integration model.
//!
//! Each type is validated when it is created, so a value that exists is
//! well-formed. In JSON every one of them is a string.
//!
//! [`Decimal`] deliberately has **no arithmetic and no rounding**: InvoiceTool
//! supplies final, already calculated and rounded display values, and
//! InvoiceComposer only formats the digits it receives
//! (`docs/INTEGRATION.md` §4.3).

use std::fmt;
use std::marker::PhantomData;
use std::str::FromStr;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Which value type a [`ValueError`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueKind {
    /// [`Decimal`]
    Decimal,
    /// [`Date`]
    Date,
    /// [`LanguageTag`]
    LanguageTag,
    /// [`CurrencyCode`]
    CurrencyCode,
    /// [`CountryCode`]
    CountryCode,
    /// [`TaxCategory`]
    TaxCategory,
}

impl ValueKind {
    fn noun(self) -> &'static str {
        match self {
            Self::Decimal => "decimal",
            Self::Date => "date",
            Self::LanguageTag => "language tag",
            Self::CurrencyCode => "currency code",
            Self::CountryCode => "country code",
            Self::TaxCategory => "tax category code",
        }
    }
}

/// A string that is not a valid value of the named type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError {
    kind: ValueKind,
    value: String,
    reason: &'static str,
}

impl ValueError {
    /// Longest part of the rejected input kept in the error (hostile input).
    const MAX_ECHO: usize = 40;

    fn new(kind: ValueKind, value: &str, reason: &'static str) -> Self {
        let mut echo: String = value.chars().take(Self::MAX_ECHO).collect();
        if echo.len() < value.len() {
            echo.push('…');
        }
        Self {
            kind,
            value: echo,
            reason,
        }
    }

    /// The value type that rejected the input.
    pub fn kind(&self) -> ValueKind {
        self.kind
    }

    /// The rejected input, shortened to at most 40 characters.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Why the input was rejected.
    pub fn reason(&self) -> &'static str {
        self.reason
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid {} {:?}: {}",
            self.kind.noun(),
            self.value,
            self.reason
        )
    }
}

impl std::error::Error for ValueError {}

// ---------------------------------------------------------------------------
// Decimal

/// An exact decimal number, kept as the canonical string it was given.
///
/// Syntax: `-?[0-9]+(\.[0-9]+)?`, without superfluous leading zeros in the
/// integer part (`0.5` and `10` are valid, `00.5`, `010`, `.5`, `5.`, `+5`,
/// `1e3` and `1,5` are not), at most [`Decimal::MAX_LEN`] characters.
///
/// The scale is kept exactly: `"19"`, `"19.0"` and `"19.00"` are three
/// different values for printing, and equality is textual. There are no
/// arithmetic operators, no ordering, no rounding and no conversion from or to
/// floating point. The only operations are reading the sign and the digits,
/// which is what formatting needs.
///
/// ```
/// use composer_core::model::Decimal;
///
/// let amount = Decimal::parse("-1234.50").unwrap();
/// assert!(amount.is_negative());
/// assert_eq!(amount.integer_digits(), "1234");
/// assert_eq!(amount.fraction_digits(), "50");
/// assert_eq!(amount.scale(), 2);
/// assert_eq!(amount.as_str(), "-1234.50");
/// ```
///
/// Calculating with it does not compile (each block below is a compile-fail
/// test that guards the "no arithmetic, no rounding" contract):
///
/// ```compile_fail,E0369
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// # let b = Decimal::parse("2.00").unwrap();
/// let _ = a + b;
/// ```
///
/// ```compile_fail,E0369
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// # let b = Decimal::parse("2.00").unwrap();
/// let _ = a - b;
/// ```
///
/// ```compile_fail,E0369
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// # let b = Decimal::parse("2.00").unwrap();
/// let _ = a * b;
/// ```
///
/// ```compile_fail,E0369
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// # let b = Decimal::parse("2.00").unwrap();
/// let _ = a / b;
/// ```
///
/// ```compile_fail,E0600
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// let _ = -a;
/// ```
///
/// ```compile_fail,E0369
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// # let b = Decimal::parse("2.00").unwrap();
/// let _ = a < b;
/// ```
///
/// ```compile_fail,E0277
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// let _: Decimal = vec![a].into_iter().sum();
/// ```
///
/// ```compile_fail,E0599
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.005").unwrap();
/// let _ = a.round(2);
/// ```
///
/// ```compile_fail,E0599
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.005").unwrap();
/// let _ = a.round_dp(2);
/// ```
///
/// ```compile_fail,E0308
/// # use composer_core::model::Decimal;
/// let _ = Decimal::from(1.5_f64);
/// ```
///
/// ```compile_fail,E0277
/// # use composer_core::model::Decimal;
/// # let a = Decimal::parse("1.00").unwrap();
/// let _: f64 = a.into();
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Decimal(String);

impl Decimal {
    /// Longest accepted decimal string, sign and point included.
    pub const MAX_LEN: usize = 64;

    /// Validates `text` and keeps it unchanged.
    pub fn parse(text: &str) -> Result<Self, ValueError> {
        let err = |reason| Err(ValueError::new(ValueKind::Decimal, text, reason));
        if text.len() > Self::MAX_LEN {
            return err("longer than 64 characters");
        }
        let unsigned = text.strip_prefix('-').unwrap_or(text);
        let (integer, fraction) = match unsigned.split_once('.') {
            Some((integer, fraction)) => (integer, Some(fraction)),
            None => (unsigned, None),
        };
        if integer.is_empty() || !integer.bytes().all(|b| b.is_ascii_digit()) {
            return err(
                "expected digits, an optional leading '-' and an optional '.' followed by digits",
            );
        }
        if integer.len() > 1 && integer.starts_with('0') {
            return err("superfluous leading zero");
        }
        if let Some(fraction) = fraction
            && (fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()))
        {
            return err("expected digits after '.'");
        }
        Ok(Self(text.to_owned()))
    }

    /// The canonical string, exactly as given.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the string has a leading `-` (also for `-0.00`).
    pub fn is_negative(&self) -> bool {
        self.0.starts_with('-')
    }

    /// The digits before the decimal point, without sign.
    pub fn integer_digits(&self) -> &str {
        let unsigned = self.0.strip_prefix('-').unwrap_or(&self.0);
        unsigned.split_once('.').map_or(unsigned, |(i, _)| i)
    }

    /// The digits after the decimal point; empty if there is no point.
    pub fn fraction_digits(&self) -> &str {
        self.0.split_once('.').map_or("", |(_, f)| f)
    }

    /// Number of digits after the decimal point.
    pub fn scale(&self) -> usize {
        self.fraction_digits().len()
    }

    /// Textual form without trailing fractional zeros (`"19.50"` → `"19.5"`,
    /// `"7.0"` → `"7"`). Used only to compare VAT rates for duplicates during
    /// validation; this drops zeros, it never rounds.
    pub(crate) fn trimmed(&self) -> &str {
        match self.0.split_once('.') {
            Some(_) => self.0.trim_end_matches('0').trim_end_matches('.'),
            None => &self.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Date

/// A calendar date (proleptic Gregorian), written `YYYY-MM-DD` in JSON.
///
/// Dates can be compared (needed to check that a service period does not end
/// before it starts); there is no date arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: u16,
    month: u8,
    day: u8,
}

impl Date {
    /// Builds a date from its parts, checking month length and leap years.
    pub fn new(year: u16, month: u8, day: u8) -> Result<Self, ValueError> {
        let text = format!("{year:04}-{month:02}-{day:02}");
        Self::check(year, month, day)
            .map_err(|reason| ValueError::new(ValueKind::Date, &text, reason))
    }

    /// Parses exactly `YYYY-MM-DD`.
    pub fn parse(text: &str) -> Result<Self, ValueError> {
        let err = |reason| ValueError::new(ValueKind::Date, text, reason);
        let bytes = text.as_bytes();
        let shape_ok = bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit());
        if !shape_ok {
            return Err(err("expected YYYY-MM-DD"));
        }
        let number = |range: std::ops::Range<usize>| {
            text.get(range)
                .and_then(|s| s.parse::<u16>().ok())
                .ok_or_else(|| err("expected YYYY-MM-DD"))
        };
        let year = number(0..4)?;
        let month = u8::try_from(number(5..7)?).map_err(|_| err("month out of range"))?;
        let day = u8::try_from(number(8..10)?).map_err(|_| err("day out of range"))?;
        Self::check(year, month, day).map_err(err)
    }

    fn check(year: u16, month: u8, day: u8) -> Result<Self, &'static str> {
        if !(1..=9999).contains(&year) {
            return Err("year out of range 0001–9999");
        }
        let leap =
            (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
        let days = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return Err("month out of range"),
        };
        if day == 0 || day > days {
            return Err("day out of range for the month");
        }
        Ok(Self { year, month, day })
    }

    /// Year, 1–9999.
    pub fn year(self) -> u16 {
        self.year
    }

    /// Month, 1–12.
    pub fn month(self) -> u8 {
        self.month
    }

    /// Day of the month, starting at 1.
    pub fn day(self) -> u8 {
        self.day
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

// ---------------------------------------------------------------------------
// Codes

/// A language tag such as `de`, `en` or `de-CH` (simplified BCP 47 shape: a
/// primary language of 2–3 lowercase letters, then subtags of 1–8 ASCII
/// letters or digits separated by `-`). Kept as given.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LanguageTag(String);

impl LanguageTag {
    /// Validates the shape of `text`.
    pub fn parse(text: &str) -> Result<Self, ValueError> {
        let err = |reason| Err(ValueError::new(ValueKind::LanguageTag, text, reason));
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

/// An ISO 4217 alphabetic currency code: three uppercase ASCII letters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CurrencyCode(String);

impl CurrencyCode {
    /// Validates the shape of `text` (not membership in ISO 4217).
    pub fn parse(text: &str) -> Result<Self, ValueError> {
        if text.len() == 3 && text.bytes().all(|b| b.is_ascii_uppercase()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ValueError::new(
                ValueKind::CurrencyCode,
                text,
                "expected three uppercase letters, like \"EUR\"",
            ))
        }
    }

    /// The code.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An ISO 3166-1 alpha-2 country code: two uppercase ASCII letters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CountryCode(String);

impl CountryCode {
    /// Validates the shape of `text` (not membership in ISO 3166-1).
    pub fn parse(text: &str) -> Result<Self, ValueError> {
        if text.len() == 2 && text.bytes().all(|b| b.is_ascii_uppercase()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ValueError::new(
                ValueKind::CountryCode,
                text,
                "expected two uppercase letters, like \"DE\"",
            ))
        }
    }

    /// The code.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// UNTDID 5305 tax category code, as InvoiceTool's `e_invoice::TaxCategory`.
///
/// InvoiceTool decides the category; InvoiceComposer passes it through and
/// uses it for presentation only. It never derives a category from a rate or
/// a rate from a category. Codes without their own variant are kept verbatim
/// in [`TaxCategory::Other`] and are never mapped to a known one.
///
/// In JSON the category is its code: `"S"`, `"Z"`, `"E"`, `"O"`, `"AE"`, or
/// any other code.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TaxCategory {
    /// `S`: standard rate.
    StandardRated,
    /// `Z`: zero rated goods.
    ZeroRated,
    /// `E`: exempt from tax.
    Exempt,
    /// `O`: services outside the scope of tax.
    NotSubjectToTax,
    /// `AE`: VAT reverse charge.
    ReverseCharge,
    /// Any other code, kept verbatim.
    Other(OtherTaxCode),
}

/// A tax category code that has no variant of its own in [`TaxCategory`].
///
/// Built only by [`TaxCategory::from_code`], so it never holds a known code.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OtherTaxCode(String);

impl OtherTaxCode {
    /// The code, verbatim.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TaxCategory {
    /// Maps a code to its category; unknown codes become [`TaxCategory::Other`]
    /// unchanged. Codes are 1–16 ASCII letters or digits and case-sensitive.
    pub fn from_code(code: &str) -> Result<Self, ValueError> {
        Ok(match code {
            "S" => Self::StandardRated,
            "Z" => Self::ZeroRated,
            "E" => Self::Exempt,
            "O" => Self::NotSubjectToTax,
            "AE" => Self::ReverseCharge,
            _ if (1..=16).contains(&code.len())
                && code.bytes().all(|b| b.is_ascii_alphanumeric()) =>
            {
                Self::Other(OtherTaxCode(code.to_owned()))
            }
            _ => {
                return Err(ValueError::new(
                    ValueKind::TaxCategory,
                    code,
                    "expected 1-16 ASCII letters or digits, like \"S\" or \"AE\"",
                ));
            }
        })
    }

    /// The UNTDID 5305 code.
    pub fn code(&self) -> &str {
        match self {
            Self::StandardRated => "S",
            Self::ZeroRated => "Z",
            Self::Exempt => "E",
            Self::NotSubjectToTax => "O",
            Self::ReverseCharge => "AE",
            Self::Other(code) => code.as_str(),
        }
    }
}

// ---------------------------------------------------------------------------
// String form: Display, FromStr and serde for all value types.

macro_rules! string_value {
    ($type:ty, $parse:path, $expecting:literal) => {
        impl FromStr for $type {
            type Err = ValueError;
            fn from_str(text: &str) -> Result<Self, ValueError> {
                $parse(text)
            }
        }

        impl Serialize for $type {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $type {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                deserializer.deserialize_str(ParseVisitor {
                    expecting: $expecting,
                    parse: $parse,
                    marker: PhantomData,
                })
            }
        }
    };
}

macro_rules! display_as_str {
    ($($type:ty),*) => {$(
        impl fmt::Display for $type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    )*};
}

display_as_str!(Decimal, LanguageTag, CurrencyCode, CountryCode);

impl fmt::Display for TaxCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

string_value!(
    Decimal,
    Decimal::parse,
    "a decimal number as a JSON string, like \"1234.56\""
);
string_value!(
    Date,
    Date::parse,
    "a date as a JSON string, like \"2026-12-18\""
);
string_value!(
    LanguageTag,
    LanguageTag::parse,
    "a language tag, like \"de\""
);
string_value!(
    CurrencyCode,
    CurrencyCode::parse,
    "a currency code, like \"EUR\""
);
string_value!(
    CountryCode,
    CountryCode::parse,
    "a country code, like \"DE\""
);
string_value!(
    TaxCategory,
    TaxCategory::from_code,
    "a tax category code, like \"S\""
);

struct ParseVisitor<T> {
    expecting: &'static str,
    parse: fn(&str) -> Result<T, ValueError>,
    marker: PhantomData<T>,
}

impl<T> Visitor<'_> for ParseVisitor<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.expecting)
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<T, E> {
        (self.parse)(text).map_err(E::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_are_kept_exactly() {
        for text in [
            "0", "-0", "-0.00", "19", "19.00", "1234.5", "-17.80", "0.0001",
        ] {
            assert_eq!(Decimal::parse(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn malformed_decimals_are_rejected() {
        for text in [
            "", "-", ".5", "5.", "+5", "1,5", "1e3", "00.5", "010", "1.2.3", " 1", "1 ", "--1",
            "NaN", "١٢",
        ] {
            let error = Decimal::parse(text).unwrap_err();
            assert_eq!(error.kind(), ValueKind::Decimal, "{text:?}");
        }
        assert!(Decimal::parse(&"9".repeat(65)).is_err());
        assert!(Decimal::parse(&"9".repeat(64)).is_ok());
    }

    #[test]
    fn decimal_parts() {
        let d = Decimal::parse("19").unwrap();
        assert_eq!(
            (d.integer_digits(), d.fraction_digits(), d.scale()),
            ("19", "", 0)
        );
        assert_eq!(Decimal::parse("19.50").unwrap().trimmed(), "19.5");
        assert_eq!(Decimal::parse("7.00").unwrap().trimmed(), "7");
        assert_eq!(Decimal::parse("100").unwrap().trimmed(), "100");
    }

    #[test]
    fn dates() {
        assert_eq!(Date::parse("2024-02-29").unwrap().to_string(), "2024-02-29");
        assert!(Date::parse("2023-02-29").is_err());
        assert!(Date::parse("1900-02-29").is_err());
        assert!(Date::parse("2000-02-29").is_ok());
        for bad in [
            "2026-13-01",
            "2026-00-10",
            "2026-04-31",
            "0000-01-01",
            "2026-1-01",
            "26-12-18",
            "2026/12/18",
            "2026-12-18T00:00",
        ] {
            assert!(Date::parse(bad).is_err(), "{bad}");
        }
        assert!(Date::parse("2026-12-01").unwrap() < Date::parse("2027-01-01").unwrap());
        assert_eq!(
            Date::new(2026, 12, 18).unwrap(),
            Date::parse("2026-12-18").unwrap()
        );
    }

    #[test]
    fn codes() {
        assert!(LanguageTag::parse("de").is_ok());
        assert!(LanguageTag::parse("de-CH").is_ok());
        assert!(LanguageTag::parse("DE").is_err());
        assert!(LanguageTag::parse("de_CH").is_err());
        assert!(CurrencyCode::parse("EUR").is_ok());
        assert!(CurrencyCode::parse("eur").is_err());
        assert!(CurrencyCode::parse("€").is_err());
        assert!(CountryCode::parse("AT").is_ok());
        assert!(CountryCode::parse("AUT").is_err());
    }

    #[test]
    fn tax_categories_keep_unknown_codes_verbatim() {
        assert_eq!(
            TaxCategory::from_code("AE").unwrap(),
            TaxCategory::ReverseCharge
        );
        for code in ["S", "Z", "E", "O", "AE", "K", "G", "L", "M", "s", "B2"] {
            assert_eq!(TaxCategory::from_code(code).unwrap().code(), code);
        }
        assert!(matches!(
            TaxCategory::from_code("K").unwrap(),
            TaxCategory::Other(_)
        ));
        assert!(TaxCategory::from_code("").is_err());
        assert!(TaxCategory::from_code("A E").is_err());
    }

    #[test]
    fn errors_echo_only_a_short_part_of_the_input() {
        let error = Decimal::parse(&"x".repeat(1000)).unwrap_err();
        assert!(error.to_string().len() < 120);
    }

    #[test]
    fn json_form_is_a_string() {
        let d: Decimal = serde_json::from_str("\"12.30\"").unwrap();
        assert_eq!(serde_json::to_string(&d).unwrap(), "\"12.30\"");
        let error = serde_json::from_str::<Decimal>("12.30").unwrap_err();
        assert!(
            error
                .to_string()
                .contains("expected a decimal number as a JSON string")
        );
        let error = serde_json::from_str::<Decimal>("\"1,5\"").unwrap_err();
        assert!(
            error.to_string().contains("invalid decimal \"1,5\""),
            "{error}"
        );
    }
}

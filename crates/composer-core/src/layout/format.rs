//! Formatting values for print (`docs/ARCHITECTURE.md` §6.5): presentation
//! only, never calculation.
//!
//! Numbers are formatted from the decimal's digits as InvoiceTool sent them:
//! the integer digits may be grouped, the decimal point becomes the
//! language's separator, and the fraction may be padded with zeros up to a
//! minimum length (which changes no value). Nothing is ever rounded: an
//! amount with more fraction digits than the theme allows is an error.

use crate::model::v1::ServiceDate;
use crate::model::{Date, Decimal};
use crate::theme::{AmountPiece, DatePiece, Formats, NumberFormat, PeriodPiece};

/// Why a value cannot be printed with the theme's format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FormatError {
    pub(crate) value: String,
    pub(crate) reason: String,
}

/// A number: sign, grouped integer digits, separator, (padded) fraction.
pub(crate) fn number(value: &Decimal, format: NumberFormat, formats: &Formats) -> String {
    let mut out = String::new();
    if value.is_negative() {
        out.push('-');
    }
    let integer = value.integer_digits();
    if format.group && !formats.group_separator.is_empty() {
        let digits: Vec<char> = integer.chars().collect();
        for (index, digit) in digits.iter().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                out.push_str(&formats.group_separator);
            }
            out.push(*digit);
        }
    } else {
        out.push_str(integer);
    }
    let fraction = value.fraction_digits();
    let width = usize::from(format.min_fraction_digits).max(fraction.len());
    if width > 0 {
        out.push_str(&formats.decimal_separator);
        out.push_str(fraction);
        for _ in fraction.len()..width {
            out.push('0');
        }
    }
    out
}

/// An amount in the document's currency.
pub(crate) fn amount(
    value: &Decimal,
    currency: &str,
    formats: &Formats,
) -> Result<String, FormatError> {
    let format = &formats.amount;
    if let Some(max) = format.max_fraction_digits
        && value.scale() > usize::from(max)
    {
        return Err(FormatError {
            value: value.as_str().to_owned(),
            reason: format!(
                "has {} fraction digits, the theme's amount format allows {max} (InvoiceComposer never rounds)",
                value.scale()
            ),
        });
    }
    let mut out = String::new();
    for piece in &format.pattern {
        match piece {
            AmountPiece::Number => out.push_str(&number(value, format.number, formats)),
            AmountPiece::Symbol => out.push_str(
                formats
                    .currencies
                    .get(currency)
                    .map_or(currency, String::as_str),
            ),
            AmountPiece::Code => out.push_str(currency),
            AmountPiece::Text(text) => out.push_str(text),
        }
    }
    Ok(out)
}

/// A date with the language's pattern.
pub(crate) fn date(value: Date, formats: &Formats) -> String {
    let mut out = String::new();
    for piece in &formats.date {
        match piece {
            DatePiece::Day2 => out.push_str(&format!("{:02}", value.day())),
            DatePiece::Day => out.push_str(&value.day().to_string()),
            DatePiece::Month2 => out.push_str(&format!("{:02}", value.month())),
            DatePiece::Month => out.push_str(&value.month().to_string()),
            DatePiece::Year4 => out.push_str(&format!("{:04}", value.year())),
            DatePiece::Year2 => out.push_str(&format!("{:02}", value.year() % 100)),
            DatePiece::Text(text) => out.push_str(text),
        }
    }
    out
}

/// A service date or period; a period of one day prints as that day.
pub(crate) fn service(value: ServiceDate, formats: &Formats) -> String {
    match value {
        ServiceDate::Date(day) => date(day, formats),
        ServiceDate::Period(period) if period.start == period.end => date(period.start, formats),
        ServiceDate::Period(period) => {
            let mut out = String::new();
            for piece in &formats.period {
                match piece {
                    PeriodPiece::Start => out.push_str(&date(period.start, formats)),
                    PeriodPiece::End => out.push_str(&date(period.end, formats)),
                    PeriodPiece::Text(text) => out.push_str(text),
                }
            }
            out
        }
        // ServiceDate is non-exhaustive for other crates only.
        #[allow(unreachable_patterns)]
        _ => String::new(),
    }
}

/// A document number as printed: a number of ASCII digits that is longer
/// than the leading groups is split into them, anything else is printed as
/// supplied (e.g. `DRAFT`, `RE-2026-1`).
pub(crate) fn document_number(value: &str, formats: &Formats) -> String {
    let Some(format) = &formats.document_number else {
        return value.to_owned();
    };
    let leading: usize = format.groups.iter().sum();
    if value.len() <= leading || !value.bytes().all(|b| b.is_ascii_digit()) {
        return value.to_owned();
    }
    let mut out = String::new();
    let mut rest = value;
    for &group in &format.groups {
        let (head, tail) = rest.split_at(group);
        out.push_str(head);
        out.push_str(&format.separator);
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// A unit through the language's unit table (matched without case).
pub(crate) fn unit(value: &str, formats: &Formats) -> String {
    let key = value.trim().to_lowercase();
    formats
        .units
        .get(&key)
        .cloned()
        .unwrap_or_else(|| value.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::theme::AmountFormat;

    fn german() -> Formats {
        Formats {
            date: vec![
                DatePiece::Day2,
                DatePiece::Text(".".into()),
                DatePiece::Month2,
                DatePiece::Text(".".into()),
                DatePiece::Year4,
            ],
            decimal_separator: ",".into(),
            group_separator: ".".into(),
            amount: AmountFormat {
                pattern: vec![
                    AmountPiece::Number,
                    AmountPiece::Text("\u{a0}".into()),
                    AmountPiece::Symbol,
                ],
                number: NumberFormat {
                    group: true,
                    min_fraction_digits: 2,
                },
                max_fraction_digits: None,
            },
            quantity: NumberFormat::default(),
            rate: NumberFormat::default(),
            currencies: BTreeMap::from([("EUR".to_owned(), "€".to_owned())]),
            units: BTreeMap::from([("stunden".to_owned(), "Std.".to_owned())]),
            period: vec![
                PeriodPiece::Start,
                PeriodPiece::Text(" – ".into()),
                PeriodPiece::End,
            ],
            document_number: None,
        }
    }

    fn d(text: &str) -> Decimal {
        Decimal::parse(text).unwrap()
    }

    #[test]
    fn amounts_are_printed_exactly_as_supplied() {
        let f = german();
        assert_eq!(amount(&d("2238.59"), "EUR", &f).unwrap(), "2.238,59\u{a0}€");
        assert_eq!(
            amount(&d("1234567.5"), "EUR", &f).unwrap(),
            "1.234.567,50\u{a0}€"
        );
        assert_eq!(amount(&d("-0.118"), "EUR", &f).unwrap(), "-0,118\u{a0}€");
        assert_eq!(amount(&d("12"), "USD", &f).unwrap(), "12,00\u{a0}USD");
        let mut strict = f.clone();
        strict.amount.max_fraction_digits = Some(2);
        let error = amount(&d("0.118"), "EUR", &strict).unwrap_err();
        assert_eq!(error.value, "0.118");
    }

    #[test]
    fn quantities_rates_dates_units() {
        let f = german();
        assert_eq!(number(&d("6.5"), f.quantity, &f), "6,5");
        assert_eq!(number(&d("1500"), f.quantity, &f), "1500");
        assert_eq!(number(&d("19"), f.rate, &f), "19");
        let date_value = Date::parse("2026-12-08").unwrap();
        assert_eq!(date(date_value, &f), "08.12.2026");
        assert_eq!(unit(" Stunden ", &f), "Std.");
        assert_eq!(unit("Pauschal", &f), "Pauschal");
    }

    #[test]
    fn document_numbers_are_grouped_for_print_only_when_they_are_digits() {
        let mut f = german();
        assert_eq!(document_number("26121042", &f), "26121042");
        f.document_number = Some(crate::theme::DocumentNumberFormat {
            groups: vec![2, 2],
            separator: " ".into(),
        });
        assert_eq!(document_number("26121042", &f), "26 12 1042");
        assert_eq!(document_number("26121", &f), "26 12 1");
        assert_eq!(document_number("2612", &f), "2612");
        assert_eq!(document_number("DRAFT", &f), "DRAFT");
        assert_eq!(document_number("RE-2026-1042", &f), "RE-2026-1042");
        assert_eq!(document_number("２６１２１０４２", &f), "２６１２１０４２");
    }
}

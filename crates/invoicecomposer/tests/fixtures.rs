//! The demo fixtures in `demo/`: valid ones round-trip byte for byte, invalid
//! ones give the documented `DocumentError`.
//!
//! `INVOICECOMPOSER_BLESS=1 cargo test -p invoicecomposer --test fixtures`
//! rewrites the valid fixtures in canonical form (review the diff!).

// Clippy exempts only `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};

use invoicecomposer::{
    DocumentError, InvoiceDocument, RenderStatus, TaxCategory, document_to_json, parse_document,
};

fn demo_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo")
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    files
}

fn load(name: &str) -> InvoiceDocument {
    let text = fs::read_to_string(demo_dir().join(name)).unwrap();
    parse_document(&text).unwrap_or_else(|error| panic!("{name}: {error}"))
}

#[test]
fn every_demo_fixture_round_trips_byte_identically() {
    let bless = std::env::var_os("INVOICECOMPOSER_BLESS").is_some();
    let files = json_files(&demo_dir());
    assert!(files.len() >= 5, "demo fixtures missing");
    for path in files {
        let text = fs::read_to_string(&path).unwrap();
        let document =
            parse_document(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let written = document_to_json(&document).unwrap();
        if bless && written != text {
            fs::write(&path, &written).unwrap();
            continue;
        }
        assert_eq!(written, text, "{} is not in canonical form", path.display());
        // And the written form parses to the same document.
        assert_eq!(parse_document(&written).unwrap(), document);
    }
}

#[test]
fn demo_fixtures_cover_the_m1_cases() {
    let domestic = load("domestic.json");
    assert_eq!(domestic.language.as_str(), "de");
    assert!(domestic.recipient.address.country_name.is_none());
    let rates: Vec<&str> = domestic
        .totals
        .vat
        .iter()
        .map(|v| v.rate.as_str())
        .collect();
    assert_eq!(rates, ["19", "7"]);

    let international = load("international.json");
    assert_eq!(international.language.as_str(), "en");
    assert_eq!(
        international
            .recipient
            .address
            .country_code
            .as_ref()
            .unwrap()
            .as_str(),
        "AT"
    );
    assert_eq!(
        international.totals.vat[0].tax_category,
        Some(TaxCategory::ReverseCharge)
    );
    assert!(international.totals.vat[0].exemption_reason.is_some());

    let mixed = load("mixed-tax.json");
    let codes: Vec<&str> = mixed
        .totals
        .vat
        .iter()
        .map(|v| v.tax_category.as_ref().unwrap().code())
        .collect();
    assert_eq!(codes, ["S", "S", "E", "K", "O", "Z"]);
    assert!(matches!(
        mixed.totals.vat[3].tax_category,
        Some(TaxCategory::Other(_))
    ));
    assert_eq!(mixed.positions[2].tax_category, Some(TaxCategory::Exempt));
    assert!(mixed.positions[2].tax_exemption_reason.is_some());

    let long = load("long-texts.json");
    assert_eq!(long.status, RenderStatus::Draft);
    assert!(long.positions[0].details.as_ref().unwrap().len() > 300);
    assert!(
        long.positions[0]
            .description
            .runs
            .iter()
            .any(|run| run.bold)
    );
    assert!(!long.custom_fields.is_empty() && !long.footer.is_empty());

    let many = load("many-positions.json");
    assert!(many.positions.len() >= 30);
}

#[test]
fn tax_categories_round_trip_unchanged_including_unknown_codes() {
    let text = fs::read_to_string(demo_dir().join("domestic.json")).unwrap();
    for code in ["S", "Z", "E", "O", "AE", "K", "L", "M", "G", "B", "x9"] {
        let edited = text.replace(
            "\"tax_category\": \"S\"",
            &format!("\"tax_category\": \"{code}\""),
        );
        let document = parse_document(&edited).unwrap();
        assert!(
            document
                .positions
                .iter()
                .all(|p| p.tax_category.as_ref().unwrap().code() == code)
        );
        assert_eq!(document_to_json(&document).unwrap(), edited, "code {code}");
    }
}

#[test]
fn invalid_fixtures_give_the_documented_errors() {
    let dir = demo_dir().join("invalid");
    let check = |name: &str, expected: &dyn Fn(&DocumentError) -> bool| {
        let text = fs::read_to_string(dir.join(name)).unwrap();
        let error = parse_document(&text).expect_err(name);
        assert!(expected(&error), "{name}: unexpected {error:?}");
        assert!(!error.to_string().is_empty());
    };
    check("bad-decimal.json", &|e| {
        matches!(e, DocumentError::Data { message, line, .. }
            if message.contains("invalid decimal \"552,50\"") && *line > 1)
    });
    check("float-amount.json", &|e| {
        matches!(e, DocumentError::Data { message, .. }
            if message.contains("expected a decimal number as a JSON string"))
    });
    check("unknown-version.json", &|e| {
        *e == DocumentError::UnsupportedVersion {
            found: Some("2".into()),
        }
    });
    check("missing-version.json", &|e| {
        *e == DocumentError::UnsupportedVersion { found: None }
    });
    check("wrong-model.json", &|e| {
        *e == DocumentError::UnsupportedModel {
            found: Some("\"invoicetool-invoice\"".into()),
        }
    });
    check("duplicate-vat-entry.json", &|e| {
        *e == DocumentError::DuplicateVatEntry {
            index: 2,
            first_index: 0,
            tax_category: Some("S".into()),
            rate: "19.00".into(),
        }
    });
    check("empty-number.json", &|e| {
        *e == DocumentError::EmptyField {
            path: "info.number".into(),
        }
    });
    check(
        "bad-date.json",
        &|e| matches!(e, DocumentError::Data { message, .. } if message.contains("invalid date \"2026-02-30\"")),
    );
    check(
        "unknown-field.json",
        &|e| matches!(e, DocumentError::Data { message, .. } if message.contains("unknown field `discount`")),
    );
    check("reversed-period.json", &|e| {
        *e == DocumentError::InvalidPeriod {
            path: "info.service".into(),
        }
    });
    check("not-json.json", &|e| {
        matches!(e, DocumentError::Syntax { .. })
    });
    assert_eq!(
        json_files(&dir).len(),
        11,
        "every invalid fixture is checked above"
    );
}

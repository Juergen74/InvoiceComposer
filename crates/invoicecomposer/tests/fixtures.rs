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
    DocumentError, Label, PrintDocument, PrintImage, TotalRole, document_to_json, parse_document,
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

fn load(name: &str) -> PrintDocument {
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

/// What the demos are for: themes and the designer are tried with them.
#[test]
fn demo_fixtures_cover_the_cases_a_theme_must_handle() {
    for path in json_files(&demo_dir()) {
        // Every label, so that any theme can be tried with any demo.
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let document = load(&name);
        for label in Label::ALL {
            assert!(document.labels.contains_key(label), "{name}: {label}");
        }
        assert!(document.images.logo.is_some(), "{name}");
    }
    let domestic = load("domestic.json");
    assert_eq!(domestic.language.as_str(), "de");
    assert!(domestic.recipient.address.country.is_none());

    let international = load("international.json");
    assert_eq!(international.language.as_str(), "en");
    assert!(international.recipient.address.country.is_some());

    let mixed = load("mixed-tax.json");
    let vat: Vec<_> = mixed
        .totals
        .iter()
        .filter(|line| line.role == TotalRole::Vat)
        .collect();
    assert_eq!(vat.len(), 6);
    assert!(vat.iter().any(|line| line.note.is_some()));
    assert!(mixed.delivery.is_some());

    let long = load("long-texts.json");
    assert!(long.info.number.is_empty());
    assert!(long.positions[0].details.as_ref().unwrap().len() > 300);
    assert!(
        long.positions[0]
            .description
            .runs
            .iter()
            .any(|run| run.bold)
    );

    let single = load("single-position.json");
    assert!(matches!(single.images.side_image, Some(PrintImage::Svg(_))));
    assert!(load("many-positions.json").positions.len() >= 30);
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
    check("number-amount.json", &|e| {
        matches!(e, DocumentError::Data { message, line, .. }
            if message.contains("expected a string") && *line > 1)
    });
    check("unknown-label.json", &|e| {
        matches!(e, DocumentError::Data { message, line, .. }
            if message.contains("unknown variant `ibn`") && *line > 1)
    });
    check("unknown-field.json", &|e| {
        matches!(e, DocumentError::Data { message, line, .. }
            if message.contains("unknown field `discount`") && *line > 1)
    });
    check("bad-png.json", &|e| {
        matches!(e, DocumentError::Data { message, line, .. }
            if message.contains("base64") && *line > 1)
    });
    check("blank-amount.json", &|e| {
        *e == DocumentError::EmptyField {
            path: "positions[0].net_amount".into(),
        }
    });
    check("missing-gross.json", &|e| {
        *e == DocumentError::TotalRows {
            role: TotalRole::Gross,
            count: 0,
        }
    });
    check("page-label.json", &|e| {
        *e == DocumentError::PageLabel {
            value: "Seite {seite} von {pages}".into(),
        }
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
            found: Some("\"invoicecomposer-invoice\"".into()),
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

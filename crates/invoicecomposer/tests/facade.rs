//! The public facade: building documents in code, validation, and the typed
//! "not implemented" errors of the later milestones.

// Clippy exempts only `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;

use invoicecomposer::display::{LaidOutDocument, Page, Size};
use invoicecomposer::model::limits;
use invoicecomposer::{
    Address, ComposeError, CurrencyCode, CustomField, Date, Decimal, DocumentError, DocumentKind,
    InvoiceDocument, InvoiceInfo, LanguageTag, Party, PdfError, PdfOptions, Position, RasterError,
    RenderOptions, RichText, TaxCategory, Theme, ThemeError, Totals, VatLine, document_to_json,
    hit_test, parse_document, render_page, render_page_with, tolerance, validate_document,
    write_pdf,
};

fn dec(text: &str) -> Decimal {
    Decimal::parse(text).unwrap()
}

/// What InvoiceTool's adapter will do: constructors plus public fields.
fn sample() -> InvoiceDocument {
    let issuer = Party::new("Musterfirma GmbH", Address::new("12345", "Musterstadt"));
    let recipient = Party::new("Kunde AG", Address::new("54321", "Beispielstadt"));
    let info = InvoiceInfo::new(
        "26120001",
        Date::parse("2026-12-18").unwrap(),
        CurrencyCode::parse("EUR").unwrap(),
    );
    let mut totals = Totals::new(dec("100.00"), dec("119.00"));
    totals.vat.push(VatLine::new(
        Some(TaxCategory::StandardRated),
        dec("19"),
        dec("100.00"),
        dec("19.00"),
    ));
    let mut document = InvoiceDocument::new(
        DocumentKind::Invoice,
        LanguageTag::parse("de").unwrap(),
        "Rechnung",
        issuer,
        recipient,
        info,
        totals,
    );
    let mut position = Position::new(
        "1",
        RichText::plain("Beratung"),
        dec("1"),
        "Stunden",
        dec("100.00"),
        dec("19"),
        dec("100.00"),
    );
    position.tax_category = Some(TaxCategory::StandardRated);
    document.positions.push(position);
    document
}

#[test]
fn a_document_built_in_code_round_trips() {
    let document = sample();
    validate_document(&document).unwrap();
    let json = document_to_json(&document).unwrap();
    assert!(
        json.starts_with("{\n  \"model\": \"invoicecomposer-invoice\",\n  \"model_version\": 1,\n")
    );
    assert!(json.ends_with("}\n"));
    assert_eq!(parse_document(&json).unwrap(), document);
}

#[test]
fn amounts_are_kept_exactly_as_given() {
    let mut document = sample();
    // Scale is preserved; nothing is rounded or normalised.
    document.totals.net_total = dec("100.000");
    document.positions[0].quantity = dec("1.250");
    let json = document_to_json(&document).unwrap();
    assert!(json.contains("\"net_total\": \"100.000\""));
    assert!(json.contains("\"quantity\": \"1.250\""));
}

#[test]
fn equal_rates_written_differently_are_duplicates() {
    let mut document = sample();
    document.totals.vat.push(VatLine::new(
        Some(TaxCategory::StandardRated),
        dec("19.0"),
        dec("1.00"),
        dec("0.19"),
    ));
    assert!(matches!(
        validate_document(&document),
        Err(DocumentError::DuplicateVatEntry {
            index: 1,
            first_index: 0,
            ..
        })
    ));
}

#[test]
fn same_rate_in_different_categories_is_not_a_duplicate() {
    let mut document = sample();
    for category in [None, Some(TaxCategory::from_code("K").unwrap())] {
        document
            .totals
            .vat
            .push(VatLine::new(category, dec("19"), dec("0.00"), dec("0.00")));
    }
    validate_document(&document).unwrap();
    document
        .totals
        .vat
        .push(VatLine::new(None, dec("19.00"), dec("0.00"), dec("0.00")));
    assert!(matches!(
        validate_document(&document),
        Err(DocumentError::DuplicateVatEntry {
            index: 3,
            first_index: 1,
            tax_category: None,
            ..
        })
    ));
}

#[test]
fn hostile_text_is_rejected() {
    let mut document = sample();
    document.positions[0].details = Some("x".repeat(limits::MAX_TEXT_CHARS + 1));
    assert!(matches!(
        validate_document(&document),
        Err(DocumentError::TooLong { ref path, .. }) if path == "positions[0].details"
    ));

    let mut document = sample();
    document.recipient.name = "Kunde\u{0}AG".into();
    assert_eq!(
        validate_document(&document),
        Err(DocumentError::ControlCharacter {
            path: "recipient.name".into()
        })
    );

    let mut document = sample();
    document.positions[0].description = RichText::plain("Zeile 1\nZeile 2\tTab");
    validate_document(&document).unwrap();

    let huge = " ".repeat(limits::MAX_INPUT_BYTES + 1);
    assert!(matches!(
        parse_document(&huge),
        Err(DocumentError::TooLarge { .. })
    ));
}

#[test]
fn custom_field_keys_must_be_usable_bindings() {
    let mut document = sample();
    document
        .custom_fields
        .push(CustomField::new("customer_number", "Kundennummer", "K-1"));
    validate_document(&document).unwrap();
    document
        .custom_fields
        .push(CustomField::new("customer_number", "Kundennummer", "K-2"));
    assert!(matches!(
        validate_document(&document),
        Err(DocumentError::DuplicateCustomFieldKey {
            index: 1,
            first_index: 0,
            ..
        })
    ));
    document.custom_fields[1].key = "Customer Number".into();
    assert!(matches!(
        validate_document(&document),
        Err(DocumentError::InvalidCustomFieldKey { .. })
    ));
}

#[test]
fn to_json_refuses_an_invalid_document() {
    let mut document = sample();
    document.info.number = "  ".into();
    assert_eq!(
        document_to_json(&document),
        Err(DocumentError::EmptyField {
            path: "info.number".into()
        })
    );
}

#[test]
fn errors_are_typed_instead_of_panicking() {
    assert!(matches!(
        Theme::load(Path::new("no/such/theme")).unwrap_err(),
        ThemeError::Io { .. }
    ));

    let laid_out = LaidOutDocument::new(vec![Page::new(Size::A4)]);
    // PDF writing is available since M3.
    assert!(
        write_pdf(&laid_out, &PdfOptions::default())
            .unwrap()
            .starts_with(b"%PDF-1.7")
    );
    assert_eq!(
        write_pdf(&LaidOutDocument::default(), &PdfOptions::default()),
        Err(PdfError::NoPages)
    );
    // The preview is available since M4.
    let image = render_page(&laid_out, 0, 150.0 / 25.4).unwrap();
    assert_eq!((image.width, image.height), (1240, 1754));
    let mut options = RenderOptions::at_dpi(72.0);
    options.overlays.element_bounds = true;
    assert_eq!(render_page_with(&laid_out, 0, &options).unwrap().width, 595);
    assert_eq!(hit_test(&laid_out, 0, 20.0, 20.0), Ok(Vec::new()));
    assert_eq!(
        render_page(&laid_out, 1, 5.9),
        Err(RasterError::PageOutOfRange { page: 1, pages: 1 })
    );
    let (within, _) = tolerance::check(&image, &image.clone(), tolerance::G3).unwrap();
    assert!(within);

    let error: ComposeError = PdfError::NoPages.into();
    assert_eq!(error.to_string(), "PDF: the document has no pages");
    assert!(std::error::Error::source(&error).is_some());
}

#[path = "../../../testdata/themes/layart.rs"]
mod layart;

#[test]
fn compose_pdf_goes_from_document_and_theme_to_pdf() {
    let options = invoicecomposer::ThemeOptions::new().with_font_dir(layart::stand_in_fonts());
    let theme = Theme::load_with(&layart::layart_dir(), &options).unwrap();
    assert_eq!(theme.name(), "LayArt");
    assert!(theme.languages().any(|language| language == "de"));
    let json = include_str!("../../../demo/domestic.json");
    let document = invoicecomposer::parse_document(json).unwrap();
    let pdf = invoicecomposer::compose_pdf(&document, &theme, &PdfOptions::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7"));
    let (laid_out, warnings) = invoicecomposer::layout_with_warnings(&document, &theme).unwrap();
    assert_eq!(laid_out.pages.len(), 1);
    assert!(matches!(
        warnings.as_slice(),
        [
            invoicecomposer::LayoutWarning::Fallback { element },
            invoicecomposer::LayoutWarning::Shrunk { .. },
        ] if element == "return_line"
    ));
    // An invalid document is refused before layout.
    let mut invalid = document.clone();
    invalid.info.number = " ".into();
    assert!(matches!(
        invoicecomposer::layout(&invalid, &theme),
        Err(invoicecomposer::ComposeError::Document(_))
    ));
}

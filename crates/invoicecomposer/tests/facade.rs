//! The public facade: building documents in code, validation, and typed
//! errors.

// Clippy exempts only `#[test]` functions, not their helpers.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;

use invoicecomposer::display::{LaidOutDocument, Page, Size};
use invoicecomposer::model::limits;
use invoicecomposer::{
    Address, ComposeError, DocumentError, InvoiceInfo, Label, LanguageTag, Party, PdfError,
    PdfOptions, Position, PrintDocument, PrintImage, RasterError, RenderOptions, RichText, Theme,
    ThemeError, TotalLine, TotalRole, check_image, document_to_json, hit_test, parse_document,
    render_page, render_page_with, tolerance, validate_document, write_pdf,
};

/// What InvoiceTool's adapter does: constructors plus public fields.
fn sample() -> PrintDocument {
    let issuer = Party::new("Musterfirma GmbH", Address::new("12345", "Musterstadt"));
    let recipient = Party::new("Kunde AG", Address::new("54321", "Beispielstadt"));
    let mut document = PrintDocument::new(
        LanguageTag::parse("de").unwrap(),
        "Rechnung",
        issuer,
        recipient,
        InvoiceInfo::new("26120001", "18.12.2026"),
    );
    document.labels.insert(Label::Date, "Datum".into());
    let mut position = Position::default();
    position.number = "1".into();
    position.description = RichText::plain("Umsatzbeteiligung");
    position.quantity = "10".into();
    position.unit = "%".into();
    position.unit_price = "60,40 €".into();
    position.vat_rate = "19 %".into();
    position.net_amount = "6,04 €".into();
    position.running_total = "6,04 €".into();
    document.positions.push(position);
    document.totals = vec![
        TotalLine::new(TotalRole::Net, "Summe netto", "6,04 €"),
        TotalLine::new(TotalRole::Vat, "zzgl. 19 % USt. auf 6,04 €", "1,15 €"),
        TotalLine::new(TotalRole::Gross, "Rechnungsbetrag", "7,19 €"),
    ];
    document
}

#[test]
fn a_document_built_in_code_round_trips() {
    let document = sample();
    validate_document(&document).unwrap();
    let json = document_to_json(&document).unwrap();
    assert!(
        json.starts_with("{\n  \"model\": \"invoicecomposer-print\",\n  \"model_version\": 1,\n")
    );
    assert!(json.ends_with("}\n"));
    assert_eq!(parse_document(&json).unwrap(), document);
}

/// Text is text: nothing is parsed, rounded or normalised.
#[test]
fn values_are_kept_exactly_as_given() {
    let mut document = sample();
    document.positions[0].quantity = "ca. 1,250".into();
    document.totals[0].amount = "CHF 1’000.–".into();
    let json = document_to_json(&document).unwrap();
    assert!(json.contains("\"quantity\": \"ca. 1,250\""));
    assert_eq!(parse_document(&json).unwrap(), document);
}

#[test]
fn the_totals_have_one_net_and_one_gross_row() {
    let result = |change: &dyn Fn(&mut Vec<TotalLine>)| {
        let mut document = sample();
        change(&mut document.totals);
        validate_document(&document)
    };
    for role in [TotalRole::Net, TotalRole::Gross] {
        assert_eq!(
            result(&|rows| rows.retain(|row| row.role != role)),
            Err(DocumentError::TotalRows { role, count: 0 })
        );
    }
    let twice = |role| {
        result(&|rows| {
            rows.retain(|row| row.role != role);
            rows.push(TotalLine::new(role, "a", "1"));
            rows.push(TotalLine::new(role, "b", "2"));
        })
    };
    for role in [
        TotalRole::Net,
        TotalRole::Gross,
        TotalRole::Paid,
        TotalRole::Due,
    ] {
        assert_eq!(
            twice(role),
            Err(DocumentError::TotalRows { role, count: 2 })
        );
    }
    for role in [TotalRole::Vat, TotalRole::Adjustment] {
        assert_eq!(twice(role), Ok(()));
    }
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
fn images_are_limited_and_can_be_checked_before_use() {
    let mut document = sample();
    document.images.logo = Some(PrintImage::Png(vec![0; limits::MAX_IMAGE_BYTES + 1]));
    assert!(matches!(
        validate_document(&document),
        Err(DocumentError::ImageTooLarge { ref path, .. }) if path == "images.logo"
    ));
    assert!(check_image(&PrintImage::Png(vec![0; 10])).is_err());
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><rect width="9" height="9"/></svg>"#;
    assert_eq!(check_image(&PrintImage::Svg(svg.into())), Ok(Vec::new()));
}

#[test]
fn a_draft_may_have_no_number_but_every_amount_is_needed() {
    let mut document = sample();
    document.info.number = String::new();
    validate_document(&document).unwrap();
    document.positions[0].running_total = "  ".into();
    assert_eq!(
        document_to_json(&document),
        Err(DocumentError::EmptyField {
            path: "positions[0].running_total".into()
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

#[test]
fn compose_pdf_goes_from_document_and_theme_to_pdf() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/classic");
    let theme = Theme::load_with(&folder, &invoicecomposer::ThemeOptions::new()).unwrap();
    assert_eq!(theme.name(), "Classic");
    assert!(theme.labels().any(|label| label == Label::Iban));
    let json = include_str!("../../../demo/domestic.json");
    let document = invoicecomposer::parse_document(json).unwrap();
    let pdf = invoicecomposer::compose_pdf(&document, &theme, &PdfOptions::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7"));
    let (laid_out, warnings) = invoicecomposer::layout_with_warnings(&document, &theme).unwrap();
    assert_eq!(laid_out.pages.len(), 1);
    assert!(warnings.is_empty(), "{warnings:?}");
    // An invalid document is refused before layout.
    let mut invalid = document.clone();
    invalid.totals.clear();
    assert!(matches!(
        invoicecomposer::layout(&invalid, &theme),
        Err(invoicecomposer::ComposeError::Document(_))
    ));
}

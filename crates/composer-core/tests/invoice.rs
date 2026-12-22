//! Invoice content with the bundled Classic theme: amounts and VAT rows
//! are printed exactly as supplied, layout is deterministic (guarantee G2),
//! longer documents continue on following pages, text parts fall back and
//! document numbers are grouped for print where a theme asks for it.
//!
//! The display-list dumps of every demo with every bundled theme are
//! compared in `tests/pagination.rs` (`tests/expected/pages/*.txt`).

#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "../../../testdata/themes/bundled.rs"]
mod bundled;

use bundled::{demo, theme, theme_dir};
use composer_core::display::{Item, LaidOutDocument, Primitive};
use composer_core::geometry::Length;
use composer_core::layout::{LayoutError, LayoutWarning, check_image, layout};
use composer_core::model::v1::{Label, Party, PrintImage, TotalLine, TotalRole};
use composer_core::theme::{PictureError, Theme, ThemeFiles, ThemeOptions, ThemeSpec};

fn classic() -> Theme {
    theme("classic")
}

/// Classic with edits to its `theme.json`, as a theme author would make
/// them.
fn classic_with(edit: impl FnOnce(&mut serde_json::Value)) -> Theme {
    let (_, files) = ThemeFiles::read_folder(&theme_dir("classic")).unwrap();
    let text = std::fs::read_to_string(theme_dir("classic").join("theme.json")).unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    edit(&mut json);
    let spec = ThemeSpec::from_json(&json.to_string()).unwrap();
    Theme::from_spec(&spec, &files, &ThemeOptions::new()).unwrap_or_else(|e| panic!("{e}"))
}

fn element<'j>(json: &'j mut serde_json::Value, id: &str) -> &'j mut serde_json::Value {
    json["elements"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|element| element["id"] == id)
        .unwrap()
}

fn lay_out(name: &str) -> LaidOutDocument {
    layout(&demo(name), &classic())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .document
}

fn mm(length: Length) -> f64 {
    length.to_mm()
}

fn items<'d>(document: &'d LaidOutDocument, element: &str) -> Vec<&'d Item> {
    document.pages[0]
        .items
        .iter()
        .filter(|item| item.source.element == element)
        .collect()
}

/// The text of every glyph run of an element, one string per run.
fn texts(document: &LaidOutDocument, element: &str) -> Vec<String> {
    items(document, element)
        .into_iter()
        .filter_map(|item| match &item.primitive {
            Primitive::GlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn amounts_are_printed_exactly_as_supplied() {
    let document = lay_out("domestic");
    let positions = texts(&document, "positions");
    // A unit price with three decimals is not rounded to two.
    assert!(
        positions.iter().any(|t| t == "0,118\u{a0}€"),
        "{positions:?}"
    );
    assert!(
        positions.iter().any(|t| t == "1.200,00\u{a0}€"),
        "{positions:?}"
    );
    let totals = texts(&document, "totals");
    assert_eq!(
        totals,
        [
            "Summe netto",
            "1.888,20\u{a0}€",
            "zzgl. 19 % USt. auf 1.818,40\u{a0}€",
            "345,50\u{a0}€",
            "zzgl. 7 % USt. auf 69,80\u{a0}€",
            "4,89\u{a0}€",
            "Rechnungsbetrag",
            "2.238,59\u{a0}€",
            "Zu zahlen",
            "2.238,59\u{a0}€"
        ]
    );
}

#[test]
fn every_totals_row_is_printed_as_supplied_in_order() {
    // The composer prints the VAT rows it is given, 0 % rows included, in
    // the given order, with the note under the row.
    let mut document = demo("domestic");
    let mut exempt = TotalLine::new(
        TotalRole::Vat,
        "zzgl. 0 % USt. auf 9,00\u{a0}€",
        "0,00\u{a0}€",
    );
    exempt.note = Some("Steuerfrei nach § 4 Nr. 21 UStG".into());
    document.totals.insert(1, exempt);
    let laid_out = layout(&document, &classic()).unwrap().document;
    let totals = texts(&laid_out, "totals");
    assert_eq!(
        &totals[2..9],
        [
            "zzgl. 0 % USt. auf 9,00\u{a0}€",
            "0,00\u{a0}€",
            "Steuerfrei nach § 4 Nr. 21 UStG",
            "zzgl. 19 % USt. auf 1.818,40\u{a0}€",
            "345,50\u{a0}€",
            "zzgl. 7 % USt. auf 69,80\u{a0}€",
            "4,89\u{a0}€",
        ]
    );
}

/// Every label comes from the document: any language prints with the same
/// theme, and a label the theme needs but the document lacks is an error
/// naming it, not a gap on the invoice.
#[test]
fn labels_come_from_the_document() {
    let mut document = demo("domestic");
    document
        .labels
        .insert(Label::InvoiceNumber, "N° de facture".into());
    document
        .labels
        .insert(Label::ColDescription, "Désignation".into());
    let laid_out = layout(&document, &classic()).unwrap().document;
    assert!(texts(&laid_out, "info").contains(&"N° de facture".to_owned()));
    assert!(texts(&laid_out, "positions").contains(&"Désignation".to_owned()));

    document.labels.remove(&Label::Iban);
    document.labels.remove(&Label::Date);
    match layout(&document, &classic()) {
        Err(LayoutError::MissingLabels { labels }) => {
            assert_eq!(labels, [Label::Date, Label::Iban]);
        }
        other => panic!("{:?}", other.map(|l| l.warnings)),
    }
}

/// A draft without a number prints the page without the number and its
/// label.
#[test]
fn an_empty_number_leaves_its_row_out() {
    let mut document = demo("domestic");
    document.info.number = String::new();
    let laid_out = layout(&document, &classic()).unwrap().document;
    let info = texts(&laid_out, "info");
    assert_eq!(info[0], "Datum", "{info:?}");
    assert_eq!(laid_out.metadata.title.as_deref(), Some("Rechnung"));
}

#[test]
fn images_come_from_the_document() {
    // Without images nothing is printed in their place.
    let mut document = demo("single-position");
    let laid_out = layout(&document, &classic()).unwrap().document;
    assert!(!items(&laid_out, "logo").is_empty());
    assert!(!items(&laid_out, "side_image").is_empty());
    document.images.logo = None;
    document.images.side_image = None;
    let laid_out = layout(&document, &classic()).unwrap().document;
    assert!(items(&laid_out, "logo").is_empty());
    assert!(items(&laid_out, "side_image").is_empty());

    // A PNG keeps its proportions inside the theme's frame.
    let png = std::fs::read(bundled::workspace_dir().join("testdata/display/assets/logo-rgba.png"))
        .unwrap();
    document.images.logo = Some(PrintImage::Png(png));
    let laid_out = layout(&document, &classic()).unwrap().document;
    let logo = items(&laid_out, "logo");
    assert!(matches!(logo[0].primitive, Primitive::Image { .. }));

    // An image that cannot be printed is an error naming it, and can be
    // found before.
    let text = PrintImage::Svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><text y="5">A</text></svg>"#
            .into(),
    );
    assert!(matches!(check_image(&text), Err(PictureError::Svg(_))));
    document.images.logo = Some(text);
    match layout(&document, &classic()) {
        Err(LayoutError::Image { image, .. }) => assert_eq!(image, "images.logo"),
        other => panic!("{:?}", other.map(|l| l.warnings)),
    }
}

#[test]
fn the_delivery_address_is_printed_when_there_is_one() {
    let mut document = demo("domestic");
    let laid_out = layout(&document, &classic()).unwrap().document;
    assert!(items(&laid_out, "delivery").is_empty());
    let mut delivery = Party::new("Lager Nord", document.recipient.address.clone());
    delivery.address.lines = vec!["Hafenstraße 1".into()];
    document.delivery = Some(delivery);
    let laid_out = layout(&document, &classic()).unwrap().document;
    assert_eq!(
        texts(&laid_out, "delivery"),
        [
            "Lieferadresse",
            "Lager Nord",
            "Hafenstraße 1",
            "54321 Beispielstadt"
        ]
    );
}

/// A row the theme has no place for is an error: an invoice never silently
/// loses an amount.
#[test]
fn a_totals_row_the_theme_does_not_show_is_an_error() {
    let theme = classic_with(|json| {
        let totals = element(json, "totals");
        totals["rows"] = serde_json::json!(["net", "vat", "separator", "gross"]);
        totals["styles"] = serde_json::json!({});
    });
    let mut document = demo("domestic");
    assert!(matches!(
        layout(&document, &theme),
        Err(LayoutError::NotShown { .. })
    ));
    document.totals.retain(|line| line.role != TotalRole::Due);
    assert!(layout(&document, &theme).is_ok());
}

#[test]
fn layout_is_deterministic() {
    for name in ["domestic", "international"] {
        assert_eq!(lay_out(name), lay_out(name), "{name}");
    }
}

/// Documents longer than one page continue on following pages with the
/// sender, logo, a short heading and the footer; one-page invoices show no
/// page number.
#[test]
fn long_documents_continue_on_following_pages() {
    for (name, pages) in [
        ("domestic", 1),
        ("international", 1),
        ("long-texts", 2),
        ("mixed-tax", 1),
        ("many-positions", 3),
        ("sixty-positions", 4),
    ] {
        let document = lay_out(name);
        assert_eq!(document.pages.len(), pages, "{name}");
        let on = |page: usize, element: &str| {
            document.pages[page]
                .items
                .iter()
                .any(|item| item.source.element == element)
        };
        let last = pages - 1;
        assert!(on(last, "totals"), "{name}: totals on the last page");
        assert!(on(last, "payment"), "{name}: payment on the last page");
        for page in 0..pages {
            assert!(
                on(page, "sender") && on(page, "logo") && on(page, "footer"),
                "{name} p{page}"
            );
            assert_eq!(on(page, "recipient"), page == 0, "{name} p{page}");
            assert_eq!(on(page, "following_heading"), page > 0, "{name} p{page}");
            assert_eq!(on(page, "page_number"), pages > 1, "{name} p{page}");
            if page < last {
                assert!(!on(page, "totals"), "{name} p{page}");
            }
        }
    }
    // Following pages: the table continues below the short heading.
    let document = lay_out("many-positions");
    let top = document.pages[1]
        .items
        .iter()
        .find(|item| item.source.element == "positions")
        .unwrap()
        .source
        .rect;
    assert!((mm(top.origin.y) - 40.0).abs() <= 0.1, "{top:?}");
    let numbers: Vec<String> = (0..3)
        .map(|page| {
            document.pages[page]
                .items
                .iter()
                .filter(|item| item.source.element == "page_number")
                .filter_map(|item| match &item.primitive {
                    Primitive::GlyphRun { glyphs, .. } => {
                        Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(numbers, ["Seite 1 von 3", "Seite 2 von 3", "Seite 3 von 3"]);
}

/// Classic with a return line that names the contact person, and falls
/// back to the line without it where the full line does not fit even at
/// the smallest size.
fn classic_with_contact_person() -> Theme {
    classic_with(|json| {
        let line = element(json, "return_line");
        line["w"] = 70.into();
        line["min_size"] = 6.5.into();
        line["parts"] = serde_json::json!([
            "{issuer.name}",
            "{issuer.contact_person}",
            "{issuer.address.street_line}",
            "{issuer.address.locality_line}"
        ]);
        line["fallback_parts"] = serde_json::json!([
            "{issuer.name}",
            "{issuer.address.street_line}",
            "{issuer.address.locality_line}"
        ]);
    })
}

#[test]
fn the_return_line_falls_back_to_fewer_parts() {
    let theme = classic_with_contact_person();
    let mut document = demo("domestic");
    document.issuer.name = "Atelier Nord".into();
    document.issuer.contact_person = Some("Jürgen Müller".into());
    document.issuer.address.lines = vec!["Amselstraße 31".into()];
    document.issuer.address.postal_code = "86956".into();
    document.issuer.address.city = "Schongau".into();
    let result = layout(&document, &theme).unwrap();
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    assert_eq!(
        texts(&result.document, "return_line").concat(),
        "Atelier Nord · Jürgen Müller · Amselstraße 31 · 86956 Schongau"
    );
    for item in items(&result.document, "return_line") {
        if let Primitive::GlyphRun { size, .. } = &item.primitive {
            assert_eq!(size.millipoints(), 7000);
        }
    }
    // Without a contact person the part is left out with its separator.
    document.issuer.contact_person = None;
    let result = layout(&document, &theme).unwrap();
    assert_eq!(
        texts(&result.document, "return_line").concat(),
        "Atelier Nord · Amselstraße 31 · 86956 Schongau"
    );
    // The demo issuer is too long with the contact person: the fallback
    // leaves it out.
    let result = layout(&demo("domestic"), &theme).unwrap();
    assert!(
        matches!(
            result.warnings.first(),
            Some(LayoutWarning::Fallback { element }) if element == "return_line"
        ),
        "{:?}",
        result.warnings
    );
    assert_eq!(
        texts(&result.document, "return_line").concat(),
        "Musterfirma Design GmbH · Hauptstraße 12 · 12345 Musterstadt"
    );
}

/// A theme can print a document number of digits in groups: `26121042`
/// as `26 12 1042`, on every page. The data keeps the number.
#[test]
fn invoice_numbers_of_digits_are_grouped_for_print() {
    let theme = classic_with(|json| {
        json["document_number"] = serde_json::json!({ "groups": [2, 2] });
    });
    let mut document = demo("sixty-positions");
    document.info.number = "26121042".into();
    let result = layout(&document, &theme).unwrap();
    let info = texts(&result.document, "info");
    assert!(info.iter().any(|t| t == "26 12 1042"), "{info:?}");
    let following: String = result.document.pages[1]
        .items
        .iter()
        .filter(|item| item.source.element == "following_heading")
        .filter_map(|item| match &item.primitive {
            Primitive::GlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect();
    assert!(following.contains("26 12 1042"), "{following}");
    assert_eq!(document.info.number, "26121042");
    // Without the format the number prints as it is.
    let plain = layout(&document, &classic()).unwrap();
    assert!(
        texts(&plain.document, "info")
            .iter()
            .any(|t| t == "26121042")
    );
}

#[test]
fn english_documents_print_their_english_text() {
    let document = lay_out("international");
    assert_eq!(texts(&document, "heading"), ["Invoice"]);
    let totals = texts(&document, "totals");
    assert_eq!(totals[0], "Net total");
    assert!(
        totals.iter().any(|t| t.starts_with("Reverse charge")),
        "{totals:?}"
    );
}

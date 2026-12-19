//! M5 acceptance for the LayArt theme: InvoiceTool's invoice recreated as a
//! theme. Field positions match InvoiceTool's `resources/layout.xml` within
//! 0.1 mm, amounts and VAT rows are printed exactly as supplied, layout is
//! deterministic (guarantee G2). M6: longer documents continue on
//! following pages.
//!
//! The display-list dumps of every demo with LayArt are compared in
//! `tests/pagination.rs` (`tests/expected/pages/layart-*.txt`).

#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "../../../testdata/themes/layart.rs"]
mod layart;

use composer_core::display::{Item, LaidOutDocument, Primitive};
use composer_core::geometry::Length;
use composer_core::layout::{LayoutWarning, layout};
use composer_core::model::Decimal;
use composer_core::model::v1::{TaxCategory, VatLine};
use layart::{demo, layart};

fn lay_out(name: &str) -> LaidOutDocument {
    layout(&demo(name), &layart())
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

/// The baseline y (mm) of each glyph run of an element.
fn baselines(document: &LaidOutDocument, element: &str) -> Vec<f64> {
    items(document, element)
        .into_iter()
        .filter_map(|item| match &item.primitive {
            Primitive::GlyphRun { origin, .. } => Some(mm(origin.y)),
            _ => None,
        })
        .collect()
}

fn assert_near(what: &str, actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 0.1,
        "{what}: {actual:.3} mm, layout.xml says {expected:.3} mm"
    );
}

#[test]
fn element_frames_match_invoice_tool_layout_xml() {
    let document = lay_out("domestic");
    // (element, x, y, width, height) from InvoiceTool's resources/layout.xml.
    for (element, x, y, w, h) in [
        ("return_line", 23.0, 46.5, 79.0, 4.0),
        ("recipient", 26.0, 57.6, 90.0, 32.0),
        ("invoice_number", 50.0, 107.87, 75.0, 6.0),
        ("invoice_date", 128.0, 107.87, 62.0, 6.0),
        ("positions", 20.0, 117.0, 170.0, 94.0),
        ("signature", 20.0, 252.3, 65.0, 5.0),
    ] {
        let found = items(&document, element);
        let item = found
            .first()
            .unwrap_or_else(|| panic!("{element}: nothing drawn"));
        let rect = item.source.rect;
        assert_near(&format!("{element} x"), mm(rect.origin.x), x);
        assert_near(&format!("{element} y"), mm(rect.origin.y), y);
        assert_near(&format!("{element} width"), mm(rect.size.width), w);
        assert_near(&format!("{element} height"), mm(rect.size.height), h);
    }
    // The totals block starts at the totals area and is as wide.
    let totals = items(&document, "totals")[0].source.rect;
    assert_near("totals x", mm(totals.origin.x), 128.0);
    assert_near("totals y", mm(totals.origin.y), 210.0);
    assert_near("totals width", mm(totals.size.width), 62.0);
}

#[test]
fn baselines_match_invoice_tool() {
    let document = lay_out("domestic");
    // InvoiceTool sets the first baseline 0.8 em below the top of a field.
    let em = |points: f64| points * 25.4 / 72.0;
    // The heading baseline of invoice_template.pdf (111.2565 mm), which the
    // invoice number and date share.
    assert_near("heading", baselines(&document, "heading")[0], 111.2565);
    assert_near(
        "number",
        baselines(&document, "invoice_number")[0],
        111.2565,
    );
    assert_near("date", baselines(&document, "invoice_date")[0], 111.2565);
    // Recipient: 12 pt, 5.08 mm line spacing.
    let recipient = baselines(&document, "recipient");
    assert_near("recipient line 1", recipient[0], 57.6 + 0.8 * em(12.0));
    assert_near(
        "recipient line 2",
        recipient[1],
        57.6 + 5.08 + 0.8 * em(12.0),
    );
    // Positions: the first row's baseline, then the next row at
    // row height 10.2 mm + position spacing 3.5 mm (one-line rows).
    let quantities = baselines(&document, "positions");
    assert_near("first position", quantities[0], 117.0 + 0.8 * em(10.0));
    // Totals: rows from the top padding at 5.4 mm.
    let totals = baselines(&document, "totals");
    assert_near("subtotal", totals[0], 210.0 + 2.0 + 0.8 * em(11.0));
    assert_near(
        "first VAT row",
        totals[2],
        210.0 + 2.0 + 5.4 + 0.8 * em(11.0),
    );
    // Footer: first block at 269.4 mm, 8.73 pt, 3.8 mm line spacing.
    let footer = baselines(&document, "footer");
    assert_near("footer", footer[0], 269.4 + 0.8 * em(8.73));
}

#[test]
fn template_rules_are_where_invoice_template_pdf_draws_them() {
    let document = lay_out("domestic");
    let line = |element: &str| match &items(&document, element)[0].primitive {
        Primitive::Line { from, to, stroke } => (
            mm(from.x),
            mm(from.y),
            mm(to.x),
            mm(to.y),
            mm(stroke.width) * 72.0 / 25.4,
        ),
        other => panic!("{element}: {other:?}"),
    };
    let (x0, y0, x1, y1, width) = line("heading_rule");
    assert_near("heading rule y", y0, 114.0);
    assert_near("heading rule end", y1, 114.0);
    assert_near("heading rule from", x0, 20.0);
    assert_near("heading rule to", x1, 190.0);
    assert!((width - 1.0).abs() < 0.01, "{width} pt");
    let (_, y0, _, _, _) = line("footer_rule");
    assert_near("footer rule", y0, 267.35);
}

#[test]
fn amounts_are_printed_exactly_as_supplied() {
    let document = lay_out("domestic");
    let positions = texts(&document, "positions");
    // A unit price with three decimals is not rounded to two.
    assert!(
        positions.iter().any(|t| t == "á 0,118\u{a0}€"),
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
            "Zwischensumme",
            "1.888,20\u{a0}€",
            "+ 19 % MwSt.",
            "345,50\u{a0}€",
            "+ 7 % MwSt.",
            "4,89\u{a0}€",
            "Rechnungsbetrag",
            "2.238,59\u{a0}€"
        ]
    );
}

#[test]
fn every_vat_row_is_printed_as_supplied_in_order() {
    // InvoiceTool hides 0 % rows; the composer prints what it is given, in
    // the given order, with the exemption reason under the row.
    let mut document = demo("domestic");
    let mut exempt = VatLine::new(
        Some(TaxCategory::Exempt),
        Decimal::parse("0").unwrap(),
        Decimal::parse("9.00").unwrap(),
        Decimal::parse("0.00").unwrap(),
    );
    exempt.exemption_reason = Some("Steuerfrei nach § 4 Nr. 21 UStG".into());
    document.totals.vat.push(exempt);
    document.totals.vat.swap(0, 2);
    let laid_out = layout(&document, &layart()).unwrap().document;
    let totals = texts(&laid_out, "totals");
    assert_eq!(
        &totals[2..9],
        [
            "+ 0 % MwSt.",
            "0,00\u{a0}€",
            "Steuerfrei nach § 4 Nr. 21 UStG",
            "+ 7 % MwSt.",
            "4,89\u{a0}€",
            "+ 19 % MwSt.",
            "345,50\u{a0}€",
        ]
    );
}

#[test]
fn layout_is_deterministic() {
    for name in ["domestic", "international"] {
        assert_eq!(lay_out(name), lay_out(name), "{name}");
    }
}

/// M6: documents longer than one page continue on following pages with
/// the LayArt logo, a short heading and the footer; page 1 keeps every
/// position of M5, and one-page invoices show no page number.
#[test]
fn long_documents_continue_on_following_pages() {
    for (name, pages) in [
        ("domestic", 1),
        ("international", 1),
        ("long-texts", 1),
        ("mixed-tax", 2),
        ("many-positions", 4),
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
        assert!(on(last, "signature"), "{name}: signature on the last page");
        for page in 0..pages {
            assert!(on(page, "logo") && on(page, "footer"), "{name} p{page}");
            assert_eq!(on(page, "recipient"), page == 0, "{name} p{page}");
            assert_eq!(on(page, "following_heading"), page > 0, "{name} p{page}");
            assert_eq!(on(page, "page_number"), pages > 1, "{name} p{page}");
            if page < last {
                assert!(!on(page, "totals"), "{name} p{page}");
            }
        }
    }
    // Following pages: the table continues at 47 mm, below its heading rule.
    let document = lay_out("many-positions");
    let top = document.pages[1]
        .items
        .iter()
        .find(|item| item.source.element == "positions")
        .unwrap()
        .source
        .rect;
    assert_near("following table y", mm(top.origin.y), 47.0);
    assert_near("following table h", mm(top.size.height), 164.0);
    let numbers: Vec<String> = (0..4)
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
    assert_eq!(
        numbers,
        [
            "Seite 1 von 4",
            "Seite 2 von 4",
            "Seite 3 von 4",
            "Seite 4 von 4"
        ]
    );
}

/// The totals of `mixed-tax` (six VAT rows with exemption reasons) are
/// taller than LayArt's totals area: the end of the invoice moves up as a
/// group, and the last position goes along to page 2 so that the totals
/// are not alone there.
#[test]
fn tall_totals_move_up_with_the_last_position() {
    let document = lay_out("mixed-tax");
    let rows = |page: usize| -> std::collections::BTreeSet<String> {
        document.pages[page]
            .items
            .iter()
            .filter(|item| item.source.element == "positions")
            .filter_map(|item| item.source.data_path.clone())
            .filter_map(|path| path.split('.').next().map(str::to_owned))
            .collect()
    };
    assert_eq!(rows(0).len(), 6);
    assert_eq!(rows(1).len(), 1);
    let totals = document.pages[1]
        .items
        .iter()
        .find(|item| item.source.element == "totals")
        .unwrap()
        .source
        .rect;
    assert!(mm(totals.origin.y) < 210.0, "moved up: {totals:?}");
    // Nothing of the end group reaches below page.flow_bottom (262 mm).
    for item in &document.pages[1].items {
        if ["totals", "closing", "signature"].contains(&item.source.element.as_str())
            && let Primitive::GlyphRun { origin, .. } = &item.primitive
        {
            assert!(mm(origin.y) <= 262.0, "{}", item.source.element);
        }
    }
}

/// The return line: issuer, contact person, street and locality, as
/// InvoiceTool's template renderer prints it, at 9 pt. A longer sender line
/// may shrink to 8.5 pt; one that does not fit even then leaves out the
/// contact person (who is also in the footer).
#[test]
fn the_return_line_names_the_contact_person_and_keeps_its_size() {
    let mut document = demo("domestic");
    document.issuer.name = "LayArt".into();
    document.issuer.contact_person = Some("Jürgen Müller".into());
    document.issuer.address.lines = vec!["Amselstraße 31".into()];
    document.issuer.address.postal_code = "86956".into();
    document.issuer.address.city = "Schongau".into();
    let result = layout(&document, &layart()).unwrap();
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let runs = texts(&result.document, "return_line");
    assert_eq!(
        runs.concat(),
        "LayArt · Jürgen Müller · Amselstraße 31 · 86956 Schongau"
    );
    for item in items(&result.document, "return_line") {
        if let Primitive::GlyphRun { size, .. } = &item.primitive {
            assert_eq!(size.millipoints(), 9000);
        }
    }
    // Without a contact person the part is left out with its separator.
    document.issuer.contact_person = None;
    let result = layout(&document, &layart()).unwrap();
    assert_eq!(
        texts(&result.document, "return_line").concat(),
        "LayArt · Amselstraße 31 · 86956 Schongau"
    );
    // The demo issuer is too long with the contact person: the fallback
    // leaves it out, and needs slightly less than 9 pt.
    let result = layout(&demo("domestic"), &layart()).unwrap();
    assert!(
        matches!(
            result.warnings.as_slice(),
            [
                LayoutWarning::Fallback { element },
                LayoutWarning::Shrunk { element: shrunk, size },
            ] if element == "return_line" && shrunk == "return_line" && size.millipoints() == 8500
        ),
        "{:?}",
        result.warnings
    );
    assert_eq!(
        texts(&result.document, "return_line").concat(),
        "Musterfirma Design GmbH · Hauptstraße 12 · 12345 Musterstadt"
    );
    assert!(
        texts(&result.document, "footer")
            .iter()
            .any(|t| t == "Erika Mustermann")
    );
}

/// LayArt prints an invoice number of digits as InvoiceTool's template
/// renderer did: `26121042` as `26 12 1042`, in the heading and on
/// following pages. The data keeps the number.
#[test]
fn invoice_numbers_of_digits_are_grouped_for_print() {
    let mut document = demo("sixty-positions");
    document.info.number = "26121042".into();
    let result = layout(&document, &layart()).unwrap();
    assert_eq!(
        texts(&result.document, "invoice_number").concat(),
        "Nr.: 26 12 1042"
    );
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
    assert!(following.ends_with("Nr.: 26 12 1042"), "{following}");
    assert_eq!(document.info.number, "26121042");
}

/// LayArt invoices have no introductory text, even when the document
/// supplies one.
#[test]
fn there_is_no_introductory_text() {
    let document = demo("domestic");
    assert!(document.texts.introduction.is_some());
    let laid_out = lay_out("domestic");
    assert!(items(&laid_out, "introduction").is_empty());
    let all: Vec<String> = laid_out.pages[0]
        .items
        .iter()
        .filter_map(|item| match &item.primitive {
            Primitive::GlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect())
            }
            _ => None,
        })
        .collect();
    assert!(!all.iter().any(|t| t.contains("Sehr geehrter")), "{all:?}");
}

#[test]
fn english_documents_use_the_english_labels_and_formats() {
    let document = lay_out("international");
    assert_eq!(texts(&document, "heading"), ["Invoice"]);
    let totals = texts(&document, "totals");
    assert_eq!(totals[0], "Subtotal");
    assert!(
        totals.iter().any(|t| t.starts_with("Reverse charge")),
        "{totals:?}"
    );
}

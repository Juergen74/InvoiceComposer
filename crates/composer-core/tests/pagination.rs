//! M6 acceptance: pagination with every bundled theme (LayArt, Classic,
//! Modern) and every demo document.
//!
//! - Documents of any length paginate: no position is split, positions stay
//!   in order, the table header repeats, the totals, closing text and
//!   payment information are on the last page, page numbers are right.
//! - Overflow of a fixed element is still an error naming the element and
//!   both sizes; so is a row or an end of document that no page can hold.
//! - Golden display-list dumps for every demo × theme
//!   (`tests/expected/pages/<theme>-<demo>.txt`), compared on all three CI
//!   platforms (guarantee G2). After an intended change, rewrite them with
//!   `INVOICECOMPOSER_BLESS=1 cargo test -p composer-core --test pagination`
//!   and review the diff.

#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "../../../testdata/themes/bundled.rs"]
mod bundled;
#[path = "../../../testdata/themes/dump.rs"]
mod dump;

use std::collections::BTreeSet;
use std::path::Path;

use bundled::{DEMOS, THEMES, demo, theme, workspace_dir};
use composer_core::display::{LaidOutDocument, Primitive};
use composer_core::layout::{LayoutError, layout};
use composer_core::model::v1::{InvoiceDocument, RichText};
use composer_core::theme::{Theme, ThemeError};

fn lay_out(theme_name: &str, document: &str) -> LaidOutDocument {
    layout(&demo(document), &theme(theme_name))
        .unwrap_or_else(|e| panic!("{theme_name} × {document}: {e}"))
        .document
}

/// The index of the position a data path belongs to (`positions[3].…`).
fn position_of(path: &str) -> Option<usize> {
    path.strip_prefix("positions[")?
        .split(']')
        .next()?
        .parse()
        .ok()
}

fn text_of(document: &LaidOutDocument, page: usize, element: &str) -> String {
    document.pages[page]
        .items
        .iter()
        .filter(|item| item.source.element == element)
        .filter_map(|item| match &item.primitive {
            Primitive::GlyphRun { glyphs, .. } => {
                Some(glyphs.iter().map(|g| g.text.as_str()).collect::<String>())
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn on(document: &LaidOutDocument, page: usize, element: &str) -> bool {
    document.pages[page]
        .items
        .iter()
        .any(|item| item.source.element == element)
}

#[test]
fn every_demo_paginates_with_every_theme() {
    for theme_name in THEMES {
        let loaded = theme(theme_name);
        for name in DEMOS {
            let source = demo(name);
            let document = layout(&source, &loaded)
                .unwrap_or_else(|e| panic!("{theme_name} × {name}: {e}"))
                .document;
            let at = format!("{theme_name} × {name}");
            let count = document.pages.len();
            // Every position on exactly one page, in order.
            let mut seen: Vec<(usize, usize)> = Vec::new();
            for (page, content) in document.pages.iter().enumerate() {
                let here: BTreeSet<usize> = content
                    .items
                    .iter()
                    .filter(|item| item.source.element == "positions")
                    .filter_map(|item| item.source.data_path.as_deref())
                    .filter_map(position_of)
                    .collect();
                seen.extend(here.into_iter().map(|position| (position, page)));
            }
            seen.sort_unstable();
            let positions: Vec<usize> = seen.iter().map(|(p, _)| *p).collect();
            assert_eq!(
                positions,
                (0..source.positions.len()).collect::<Vec<_>>(),
                "{at}: every position exactly once"
            );
            assert!(
                seen.windows(2).all(|w| w[0].1 <= w[1].1),
                "{at}: positions in order"
            );
            // The end of the document is on the last page only.
            for page in 0..count {
                assert_eq!(
                    on(&document, page, "totals"),
                    page + 1 == count,
                    "{at} p{page}"
                );
            }
            // Page numbers only when there are several pages, and right.
            for page in 0..count {
                let number = text_of(&document, page, "page_number");
                if count == 1 {
                    assert!(number.is_empty(), "{at}: {number}");
                } else {
                    let expected = if source.language.as_str() == "en" {
                        format!("Page {} of {count}", page + 1)
                    } else {
                        format!("Seite {} von {count}", page + 1)
                    };
                    assert_eq!(number, expected, "{at} p{page}");
                }
            }
        }
    }
}

#[test]
fn long_documents_need_more_pages() {
    for theme_name in THEMES {
        let pages = |name: &str| lay_out(theme_name, name).pages.len();
        assert_eq!(pages("single-position"), 1, "{theme_name}");
        let twelve = pages("twelve-positions");
        let sixty = pages("sixty-positions");
        assert!(
            twelve >= 1 && sixty > twelve && sixty >= 3,
            "{theme_name}: {twelve} {sixty}"
        );
    }
}

/// Classic and Modern repeat the table header on every page with rows.
#[test]
fn the_table_header_repeats() {
    for theme_name in ["classic", "modern"] {
        let document = lay_out(theme_name, "sixty-positions");
        for (page, content) in document.pages.iter().enumerate() {
            let rows = content
                .items
                .iter()
                .any(|item| item.source.element == "positions" && item.source.data_path.is_some());
            let header = content.items.iter().any(|item| {
                item.source.element == "positions"
                    && item.source.data_path.is_none()
                    && matches!(&item.primitive, Primitive::GlyphRun { glyphs, .. }
                        if glyphs.iter().map(|g| g.text.as_str()).collect::<String>() == "Beschreibung")
            });
            assert_eq!(header, rows, "{theme_name} p{page}");
        }
    }
}

/// Classic: the totals follow the last row, and closing text and payment
/// information follow the totals.
#[test]
fn the_end_of_the_document_follows_the_last_row() {
    let document = lay_out("classic", "sixty-positions");
    let last = document.pages.len() - 1;
    let top = |element: &str| -> f64 {
        document.pages[last]
            .items
            .iter()
            .filter(|item| item.source.element == element)
            .filter_map(|item| match &item.primitive {
                Primitive::GlyphRun { origin, .. } => Some(origin.y.to_mm()),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min)
    };
    let bottom_of_rows = document.pages[last]
        .items
        .iter()
        .filter(|item| item.source.element == "positions" && item.source.data_path.is_some())
        .filter_map(|item| match &item.primitive {
            Primitive::GlyphRun { origin, .. } => Some(origin.y.to_mm()),
            _ => None,
        })
        .fold(0.0, f64::max);
    assert!(bottom_of_rows < top("totals"));
    assert!(top("totals") < top("payment"));
    // Nothing of it below page.flow_bottom (263 mm).
    for item in &document.pages[last].items {
        if ["totals", "closing", "additional", "payment"].contains(&item.source.element.as_str()) {
            assert!(
                item.source.rect.origin.y.to_mm() + item.source.rect.size.height.to_mm() <= 263.0,
                "{}",
                item.source.element
            );
        }
    }
}

#[test]
fn layout_is_deterministic() {
    for theme_name in THEMES {
        for name in ["sixty-positions", "mixed-tax"] {
            assert_eq!(lay_out(theme_name, name), lay_out(theme_name, name));
        }
    }
}

#[test]
fn display_lists_match_the_expected_dumps() {
    let bless = std::env::var_os("INVOICECOMPOSER_BLESS").is_some();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected/pages");
    for theme_name in THEMES {
        let loaded = theme(theme_name);
        for name in DEMOS {
            let document = layout(&demo(name), &loaded).unwrap().document;
            let out = dump::dump(&document);
            let path = dir.join(format!("{theme_name}-{name}.txt"));
            if bless {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&path, &out).unwrap();
                continue;
            }
            let expected = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e} (bless to create it)", path.display()));
            if out != expected {
                let line = expected
                    .lines()
                    .zip(out.lines())
                    .position(|(a, b)| a != b)
                    .unwrap_or(0);
                panic!(
                    "{theme_name} × {name}: display list differs from {} at line {}:\n expected: {:?}\n   actual: {:?}",
                    path.display(),
                    line + 1,
                    expected.lines().nth(line),
                    out.lines().nth(line)
                );
            }
        }
    }
}

fn overflow(result: Result<composer_core::layout::Layout, LayoutError>) -> (String, f64, f64) {
    match result {
        Err(LayoutError::Overflow {
            element,
            required,
            available,
        }) => (element, required.to_mm(), available.to_mm()),
        other => panic!("expected an overflow, got {:?}", other.map(|l| l.warnings)),
    }
}

fn long_text(paragraph: &str, times: usize) -> RichText {
    RichText::plain(vec![paragraph; times].join("\n"))
}

/// Fixed elements (outside the flow) do not grow: overflow is an error
/// with the element and both sizes, as in M5.
#[test]
fn fixed_elements_still_overflow_with_their_name() {
    let mut document: InvoiceDocument = demo("domestic");
    document.recipient.address.lines = (1..=12).map(|n| format!("Zeile {n}")).collect();
    for theme_name in THEMES {
        let (element, required, available) = overflow(layout(&document, &theme(theme_name)));
        assert_eq!(element, "recipient", "{theme_name}");
        assert!(required > available, "{theme_name}: {required} {available}");
    }
}

/// A position taller than a whole following page cannot be placed without
/// splitting it, which the composer never does.
#[test]
fn a_position_taller_than_a_page_is_an_overflow() {
    let mut document = demo("single-position");
    document.positions[0].details = Some(
        (1..=120)
            .map(|n| format!("Detailzeile {n}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    for theme_name in THEMES {
        let (element, required, available) = overflow(layout(&document, &theme(theme_name)));
        assert_eq!(element, "positions", "{theme_name}");
        assert!(required > available, "{theme_name}: {required} {available}");
    }
}

/// An end of the document (totals, closing text, …) that does not fit even
/// a page of its own is an overflow naming its lowest element.
#[test]
fn an_end_taller_than_a_page_is_an_overflow() {
    let mut document = demo("domestic");
    document.texts.closing = Some(long_text(
        "Wir bedanken uns für die angenehme Zusammenarbeit.",
        80,
    ));
    for theme_name in THEMES {
        let (element, required, available) = overflow(layout(&document, &theme(theme_name)));
        assert!(
            ["closing", "signature", "payment"].contains(&element.as_str()),
            "{theme_name}: {element}"
        );
        assert!(required > available, "{theme_name}: {required} {available}");
    }
}

fn classic_json() -> serde_json::Value {
    let text = std::fs::read_to_string(workspace_dir().join("themes/classic/theme.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn element<'j>(json: &'j mut serde_json::Value, id: &str) -> &'j mut serde_json::Value {
    json["elements"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|e| e["id"] == id)
        .unwrap()
}

fn check(json: &serde_json::Value) -> Result<(), ThemeError> {
    Theme::check_json(&json.to_string())
}

#[test]
fn the_bundled_themes_load_without_warnings() {
    for theme_name in THEMES {
        assert!(theme(theme_name).warnings().is_empty(), "{theme_name}");
    }
    check(&classic_json()).unwrap();
}

#[test]
fn page_rules_are_checked_when_the_theme_is_loaded() {
    let message = |json: &serde_json::Value| check(json).unwrap_err().to_string();

    // The table is on the pages it has rows on.
    let mut json = classic_json();
    element(&mut json, "positions")["pages"] = "all".into();
    assert!(
        message(&json).contains("every page it has rows on"),
        "{}",
        message(&json)
    );

    // The totals are on the last page.
    let mut json = classic_json();
    element(&mut json, "totals")["pages"] = "first".into();
    assert!(message(&json).contains("last page"), "{}", message(&json));

    // Page numbers are not part of the flow.
    let mut json = classic_json();
    element(&mut json, "payment")["rows"][0]["value"] = "{page.number}".into();
    assert!(message(&json).contains("page number"), "{}", message(&json));
    let mut json = classic_json();
    element(&mut json, "totals")["labels"]["net_total"] = "{label.page}".into();
    assert!(message(&json).contains("page number"), "{}", message(&json));

    // Anchors stay inside or outside the flow.
    let mut json = classic_json();
    element(&mut json, "footer_rule")["anchor"] = serde_json::json!({ "below": "totals" });
    assert!(
        message(&json).contains("part of the flow"),
        "{}",
        message(&json)
    );
    let mut json = classic_json();
    element(&mut json, "closing")["anchor"] = serde_json::json!({ "below": "heading" });
    assert!(
        message(&json).contains("last page can only follow"),
        "{}",
        message(&json)
    );

    // multi_page_only is for elements outside the flow.
    let mut json = classic_json();
    element(&mut json, "closing")["multi_page_only"] = true.into();
    assert!(
        message(&json).contains("multi_page_only"),
        "{}",
        message(&json)
    );

    // An element on the last page must end above page.flow_bottom.
    let mut json = classic_json();
    element(&mut json, "closing")["y"] = 270.into();
    assert!(message(&json).contains("flow_bottom"), "{}", message(&json));
    let mut json = classic_json();
    json["page"]["flow_bottom"] = 300.into();
    assert!(message(&json).contains("flow_bottom"), "{}", message(&json));

    // Unknown page values and fields are rejected.
    let mut json = classic_json();
    element(&mut json, "sender")["pages"] = "second".into();
    assert!(check(&json).is_err());
    let mut json = classic_json();
    element(&mut json, "sender")["text"] = "{page.total}".into();
    assert!(message(&json).contains("page.total"), "{}", message(&json));
}

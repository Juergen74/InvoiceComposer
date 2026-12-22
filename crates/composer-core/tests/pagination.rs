//! M6 acceptance: pagination with every bundled theme (Classic, Modern)
//! and every demo document.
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
use composer_core::model::v1::{Label, PrintDocument, RichText};
use composer_core::theme::{Theme, ThemeError};

fn lay_out(theme_name: &str, document: &str) -> LaidOutDocument {
    layout(&demo(document), &theme(theme_name))
        .unwrap_or_else(|e| panic!("{theme_name} × {document}: {e}"))
        .document
}

/// The index of the position a data path belongs to (`positions[3].…`).
/// Page totals show a position's running total without being part of its
/// row.
fn position_of(path: &str) -> Option<usize> {
    if path.ends_with(".running_total") {
        return None;
    }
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

/// The texts and data paths of the page totals on a page, top to bottom.
fn page_totals(document: &LaidOutDocument, page: usize) -> Vec<(String, String)> {
    document.pages[page]
        .items
        .iter()
        .filter_map(|item| {
            let path = item.source.data_path.as_deref()?;
            match &item.primitive {
                Primitive::GlyphRun { glyphs, .. } if path.ends_with(".running_total") => Some((
                    glyphs.iter().map(|g| g.text.as_str()).collect(),
                    path.to_owned(),
                )),
                _ => None,
            }
        })
        .collect()
}

/// A page the table continues from ends with the subtotal of everything up
/// to its last row, and the next page starts with the same amount carried
/// forward. Both show the running total of that row as supplied.
#[test]
fn pages_the_table_continues_on_show_the_subtotal() {
    for theme_name in THEMES {
        for name in DEMOS {
            let source = demo(name);
            let document = lay_out(theme_name, name);
            let at = format!("{theme_name} × {name}");
            // The last position on each page, for pages with rows.
            let last: Vec<Option<usize>> = document
                .pages
                .iter()
                .map(|page| {
                    page.items
                        .iter()
                        .filter_map(|item| position_of(item.source.data_path.as_deref()?))
                        .max()
                })
                .collect();
            for page in 0..document.pages.len() {
                let mut expected = Vec::new();
                let mut show = |label: Label, position: usize| {
                    let path = format!("positions[{position}].running_total");
                    expected.push((source.labels[&label].clone(), path.clone()));
                    expected.push((source.positions[position].running_total.clone(), path));
                };
                if let (Some(before), Some(_)) =
                    (page.checked_sub(1).and_then(|p| last[p]), last[page])
                {
                    show(Label::CarriedForward, before);
                }
                if let (Some(here), Some(Some(_))) = (last[page], last.get(page + 1)) {
                    show(Label::Subtotal, here);
                }
                assert_eq!(page_totals(&document, page), expected, "{at} p{page}");
            }
        }
    }
}

/// A theme prints either, both or none of the two lines.
#[test]
fn page_totals_are_the_theme_s_choice() {
    let labels = |theme: &Theme| -> BTreeSet<String> {
        let document = layout(&demo("sixty-positions"), theme).unwrap().document;
        (0..document.pages.len())
            .flat_map(|page| page_totals(&document, page))
            .map(|(text, _)| text)
            .filter(|text| !text.contains('€'))
            .collect()
    };
    for theme_name in THEMES {
        let remove = |label: &str, fields: &[&str]| {
            theme_variant(theme_name, label, |table| {
                for field in fields {
                    table.as_object_mut().unwrap().remove(*field);
                }
            })
        };
        let only_foot = remove("only-subtotal", &["carried_forward"]);
        assert_eq!(labels(&only_foot), ["Zwischensumme".to_owned()].into());
        let only_top = remove("only-carried", &["subtotal"]);
        assert_eq!(labels(&only_top), ["Übertrag".to_owned()].into());
        let none = remove("no-totals", &["subtotal", "carried_forward"]);
        assert!(labels(&none).is_empty());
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
    let mut document: PrintDocument = demo("domestic");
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
    element(&mut json, "payment")["rows"][0]["value"] = "{label.page}".into();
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

/// A bundled theme folder copied to a temporary folder with its
/// `positions` element changed.
fn theme_variant(theme_name: &str, label: &str, change: impl Fn(&mut serde_json::Value)) -> Theme {
    let source = workspace_dir().join("themes").join(theme_name);
    let target =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("variant-{theme_name}-{label}"));
    let _ = std::fs::remove_dir_all(&target);
    copy_dir(&source, &target);
    let path = target.join("theme.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    change(element(&mut json, "positions"));
    std::fs::write(&path, json.to_string()).unwrap();
    Theme::load_with(&target, &composer_core::theme::ThemeOptions::new()).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            copy_dir(&path, &to.join(entry.file_name()));
        } else {
            std::fs::copy(&path, to.join(entry.file_name())).unwrap();
        }
    }
}

/// The first `count` positions of `sixty-positions` (the totals stay as
/// they are: the layout never checks them).
fn first_positions(count: usize) -> PrintDocument {
    let mut document = demo("sixty-positions");
    document.positions.truncate(count);
    document
}

/// The tops of the rows on a page (one value per position).
fn row_tops(document: &LaidOutDocument, page: usize) -> Vec<f64> {
    let mut tops: Vec<(usize, f64)> = document.pages[page]
        .items
        .iter()
        .filter(|item| item.source.element == "positions")
        .filter_map(|item| {
            let position = position_of(item.source.data_path.as_deref()?)?;
            match &item.primitive {
                Primitive::GlyphRun { origin, .. } => Some((position, origin.y.to_mm())),
                _ => None,
            }
        })
        .collect();
    tops.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    tops.dedup_by_key(|t| t.0);
    tops.into_iter().map(|t| t.1).collect()
}

/// When the end of the document misses the last page by a little, the rows
/// of that page move closer together (never below `row_gap_min`) instead of
/// sending the totals to a new page; it never needs more pages than fixed
/// gaps would.
#[test]
fn rows_move_closer_so_that_the_totals_fit() {
    for theme_name in THEMES {
        let flexible = theme(theme_name);
        let fixed = theme_variant(theme_name, "fixed", |table| {
            let gap = table["row_gap"].clone();
            table["row_gap_min"] = gap.clone();
            table["row_gap_max"] = gap;
        });
        let saved: Vec<usize> = (2..=40)
            .filter(|&count| {
                let document = first_positions(count);
                let a = layout(&document, &fixed).unwrap().document.pages.len();
                let b = layout(&document, &flexible).unwrap().document.pages.len();
                assert!(b <= a, "{theme_name} {count}: {b} > {a}");
                b < a
            })
            .collect();
        assert!(
            !saved.is_empty(),
            "{theme_name}: squeezing never saved a page"
        );
        // The squeezed gaps stay within the theme's minimum.
        // The first two rows of the squeezed page are closer than with
        // fixed gaps (where the last row went to a new page instead).
        let document = layout(&first_positions(saved[0]), &flexible)
            .unwrap()
            .document;
        let last = document.pages.len() - 1;
        let squeezed = row_tops(&document, last);
        let fixed_document = layout(&first_positions(saved[0]), &fixed).unwrap().document;
        let preferred = row_tops(&fixed_document, last);
        assert!(squeezed.len() >= 2 && preferred.len() >= 2, "{theme_name}");
        assert_eq!(squeezed[0], preferred[0], "{theme_name}");
        assert!(
            squeezed[1] < preferred[1],
            "{theme_name}: rows moved closer"
        );
    }
}

/// Pages the table continues from spread their rows (up to
/// `row_gap_max`), so less room is left empty at their bottom.
#[test]
fn rows_spread_on_pages_the_table_continues_from() {
    for theme_name in THEMES {
        let flexible = lay_out(theme_name, "sixty-positions");
        let fixed = theme_variant(theme_name, "fixed", |table| {
            let gap = table["row_gap"].clone();
            table["row_gap_min"] = gap.clone();
            table["row_gap_max"] = gap;
        });
        let fixed = layout(&demo("sixty-positions"), &fixed).unwrap().document;
        assert_eq!(flexible.pages.len(), fixed.pages.len(), "{theme_name}");
        let page = 1;
        let a = row_tops(&fixed, page);
        let b = row_tops(&flexible, page);
        assert_eq!(a.len(), b.len(), "{theme_name}: same rows");
        assert!(b.last() >= a.last(), "{theme_name}: spread");
        assert_eq!(a.first(), b.first(), "{theme_name}: first row unchanged");
    }
}

/// One position with the totals that do not fit under it on page 1: the
/// position stays on page 1, the end of the document continues on page 2
/// (with the following-page header, the footer and page numbers). No page
/// with an empty table is ever made.
#[test]
fn a_single_position_keeps_page_one_and_the_totals_continue() {
    for theme_name in THEMES {
        let loaded = theme(theme_name);
        // The longest details that still fit page 1 next to nothing else.
        let mut lines = 1;
        let mut found = None;
        while lines < 200 {
            let mut document = demo("single-position");
            document.positions[0].details = Some(
                (1..=lines)
                    .map(|n| format!("Detailzeile {n}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            match layout(&document, &loaded) {
                Ok(result) if result.document.pages.len() == 2 => {
                    found = Some(result.document);
                    break;
                }
                Ok(_) => lines += 1,
                Err(error) => panic!("{theme_name} {lines}: {error}"),
            }
        }
        let document = found.unwrap_or_else(|| panic!("{theme_name}: never two pages"));
        let rows = |page: usize| {
            document.pages[page]
                .items
                .iter()
                .filter(|item| item.source.element == "positions")
                .filter(|item| item.source.data_path.is_some())
                .count()
        };
        assert!(rows(0) > 0, "{theme_name}: the position is on page 1");
        assert_eq!(rows(1), 0, "{theme_name}: page 2 has no rows");
        assert!(on(&document, 1, "totals"), "{theme_name}");
        assert!(!on(&document, 0, "totals"), "{theme_name}");
    }
}

/// A first position taller than page 1's table area is an overflow error
/// naming the table, rather than a page 1 with an empty table.
#[test]
fn page_one_never_has_an_empty_table() {
    let mut document = demo("single-position");
    for theme_name in THEMES {
        let loaded = theme(theme_name);
        let mut lines = 1;
        loop {
            document.positions[0].details = Some(
                (1..=lines)
                    .map(|n| format!("Detailzeile {n}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            match layout(&document, &loaded) {
                Ok(result) => {
                    let first_page_rows = result.document.pages[0]
                        .items
                        .iter()
                        .any(|item| item.source.element == "positions");
                    assert!(
                        first_page_rows,
                        "{theme_name} {lines}: empty table on page 1"
                    );
                    lines += 1;
                }
                Err(LayoutError::Overflow { element, .. }) => {
                    assert_eq!(element, "positions", "{theme_name}");
                    break;
                }
                Err(error) => panic!("{theme_name}: {error}"),
            }
            assert!(lines < 400, "{theme_name}");
        }
    }
}

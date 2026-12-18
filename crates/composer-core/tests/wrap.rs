//! M2 acceptance for line breaking: rules on small cases, and the demo
//! texts against expected line breaks in `tests/expected/wrap.txt`.
//!
//! The expected file was cross-checked with an independent greedy
//! line breaker on HarfBuzz advances. After an intended change, rewrite it
//! with `INVOICECOMPOSER_BLESS=1 cargo test -p composer-core --test wrap`
//! and review the diff.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::fmt::Write as _;
use std::path::Path;

use common::{lato, source_sans, source_sans_bold};
use composer_core::display::{FontSet, Item, Length, Point, Primitive, Rect, Rgb, SourceTag};
use composer_core::layout::text::{TextPlacement, text_items};
use composer_core::model::v1::{InvoiceDocument, RichText};
use composer_core::text::{
    Alignment, FontFace, FontPair, FontSize, Span, TextBlock, TextError, TextWarning, wrap,
};

const PT10: FontSize = FontSize::from_points(10);

fn mm(value: i32) -> Length {
    Length::from_um(value * 1000)
}

fn lines(block: &TextBlock) -> Vec<String> {
    block.lines.iter().map(|line| line.text()).collect()
}

fn set(spans: &[Span<'_>], width: Length) -> TextBlock {
    let (regular, bold) = (source_sans(), source_sans_bold());
    wrap(
        spans,
        FontPair::new(&regular, &bold),
        PT10,
        width,
        Alignment::Left,
    )
    .unwrap()
}

#[test]
fn newlines_spaces_and_empty_lines() {
    let block = set(&[Span::regular("Zeile eins\n\nZeile  drei   \n")], mm(100));
    assert_eq!(lines(&block), ["Zeile eins", "", "Zeile  drei", ""]);
    assert!(block.warnings.is_empty());
    assert!(set(&[], mm(100)).lines.is_empty());
    assert!(set(&[Span::regular("")], mm(100)).lines.is_empty());
    // Leading spaces of a paragraph are kept, a tab is set as a space but
    // extracts as a tab.
    let block = set(&[Span::regular("  eingerückt\tTab")], mm(100));
    assert_eq!(lines(&block), ["  eingerückt\tTab"]);
}

#[test]
fn lines_break_at_spaces_only_and_drop_the_break_space() {
    // "Rechnung" in Source Sans 3 at 10 pt is about 14.5 mm wide.
    let block = set(&[Span::regular("Rechnung Rechnung Rechnung")], mm(32));
    assert_eq!(lines(&block), ["Rechnung Rechnung", "Rechnung"]);
    let first = &block.lines[0];
    assert!(first.width <= mm(32));
    // A no-break space does not break.
    let block = set(&[Span::regular("Rechnung Nr.\u{a0}26120007")], mm(30));
    assert_eq!(lines(&block), ["Rechnung", "Nr.\u{a0}26120007"]);
}

#[test]
fn bold_runs_switch_faces_inside_a_line() {
    let block = set(
        &[
            Span::regular("Konzeption: "),
            Span::bold("Neues Erscheinungsbild"),
            Span::regular(" für alle"),
        ],
        mm(150),
    );
    assert_eq!(block.lines.len(), 1);
    let runs = &block.lines[0].runs;
    let bold: Vec<bool> = runs.iter().map(|run| run.bold).collect();
    assert_eq!(bold, [false, true, false]);
    // Runs are contiguous.
    assert_eq!(runs[0].x, Length::ZERO);
    for pair in runs.windows(2) {
        let gap = pair[1].x.um() - (pair[0].x.um() + pair[0].width.um());
        assert!(gap.abs() <= 1, "{gap}");
    }
    // A bold word set next to a regular one without a space is one word.
    let block = set(
        &[Span::regular("ab"), Span::bold("cd"), Span::regular(" ef")],
        mm(9),
    );
    assert_eq!(lines(&block), ["abcd", "ef"]);
}

#[test]
fn long_words_are_broken_with_a_warning() {
    let word = "Donaudampfschifffahrtsgesellschaftskapitänsmützenherstellungsbetriebsberatung";
    let block = set(
        &[
            Span::regular("Ein "),
            Span::regular(word),
            Span::regular(" Ende"),
        ],
        mm(40),
    );
    assert_eq!(
        block.warnings,
        [TextWarning::LongWordBroken { word: word.into() }]
    );
    let all: String = lines(&block).concat();
    assert_eq!(all, format!("Ein{word} Ende"));
    assert!(block.lines.len() >= 4);
    for line in &block.lines {
        assert!(line.width <= mm(40), "{}", line.text());
    }
}

#[test]
fn alignment_offsets_the_lines() {
    let (regular, bold) = (source_sans(), source_sans_bold());
    let fonts = FontPair::new(&regular, &bold);
    let text = [Span::regular("123,45 €\n7,00 €")];
    let left = wrap(&text, fonts, PT10, mm(50), Alignment::Left).unwrap();
    let right = wrap(&text, fonts, PT10, mm(50), Alignment::Right).unwrap();
    let center = wrap(&text, fonts, PT10, mm(50), Alignment::Center).unwrap();
    for i in 0..2 {
        let width = left.lines[i].width.um();
        assert_eq!(left.lines[i].runs[0].x.um(), 0);
        let right_end = right.lines[i].runs[0].x.um() + right.lines[i].width.um();
        assert!((right_end - 50_000).abs() <= 1, "{right_end}");
        let center_x = center.lines[i].runs[0].x.um();
        assert!((center_x - (50_000 - width) / 2).abs() <= 1);
    }
}

#[test]
fn errors_name_the_character() {
    let (regular, bold) = (source_sans(), source_sans_bold());
    let fonts = FontPair::new(&regular, &bold);
    assert_eq!(
        wrap(
            &[Span::bold("Gruß ☃")],
            fonts,
            PT10,
            mm(50),
            Alignment::Left
        ),
        Err(TextError::MissingGlyph {
            character: '☃',
            font: "SourceSans3-Bold".into()
        })
    );
    assert_eq!(
        wrap(
            &[Span::regular("a\nשלום")],
            fonts,
            PT10,
            mm(50),
            Alignment::Left
        ),
        Err(TextError::RightToLeft { character: 'ש' })
    );
}

#[test]
fn set_text_becomes_glyph_runs_in_the_display_list() {
    let (regular, bold) = (source_sans(), source_sans_bold());
    let fonts = FontPair::new(&regular, &bold);
    let block = wrap(
        &[
            Span::bold("Rechnung"),
            Span::regular(" Nr. 26120007\nzweite Zeile"),
        ],
        fonts,
        PT10,
        mm(100),
        Alignment::Left,
    )
    .unwrap();
    let origin = Point::new(mm(20), mm(50));
    let source = SourceTag::new("title", Rect::default());
    let mut font_set = FontSet::default();
    let placement = TextPlacement::new(origin, PT10, Length::from_um(4_233), Rgb::new(0, 0, 0));
    let items: Vec<Item> = text_items(&block, fonts, placement, &mut font_set, &source);
    assert_eq!(items.len(), 3);
    assert_eq!(font_set.len(), 2);
    let runs: Vec<_> = items
        .iter()
        .map(|item| match &item.primitive {
            Primitive::GlyphRun {
                font,
                origin,
                glyphs,
                ..
            } => (font.index(), *origin, glyphs.len()),
            other => panic!("{other:?}"),
        })
        .collect();
    // Ascender of Source Sans 3: 1000/1000 em at 10 pt = 3.528 mm.
    assert_eq!(runs[0], (0, Point::new(mm(20), Length::from_um(53_528)), 8));
    assert_eq!(runs[1].0, 1);
    assert_eq!(
        runs[2],
        (1, Point::new(mm(20), Length::from_um(57_761)), 12)
    );
    // The dump names the fonts; the glyphs carry their text.
    let document = composer_core::display::LaidOutDocument::new(vec![]);
    assert!(
        serde_json::to_string(&document)
            .unwrap()
            .contains("\"fonts\":[]")
    );
    let json = serde_json::to_string(&font_set).unwrap();
    assert!(json.contains("\"postscript_name\":\"SourceSans3-Bold\""));
    assert!(json.contains("\"format\":\"cff\""));
}

// --- Demo texts ---------------------------------------------------------

fn spans(text: &RichText) -> Vec<Span<'_>> {
    text.runs
        .iter()
        .map(|run| Span {
            text: &run.text,
            bold: run.bold,
        })
        .collect()
}

fn describe(out: &mut String, title: &str, block: &TextBlock) {
    writeln!(out, "## {title}").unwrap();
    for line in &block.lines {
        let mut text = String::new();
        for run in &line.runs {
            let part: String = run.glyphs.iter().map(|g| g.text.as_str()).collect();
            if run.bold {
                write!(text, "*{part}*").unwrap();
            } else {
                text.push_str(&part);
            }
        }
        let x = line.runs.first().map_or(0, |run| run.x.um());
        writeln!(out, "{x:>7} {:>7} |{text}|", line.width.um()).unwrap();
    }
    for warning in &block.warnings {
        writeln!(out, "warning: {warning:?}").unwrap();
    }
}

struct Style<'a> {
    name: &'a str,
    fonts: FontPair<'a>,
    size: FontSize,
}

fn set_document(out: &mut String, file: &str, document: &InvoiceDocument, style: &Style<'_>) {
    let texts = [
        ("introduction", &document.texts.introduction),
        ("closing", &document.texts.closing),
        ("additional", &document.texts.additional),
    ];
    for (name, text) in texts {
        if let Some(text) = text {
            let block = wrap(
                &spans(text),
                style.fonts,
                style.size,
                mm(170),
                Alignment::Left,
            )
            .unwrap_or_else(|e| panic!("{file} {name}: {e}"));
            describe(
                out,
                &format!("{file} texts.{name} ({}, 170 mm)", style.name),
                &block,
            );
        }
    }
    for (index, position) in document.positions.iter().enumerate() {
        let block = wrap(
            &spans(&position.description),
            style.fonts,
            style.size,
            mm(80),
            Alignment::Left,
        )
        .unwrap_or_else(|e| panic!("{file} position {index}: {e}"));
        describe(
            out,
            &format!(
                "{file} positions[{index}].description ({}, 80 mm)",
                style.name
            ),
            &block,
        );
    }
}

#[test]
fn demo_texts_break_as_expected() {
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo");
    let mut files: Vec<_> = std::fs::read_dir(&demo)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    let (sans, sans_bold, lato): (FontFace, FontFace, FontFace) =
        (source_sans(), source_sans_bold(), lato());
    let styles = [
        Style {
            name: "Source Sans 3 10 pt",
            fonts: FontPair::new(&sans, &sans_bold),
            size: PT10,
        },
        Style {
            name: "Lato 9.5 pt",
            fonts: FontPair::new(&lato, &lato),
            size: FontSize::from_millipoints(9_500),
        },
    ];
    let mut out = String::new();
    for style in &styles {
        for path in &files {
            let json = std::fs::read_to_string(path).unwrap();
            let document = composer_core::model::from_json(&json).unwrap();
            let file = path.file_name().unwrap().to_string_lossy();
            set_document(&mut out, &file, &document, style);
        }
    }
    let expected_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected/wrap.txt");
    if std::env::var_os("INVOICECOMPOSER_BLESS").is_some() {
        std::fs::create_dir_all(expected_path.parent().unwrap()).unwrap();
        std::fs::write(&expected_path, &out).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&expected_path).unwrap();
    if expected != out {
        let first = expected
            .lines()
            .zip(out.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(0);
        panic!(
            "line breaks differ from tests/expected/wrap.txt at line {}:\n expected: {:?}\n   actual: {:?}",
            first + 1,
            expected.lines().nth(first),
            out.lines().nth(first)
        );
    }
}

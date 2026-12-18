//! M4 acceptance: `hit_test` returns the right source tag for points inside
//! each element, and the inspection overlays draw where they should without
//! touching the page underneath elsewhere.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{combined, paths, point, rect};
use composer_core::display::{
    FontId, Item, LaidOutDocument, Length, Page, Primitive, Rgb, Size, SourceTag, Stroke,
};
use composer_raster::{
    Margins, RasterError, RenderOptions, hit_test, render_page, render_page_with,
};

fn elements(document: &LaidOutDocument, x: f32, y: f32) -> Vec<String> {
    hit_test(document, 0, x, y)
        .unwrap()
        .into_iter()
        .map(|tag| tag.element)
        .collect()
}

#[test]
fn hit_test_finds_each_element_of_the_combined_page() {
    let document = combined();
    // Inside each element's rectangle: the element, and nothing else.
    for (x, y, element) in [
        (165.0, 25.0, "logo"),
        (25.0, 47.0, "header"),
        (60.0, 85.0, "positions"),
        (150.0, 126.0, "totals"),
        (28.0, 128.0, "mark"),
    ] {
        assert_eq!(elements(&document, x, y), [element], "at ({x}, {y})");
    }
    // The rule's element rectangle has no height; its stroke (0.25 mm) is
    // hit within half its width of the line.
    assert_eq!(elements(&document, 100.0, 75.1), ["table_rule"]);
    assert!(elements(&document, 100.0, 75.2).is_empty());
    // Empty paper, outside the page, and non-finite points hit nothing.
    for (x, y) in [
        (100.0, 250.0),
        (-1.0, 10.0),
        (300.0, 10.0),
        (f32::NAN, 1.0),
        (1.0, f32::INFINITY),
    ] {
        assert!(elements(&document, x, y).is_empty(), "at ({x}, {y})");
    }
}

#[test]
fn hit_test_returns_overlapping_elements_topmost_first_and_once() {
    // The two-pages fixture's second page draws the paths, then the CFF
    // text box over the first star.
    let mut document = common::two_pages();
    document.pages.remove(0);
    let star = &document.pages[0]
        .items
        .iter()
        .find(|item| item.source.element == "star")
        .unwrap()
        .source;
    let text_tag = &document.pages[0]
        .items
        .iter()
        .find(|item| item.source.element == "text")
        .unwrap()
        .source;
    // The text box has several glyph runs; its tag comes back once.
    let hits = hit_test(&document, 0, 50.0, 35.0).unwrap();
    assert_eq!(hits, [text_tag.clone(), star.clone()]);
    // The data path is part of the tag.
    assert_eq!(hits[0].data_path, None);
}

#[test]
fn hit_test_uses_the_drawn_bounds_of_glyph_runs_and_paths() {
    // A glyph run whose element rectangle is too small still hits where its
    // glyphs are; a path is hit inside the box around its points.
    let document = combined();
    let mut tiny = document.clone();
    for item in &mut tiny.pages[0].items {
        item.source.rect = rect(0, 0, 0, 0);
    }
    // "Muster GmbH" starts at x = 20 mm; the first baseline lies below
    // y = 45 mm by the ascender.
    assert_eq!(elements(&tiny, 21.0, 47.0), ["header"]);
    assert_eq!(elements(&tiny, 25.0, 125.0), ["mark"]);
    assert!(elements(&tiny, 60.0, 60.0).is_empty());
}

#[test]
fn hit_test_reports_unknown_fonts() {
    let tag = SourceTag::new("x", rect(0, 0, 1, 1));
    let mut page = Page::new(Size::A4);
    page.items.push(Item::new(
        tag,
        Primitive::GlyphRun {
            font: FontId::default(),
            size: composer_core::text::FontSize::from_points(10),
            color: Rgb::new(0, 0, 0),
            origin: point(10, 10),
            glyphs: Vec::new(),
        },
    ));
    let document = LaidOutDocument::new(vec![page]);
    assert_eq!(
        hit_test(&document, 0, 50.0, 50.0),
        Err(RasterError::UnknownFont(FontId::default()))
    );
    assert_eq!(
        render_page(&document, 0, 1.0),
        Err(RasterError::UnknownFont(FontId::default()))
    );
}

/// Pixels that differ between two renderings.
fn changed(a: &composer_raster::RgbaImage, b: &composer_raster::RgbaImage) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for y in 0..a.height {
        for x in 0..a.width {
            if a.pixel(x, y) != b.pixel(x, y) {
                out.push((x, y));
            }
        }
    }
    out
}

#[test]
fn overlays_draw_bounds_margins_baselines_and_the_selection() {
    let document = paths();
    let scale = 2.0;
    let plain = render_page(&document, 0, scale).unwrap();

    let mut options = RenderOptions::new(scale);
    options.overlays.element_bounds = true;
    let bounds = render_page_with(&document, 0, &options).unwrap();
    let diff = changed(&plain, &bounds);
    // The "box" element: 20, 120, 170 × 30 mm → its left edge at x = 40 px.
    assert!(diff.contains(&(40, 260)));
    // Overlays stay on the element outlines: the inside of the box and the
    // empty paper below are untouched.
    assert!(!diff.contains(&(200, 270)));
    assert!(!diff.iter().any(|&(_, y)| y > 330));

    let mut options = RenderOptions::new(scale);
    let mm = |v: i32| Length::from_um(v * 1000);
    options.overlays.margins = Some(Margins::new(mm(10), mm(20), mm(30), mm(25)));
    let margins = render_page_with(&document, 0, &options).unwrap();
    let diff = changed(&plain, &margins);
    assert!(diff.contains(&(50, 300)), "left margin at 25 mm");
    assert!(diff.contains(&(200, 20)), "top margin at 10 mm");
    assert!(
        diff.contains(&(379, 300)),
        "right margin 20 mm from the edge"
    );
    assert!(
        diff.contains(&(200, 533)),
        "bottom margin 30 mm from the edge"
    );

    let mut options = RenderOptions::new(scale);
    options.overlays.highlight = Some(
        document.pages[0]
            .items
            .iter()
            .find(|item| item.source.element == "wave")
            .unwrap()
            .source
            .clone(),
    );
    let selected = render_page_with(&document, 0, &options).unwrap();
    let diff = changed(&plain, &selected);
    assert!(!diff.is_empty());
    // Only around the wave (20–190 × 85–115 mm, its stroke and outline).
    assert!(
        diff.iter()
            .all(|&(x, y)| (38..=382).contains(&x) && (164..=232).contains(&y)),
        "highlight outside the wave"
    );

    let text = common::cff();
    let plain = render_page(&text, 0, scale).unwrap();
    let mut options = RenderOptions::new(scale);
    options.overlays.baselines = true;
    let baselines = render_page_with(&text, 0, &options).unwrap();
    let Primitive::GlyphRun { origin, .. } = &text.pages[0].items[0].primitive else {
        panic!("the CFF page starts with a glyph run");
    };
    let y = (origin.y.to_mm() * f64::from(scale)).floor() as u32;
    assert!(changed(&plain, &baselines).contains(&(41, y)));
}

#[test]
fn degenerate_primitives_draw_like_the_pdf() {
    // A zero-height stroked rectangle is a line; an unstroked, unfilled one
    // draws nothing; a zero-length line draws nothing (butt caps).
    let stroke = Stroke::new(Rgb::new(0, 0, 0), Length::from_um(1000));
    let mut page = Page::new(Size::A4);
    for primitive in [
        Primitive::Rect {
            rect: rect(10, 10, 50, 0),
            fill: None,
            stroke: Some(stroke),
        },
        Primitive::Rect {
            rect: rect(10, 50, 50, 20),
            fill: None,
            stroke: None,
        },
        Primitive::Line {
            from: point(10, 100),
            to: point(10, 100),
            stroke,
        },
    ] {
        page.items
            .push(Item::new(SourceTag::new("x", rect(0, 0, 1, 1)), primitive));
    }
    let document = LaidOutDocument::new(vec![page]);
    let image = render_page(&document, 0, 2.0).unwrap();
    assert_eq!(image.pixel(60, 20), Some([0, 0, 0, 255]));
    assert_eq!(image.pixel(60, 120), Some([255; 4]));
    assert_eq!(image.pixel(20, 200), Some([255; 4]));
}

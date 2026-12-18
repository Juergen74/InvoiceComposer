//! M4 acceptance, guarantee G3: every page of the shared display-list
//! fixtures (the M3 display lists) renders within the G3 tolerance of its
//! golden PNG, at 72 and 150 dpi, on every CI platform; and two renders on
//! one machine are identical.
//!
//! After an intended change, rewrite the golden files with
//! `INVOICECOMPOSER_BLESS=1 cargo test -p composer-raster --test golden`,
//! look at them, and review the diff. `INVOICECOMPOSER_PNG_OUT=<dir>` also
//! writes every rendering there. `INVOICECOMPOSER_RASTER_REPORT=1` prints
//! the comparison of every page (used to calibrate G3,
//! `docs/M4_RASTER_PREVIEW.md`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{SCALES, decode_png, encode_png, expected_dir, keep, pages};
use composer_raster::tolerance::{G3, Tolerance, check, compare};
use composer_raster::{RgbaImage, render_page};

#[test]
fn every_fixture_page_matches_its_golden_png_within_g3() {
    let bless = std::env::var_os("INVOICECOMPOSER_BLESS").is_some();
    let report = std::env::var_os("INVOICECOMPOSER_RASTER_REPORT").is_some();
    let dir = expected_dir();
    let mut failures = Vec::new();
    for (name, document, page) in pages() {
        for (scale_name, px_per_mm) in SCALES {
            let file = format!("{name}-{scale_name}");
            let image = render_page(&document, page, px_per_mm).unwrap();
            keep(&file, &image);
            let path = dir.join(format!("{file}.png"));
            if bless {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&path, encode_png(&image)).unwrap();
                continue;
            }
            let bytes = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("{}: {e} (bless to create it)", path.display()));
            let expected = decode_png(&bytes);
            let Some((ok, comparison)) = check(&expected, &image, G3) else {
                failures.push(format!(
                    "{file}: size {}×{} instead of {}×{}",
                    image.width, image.height, expected.width, expected.height
                ));
                continue;
            };
            if report {
                println!("{file}: {comparison}");
            }
            if !ok {
                failures.push(format!("{file}: {comparison}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "outside the G3 tolerance {G3:?}:\n{}",
        failures.join("\n")
    );
}

#[test]
fn rendering_is_reproducible_on_one_machine() {
    for (name, document, page) in pages() {
        let first = render_page(&document, page, 150.0 / 25.4).unwrap();
        let second = render_page(&document.clone(), page, 150.0 / 25.4).unwrap();
        assert!(first == second, "{name}: two renders differ");
    }
}

/// The tolerance is not toothless: moving one text line by a tenth of a
/// millimetre, or leaving out one rule, is outside G3.
#[test]
fn g3_detects_small_real_changes() {
    use composer_core::display::{Length, Point, Primitive};

    let document = common::combined();
    let base = render_page(&document, 0, 150.0 / 25.4).unwrap();

    let mut moved = document.clone();
    let run = moved.pages[0]
        .items
        .iter_mut()
        .find_map(|item| match &mut item.primitive {
            Primitive::GlyphRun { origin, .. } => Some(origin),
            _ => None,
        })
        .unwrap();
    *run = Point::new(Length::from_um(run.x.um() + 100), run.y);
    assert_outside(
        &base,
        &render_page(&moved, 0, 150.0 / 25.4).unwrap(),
        "moved",
    );

    let mut removed = document.clone();
    removed.pages[0]
        .items
        .retain(|item| item.source.element != "table_rule");
    assert_outside(
        &base,
        &render_page(&removed, 0, 150.0 / 25.4).unwrap(),
        "removed",
    );
}

fn assert_outside(base: &RgbaImage, changed: &RgbaImage, what: &str) {
    let comparison = compare(base, changed, G3).unwrap();
    assert!(
        !comparison.within(G3),
        "{what}: change not detected ({comparison})"
    );
    assert!(
        compare(base, base, Tolerance::EXACT)
            .unwrap()
            .within(Tolerance::EXACT)
    );
}

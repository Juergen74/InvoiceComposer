//! M7 acceptance: every edit is visible within 0.5 s. An edit in the
//! designer is: apply it (the whole theme is resolved and checked again),
//! lay out the document, draw the page the user looks at with the
//! selection highlighted. Measured for every bundled theme with the
//! longest demo document, at 200 % on a 2× screen (the largest preview a
//! user is likely to keep open).
//!
//! Timing needs an optimised build:
//! `cargo test --release -p composer-studio --test latency -- --nocapture`
//! (CI runs it on Linux). Debug builds skip it.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use composer_studio::{Edit, Project, documents};
use invoicecomposer::{Overlays, RenderOptions};

/// The budget of the acceptance criterion.
const BUDGET: Duration = Duration::from_millis(500);

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Source Sans 3 under the Rotis file names, for LayArt.
fn stand_in_fonts() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("latency-fonts");
    std::fs::create_dir_all(&dir).unwrap();
    let fonts = workspace().join("crates/composer-core/tests/fonts");
    for (from, to) in [
        ("SourceSans3-Regular.otf", "RotisSemiSansStd.otf"),
        ("SourceSans3-Bold.otf", "RotisSemiSansStd-Bold.otf"),
    ] {
        std::fs::copy(fonts.join(from), dir.join(to)).unwrap();
    }
    dir
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "timing needs a release build: cargo test --release -p composer-studio --test latency"
)]
fn every_edit_is_visible_within_half_a_second() {
    let document = documents::demo("sixty-positions").unwrap();
    let fonts = stand_in_fonts();
    // 200 % zoom on a 2× screen.
    let px_per_mm = 2.0 * 96.0 / 25.4 * 2.0;
    for (theme, element) in [
        ("layart", "heading"),
        ("classic", "heading"),
        ("modern", "heading"),
    ] {
        let mut project = Project::open(
            &workspace().join("themes").join(theme),
            std::slice::from_ref(&fonts),
        )
        .unwrap();
        let mut times = Vec::new();
        for step in 0..10 {
            let started = Instant::now();
            let mut frame = project.spec().element(element).unwrap().kind.frame();
            frame[0] += if step % 2 == 0 { 0.5 } else { -0.5 };
            assert_eq!(
                project.apply(Edit::MoveElement {
                    element: element.into(),
                    frame,
                }),
                Ok(true)
            );
            let (laid_out, _) = project.layout(&document).unwrap();
            let mut options = RenderOptions::new(px_per_mm);
            let mut overlays = Overlays::default();
            overlays.element_bounds = true;
            overlays.highlight_element = Some(element.into());
            options.overlays = overlays;
            let image = invoicecomposer::render_page_with(&laid_out, 0, &options).unwrap();
            assert!(image.width > 3000);
            times.push(started.elapsed());
        }
        times.sort();
        let (median, slowest) = (times[times.len() / 2], times[times.len() - 1]);
        println!(
            "{theme}: edit → visible, median {:.0} ms, slowest {:.0} ms",
            median.as_secs_f64() * 1000.0,
            slowest.as_secs_f64() * 1000.0
        );
        assert!(slowest < BUDGET, "{theme}: {slowest:?}");
    }
}

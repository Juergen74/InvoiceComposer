//! The minimal preview tool of M4: renders the shared display-list
//! fixtures to PNG files and measures the time per page.
//!
//! ```text
//! cargo run --release -p composer-raster --example render -- <out-dir> [--dpi 150] [--overlays] [--runs 20]
//! ```
//!
//! `--overlays` draws element bounds, baselines, 20 mm margins and selects
//! the first element of each page. The timing covers `render_page_with`
//! only (display list → RGBA), not the PNG encoding; it reports the median
//! of `--runs` renders. A GUI viewer comes with the designer application
//! (M7); until then no window toolkit enters the workspace.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../tests/common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use composer_core::display::Length;
use composer_raster::{Margins, RenderOptions, render_page_with};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut out: Option<PathBuf> = None;
    let mut dpi = 150.0f32;
    let mut runs = 20usize;
    let mut overlays = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dpi" => {
                dpi = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--dpi <number>")
            }
            "--runs" => {
                runs = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .expect("--runs <number>")
            }
            "--overlays" => overlays = true,
            path if out.is_none() && !path.starts_with('-') => out = Some(PathBuf::from(path)),
            other => panic!("unknown argument {other}"),
        }
    }
    let out = out.expect("usage: render <out-dir> [--dpi 150] [--overlays] [--runs 20]");
    std::fs::create_dir_all(&out).unwrap();
    let runs = runs.max(1);

    for (name, document, page) in common::pages() {
        let mut options = RenderOptions::at_dpi(dpi);
        if overlays {
            let margin = Length::from_um(20_000);
            options.overlays.element_bounds = true;
            options.overlays.baselines = true;
            options.overlays.margins = Some(Margins::new(margin, margin, margin, margin));
            options.overlays.highlight = document.pages[page]
                .items
                .first()
                .map(|item| item.source.clone());
        }
        let mut times: Vec<Duration> = Vec::with_capacity(runs);
        let mut image = None;
        for _ in 0..runs {
            let start = Instant::now();
            image = Some(render_page_with(&document, page, &options).unwrap());
            times.push(start.elapsed());
        }
        times.sort();
        let image = image.unwrap();
        let file = out.join(format!("{name}-{dpi}dpi.png"));
        std::fs::write(&file, common::encode_png(&image)).unwrap();
        println!(
            "{name}: {}×{} px, {} items, median {:.1} ms ({} runs) → {}",
            image.width,
            image.height,
            document.pages[page].items.len(),
            times[times.len() / 2].as_secs_f64() * 1000.0,
            runs,
            file.display()
        );
    }
}

//! M4 acceptance, `docs/ARCHITECTURE.md` §7.4: the preview and the PDF
//! show the same page. Every shared display-list fixture is written as PDF
//! (`composer-pdf`) and drawn as preview (`composer-raster`); the PDF is
//! rasterised with hayro, a dev-dependency that never ships, and both images
//! must agree within [`PDF_VS_PREVIEW`].
//!
//! The two rasterisers anti-alias differently, so this tolerance is looser
//! than G3; it is calibrated in `docs/M4_RASTER_PREVIEW.md` §4. The test
//! also proves that it still catches a real difference: a text line moved
//! by 0.2 mm, a missing rule, a wrong colour.
//!
//! `INVOICECOMPOSER_RASTER_REPORT=1` prints every comparison;
//! `INVOICECOMPOSER_PNG_OUT=<dir>` writes both images and a difference image.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../../../testdata/display/fixtures.rs"]
mod display_fixtures;

#[path = "../../../testdata/themes/bundled.rs"]
mod bundled;

use std::path::PathBuf;

use composer_raster::RgbaImage;
use composer_raster::tolerance::{Comparison, Tolerance, compare};
use display_fixtures::display_fixtures;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use invoicecomposer::display::{LaidOutDocument, Length, Point, Primitive, Rgb};
use invoicecomposer::{PdfOptions, render_page, write_pdf};

/// PDF (hayro) against preview (tiny-skia), on the means of 4 × 4 pixel
/// blocks (0.68 mm at 150 dpi), so that the two rasterisers' different
/// anti-aliasing of the same edge averages out while a moved, missing or
/// recoloured element does not: every channel within 16/255 on at least
/// 99.9 % of the blocks, none off by more than 64/255. Calibrated in
/// `docs/M4_RASTER_PREVIEW.md` §4.
const PDF_VS_PREVIEW: Tolerance = Tolerance::new(4, 16, 999_000, 64);

/// The comparison scale: 150 dpi, the preview's working scale.
const DPI: f32 = 150.0;

fn pdf_pages(document: &LaidOutDocument) -> Vec<RgbaImage> {
    let bytes = write_pdf(document, &PdfOptions::default()).unwrap();
    let pdf = Pdf::new(bytes).unwrap();
    let cache = RenderCache::new();
    let settings = RenderSettings {
        // The preview draws unhinted outlines at their exact position (no
        // glyph bitmap cache, which snaps to sub-pixel steps) and
        // interpolates images.
        hinting: false,
        glyph_caching: false,
        force_image_interpolation: true,
        ..RenderSettings::default()
    };
    let pixmap_settings = PixmapSettings {
        x_scale: DPI / 72.0,
        y_scale: DPI / 72.0,
        bg_color: WHITE,
    };
    pdf.pages()
        .iter()
        .map(|page| {
            let pixmap = hayro::render(
                page,
                &cache,
                &InterpreterSettings::default(),
                &settings,
                &pixmap_settings,
            );
            // Opaque page: premultiplied equals straight RGBA.
            RgbaImage::new(
                u32::from(pixmap.width()),
                u32::from(pixmap.height()),
                pixmap.data_as_u8_slice().to_vec(),
            )
            .unwrap()
        })
        .collect()
}

/// Both images cut to their common size (hayro truncates the page size to
/// whole pixels, the preview rounds: they can differ by one row).
fn crop(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in 0..height as usize {
        let start = row * image.width as usize * 4;
        pixels.extend_from_slice(&image.pixels[start..start + width as usize * 4]);
    }
    RgbaImage::new(width, height, pixels).unwrap()
}

fn compare_page(name: &str, pdf: &RgbaImage, preview: &RgbaImage) -> Comparison {
    assert!(
        pdf.width.abs_diff(preview.width) <= 1 && pdf.height.abs_diff(preview.height) <= 1,
        "{name}: sizes {}×{} and {}×{}",
        pdf.width,
        pdf.height,
        preview.width,
        preview.height
    );
    let (w, h) = (pdf.width.min(preview.width), pdf.height.min(preview.height));
    let (pdf, preview) = (crop(pdf, w, h), crop(preview, w, h));
    if let Some(dir) = std::env::var_os("INVOICECOMPOSER_PNG_OUT") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let diff: Vec<u8> = pdf
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(preview.pixels.as_chunks::<4>().0.iter())
            .flat_map(|(a, b)| {
                let d = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
                [255 - d, 255 - d, 255 - d, 255]
            })
            .collect();
        for (suffix, image) in [
            ("pdf", &pdf),
            ("preview", &preview),
            ("diff", &RgbaImage::new(w, h, diff).unwrap()),
        ] {
            std::fs::write(
                dir.join(format!("{name}-{suffix}.ppm")),
                [
                    format!("P6 {} {} 255\n", image.width, image.height).into_bytes(),
                    image
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|p| [p[0], p[1], p[2]])
                        .collect(),
                ]
                .concat(),
            )
            .unwrap();
        }
    }
    let comparison = compare(&pdf, &preview, PDF_VS_PREVIEW).unwrap();
    if std::env::var_os("INVOICECOMPOSER_RASTER_REPORT").is_some() {
        println!("{name}: {comparison}");
    }
    comparison
}

fn preview_pages(document: &LaidOutDocument) -> Vec<RgbaImage> {
    (0..document.pages.len())
        .map(|page| render_page(document, page, DPI / 25.4).unwrap())
        .collect()
}

#[test]
fn preview_matches_the_pdf_for_every_fixture() {
    let mut failures = Vec::new();
    for (name, document) in display_fixtures() {
        let pdf = pdf_pages(&document);
        let preview = preview_pages(&document);
        assert_eq!(pdf.len(), preview.len(), "{name}: page count");
        for (index, (pdf, preview)) in pdf.iter().zip(&preview).enumerate() {
            let page = format!("{name}-p{}", index + 1);
            let comparison = compare_page(&page, pdf, preview);
            if !comparison.within(PDF_VS_PREVIEW) {
                failures.push(format!("{page}: {comparison}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "preview and PDF differ beyond {PDF_VS_PREVIEW:?}:\n{}",
        failures.join("\n")
    );
}

/// M5: real invoice pages laid out with the bundled themes (vector
/// artwork, a filled band, rules and text in two faces) look the same in
/// the preview and the PDF.
#[test]
fn preview_matches_the_pdf_for_one_page_invoices() {
    for (theme_name, name) in [("classic", "domestic"), ("modern", "international")] {
        let theme = bundled::theme(theme_name);
        let document = invoicecomposer::layout(&bundled::demo(name), &theme).unwrap();
        let pdf = pdf_pages(&document);
        let preview = preview_pages(&document);
        let page = format!("{theme_name}-{name}");
        let comparison = compare_page(&page, &pdf[0], &preview[0]);
        assert!(
            comparison.within(PDF_VS_PREVIEW),
            "{page}: {comparison} beyond {PDF_VS_PREVIEW:?}"
        );
    }
}

/// M6: every page of multi-page invoices, with each bundled theme, looks
/// the same in the preview and the PDF.
#[test]
fn preview_matches_the_pdf_on_every_page() {
    for (theme_name, name) in [
        ("classic", "twelve-positions"),
        ("modern", "sixty-positions"),
        ("modern", "long-texts"),
    ] {
        let document =
            invoicecomposer::layout(&bundled::demo(name), &bundled::theme(theme_name)).unwrap();
        let pdf = pdf_pages(&document);
        let preview = preview_pages(&document);
        assert_eq!(pdf.len(), document.pages.len());
        assert!(pdf.len() > 1, "{theme_name}-{name}");
        for (index, (pdf, preview)) in pdf.iter().zip(&preview).enumerate() {
            let page = format!("{theme_name}-{name}-p{}", index + 1);
            let comparison = compare_page(&page, pdf, preview);
            assert!(
                comparison.within(PDF_VS_PREVIEW),
                "{page}: {comparison} beyond {PDF_VS_PREVIEW:?}"
            );
        }
    }
}

/// The comparison is not blind: a preview that drew a different page than
/// the PDF fails it.
#[test]
fn the_comparison_catches_real_differences() {
    let document = display_fixtures::combined();
    let pdf = pdf_pages(&document).remove(0);

    let mut moved = document.clone();
    for item in &mut moved.pages[0].items {
        if let Primitive::GlyphRun { origin, .. } = &mut item.primitive {
            *origin = Point::new(Length::from_um(origin.x.um() + 200), origin.y);
        }
    }
    let mut missing = document.clone();
    missing.pages[0]
        .items
        .retain(|item| item.source.element != "table_rule");
    let mut recoloured = document.clone();
    for item in &mut recoloured.pages[0].items {
        if let Primitive::Rect { fill, .. } = &mut item.primitive {
            *fill = Some(Rgb::new(200, 224, 224));
        }
    }
    for (what, changed) in [
        ("moved", moved),
        ("missing", missing),
        ("recoloured", recoloured),
    ] {
        let preview = preview_pages(&changed).remove(0);
        let comparison = compare_page(&format!("negative-{what}"), &pdf, &preview);
        assert!(
            !comparison.within(PDF_VS_PREVIEW),
            "{what}: not detected ({comparison})"
        );
    }
}

/// The same comparison with the user's Rotis faces (CFF, never committed;
/// see `composer-pdf/tests/rotis.rs`):
///
/// ```text
/// INVOICECOMPOSER_ROTIS_DIR=/path/to/InvoiceTool/resources/fonts \
///     cargo test -p invoicecomposer --test pdf_vs_preview -- --ignored
/// ```
///
/// Images written with `INVOICECOMPOSER_PNG_OUT` contain Rotis glyphs: do
/// not commit or share them beyond what the font licence allows.
#[test]
#[ignore = "needs the user's Rotis fonts: INVOICECOMPOSER_ROTIS_DIR=… cargo test -p invoicecomposer --test pdf_vs_preview -- --ignored"]
fn rotis_preview_matches_the_pdf() {
    use display_fixtures::{SAMPLE_TEXT, load_font, rect, text};
    use invoicecomposer::display::{FontSet, Page, Size};
    use invoicecomposer::text::FontFace;

    let dir = PathBuf::from(
        std::env::var_os("INVOICECOMPOSER_ROTIS_DIR").expect("set INVOICECOMPOSER_ROTIS_DIR"),
    );
    let regular: FontFace = load_font(&dir.join("RotisSemiSansStd.otf"));
    let bold: FontFace = load_font(&dir.join("RotisSemiSansStd-Bold.otf"));
    let mut fonts = FontSet::default();
    let mut items = Vec::new();
    for (index, points) in [8u32, 10, 14].into_iter().enumerate() {
        items.extend(text(
            composer_core::text::FontPair::new(&regular, &bold),
            &[
                composer_core::text::Span::bold("Rechnung\n"),
                composer_core::text::Span::regular(SAMPLE_TEXT),
            ],
            composer_core::text::FontSize::from_points(points),
            rect(20, 20 + 60 * index as i32, 170, 55),
            &mut fonts,
            "text",
        ));
    }
    let mut page = Page::new(Size::A4);
    page.items = items;
    let mut document = LaidOutDocument::new(vec![page]);
    document.fonts = fonts;
    let pdf = pdf_pages(&document).remove(0);
    let preview = preview_pages(&document).remove(0);
    let comparison = compare_page("rotis", &pdf, &preview);
    assert!(
        comparison.within(PDF_VS_PREVIEW),
        "Rotis: {comparison} beyond {PDF_VS_PREVIEW:?}"
    );
}

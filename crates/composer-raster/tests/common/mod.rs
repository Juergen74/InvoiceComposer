//! The shared display lists (`testdata/display/fixtures.rs`, the same ones
//! the PDF writer's tests use) and PNG helpers for the golden images.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../../../../testdata/display/fixtures.rs"]
mod display_fixtures;
pub use display_fixtures::*;

use std::path::{Path, PathBuf};

use composer_raster::RgbaImage;

/// The two golden scales: 72 dpi (overview) and 150 dpi (the preview's
/// working scale, `docs/ARCHITECTURE.md` §7.2).
pub const SCALES: [(&str, f32); 2] = [("72dpi", 72.0 / 25.4), ("150dpi", 150.0 / 25.4)];

pub fn expected_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected")
}

/// Encodes RGBA8 as PNG. The page is always opaque, so it is stored as RGB
/// (smaller files); decoding adds alpha 255 back.
pub fn encode_png(image: &RgbaImage) -> Vec<u8> {
    let opaque = image.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        if opaque {
            encoder.set_color(png::ColorType::Rgb);
            let rgb: Vec<u8> = image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&rgb).unwrap();
        } else {
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&image.pixels).unwrap();
        }
    }
    out
}

/// Decodes an 8-bit RGB or RGBA PNG to RGBA8.
pub fn decode_png(bytes: &[u8]) -> RgbaImage {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buffer).unwrap();
    buffer.truncate(info.buffer_size());
    let pixels = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        other => panic!("unexpected PNG colour type {other:?}"),
    };
    RgbaImage::new(info.width, info.height, pixels).unwrap()
}

/// Writes `image` to `$INVOICECOMPOSER_PNG_OUT/<name>.png` when that
/// variable is set, for looking at the pictures.
pub fn keep(name: &str, image: &RgbaImage) {
    if let Some(dir) = std::env::var_os("INVOICECOMPOSER_PNG_OUT") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.png")), encode_png(image)).unwrap();
    }
}

/// Every page of every fixture: (golden name without scale, document, page).
pub fn pages() -> Vec<(String, composer_core::display::LaidOutDocument, usize)> {
    let mut pages = Vec::new();
    for (name, document) in display_fixtures() {
        for index in 0..document.pages.len() {
            let page_name = if document.pages.len() == 1 {
                name.to_owned()
            } else {
                format!("{name}-p{}", index + 1)
            };
            pages.push((page_name, document.clone(), index));
        }
    }
    pages
}

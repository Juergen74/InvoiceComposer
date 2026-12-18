//! Golden display-list dumps (guarantee G2): one line per item, with a
//! checksum of every path coordinate, so CI on every platform compares the
//! whole display list.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::fmt::Write as _;

use composer_core::display::{LaidOutDocument, Page, PathSegment, Primitive};
use composer_core::geometry::Length;

fn mm(length: Length) -> f64 {
    length.to_mm()
}

/// FNV-1a over every coordinate of a path, in µm.
pub fn checksum(segments: &[PathSegment]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut add = |point: &composer_core::display::Point| {
        for value in [point.x.um(), point.y.um()] {
            for byte in value.to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    };
    for segment in segments {
        match segment {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => add(p),
            PathSegment::CubicTo(a, b, c) => {
                add(a);
                add(b);
                add(c);
            }
            PathSegment::Close => add(&composer_core::display::Point::default()),
            _ => panic!("a new segment kind needs a checksum"),
        }
    }
    hash
}

/// A compact dump of a page: one line per item.
pub fn dump_page(page: &Page) -> String {
    let mut out = String::new();
    let p = |point: composer_core::display::Point| format!("{:.3},{:.3}", mm(point.x), mm(point.y));
    for item in &page.items {
        let source = &item.source;
        write!(out, "{}", source.element).unwrap();
        if let Some(path) = &source.data_path {
            write!(out, " [{path}]").unwrap();
        }
        let line = match &item.primitive {
            Primitive::GlyphRun {
                font,
                size,
                origin,
                glyphs,
                ..
            } => format!(
                "text f{} {}pt @{} {:?}",
                font.index(),
                size.to_points(),
                p(*origin),
                glyphs.iter().map(|g| g.text.as_str()).collect::<String>()
            ),
            Primitive::Rect { rect, .. } => format!(
                "rect @{} {:.3}x{:.3}",
                p(rect.origin),
                mm(rect.size.width),
                mm(rect.size.height)
            ),
            Primitive::Line { from, to, stroke } => {
                format!("line {} → {} {:.3}", p(*from), p(*to), mm(stroke.width))
            }
            // Coordinates come from SVG assets through floating point:
            // the checksum makes CI on every platform compare them all.
            Primitive::Path { segments, .. } => {
                format!(
                    "path {} segments, checksum {:016x}",
                    segments.len(),
                    checksum(segments)
                )
            }
            Primitive::Image { image, rect } => format!(
                "image {} @{} {:.3}x{:.3}",
                image.index(),
                p(rect.origin),
                mm(rect.size.width),
                mm(rect.size.height)
            ),
            _ => "other".to_owned(),
        };
        writeln!(out, " {line}").unwrap();
    }
    out
}

/// Every page of a document, each after a `=== page n of m ===` line.
pub fn dump(document: &LaidOutDocument) -> String {
    let mut out = String::new();
    let count = document.pages.len();
    for (index, page) in document.pages.iter().enumerate() {
        writeln!(out, "=== page {} of {count} ===", index + 1).unwrap();
        out.push_str(&dump_page(page));
    }
    out
}

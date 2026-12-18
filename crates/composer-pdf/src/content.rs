//! Page content streams: one function per primitive, each in its own
//! graphics state (`q … Q`), so no colour or line width leaks between items.

use std::collections::BTreeMap;

use composer_core::display::{
    FillRule, FontId, ImageId, Item, Page, PathSegment, PositionedGlyph, Primitive, Rect, Rgb,
    Stroke,
};
use composer_core::text::FontSize;
use pdf_writer::{Content, Finish, Name, TextStr};

use crate::PdfError;
use crate::font::EmbeddedFont;
use crate::units::{PageSpace, channel, length, quantise};

/// What the content stream refers to.
pub(crate) struct Resources<'a> {
    pub(crate) fonts: &'a BTreeMap<FontId, EmbeddedFont>,
    pub(crate) images: &'a BTreeMap<ImageId, String>,
}

/// The content stream of one page, uncompressed.
pub(crate) fn page_content(page: &Page, resources: &Resources<'_>) -> Result<Vec<u8>, PdfError> {
    let space = PageSpace::new(page.size.height);
    let mut content = Content::new();
    for item in &page.items {
        draw(&mut content, space, item, resources)?;
    }
    Ok(content.finish().into_vec())
}

fn draw(
    content: &mut Content,
    space: PageSpace,
    item: &Item,
    resources: &Resources<'_>,
) -> Result<(), PdfError> {
    match &item.primitive {
        Primitive::Rect { rect, fill, stroke } => {
            if fill.is_none() && stroke.is_none() {
                return Ok(());
            }
            content.save_state();
            let (x, y, w, h) = rect_in(space, *rect);
            content.rect(x, y, w, h);
            paint(
                content,
                fill.map(|color| (color, FillRule::NonZero)),
                *stroke,
            );
            content.restore_state();
        }
        Primitive::Line { from, to, stroke } => {
            content.save_state();
            let (x0, y0) = space.point(*from);
            let (x1, y1) = space.point(*to);
            content.move_to(x0, y0).line_to(x1, y1);
            paint(content, None, Some(*stroke));
            content.restore_state();
        }
        Primitive::Path {
            segments,
            fill,
            stroke,
        } => {
            if segments.is_empty() || (fill.is_none() && stroke.is_none()) {
                return Ok(());
            }
            if !matches!(segments.first(), Some(PathSegment::MoveTo(_))) {
                return Err(PdfError::InvalidPath {
                    element: item.source.element.clone(),
                });
            }
            content.save_state();
            for segment in segments {
                match *segment {
                    PathSegment::MoveTo(point) => {
                        let (x, y) = space.point(point);
                        content.move_to(x, y);
                    }
                    PathSegment::LineTo(point) => {
                        let (x, y) = space.point(point);
                        content.line_to(x, y);
                    }
                    PathSegment::CubicTo(c1, c2, end) => {
                        let (x1, y1) = space.point(c1);
                        let (x2, y2) = space.point(c2);
                        let (x3, y3) = space.point(end);
                        content.cubic_to(x1, y1, x2, y2, x3, y3);
                    }
                    PathSegment::Close => {
                        content.close_path();
                    }
                    _ => {
                        return Err(PdfError::UnsupportedPrimitive {
                            element: item.source.element.clone(),
                        });
                    }
                }
            }
            paint(content, fill.map(|fill| (fill.color, fill.rule)), *stroke);
            content.restore_state();
        }
        Primitive::Image { image, rect } => {
            let name = resources
                .images
                .get(image)
                .ok_or(PdfError::UnknownImage(*image))?;
            let (x, y, w, h) = rect_in(space, *rect);
            content
                .save_state()
                .transform([w, 0.0, 0.0, h, x, y])
                .x_object(Name(name.as_bytes()))
                .restore_state();
        }
        Primitive::GlyphRun {
            font,
            size,
            color,
            origin,
            glyphs,
        } => {
            let embedded = resources
                .fonts
                .get(font)
                .ok_or(PdfError::UnknownFont(*font))?;
            if glyphs.is_empty() {
                return Ok(());
            }
            let (x, y) = space.point(*origin);
            content.save_state();
            set_fill(content, *color);
            content
                .begin_text()
                .set_font(Name(embedded.resource.as_bytes()), points(*size))
                .set_text_matrix([1.0, 0.0, 0.0, 1.0, x, y]);
            show_glyphs(content, embedded, *size, glyphs)?;
            content.end_text().restore_state();
        }
        _ => {
            return Err(PdfError::UnsupportedPrimitive {
                element: item.source.element.clone(),
            });
        }
    }
    Ok(())
}

/// The text of a glyph use when it differs from the font's `ToUnicode`
/// text for that glyph.
fn actual_text<'g>(font: &EmbeddedFont, glyph: &'g PositionedGlyph) -> Option<&'g str> {
    (glyph.text != font.unicode_text(glyph.glyph)).then_some(glyph.text.as_str())
}

/// Shows the glyphs of a run with `TJ`. The font program advances each glyph
/// by its `hmtx` width; the difference to the position the layout chose
/// (kerning, offsets) is written as a `TJ` adjustment, and vertical offsets
/// as text rise (`Ts`). Positions are computed from integer font units, so
/// rounding never accumulates along the line.
///
/// A glyph whose text differs from what `ToUnicode` maps it to (one glyph
/// for two characters, e.g. space and no-break space) is shown on its own,
/// inside `/Span <</ActualText (…)>> BDC … EMC`, so text extraction returns
/// the text of this use (tracked limitation L1).
fn show_glyphs(
    content: &mut Content,
    font: &EmbeddedFont,
    size: FontSize,
    glyphs: &[PositionedGlyph],
) -> Result<(), PdfError> {
    let upem = f64::from(font.units_per_em());
    let size_pt = f64::from(size.millipoints()) / 1000.0;
    // Pen position of the PDF text cursor and of the layout, in font units
    // relative to the run's origin.
    let mut pdf_pen: i64 = 0;
    let mut layout_pen: i64 = 0;
    let mut rise: i32 = 0;
    let mut index = 0;
    while index < glyphs.len() {
        let segment_rise = glyphs[index].y_offset;
        if segment_rise != rise {
            content.set_rise(quantise(f64::from(segment_rise), size_pt / upem));
            rise = segment_rise;
        }
        // A glyph with its own text forms a segment of one glyph.
        let actual = actual_text(font, &glyphs[index]);
        if let Some(text) = actual {
            content
                .begin_marked_content_with_properties(Name(b"Span"))
                .properties()
                .actual_text(TextStr(text));
        }
        let mut shown = content.show_positioned();
        let mut items = shown.items();
        let first = index;
        while let Some(glyph) = glyphs.get(index).filter(|g| {
            g.y_offset == segment_rise
                && if actual.is_some() {
                    index == first
                } else {
                    actual_text(font, g).is_none()
                }
        }) {
            let cid = font.cid(glyph.glyph).ok_or_else(|| PdfError::Font {
                font: font.resource.clone(),
                message: format!("glyph {} was not prepared", glyph.glyph.index()),
            })?;
            let target = layout_pen + i64::from(glyph.x_offset);
            let adjust = target - pdf_pen;
            if adjust != 0 {
                // TJ numbers move left by n/1000 em.
                items.adjust(quantise(-(adjust as f64), 1000.0 / upem));
            }
            items.show(pdf_writer::Str(&cid.to_be_bytes()));
            pdf_pen = target + i64::from(font.advance(glyph.glyph));
            layout_pen += i64::from(glyph.x_advance);
            index += 1;
        }
        items.finish();
        shown.finish();
        if actual.is_some() {
            content.end_marked_content();
        }
    }
    if rise != 0 {
        content.set_rise(0.0);
    }
    Ok(())
}

fn points(size: FontSize) -> f32 {
    quantise(f64::from(size.millipoints()), 1.0 / 1000.0)
}

/// Lower-left corner, width and height in PDF space.
fn rect_in(space: PageSpace, rect: Rect) -> (f32, f32, f32, f32) {
    let bottom_left = composer_core::display::Point::new(
        rect.origin.x,
        composer_core::display::Length::from_um(
            rect.origin.y.um().saturating_add(rect.size.height.um()),
        ),
    );
    let (x, y) = space.point(bottom_left);
    (x, y, length(rect.size.width), length(rect.size.height))
}

fn set_fill(content: &mut Content, color: Rgb) {
    content.set_fill_rgb(channel(color.r), channel(color.g), channel(color.b));
}

fn paint(content: &mut Content, fill: Option<(Rgb, FillRule)>, stroke: Option<Stroke>) {
    if let Some((color, _)) = fill {
        set_fill(content, color);
    }
    if let Some(stroke) = stroke {
        content
            .set_stroke_rgb(
                channel(stroke.color.r),
                channel(stroke.color.g),
                channel(stroke.color.b),
            )
            .set_line_width(length(stroke.width));
    }
    match (fill, stroke.is_some()) {
        (Some((_, FillRule::NonZero)), false) => content.fill_nonzero(),
        (Some((_, FillRule::EvenOdd)), false) => content.fill_even_odd(),
        (Some((_, FillRule::NonZero)), true) => content.fill_nonzero_and_stroke(),
        (Some((_, FillRule::EvenOdd)), true) => content.fill_even_odd_and_stroke(),
        (None, _) => content.stroke(),
    };
}

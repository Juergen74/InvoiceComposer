//! Drawing the primitives of a page: one function per primitive, in the
//! painting order of the display list, as `composer-pdf/src/content.rs`
//! writes them. Strokes follow the PDF defaults the writer relies on: butt
//! caps, miter joins with miter limit 10, centred on the outline.

use std::collections::HashMap;

use composer_core::display::{
    FillRule, FontId, ImageColor, Item, LaidOutDocument, Length, Page, PathSegment, Point,
    PositionedGlyph, Primitive, RasterImage, Rect, Rgb, Stroke,
};
use composer_core::text::{FontSize, GlyphId, GlyphOutlines, OutlineSink};
use tiny_skia::{
    Color, FilterQuality, IntSize, LineCap, LineJoin, Paint, Path, PathBuilder, Pattern, Pixmap,
    SpreadMode, Transform,
};

use crate::{RasterError, RgbaImage};

/// Millimetres per PostScript point.
const MM_PER_PT: f64 = 25.4 / 72.0;

/// The PDF default miter limit (ISO 32000-1, table 52).
const PDF_MITER_LIMIT: f32 = 10.0;

/// A page being drawn: the pixmap and the mm → pixel scale.
pub(crate) struct Canvas {
    pub(crate) pixmap: Pixmap,
    pub(crate) px_per_mm: f64,
    glyphs: HashMap<(FontId, GlyphId), Option<Path>>,
    outlines: HashMap<FontId, GlyphOutlines>,
    images: HashMap<usize, Pixmap>,
}

impl Canvas {
    /// White paper of the given size.
    pub(crate) fn new(width: u32, height: u32, px_per_mm: f32) -> Result<Self, RasterError> {
        let mut pixmap = Pixmap::new(width, height).ok_or(RasterError::PageTooLarge {
            px_per_mm: px_per_mm.to_string(),
        })?;
        pixmap.fill(Color::WHITE);
        Ok(Self {
            pixmap,
            px_per_mm: f64::from(px_per_mm),
            glyphs: HashMap::new(),
            outlines: HashMap::new(),
            images: HashMap::new(),
        })
    }

    /// A display-list length in pixels.
    pub(crate) fn px(&self, length: Length) -> f32 {
        (length.to_mm() * self.px_per_mm) as f32
    }

    /// A display-list point in pixels.
    pub(crate) fn point(&self, point: Point) -> (f32, f32) {
        (self.px(point.x), self.px(point.y))
    }

    /// The finished page, not premultiplied.
    pub(crate) fn into_image(self) -> RgbaImage {
        let (width, height) = (self.pixmap.width(), self.pixmap.height());
        RgbaImage {
            width,
            height,
            pixels: self.pixmap.take_demultiplied(),
        }
    }

    pub(crate) fn draw_page(
        &mut self,
        document: &LaidOutDocument,
        page: &Page,
    ) -> Result<(), RasterError> {
        for item in &page.items {
            self.draw_item(document, item)?;
        }
        Ok(())
    }

    fn draw_item(&mut self, document: &LaidOutDocument, item: &Item) -> Result<(), RasterError> {
        match &item.primitive {
            Primitive::Rect { rect, fill, stroke } => {
                if let Some(path) = self.rect_path(*rect) {
                    self.paint(&path, fill.map(|c| (c, FillRule::NonZero)), *stroke);
                }
            }
            Primitive::Line { from, to, stroke } => {
                let mut builder = PathBuilder::new();
                let (x0, y0) = self.point(*from);
                let (x1, y1) = self.point(*to);
                builder.move_to(x0, y0);
                builder.line_to(x1, y1);
                if let Some(path) = builder.finish() {
                    self.paint(&path, None, Some(*stroke));
                }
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
                    return Err(RasterError::InvalidPath {
                        element: item.source.element.clone(),
                    });
                }
                let mut builder = PathBuilder::new();
                for segment in segments {
                    match *segment {
                        PathSegment::MoveTo(p) => {
                            let (x, y) = self.point(p);
                            builder.move_to(x, y);
                        }
                        PathSegment::LineTo(p) => {
                            let (x, y) = self.point(p);
                            builder.line_to(x, y);
                        }
                        PathSegment::CubicTo(c1, c2, end) => {
                            let (x1, y1) = self.point(c1);
                            let (x2, y2) = self.point(c2);
                            let (x, y) = self.point(end);
                            builder.cubic_to(x1, y1, x2, y2, x, y);
                        }
                        PathSegment::Close => builder.close(),
                        _ => {
                            return Err(RasterError::UnsupportedPrimitive {
                                element: item.source.element.clone(),
                            });
                        }
                    }
                }
                if let Some(path) = builder.finish() {
                    self.paint(&path, fill.map(|f| (f.color, f.rule)), *stroke);
                }
            }
            Primitive::Image { image, rect } => {
                let raster = document
                    .images
                    .get(*image)
                    .ok_or(RasterError::UnknownImage(*image))?;
                self.draw_image(image.index(), raster, *rect);
            }
            Primitive::GlyphRun {
                font,
                size,
                color,
                origin,
                glyphs,
            } => self.draw_glyph_run(document, item, *font, *size, *color, *origin, glyphs)?,
            _ => {
                return Err(RasterError::UnsupportedPrimitive {
                    element: item.source.element.clone(),
                });
            }
        }
        Ok(())
    }

    /// The outline of a rectangle as a closed path (also for zero width or
    /// height, which a stroke still draws, as in the PDF).
    fn rect_path(&self, rect: Rect) -> Option<Path> {
        let (x0, y0) = self.point(rect.origin);
        let x1 = x0 + self.px(rect.size.width);
        let y1 = y0 + self.px(rect.size.height);
        let mut builder = PathBuilder::new();
        builder.move_to(x0, y0);
        builder.line_to(x1, y0);
        builder.line_to(x1, y1);
        builder.line_to(x0, y1);
        builder.close();
        builder.finish()
    }

    /// Fills, then strokes, like the PDF operators `f`, `f*`, `B`, `B*`, `S`.
    fn paint(&mut self, path: &Path, fill: Option<(Rgb, FillRule)>, stroke: Option<Stroke>) {
        if let Some((color, rule)) = fill {
            let rule = match rule {
                FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
                FillRule::NonZero => tiny_skia::FillRule::Winding,
            };
            self.pixmap
                .fill_path(path, &solid(color), rule, Transform::identity(), None);
        }
        if let Some(stroke) = stroke {
            let style = tiny_skia::Stroke {
                // Zero is a hairline, one device pixel wide, as in PDF.
                width: self.px(stroke.width),
                miter_limit: PDF_MITER_LIMIT,
                line_cap: LineCap::Butt,
                line_join: LineJoin::Miter,
                dash: None,
            };
            self.pixmap.stroke_path(
                path,
                &solid(stroke.color),
                &style,
                Transform::identity(),
                None,
            );
        }
    }

    /// An image stretched to its rectangle, bilinear, colours as sRGB
    /// (tracked limitation L2: PNG colour profiles are ignored).
    fn draw_image(&mut self, index: usize, raster: &RasterImage, rect: Rect) {
        let (x, y) = self.point(rect.origin);
        let (w, h) = (self.px(rect.size.width), self.px(rect.size.height));
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let pixmap = match self.images.entry(index) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => match image_pixmap(raster) {
                Some(pixmap) => entry.insert(pixmap),
                None => return,
            },
        };
        let transform = Transform::from_row(
            w / pixmap.width() as f32,
            0.0,
            0.0,
            h / pixmap.height() as f32,
            x,
            y,
        );
        // Filled as an anti-aliased rectangle with the image as pattern, so
        // its edges fall between pixels like those of a filled rectangle.
        let Some(target) = tiny_skia::Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let paint = Paint {
            shader: Pattern::new(
                pixmap.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bilinear,
                1.0,
                transform,
            ),
            anti_alias: true,
            ..Paint::default()
        };
        self.pixmap
            .fill_rect(target, &paint, Transform::identity(), None);
    }

    /// Glyph `i` sits at `origin.x + (advances before it + x_offset) × size /
    /// units_per_em`, `y_offset` above the baseline (the contract of
    /// [`Primitive::GlyphRun`]). Outlines come from the run's own face,
    /// unhinted, and are filled with the non-zero rule.
    #[allow(clippy::too_many_arguments)]
    fn draw_glyph_run(
        &mut self,
        document: &LaidOutDocument,
        item: &Item,
        font: FontId,
        size: FontSize,
        color: Rgb,
        origin: Point,
        glyphs: &[PositionedGlyph],
    ) -> Result<(), RasterError> {
        let face = document
            .fonts
            .get(font)
            .ok_or(RasterError::UnknownFont(font))?;
        if glyphs.is_empty() {
            return Ok(());
        }
        let upem = f64::from(face.units_per_em().max(1));
        // Pixels per font unit.
        let scale = size.to_points() * MM_PER_PT * self.px_per_mm / upem;
        let (x0, y0) = (
            origin.x.to_mm() * self.px_per_mm,
            origin.y.to_mm() * self.px_per_mm,
        );
        let paint = solid(color);
        let mut pen: i64 = 0;
        for glyph in glyphs {
            self.cache_glyph(face, font, glyph.glyph, &item.source.element)?;
            if let Some(Some(path)) = self.glyphs.get(&(font, glyph.glyph)) {
                let x = x0 + (pen + i64::from(glyph.x_offset)) as f64 * scale;
                let y = y0 - f64::from(glyph.y_offset) * scale;
                let transform =
                    Transform::from_row(scale as f32, 0.0, 0.0, -scale as f32, x as f32, y as f32);
                self.pixmap
                    .fill_path(path, &paint, tiny_skia::FillRule::Winding, transform, None);
            }
            pen += i64::from(glyph.x_advance);
        }
        Ok(())
    }

    /// Reads the outline of a glyph in font units (y up) into the cache,
    /// once per face and glyph. `None` is a glyph without ink.
    fn cache_glyph(
        &mut self,
        face: &composer_core::text::FontFace,
        font: FontId,
        glyph: GlyphId,
        element: &str,
    ) -> Result<(), RasterError> {
        if self.glyphs.contains_key(&(font, glyph)) {
            return Ok(());
        }
        let outlines = self.outlines.entry(font).or_insert_with(|| face.outlines());
        let mut sink = PathSink(PathBuilder::new());
        outlines
            .draw(glyph, &mut sink)
            .map_err(|error| RasterError::Font {
                element: element.to_owned(),
                message: error.to_string(),
            })?;
        self.glyphs.insert((font, glyph), sink.0.finish());
        Ok(())
    }
}

/// An opaque, anti-aliased paint.
pub(crate) fn solid(color: Rgb) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, 255);
    paint.anti_alias = true;
    paint
}

/// A premultiplied RGBA pixmap of a decoded image.
fn image_pixmap(raster: &RasterImage) -> Option<Pixmap> {
    let pixels = raster.width() as usize * raster.height() as usize;
    let samples = raster.samples();
    let alpha = raster.alpha();
    let mut data = Vec::with_capacity(pixels * 4);
    for index in 0..pixels {
        let (r, g, b) = match raster.color() {
            ImageColor::Gray => {
                let v = *samples.get(index)?;
                (v, v, v)
            }
            ImageColor::Rgb => {
                let p = samples.get(index * 3..index * 3 + 3)?;
                (p[0], p[1], p[2])
            }
        };
        let a = match alpha {
            Some(alpha) => *alpha.get(index)?,
            None => 255,
        };
        data.extend_from_slice(&[premultiply(r, a), premultiply(g, a), premultiply(b, a), a]);
    }
    Pixmap::from_vec(data, IntSize::from_wh(raster.width(), raster.height())?)
}

fn premultiply(value: u8, alpha: u8) -> u8 {
    // Rounded value × alpha / 255, exact in integers.
    let product = u32::from(value) * u32::from(alpha) + 128;
    ((product + (product >> 8)) >> 8) as u8
}

struct PathSink(PathBuilder);

impl OutlineSink for PathSink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to(cx, cy, x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

#[cfg(test)]
mod tests {
    use super::premultiply;

    #[test]
    fn premultiplication_rounds_exactly() {
        for value in 0..=255u8 {
            for alpha in 0..=255u8 {
                let exact = (f64::from(value) * f64::from(alpha) / 255.0).round() as u8;
                assert_eq!(premultiply(value, alpha), exact, "{value} × {alpha}");
            }
        }
    }
}

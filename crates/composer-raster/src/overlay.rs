//! Inspection overlays (`docs/ARCHITECTURE.md` §7.3), drawn over the
//! finished page. One device pixel wide at every scale, half transparent,
//! so the page stays readable under them.

use composer_core::display::{LaidOutDocument, Page, Primitive, SourceTag};
use tiny_skia::{Paint, PathBuilder, Rect as SkRect, Stroke, Transform};

use crate::draw::Canvas;
use crate::hit::{Bounds, primitive_bounds};
use crate::{Overlays, RasterError};

const BOUNDS: [u8; 4] = [0, 120, 255, 170];
const BASELINE: [u8; 4] = [230, 0, 160, 170];
const MARGIN: [u8; 4] = [0, 170, 90, 170];
const HIGHLIGHT_FILL: [u8; 4] = [255, 170, 0, 60];
const HIGHLIGHT_LINE: [u8; 4] = [255, 120, 0, 230];

fn paint(rgba: [u8; 4]) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
    paint.anti_alias = false;
    paint
}

/// A pixel-snapped rectangle outline, `(left, top, right, bottom)` in
/// pixels: the line runs through the centres of the edge pixels.
fn outline(canvas: &mut Canvas, (l, t, r, b): (f32, f32, f32, f32), rgba: [u8; 4], width: f32) {
    let snap = |v: f32| v.floor() + 0.5;
    let mut builder = PathBuilder::new();
    let (l, t, r, b) = (snap(l), snap(t), snap(r.max(l)), snap(b.max(t)));
    builder.move_to(l, t);
    builder.line_to(r, t);
    builder.line_to(r, b);
    builder.line_to(l, b);
    builder.close();
    if let Some(path) = builder.finish() {
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        canvas
            .pixmap
            .stroke_path(&path, &paint(rgba), &stroke, Transform::identity(), None);
    }
}

fn to_px(canvas: &Canvas, b: Bounds) -> (f32, f32, f32, f32) {
    let s = canvas.px_per_mm;
    (
        (b.left * s) as f32,
        (b.top * s) as f32,
        (b.right * s) as f32,
        (b.bottom * s) as f32,
    )
}

fn tag_px(canvas: &Canvas, tag: &SourceTag) -> (f32, f32, f32, f32) {
    let (l, t) = canvas.point(tag.rect.origin);
    (
        l,
        t,
        l + canvas.px(tag.rect.size.width),
        t + canvas.px(tag.rect.size.height),
    )
}

pub(crate) fn draw(
    canvas: &mut Canvas,
    document: &LaidOutDocument,
    page: &Page,
    overlays: &Overlays,
) -> Result<(), RasterError> {
    if let Some(margins) = overlays.margins {
        let (w, h) = (canvas.px(page.size.width), canvas.px(page.size.height));
        let rect = (
            canvas.px(margins.left),
            canvas.px(margins.top),
            w - canvas.px(margins.right) - 1.0,
            h - canvas.px(margins.bottom) - 1.0,
        );
        outline(canvas, rect, MARGIN, 1.0);
    }
    if overlays.element_bounds {
        let mut seen: Vec<&SourceTag> = Vec::new();
        for item in &page.items {
            if !seen.contains(&&item.source) {
                seen.push(&item.source);
                let rect = tag_px(canvas, &item.source);
                outline(canvas, rect, BOUNDS, 1.0);
            }
        }
    }
    if overlays.baselines {
        for item in &page.items {
            if let Primitive::GlyphRun { origin, .. } = &item.primitive
                && let Some(bounds) = primitive_bounds(document, &item.primitive)?
            {
                let y = canvas.px(origin.y).floor();
                let (l, _, r, _) = to_px(canvas, bounds);
                if let Some(rect) = SkRect::from_ltrb(l.floor(), y, r.ceil().max(l + 1.0), y + 1.0)
                {
                    canvas
                        .pixmap
                        .fill_rect(rect, &paint(BASELINE), Transform::identity(), None);
                }
            }
        }
    }
    // The highlighted tag, or every tag of the selected element.
    let selected = |tag: &SourceTag| {
        overlays.highlight.as_ref() == Some(tag)
            || overlays.highlight_element.as_deref() == Some(tag.element.as_str())
    };
    let mut outlined: Vec<&SourceTag> = Vec::new();
    for item in page.items.iter().filter(|item| selected(&item.source)) {
        if let Some(bounds) = primitive_bounds(document, &item.primitive)? {
            let (l, t, r, b) = to_px(canvas, bounds);
            if let Some(rect) = SkRect::from_ltrb(l, t, r.max(l + 1.0), b.max(t + 1.0)) {
                canvas
                    .pixmap
                    .fill_rect(rect, &paint(HIGHLIGHT_FILL), Transform::identity(), None);
            }
        }
        if !outlined.contains(&&item.source) {
            outlined.push(&item.source);
        }
    }
    for tag in outlined {
        let rect = tag_px(canvas, tag);
        outline(canvas, rect, HIGHLIGHT_LINE, 2.0);
    }
    Ok(())
}

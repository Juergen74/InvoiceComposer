//! Display list → RGBA pixels and hit testing (`docs/ARCHITECTURE.md` §7).
//! **No stability promise**: use the `invoicecomposer` facade.
//!
//! The preview is a second *drawing* of the display list, never a second
//! layout: it reads the same [`LaidOutDocument`] the PDF writer reads and
//! draws exactly its primitives. Text arrives as glyph runs that
//! `composer-core` has already shaped and positioned; this crate only fills
//! the glyph outlines of the document's own faces
//! ([`composer_core::text::GlyphOutlines`], unhinted) at the positions the
//! run states. It never shapes, measures, wraps or breaks text, and never
//! decides where anything goes.
//!
//! Rasterisation is tiny-skia on the CPU: anti-aliased, white paper, no
//! colour management (display-list colours are sRGB already). Output is
//! reproducible on one platform and within the pixel tolerance of guarantee
//! G3 across platforms ([`tolerance`], `docs/M4_RASTER_PREVIEW.md`).
//!
//! Must not depend on `composer-pdf` or any GUI crate (`tools/layer-check`).

mod draw;
mod hit;
mod overlay;
pub mod tolerance;

use std::fmt;

use composer_core::display::{FontId, ImageId, LaidOutDocument, Length, Size, SourceTag};

/// The largest width or height of a rendered page, in pixels. A4 at
/// 1200 dpi is 9921 × 14031 pixels; anything larger is a caller error
/// (a zoom factor gone wrong), not a preview.
pub const MAX_SIDE_PX: u32 = 16_384;

/// The most pixels one rendered page may have (tracked limitation L3,
/// `docs/M7_THEME_DESIGNER.md`): A4 at 600 dpi (4961 × 7016 ≈ 34.8 million
/// pixels) fits. A page of this size takes about 137 MiB as RGBA; drawing
/// it needs that once (the image is demultiplied in place), plus the
/// decoded images of the page. [`RenderOptions::max_pixels`] can lower the
/// budget, never raise it.
pub const MAX_PIXELS: u64 = 36_000_000;

/// An RGBA8 image, rows top to bottom, not premultiplied.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RgbaImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    /// An image from its parts; `None` unless `pixels` holds exactly
    /// `width * height * 4` bytes.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let expected = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
        (pixels.len() == expected).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    /// The RGBA value of a pixel, `None` outside the image.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = (y as usize * self.width as usize + x as usize) * 4;
        let p = self.pixels.get(index..index + 4)?;
        Some([p[0], p[1], p[2], p[3]])
    }
}

/// How to render a page: the scale and the inspection overlays.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RenderOptions {
    /// Pixels per millimetre (150 dpi ≈ 5.906).
    pub px_per_mm: f32,
    /// Inspection overlays drawn over the page (designer, §7.3).
    pub overlays: Overlays,
    /// The most pixels the page may have; larger requests fail with
    /// [`RasterError::OverBudget`] before anything is allocated. At most
    /// [`MAX_PIXELS`] (the default).
    pub max_pixels: u64,
}

impl RenderOptions {
    /// Plain page at `px_per_mm`, no overlays.
    pub fn new(px_per_mm: f32) -> Self {
        Self {
            px_per_mm,
            overlays: Overlays::default(),
            max_pixels: MAX_PIXELS,
        }
    }

    /// Plain page at `dpi` dots per inch.
    pub fn at_dpi(dpi: f32) -> Self {
        Self::new(dpi / 25.4)
    }
}

/// Inspection overlays. They are drawn on top of the page in fixed,
/// half-transparent colours, one device pixel wide at every scale, and are
/// never part of the PDF.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Overlays {
    /// Outline the rectangle of every element ([`SourceTag::rect`]).
    pub element_bounds: bool,
    /// Draw the baseline of every glyph run.
    pub baselines: bool,
    /// Draw the page margins. The display list does not know them; the
    /// caller passes the theme's margins.
    pub margins: Option<Margins>,
    /// Highlight the items with this source tag (the selection in the
    /// designer, typically from [`hit_test`]).
    pub highlight: Option<SourceTag>,
    /// Highlight every item of the element with this id (the selected
    /// element in the designer), whatever data it shows.
    pub highlight_element: Option<String>,
}

/// Distances from the page edges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Margins {
    /// From the top edge.
    pub top: Length,
    /// From the right edge.
    pub right: Length,
    /// From the bottom edge.
    pub bottom: Length,
    /// From the left edge.
    pub left: Length,
}

impl Margins {
    /// Margins in the order top, right, bottom, left (as in CSS).
    pub const fn new(top: Length, right: Length, bottom: Length, left: Length) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }
}

/// The pixel size of a page at `px_per_mm`: each side rounded to the
/// nearest pixel, at least 1. A4 at 150 dpi is 1240 × 1754.
pub fn page_size_px(size: Size, px_per_mm: f32) -> Result<(u32, u32), RasterError> {
    if !px_per_mm.is_finite() || px_per_mm <= 0.0 {
        return Err(RasterError::InvalidScale {
            px_per_mm: px_per_mm.to_string(),
        });
    }
    let side = |length: Length| -> Option<u32> {
        let px = (length.to_mm() * f64::from(px_per_mm)).round().max(1.0);
        (px <= f64::from(MAX_SIDE_PX)).then_some(px as u32)
    };
    match (side(size.width), side(size.height)) {
        (Some(width), Some(height)) if size.width.um() > 0 && size.height.um() > 0 => {
            Ok((width, height))
        }
        _ => Err(RasterError::PageTooLarge {
            px_per_mm: px_per_mm.to_string(),
        }),
    }
}

/// The largest scale in pixels per millimetre at which a page of `size`
/// stays within `max_pixels` (and [`MAX_PIXELS`], [`MAX_SIDE_PX`]); for
/// clamping a zoom factor. `0.0` for a page without area.
pub fn max_px_per_mm(size: Size, max_pixels: u64) -> f32 {
    let (width, height) = (size.width.to_mm(), size.height.to_mm());
    if width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let budget = max_pixels.min(MAX_PIXELS) as f64;
    let by_area = (budget / (width * height)).sqrt();
    let by_side = f64::from(MAX_SIDE_PX) / width.max(height);
    // Slightly below the limit, so that rounding to whole pixels stays in.
    let mut scale = (by_area.min(by_side) * 0.999) as f32;
    while scale > 0.0 && !fits(size, scale, max_pixels) {
        scale *= 0.999;
    }
    scale
}

fn fits(size: Size, px_per_mm: f32, max_pixels: u64) -> bool {
    page_size_px(size, px_per_mm).is_ok_and(|(width, height)| {
        u64::from(width) * u64::from(height) <= max_pixels.min(MAX_PIXELS)
    })
}

/// Draws one page at `px_per_mm` pixels per millimetre, without overlays.
pub fn render_page(
    document: &LaidOutDocument,
    page: usize,
    px_per_mm: f32,
) -> Result<RgbaImage, RasterError> {
    render_page_with(document, page, &RenderOptions::new(px_per_mm))
}

/// Draws one page with the given scale and overlays.
pub fn render_page_with(
    document: &LaidOutDocument,
    page: usize,
    options: &RenderOptions,
) -> Result<RgbaImage, RasterError> {
    let content = document
        .pages
        .get(page)
        .ok_or(RasterError::PageOutOfRange {
            page,
            pages: document.pages.len(),
        })?;
    let (width, height) = page_size_px(content.size, options.px_per_mm)?;
    let max_pixels = options.max_pixels.min(MAX_PIXELS);
    if u64::from(width) * u64::from(height) > max_pixels {
        return Err(RasterError::OverBudget {
            width,
            height,
            max_pixels,
        });
    }
    let mut canvas = draw::Canvas::new(width, height, options.px_per_mm)?;
    canvas.draw_page(document, content)?;
    overlay::draw(&mut canvas, document, content, &options.overlays)?;
    Ok(canvas.into_image())
}

/// The source tags of the items at a point of a page, topmost first, each
/// tag once.
///
/// An item is hit when the point lies in its element's rectangle
/// ([`SourceTag::rect`]) or in the bounds of what it draws: a glyph run from
/// the face's descender to its ascender over its advance, a line or outline
/// widened by half its stroke width, an image or rectangle where it is
/// placed, a path within the box around its points. Edges count as inside.
/// Points outside the page, and non-finite coordinates, hit nothing.
pub fn hit_test(
    document: &LaidOutDocument,
    page: usize,
    x_mm: f32,
    y_mm: f32,
) -> Result<Vec<SourceTag>, RasterError> {
    let content = document
        .pages
        .get(page)
        .ok_or(RasterError::PageOutOfRange {
            page,
            pages: document.pages.len(),
        })?;
    hit::hit_test(document, content, f64::from(x_mm), f64::from(y_mm))
}

/// Why a page could not be rendered or queried.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RasterError {
    /// The document has no page with this index.
    PageOutOfRange {
        /// The requested index.
        page: usize,
        /// Number of pages.
        pages: usize,
    },
    /// The scale is zero, negative or not a number.
    InvalidScale {
        /// The scale as given.
        px_per_mm: String,
    },
    /// The page would be wider or taller than [`MAX_SIDE_PX`], or has no
    /// area.
    PageTooLarge {
        /// The scale as given.
        px_per_mm: String,
    },
    /// The page would have more pixels than the budget
    /// ([`RenderOptions::max_pixels`], at most [`MAX_PIXELS`]).
    OverBudget {
        /// Width in pixels at the requested scale.
        width: u32,
        /// Height in pixels at the requested scale.
        height: u32,
        /// The budget.
        max_pixels: u64,
    },
    /// A glyph run refers to a face that is not in the document's font set.
    UnknownFont(FontId),
    /// An image item refers to an image that is not in the document's image
    /// set.
    UnknownImage(ImageId),
    /// A glyph outline could not be read.
    Font {
        /// The element the run belongs to.
        element: String,
        /// What went wrong.
        message: String,
    },
    /// A path does not start with `MoveTo`.
    InvalidPath {
        /// The element the path belongs to.
        element: String,
    },
    /// A primitive this version cannot draw (the enum is non-exhaustive).
    UnsupportedPrimitive {
        /// The element it belongs to.
        element: String,
    },
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PageOutOfRange { page, pages } => {
                write!(f, "page {page} does not exist (the document has {pages})")
            }
            Self::InvalidScale { px_per_mm } => {
                write!(f, "invalid scale {px_per_mm} px/mm (must be positive)")
            }
            Self::PageTooLarge { px_per_mm } => write!(
                f,
                "the page is empty or larger than {MAX_SIDE_PX} pixels per side at {px_per_mm} px/mm"
            ),
            Self::OverBudget {
                width,
                height,
                max_pixels,
            } => write!(
                f,
                "the page would be {width} × {height} pixels, more than the budget of {max_pixels} pixels; choose a smaller zoom"
            ),
            Self::UnknownFont(id) => write!(f, "font {} is not in the font set", id.index()),
            Self::UnknownImage(id) => write!(f, "image {} is not in the image set", id.index()),
            Self::Font { element, message } => {
                write!(f, "element `{element}`: glyph outline: {message}")
            }
            Self::InvalidPath { element } => {
                write!(f, "element `{element}`: path does not start with move_to")
            }
            Self::UnsupportedPrimitive { element } => {
                write!(
                    f,
                    "element `{element}`: primitive not supported by the preview"
                )
            }
        }
    }
}

impl std::error::Error for RasterError {}

#[cfg(test)]
mod tests {
    use super::*;
    use composer_core::display::Page;

    #[test]
    fn page_sizes_round_to_whole_pixels() {
        assert_eq!(page_size_px(Size::A4, 150.0 / 25.4), Ok((1240, 1754)));
        assert_eq!(page_size_px(Size::A4, 72.0 / 25.4), Ok((595, 842)));
        assert_eq!(page_size_px(Size::A4, 1e-6), Ok((1, 1)));
        assert!(matches!(
            page_size_px(Size::A4, 0.0),
            Err(RasterError::InvalidScale { .. })
        ));
        assert!(matches!(
            page_size_px(Size::A4, f32::NAN),
            Err(RasterError::InvalidScale { .. })
        ));
        assert!(matches!(
            page_size_px(Size::A4, 100.0),
            Err(RasterError::PageTooLarge { .. })
        ));
        assert!(matches!(
            page_size_px(Size::default(), 5.0),
            Err(RasterError::PageTooLarge { .. })
        ));
    }

    #[test]
    fn the_pixel_budget_is_checked_before_drawing() {
        let document = LaidOutDocument::new(vec![Page::new(Size::A4)]);
        // A4 at 600 dpi fits the default budget; at 1200 dpi it does not,
        // although each side is below MAX_SIDE_PX (limitation L3).
        let at_600 = RenderOptions::at_dpi(600.0);
        assert_eq!(page_size_px(Size::A4, at_600.px_per_mm), Ok((4961, 7016)));
        assert!(fits(Size::A4, at_600.px_per_mm, MAX_PIXELS));
        let at_1200 = RenderOptions::at_dpi(1200.0);
        assert_eq!(page_size_px(Size::A4, at_1200.px_per_mm), Ok((9921, 14031)));
        assert_eq!(
            render_page_with(&document, 0, &at_1200),
            Err(RasterError::OverBudget {
                width: 9921,
                height: 14031,
                max_pixels: MAX_PIXELS
            })
        );
        // A caller can lower the budget, not raise it.
        let mut small = RenderOptions::new(2.0);
        small.max_pixels = 1000;
        assert!(matches!(
            render_page_with(&document, 0, &small),
            Err(RasterError::OverBudget {
                max_pixels: 1000,
                ..
            })
        ));
        let mut huge = at_1200;
        huge.max_pixels = u64::MAX;
        assert!(matches!(
            render_page_with(&document, 0, &huge),
            Err(RasterError::OverBudget {
                max_pixels: MAX_PIXELS,
                ..
            })
        ));
    }

    #[test]
    fn the_largest_scale_fits_the_budget() {
        for budget in [1_000, 2_000_000, MAX_PIXELS, u64::MAX] {
            let scale = max_px_per_mm(Size::A4, budget);
            assert!(scale > 0.0);
            assert!(fits(Size::A4, scale, budget), "{budget}");
            assert!(!fits(Size::A4, scale * 1.01, budget), "{budget}");
        }
        assert_eq!(max_px_per_mm(Size::default(), MAX_PIXELS), 0.0);
    }

    #[test]
    fn missing_pages_are_typed_errors() {
        let document = LaidOutDocument::default();
        assert_eq!(
            render_page(&document, 0, 5.9),
            Err(RasterError::PageOutOfRange { page: 0, pages: 0 })
        );
        assert_eq!(
            hit_test(&document, 1, 10.0, 10.0),
            Err(RasterError::PageOutOfRange { page: 1, pages: 0 })
        );
    }

    #[test]
    fn an_empty_page_is_white_paper() {
        let document = LaidOutDocument::new(vec![Page::new(Size::A4)]);
        let image = render_page(&document, 0, 1.0).unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!((image.width, image.height), (210, 297));
        assert!(image.pixels.iter().all(|&byte| byte == 255));
        assert_eq!(image.pixel(209, 296), Some([255; 4]));
        assert_eq!(image.pixel(210, 0), None);
    }
}

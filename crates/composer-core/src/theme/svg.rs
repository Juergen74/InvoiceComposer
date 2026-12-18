//! SVG assets: a controlled subset, converted once into filled paths
//! (`docs/TECHNOLOGY_ASSESSMENT.md` §6).
//!
//! usvg parses the file (CSS resolved, shapes turned into paths, `use`
//! expanded, units resolved) without text, fonts or file access. The result
//! is checked against the subset InvoiceComposer supports and converted into
//! a [`VectorGraphic`]: paths with a solid sRGB fill and a fill rule. Strokes
//! become filled outlines here (caps, joins, miter limits and dashes
//! included), so both back ends only ever fill paths and never see SVG.
//!
//! Supported: `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`,
//! `polygon`, groups, `use` of elements in the same file, transforms,
//! `viewBox`, solid fills and strokes with fill rules, widths, caps, joins
//! and dashes, CSS styles.
//!
//! Rejected with [`SvgError::Unsupported`], naming what was found: text
//! (logos must be converted to outlines), embedded or linked images (use a
//! PNG asset), references to other files, filters, masks, clip paths,
//! patterns, gradients, opacity below 1, blend modes, `foreignObject`,
//! scripts, animation, and DTDs. Elements in other XML namespaces (editor
//! metadata such as Inkscape's) are ignored, as usvg ignores them.

use std::fmt;

use usvg::roxmltree;
use usvg::tiny_skia_path::{self, PathSegment as SkiaSegment};

/// Largest SVG file accepted, in bytes.
pub const MAX_SVG_BYTES: usize = 4 << 20;

/// Largest number of path segments after conversion.
pub const MAX_SEGMENTS: usize = 200_000;

/// An SVG converted into filled paths, in the SVG's user units with the
/// origin at the top left of its view box.
#[derive(Debug, Clone, PartialEq)]
pub struct VectorGraphic {
    /// Width of the view box.
    pub width: f64,
    /// Height of the view box.
    pub height: f64,
    /// The paths, in painting order.
    pub paths: Vec<VectorPath>,
}

/// One filled path.
#[derive(Debug, Clone, PartialEq)]
pub struct VectorPath {
    /// The segments.
    pub segments: Vec<VectorSegment>,
    /// sRGB fill colour.
    pub color: [u8; 3],
    /// `true` for the even-odd rule, `false` for non-zero.
    pub even_odd: bool,
}

/// One segment of a [`VectorPath`], in user units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VectorSegment {
    /// Starts a subpath.
    MoveTo(f64, f64),
    /// A straight line.
    LineTo(f64, f64),
    /// A cubic Bézier curve: two control points and the end point.
    CubicTo(f64, f64, f64, f64, f64, f64),
    /// Closes the subpath.
    Close,
}

/// Why an SVG could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SvgError {
    /// Not well-formed XML or not an SVG document.
    Parse {
        /// The parser's message.
        message: String,
    },
    /// A feature outside the supported subset.
    Unsupported {
        /// What was found, e.g. `` element `text` `` or `fill-opacity 0.5`.
        feature: String,
    },
    /// Larger than [`MAX_SVG_BYTES`] or [`MAX_SEGMENTS`], or an empty view box.
    TooLarge {
        /// What exceeded the limit.
        what: String,
    },
}

impl fmt::Display for SvgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { message } => write!(f, "not a readable SVG file: {message}"),
            Self::Unsupported { feature } => write!(
                f,
                "unsupported SVG feature: {feature} (supported: paths and basic shapes with solid fills and strokes)"
            ),
            Self::TooLarge { what } => write!(f, "SVG too large: {what}"),
        }
    }
}

impl std::error::Error for SvgError {}

const SVG_NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// SVG elements that may appear. Everything else in the SVG namespace is
/// rejected by name.
const ALLOWED_ELEMENTS: &[&str] = &[
    "svg", "g", "defs", "symbol", "use", "path", "rect", "circle", "ellipse", "line", "polyline",
    "polygon", "title", "desc", "metadata", "style", "switch",
];

/// Presentation attributes that would need a feature outside the subset.
const REJECTED_ATTRIBUTES: &[&str] = &["filter", "mask", "clip-path"];

impl VectorGraphic {
    /// Parses and converts an SVG file.
    pub fn from_svg(bytes: &[u8]) -> Result<Self, SvgError> {
        if bytes.len() > MAX_SVG_BYTES {
            return Err(SvgError::TooLarge {
                what: format!("{} bytes (at most {MAX_SVG_BYTES})", bytes.len()),
            });
        }
        let text = std::str::from_utf8(bytes).map_err(|_| SvgError::Parse {
            message: "not UTF-8 text (compressed .svgz is not supported)".into(),
        })?;
        let options = roxmltree::ParsingOptions {
            allow_dtd: false,
            ..roxmltree::ParsingOptions::default()
        };
        let document = roxmltree::Document::parse_with_options(text, options).map_err(|error| {
            SvgError::Parse {
                message: error.to_string(),
            }
        })?;
        check_elements(&document)?;
        let resolvers = usvg::Resolvers {
            image_href: usvg::ImageHrefResolver {
                resolve_data: Box::new(|_, _, _, _| None),
                resolve_string: Box::new(|_, _, _| None),
            },
        };
        let options = usvg::Options {
            resources_dir: None,
            ..usvg::Options::default()
        };
        let tree = usvg::Tree::from_xmltree(&document, &options, &resolvers).map_err(|error| {
            SvgError::Parse {
                message: error.to_string(),
            }
        })?;
        let size = tree.size();
        let (width, height) = (f64::from(size.width()), f64::from(size.height()));
        let mut graphic = Self {
            width,
            height,
            paths: Vec::new(),
        };
        let mut segments = 0;
        convert_group(tree.root(), &mut graphic, &mut segments)?;
        Ok(graphic)
    }
}

/// The subset check on the XML: element names and attributes that usvg
/// would otherwise drop silently (text without fonts) or resolve from
/// elsewhere (linked files).
fn check_elements(document: &roxmltree::Document<'_>) -> Result<(), SvgError> {
    let root = document.root_element();
    if root.tag_name().name() != "svg" || root.tag_name().namespace() != Some(SVG_NAMESPACE) {
        return Err(SvgError::Parse {
            message: "the root element is not an SVG `svg` element".into(),
        });
    }
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        if node.tag_name().namespace() != Some(SVG_NAMESPACE) {
            continue;
        }
        let name = node.tag_name().name();
        if !ALLOWED_ELEMENTS.contains(&name) {
            return Err(SvgError::Unsupported {
                feature: format!("element `{name}`"),
            });
        }
        for attribute in node.attributes() {
            let local = attribute.name();
            if REJECTED_ATTRIBUTES.contains(&local) && attribute.value().trim() != "none" {
                return Err(SvgError::Unsupported {
                    feature: format!("attribute `{local}` on `{name}`"),
                });
            }
            if local == "href" && !attribute.value().trim_start().starts_with('#') {
                return Err(SvgError::Unsupported {
                    feature: format!("reference to another file in `{name}`"),
                });
            }
            if local == "style" {
                for rejected in REJECTED_ATTRIBUTES {
                    if attribute.value().contains(rejected) {
                        return Err(SvgError::Unsupported {
                            feature: format!("`{rejected}` in the style of `{name}`"),
                        });
                    }
                }
            }
        }
        if name == "style" && node.text().is_some_and(|css| css.contains("@import")) {
            return Err(SvgError::Unsupported {
                feature: "CSS `@import`".into(),
            });
        }
    }
    Ok(())
}

fn convert_group(
    group: &usvg::Group,
    graphic: &mut VectorGraphic,
    segments: &mut usize,
) -> Result<(), SvgError> {
    if group.opacity().get() < 1.0 {
        return Err(unsupported(format!(
            "group opacity {}",
            group.opacity().get()
        )));
    }
    if group.blend_mode() != usvg::BlendMode::Normal {
        return Err(unsupported("blend mode".into()));
    }
    if group.clip_path().is_some() {
        return Err(unsupported("clip path".into()));
    }
    if group.mask().is_some() {
        return Err(unsupported("mask".into()));
    }
    if !group.filters().is_empty() {
        return Err(unsupported("filter".into()));
    }
    for node in group.children() {
        match node {
            usvg::Node::Group(child) => convert_group(child, graphic, segments)?,
            usvg::Node::Path(path) => convert_path(path, graphic, segments)?,
            usvg::Node::Image(_) => return Err(unsupported("image".into())),
            usvg::Node::Text(_) => return Err(unsupported("text".into())),
        }
    }
    Ok(())
}

fn unsupported(feature: String) -> SvgError {
    SvgError::Unsupported { feature }
}

fn solid(paint: &usvg::Paint, opacity: f32, what: &str) -> Result<[u8; 3], SvgError> {
    if opacity < 1.0 {
        return Err(unsupported(format!("{what}-opacity {opacity}")));
    }
    match paint {
        usvg::Paint::Color(color) => Ok([color.red, color.green, color.blue]),
        usvg::Paint::LinearGradient(_) => Err(unsupported(format!("linear gradient {what}"))),
        usvg::Paint::RadialGradient(_) => Err(unsupported(format!("radial gradient {what}"))),
        usvg::Paint::Pattern(_) => Err(unsupported(format!("pattern {what}"))),
    }
}

fn convert_path(
    path: &usvg::Path,
    graphic: &mut VectorGraphic,
    segments: &mut usize,
) -> Result<(), SvgError> {
    if !path.is_visible() {
        return Ok(());
    }
    let transform = path.abs_transform();
    let mut fill = None;
    if let Some(paint) = path.fill() {
        let color = solid(paint.paint(), paint.opacity().get(), "fill")?;
        fill = Some((color, paint.rule() == usvg::FillRule::EvenOdd));
    }
    let mut outline = None;
    if let Some(stroke) = path.stroke() {
        let color = solid(stroke.paint(), stroke.opacity().get(), "stroke")?;
        let mut style = stroke.to_tiny_skia();
        let dashed = match style.dash.take() {
            Some(dash) => path.data().dash(&dash, 1.0),
            None => Some(path.data().clone()),
        };
        // Flattening tolerance: 1/100 of a user unit after the transform.
        let scale = transform.get_scale();
        let res_scale = (scale.0.abs().max(scale.1.abs()) * 100.0).max(1.0);
        if let Some(stroked) = dashed.and_then(|dashed| dashed.stroke(&style, res_scale)) {
            outline = Some((color, stroked));
        }
    }
    let fill_first = path.paint_order() == usvg::PaintOrder::FillAndStroke;
    let fill = |graphic: &mut VectorGraphic, segments: &mut usize| match fill {
        Some((color, even_odd)) => push(path.data(), transform, color, even_odd, graphic, segments),
        None => Ok(()),
    };
    let stroke = |graphic: &mut VectorGraphic, segments: &mut usize| match &outline {
        Some((color, stroked)) => push(stroked, transform, *color, false, graphic, segments),
        None => Ok(()),
    };
    if fill_first {
        fill(graphic, segments)?;
        stroke(graphic, segments)?;
    } else {
        stroke(graphic, segments)?;
        fill(graphic, segments)?;
    }
    Ok(())
}

fn push(
    data: &tiny_skia_path::Path,
    transform: usvg::Transform,
    color: [u8; 3],
    even_odd: bool,
    graphic: &mut VectorGraphic,
    count: &mut usize,
) -> Result<(), SvgError> {
    let map = |point: tiny_skia_path::Point| {
        let x = f64::from(point.x);
        let y = f64::from(point.y);
        let t = transform;
        (
            f64::from(t.sx) * x + f64::from(t.kx) * y + f64::from(t.tx),
            f64::from(t.ky) * x + f64::from(t.sy) * y + f64::from(t.ty),
        )
    };
    let mut segments = Vec::new();
    let mut last = (0.0, 0.0);
    for segment in data.segments() {
        match segment {
            SkiaSegment::MoveTo(p) => {
                let (x, y) = map(p);
                segments.push(VectorSegment::MoveTo(x, y));
                last = (x, y);
            }
            SkiaSegment::LineTo(p) => {
                let (x, y) = map(p);
                segments.push(VectorSegment::LineTo(x, y));
                last = (x, y);
            }
            SkiaSegment::QuadTo(c, p) => {
                // Exact degree elevation of the quadratic curve.
                let (cx, cy) = map(c);
                let (x, y) = map(p);
                let c1 = (
                    last.0 + 2.0 / 3.0 * (cx - last.0),
                    last.1 + 2.0 / 3.0 * (cy - last.1),
                );
                let c2 = (x + 2.0 / 3.0 * (cx - x), y + 2.0 / 3.0 * (cy - y));
                segments.push(VectorSegment::CubicTo(c1.0, c1.1, c2.0, c2.1, x, y));
                last = (x, y);
            }
            SkiaSegment::CubicTo(c1, c2, p) => {
                let (x1, y1) = map(c1);
                let (x2, y2) = map(c2);
                let (x, y) = map(p);
                segments.push(VectorSegment::CubicTo(x1, y1, x2, y2, x, y));
                last = (x, y);
            }
            SkiaSegment::Close => segments.push(VectorSegment::Close),
        }
    }
    *count += segments.len();
    if *count > MAX_SEGMENTS {
        return Err(SvgError::TooLarge {
            what: format!("more than {MAX_SEGMENTS} path segments"),
        });
    }
    if !segments.is_empty() {
        graphic.paths.push(VectorPath {
            segments,
            color,
            even_odd,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> String {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="5mm" viewBox="0 0 20 10">{body}</svg>"#
        )
    }

    #[test]
    fn converts_shapes_with_transforms_into_fills() {
        let graphic = VectorGraphic::from_svg(
            svg(r##"<g transform="translate(2 1)"><rect x="1" y="1" width="4" height="2" fill="#ff0000"/></g><circle cx="10" cy="5" r="2" fill="#00ff00" fill-rule="evenodd"/>"##)
                .as_bytes(),
        )
        .unwrap();
        // The size is in CSS pixels (96 per inch); coordinates are mapped
        // from the view box into it, so only the proportions matter.
        assert!((graphic.width - 37.795).abs() < 1e-3);
        assert!((graphic.height - 18.898).abs() < 1e-3);
        assert_eq!(graphic.paths.len(), 2);
        assert_eq!(graphic.paths[0].color, [255, 0, 0]);
        let VectorSegment::MoveTo(x, y) = graphic.paths[0].segments[0] else {
            panic!("a path starts with a move");
        };
        let scale = graphic.width / 20.0;
        assert!((x - 3.0 * scale).abs() < 1e-3 && (y - 2.0 * scale).abs() < 1e-3);
        assert!(graphic.paths[1].even_odd);
    }

    #[test]
    fn strokes_become_filled_outlines() {
        let graphic = VectorGraphic::from_svg(
            svg(r##"<path d="M1 1 L9 1" stroke="#0000ff" stroke-width="2" stroke-linecap="round" fill="none"/>"##)
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(graphic.paths.len(), 1);
        assert_eq!(graphic.paths[0].color, [0, 0, 255]);
        assert!(!graphic.paths[0].even_odd);
        assert!(graphic.paths[0].segments.len() > 4);
    }

    #[test]
    fn rejects_features_outside_the_subset() {
        for (body, feature) in [
            ("<text>Logo</text>", "element `text`"),
            (
                r#"<image href="logo.png" width="1" height="1"/>"#,
                "element `image`",
            ),
            (
                r#"<filter id="f"/><rect width="1" height="1" filter="url(#f)"/>"#,
                "element `filter`",
            ),
            (
                r#"<rect width="1" height="1" filter="url(#f)"/>"#,
                "attribute `filter` on `rect`",
            ),
            (
                r#"<rect width="1" height="1" fill-opacity="0.5"/>"#,
                "fill-opacity 0.5",
            ),
            (
                r#"<linearGradient id="g"/><rect width="1" height="1" fill="url(#g)"/>"#,
                "element `linearGradient`",
            ),
            (
                r#"<use href="other.svg#a"/>"#,
                "reference to another file in `use`",
            ),
            (r#"<foreignObject/>"#, "element `foreignObject`"),
            (r#"<script>alert(1)</script>"#, "element `script`"),
        ] {
            assert_eq!(
                VectorGraphic::from_svg(svg(body).as_bytes()),
                Err(SvgError::Unsupported {
                    feature: feature.into()
                }),
                "{body}"
            );
        }
        assert!(matches!(
            VectorGraphic::from_svg(b"<html/>"),
            Err(SvgError::Parse { .. })
        ));
        assert!(matches!(
            VectorGraphic::from_svg(
                br#"<!DOCTYPE svg [<!ENTITY a "b">]><svg xmlns="http://www.w3.org/2000/svg"/>"#
            ),
            Err(SvgError::Parse { .. })
        ));
    }

    #[test]
    fn ignores_editor_metadata_in_other_namespaces() {
        let graphic = VectorGraphic::from_svg(
            br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" viewBox="0 0 4 4"><sodipodi:namedview/><rect width="4" height="4" fill="#000"/></svg>"##,
        )
        .unwrap();
        assert_eq!(graphic.paths.len(), 1);
    }
}

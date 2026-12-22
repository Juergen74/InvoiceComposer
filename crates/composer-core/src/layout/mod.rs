//! The layout engine (`docs/ARCHITECTURE.md` §2.3): document + theme →
//! display list.
//!
//! [`layout`] is a pure function. It resolves every theme element against
//! the print document, shapes and wraps text exactly
//! once through [`crate::text`], places everything on the micrometre grid
//! and emits one [`LaidOutDocument`] that the PDF writer and the preview
//! both draw. Each item carries a [`SourceTag`]: the element id, the data
//! path it shows, and the element's laid-out rectangle.
//!
//! What the layout never does: calculate, round, combine, split, omit or
//! reorder anything in the data (amounts and VAT rows are printed exactly as
//! supplied); choose or format words; fall back to another font; draw outside the page. Overflow is
//! an error that names the element and both heights.
//!
//! M6 paginates (module `pages`): the positions table continues over following
//! pages, and the end of the document (totals, closing text, payment
//! information) follows its last row. Elements outside that flow are fixed
//! and still overflow with an error.

mod pages;
pub mod text;
mod values;

use std::fmt;

use crate::display::{
    DocumentMetadata, Fill, FillRule, FontSet, Item, LaidOutDocument, Length, PathSegment, Point,
    Primitive, Rect, Rgb, Size, SourceTag, Stroke,
};
use crate::model::v1::{Images, Label, PrintDocument, PrintImage};
use crate::text::{Alignment, FontPair, FontSize, Span, TextBlock, TextError, TextWarning, wrap};
use crate::theme::template::Template;
use crate::theme::{
    Align, Asset, Color, Columns, Element, ElementKind, Entry, Fit, Frame, Picture, PictureError,
    RichSource, TextContent, TextStyle, Theme, Totals, TotalsRow,
};
use text::{TextPlacement, text_items};
use values::{Expanded, Row, Runs, Values};

/// A laid-out document with the warnings that did not stop it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Layout {
    /// The display list.
    pub document: LaidOutDocument,
    /// Warnings, in painting order.
    pub warnings: Vec<LayoutWarning>,
}

/// Something the user should know about that did not stop the layout.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutWarning {
    /// Text of an element was set with a warning (a word broken between
    /// characters).
    Text {
        /// The element.
        element: String,
        /// The warning.
        warning: TextWarning,
    },
    /// The text of an element was set smaller than its style so that it
    /// fits (the theme allows this with `min_size`).
    Shrunk {
        /// The element.
        element: String,
        /// The size used.
        size: FontSize,
    },
    /// The parts of an element did not fit; its `fallback_parts` were laid
    /// out instead.
    Fallback {
        /// The element.
        element: String,
    },
    /// A PNG image of the document carries colour information that is
    /// ignored: it is printed as sRGB (tracked limitation L2).
    ColorProfileIgnored {
        /// The image, e.g. `images.logo`.
        image: &'static str,
        /// The chunks that are ignored: `iCCP`, `gAMA`, `cHRM`.
        chunks: Vec<&'static str>,
    },
}

impl fmt::Display for LayoutWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text { element, warning } => match warning {
                TextWarning::LongWordBroken { word } => write!(
                    f,
                    "element `{element}`: the word \"{word}\" is wider than the line and was broken"
                ),
            },
            Self::Shrunk { element, size } => write!(
                f,
                "element `{element}`: text set at {} pt to fit",
                size.to_points()
            ),
            Self::Fallback { element } => write!(
                f,
                "element `{element}`: too long, its shorter fallback text is shown"
            ),
            Self::ColorProfileIgnored { image, chunks } => write!(
                f,
                "{image}: colour information ({}) is ignored, the image is printed as sRGB",
                chunks.join(", ")
            ),
        }
    }
}

/// Why a document could not be laid out.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutError {
    /// The content of an element needs more room than it has.
    Overflow {
        /// The element.
        element: String,
        /// What the content needs.
        required: Length,
        /// What the element (or the page) offers.
        available: Length,
    },
    /// Text could not be set (missing glyph, right-to-left text).
    Text {
        /// The element.
        element: String,
        /// Why.
        error: TextError,
    },
    /// The theme prints labels the document does not supply.
    MissingLabels {
        /// The labels.
        labels: Vec<Label>,
    },
    /// An image of the document cannot be used.
    Image {
        /// The image, e.g. `images.logo`.
        image: &'static str,
        /// Why.
        error: PictureError,
    },
    /// The document has data the theme has no place for, which must not be
    /// left out silently (e.g. an adjustment without an `adjustment` row).
    NotShown {
        /// The element.
        element: String,
        /// What is not shown.
        what: String,
    },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mm = |length: &Length| length.to_mm();
        match self {
            Self::Overflow {
                element,
                required,
                available,
            } => write!(
                f,
                "element `{element}` overflows: needs {:.3} mm, has {:.3} mm",
                mm(required),
                mm(available)
            ),
            Self::Text { element, error } => write!(f, "element `{element}`: {error}"),
            Self::MissingLabels { labels } => write!(
                f,
                "the theme prints labels the document does not supply: {}",
                labels
                    .iter()
                    .map(|label| label.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Image { image, error } => write!(f, "{image}: {error}"),
            Self::NotShown { element, what } => write!(
                f,
                "element `{element}`: the document has {what}, which the theme does not show"
            ),
        }
    }
}

impl std::error::Error for LayoutError {}

/// Lays out a document with a theme, on as many pages as it needs
/// (`docs/M6_PAGINATION.md`).
pub fn layout(document: &PrintDocument, theme: &Theme) -> Result<Layout, LayoutError> {
    let missing: Vec<Label> = theme
        .labels()
        .filter(|label| !document.labels.contains_key(label))
        .collect();
    if !missing.is_empty() {
        return Err(LayoutError::MissingLabels { labels: missing });
    }
    let mut warnings = Vec::new();
    let pictures = Pictures::decode(&document.images, &mut warnings)?;
    let mut engine = Engine {
        theme,
        values: Values {
            document,
            document_number: theme.document_number.as_ref(),
            page: None,
        },
        pictures: &pictures,
        fonts: FontSet::default(),
        images: crate::display::ImageSet::default(),
        items: Vec::new(),
        warnings,
        grow: false,
    };
    let pages = engine.paginate()?;
    let mut laid_out = LaidOutDocument::new(pages);
    let (fonts, images) =
        pages::canonical_resources(&mut laid_out.pages, &engine.fonts, &engine.images);
    laid_out.fonts = fonts;
    laid_out.images = images;
    laid_out.metadata = DocumentMetadata {
        title: Some(
            format!("{} {}", document.title, document.info.number)
                .trim()
                .to_owned(),
        ),
        author: Some(document.issuer.name.clone()).filter(|name| !name.trim().is_empty()),
        language: Some(document.language.clone()),
        ..DocumentMetadata::default()
    };
    Ok(Layout {
        document: laid_out,
        warnings: engine.warnings,
    })
}

/// Checks that an image can be printed, without laying anything out: for the
/// moment the user picks the file. Returns the names of the PNG chunks with
/// colour information that will be ignored (the image is printed as sRGB).
pub fn check_image(image: &PrintImage) -> Result<Vec<&'static str>, PictureError> {
    Asset::decode(image).map(|(_, chunks)| chunks)
}

/// The document's images, decoded.
#[derive(Debug, Default)]
struct Pictures {
    logo: Option<Asset>,
    side_image: Option<Asset>,
}

impl Pictures {
    fn decode(images: &Images, warnings: &mut Vec<LayoutWarning>) -> Result<Self, LayoutError> {
        let mut decode = |image: &Option<PrintImage>, name: &'static str| {
            let Some(image) = image else { return Ok(None) };
            let (asset, chunks) =
                Asset::decode(image).map_err(|error| LayoutError::Image { image: name, error })?;
            if !chunks.is_empty() {
                warnings.push(LayoutWarning::ColorProfileIgnored {
                    image: name,
                    chunks,
                });
            }
            Ok(Some(asset))
        };
        Ok(Self {
            logo: decode(&images.logo, "images.logo")?,
            side_image: decode(&images.side_image, "images.side_image")?,
        })
    }
}

struct Engine<'a> {
    theme: &'a Theme,
    values: Values<'a>,
    pictures: &'a Pictures,
    fonts: FontSet,
    images: crate::display::ImageSet,
    items: Vec<Item>,
    warnings: Vec<LayoutWarning>,
    /// Laying out the end of the document (`pages: "last"`): content may
    /// grow beyond the frame's height; the pagination checks the room.
    grow: bool,
}

/// Set text, ready to be placed.
struct SetText<'s> {
    block: TextBlock,
    style: &'s TextStyle,
}

fn um(value: i32) -> Length {
    Length::from_um(value)
}

fn rgb(color: Color) -> Rgb {
    Rgb::new(color.r, color.g, color.b)
}

fn alignment(align: Align) -> Alignment {
    match align {
        Align::Left => Alignment::Left,
        Align::Center => Alignment::Center,
        Align::Right => Alignment::Right,
    }
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(Point::new(um(x), um(y)), Size::new(um(w), um(h)))
}

/// Millimetres (float, from vector graphics) to the grid.
fn to_um(value: f64) -> i32 {
    let rounded = (value * 1000.0).round();
    if rounded.is_nan() {
        0
    } else {
        rounded.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    }
}

/// Lines of a block (an empty block has none).
fn line_count(block: &TextBlock) -> i32 {
    i32::try_from(block.lines.len()).unwrap_or(i32::MAX)
}

/// Widest line of a block.
/// The height text needs inside a frame: the line pitch between lines,
/// plus one em (the font size) for the last line. A single line of 12 pt
/// text fits a 4.3 mm frame even when its line height is 5.08 mm.
fn fit_height(lines: i32, style: &TextStyle) -> i32 {
    if lines == 0 {
        return 0;
    }
    // 1 em in µm: millipoints × 25.4/72 µm, rounded.
    let em = (i64::from(style.size.millipoints()) * 25_400 * 2 + 72_000) / (72_000 * 2);
    (lines - 1)
        .saturating_mul(style.line_height.um())
        .saturating_add(em as i32)
}

fn block_width(block: &TextBlock) -> i32 {
    block
        .lines
        .iter()
        .map(|line| line.width.um())
        .max()
        .unwrap_or(0)
}

/// Distance from the top of a box to the first baseline of `style`, in µm,
/// if the style fixes it.
fn baseline_offset(style: &TextStyle) -> Option<Length> {
    style.baseline_milli_em.map(|milli_em| {
        // nm = milli_em/1000 em × millipoints/1000 pt × 25.4e6/72 nm/pt.
        let nm = i64::from(milli_em) * i64::from(style.size.millipoints()) * 254 / 720;
        um(((nm + 500) / 1000) as i32)
    })
}

impl<'a> Engine<'a> {
    fn style(&self, index: usize) -> &'a TextStyle {
        // Indices come from the theme's own resolution.
        &self.theme.styles[index.min(self.theme.styles.len().saturating_sub(1))]
    }

    fn pair(&self, style: &TextStyle) -> FontPair<'a> {
        let role = &self.theme.fonts[style.font.min(self.theme.fonts.len().saturating_sub(1))];
        FontPair::new(&role.regular, &role.bold)
    }

    /// Shapes and wraps runs in a style.
    fn set<'s>(
        &mut self,
        runs: &Runs,
        style: &'s TextStyle,
        width: i32,
        align: Align,
        element: &str,
    ) -> Result<SetText<'s>, LayoutError> {
        let spans: Vec<Span<'_>> = runs
            .iter()
            .map(|(text, bold)| Span {
                text,
                bold: *bold || style.bold,
            })
            .collect();
        let block = wrap(
            &spans,
            self.pair(style),
            style.size,
            um(width.max(0)),
            alignment(align),
        )
        .map_err(|error| LayoutError::Text {
            element: element.to_owned(),
            error,
        })?;
        for warning in &block.warnings {
            self.warnings.push(LayoutWarning::Text {
                element: element.to_owned(),
                warning: warning.clone(),
            });
        }
        Ok(SetText { block, style })
    }

    /// Natural width of runs set in one line per paragraph.
    fn natural_width(
        &mut self,
        runs: &Runs,
        style: &TextStyle,
        element: &str,
    ) -> Result<i32, LayoutError> {
        let set = self.set(runs, style, i32::MAX / 1000, Align::Left, element)?;
        let width = block_width(&set.block);
        // Line widths are rounded to the nearest µm; one more makes sure the
        // same text fits on one line again when it is set in this width.
        Ok(if width > 0 { width + 1 } else { 0 })
    }

    /// Emits set text with its top-left corner at (`x`, `y`).
    fn place(&mut self, set: &SetText<'_>, x: i32, y: i32, source: &SourceTag) {
        let style = set.style;
        let mut placement = TextPlacement::new(
            Point::new(um(x), um(y)),
            style.size,
            style.line_height,
            rgb(style.color),
        );
        if let Some(offset) = baseline_offset(style) {
            placement = placement.with_first_baseline(offset);
        }
        let pair = self.pair(style);
        let items = text_items(&set.block, pair, placement, &mut self.fonts, source);
        self.items.extend(items);
    }

    fn tag(&self, element: &Element, frame: Frame, data_path: Option<String>) -> SourceTag {
        let mut tag = SourceTag::new(
            element.id.clone(),
            rect(frame.x.um(), frame.y.um(), frame.w.um(), frame.h.um()),
        );
        tag.data_path = data_path;
        tag
    }

    fn overflow(element: &Element, required: i32, available: i32) -> LayoutError {
        LayoutError::Overflow {
            element: element.id.clone(),
            required: um(required),
            available: um(available),
        }
    }

    /// Lays out one element in `frame` (its frame, moved by its anchor);
    /// returns its bottom edge: the frame's. While [`Self::grow`] is set
    /// (the end of the document), text may need more height than the frame
    /// has, and the bottom of an element with text is that of its content,
    /// as for the totals in M5: what follows it follows the text.
    fn element(&mut self, element: &Element, frame: Frame) -> Result<i32, LayoutError> {
        let bottom = frame.y.um().saturating_add(frame.h.um());
        let grow = self.grow;
        let grown = |used: i32| {
            if grow {
                frame.y.um().saturating_add(used)
            } else {
                bottom
            }
        };
        match &element.kind {
            ElementKind::Text {
                style,
                align,
                content,
                min_size,
            } => {
                let (runs, path) = self.text_content(content);
                let warnings = self.warnings.len();
                let fitted =
                    self.fitting_text_box(element, frame, &runs, *style, *align, *min_size, path);
                let used = match (fitted, content) {
                    (
                        Err(LayoutError::Overflow { .. }),
                        TextContent::Parts {
                            separator,
                            fallback: Some(fallback),
                            ..
                        },
                    ) if !self.grow => {
                        // Warnings of the parts that are not used are dropped.
                        self.warnings.truncate(warnings);
                        self.warnings.push(LayoutWarning::Fallback {
                            element: element.id.clone(),
                        });
                        let (runs, path) = self.part_runs(fallback, separator);
                        self.fitting_text_box(
                            element, frame, &runs, *style, *align, *min_size, path,
                        )?
                    }
                    (fitted, _) => fitted?,
                };
                Ok(grown(used))
            }
            ElementKind::Address {
                style,
                align,
                role,
                blank_line_before_locality,
            } => {
                let Some(party) = self.values.party(*role) else {
                    return Ok(grown(0));
                };
                let block = values::address_block(party, *blank_line_before_locality);
                let runs = vec![(block, false)];
                let path = Some(format!("{}.address", role.name()));
                let used = self.text_box(element, frame, &runs, *style, *align, path)?;
                Ok(grown(used))
            }
            ElementKind::Fields {
                style,
                label_style,
                gap,
                rows,
            } => {
                let used = self.fields(element, frame, *style, *label_style, *gap, rows)?;
                Ok(grown(used))
            }
            ElementKind::RichText {
                style,
                align,
                source,
            } => {
                let texts = &self.values.document.texts;
                let (text, name) = match source {
                    RichSource::Introduction => (&texts.introduction, "introduction"),
                    RichSource::Closing => (&texts.closing, "closing"),
                    RichSource::Additional => (&texts.additional, "additional"),
                };
                let mut used = 0;
                if let Some(text) = text {
                    let runs = values::runs(&text.runs);
                    used = self.text_box(
                        element,
                        frame,
                        &runs,
                        *style,
                        *align,
                        Some(format!("texts.{name}")),
                    )?;
                }
                Ok(grown(used))
            }
            ElementKind::Image {
                picture,
                fit,
                align,
            } => {
                let (asset, path) = match picture {
                    Picture::Asset(index) => (self.theme.assets.get(*index), None),
                    Picture::Logo => (self.pictures.logo.as_ref(), Some("images.logo")),
                    Picture::SideImage => {
                        (self.pictures.side_image.as_ref(), Some("images.side_image"))
                    }
                };
                if let Some(asset) = asset {
                    let source = self.tag(element, frame, path.map(str::to_owned));
                    self.image(asset, frame, *fit, *align, &source);
                }
                Ok(bottom)
            }
            ElementKind::Rect { fill, stroke } => {
                let source = self.tag(element, frame, None);
                self.items.push(Item::new(
                    source,
                    Primitive::Rect {
                        rect: rect(frame.x.um(), frame.y.um(), frame.w.um(), frame.h.um()),
                        fill: fill.map(rgb),
                        stroke: stroke.map(|(color, width)| Stroke::new(rgb(color), width)),
                    },
                ));
                Ok(bottom)
            }
            ElementKind::Line { color, width } => {
                let source = self.tag(element, frame, None);
                self.items.push(Item::new(
                    source,
                    Primitive::Line {
                        from: Point::new(frame.x, frame.y),
                        to: Point::new(
                            um(frame.x.um() + frame.w.um()),
                            um(frame.y.um() + frame.h.um()),
                        ),
                        stroke: Stroke::new(rgb(*color), *width),
                    },
                ));
                Ok(bottom)
            }
            ElementKind::Columns(columns) => {
                let used = self.columns(element, frame, columns)?;
                Ok(grown(used))
            }
            // Laid out by the pagination, row by row (`pages.rs`).
            ElementKind::PositionsTable(_) => Ok(bottom),
            ElementKind::Totals(totals) => self.totals(element, frame, totals),
        }
    }

    /// Expands a multi-line template line by line; a line whose fields are
    /// all empty is left out.
    fn expand_lines(&self, template: &Template) -> Expanded {
        let (runs, data_path) = self.text_content(&TextContent::Lines(template.lines()));
        Expanded {
            all_empty: runs.iter().all(|(text, _)| text.trim().is_empty()),
            has_field: true,
            runs,
            data_path,
        }
    }

    /// A text box that shrinks down to `min_size`, if the theme allows it.
    #[allow(clippy::too_many_arguments)]
    fn fitting_text_box(
        &mut self,
        element: &Element,
        frame: Frame,
        runs: &Runs,
        style: usize,
        align: Align,
        min_size: Option<FontSize>,
        path: Option<String>,
    ) -> Result<i32, LayoutError> {
        match min_size {
            None => self.text_box(element, frame, runs, style, align, path),
            Some(min_size) => {
                self.shrinking_text_box(element, frame, runs, style, align, min_size, path)
            }
        }
    }

    /// The runs of a text element, with the data path of its first field.
    fn text_content(&self, content: &TextContent) -> (Runs, Option<String>) {
        match content {
            TextContent::Lines(lines) => self.joined_runs(lines, "\n", false),
            TextContent::Parts {
                parts, separator, ..
            } => self.part_runs(parts, separator),
        }
    }

    /// The runs of parts joined with their separator.
    fn part_runs(&self, parts: &[Template], separator: &str) -> (Runs, Option<String>) {
        self.joined_runs(parts, separator, true)
    }

    fn joined_runs(
        &self,
        templates: &[Template],
        separator: &str,
        is_part: bool,
    ) -> (Runs, Option<String>) {
        let mut runs: Runs = Vec::new();
        let mut path = None;
        let mut first = true;
        for template in templates {
            let expanded = self.values.expand(template, Row::None);
            // A literal empty line of a multi-line text is kept.
            let keep = if is_part {
                !expanded.is_hidden()
            } else {
                !(expanded.has_field && expanded.all_empty)
            };
            if !keep {
                continue;
            }
            if !first {
                runs.push((separator.to_owned(), false));
            }
            first = false;
            if path.is_none() {
                path.clone_from(&expanded.data_path);
            }
            runs.extend(expanded.runs);
        }
        (runs, path)
    }

    /// Wraps runs into the frame and places them; overflow is an error.
    fn text_box(
        &mut self,
        element: &Element,
        frame: Frame,
        runs: &Runs,
        style: usize,
        align: Align,
        data_path: Option<String>,
    ) -> Result<i32, LayoutError> {
        if runs.iter().all(|(text, _)| text.is_empty()) {
            return Ok(0);
        }
        let style = self.style(style);
        let set = self.set(runs, style, frame.w.um(), align, &element.id)?;
        let required = fit_height(line_count(&set.block), style);
        if required > frame.h.um() && !self.grow {
            return Err(Self::overflow(element, required, frame.h.um()));
        }
        let frame = Frame {
            h: um(required.max(frame.h.um())),
            ..frame
        };
        let source = self.tag(element, frame, data_path);
        self.place(&set, frame.x.um(), frame.y.um(), &source);
        Ok(required)
    }

    /// Like [`Self::text_box`], but tries smaller sizes, in steps of
    /// 0.25 pt down to `min_size`, before reporting an overflow. The line
    /// height and baseline scale with the size. Deterministic: the first
    /// size that fits is used, and a warning names it.
    #[allow(clippy::too_many_arguments)]
    fn shrinking_text_box(
        &mut self,
        element: &Element,
        frame: Frame,
        runs: &Runs,
        style: usize,
        align: Align,
        min_size: FontSize,
        data_path: Option<String>,
    ) -> Result<i32, LayoutError> {
        if runs.iter().all(|(text, _)| text.is_empty()) {
            return Ok(0);
        }
        let base = self.style(style);
        let full = base.size.millipoints();
        let mut size = full;
        loop {
            let mut scaled = base.clone();
            scaled.size = FontSize::from_millipoints(size);
            let line_height = i64::from(base.line_height.um()) * i64::from(size) / i64::from(full);
            scaled.line_height = um(line_height as i32);
            let warnings = self.warnings.len();
            let set = self.set(runs, &scaled, frame.w.um(), align, &element.id)?;
            let required = fit_height(line_count(&set.block), &scaled);
            if required <= frame.h.um() || self.grow {
                if size < full {
                    self.warnings.push(LayoutWarning::Shrunk {
                        element: element.id.clone(),
                        size: scaled.size,
                    });
                }
                let source = self.tag(element, frame, data_path);
                let set = SetText {
                    block: set.block,
                    style: &scaled,
                };
                self.place(&set, frame.x.um(), frame.y.um(), &source);
                return Ok(required);
            }
            if size <= min_size.millipoints() {
                return Err(Self::overflow(element, required, frame.h.um()));
            }
            // Warnings of a size that is not used are dropped.
            self.warnings.truncate(warnings);
            size = size.saturating_sub(250).max(min_size.millipoints());
        }
    }

    fn fields(
        &mut self,
        element: &Element,
        frame: Frame,
        style: usize,
        label_style: usize,
        gap: Length,
        rows: &[(Template, Template)],
    ) -> Result<i32, LayoutError> {
        let value_style = self.style(style);
        let label_style = self.style(label_style);
        let mut shown = Vec::new();
        for (label, value) in rows {
            let value = self.values.expand(value, Row::None);
            if value.is_hidden() {
                continue;
            }
            let label = self.values.expand(label, Row::None);
            shown.push((label, value));
        }
        let mut label_width = 0;
        for (label, _) in &shown {
            label_width =
                label_width.max(self.natural_width(&label.runs, label_style, &element.id)?);
        }
        let offset = if label_width > 0 {
            label_width + gap.um()
        } else {
            0
        };
        let value_width = frame.w.um() - offset;
        if value_width <= 0 {
            return Err(Self::overflow(element, offset, frame.w.um()));
        }
        let mut y = frame.y.um();
        let mut used = 0;
        for (label, value) in shown {
            let label_set = self.set(
                &label.runs,
                label_style,
                label_width,
                Align::Left,
                &element.id,
            )?;
            let value_set = self.set(
                &value.runs,
                value_style,
                value_width,
                Align::Left,
                &element.id,
            )?;
            let lines = line_count(&value_set.block).max(line_count(&label_set.block));
            let height = lines * value_style.line_height.um();
            let needed = y + fit_height(lines, value_style) - frame.y.um();
            if needed > frame.h.um() && !self.grow {
                return Err(Self::overflow(element, needed, frame.h.um()));
            }
            used = needed;
            let source = self.tag(element, frame, value.data_path.clone());
            self.place(&label_set, frame.x.um(), y, &source);
            self.place(&value_set, frame.x.um() + offset, y, &source);
            y += height;
        }
        Ok(used)
    }

    fn image(&mut self, asset: &Asset, frame: Frame, fit: Fit, align: Align, source: &SourceTag) {
        let (fw, fh) = (frame.w.to_mm(), frame.h.to_mm());
        let (natural_w, natural_h) = match asset {
            Asset::Raster(image) => (f64::from(image.width()), f64::from(image.height())),
            Asset::Vector(graphic) => (graphic.width, graphic.height),
        };
        if natural_w <= 0.0 || natural_h <= 0.0 || fw <= 0.0 || fh <= 0.0 {
            return;
        }
        let (sx, sy, ox, oy) = match fit {
            Fit::Fill => (fw / natural_w, fh / natural_h, 0.0, 0.0),
            Fit::Contain => {
                let scale = (fw / natural_w).min(fh / natural_h);
                (
                    scale,
                    scale,
                    match align {
                        Align::Left => 0.0,
                        Align::Center => (fw - natural_w * scale) / 2.0,
                        Align::Right => fw - natural_w * scale,
                    },
                    (fh - natural_h * scale) / 2.0,
                )
            }
        };
        let left = frame.x.to_mm() + ox;
        let top = frame.y.to_mm() + oy;
        match asset {
            Asset::Raster(image) => {
                let id = self.images.insert(image);
                let x = to_um(left);
                let y = to_um(top);
                let w = to_um(left + natural_w * sx) - x;
                let h = to_um(top + natural_h * sy) - y;
                self.items.push(Item::new(
                    source.clone(),
                    Primitive::Image {
                        image: id,
                        rect: rect(x, y, w, h),
                    },
                ));
            }
            Asset::Vector(graphic) => {
                let point =
                    |x: f64, y: f64| Point::new(um(to_um(left + x * sx)), um(to_um(top + y * sy)));
                for part in &graphic.parts {
                    let path = match part {
                        crate::theme::VectorPart::Path(path) => path,
                        crate::theme::VectorPart::Image(embedded) => {
                            let id = self.images.insert(&embedded.image);
                            let x = to_um(left + embedded.x * sx);
                            let y = to_um(top + embedded.y * sy);
                            let w = to_um(left + (embedded.x + embedded.width) * sx) - x;
                            let h = to_um(top + (embedded.y + embedded.height) * sy) - y;
                            self.items.push(Item::new(
                                source.clone(),
                                Primitive::Image {
                                    image: id,
                                    rect: rect(x, y, w, h),
                                },
                            ));
                            continue;
                        }
                    };
                    let segments = path
                        .segments
                        .iter()
                        .map(|segment| match *segment {
                            crate::theme::VectorSegment::MoveTo(x, y) => {
                                PathSegment::MoveTo(point(x, y))
                            }
                            crate::theme::VectorSegment::LineTo(x, y) => {
                                PathSegment::LineTo(point(x, y))
                            }
                            crate::theme::VectorSegment::CubicTo(x1, y1, x2, y2, x, y) => {
                                PathSegment::CubicTo(point(x1, y1), point(x2, y2), point(x, y))
                            }
                            crate::theme::VectorSegment::Close => PathSegment::Close,
                        })
                        .collect();
                    let [r, g, b] = path.color;
                    self.items.push(Item::new(
                        source.clone(),
                        Primitive::Path {
                            segments,
                            fill: Some(Fill::new(
                                Rgb::new(r, g, b),
                                if path.even_odd {
                                    FillRule::EvenOdd
                                } else {
                                    FillRule::NonZero
                                },
                            )),
                            stroke: None,
                        },
                    ));
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn columns(
        &mut self,
        element: &Element,
        frame: Frame,
        columns: &Columns,
    ) -> Result<i32, LayoutError> {
        let column_style = self.style(columns.style);
        struct Prepared<'s> {
            /// (label, value, style) or (text, style, wrap); `None` = empty.
            entries: Vec<Option<PreparedEntry<'s>>>,
            label_width: i32,
            width: i32,
        }
        enum PreparedEntry<'s> {
            Labeled(Expanded, Expanded, &'s TextStyle),
            Text(Expanded, &'s TextStyle, bool),
        }
        let mut prepared = Vec::new();
        for column in &columns.columns {
            let mut entries = Vec::new();
            let mut label_width = 0;
            for entry in &column.entries {
                entries.push(match entry {
                    Entry::Labeled {
                        label,
                        value,
                        style,
                    } => {
                        let value = self.values.expand(value, Row::None);
                        if value.is_hidden() {
                            None
                        } else {
                            let style = self.style(*style);
                            let label = self.values.expand(label, Row::None);
                            label_width = label_width.max(self.natural_width(
                                &label.runs,
                                style,
                                &element.id,
                            )?);
                            Some(PreparedEntry::Labeled(label, value, style))
                        }
                    }
                    Entry::Text { text, style, wrap } => {
                        let text = self.expand_lines(text);
                        if text.is_hidden() {
                            None
                        } else {
                            Some(PreparedEntry::Text(text, self.style(*style), *wrap))
                        }
                    }
                });
            }
            let offset = if label_width > 0 {
                label_width + columns.label_gap.um()
            } else {
                0
            };
            let mut width = 0;
            for entry in entries.iter().flatten() {
                match entry {
                    PreparedEntry::Labeled(_, value, style) => {
                        width = width
                            .max(offset + self.natural_width(&value.runs, style, &element.id)?);
                    }
                    PreparedEntry::Text(text, style, false) => {
                        width = width.max(self.natural_width(&text.runs, style, &element.id)?);
                    }
                    PreparedEntry::Text(_, _, true) => {}
                }
            }
            if let Some(template) = &column.min_width_text {
                let sample = self.values.expand(template, Row::None);
                width = width.max(self.natural_width(&sample.runs, column_style, &element.id)?);
            }
            prepared.push(Prepared {
                entries,
                label_width,
                width,
            });
        }
        // Left edges: fixed, or natural widths with equal gaps across the
        // element (first column at its left edge, last ending at its right).
        let lefts: Vec<i32> = if columns.spread {
            let total: i64 = prepared.iter().map(|p| i64::from(p.width)).sum();
            if total > i64::from(frame.w.um()) {
                return Err(Self::overflow(
                    element,
                    i32::try_from(total).unwrap_or(i32::MAX),
                    frame.w.um(),
                ));
            }
            let gaps = i64::try_from(prepared.len().saturating_sub(1))
                .unwrap_or(1)
                .max(1);
            let free = i64::from(frame.w.um()) - total;
            let mut x = i64::from(frame.x.um());
            let mut lefts = Vec::new();
            for (index, column) in prepared.iter().enumerate() {
                // The gap before column i is (i × free / gaps) − ((i−1) × free / gaps):
                // integer, and the last column ends exactly at the right edge.
                let before = i64::try_from(index).unwrap_or(0) * free / gaps;
                lefts.push(i32::try_from(x + before).unwrap_or(i32::MAX));
                x += i64::from(column.width);
            }
            if prepared.len() == 1 {
                lefts[0] = frame.x.um();
            }
            lefts
        } else {
            columns
                .columns
                .iter()
                .zip(&prepared)
                .map(|(column, prepared)| {
                    if prepared.width > column.w.um() {
                        Err(Self::overflow(element, prepared.width, column.w.um()))
                    } else {
                        Ok(frame.x.um() + column.x.um())
                    }
                })
                .collect::<Result<_, _>>()?
        };
        let line_height = column_style.line_height.um();
        let mut max_used = 0;
        for ((column, prepared), left) in columns.columns.iter().zip(&prepared).zip(lefts) {
            let width = if columns.spread {
                prepared.width
            } else {
                column.w.um()
            };
            let offset = if prepared.label_width > 0 {
                prepared.label_width + columns.label_gap.um()
            } else {
                0
            };
            let top = frame.y.um() + column.y_offset.um();
            let mut slot = 0;
            for entry in &prepared.entries {
                let y = top + slot * line_height;
                let lines = match entry {
                    None => i32::from(columns.keep_space),
                    Some(PreparedEntry::Labeled(label, value, style)) => {
                        let label_set = self.set(
                            &label.runs,
                            style,
                            prepared.label_width,
                            Align::Left,
                            &element.id,
                        )?;
                        let value_set =
                            self.set(&value.runs, style, width - offset, Align::Left, &element.id)?;
                        let source = self.tag(element, frame, value.data_path.clone());
                        self.place(&label_set, left, y, &source);
                        self.place(&value_set, left + offset, y, &source);
                        line_count(&value_set.block).max(1)
                    }
                    Some(PreparedEntry::Text(text, style, _)) => {
                        let set = self.set(&text.runs, style, width, Align::Left, &element.id)?;
                        let source = self.tag(element, frame, text.data_path.clone());
                        self.place(&set, left, y, &source);
                        line_count(&set.block).max(1)
                    }
                };
                slot += lines;
            }
            let used = column.y_offset.um() + slot * line_height;
            if used > frame.h.um() && !self.grow {
                return Err(Self::overflow(element, used, frame.h.um()));
            }
            max_used = max_used.max(used);
        }
        Ok(max_used)
    }

    #[allow(clippy::too_many_lines)]
    fn totals(
        &mut self,
        element: &Element,
        frame: Frame,
        totals: &Totals,
    ) -> Result<i32, LayoutError> {
        let document = self.values.document;
        // Nothing the document supplies is left out silently.
        for line in &document.totals {
            let what = if !totals.rows.contains(&TotalsRow::Lines(line.role)) {
                format!("a `{}` row in its totals", line.role.name())
            } else if line.note.is_some() && totals.note.is_none() {
                format!("a note under the `{}` row of its totals", line.role.name())
            } else {
                continue;
            };
            return Err(LayoutError::NotShown {
                element: element.id.clone(),
                what,
            });
        }
        // The rows to print; `None` = rule. Several rows of a role (VAT)
        // keep the supplied order.
        struct Line<'s> {
            label: Runs,
            amount: Runs,
            style: &'s TextStyle,
            path: String,
            note: Option<Runs>,
        }
        let plain = |text: &str| -> Runs { vec![(text.to_owned(), false)] };
        let mut lines: Vec<Option<Line<'_>>> = Vec::new();
        for row in &totals.rows {
            let TotalsRow::Lines(role) = row else {
                lines.push(None);
                continue;
            };
            let style = self.style(totals.row_styles.get(row).copied().unwrap_or(totals.style));
            for (index, line) in document.totals.iter().enumerate() {
                if line.role == *role {
                    lines.push(Some(Line {
                        label: plain(&line.label),
                        amount: plain(&line.amount),
                        style,
                        path: format!("totals[{index}]"),
                        note: line.note.as_deref().map(plain),
                    }));
                }
            }
        }
        let [pad_top, pad_right, pad_bottom, pad_left] = totals.padding.map(|p| p.um());
        let inner_left = frame.x.um() + pad_left;
        let inner_width = frame.w.um() - pad_left - pad_right;
        // Labels share one right tab stop: the right edge of the widest label.
        let mut label_width = 0;
        for line in lines.iter().flatten() {
            label_width =
                label_width.max(self.natural_width(&line.label, line.style, &element.id)?);
        }
        // Rows: y of each text row (and of its note); the separator's y.
        // A row follows the previous one at `row_spacing`; a note under a
        // row pushes the following rows down by its height.
        let mut y = frame.y.um() + pad_top;
        // Bottom of the last row or note, if any since the last separator.
        let mut last_bottom: Option<i32> = None;
        // Row y, the row, and its note (y and set text), if any.
        type Placed<'l, 's> = (i32, &'l Line<'s>, Option<(i32, SetText<'s>)>);
        let mut placed: Vec<Placed<'_, '_>> = Vec::new();
        let mut rule: Option<i32> = None;
        let mut bottom = y;
        let row_gap = totals.row_spacing.um() - totals.row_height.um();
        for line in &lines {
            match line {
                Some(line) => {
                    let row_y = match last_bottom {
                        None => y,
                        Some(previous) => previous + row_gap,
                    };
                    let mut row_bottom = row_y + totals.row_height.um();
                    let note = match (&line.note, &totals.note) {
                        (Some(text), Some(note)) => {
                            let style = self.style(note.style);
                            let set =
                                self.set(text, style, inner_width, Align::Left, &element.id)?;
                            let note_y = row_bottom + note.gap_before.um();
                            row_bottom = note_y + line_count(&set.block) * style.line_height.um();
                            Some((note_y, set))
                        }
                        _ => None,
                    };
                    placed.push((row_y, line, note));
                    last_bottom = Some(row_bottom);
                    bottom = row_bottom;
                }
                None => {
                    if let Some(separator) = &totals.separator {
                        let top = last_bottom.unwrap_or(y) + separator.gap_before.um();
                        rule = Some(top);
                        y = top + separator.width.um() + separator.gap_after.um();
                        last_bottom = None;
                        bottom = y;
                    }
                }
            }
        }
        let content_bottom = bottom + pad_bottom;
        let height = content_bottom - frame.y.um();
        if height > frame.h.um() && !self.grow {
            return Err(Self::overflow(element, height, frame.h.um()));
        }
        let block = Frame {
            h: um(height),
            ..frame
        };
        if let Some(color) = totals.background {
            let source = self.tag(element, block, None);
            self.items.push(Item::new(
                source,
                Primitive::Rect {
                    rect: rect(frame.x.um(), frame.y.um(), frame.w.um(), height),
                    fill: Some(rgb(color)),
                    stroke: None,
                },
            ));
        }
        if let (Some(top), Some(separator)) = (rule, &totals.separator) {
            let source = self.tag(element, block, None);
            // Stroked along `top`, as InvoiceTool draws its separator.
            let center = top;
            self.items.push(Item::new(
                source,
                Primitive::Line {
                    from: Point::new(um(inner_left), um(center)),
                    to: Point::new(um(inner_left + inner_width), um(center)),
                    stroke: Stroke::new(rgb(separator.color), separator.width),
                },
            ));
        }
        for (row_y, line, note) in placed {
            let label_set = self.set(
                &line.label,
                line.style,
                label_width,
                Align::Right,
                &element.id,
            )?;
            let amount_set = self.set(
                &line.amount,
                line.style,
                inner_width,
                Align::Right,
                &element.id,
            )?;
            let amount_width = block_width(&amount_set.block);
            if label_width + amount_width > inner_width {
                return Err(Self::overflow(
                    element,
                    label_width + amount_width,
                    inner_width,
                ));
            }
            let source = self.tag(element, block, Some(line.path.clone()));
            self.place(&label_set, inner_left, row_y, &source);
            self.place(&amount_set, inner_left, row_y, &source);
            if let Some((note_y, set)) = note {
                self.place(&set, inner_left, note_y, &source);
            }
        }
        Ok(content_bottom)
    }
}

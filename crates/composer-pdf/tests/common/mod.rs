//! Fixtures for the M3 spike and exporter tests: display lists built by
//! hand from the committed OFL test fonts (`composer-core/tests/fonts`) and
//! PNGs (`tests/assets`), one per spike item plus a combined invoice-like
//! page with the Factur-X attachment.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

pub mod pdf;

use std::path::{Path, PathBuf};

use composer_core::display::{
    Fill, FillRule, FontSet, Item, LaidOutDocument, Length, Page, PathSegment, Point, Primitive,
    RasterImage, Rect, Rgb, Size, SourceTag, Stroke,
};
use composer_core::layout::text::{TextPlacement, text_items};
use composer_core::model::{Date, LanguageTag};
use composer_core::text::{Alignment, FontFace, FontPair, FontSize, Span, wrap};
use composer_pdf::{
    AssociatedFile, FacturXDocumentType, PdfOptions, Timestamp, XmpExtension, write_pdf,
};

pub fn mm(value: i32) -> Length {
    Length::from_um(value * 1000)
}

pub fn point(x: i32, y: i32) -> Point {
    Point::new(mm(x), mm(y))
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(point(x, y), Size::new(mm(w), mm(h)))
}

pub fn fonts_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../composer-core/tests/fonts")
}

pub fn assets_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assets")
}

pub fn load_font(path: &Path) -> FontFace {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    FontFace::from_bytes(bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn lato() -> FontFace {
    load_font(&fonts_dir().join("Lato-Regular.ttf"))
}

pub fn source_sans() -> FontFace {
    load_font(&fonts_dir().join("SourceSans3-Regular.otf"))
}

pub fn source_sans_bold() -> FontFace {
    load_font(&fonts_dir().join("SourceSans3-Bold.otf"))
}

pub fn image(name: &str) -> RasterImage {
    let bytes = std::fs::read(assets_dir().join(name)).unwrap();
    RasterImage::from_png(&bytes).unwrap()
}

pub fn factur_x_xml() -> Vec<u8> {
    std::fs::read(assets_dir().join("factur-x.xml")).unwrap()
}

/// The text used on the font pages: kerning pairs, umlauts, ß, €, digits,
/// punctuation and a ligature candidate ("fi").
pub const SAMPLE_TEXT: &str = "Rechnung Nr. 2026-0042 vom 18.12.2026\n\
     AVATAR Tolle Wäsche, Größe: 12,5 % – 1.234,56 €\n\
     Leistungszeitraum: 01.11.2026 bis 30.11.2026 (offizielle Zahlungsfrist)";

/// Wraps `spans` into a text box and returns its glyph runs.
pub fn text(
    fonts: FontPair<'_>,
    spans: &[Span<'_>],
    size: FontSize,
    box_rect: Rect,
    font_set: &mut FontSet,
    element: &str,
) -> Vec<Item> {
    let block = wrap(spans, fonts, size, box_rect.size.width, Alignment::Left).unwrap();
    let line_height = Length::from_um(i32::try_from(size.millipoints()).unwrap() * 2117 / 5000);
    text_items(
        &block,
        fonts,
        TextPlacement::new(box_rect.origin, size, line_height, Rgb::new(0, 0, 0)),
        font_set,
        &SourceTag::new(element, box_rect),
    )
}

fn document(items: Vec<Item>, fonts: FontSet, title: &str) -> LaidOutDocument {
    let mut page = Page::new(Size::A4);
    page.items = items;
    let mut document = LaidOutDocument::new(vec![page]);
    document.fonts = fonts;
    document.metadata.title = Some(title.to_owned());
    document.metadata.language = Some(LanguageTag::parse("de").unwrap());
    document
}

/// Spike items 1 and 3: TrueType embedding and subsetting, ToUnicode.
pub fn truetype() -> LaidOutDocument {
    let face = lato();
    let mut fonts = FontSet::default();
    let items = text(
        FontPair::new(&face, &face),
        &[Span::regular(SAMPLE_TEXT)],
        FontSize::from_millipoints(10_500),
        rect(20, 20, 170, 60),
        &mut fonts,
        "text",
    );
    document(items, fonts, "TrueType (Lato)")
}

/// Spike items 2 and 3: CFF embedding and subsetting, regular and bold.
pub fn cff() -> LaidOutDocument {
    let (regular, bold) = (source_sans(), source_sans_bold());
    let mut fonts = FontSet::default();
    let items = text(
        FontPair::new(&regular, &bold),
        &[Span::bold("Rechnung\n"), Span::regular(SAMPLE_TEXT)],
        FontSize::from_points(11),
        rect(20, 20, 170, 60),
        &mut fonts,
        "text",
    );
    document(items, fonts, "CFF (Source Sans 3)")
}

/// Spike item 4: a PNG with an alpha channel over a coloured background,
/// and an opaque grey PNG.
pub fn png() -> LaidOutDocument {
    let mut document = document(Vec::new(), FontSet::default(), "PNG");
    let logo = document.images.insert(&image("logo-rgba.png"));
    let stripes = document.images.insert(&image("stripes-gray.png"));
    let items = vec![
        Item::new(
            SourceTag::new("background", rect(20, 20, 100, 60)),
            Primitive::Rect {
                rect: rect(20, 20, 100, 60),
                fill: Some(Rgb::new(250, 220, 200)),
                stroke: None,
            },
        ),
        Item::new(
            SourceTag::new("logo", rect(30, 30, 80, 32)),
            Primitive::Image {
                image: logo,
                rect: rect(30, 30, 80, 32),
            },
        ),
        Item::new(
            SourceTag::new("stripes", rect(140, 20, 40, 40)),
            Primitive::Image {
                image: stripes,
                rect: rect(140, 20, 40, 40),
            },
        ),
    ];
    document.pages[0].items = items;
    document
}

/// Spike item 5: filled and stroked paths with lines and cubic curves, both
/// fill rules, rectangles and lines.
pub fn paths() -> LaidOutDocument {
    let mut items = Vec::new();
    // A five-pointed star (crossing edges): even-odd leaves the centre empty.
    let star = |cx: i32, cy: i32| {
        let points = [
            (0, -20_000),
            (11_756, 16_180),
            (-19_021, -6_180),
            (19_021, -6_180),
            (-11_756, 16_180),
        ];
        let mut segments = Vec::new();
        for (index, (dx, dy)) in points.iter().enumerate() {
            let p = Point::new(Length::from_um(cx + dx), Length::from_um(cy + dy));
            segments.push(if index == 0 {
                PathSegment::MoveTo(p)
            } else {
                PathSegment::LineTo(p)
            });
        }
        segments.push(PathSegment::Close);
        segments
    };
    for (cx, rule) in [(50_000, FillRule::NonZero), (110_000, FillRule::EvenOdd)] {
        items.push(Item::new(
            SourceTag::new("star", rect(cx / 1000 - 20, 30, 40, 40)),
            Primitive::Path {
                segments: star(cx, 50_000),
                fill: Some(Fill::new(Rgb::new(0, 75, 135), rule)),
                stroke: Some(Stroke::new(Rgb::new(200, 30, 30), Length::from_um(500))),
            },
        ));
    }
    // A wave of cubic curves, stroked only.
    items.push(Item::new(
        SourceTag::new("wave", rect(20, 90, 170, 20)),
        Primitive::Path {
            segments: vec![
                PathSegment::MoveTo(point(20, 100)),
                PathSegment::CubicTo(point(40, 85), point(60, 115), point(80, 100)),
                PathSegment::CubicTo(point(100, 85), point(120, 115), point(140, 100)),
                PathSegment::LineTo(point(190, 100)),
            ],
            fill: None,
            stroke: Some(Stroke::new(Rgb::new(0, 140, 70), Length::from_um(800))),
        },
    ));
    items.push(Item::new(
        SourceTag::new("box", rect(20, 120, 170, 30)),
        Primitive::Rect {
            rect: rect(20, 120, 170, 30),
            fill: Some(Rgb::new(235, 235, 235)),
            stroke: Some(Stroke::new(Rgb::new(120, 120, 120), Length::from_um(250))),
        },
    ));
    items.push(Item::new(
        SourceTag::new("rule", rect(20, 160, 170, 0)),
        Primitive::Line {
            from: point(20, 160),
            to: point(190, 160),
            stroke: Stroke::new(Rgb::new(0, 0, 0), Length::from_um(350)),
        },
    ));
    document(items, FontSet::default(), "Paths")
}

/// Spike items 6–9 on one page: everything above, metadata, the sRGB output
/// intent, the Factur-X XMP extension and the XML attachment.
pub fn combined() -> LaidOutDocument {
    let (regular, bold) = (source_sans(), source_sans_bold());
    let latin = lato();
    let mut fonts = FontSet::default();
    let mut items = Vec::new();
    let mut document = document(Vec::new(), FontSet::default(), "Rechnung 2026-0042");
    let logo = document.images.insert(&image("logo-rgba.png"));
    items.push(Item::new(
        SourceTag::new("logo", rect(140, 15, 50, 20)),
        Primitive::Image {
            image: logo,
            rect: rect(140, 15, 50, 20),
        },
    ));
    items.extend(text(
        FontPair::new(&regular, &bold),
        &[
            Span::regular("Muster GmbH · Hauptstraße 1 · 12345 Berlin\n"),
            Span::bold("Rechnung "),
            Span::regular("Nr. 2026-0042"),
        ],
        FontSize::from_points(10),
        rect(20, 45, 110, 20),
        &mut fonts,
        "header",
    ));
    items.push(Item::new(
        SourceTag::new("table_rule", rect(20, 75, 170, 0)),
        Primitive::Line {
            from: point(20, 75),
            to: point(190, 75),
            stroke: Stroke::new(Rgb::new(176, 176, 176), Length::from_um(250)),
        },
    ));
    items.extend(text(
        FontPair::new(&latin, &latin),
        &[Span::regular(SAMPLE_TEXT)],
        FontSize::from_points(9),
        rect(20, 80, 170, 30),
        &mut fonts,
        "positions",
    ));
    items.push(Item::new(
        SourceTag::new("totals", rect(120, 120, 70, 12)),
        Primitive::Rect {
            rect: rect(120, 120, 70, 12),
            fill: Some(Rgb::new(224, 224, 224)),
            stroke: None,
        },
    ));
    items.push(Item::new(
        SourceTag::new("mark", rect(20, 120, 10, 10)),
        Primitive::Path {
            segments: vec![
                PathSegment::MoveTo(point(20, 130)),
                PathSegment::CubicTo(point(20, 124), point(24, 120), point(30, 120)),
                PathSegment::LineTo(point(30, 130)),
                PathSegment::Close,
            ],
            fill: Some(Fill::new(Rgb::new(0, 75, 135), FillRule::NonZero)),
            stroke: None,
        },
    ));
    document.pages[0].items = items;
    document.fonts = fonts;
    document.metadata.author = Some("Muster GmbH".to_owned());
    document.metadata.subject = Some("Rechnung 2026-0042 an Beispiel AG".to_owned());
    document
}

pub fn timestamp() -> Timestamp {
    Timestamp::utc(Date::parse("2026-12-18").unwrap(), 12, 30, 0).unwrap()
}

/// The options InvoiceTool passes for a Factur-X EN 16931 invoice.
pub fn factur_x_options() -> PdfOptions {
    let mut options = PdfOptions::default();
    options.attachment = Some(AssociatedFile::factur_x(factur_x_xml(), timestamp()));
    options.xmp_extension = Some(XmpExtension::FacturX {
        document_type: FacturXDocumentType::Invoice,
        version: "1.0".to_owned(),
        conformance_level: "EN 16931".to_owned(),
    });
    options.timestamp = Some(timestamp());
    options
}

/// Two pages sharing fonts: the CFF text page and the paths page.
pub fn two_pages() -> LaidOutDocument {
    let mut document = cff();
    let mut second = paths().pages.remove(0);
    second.items.extend(document.pages[0].items.clone());
    document.pages.push(second);
    document.metadata.title = Some("Two pages".to_owned());
    document
}

/// Every fixture with the options it is written with.
pub fn fixtures() -> Vec<(&'static str, LaidOutDocument, PdfOptions)> {
    let mut dated = PdfOptions::default();
    dated.timestamp = Some(timestamp());
    vec![
        ("truetype", truetype(), dated.clone()),
        ("cff", cff(), dated.clone()),
        ("png", png(), dated.clone()),
        ("paths", paths(), PdfOptions::default()),
        ("two-pages", two_pages(), dated.clone()),
        ("combined", combined(), factur_x_options()),
    ]
}

pub fn write(document: &LaidOutDocument, options: &PdfOptions) -> Vec<u8> {
    write_pdf(document, options).unwrap_or_else(|e| panic!("{e}"))
}

/// Asserts a StrictPDF `Compliant` verdict, listing the findings otherwise.
pub fn assert_compliant(name: &str, bytes: &[u8]) {
    let report = strictpdf::validate_pdfa3b(bytes);
    if !report.is_compliant() {
        let findings: Vec<String> = report.findings.iter().map(|f| f.to_string()).collect();
        panic!(
            "{name}: StrictPDF says {}\n{}",
            report.status,
            findings.join("\n")
        );
    }
}

/// Writes `bytes` to `$INVOICECOMPOSER_PDF_OUT/<name>.pdf` when that
/// variable is set, for looking at the files in a viewer.
pub fn keep(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("INVOICECOMPOSER_PDF_OUT") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.pdf")), bytes).unwrap();
    }
}

/// The plain text of the glyph runs of a document, line by line (one line
/// per run), as a reader of the PDF should extract it.
pub fn expected_runs(document: &LaidOutDocument) -> Vec<String> {
    let mut runs = Vec::new();
    for page in &document.pages {
        for item in &page.items {
            if let Primitive::GlyphRun { glyphs, .. } = &item.primitive {
                runs.push(glyphs.iter().map(|g| g.text.as_str()).collect());
            }
        }
    }
    runs
}

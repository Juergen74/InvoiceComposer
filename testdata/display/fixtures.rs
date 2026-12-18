//! Display lists built by hand, shared by the tests of `composer-pdf` (M3)
//! and `composer-raster` (M4) and the PDF-vs-preview comparison in the
//! `invoicecomposer` facade, so that both back ends are tested on exactly
//! the same input. Included with `#[path]`; it uses `composer-core` only.
//!
//! The fonts are the committed OFL test fonts (`composer-core/tests/fonts`),
//! the PNGs are in `assets/` next to this file. There is no layout engine
//! yet (M5): text is set with `text::wrap` and `layout::text::text_items`,
//! the same functions the layout engine will use.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use composer_core::display::{
    Fill, FillRule, FontSet, Item, LaidOutDocument, Length, Page, PathSegment, Point, Primitive,
    RasterImage, Rect, Rgb, Size, SourceTag, Stroke,
};
use composer_core::layout::text::{TextPlacement, text_items};
use composer_core::model::LanguageTag;
use composer_core::text::{Alignment, FontFace, FontPair, FontSize, Span, wrap};

pub fn mm(value: i32) -> Length {
    Length::from_um(value * 1000)
}

pub fn point(x: i32, y: i32) -> Point {
    Point::new(mm(x), mm(y))
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(point(x, y), Size::new(mm(w), mm(h)))
}

/// The workspace root. Every crate that includes this file lives in
/// `crates/<name>`.
pub fn workspace_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn fonts_dir() -> PathBuf {
    workspace_dir().join("crates/composer-core/tests/fonts")
}

pub fn assets_dir() -> PathBuf {
    workspace_dir().join("testdata/display/assets")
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

pub fn document(items: Vec<Item>, fonts: FontSet, title: &str) -> LaidOutDocument {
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

/// Tracked limitation L1: space and no-break space drawn with one glyph
/// (as in Source Sans 3 and Lato). The no-break spaces keep amounts, units
/// and the "Nr." label together; a copy must give them back as U+00A0.
pub fn nbsp() -> LaidOutDocument {
    let face = source_sans();
    let mut fonts = FontSet::default();
    let items = text(
        FontPair::new(&face, &face),
        &[Span::regular(
            "Rechnung Nr.\u{a0}26 12 0007 · 1.234,56\u{a0}€ for 6,5\u{a0}Std. and 2\u{a0}Stk.",
        )],
        FontSize::from_points(11),
        rect(20, 20, 170, 20),
        &mut fonts,
        "text",
    );
    document(items, fonts, "Space and no-break space")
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

/// Two pages sharing fonts: the CFF text page and the paths page.
pub fn two_pages() -> LaidOutDocument {
    let mut document = cff();
    let mut second = paths().pages.remove(0);
    second.items.extend(document.pages[0].items.clone());
    document.pages.push(second);
    document.metadata.title = Some("Two pages".to_owned());
    document
}

/// A full invoice page from `demo/many-positions.json` (36 positions, two
/// VAT rates), for the preview's speed target and as the busiest page of
/// the comparisons.
///
/// **A stand-in, not a layout**: there is no layout engine before M5, so
/// the data is placed at fixed coordinates in this test file, set with the
/// same `wrap` and `text_items` the layout engine will use. Amounts are the
/// document's strings as InvoiceTool sent them (no formatting before M5).
pub fn invoice() -> LaidOutDocument {
    let json = std::fs::read_to_string(workspace_dir().join("demo/many-positions.json")).unwrap();
    let data = composer_core::model::from_json(&json).unwrap();
    let (regular, bold) = (source_sans(), source_sans_bold());
    let pair = FontPair::new(&regular, &bold);
    let mut fonts = FontSet::default();
    let mut items = Vec::new();
    let mut document = document(Vec::new(), FontSet::default(), "Rechnung 26120010");
    let logo = document.images.insert(&image("logo-rgba.png"));
    items.push(Item::new(
        SourceTag::new("logo", rect(150, 12, 40, 16)),
        Primitive::Image {
            image: logo,
            rect: rect(150, 12, 40, 16),
        },
    ));
    let cell = |text_value: &str,
                bold_text: bool,
                size: FontSize,
                alignment: Alignment,
                (x, y, w, h): (i32, i32, i32, i32),
                element: &str,
                data_path: Option<String>,
                fonts: &mut FontSet| {
        let box_rect = Rect::new(
            Point::new(Length::from_um(x), Length::from_um(y)),
            Size::new(Length::from_um(w), Length::from_um(h)),
        );
        let span = if bold_text {
            Span::bold(text_value)
        } else {
            Span::regular(text_value)
        };
        let block = wrap(&[span], pair, size, box_rect.size.width, alignment).unwrap();
        let line_height = Length::from_um(i32::try_from(size.millipoints()).unwrap() * 2117 / 5000);
        let mut tag = SourceTag::new(element, box_rect);
        tag.data_path = data_path;
        text_items(
            &block,
            pair,
            TextPlacement::new(box_rect.origin, size, line_height, Rgb::new(0, 0, 0)),
            fonts,
            &tag,
        )
    };
    let small = FontSize::from_millipoints(8_500);
    let issuer = &data.issuer;
    let sender = format!(
        "{} · {} · {} {}",
        issuer.name,
        issuer.address.lines.join(", "),
        issuer.address.postal_code,
        issuer.address.city
    );
    items.extend(cell(
        &sender,
        false,
        FontSize::from_points(7),
        Alignment::Left,
        (20_000, 45_000, 85_000, 4_000),
        "sender_line",
        None,
        &mut fonts,
    ));
    let recipient = &data.recipient;
    let mut address = vec![recipient.name.clone()];
    address.extend(recipient.address.lines.iter().cloned());
    address.push(format!(
        "{} {}",
        recipient.address.postal_code, recipient.address.city
    ));
    items.extend(cell(
        &address.join("\n"),
        false,
        FontSize::from_points(10),
        Alignment::Left,
        (20_000, 50_000, 85_000, 30_000),
        "recipient",
        Some("recipient".into()),
        &mut fonts,
    ));
    items.extend(cell(
        &format!("Rechnung {}", data.info.number),
        true,
        FontSize::from_points(14),
        Alignment::Left,
        (20_000, 92_000, 120_000, 8_000),
        "title",
        Some("info.number".into()),
        &mut fonts,
    ));
    items.extend(cell(
        &format!("Datum: {}", data.info.date),
        false,
        small,
        Alignment::Right,
        (130_000, 92_000, 60_000, 5_000),
        "date",
        Some("info.date".into()),
        &mut fonts,
    ));
    // Positions table: header, rules, one row per position.
    let columns: [(&str, i32, i32, Alignment); 5] = [
        ("Pos.", 20_000, 10_000, Alignment::Left),
        ("Beschreibung", 31_000, 89_000, Alignment::Left),
        ("Menge", 121_000, 22_000, Alignment::Right),
        ("Einzelpreis", 144_000, 22_000, Alignment::Right),
        ("Netto", 167_000, 23_000, Alignment::Right),
    ];
    let row = 4_200;
    let mut y = 104_000;
    for (title, x, w, alignment) in columns {
        items.extend(cell(
            title,
            true,
            small,
            alignment,
            (x, y, w, row),
            "positions_header",
            None,
            &mut fonts,
        ));
    }
    y += row;
    items.push(Item::new(
        SourceTag::new("positions_rule", rect(20, 0, 170, 0)),
        Primitive::Line {
            from: Point::new(Length::from_um(20_000), Length::from_um(y)),
            to: Point::new(Length::from_um(190_000), Length::from_um(y)),
            stroke: Stroke::new(Rgb::new(0, 0, 0), Length::from_um(300)),
        },
    ));
    y += 800;
    for (index, position) in data.positions.iter().enumerate() {
        if index % 2 == 1 {
            items.push(Item::new(
                SourceTag::new("positions_band", rect(20, 0, 170, 0)),
                Primitive::Rect {
                    rect: Rect::new(
                        Point::new(Length::from_um(20_000), Length::from_um(y - 300)),
                        Size::new(Length::from_um(170_000), Length::from_um(row)),
                    ),
                    fill: Some(Rgb::new(242, 244, 247)),
                    stroke: None,
                },
            ));
        }
        let description: String = position
            .description
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect();
        let quantity = format!("{} {}", position.quantity.as_str(), position.unit);
        let path = |field: &str| Some(format!("positions[{index}].{field}"));
        for (value, (_, x, w, alignment), field) in [
            (position.number.as_str(), columns[0], "number"),
            (description.as_str(), columns[1], "description"),
            (quantity.as_str(), columns[2], "quantity"),
            (position.unit_price.as_str(), columns[3], "unit_price"),
            (position.net_amount.as_str(), columns[4], "net_amount"),
        ] {
            items.extend(cell(
                value,
                false,
                small,
                alignment,
                (x, y, w, row),
                "positions",
                path(field),
                &mut fonts,
            ));
        }
        y += row;
    }
    items.push(Item::new(
        SourceTag::new("positions_rule", rect(20, 0, 170, 0)),
        Primitive::Line {
            from: Point::new(Length::from_um(20_000), Length::from_um(y + 500)),
            to: Point::new(Length::from_um(190_000), Length::from_um(y + 500)),
            stroke: Stroke::new(Rgb::new(176, 176, 176), Length::from_um(250)),
        },
    ));
    y += 2_000;
    let totals = &data.totals;
    let mut lines = vec![(
        "Summe netto".to_owned(),
        totals.net_total.as_str().to_owned(),
        "totals.net_total".to_owned(),
    )];
    for (index, vat) in totals.vat.iter().enumerate() {
        lines.push((
            format!("USt. {} %", vat.rate.as_str()),
            vat.vat_amount.as_str().to_owned(),
            format!("totals.vat[{index}]"),
        ));
    }
    lines.push((
        "Gesamtbetrag".to_owned(),
        totals.gross_total.as_str().to_owned(),
        "totals.gross_total".to_owned(),
    ));
    items.push(Item::new(
        SourceTag::new("totals", rect(120, 0, 70, 0)),
        Primitive::Rect {
            rect: Rect::new(
                Point::new(Length::from_um(120_000), Length::from_um(y - 500)),
                Size::new(
                    Length::from_um(70_000),
                    Length::from_um(row * lines.len() as i32 + 1_000),
                ),
            ),
            fill: Some(Rgb::new(224, 224, 224)),
            stroke: None,
        },
    ));
    for (label, amount, path) in &lines {
        items.extend(cell(
            label,
            false,
            small,
            Alignment::Left,
            (122_000, y, 40_000, row),
            "totals",
            Some(path.clone()),
            &mut fonts,
        ));
        items.extend(cell(
            amount,
            true,
            small,
            Alignment::Right,
            (150_000, y, 38_000, row),
            "totals",
            Some(path.clone()),
            &mut fonts,
        ));
        y += row;
    }
    document.pages[0].items = items;
    document.fonts = fonts;
    document
}

/// Every display-list fixture by name, in the order of the M3 spike items,
/// then the invoice page.
pub fn display_fixtures() -> Vec<(&'static str, LaidOutDocument)> {
    vec![
        ("truetype", truetype()),
        ("cff", cff()),
        ("png", png()),
        ("paths", paths()),
        ("two-pages", two_pages()),
        ("combined", combined()),
        ("invoice", invoice()),
    ]
}

//! The editable form of `theme.json`, format version 1: [`ThemeSpec`].
//!
//! These types mirror the file one to one and only check its shape: unknown
//! fields are rejected (`deny_unknown_fields`) so a typo never silently does
//! nothing. Everything else (lengths, colours, references between sections,
//! bindings) is checked when the theme is resolved ([`super::Theme::from_spec`]
//! and [`super::Theme::load`]). `docs/theme.schema.json` describes the same
//! format for editors.
//!
//! The designer (`composer-studio`) edits a `ThemeSpec` and writes it with
//! [`ThemeSpec::to_json`], the canonical text: fields in a fixed order,
//! optional fields at their default left out, whole numbers without a
//! fraction, and short objects and arrays on one line. Reading that text
//! and writing it again gives the same bytes.
//!
//! The types change with the format; there is no compatibility promise
//! before the first release.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{THEME_FORMAT, THEME_FORMAT_VERSION, ThemeError};

/// The whole `theme.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeSpec {
    /// Always [`THEME_FORMAT`]; checked before the full parse.
    pub format: String,
    /// Always [`THEME_FORMAT_VERSION`]; checked before the full parse.
    pub format_version: u32,
    /// A UUID; a duplicated theme gets a new one.
    pub id: String,
    /// Shown to users.
    pub name: String,
    /// Shown to users.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Page format.
    pub page: PageSpec,
    /// Font roles: a regular and a bold file each.
    pub fonts: BTreeMap<String, FontSpec>,
    /// Named colours `#RRGGBB`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, String>,
    /// Named text styles.
    pub text_styles: BTreeMap<String, TextStyleSpec>,
    /// Language → label key → text (a template).
    pub labels: BTreeMap<String, BTreeMap<String, String>>,
    /// Language → number, date and amount formats.
    pub formats: BTreeMap<String, FormatSpec>,
    /// The elements in painting order.
    pub elements: Vec<ElementSpec>,
}

impl ThemeSpec {
    /// Parses a `theme.json` text: the format header first (a file of
    /// another kind or version gets a clear error), then the strict shape.
    /// Values are checked when the theme is resolved.
    pub fn from_json(json: &str) -> Result<Self, ThemeError> {
        super::resolve::parse(json)
    }

    /// The canonical `theme.json` text (see the module documentation),
    /// ending with a newline.
    pub fn to_json(&self) -> Result<String, ThemeError> {
        let mut spec = self.clone();
        THEME_FORMAT.clone_into(&mut spec.format);
        spec.format_version = THEME_FORMAT_VERSION;
        let compact = serde_json::to_string(&spec).map_err(|error| ThemeError::Json {
            message: error.to_string(),
            line: 0,
            column: 0,
        })?;
        let mut out = canonical::pretty(&compact);
        out.push('\n');
        Ok(out)
    }

    /// The element with this id.
    pub fn element(&self, id: &str) -> Option<&ElementSpec> {
        self.elements.iter().find(|element| element.id == id)
    }

    /// The element with this id, to change it.
    pub fn element_mut(&mut self, id: &str) -> Option<&mut ElementSpec> {
        self.elements.iter_mut().find(|element| element.id == id)
    }

    /// Every file the theme names: font files (regular, bold) and image
    /// assets, each once, in this order.
    pub fn referenced_files(&self) -> Vec<String> {
        let mut files: Vec<String> = Vec::new();
        let mut add = |path: &str| {
            if !files.iter().any(|known| known == path) {
                files.push(path.to_owned());
            }
        };
        for font in self.fonts.values() {
            add(&font.regular);
            add(&font.bold);
        }
        for element in &self.elements {
            if let KindSpec::Image { asset, .. } = &element.kind {
                add(asset);
            }
        }
        files
    }

    /// The font files the theme names (regular and bold of every role).
    pub fn font_files(&self) -> Vec<String> {
        let mut files: Vec<String> = Vec::new();
        for font in self.fonts.values() {
            for path in [&font.regular, &font.bold] {
                if !files.contains(path) {
                    files.push(path.clone());
                }
            }
        }
        files
    }
}

/// The page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageSpec {
    /// `"A4"` in v1.
    pub size: String,
    /// Lowest edge of the elements on the last page (`pages: "last"`), in
    /// mm from the top; default the page height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_bottom: Option<f64>,
}

/// A font role.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontSpec {
    /// Path of the regular face.
    pub regular: String,
    /// Path of the bold face.
    pub bold: String,
}

/// A text style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextStyleSpec {
    /// Font role.
    pub font: String,
    /// Size in points.
    pub size: f64,
    /// Everything in the bold face.
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    /// Colour name or `#RRGGBB`; default black.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Baseline to baseline in mm; default 1.2 em.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    /// Top of the box to the first baseline in em; default the ascender.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<f64>,
}

/// The formats of one language.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormatSpec {
    /// Date pattern, e.g. `DD.MM.YYYY`.
    pub date: String,
    /// Decimal separator.
    pub decimal_separator: String,
    /// Group separator.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group_separator: String,
    /// Amounts.
    pub amount: AmountSpec,
    /// Quantities.
    #[serde(default, skip_serializing_if = "NumberSpec::is_default")]
    pub quantity: NumberSpec,
    /// VAT rates.
    #[serde(default, skip_serializing_if = "NumberSpec::is_default")]
    pub rate: NumberSpec,
    /// Currency code → symbol.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub currencies: BTreeMap<String, String>,
    /// Unit as written (lower case) → printed unit.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub units: BTreeMap<String, String>,
    /// Service period pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    /// How the document number is printed, e.g. `26121042` as `26 12 1042`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_number: Option<DocumentNumberSpec>,
}

/// Groups a document number of digits for print only; the data (and the
/// e-invoice XML) keep the number as supplied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentNumberSpec {
    /// Lengths of the leading groups; the rest of the digits is the last
    /// group. `[2, 2]` prints `26121042` as `26 12 1042`.
    pub groups: Vec<u8>,
    /// Between the groups; default one space.
    #[serde(default = "default_number_separator")]
    pub separator: String,
}

fn default_number_separator() -> String {
    " ".to_owned()
}

/// How amounts are printed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AmountSpec {
    /// E.g. `{number} {symbol}`.
    pub pattern: String,
    /// Group thousands.
    #[serde(default, skip_serializing_if = "is_false")]
    pub group: bool,
    /// Pad the fraction with zeros up to this many digits.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub min_fraction_digits: u8,
    /// More fraction digits than this is an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_fraction_digits: Option<u8>,
}

/// How quantities and rates are printed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberSpec {
    /// Group thousands.
    #[serde(default)]
    pub group: bool,
    /// Pad the fraction with zeros up to this many digits.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub min_fraction_digits: u8,
}

impl NumberSpec {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One element: its `id`, its `kind` with the kind's own fields, and the
/// pages it is on.
///
/// Read in two steps because serde's `flatten` cannot be combined with
/// `deny_unknown_fields`: `id`, `pages` and `multi_page_only` are taken out
/// first, the rest must match the kind exactly.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementSpec {
    /// Unique; `a-z`, `0-9`, `_`, `-`.
    pub id: String,
    /// What the element shows, with its frame.
    #[serde(flatten)]
    pub kind: KindSpec,
    /// The pages it is on (default: the first).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<PagesSpec>,
    /// Only on documents with more than one page.
    #[serde(skip_serializing_if = "is_false")]
    pub multi_page_only: bool,
}

/// Which pages an element is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PagesSpec {
    /// The first page.
    First,
    /// Every page but the first.
    Following,
    /// Every page.
    All,
    /// The end of the document, under the last row.
    Last,
}

impl<'de> Deserialize<'de> for ElementSpec {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut object = serde_json::Map::deserialize(deserializer)?;
        let id = match object.remove("id") {
            Some(serde_json::Value::String(id)) => id,
            Some(_) => return Err(D::Error::custom("element `id` must be a string")),
            None => return Err(D::Error::missing_field("id")),
        };
        let pages =
            match object.remove("pages") {
                None => None,
                Some(value) => Some(PagesSpec::deserialize(value).map_err(|error| {
                    D::Error::custom(format!("element `{id}`, `pages`: {error}"))
                })?),
            };
        let multi_page_only = match object.remove("multi_page_only") {
            None => false,
            Some(serde_json::Value::Bool(value)) => value,
            Some(_) => {
                return Err(D::Error::custom(format!(
                    "element `{id}`: `multi_page_only` must be true or false"
                )));
            }
        };
        let kind = KindSpec::deserialize(serde_json::Value::Object(object))
            .map_err(|error| D::Error::custom(format!("element `{id}`: {error}")))?;
        Ok(Self {
            id,
            kind,
            pages,
            multi_page_only,
        })
    }
}

/// Horizontal alignment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlignSpec {
    /// Left (default).
    #[default]
    Left,
    /// Centred.
    Center,
    /// Right.
    Right,
}

impl AlignSpec {
    fn is_left(&self) -> bool {
        *self == Self::Left
    }
}

/// "Start no higher than `gap` below the bottom of element `below`."
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorSpec {
    /// An earlier element.
    pub below: String,
    /// Distance in mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap: f64,
}

/// What an element shows. Every kind has a frame (`x`, `y`, `w`, `h` in mm
/// from the top left of the page) and an optional anchor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[allow(missing_docs)]
pub enum KindSpec {
    /// One text: `text` (lines) or `parts` joined with `separator`.
    Text {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default, skip_serializing_if = "AlignSpec::is_left")]
        align: AlignSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parts: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        separator: Option<String>,
        /// Used instead of `parts` when they do not fit, even at `min_size`
        /// (e.g. the return line without the contact person).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback_parts: Option<Vec<String>>,
        /// Smallest size in points the text may shrink to so that it fits.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_size: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// The document title.
    Heading {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default, skip_serializing_if = "AlignSpec::is_left")]
        align: AlignSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// A party's postal address.
    Address {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        source: String,
        #[serde(default, skip_serializing_if = "AlignSpec::is_left")]
        align: AlignSpec,
        #[serde(default, skip_serializing_if = "is_false")]
        blank_line_before_locality: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// Label/value rows.
    Fields {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label_style: Option<String>,
        #[serde(default, skip_serializing_if = "is_zero")]
        gap: f64,
        rows: Vec<FieldRowSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// A free text of the document (introduction, closing, additional).
    RichText {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        source: String,
        #[serde(default, skip_serializing_if = "AlignSpec::is_left")]
        align: AlignSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// A PNG or SVG asset.
    Image {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        asset: String,
        #[serde(default, skip_serializing_if = "FitSpec::is_contain")]
        fit: FitSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// A filled and/or stroked rectangle.
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke_width_pt: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// A straight line from (`x`, `y`) to (`x + w`, `y + h`).
    Line {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: String,
        width_pt: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// Footer-style columns.
    Columns {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default, skip_serializing_if = "DistributeSpec::is_fixed")]
        distribute: DistributeSpec,
        #[serde(default, skip_serializing_if = "is_zero")]
        label_gap: f64,
        #[serde(default, skip_serializing_if = "EmptyEntriesSpec::is_collapse")]
        empty_entries: EmptyEntriesSpec,
        columns: Vec<ColumnSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// The positions table.
    PositionsTable {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        /// Where the table continues on following pages.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        following: Option<FollowingSpec>,
        #[serde(default, skip_serializing_if = "is_zero")]
        row_min_height: f64,
        #[serde(default, skip_serializing_if = "is_zero")]
        row_gap: f64,
        /// The least the gap between rows may shrink to so that the end of
        /// the document fits under the last row (default `row_gap`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_gap_min: Option<f64>,
        /// The most the gap may grow to on a page the table continues
        /// from (default `row_gap`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        row_gap_max: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        header: Option<HeaderSpec>,
        columns: Vec<TableColumnSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
    /// The totals block.
    Totals {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        styles: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        background: Option<String>,
        #[serde(default, skip_serializing_if = "PaddingSpec::is_zero")]
        padding: PaddingSpec,
        row_spacing: f64,
        row_height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        separator: Option<SeparatorSpec>,
        rows: Vec<String>,
        labels: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vat_note: Option<VatNoteSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<AnchorSpec>,
    },
}

/// Applies `$body` to the fields every kind has, whatever the kind.
macro_rules! common {
    ($kind:expr, |$x:ident, $y:ident, $w:ident, $h:ident, $anchor:ident| $body:expr) => {
        match $kind {
            KindSpec::Text {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Heading {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Address {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Fields {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::RichText {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Image {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Rect {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Line {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Columns {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::PositionsTable {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            }
            | KindSpec::Totals {
                x: $x,
                y: $y,
                w: $w,
                h: $h,
                anchor: $anchor,
                ..
            } => $body,
        }
    };
}

impl KindSpec {
    /// The kind as written in `theme.json`, e.g. `"positions_table"`.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Heading { .. } => "heading",
            Self::Address { .. } => "address",
            Self::Fields { .. } => "fields",
            Self::RichText { .. } => "rich_text",
            Self::Image { .. } => "image",
            Self::Rect { .. } => "rect",
            Self::Line { .. } => "line",
            Self::Columns { .. } => "columns",
            Self::PositionsTable { .. } => "positions_table",
            Self::Totals { .. } => "totals",
        }
    }

    /// `[x, y, w, h]` in mm.
    pub fn frame(&self) -> [f64; 4] {
        common!(self, |x, y, w, h, _anchor| [*x, *y, *w, *h])
    }

    /// `[x, y, w, h]`, to change them.
    pub fn frame_mut(&mut self) -> [&mut f64; 4] {
        common!(self, |x, y, w, h, _anchor| [x, y, w, h])
    }

    /// The anchor, to read or change it.
    pub fn anchor_mut(&mut self) -> &mut Option<AnchorSpec> {
        common!(self, |_x, _y, _w, _h, anchor| anchor)
    }

    /// The anchor.
    pub fn anchor(&self) -> Option<&AnchorSpec> {
        common!(self, |_x, _y, _w, _h, anchor| anchor.as_ref())
    }

    /// The main text style of kinds that set text.
    pub fn style_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Text { style, .. }
            | Self::Heading { style, .. }
            | Self::Address { style, .. }
            | Self::Fields { style, .. }
            | Self::RichText { style, .. }
            | Self::Columns { style, .. }
            | Self::PositionsTable { style, .. }
            | Self::Totals { style, .. } => Some(style),
            Self::Image { .. } | Self::Rect { .. } | Self::Line { .. } => None,
        }
    }

    /// The main text style of kinds that set text.
    pub fn style(&self) -> Option<&str> {
        match self {
            Self::Text { style, .. }
            | Self::Heading { style, .. }
            | Self::Address { style, .. }
            | Self::Fields { style, .. }
            | Self::RichText { style, .. }
            | Self::Columns { style, .. }
            | Self::PositionsTable { style, .. }
            | Self::Totals { style, .. } => Some(style),
            Self::Image { .. } | Self::Rect { .. } | Self::Line { .. } => None,
        }
    }
}

/// A line under each VAT row whose fields are not all empty, e.g. the
/// exemption reason of a tax-exempt group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VatNoteSpec {
    /// Template.
    pub text: String,
    /// Text style.
    pub style: String,
    /// Space above, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap_before: f64,
}

/// A row of a fields element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldRowSpec {
    /// Template.
    pub label: String,
    /// Template.
    pub value: String,
}

/// How an image fills its box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitSpec {
    /// Scaled to fit, aspect ratio kept, centred (default).
    #[default]
    Contain,
    /// Stretched to the box.
    Fill,
}

impl FitSpec {
    fn is_contain(&self) -> bool {
        *self == Self::Contain
    }
}

/// How the columns of a columns element share its width.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributeSpec {
    /// Each column at its own `x` and `w` (default).
    #[default]
    Fixed,
    /// Spread across the width.
    Spread,
}

impl DistributeSpec {
    fn is_fixed(&self) -> bool {
        *self == Self::Fixed
    }
}

/// What happens to entries whose fields are all empty.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmptyEntriesSpec {
    /// Left out (default).
    #[default]
    Collapse,
    /// Their line stays empty.
    KeepSpace,
}

impl EmptyEntriesSpec {
    fn is_collapse(&self) -> bool {
        *self == Self::Collapse
    }
}

/// One column of a columns element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnSpec {
    /// Left edge relative to the element (fixed columns).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// Width (fixed columns).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    /// Moves the column down, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub y_offset: f64,
    /// A template the column is at least as wide as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width_text: Option<String>,
    /// The entries, top to bottom.
    pub entries: Vec<EntrySpec>,
}

/// One entry of a column: `label` + `value`, or `text`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntrySpec {
    /// Template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Text style instead of the element's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Wrap to the column instead of widening it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub wrap: bool,
}

/// The header row of the positions table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderSpec {
    /// Text style.
    pub style: String,
    /// Height, mm.
    pub height: f64,
    /// Column id → template.
    pub cells: BTreeMap<String, String>,
    /// Repeat the header on every page the table continues on.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub repeat: bool,
    /// Fill of the header row (`height` high, the table's width).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Space between the header row and the first row.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap_after: f64,
}

fn yes() -> bool {
    true
}

/// The table's frame on following pages: same `x` and `w`, its own `y`
/// and `h`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowingSpec {
    /// Top, mm.
    pub y: f64,
    /// Height, mm.
    pub h: f64,
}

/// One column of the positions table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableColumnSpec {
    /// Unique within the table.
    pub id: String,
    /// Left edge relative to the table, mm.
    pub x: f64,
    /// Width, mm.
    pub w: f64,
    /// Inner space, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub padding_left: f64,
    /// Inner space, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub padding_right: f64,
    /// Alignment of the cell text.
    #[serde(default, skip_serializing_if = "AlignSpec::is_left")]
    pub align: AlignSpec,
    /// Text style instead of the table's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// The stacked text blocks of a cell.
    pub cell: Vec<BlockSpec>,
}

/// A stacked text block of a table cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockSpec {
    /// Template.
    pub text: String,
    /// Text style instead of the column's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Space above, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap_before: f64,
}

/// Inner space of the totals block, mm.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct PaddingSpec {
    #[serde(default)]
    pub top: f64,
    #[serde(default)]
    pub right: f64,
    #[serde(default)]
    pub bottom: f64,
    #[serde(default)]
    pub left: f64,
}

impl PaddingSpec {
    fn is_zero(&self) -> bool {
        *self == Self::default()
    }
}

/// The rule between the VAT rows and the gross total.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeparatorSpec {
    /// Colour name or `#RRGGBB`.
    pub color: String,
    /// Line width, pt.
    pub width_pt: f64,
    /// Space above, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap_before: f64,
    /// Space below, mm.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gap_after: f64,
}

// serde's `skip_serializing_if` passes a reference.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_true(value: &bool) -> bool {
    *value
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

/// The canonical layout of the JSON text.
mod canonical {
    /// Lines are shorter than this, unless a single value is longer.
    const WIDTH: usize = 120;

    /// A JSON value as parsed from serde_json's compact output: strings
    /// and numbers keep their text.
    enum Node {
        Scalar(String),
        Array(Vec<Node>),
        Object(Vec<(String, Node)>),
    }

    /// Reformats serde_json's compact output: two-space indentation, a
    /// container on one line (`{ "a": 1, "b": 2 }`, `[1, 2]`) when that line
    /// fits in [`WIDTH`] columns, whole numbers without `.0`.
    pub(super) fn pretty(compact: &str) -> String {
        let mut parser = Parser {
            bytes: compact.as_bytes(),
            text: compact,
            at: 0,
        };
        let node = parser.value();
        let mut out = String::new();
        write(&node, 0, 0, false, &mut out);
        out
    }

    struct Parser<'a> {
        bytes: &'a [u8],
        text: &'a str,
        at: usize,
    }

    impl Parser<'_> {
        // serde_json's compact output is valid JSON without whitespace, so
        // the parser needs no error handling: anything unexpected ends
        // the current container.
        fn value(&mut self) -> Node {
            match self.bytes.get(self.at) {
                Some(b'{') => {
                    self.at += 1;
                    let mut members = Vec::new();
                    while self.bytes.get(self.at).is_some_and(|&b| b != b'}') {
                        let key = self.string();
                        self.at += 1; // ':'
                        let value = self.value();
                        members.push((key, value));
                        if self.bytes.get(self.at) == Some(&b',') {
                            self.at += 1;
                        }
                    }
                    self.at += 1;
                    Node::Object(members)
                }
                Some(b'[') => {
                    self.at += 1;
                    let mut items = Vec::new();
                    while self.bytes.get(self.at).is_some_and(|&b| b != b']') {
                        items.push(self.value());
                        if self.bytes.get(self.at) == Some(&b',') {
                            self.at += 1;
                        }
                    }
                    self.at += 1;
                    Node::Array(items)
                }
                Some(b'"') => Node::Scalar(self.string()),
                _ => {
                    let start = self.at;
                    while self
                        .bytes
                        .get(self.at)
                        .is_some_and(|&b| !matches!(b, b',' | b']' | b'}'))
                    {
                        self.at += 1;
                    }
                    Node::Scalar(number(&self.text[start..self.at]))
                }
            }
        }

        /// A string token with its quotes, as written.
        fn string(&mut self) -> String {
            let start = self.at;
            self.at += 1;
            while let Some(&b) = self.bytes.get(self.at) {
                self.at += 1;
                match b {
                    b'\\' => self.at += 1,
                    b'"' => break,
                    _ => {}
                }
            }
            self.text[start..self.at.min(self.text.len())].to_owned()
        }
    }

    /// `12.0` → `12`, `-0.0` → `0`; everything else unchanged.
    fn number(token: &str) -> String {
        match token.strip_suffix(".0") {
            Some("-0") => "0".to_owned(),
            Some(whole) if whole.bytes().all(|b| b.is_ascii_digit() || b == b'-') => {
                whole.to_owned()
            }
            _ => token.to_owned(),
        }
    }

    /// The node on one line.
    fn inline(node: &Node) -> String {
        match node {
            Node::Scalar(text) => text.clone(),
            Node::Array(items) if items.is_empty() => "[]".to_owned(),
            Node::Object(members) if members.is_empty() => "{}".to_owned(),
            Node::Array(items) => {
                let items: Vec<String> = items.iter().map(inline).collect();
                format!("[{}]", items.join(", "))
            }
            Node::Object(members) => {
                let members: Vec<String> = members
                    .iter()
                    .map(|(key, value)| format!("{key}: {}", inline(value)))
                    .collect();
                format!("{{ {} }}", members.join(", "))
            }
        }
    }

    /// Writes `node` at `indent`; `prefix` columns are already used on the
    /// line (the key). `packed`: an object that does not fit on one line
    /// puts several members on a line where they fit (array items such as
    /// elements); otherwise one member per line.
    fn write(node: &Node, indent: usize, prefix: usize, packed: bool, out: &mut String) {
        let one_line = inline(node);
        // The root object is always expanded.
        // Two spaces per level, the key, the value and a comma.
        let fits = indent > 0 && 2 * indent + prefix + one_line.chars().count() + 1 < WIDTH;
        if fits || matches!(node, Node::Scalar(_)) {
            out.push_str(&one_line);
            return;
        }
        let pad = "  ".repeat(indent + 1);
        match node {
            Node::Scalar(_) => {}
            Node::Array(items) => {
                out.push_str("[\n");
                for (index, item) in items.iter().enumerate() {
                    out.push_str(&pad);
                    write(item, indent + 1, 0, true, out);
                    out.push_str(if index + 1 < items.len() { ",\n" } else { "\n" });
                }
                out.push_str(&"  ".repeat(indent));
                out.push(']');
            }
            Node::Object(members) => {
                out.push_str("{\n");
                let mut line = String::new();
                for (index, (key, value)) in members.iter().enumerate() {
                    let last = index + 1 == members.len();
                    let member = format!("{key}: {}", inline(value));
                    let width = pad.len() + member.chars().count() + 1;
                    if packed && width < WIDTH {
                        // Joins the current line if it still fits.
                        if !line.is_empty()
                            && pad.len() + line.chars().count() + 2 + member.chars().count() + 1
                                >= WIDTH
                        {
                            out.push_str(&pad);
                            out.push_str(&line);
                            out.push_str(",\n");
                            line.clear();
                        }
                        if !line.is_empty() {
                            line.push_str(", ");
                        }
                        line.push_str(&member);
                        continue_or_flush(&mut line, &pad, last, out);
                        continue;
                    }
                    if !line.is_empty() {
                        out.push_str(&pad);
                        out.push_str(&line);
                        out.push_str(",\n");
                        line.clear();
                    }
                    out.push_str(&pad);
                    out.push_str(key);
                    out.push_str(": ");
                    write(value, indent + 1, key.chars().count() + 2, false, out);
                    out.push_str(if last { "\n" } else { ",\n" });
                }
                out.push_str(&"  ".repeat(indent));
                out.push('}');
            }
        }
    }

    /// Writes the packed line out after the object's last member.
    fn continue_or_flush(line: &mut String, pad: &str, last: bool, out: &mut String) {
        if last {
            out.push_str(pad);
            out.push_str(line);
            out.push('\n');
            line.clear();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn short_containers_stay_on_one_line() {
            let text = pretty(r#"{"a":{"b":1.0,"c":[1.5,-0.0,"x,]}\""]},"d":[]}"#);
            assert_eq!(
                text,
                "{\n  \"a\": { \"b\": 1, \"c\": [1.5, 0, \"x,]}\\\"\"] },\n  \"d\": []\n}"
            );
        }

        #[test]
        fn long_containers_are_expanded() {
            let long = "y".repeat(130);
            let text = pretty(&format!(r#"{{"a":{{"b":"{long}","c":2.25}}}}"#));
            assert_eq!(
                text,
                format!("{{\n  \"a\": {{\n    \"b\": \"{long}\",\n    \"c\": 2.25\n  }}\n}}")
            );
        }
    }
}

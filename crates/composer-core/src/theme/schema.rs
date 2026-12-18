//! The JSON form of `theme.json`, format version 1, as read from the file.
//!
//! These types mirror the file one to one and only check its shape: unknown
//! fields are rejected (`deny_unknown_fields`) so a typo never silently does
//! nothing. Everything else (lengths, colours, references between sections,
//! bindings) is checked when the theme is resolved (`super::resolve`).
//! `docs/theme.schema.json` describes the same format for editors.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The whole file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ThemeFile {
    // Checked before the full parse (`super::resolve::parse`); declared so
    // the strict parse accepts them.
    #[allow(dead_code)]
    pub(crate) format: String,
    #[allow(dead_code)]
    pub(crate) format_version: u32,
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: Option<String>,
    pub(crate) page: PageSpec,
    pub(crate) fonts: BTreeMap<String, FontSpec>,
    #[serde(default)]
    pub(crate) colors: BTreeMap<String, String>,
    pub(crate) text_styles: BTreeMap<String, TextStyleSpec>,
    pub(crate) labels: BTreeMap<String, BTreeMap<String, String>>,
    pub(crate) formats: BTreeMap<String, FormatSpec>,
    pub(crate) elements: Vec<ElementSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PageSpec {
    pub(crate) size: String,
    /// Lowest edge of the elements on the last page (`pages: "last"`), in
    /// mm from the top; default the page height.
    #[serde(default)]
    pub(crate) flow_bottom: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FontSpec {
    pub(crate) regular: String,
    pub(crate) bold: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TextStyleSpec {
    pub(crate) font: String,
    pub(crate) size: f64,
    #[serde(default)]
    pub(crate) bold: bool,
    #[serde(default)]
    pub(crate) color: Option<String>,
    #[serde(default)]
    pub(crate) line_height: Option<f64>,
    #[serde(default)]
    pub(crate) baseline: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FormatSpec {
    pub(crate) date: String,
    pub(crate) decimal_separator: String,
    #[serde(default)]
    pub(crate) group_separator: String,
    pub(crate) amount: AmountSpec,
    #[serde(default)]
    pub(crate) quantity: NumberSpec,
    #[serde(default)]
    pub(crate) rate: NumberSpec,
    #[serde(default)]
    pub(crate) currencies: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) units: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) period: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AmountSpec {
    pub(crate) pattern: String,
    #[serde(default)]
    pub(crate) group: bool,
    #[serde(default)]
    pub(crate) min_fraction_digits: u8,
    #[serde(default)]
    pub(crate) max_fraction_digits: Option<u8>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NumberSpec {
    #[serde(default)]
    pub(crate) group: bool,
    #[serde(default)]
    pub(crate) min_fraction_digits: u8,
}

/// One element: its `id`, the pages it is on, and its `kind` with the
/// kind's own fields.
///
/// Read in two steps because serde's `flatten` cannot be combined with
/// `deny_unknown_fields`: `id`, `pages` and `multi_page_only` are taken out
/// first, the rest must match the kind exactly.
#[derive(Debug)]
pub(crate) struct ElementSpec {
    pub(crate) id: String,
    pub(crate) pages: Option<PagesSpec>,
    pub(crate) multi_page_only: bool,
    pub(crate) kind: KindSpec,
}

/// Which pages an element is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PagesSpec {
    First,
    Following,
    All,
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
            pages,
            multi_page_only,
            kind,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AlignSpec {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnchorSpec {
    pub(crate) below: String,
    #[serde(default)]
    pub(crate) gap: f64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum KindSpec {
    Text {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default)]
        align: AlignSpec,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        parts: Option<Vec<String>>,
        #[serde(default)]
        separator: Option<String>,
        /// Smallest size in points the text may shrink to so that it fits.
        #[serde(default)]
        min_size: Option<f64>,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Heading {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default)]
        align: AlignSpec,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Address {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        source: String,
        #[serde(default)]
        align: AlignSpec,
        #[serde(default)]
        blank_line_before_locality: bool,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Fields {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default)]
        label_style: Option<String>,
        #[serde(default)]
        gap: f64,
        rows: Vec<FieldRowSpec>,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    RichText {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        source: String,
        #[serde(default)]
        align: AlignSpec,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Image {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        asset: String,
        #[serde(default)]
        fit: FitSpec,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default)]
        stroke_width_pt: Option<f64>,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Line {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        color: String,
        width_pt: f64,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Columns {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default)]
        distribute: DistributeSpec,
        #[serde(default)]
        label_gap: f64,
        #[serde(default)]
        empty_entries: EmptyEntriesSpec,
        columns: Vec<ColumnSpec>,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    PositionsTable {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default)]
        row_min_height: f64,
        #[serde(default)]
        row_gap: f64,
        /// The least the gap between rows may shrink to so that the end of
        /// the document fits under the last row (default `row_gap`).
        #[serde(default)]
        row_gap_min: Option<f64>,
        /// The most the gap may grow to on a page the table continues
        /// from (default `row_gap`).
        #[serde(default)]
        row_gap_max: Option<f64>,
        #[serde(default)]
        header: Option<HeaderSpec>,
        /// Where the table continues on following pages.
        #[serde(default)]
        following: Option<FollowingSpec>,
        columns: Vec<TableColumnSpec>,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
    Totals {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        style: String,
        #[serde(default)]
        styles: BTreeMap<String, String>,
        #[serde(default)]
        background: Option<String>,
        #[serde(default)]
        padding: PaddingSpec,
        row_spacing: f64,
        row_height: f64,
        #[serde(default)]
        separator: Option<SeparatorSpec>,
        rows: Vec<String>,
        labels: BTreeMap<String, String>,
        #[serde(default)]
        vat_note: Option<VatNoteSpec>,
        #[serde(default)]
        anchor: Option<AnchorSpec>,
    },
}

/// A line under each VAT row whose fields are not all empty, e.g. the
/// exemption reason of a tax-exempt group.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VatNoteSpec {
    pub(crate) text: String,
    pub(crate) style: String,
    #[serde(default)]
    pub(crate) gap_before: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldRowSpec {
    pub(crate) label: String,
    pub(crate) value: String,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FitSpec {
    #[default]
    Contain,
    Fill,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DistributeSpec {
    #[default]
    Fixed,
    Spread,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EmptyEntriesSpec {
    #[default]
    Collapse,
    KeepSpace,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ColumnSpec {
    #[serde(default)]
    pub(crate) x: Option<f64>,
    #[serde(default)]
    pub(crate) w: Option<f64>,
    #[serde(default)]
    pub(crate) y_offset: f64,
    #[serde(default)]
    pub(crate) min_width_text: Option<String>,
    pub(crate) entries: Vec<EntrySpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EntrySpec {
    #[serde(default)]
    pub(crate) label: Option<String>,
    #[serde(default)]
    pub(crate) value: Option<String>,
    #[serde(default)]
    pub(crate) text: Option<String>,
    #[serde(default)]
    pub(crate) style: Option<String>,
    #[serde(default)]
    pub(crate) wrap: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeaderSpec {
    pub(crate) style: String,
    pub(crate) height: f64,
    pub(crate) cells: BTreeMap<String, String>,
    /// Repeat the header on every page the table continues on.
    #[serde(default = "yes")]
    pub(crate) repeat: bool,
    /// Fill of the header row (`height` high, the table's width).
    #[serde(default)]
    pub(crate) background: Option<String>,
    /// Space between the header row and the first row.
    #[serde(default)]
    pub(crate) gap_after: f64,
}

fn yes() -> bool {
    true
}

/// The table's frame on following pages: same `x` and `w`, its own `y`
/// and `h`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FollowingSpec {
    pub(crate) y: f64,
    pub(crate) h: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TableColumnSpec {
    pub(crate) id: String,
    pub(crate) x: f64,
    pub(crate) w: f64,
    #[serde(default)]
    pub(crate) padding_left: f64,
    #[serde(default)]
    pub(crate) padding_right: f64,
    #[serde(default)]
    pub(crate) align: AlignSpec,
    #[serde(default)]
    pub(crate) style: Option<String>,
    pub(crate) cell: Vec<BlockSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BlockSpec {
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) style: Option<String>,
    #[serde(default)]
    pub(crate) gap_before: f64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PaddingSpec {
    #[serde(default)]
    pub(crate) top: f64,
    #[serde(default)]
    pub(crate) right: f64,
    #[serde(default)]
    pub(crate) bottom: f64,
    #[serde(default)]
    pub(crate) left: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SeparatorSpec {
    pub(crate) color: String,
    pub(crate) width_pt: f64,
    #[serde(default)]
    pub(crate) gap_before: f64,
    #[serde(default)]
    pub(crate) gap_after: f64,
}

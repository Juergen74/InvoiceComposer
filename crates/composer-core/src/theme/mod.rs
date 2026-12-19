//! Themes (`docs/ARCHITECTURE.md` §5): how a document looks.
//!
//! A theme is a folder with `theme.json` and the files it names (font files,
//! SVG and PNG assets). [`Theme::load`] reads and checks all of it once:
//! the JSON shape (unknown fields are errors), every length, colour and
//! reference, every template binding against the field catalogue
//! ([`template`]), the fonts (embedding permission, at load), the SVG assets
//! against the supported subset ([`svg`]) and the PNG assets. A loaded
//! [`Theme`] is ready for the layout and never fails because of itself.
//!
//! Paths in `theme.json` are relative to the folder; absolute paths, `..`
//! and links that lead out of the folder are rejected, so a theme folder can
//! be zipped, exchanged and moved as it is. A theme may name font files
//! that it does not contain (commercial fonts may not be redistributed,
//! decided in M0, Q7): [`ThemeOptions::font_dirs`] lists folders where the
//! user's own licensed copies are looked up by file name.
//!
//! Lengths are millimetres with at most three decimals (the display list's
//! micrometre grid), font sizes points with at most three decimals, line
//! widths points. A theme contains no business data and no business rules:
//! labels per language, formats per language, and where things go.

mod files;
mod resolve;
pub mod spec;
pub mod svg;
pub(crate) mod template;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::geometry::Length;
use crate::image::{ImageError, RasterImage};
use crate::text::{FontError, FontFace, FontSize};
pub use files::{MAX_FOLDER_BYTES, MAX_FOLDER_FILES, ThemeFiles};
pub use spec::ThemeSpec;
pub use svg::{SvgError, VectorGraphic, VectorImage, VectorPart, VectorPath, VectorSegment};
use template::{PartyRole, Template};

/// Value of the `"format"` header field.
pub const THEME_FORMAT: &str = "invoicecomposer-theme";

/// The `"format_version"` this version reads.
pub const THEME_FORMAT_VERSION: u32 = 1;

/// Largest `theme.json` accepted, in bytes.
pub const MAX_THEME_JSON_BYTES: usize = 4 << 20;

/// Largest font or asset file accepted, in bytes.
pub const MAX_FILE_BYTES: u64 = 32 << 20;

/// A loaded and validated theme folder.
#[derive(Debug, Clone)]
pub struct Theme {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) page: PageSize,
    pub(crate) fonts: Vec<FontRole>,
    pub(crate) styles: Vec<TextStyle>,
    pub(crate) labels: BTreeMap<String, BTreeMap<String, Template>>,
    pub(crate) formats: BTreeMap<String, Formats>,
    pub(crate) assets: Vec<Asset>,
    pub(crate) elements: Vec<Element>,
    pub(crate) warnings: Vec<ThemeWarning>,
}

/// Where [`Theme::load_with`] looks for files.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ThemeOptions {
    /// Folders searched, in order, for a font file the theme folder does not
    /// contain, by its file name. For licensed fonts the user supplies.
    pub font_dirs: Vec<PathBuf>,
}

impl ThemeOptions {
    /// No extra font folders.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a folder to search for missing font files.
    pub fn with_font_dir(mut self, folder: impl Into<PathBuf>) -> Self {
        self.font_dirs.push(folder.into());
        self
    }
}

impl Theme {
    /// Loads a theme folder (`theme.json` and the files it names).
    pub fn load(folder: &Path) -> Result<Self, ThemeError> {
        Self::load_with(folder, &ThemeOptions::default())
    }

    /// Loads a theme folder, looking up missing font files in
    /// `options.font_dirs`.
    pub fn load_with(folder: &Path, options: &ThemeOptions) -> Result<Self, ThemeError> {
        let files = resolve::FolderFiles::new(folder, options)?;
        let json = files.read_json()?;
        let spec = resolve::parse(&json)?;
        resolve::resolve(&spec, &files)
    }

    /// Resolves a theme held in memory: `spec` with the files of its folder
    /// in `files` (see [`ThemeFiles::read_folder`]); font files that `files`
    /// does not contain are looked up in `options.font_dirs`. Checks the
    /// same as [`Theme::load_with`]: this is how the designer validates
    /// every edit before it takes effect.
    pub fn from_spec(
        spec: &ThemeSpec,
        files: &ThemeFiles,
        options: &ThemeOptions,
    ) -> Result<Self, ThemeError> {
        resolve::resolve(spec, &files::MemorySource::new(files, options))
    }

    /// Checks a `theme.json` text without loading any file it names
    /// (fonts and assets are not opened). For editors and fuzzing.
    pub fn check_json(json: &str) -> Result<(), ThemeError> {
        resolve::check_json(json)
    }

    /// The theme's id from `theme.json`.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The theme's name from `theme.json`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The theme's description from `theme.json`, if any.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// The languages the theme has labels and formats for.
    pub fn languages(&self) -> impl Iterator<Item = &str> {
        self.labels.keys().map(String::as_str)
    }

    /// Problems that do not stop the theme from being used, such as a PNG
    /// whose colour profile is ignored (tracked limitation L2).
    pub fn warnings(&self) -> &[ThemeWarning] {
        &self.warnings
    }

    /// The element ids, in painting order.
    pub fn element_ids(&self) -> impl Iterator<Item = &str> {
        self.elements.iter().map(|element| element.id.as_str())
    }
}

/// The page format. A4 portrait only in v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageSize {
    pub(crate) width: Length,
    pub(crate) height: Length,
    /// Lowest edge of the elements on the last page (`Pages::Last`).
    pub(crate) flow_bottom: Length,
}

/// A named font role: the regular and the bold face.
#[derive(Debug, Clone)]
pub(crate) struct FontRole {
    pub(crate) regular: FontFace,
    pub(crate) bold: FontFace,
}

/// An sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Color {
    pub(crate) r: u8,
    pub(crate) g: u8,
    pub(crate) b: u8,
}

/// Horizontal alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

/// A resolved text style.
#[derive(Debug, Clone)]
pub(crate) struct TextStyle {
    /// Index in [`Theme::fonts`].
    pub(crate) font: usize,
    pub(crate) size: FontSize,
    /// Set everything in the bold face.
    pub(crate) bold: bool,
    pub(crate) color: Color,
    /// Distance from one baseline to the next.
    pub(crate) line_height: Length,
    /// Distance from the top of a text box to its first baseline, in
    /// thousandths of an em; `None` = the regular face's ascender.
    pub(crate) baseline_milli_em: Option<u32>,
}

/// Date, number and amount formats of one language.
#[derive(Debug, Clone)]
pub(crate) struct Formats {
    pub(crate) date: Vec<DatePiece>,
    pub(crate) decimal_separator: String,
    pub(crate) group_separator: String,
    pub(crate) amount: AmountFormat,
    pub(crate) quantity: NumberFormat,
    pub(crate) rate: NumberFormat,
    pub(crate) currencies: BTreeMap<String, String>,
    /// Unit as written (lower case) → printed unit.
    pub(crate) units: BTreeMap<String, String>,
    pub(crate) period: Vec<PeriodPiece>,
    /// Leading group lengths and separator of the printed document number.
    pub(crate) document_number: Option<DocumentNumberFormat>,
}

/// How a document number of digits is grouped for print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocumentNumberFormat {
    pub(crate) groups: Vec<usize>,
    pub(crate) separator: String,
}

/// One piece of a date pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DatePiece {
    Day2,
    Day,
    Month2,
    Month,
    Year4,
    Year2,
    Text(String),
}

/// One piece of a period pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PeriodPiece {
    Start,
    End,
    Text(String),
}

/// How amounts are printed.
#[derive(Debug, Clone)]
pub(crate) struct AmountFormat {
    pub(crate) pattern: Vec<AmountPiece>,
    pub(crate) number: NumberFormat,
    /// More fraction digits than this is an error, never a rounding.
    pub(crate) max_fraction_digits: Option<u8>,
}

/// One piece of an amount pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AmountPiece {
    Number,
    Symbol,
    Code,
    Text(String),
}

/// Grouping and zero padding of a number. Padding a fraction with zeros
/// changes no value; nothing is ever rounded.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NumberFormat {
    pub(crate) group: bool,
    pub(crate) min_fraction_digits: u8,
}

/// A decoded asset.
#[derive(Debug, Clone)]
pub(crate) enum Asset {
    Raster(RasterImage),
    Vector(VectorGraphic),
}

/// A rectangle in page coordinates (top-left origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) x: Length,
    pub(crate) y: Length,
    pub(crate) w: Length,
    pub(crate) h: Length,
}

/// "Start no higher than `gap` below the bottom of element `below`."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Anchor {
    /// Index of an earlier element.
    pub(crate) below: usize,
    pub(crate) gap: Length,
}

/// A positioned element.
#[derive(Debug, Clone)]
pub(crate) struct Element {
    pub(crate) id: String,
    pub(crate) frame: Frame,
    pub(crate) anchor: Option<Anchor>,
    /// The pages the element is on. The positions table is on every page
    /// that has rows ([`Pages::Flow`]); the totals are on the last page.
    pub(crate) pages: Pages,
    /// Only when the document has more than one page (page numbers).
    pub(crate) multi_page_only: bool,
    pub(crate) kind: ElementKind,
}

/// The pages an element is on (`docs/M6_PAGINATION.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pages {
    /// The first page only (the default).
    First,
    /// Every page but the first.
    Following,
    /// Every page.
    All,
    /// The end of the document: below the last row of the positions table,
    /// on the page where the table ends, or on a page of its own. Laid out
    /// as one group with the other `Last` elements; may grow beyond its `h`.
    Last,
    /// The positions table: on every page it has rows on.
    Flow,
}

/// What an element shows.
#[derive(Debug, Clone)]
pub(crate) enum ElementKind {
    Text {
        style: usize,
        align: Align,
        content: TextContent,
        /// Shrink the style down to this size if the text does not fit.
        min_size: Option<FontSize>,
    },
    Address {
        style: usize,
        align: Align,
        role: PartyRole,
        blank_line_before_locality: bool,
    },
    Fields {
        style: usize,
        label_style: usize,
        gap: Length,
        rows: Vec<(Template, Template)>,
    },
    RichText {
        style: usize,
        align: Align,
        source: RichSource,
    },
    Image {
        asset: usize,
        fit: Fit,
    },
    Rect {
        fill: Option<Color>,
        stroke: Option<(Color, Length)>,
    },
    Line {
        color: Color,
        width: Length,
    },
    Columns(Columns),
    PositionsTable(Table),
    Totals(Totals),
}

/// The content of a text element.
#[derive(Debug, Clone)]
pub(crate) enum TextContent {
    /// One template per line; a line whose fields are all empty is left out.
    Lines(Vec<Template>),
    /// Parts joined with the separator; empty parts are left out.
    Parts {
        parts: Vec<Template>,
        separator: String,
        /// Laid out instead when `parts` do not fit (same separator).
        fallback: Option<Vec<Template>>,
    },
}

/// Which free text a rich-text element shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RichSource {
    Introduction,
    Closing,
    Additional,
}

/// How an image fills its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Scaled to fit, aspect ratio kept, centred.
    Contain,
    /// Stretched to the box.
    Fill,
}

/// Footer-style columns.
#[derive(Debug, Clone)]
pub(crate) struct Columns {
    pub(crate) style: usize,
    pub(crate) spread: bool,
    pub(crate) label_gap: Length,
    pub(crate) keep_space: bool,
    pub(crate) columns: Vec<Column>,
}

/// One column of a [`Columns`] element.
#[derive(Debug, Clone)]
pub(crate) struct Column {
    /// For fixed columns: left edge and width.
    pub(crate) x: Length,
    pub(crate) w: Length,
    pub(crate) y_offset: Length,
    pub(crate) min_width_text: Option<Template>,
    pub(crate) entries: Vec<Entry>,
}

/// One entry of a column.
#[derive(Debug, Clone)]
pub(crate) enum Entry {
    /// A label in the column's label column and a value at the shared tab stop.
    Labeled {
        label: Template,
        value: Template,
        style: usize,
    },
    /// Plain text; `wrap` text is wrapped to the column and never widens it.
    Text {
        text: Template,
        style: usize,
        wrap: bool,
    },
}

/// The positions table.
#[derive(Debug, Clone)]
pub(crate) struct Table {
    /// The main style: its first baseline is shared by every column.
    pub(crate) style: usize,
    pub(crate) row_min_height: Length,
    /// The preferred gap between rows.
    pub(crate) row_gap: Length,
    /// The range the gap may shrink to (to fit the end of the document)
    /// and grow to (on pages the table continues from).
    pub(crate) row_gap_min: Length,
    pub(crate) row_gap_max: Length,
    pub(crate) header: Option<TableHeader>,
    /// `y` and `h` of the table on following pages (same `x` and `w`).
    pub(crate) following: (Length, Length),
    pub(crate) columns: Vec<TableColumn>,
}

/// The header row of the positions table.
#[derive(Debug, Clone)]
pub(crate) struct TableHeader {
    pub(crate) style: usize,
    pub(crate) height: Length,
    /// One template per column (same order as the columns), or none.
    pub(crate) cells: Vec<Option<Template>>,
    /// Repeated on every page the table continues on.
    pub(crate) repeat: bool,
    pub(crate) background: Option<Color>,
    pub(crate) gap_after: Length,
}

/// One column of the positions table.
#[derive(Debug, Clone)]
pub(crate) struct TableColumn {
    pub(crate) id: String,
    /// Relative to the table's left edge.
    pub(crate) x: Length,
    pub(crate) w: Length,
    pub(crate) padding_left: Length,
    pub(crate) padding_right: Length,
    pub(crate) align: Align,
    pub(crate) blocks: Vec<Block>,
}

/// A stacked text block of a table cell.
#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub(crate) text: Template,
    pub(crate) style: usize,
    pub(crate) gap_before: Length,
}

/// The totals block.
#[derive(Debug, Clone)]
pub(crate) struct Totals {
    pub(crate) style: usize,
    pub(crate) row_styles: BTreeMap<TotalsRow, usize>,
    pub(crate) background: Option<Color>,
    pub(crate) padding: [Length; 4],
    pub(crate) row_spacing: Length,
    pub(crate) row_height: Length,
    pub(crate) separator: Option<Separator>,
    pub(crate) rows: Vec<TotalsRow>,
    pub(crate) labels: BTreeMap<TotalsRow, Template>,
    pub(crate) vat_note: Option<VatNote>,
}

/// A note under VAT rows (e.g. the exemption reason), across the inner
/// width, shown when its fields are not all empty.
#[derive(Debug, Clone)]
pub(crate) struct VatNote {
    pub(crate) text: Template,
    pub(crate) style: usize,
    pub(crate) gap_before: Length,
}

/// A row kind of the totals block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum TotalsRow {
    NetTotal,
    Adjustments,
    Vat,
    Separator,
    GrossTotal,
    PaidAmount,
    AmountDue,
}

impl TotalsRow {
    pub(crate) const ALL: [(&'static str, Self); 7] = [
        ("net_total", Self::NetTotal),
        ("adjustments", Self::Adjustments),
        ("vat", Self::Vat),
        ("separator", Self::Separator),
        ("gross_total", Self::GrossTotal),
        ("paid_amount", Self::PaidAmount),
        ("amount_due", Self::AmountDue),
    ];

    pub(crate) fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, row)| *row == self)
            .map_or("?", |(name, _)| name)
    }
}

/// The rule between the VAT rows and the gross total.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Separator {
    pub(crate) color: Color,
    pub(crate) width: Length,
    pub(crate) gap_before: Length,
    pub(crate) gap_after: Length,
}

/// Something about a theme that does not stop it from being used.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ThemeWarning {
    /// A PNG asset carries colour information that is ignored: its samples
    /// are printed as sRGB (tracked limitation L2). Convert the image to
    /// sRGB before using it, or colours may shift.
    ColorProfileIgnored {
        /// The asset path from `theme.json`.
        asset: String,
        /// The chunks that are ignored: `iCCP`, `gAMA`, `cHRM`.
        chunks: Vec<&'static str>,
    },
}

impl fmt::Display for ThemeWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ColorProfileIgnored { asset, chunks } => write!(
                f,
                "{asset}: colour information ({}) is ignored, the image is printed as sRGB; \
                 convert it to sRGB to be sure its colours are right",
                chunks.join(", ")
            ),
        }
    }
}

/// Why a theme could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ThemeError {
    /// A file could not be read.
    Io {
        /// The file.
        path: String,
        /// The system's message.
        message: String,
    },
    /// `theme.json` is not valid JSON or does not have the expected shape.
    Json {
        /// The parser's message.
        message: String,
        /// Line (1-based), 0 if unknown.
        line: usize,
        /// Column (1-based), 0 if unknown.
        column: usize,
    },
    /// `theme.json` has a field the format does not define (a typo would
    /// otherwise silently do nothing).
    UnknownField {
        /// The field.
        field: String,
        /// Line (1-based), 0 if unknown.
        line: usize,
        /// Column (1-based), 0 if unknown.
        column: usize,
    },
    /// Not a theme file, or a format version this version cannot read.
    UnsupportedFormat {
        /// What was found.
        found: String,
    },
    /// A path is absolute, contains `..`, or leads out of the theme folder.
    PathEscape {
        /// The path as written.
        path: String,
    },
    /// A file named in `theme.json` does not exist.
    MissingFile {
        /// The path as written.
        path: String,
    },
    /// A font file is in neither the theme folder nor a font folder of the
    /// options. The theme describes the font; the user supplies the file.
    MissingFont {
        /// The font role.
        role: String,
        /// The path as written.
        path: String,
    },
    /// A font file cannot be used (unreadable, not embeddable, variable, …).
    Font {
        /// The path as written.
        path: String,
        /// Why.
        error: FontError,
    },
    /// A PNG asset cannot be decoded.
    Image {
        /// The path as written.
        path: String,
        /// Why.
        error: ImageError,
    },
    /// An SVG asset is unreadable or uses an unsupported feature.
    Svg {
        /// The path as written.
        path: String,
        /// Why.
        error: SvgError,
    },
    /// A template names a field that is not in the catalogue, or one that
    /// does not exist where it is used (`position.*` outside the table).
    UnknownBinding {
        /// Where, e.g. `` element `return_line` ``.
        location: String,
        /// The binding as written.
        binding: String,
        /// Why it is not allowed.
        reason: String,
    },
    /// A name refers to nothing: a style, colour, font role, label,
    /// element or column.
    UnknownReference {
        /// Where.
        location: String,
        /// What kind of thing, e.g. `"style"`.
        kind: &'static str,
        /// The name.
        name: String,
    },
    /// A value is out of range or malformed.
    InvalidValue {
        /// Where, e.g. `` element `logo`, field `w` ``.
        location: String,
        /// What is wrong.
        message: String,
    },
    /// An element lies partly outside the page.
    OutsidePage {
        /// The element.
        element: String,
    },
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "cannot read {path}: {message}"),
            Self::Json {
                message,
                line,
                column,
            } => write!(f, "theme.json line {line}, column {column}: {message}"),
            Self::UnknownField {
                field,
                line,
                column,
            } => write!(
                f,
                "theme.json line {line}, column {column}: unknown field `{field}`"
            ),
            Self::UnsupportedFormat { found } => write!(
                f,
                "not an InvoiceComposer theme of format version {THEME_FORMAT_VERSION}: {found}"
            ),
            Self::PathEscape { path } => write!(
                f,
                "path `{path}` must stay inside the theme folder (relative, without `..`)"
            ),
            Self::MissingFile { path } => write!(f, "file `{path}` does not exist"),
            Self::MissingFont { role, path } => write!(
                f,
                "font `{path}` of role `{role}` is missing: add your licensed copy to the theme's fonts folder or a font folder"
            ),
            Self::Font { path, error } => write!(f, "font `{path}`: {error}"),
            Self::Image { path, error } => write!(f, "image `{path}`: {error}"),
            Self::Svg { path, error } => write!(f, "SVG `{path}`: {error}"),
            Self::UnknownBinding {
                location,
                binding,
                reason,
            } => write!(f, "{location}: `{{{binding}}}` {reason}"),
            Self::UnknownReference {
                location,
                kind,
                name,
            } => write!(f, "{location}: unknown {kind} `{name}`"),
            Self::InvalidValue { location, message } => write!(f, "{location}: {message}"),
            Self::OutsidePage { element } => {
                write!(f, "element `{element}` lies partly outside the page")
            }
        }
    }
}

impl std::error::Error for ThemeError {}

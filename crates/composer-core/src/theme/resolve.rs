//! From the JSON form ([`super::schema`]) to a checked [`Theme`].

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use super::spec::{self as schema, AlignSpec, KindSpec, ThemeSpec as ThemeFile};
use super::template::{Context, Field, PartyRole, Piece, Template, TemplateError, is_key_byte};
use super::{
    Align, Anchor, Asset, Block, Color, Column, Columns, DocumentNumberFormat, Element,
    ElementKind, Entry, Fit, FontRole, Frame, MAX_FILE_BYTES, MAX_THEME_JSON_BYTES, Note, PageSize,
    PageTotal, Pages, Picture, PictureError, RichSource, Separator, THEME_FORMAT,
    THEME_FORMAT_VERSION, Table, TableColumn, TableHeader, TextContent, TextStyle, Theme,
    ThemeError, ThemeOptions, ThemeWarning, Totals, TotalsRow, VectorGraphic,
};
use crate::geometry::Length;
use crate::model::v1::{Label, TotalRole};
use crate::text::{FontFace, FontSize};

/// Largest length accepted anywhere, in millimetres.
const MAX_MM: f64 = 10_000.0;

/// Where the resolver reads the files a theme names.
pub(super) trait FileSource {
    /// An asset, by its path as written.
    fn read(&self, written: &str) -> Result<Vec<u8>, ThemeError>;
    /// A font file of `role`, by its path as written.
    fn read_font(&self, role: &str, written: &str) -> Result<Vec<u8>, ThemeError>;
}

/// The files of a theme folder.
pub(super) struct FolderFiles {
    root: PathBuf,
    font_dirs: Vec<PathBuf>,
}

impl FolderFiles {
    pub(super) fn new(folder: &Path, options: &ThemeOptions) -> Result<Self, ThemeError> {
        let root = folder.canonicalize().map_err(|error| ThemeError::Io {
            path: folder.display().to_string(),
            message: error.to_string(),
        })?;
        Ok(Self {
            root,
            font_dirs: options.font_dirs.clone(),
        })
    }

    pub(super) fn read_json(&self) -> Result<String, ThemeError> {
        let path = self.root.join("theme.json");
        let bytes = read_limited(&path, "theme.json", MAX_THEME_JSON_BYTES as u64)?;
        String::from_utf8(bytes).map_err(|_| ThemeError::Json {
            message: "theme.json is not UTF-8 text".into(),
            line: 0,
            column: 0,
        })
    }

    /// The file a relative path names, checked to stay inside the folder.
    pub(super) fn locate(&self, written: &str) -> Result<Option<PathBuf>, ThemeError> {
        let relative = safe_relative(written)?;
        let path = self.root.join(relative);
        if !path.exists() {
            return Ok(None);
        }
        let canonical = path.canonicalize().map_err(|error| ThemeError::Io {
            path: written.to_owned(),
            message: error.to_string(),
        })?;
        if !canonical.starts_with(&self.root) {
            return Err(ThemeError::PathEscape {
                path: written.to_owned(),
            });
        }
        Ok(Some(canonical))
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }
}

impl FileSource for FolderFiles {
    fn read(&self, written: &str) -> Result<Vec<u8>, ThemeError> {
        match self.locate(written)? {
            Some(path) => read_limited(&path, written, MAX_FILE_BYTES),
            None => Err(ThemeError::MissingFile {
                path: written.to_owned(),
            }),
        }
    }

    fn read_font(&self, role: &str, written: &str) -> Result<Vec<u8>, ThemeError> {
        if let Some(path) = self.locate(written)? {
            return read_limited(&path, written, MAX_FILE_BYTES);
        }
        read_from_font_dirs(&self.font_dirs, role, written)
    }
}

/// A font file the theme does not contain, by its file name, from the
/// first of `font_dirs` that has it.
pub(super) fn read_from_font_dirs(
    font_dirs: &[PathBuf],
    role: &str,
    written: &str,
) -> Result<Vec<u8>, ThemeError> {
    if let Some(name) = Path::new(written).file_name() {
        for folder in font_dirs {
            let candidate = folder.join(name);
            if candidate.is_file() {
                return read_limited(&candidate, written, MAX_FILE_BYTES);
            }
        }
    }
    Err(ThemeError::MissingFont {
        role: role.to_owned(),
        path: written.to_owned(),
    })
}

pub(super) fn read_limited(path: &Path, written: &str, limit: u64) -> Result<Vec<u8>, ThemeError> {
    let io = |error: std::io::Error| ThemeError::Io {
        path: written.to_owned(),
        message: error.to_string(),
    };
    let file = fs::File::open(path).map_err(io)?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(io)?;
    if bytes.len() as u64 > limit {
        return Err(ThemeError::InvalidValue {
            location: format!("file `{written}`"),
            message: format!("larger than {limit} bytes"),
        });
    }
    Ok(bytes)
}

/// A path relative to the theme folder: only plain components, `/` as the
/// separator, no `..`, no root, no drive.
pub(super) fn safe_relative(written: &str) -> Result<PathBuf, ThemeError> {
    let escape = || ThemeError::PathEscape {
        path: written.to_owned(),
    };
    if written.is_empty() || written.contains('\\') || written.contains(':') {
        return Err(escape());
    }
    let mut path = PathBuf::new();
    for component in Path::new(written).components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            _ => return Err(escape()),
        }
    }
    if path.as_os_str().is_empty() {
        return Err(escape());
    }
    Ok(path)
}

/// Checks a `theme.json` without opening the files it names.
pub(super) fn check_json(json: &str) -> Result<(), ThemeError> {
    let file = parse(json)?;
    Resolver::new(&file, None)?.run(&file).map(|_| ())
}

/// Resolves a theme with its files.
pub(super) fn resolve(file: &ThemeFile, files: &dyn FileSource) -> Result<Theme, ThemeError> {
    Resolver::new(file, Some(files))?.run(file)
}

pub(super) fn parse(json: &str) -> Result<ThemeFile, ThemeError> {
    if json.len() > MAX_THEME_JSON_BYTES {
        return Err(ThemeError::Json {
            message: format!("larger than {MAX_THEME_JSON_BYTES} bytes"),
            line: 0,
            column: 0,
        });
    }
    // The header first, so a file of another kind or version gets a clear
    // error instead of a list of unknown fields.
    let header: serde_json::Value = serde_json::from_str(json).map_err(json_error)?;
    let format = header.get("format").and_then(serde_json::Value::as_str);
    let version = header
        .get("format_version")
        .and_then(serde_json::Value::as_u64);
    if format != Some(THEME_FORMAT) {
        return Err(ThemeError::UnsupportedFormat {
            found: format!("format {:?}", format.unwrap_or("(missing)")),
        });
    }
    if version != Some(u64::from(THEME_FORMAT_VERSION)) {
        return Err(ThemeError::UnsupportedFormat {
            found: format!(
                "format_version {}",
                header
                    .get("format_version")
                    .map_or_else(|| "(missing)".to_owned(), ToString::to_string)
            ),
        });
    }
    serde_json::from_str(json).map_err(json_error)
}

fn json_error(error: serde_json::Error) -> ThemeError {
    let message = error.to_string();
    let (line, column) = (error.line(), error.column());
    // serde: "unknown field `x`, expected one of …" (possibly after an
    // "element `id`: " prefix and before " at line …").
    if let Some(start) = message.find("unknown field `") {
        let rest = &message[start + "unknown field `".len()..];
        if let Some(end) = rest.find('`') {
            return ThemeError::UnknownField {
                field: rest[..end].to_owned(),
                line,
                column,
            };
        }
    }
    let message = match message.rfind(" at line ") {
        Some(index) => message[..index].to_owned(),
        None => message,
    };
    ThemeError::Json {
        message,
        line,
        column,
    }
}

fn invalid(location: impl Into<String>, message: impl Into<String>) -> ThemeError {
    ThemeError::InvalidValue {
        location: location.into(),
        message: message.into(),
    }
}

fn unknown(location: &str, kind: &'static str, name: &str) -> ThemeError {
    ThemeError::UnknownReference {
        location: location.to_owned(),
        kind,
        name: name.to_owned(),
    }
}

/// Millimetres → micrometres, exact (at most three decimals).
fn mm(value: f64, location: &str, field: &str, signed: bool) -> Result<Length, ThemeError> {
    let at = || format!("{location}, `{field}`");
    if !value.is_finite() || value.abs() > MAX_MM || (!signed && value < 0.0) {
        return Err(invalid(
            at(),
            format!(
                "{value} mm is out of range ({}…{MAX_MM})",
                if signed { -MAX_MM } else { 0.0 }
            ),
        ));
    }
    let scaled = value * 1000.0;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 1e-6 {
        return Err(invalid(
            at(),
            format!("{value} has more than three decimals (the grid is 1/1000 mm)"),
        ));
    }
    // In range: |rounded| ≤ 10 000 000.
    Ok(Length::from_um(rounded as i32))
}

/// A decimal with at most three decimals in `range`, as thousandths.
fn thousandths(
    value: f64,
    min: f64,
    max: f64,
    location: &str,
    field: &str,
) -> Result<u32, ThemeError> {
    let at = || format!("{location}, `{field}`");
    if !value.is_finite() || value < min || value > max {
        return Err(invalid(
            at(),
            format!("{value} is out of range ({min}…{max})"),
        ));
    }
    let scaled = value * 1000.0;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 1e-6 {
        return Err(invalid(
            at(),
            format!("{value} has more than three decimals"),
        ));
    }
    Ok(rounded as u32)
}

/// A width in points → micrometres (1 pt = 25.4/72 mm), rounded to the grid.
fn pt_width(value: f64, location: &str, field: &str) -> Result<Length, ThemeError> {
    let millipoints = thousandths(value, 0.0, 100.0, location, field)?;
    let um = (i64::from(millipoints) * 25_400 * 2 + 72_000) / (72_000 * 2);
    Ok(Length::from_um(um as i32))
}

fn parse_color(text: &str) -> Option<Color> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Color {
        r: channel(0)?,
        g: channel(2)?,
        b: channel(4)?,
    })
}

fn align(spec: AlignSpec) -> Align {
    match spec {
        AlignSpec::Left => Align::Left,
        AlignSpec::Center => Align::Center,
        AlignSpec::Right => Align::Right,
    }
}

fn check_key(key: &str, location: &str, what: &str) -> Result<(), ThemeError> {
    if key.is_empty() || key.len() > 64 || !key.bytes().all(is_key_byte) {
        return Err(invalid(
            location,
            format!("{what} `{key}` must be 1–64 of a-z, 0-9, `_`, `-`"),
        ));
    }
    Ok(())
}

struct Resolver<'f> {
    files: Option<&'f dyn FileSource>,
    colors: BTreeMap<String, Color>,
    font_roles: BTreeMap<String, usize>,
    fonts: Vec<FontRole>,
    styles: BTreeMap<String, usize>,
    style_list: Vec<TextStyle>,
    assets: Vec<Asset>,
    asset_paths: BTreeMap<String, usize>,
    warnings: Vec<ThemeWarning>,
}

impl<'f> Resolver<'f> {
    fn new(file: &ThemeFile, files: Option<&'f dyn FileSource>) -> Result<Self, ThemeError> {
        let mut resolver = Self {
            files,
            colors: BTreeMap::new(),
            font_roles: BTreeMap::new(),
            fonts: Vec::new(),
            styles: BTreeMap::new(),
            style_list: Vec::new(),
            assets: Vec::new(),
            asset_paths: BTreeMap::new(),
            warnings: Vec::new(),
        };
        for (name, value) in &file.colors {
            check_key(name, "colors", "colour name")?;
            let color = parse_color(value).ok_or_else(|| {
                invalid(
                    format!("colour `{name}`"),
                    format!("`{value}` is not an sRGB colour `#RRGGBB`"),
                )
            })?;
            resolver.colors.insert(name.clone(), color);
        }
        for (index, (role, spec)) in file.fonts.iter().enumerate() {
            check_key(role, "fonts", "font role")?;
            resolver.font_roles.insert(role.clone(), index);
            if let Some(files) = files {
                let load = |written: &str| -> Result<FontFace, ThemeError> {
                    let bytes = files.read_font(role, written)?;
                    FontFace::from_bytes(bytes).map_err(|error| ThemeError::Font {
                        path: written.to_owned(),
                        error,
                    })
                };
                resolver.fonts.push(FontRole {
                    regular: load(&spec.regular)?,
                    bold: load(&spec.bold)?,
                });
            } else {
                safe_relative(&spec.regular)?;
                safe_relative(&spec.bold)?;
            }
        }
        for (name, spec) in &file.text_styles {
            check_key(name, "text_styles", "style name")?;
            let location = format!("text style `{name}`");
            let font = *resolver
                .font_roles
                .get(&spec.font)
                .ok_or_else(|| unknown(&location, "font role", &spec.font))?;
            let size =
                FontSize::from_millipoints(thousandths(spec.size, 1.0, 500.0, &location, "size")?);
            let color = match &spec.color {
                Some(color) => resolver.color(color, &location)?,
                None => Color { r: 0, g: 0, b: 0 },
            };
            let line_height = match spec.line_height {
                Some(value) => mm(value, &location, "line_height", false)?,
                // 1.2 em: millipoints × 1.2 × 25.4/72 µm/pt, rounded.
                None => Length::from_um(
                    ((u64::from(size.millipoints()) * 12 * 25_400 * 2 + 720_000) / (720_000 * 2))
                        as i32,
                ),
            };
            let baseline_milli_em = spec
                .baseline
                .map(|value| thousandths(value, 0.0, 2.0, &location, "baseline"))
                .transpose()?;
            resolver
                .styles
                .insert(name.clone(), resolver.style_list.len());
            resolver.style_list.push(TextStyle {
                font,
                size,
                bold: spec.bold,
                color,
                line_height,
                baseline_milli_em,
            });
        }
        Ok(resolver)
    }

    fn color(&self, name: &str, location: &str) -> Result<Color, ThemeError> {
        if name.starts_with('#') {
            return parse_color(name).ok_or_else(|| {
                invalid(
                    location,
                    format!("`{name}` is not an sRGB colour `#RRGGBB`"),
                )
            });
        }
        self.colors
            .get(name)
            .copied()
            .ok_or_else(|| unknown(location, "colour", name))
    }

    fn style(&self, name: &str, location: &str) -> Result<usize, ThemeError> {
        self.styles
            .get(name)
            .copied()
            .ok_or_else(|| unknown(location, "style", name))
    }

    /// Parses a template used in `context`.
    fn template(text: &str, context: Context, location: &str) -> Result<Template, ThemeError> {
        Template::parse(text, context).map_err(|error| template_error(error, location))
    }

    fn asset(&mut self, written: &str, location: &str) -> Result<usize, ThemeError> {
        if let Some(&index) = self.asset_paths.get(written) {
            return Ok(index);
        }
        safe_relative(written)?;
        let lower = written.to_ascii_lowercase();
        let is_svg = lower.ends_with(".svg");
        if !is_svg && !lower.ends_with(".png") {
            return Err(invalid(
                location,
                format!("asset `{written}` must be an .svg or .png file"),
            ));
        }
        let asset = match self.files {
            None => Asset::Vector(VectorGraphic {
                width: 1.0,
                height: 1.0,
                parts: Vec::new(),
            }),
            Some(files) => {
                let bytes = files.read(written)?;
                let decoded = if is_svg {
                    Asset::svg(&bytes)
                } else {
                    Asset::png(&bytes)
                };
                let (asset, chunks) = decoded.map_err(|error| {
                    let path = written.to_owned();
                    match error {
                        PictureError::Png(error) => ThemeError::Image { path, error },
                        PictureError::Svg(error) => ThemeError::Svg { path, error },
                    }
                })?;
                if !chunks.is_empty() {
                    self.warnings.push(ThemeWarning::ColorProfileIgnored {
                        asset: written.to_owned(),
                        chunks,
                    });
                }
                asset
            }
        };
        let index = self.assets.len();
        self.assets.push(asset);
        self.asset_paths.insert(written.to_owned(), index);
        Ok(index)
    }

    fn run(mut self, file: &ThemeFile) -> Result<Theme, ThemeError> {
        if file.id.trim().is_empty() || file.id.len() > 128 {
            return Err(invalid("id", "must be 1–128 characters"));
        }
        if file.name.trim().is_empty() || file.name.len() > 128 {
            return Err(invalid("name", "must be 1–128 characters"));
        }
        let page = match file.page.size.as_str() {
            "A4" => PageSize {
                width: Length::from_um(210_000),
                height: Length::from_um(297_000),
                flow_bottom: Length::from_um(297_000),
            },
            other => {
                return Err(invalid(
                    "page, `size`",
                    format!("`{other}` is not supported (v1: \"A4\")"),
                ));
            }
        };
        let mut page = page;
        if let Some(bottom) = file.page.flow_bottom {
            let bottom = mm(bottom, "page", "flow_bottom", false)?;
            if bottom.um() > page.height.um() || bottom.um() <= 0 {
                return Err(invalid(
                    "page, `flow_bottom`",
                    "must lie on the page, below its top edge",
                ));
            }
            page.flow_bottom = bottom;
        }
        let document_number = file
            .document_number
            .as_ref()
            .map(document_number)
            .transpose()?;
        let mut elements: Vec<Element> = Vec::new();
        let mut ids = BTreeMap::new();
        let (mut tables, mut totals) = (0, 0);
        for spec in &file.elements {
            let location = format!("element `{}`", spec.id);
            check_key(&spec.id, &location, "element id")?;
            if ids.insert(spec.id.clone(), elements.len()).is_some() {
                return Err(invalid(&location, "the id is used twice"));
            }
            let mut element = self.element(&spec.id, &spec.kind, &location, &ids)?;
            Self::pages(&mut element, spec, &elements, &location)?;
            if element.pages == Pages::Last
                && element.frame.y.um().saturating_add(element.frame.h.um()) > page.flow_bottom.um()
            {
                return Err(invalid(
                    &location,
                    "an element on the last page must end above `page.flow_bottom`",
                ));
            }
            match element.kind {
                ElementKind::PositionsTable(_) => tables += 1,
                ElementKind::Totals(_) => totals += 1,
                _ => {}
            }
            let frame = element.frame;
            let right = i64::from(frame.x.um()) + i64::from(frame.w.um());
            let bottom = i64::from(frame.y.um()) + i64::from(frame.h.um());
            if right > i64::from(page.width.um()) || bottom > i64::from(page.height.um()) {
                return Err(ThemeError::OutsidePage {
                    element: spec.id.clone(),
                });
            }
            elements.push(element);
        }
        if tables != 1 {
            return Err(invalid(
                "elements",
                format!("need exactly one `positions_table`, found {tables}"),
            ));
        }
        if totals != 1 {
            return Err(invalid(
                "elements",
                format!("need exactly one `totals`, found {totals}"),
            ));
        }
        Ok(Theme {
            id: file.id.clone(),
            name: file.name.clone(),
            description: file.description.clone(),
            page,
            fonts: self.fonts,
            styles: self.style_list,
            labels: elements.iter().flat_map(labels).collect(),
            document_number,
            assets: self.assets,
            elements,
            warnings: self.warnings,
        })
    }

    #[allow(clippy::too_many_lines)]
    fn element(
        &mut self,
        id: &str,
        kind: &KindSpec,
        location: &str,
        ids: &BTreeMap<String, usize>,
    ) -> Result<Element, ThemeError> {
        let frame = |x: f64, y: f64, w: f64, h: f64| -> Result<Frame, ThemeError> {
            Ok(Frame {
                x: mm(x, location, "x", false)?,
                y: mm(y, location, "y", false)?,
                w: mm(w, location, "w", false)?,
                h: mm(h, location, "h", false)?,
            })
        };
        let anchor = |spec: &Option<schema::AnchorSpec>| -> Result<Option<Anchor>, ThemeError> {
            let Some(spec) = spec else { return Ok(None) };
            let below = *ids
                .get(&spec.below)
                .filter(|&&index| index + 1 < ids.len())
                .ok_or_else(|| {
                    invalid(
                        format!("{location}, `anchor`"),
                        format!("`{}` is not an element before `{id}`", spec.below),
                    )
                })?;
            Ok(Some(Anchor {
                below,
                gap: mm(spec.gap, location, "anchor.gap", false)?,
            }))
        };
        let doc = Context::Document;
        let (frame, anchor, kind) = match kind {
            KindSpec::Text {
                x,
                y,
                w,
                h,
                style,
                align: a,
                text,
                parts,
                separator,
                fallback_parts,
                min_size,
                anchor: an,
            } => {
                let style = self.style(style, location)?;
                let min_size = match min_size {
                    None => None,
                    Some(value) => {
                        let size = self.style_list[style].size.millipoints();
                        let max = f64::from(size) / 1000.0;
                        let min = thousandths(*value, 1.0, max, location, "min_size")?;
                        (min < size).then(|| FontSize::from_millipoints(min))
                    }
                };
                let content = match (text, parts) {
                    (Some(text), None) => {
                        if separator.is_some() {
                            return Err(invalid(location, "`separator` needs `parts`"));
                        }
                        if fallback_parts.is_some() {
                            return Err(invalid(location, "`fallback_parts` needs `parts`"));
                        }
                        TextContent::Lines(Self::template(text, doc, location)?.lines())
                    }
                    (None, Some(parts)) => TextContent::Parts {
                        parts: parts
                            .iter()
                            .map(|part| Self::template(part, doc, location))
                            .collect::<Result<_, _>>()?,
                        separator: separator.clone().unwrap_or_else(|| " ".into()),
                        fallback: fallback_parts
                            .as_ref()
                            .map(|parts| {
                                parts
                                    .iter()
                                    .map(|part| Self::template(part, doc, location))
                                    .collect::<Result<_, _>>()
                            })
                            .transpose()?,
                    },
                    _ => {
                        return Err(invalid(location, "needs either `text` or `parts`"));
                    }
                };
                (
                    frame(*x, *y, *w, *h)?,
                    anchor(an)?,
                    ElementKind::Text {
                        style,
                        align: align(*a),
                        content,
                        min_size,
                    },
                )
            }
            KindSpec::Heading {
                x,
                y,
                w,
                h,
                style,
                align: a,
                anchor: an,
            } => (
                frame(*x, *y, *w, *h)?,
                anchor(an)?,
                ElementKind::Text {
                    style: self.style(style, location)?,
                    align: align(*a),
                    content: TextContent::Lines(vec![Template::field(
                        Field::DocumentTitle,
                        "document.title",
                    )]),
                    min_size: None,
                },
            ),
            KindSpec::Address {
                x,
                y,
                w,
                h,
                style,
                source,
                align: a,
                blank_line_before_locality,
                anchor: an,
            } => {
                let role = match source.as_str() {
                    "issuer" => PartyRole::Issuer,
                    "recipient" => PartyRole::Recipient,
                    "delivery" => PartyRole::Delivery,
                    other => {
                        return Err(invalid(
                            format!("{location}, `source`"),
                            format!("`{other}` is not `issuer`, `recipient` or `delivery`"),
                        ));
                    }
                };
                (
                    frame(*x, *y, *w, *h)?,
                    anchor(an)?,
                    ElementKind::Address {
                        style: self.style(style, location)?,
                        align: align(*a),
                        role,
                        blank_line_before_locality: *blank_line_before_locality,
                    },
                )
            }
            KindSpec::Fields {
                x,
                y,
                w,
                h,
                style,
                label_style,
                gap,
                rows,
                anchor: an,
            } => {
                let style = self.style(style, location)?;
                let label_style = match label_style {
                    Some(name) => self.style(name, location)?,
                    None => style,
                };
                let rows = rows
                    .iter()
                    .map(|row| {
                        Ok((
                            Self::template(&row.label, doc, location)?,
                            Self::template(&row.value, doc, location)?,
                        ))
                    })
                    .collect::<Result<_, ThemeError>>()?;
                (
                    frame(*x, *y, *w, *h)?,
                    anchor(an)?,
                    ElementKind::Fields {
                        style,
                        label_style,
                        gap: mm(*gap, location, "gap", false)?,
                        rows,
                    },
                )
            }
            KindSpec::RichText {
                x,
                y,
                w,
                h,
                style,
                source,
                align: a,
                anchor: an,
            } => {
                let source = match source.as_str() {
                    "introduction" => RichSource::Introduction,
                    "closing" => RichSource::Closing,
                    "additional" => RichSource::Additional,
                    other => {
                        return Err(invalid(
                            format!("{location}, `source`"),
                            format!("`{other}` is not `introduction`, `closing` or `additional`"),
                        ));
                    }
                };
                (
                    frame(*x, *y, *w, *h)?,
                    anchor(an)?,
                    ElementKind::RichText {
                        style: self.style(style, location)?,
                        align: align(*a),
                        source,
                    },
                )
            }
            KindSpec::Image {
                x,
                y,
                w,
                h,
                source,
                asset,
                fit,
                align: a,
                anchor: an,
            } => {
                let frame = frame(*x, *y, *w, *h)?;
                let picture = match (source, asset) {
                    (Some(schema::ImageSourceSpec::Logo), None) => Picture::Logo,
                    (Some(schema::ImageSourceSpec::SideImage), None) => Picture::SideImage,
                    (None, Some(asset)) => Picture::Asset(self.asset(asset, location)?),
                    _ => {
                        return Err(invalid(location, "needs either `source` or `asset`"));
                    }
                };
                (
                    frame,
                    anchor(an)?,
                    ElementKind::Image {
                        picture,
                        fit: match fit {
                            schema::FitSpec::Contain => Fit::Contain,
                            schema::FitSpec::Fill => Fit::Fill,
                        },
                        align: align(a.unwrap_or(AlignSpec::Center)),
                    },
                )
            }
            KindSpec::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
                stroke_width_pt,
                anchor: an,
            } => {
                let fill = fill
                    .as_deref()
                    .map(|name| self.color(name, location))
                    .transpose()?;
                let stroke = match (stroke, stroke_width_pt) {
                    (Some(color), Some(width)) => Some((
                        self.color(color, location)?,
                        pt_width(*width, location, "stroke_width_pt")?,
                    )),
                    (None, None) => None,
                    _ => {
                        return Err(invalid(
                            location,
                            "`stroke` and `stroke_width_pt` go together",
                        ));
                    }
                };
                if fill.is_none() && stroke.is_none() {
                    return Err(invalid(location, "needs `fill` or `stroke`"));
                }
                (
                    frame(*x, *y, *w, *h)?,
                    anchor(an)?,
                    ElementKind::Rect { fill, stroke },
                )
            }
            KindSpec::Line {
                x,
                y,
                w,
                h,
                color,
                width_pt,
                anchor: an,
            } => (
                frame(*x, *y, *w, *h)?,
                anchor(an)?,
                ElementKind::Line {
                    color: self.color(color, location)?,
                    width: pt_width(*width_pt, location, "width_pt")?,
                },
            ),
            KindSpec::Columns {
                x,
                y,
                w,
                h,
                style,
                distribute,
                label_gap,
                empty_entries,
                columns,
                anchor: an,
            } => {
                let frame = frame(*x, *y, *w, *h)?;
                let style = self.style(style, location)?;
                let spread = matches!(distribute, schema::DistributeSpec::Spread);
                if columns.is_empty() {
                    return Err(invalid(location, "needs at least one column"));
                }
                let mut resolved = Vec::new();
                for (index, column) in columns.iter().enumerate() {
                    let at = format!("{location}, column {}", index + 1);
                    let (cx, cw) = match (spread, column.x, column.w) {
                        (true, None, None) => (Length::ZERO, Length::ZERO),
                        (false, Some(cx), Some(cw)) => {
                            let cx = mm(cx, &at, "x", false)?;
                            let cw = mm(cw, &at, "w", false)?;
                            if cx.um() + cw.um() > frame.w.um() {
                                return Err(invalid(&at, "lies outside the element"));
                            }
                            (cx, cw)
                        }
                        (true, ..) => {
                            return Err(invalid(&at, "spread columns take no `x` or `w`"));
                        }
                        (false, ..) => {
                            return Err(invalid(&at, "fixed columns need `x` and `w`"));
                        }
                    };
                    let mut entries = Vec::new();
                    for entry in &column.entries {
                        let entry_style = match &entry.style {
                            Some(name) => self.style(name, &at)?,
                            None => style,
                        };
                        entries.push(match (&entry.label, &entry.value, &entry.text) {
                            (Some(label), Some(value), None) if !entry.wrap => Entry::Labeled {
                                label: Self::template(label, doc, &at)?,
                                value: Self::template(value, doc, &at)?,
                                style: entry_style,
                            },
                            (None, None, Some(text)) => Entry::Text {
                                text: Self::template(text, doc, &at)?,
                                style: entry_style,
                                wrap: entry.wrap,
                            },
                            _ => {
                                return Err(invalid(
                                    &at,
                                    "an entry has `label` and `value`, or `text` (with optional `wrap`)",
                                ));
                            }
                        });
                    }
                    resolved.push(Column {
                        x: cx,
                        w: cw,
                        y_offset: mm(column.y_offset, &at, "y_offset", true)?,
                        min_width_text: column
                            .min_width_text
                            .as_deref()
                            .map(|text| Self::template(text, doc, &at))
                            .transpose()?,
                        entries,
                    });
                }
                (
                    frame,
                    anchor(an)?,
                    ElementKind::Columns(Columns {
                        style,
                        spread,
                        label_gap: mm(*label_gap, location, "label_gap", false)?,
                        keep_space: matches!(empty_entries, schema::EmptyEntriesSpec::KeepSpace),
                        columns: resolved,
                    }),
                )
            }
            KindSpec::PositionsTable {
                x,
                y,
                w,
                h,
                style,
                row_min_height,
                row_gap,
                row_gap_min,
                row_gap_max,
                header,
                following,
                columns,
                subtotal,
                carried_forward,
                anchor: an,
            } => {
                let frame = frame(*x, *y, *w, *h)?;
                let row_gap = mm(*row_gap, location, "row_gap", false)?;
                let row_gap_min = match row_gap_min {
                    Some(value) => mm(*value, location, "row_gap_min", false)?,
                    None => row_gap,
                };
                let row_gap_max = match row_gap_max {
                    Some(value) => mm(*value, location, "row_gap_max", false)?,
                    None => row_gap,
                };
                if row_gap_min.um() > row_gap.um() || row_gap_max.um() < row_gap.um() {
                    return Err(invalid(
                        location,
                        "needs `row_gap_min` ≤ `row_gap` ≤ `row_gap_max`",
                    ));
                }
                let following = match following {
                    None => (frame.y, frame.h),
                    Some(spec) => {
                        let at = format!("{location}, following");
                        let fy = mm(spec.y, &at, "y", false)?;
                        let fh = mm(spec.h, &at, "h", false)?;
                        if i64::from(fy.um()) + i64::from(fh.um()) > 297_000 {
                            return Err(ThemeError::OutsidePage {
                                element: id.to_owned(),
                            });
                        }
                        (fy, fh)
                    }
                };
                let style = self.style(style, location)?;
                if columns.is_empty() {
                    return Err(invalid(location, "needs at least one column"));
                }
                let mut resolved: Vec<TableColumn> = Vec::new();
                for column in columns {
                    let at = format!("{location}, column `{}`", column.id);
                    check_key(&column.id, &at, "column id")?;
                    if resolved.iter().any(|c| c.id == column.id) {
                        return Err(invalid(&at, "the id is used twice"));
                    }
                    let cx = mm(column.x, &at, "x", false)?;
                    let cw = mm(column.w, &at, "w", false)?;
                    let left = mm(column.padding_left, &at, "padding_left", false)?;
                    let right = mm(column.padding_right, &at, "padding_right", false)?;
                    if cx.um() + cw.um() > frame.w.um() {
                        return Err(invalid(&at, "lies outside the table"));
                    }
                    if left.um() + right.um() >= cw.um() {
                        return Err(invalid(&at, "the padding leaves no width"));
                    }
                    let column_style = match &column.style {
                        Some(name) => self.style(name, &at)?,
                        None => style,
                    };
                    let blocks = column
                        .cell
                        .iter()
                        .map(|block| {
                            Ok(Block {
                                text: Self::template(&block.text, Context::Position, &at)?,
                                style: match &block.style {
                                    Some(name) => self.style(name, &at)?,
                                    None => column_style,
                                },
                                gap_before: mm(block.gap_before, &at, "gap_before", false)?,
                            })
                        })
                        .collect::<Result<_, ThemeError>>()?;
                    resolved.push(TableColumn {
                        id: column.id.clone(),
                        x: cx,
                        w: cw,
                        padding_left: left,
                        padding_right: right,
                        align: align(column.align),
                        blocks,
                    });
                }
                let header = match header {
                    None => None,
                    Some(spec) => {
                        let at = format!("{location}, header");
                        for key in spec.cells.keys() {
                            if !resolved.iter().any(|c| &c.id == key) {
                                return Err(unknown(&at, "column", key));
                            }
                        }
                        Some(TableHeader {
                            style: self.style(&spec.style, &at)?,
                            height: mm(spec.height, &at, "height", false)?,
                            cells: resolved
                                .iter()
                                .map(|c| {
                                    spec.cells
                                        .get(&c.id)
                                        .map(|text| Self::template(text, doc, &at))
                                        .transpose()
                                })
                                .collect::<Result<_, _>>()?,
                            repeat: spec.repeat,
                            background: spec
                                .background
                                .as_deref()
                                .map(|name| self.color(name, &at))
                                .transpose()?,
                            gap_after: mm(spec.gap_after, &at, "gap_after", false)?,
                        })
                    }
                };
                let page_total = |spec: &Option<schema::PageTotalSpec>, name: &str| {
                    spec.as_ref()
                        .map(|spec| {
                            self.page_total(spec, &resolved, &format!("{location}, `{name}`"))
                        })
                        .transpose()
                };
                let subtotal = page_total(subtotal, "subtotal")?;
                let carried_forward = page_total(carried_forward, "carried_forward")?;
                (
                    frame,
                    anchor(an)?,
                    ElementKind::PositionsTable(Table {
                        style,
                        row_min_height: mm(*row_min_height, location, "row_min_height", false)?,
                        row_gap,
                        row_gap_min,
                        row_gap_max,
                        header,
                        following,
                        columns: resolved,
                        subtotal,
                        carried_forward,
                    }),
                )
            }
            KindSpec::Totals {
                x,
                y,
                w,
                h,
                style,
                styles,
                background,
                padding,
                row_spacing,
                row_height,
                separator,
                rows,
                note,
                anchor: an,
            } => {
                let frame = frame(*x, *y, *w, *h)?;
                let style = self.style(style, location)?;
                let row_named = |name: &str| {
                    TotalsRow::ALL
                        .iter()
                        .copied()
                        .find(|row| row.name() == name)
                };
                let mut order = Vec::new();
                for name in rows {
                    let row =
                        row_named(name).ok_or_else(|| unknown(location, "totals row", name))?;
                    if order.contains(&row) {
                        return Err(invalid(location, format!("row `{name}` is listed twice")));
                    }
                    order.push(row);
                }
                for required in [TotalRole::Net, TotalRole::Vat, TotalRole::Gross] {
                    if !order.contains(&TotalsRow::Lines(required)) {
                        return Err(invalid(
                            format!("{location}, `rows`"),
                            format!("must contain `{}`", required.name()),
                        ));
                    }
                }
                let separator = match separator {
                    Some(spec) => Some(Separator {
                        color: self.color(&spec.color, location)?,
                        width: pt_width(spec.width_pt, location, "separator.width_pt")?,
                        gap_before: mm(spec.gap_before, location, "separator.gap_before", false)?,
                        gap_after: mm(spec.gap_after, location, "separator.gap_after", false)?,
                    }),
                    None => None,
                };
                if order.contains(&TotalsRow::Separator) != separator.is_some() {
                    return Err(invalid(
                        location,
                        "the `separator` row and the `separator` settings go together",
                    ));
                }
                let mut row_styles = BTreeMap::new();
                for (name, style_name) in styles {
                    let row =
                        row_named(name).ok_or_else(|| unknown(location, "totals row", name))?;
                    row_styles.insert(row, self.style(style_name, location)?);
                }
                let padding = [
                    mm(padding.top, location, "padding.top", false)?,
                    mm(padding.right, location, "padding.right", false)?,
                    mm(padding.bottom, location, "padding.bottom", false)?,
                    mm(padding.left, location, "padding.left", false)?,
                ];
                if padding[1].um() + padding[3].um() >= frame.w.um() {
                    return Err(invalid(location, "the padding leaves no width"));
                }
                let note = match note {
                    Some(spec) => Some(Note {
                        style: self.style(&spec.style, location)?,
                        gap_before: mm(spec.gap_before, location, "note.gap_before", false)?,
                    }),
                    None => None,
                };
                (
                    frame,
                    anchor(an)?,
                    ElementKind::Totals(Totals {
                        style,
                        row_styles,
                        background: background
                            .as_deref()
                            .map(|name| self.color(name, location))
                            .transpose()?,
                        padding,
                        row_spacing: mm(*row_spacing, location, "row_spacing", false)?,
                        row_height: mm(*row_height, location, "row_height", false)?,
                        separator,
                        rows: order,
                        note,
                    }),
                )
            }
        };
        Ok(Element {
            id: id.to_owned(),
            frame,
            anchor,
            pages: Pages::First,
            multi_page_only: false,
            kind,
        })
    }

    /// The line with the running total, between two columns of the table.
    fn page_total(
        &self,
        spec: &schema::PageTotalSpec,
        columns: &[TableColumn],
        location: &str,
    ) -> Result<PageTotal, ThemeError> {
        let column = |id: &str| {
            columns
                .iter()
                .find(|column| column.id == id)
                .ok_or_else(|| unknown(location, "column", id))
        };
        let label = column(&spec.label_column)?;
        let amount = column(&spec.amount_column)?;
        let left = label.x.um() + label.padding_left.um();
        let right = amount.x.um() + amount.w.um() - amount.padding_right.um();
        if left >= right {
            return Err(invalid(
                location,
                "`label_column` must be left of `amount_column`, or the same",
            ));
        }
        Ok(PageTotal {
            style: self.style(&spec.style, location)?,
            height: mm(spec.height, location, "height", false)?,
            gap: mm(spec.gap, location, "gap", false)?,
            left: Length::from_um(left),
            right: Length::from_um(right),
            rule: spec
                .rule
                .as_ref()
                .map(|rule| {
                    Ok::<_, ThemeError>((
                        self.color(&rule.color, location)?,
                        pt_width(rule.width_pt, location, "rule.width_pt")?,
                    ))
                })
                .transpose()?,
        })
    }

    /// Sets the pages of an element and checks what depends on them: the
    /// table is on the pages it has rows on, the totals on the last page;
    /// anchors stay inside the flow or outside it; the flow (laid out
    /// before the page count is known) uses no page numbers.
    fn pages(
        element: &mut Element,
        spec: &schema::ElementSpec,
        earlier: &[Element],
        location: &str,
    ) -> Result<(), ThemeError> {
        use schema::PagesSpec;
        let at = format!("{location}, `pages`");
        element.pages = match (&element.kind, spec.pages) {
            (ElementKind::PositionsTable(_), None) => Pages::Flow,
            (ElementKind::PositionsTable(_), Some(_)) => {
                return Err(invalid(
                    at,
                    "cannot be set: the table is on every page it has rows on",
                ));
            }
            (ElementKind::Totals(_), None | Some(PagesSpec::Last)) => Pages::Last,
            (ElementKind::Totals(_), Some(_)) => {
                return Err(invalid(at, "the totals are on the last page (\"last\")"));
            }
            (_, None | Some(PagesSpec::First)) => Pages::First,
            (_, Some(PagesSpec::Following)) => Pages::Following,
            (_, Some(PagesSpec::All)) => Pages::All,
            (_, Some(PagesSpec::Last)) => Pages::Last,
        };
        let in_flow = |pages: Pages| matches!(pages, Pages::Flow | Pages::Last);
        element.multi_page_only = spec.multi_page_only;
        if spec.multi_page_only && in_flow(element.pages) {
            return Err(invalid(
                format!("{location}, `multi_page_only`"),
                "is for elements outside the flow (not the table or `pages: \"last\"`)",
            ));
        }
        if let Some(anchor) = element.anchor
            && let Some(target) = earlier.get(anchor.below)
        {
            let allowed = match element.pages {
                Pages::Last => in_flow(target.pages),
                _ => !in_flow(target.pages),
            };
            if !allowed {
                let reason = if element.pages == Pages::Last {
                    format!(
                        "an element on the last page can only follow the positions table or \
                         another element with `pages: \"last\"`, not `{}`",
                        target.id
                    )
                } else {
                    format!(
                        "`{}` is part of the flow (table or last page); only an element with \
                         `pages: \"last\"` can follow it",
                        target.id
                    )
                };
                return Err(invalid(format!("{location}, `anchor`"), reason));
            }
        }
        if in_flow(element.pages) {
            for template in templates(&element.kind) {
                if let Some(binding) = page_binding(template) {
                    return Err(ThemeError::UnknownBinding {
                        location: location.to_owned(),
                        binding,
                        reason: "is a page number, which the flow (the table and the last \
                                 page) cannot show; put it in an element outside the flow"
                            .into(),
                    });
                }
            }
        }
        Ok(())
    }
}

/// The first page number a template uses.
fn page_binding(template: &Template) -> Option<String> {
    template.pieces.iter().find_map(|piece| match piece {
        Piece::Field { fields, source } if fields.iter().any(Field::is_page) => {
            Some(source.clone())
        }
        Piece::Label {
            label: Label::Page, ..
        } => Some("label.page".to_owned()),
        _ => None,
    })
}

/// The labels an element prints.
fn labels(element: &Element) -> Vec<Label> {
    let mut list: Vec<Label> = templates(&element.kind)
        .into_iter()
        .flat_map(Template::labels)
        .collect();
    if let ElementKind::PositionsTable(table) = &element.kind {
        list.extend(table.subtotal.as_ref().map(|_| Label::Subtotal));
        list.extend(
            table
                .carried_forward
                .as_ref()
                .map(|_| Label::CarriedForward),
        );
    }
    list
}

/// Every template of an element.
fn templates(kind: &ElementKind) -> Vec<&Template> {
    let mut list = Vec::new();
    match kind {
        ElementKind::Text { content, .. } => match content {
            TextContent::Lines(lines) => list.extend(lines),
            TextContent::Parts {
                parts, fallback, ..
            } => {
                list.extend(parts);
                list.extend(fallback.iter().flatten());
            }
        },
        ElementKind::Fields { rows, .. } => {
            for (label, value) in rows {
                list.push(label);
                list.push(value);
            }
        }
        ElementKind::Columns(columns) => {
            for column in &columns.columns {
                list.extend(&column.min_width_text);
                for entry in &column.entries {
                    match entry {
                        Entry::Labeled { label, value, .. } => {
                            list.push(label);
                            list.push(value);
                        }
                        Entry::Text { text, .. } => list.push(text),
                    }
                }
            }
        }
        ElementKind::PositionsTable(table) => {
            if let Some(header) = &table.header {
                list.extend(header.cells.iter().flatten());
            }
            for column in &table.columns {
                list.extend(column.blocks.iter().map(|block| &block.text));
            }
        }
        ElementKind::Totals(_)
        | ElementKind::Address { .. }
        | ElementKind::RichText { .. }
        | ElementKind::Image { .. }
        | ElementKind::Rect { .. }
        | ElementKind::Line { .. } => {}
    }
    list
}

fn template_error(error: TemplateError, location: &str) -> ThemeError {
    match error {
        TemplateError::Syntax(message) => invalid(location, message),
        TemplateError::UnknownBinding(binding) => ThemeError::UnknownBinding {
            location: location.to_owned(),
            binding,
            reason: "is not a field of the catalogue".into(),
        },
        TemplateError::WrongContext { binding, context } => ThemeError::UnknownBinding {
            location: location.to_owned(),
            binding,
            reason: format!("cannot be used in {context}"),
        },
        TemplateError::UnknownLabel(name) => unknown(location, "label", &name),
    }
}

fn document_number(spec: &schema::DocumentNumberSpec) -> Result<DocumentNumberFormat, ThemeError> {
    if spec.separator.len() > 64 || spec.separator.chars().any(char::is_control) {
        return Err(invalid(
            "document_number, `separator`",
            "must be at most 64 characters without control characters",
        ));
    }
    if !(1..=8).contains(&spec.groups.len())
        || spec.groups.iter().any(|group| !(1..=16).contains(group))
    {
        return Err(invalid(
            "document_number, `groups`",
            "must be 1 to 8 group lengths of 1 to 16 digits",
        ));
    }
    Ok(DocumentNumberFormat {
        groups: spec.groups.iter().map(|&n| usize::from(n)).collect(),
        separator: spec.separator.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_exact_on_the_micrometre_grid() {
        assert_eq!(mm(46.5, "x", "y", false).unwrap().um(), 46_500);
        assert_eq!(mm(107.87, "x", "y", false).unwrap().um(), 107_870);
        assert_eq!(mm(0.001, "x", "y", false).unwrap().um(), 1);
        assert!(mm(0.0005, "x", "y", false).is_err());
        assert!(mm(-1.0, "x", "y", false).is_err());
        assert_eq!(mm(-1.0, "x", "y", true).unwrap().um(), -1000);
        assert!(mm(f64::NAN, "x", "y", false).is_err());
        assert_eq!(pt_width(0.5, "x", "y").unwrap().um(), 176);
        assert_eq!(pt_width(1.0, "x", "y").unwrap().um(), 353);
    }

    #[test]
    fn paths_stay_inside_the_folder() {
        assert!(safe_relative("fonts/A.otf").is_ok());
        assert!(safe_relative("./assets/logo.svg").is_ok());
        for bad in [
            "../x.otf",
            "fonts/../../x",
            "/etc/passwd",
            "C:/x",
            "a\\b",
            "",
            ".",
        ] {
            assert!(
                matches!(safe_relative(bad), Err(ThemeError::PathEscape { .. })),
                "{bad}"
            );
        }
    }
}

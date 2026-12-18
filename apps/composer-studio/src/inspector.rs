//! The inspector: forms for the selected element, text styles, colours,
//! labels, fonts and the theme itself. Every change becomes an [`Edit`],
//! which the project checks before it takes effect.

use std::path::{Path, PathBuf};

use composer_studio::project::snap;
use composer_studio::{Edit, Face, FontSource};
use eframe::egui;
use invoicecomposer::theme_spec::{AlignSpec, ElementSpec, KindSpec, TextStyleSpec, ThemeSpec};

use crate::app::Studio;

/// The inspector's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Element,
    Styles,
    Colors,
    Labels,
    Fonts,
    Theme,
}

const TABS: [(Tab, &str); 6] = [
    (Tab::Element, "Element"),
    (Tab::Styles, "Text styles"),
    (Tab::Colors, "Colours"),
    (Tab::Labels, "Labels"),
    (Tab::Fonts, "Fonts"),
    (Tab::Theme, "Theme"),
];

/// Largest image or font file picked, in bytes (as in a theme folder).
const MAX_PICKED_BYTES: u64 = 32 << 20;

pub(crate) fn show(studio: &mut Studio, ui: &mut egui::Ui) {
    let Some(spec) = studio.project.as_ref().map(|p| p.spec().clone()) else {
        return;
    };
    ui.horizontal_wrapped(|ui| {
        for (tab, name) in TABS {
            ui.selectable_value(&mut studio.tab, tab, name);
        }
    });
    ui.separator();
    let mut edits = Vec::new();
    match studio.tab {
        Tab::Element => element_tab(studio, ui, &spec, &mut edits),
        Tab::Styles => styles_tab(studio, ui, &spec, &mut edits),
        Tab::Colors => colors_tab(studio, ui, &spec, &mut edits),
        Tab::Labels => labels_tab(studio, ui, &spec, &mut edits),
        Tab::Fonts => fonts_tab(studio, ui, &spec, &mut edits),
        Tab::Theme => theme_tab(studio, ui, &spec, &mut edits),
    }
    for edit in edits {
        studio.apply(edit);
    }
}

// ----- small widgets -----

/// A length or size, rounded to the theme's grid (1/1000).
fn number(ui: &mut egui::Ui, value: &mut f64, suffix: &str, speed: f64) -> egui::Response {
    let response = ui.add(
        egui::DragValue::new(value)
            .speed(speed)
            .max_decimals(3)
            .suffix(suffix),
    );
    if response.changed() {
        *value = snap(*value);
    }
    response
}

fn row(ui: &mut egui::Ui, label: &str, value: &mut f64, suffix: &str) {
    ui.label(label);
    number(ui, value, suffix, 0.1);
    ui.end_row();
}

/// An optional value: a checkbox, and the value when it is set.
fn optional(ui: &mut egui::Ui, label: &str, value: &mut Option<f64>, default: f64, suffix: &str) {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut set = value.is_some();
        if ui.checkbox(&mut set, "").changed() {
            *value = set.then_some(default);
        }
        match value {
            Some(inner) => {
                number(ui, inner, suffix, 0.05);
            }
            None => {
                ui.label(egui::RichText::new("default").weak());
            }
        }
    });
    ui.end_row();
}

/// A text field that keeps what is typed while it has focus, so that a
/// template may pass through invalid states; returns the text when it
/// changed.
fn text_field(
    studio: &mut Studio,
    ui: &mut egui::Ui,
    key: &str,
    current: &str,
    multiline: bool,
) -> Option<String> {
    let mut text = studio
        .buffers
        .get(key)
        .cloned()
        .unwrap_or_else(|| current.to_owned());
    let widget = if multiline {
        egui::TextEdit::multiline(&mut text).desired_rows(2)
    } else {
        egui::TextEdit::singleline(&mut text)
    };
    let response = ui.add(widget.desired_width(f32::INFINITY));
    if response.has_focus() {
        studio.buffers.insert(key.to_owned(), text.clone());
    }
    (response.changed() && text != current).then_some(text)
}

fn choice(ui: &mut egui::Ui, id: &str, value: &mut String, options: &[String]) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.as_str())
        .show_ui(ui, |ui| {
            for option in options {
                ui.selectable_value(value, option.clone(), option);
            }
        });
}

fn align(ui: &mut egui::Ui, id: &str, value: &mut AlignSpec) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(match value {
            AlignSpec::Left => "left",
            AlignSpec::Center => "centre",
            AlignSpec::Right => "right",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(value, AlignSpec::Left, "left");
            ui.selectable_value(value, AlignSpec::Center, "centre");
            ui.selectable_value(value, AlignSpec::Right, "right");
        });
}

fn pick_file(title: &str, filter: &str, extensions: &[&str]) -> Option<(PathBuf, Vec<u8>)> {
    let path = rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter, extensions)
        .pick_file()?;
    Some((path.clone(), read_limited(&path).ok()?))
}

fn read_limited(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_PICKED_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PICKED_BYTES {
        return Err(std::io::Error::other(format!(
            "larger than {MAX_PICKED_BYTES} bytes"
        )));
    }
    Ok(bytes)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

fn colour_names(spec: &ThemeSpec) -> Vec<String> {
    spec.colors.keys().cloned().collect()
}

// ----- tabs -----

fn element_tab(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec, edits: &mut Vec<Edit>) {
    let selected_text = studio
        .selected
        .clone()
        .unwrap_or_else(|| "Choose an element…".into());
    let mut chosen = None;
    egui::ComboBox::from_id_salt("element")
        .selected_text(selected_text)
        .width(ui.available_width() - 8.0)
        .height(500.0)
        .show_ui(ui, |ui| {
            for element in &spec.elements {
                let label = format!("{}  ({})", element.id, element.kind.name());
                if ui
                    .selectable_label(studio.selected.as_deref() == Some(&element.id), label)
                    .clicked()
                {
                    chosen = Some(element.id.clone());
                }
            }
        });
    if chosen.is_some() {
        studio.select(chosen);
    }
    let Some(original) = studio.selected.as_deref().and_then(|id| spec.element(id)) else {
        ui.label(
            egui::RichText::new("Click an element in the preview, or choose one above.").weak(),
        );
        return;
    };
    let mut element = original.clone();
    let pages = match element.pages {
        None => "first page",
        Some(pages) => match pages {
            invoicecomposer::theme_spec::PagesSpec::First => "first page",
            invoicecomposer::theme_spec::PagesSpec::Following => "following pages",
            invoicecomposer::theme_spec::PagesSpec::All => "every page",
            invoicecomposer::theme_spec::PagesSpec::Last => "end of the document",
        },
    };
    ui.label(format!("{} · {pages}", element.kind.name()));
    ui.add_space(4.0);
    egui::Grid::new("frame").num_columns(2).show(ui, |ui| {
        {
            let [x, y, w, h] = element.kind.frame_mut();
            row(ui, "x", x, " mm");
            row(ui, "y", y, " mm");
            row(ui, "width", w, " mm");
            row(ui, "height", h, " mm");
        }
        if let Some(anchor) = element.kind.anchor_mut() {
            row(
                ui,
                &format!("gap below `{}`", anchor.below),
                &mut anchor.gap,
                " mm",
            );
        }
    });
    let styles: Vec<String> = spec.text_styles.keys().cloned().collect();
    if let Some(style) = element.kind.style_mut() {
        ui.horizontal(|ui| {
            ui.label("Text style");
            choice(ui, "element_style", style, &styles);
            if ui.small_button("Edit style").clicked() {
                studio.tab = Tab::Styles;
            }
        });
    }
    ui.separator();
    kind_fields(studio, ui, spec, &mut element, edits);
    if element != *original {
        edits.push(Edit::SetElement { element });
    }
}

fn kind_fields(
    studio: &mut Studio,
    ui: &mut egui::Ui,
    spec: &ThemeSpec,
    element: &mut ElementSpec,
    edits: &mut Vec<Edit>,
) {
    let id = element.id.clone();
    let colours = colour_names(spec);
    match &mut element.kind {
        KindSpec::Text { align: a, text, .. } => {
            ui.horizontal(|ui| {
                ui.label("Alignment");
                align(ui, "align", a);
            });
            if let Some(text) = text {
                ui.label("Text (template)");
                if let Some(new) =
                    text_field(studio, ui, &format!("text:{id}"), text, text.contains('\n'))
                {
                    *text = new;
                }
            }
        }
        KindSpec::Heading { align: a, .. }
        | KindSpec::Address { align: a, .. }
        | KindSpec::RichText { align: a, .. } => {
            ui.horizontal(|ui| {
                ui.label("Alignment");
                align(ui, "align", a);
            });
        }
        KindSpec::Fields { gap, .. } => {
            egui::Grid::new("fields").num_columns(2).show(ui, |ui| {
                row(ui, "label–value gap", gap, " mm");
            });
        }
        KindSpec::Image { asset, .. } => {
            ui.label(format!("Image: {asset}"));
            if ui.button("Replace image (PNG or SVG)…").clicked()
                && let Some((path, bytes)) = pick_file("Choose the image", "Image", &["svg", "png"])
            {
                edits.push(Edit::ReplaceImage {
                    element: id.clone(),
                    file_name: file_name(&path),
                    bytes,
                });
            }
            ui.label(
                egui::RichText::new(
                    "SVG: shapes and paths only (no text, filters or embedded images). \
                     PNG: printed as sRGB.",
                )
                .small()
                .weak(),
            );
        }
        KindSpec::Line {
            color, width_pt, ..
        } => {
            egui::Grid::new("line").num_columns(2).show(ui, |ui| {
                ui.label("Colour");
                choice(ui, "line_color", color, &colours);
                ui.end_row();
                row(ui, "line width", width_pt, " pt");
            });
        }
        KindSpec::Rect {
            stroke_width_pt, ..
        } => {
            egui::Grid::new("rect").num_columns(2).show(ui, |ui| {
                optional(ui, "outline width", stroke_width_pt, 0.5, " pt");
            });
        }
        KindSpec::Columns { label_gap, .. } => {
            egui::Grid::new("columns").num_columns(2).show(ui, |ui| {
                row(ui, "label–value gap", label_gap, " mm");
            });
        }
        KindSpec::PositionsTable {
            row_min_height,
            row_gap,
            row_gap_min,
            row_gap_max,
            header,
            following,
            ..
        } => {
            ui.label(egui::RichText::new("Spacing").strong());
            egui::Grid::new("table").num_columns(2).show(ui, |ui| {
                row(ui, "row height (min.)", row_min_height, " mm");
                row(ui, "gap between rows", row_gap, " mm");
                let gap = *row_gap;
                optional(ui, "gap may shrink to", row_gap_min, gap, " mm");
                optional(ui, "gap may grow to", row_gap_max, gap, " mm");
                if let Some(header) = header {
                    row(ui, "header height", &mut header.height, " mm");
                    row(ui, "gap under header", &mut header.gap_after, " mm");
                }
                if let Some(following) = following {
                    row(ui, "top on following pages", &mut following.y, " mm");
                    row(ui, "height on following pages", &mut following.h, " mm");
                }
            });
        }
        KindSpec::Totals {
            row_spacing,
            row_height,
            padding,
            ..
        } => {
            ui.label(egui::RichText::new("Spacing").strong());
            egui::Grid::new("totals").num_columns(2).show(ui, |ui| {
                row(ui, "row spacing", row_spacing, " mm");
                row(ui, "row height", row_height, " mm");
                row(ui, "padding top", &mut padding.top, " mm");
                row(ui, "padding right", &mut padding.right, " mm");
                row(ui, "padding bottom", &mut padding.bottom, " mm");
                row(ui, "padding left", &mut padding.left, " mm");
            });
        }
    }
}

fn styles_tab(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec, edits: &mut Vec<Edit>) {
    let heading_style = spec
        .elements
        .iter()
        .find(|element| matches!(element.kind, KindSpec::Heading { .. }))
        .and_then(|element| element.kind.style().map(str::to_owned));
    let selected_style = studio
        .selected
        .as_deref()
        .and_then(|id| spec.element(id))
        .and_then(|element| element.kind.style().map(str::to_owned));
    let fonts: Vec<String> = spec.fonts.keys().cloned().collect();
    let mut colours = vec!["(black)".to_owned()];
    colours.extend(colour_names(spec));
    // The heading style first, then the others by name.
    let mut names: Vec<&String> = spec.text_styles.keys().collect();
    names.sort_by_key(|name| Some(name.as_str()) != heading_style.as_deref());
    for name in names {
        let original = &spec.text_styles[name];
        let mut title = name.clone();
        if Some(name.as_str()) == heading_style.as_deref() {
            title.push_str("  (heading)");
        }
        if Some(name.as_str()) == selected_style.as_deref() {
            title.push_str("  (selected element)");
        }
        let open = Some(name.as_str()) == selected_style.as_deref()
            || (selected_style.is_none() && Some(name.as_str()) == heading_style.as_deref());
        egui::CollapsingHeader::new(title)
            .id_salt(name)
            .open(open.then_some(true))
            .show(ui, |ui| {
                let mut style: TextStyleSpec = original.clone();
                egui::Grid::new(format!("style:{name}"))
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Font");
                        choice(ui, &format!("font:{name}"), &mut style.font, &fonts);
                        ui.end_row();
                        row(ui, "size", &mut style.size, " pt");
                        ui.label("Bold");
                        ui.checkbox(&mut style.bold, "");
                        ui.end_row();
                        ui.label("Colour");
                        let mut colour = style.color.clone().unwrap_or_else(|| "(black)".into());
                        choice(ui, &format!("colour:{name}"), &mut colour, &colours);
                        style.color = (colour != "(black)").then_some(colour);
                        ui.end_row();
                        let line = 1.2 * style.size * 25.4 / 72.0;
                        optional(ui, "line height", &mut style.line_height, snap(line), " mm");
                        optional(ui, "first baseline", &mut style.baseline, 0.8, " em");
                    });
                if style != *original {
                    edits.push(Edit::SetTextStyle {
                        name: name.clone(),
                        style,
                    });
                }
            });
    }
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

fn colors_tab(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec, edits: &mut Vec<Edit>) {
    ui.label(egui::RichText::new("sRGB colours, used by name in styles and elements.").weak());
    egui::Grid::new("colours").num_columns(3).show(ui, |ui| {
        for (name, value) in &spec.colors {
            let mut rgb = parse_hex(value).unwrap_or([0, 0, 0]);
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                edits.push(Edit::SetColor {
                    name: name.clone(),
                    value: format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
                });
            }
            ui.label(name);
            if let Some(text) = text_field(studio, ui, &format!("colour:{name}"), value, false) {
                edits.push(Edit::SetColor {
                    name: name.clone(),
                    value: text,
                });
            }
            ui.end_row();
        }
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("New colour");
        ui.add(egui::TextEdit::singleline(&mut studio.new_color).desired_width(140.0));
        if ui.button("Add").clicked() && !studio.new_color.is_empty() {
            edits.push(Edit::SetColor {
                name: std::mem::take(&mut studio.new_color),
                value: "#000000".into(),
            });
        }
    });
}

fn labels_tab(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec, edits: &mut Vec<Edit>) {
    let languages: Vec<String> = spec.labels.keys().cloned().collect();
    if !languages.contains(&studio.language) {
        studio.language = languages.first().cloned().unwrap_or_default();
    }
    ui.horizontal(|ui| {
        ui.label("Language");
        let mut language = studio.language.clone();
        choice(ui, "language", &mut language, &languages);
        studio.language = language;
    });
    ui.label(
        egui::RichText::new(
            "Texts may use fields, e.g. {vat.rate} or {page.number}; the document's \
             language chooses the labels.",
        )
        .small()
        .weak(),
    );
    let Some(labels) = spec.labels.get(&studio.language) else {
        return;
    };
    let language = studio.language.clone();
    egui::Grid::new("labels")
        .num_columns(2)
        .striped(true)
        .show(ui, |ui| {
            for (key, text) in labels {
                ui.label(key);
                if let Some(new) = text_field(
                    studio,
                    ui,
                    &format!("label:{language}:{key}"),
                    text,
                    text.contains('\n'),
                ) {
                    edits.push(Edit::SetLabel {
                        language: language.clone(),
                        key: key.clone(),
                        text: new,
                    });
                }
                ui.end_row();
            }
        });
}

fn fonts_tab(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec, edits: &mut Vec<Edit>) {
    let _ = spec;
    ui.label(egui::RichText::new("Font folders").strong());
    ui.label(
        egui::RichText::new(
            "Where fonts the theme names but does not contain are found (your licensed \
             copies, e.g. Rotis). They are never copied into the theme or exported.",
        )
        .small()
        .weak(),
    );
    let mut dirs = studio.font_dirs().to_vec();
    let mut changed = false;
    let mut remove = None;
    for (index, dir) in dirs.iter().enumerate() {
        ui.horizontal(|ui| {
            if ui.small_button("Remove").clicked() {
                remove = Some(index);
            }
            ui.label(dir.display().to_string());
        });
    }
    if let Some(index) = remove {
        dirs.remove(index);
        changed = true;
    }
    if ui.button("Add font folder…").clicked()
        && let Some(dir) = rfd::FileDialog::new()
            .set_title("Choose a folder with font files")
            .pick_folder()
    {
        dirs.push(dir);
        changed = true;
    }
    if changed {
        studio.set_font_dirs(dirs);
    }
    ui.separator();
    ui.label(egui::RichText::new("Font roles").strong());
    let status = studio
        .project
        .as_ref()
        .map(composer_studio::Project::font_status)
        .unwrap_or_default();
    egui::Grid::new("fonts")
        .num_columns(3)
        .striped(true)
        .show(ui, |ui| {
            for font in status {
                let face = match font.face {
                    Face::Regular => "regular",
                    Face::Bold => "bold",
                };
                ui.label(format!("{} · {face}", font.role));
                ui.vertical(|ui| {
                    ui.label(&font.path);
                    match &font.source {
                        FontSource::InTheme => {
                            ui.label(egui::RichText::new("in the theme").small().weak());
                        }
                        FontSource::FontFolder(dir) => {
                            ui.label(
                                egui::RichText::new(format!("from {}", dir.display()))
                                    .small()
                                    .weak(),
                            );
                        }
                        FontSource::Missing => {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                "missing: add a font folder or choose the file",
                            );
                        }
                    }
                });
                if ui.button("Choose file…").clicked()
                    && let Some((path, bytes)) =
                        pick_file("Choose a font file", "Font", &["otf", "ttf"])
                {
                    edits.push(Edit::SetFontFile {
                        role: font.role.clone(),
                        face: font.face,
                        file_name: file_name(&path),
                        bytes,
                    });
                }
                ui.end_row();
            }
        });
    ui.label(
        egui::RichText::new(
            "A chosen file is copied into the theme's fonts folder and checked at once: \
             fonts that may not be embedded in a PDF are refused. Exports leave font \
             files out unless you confirm that you may distribute them.",
        )
        .small()
        .weak(),
    );
}

fn theme_tab(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec, edits: &mut Vec<Edit>) {
    ui.label("Name");
    if let Some(name) = text_field(studio, ui, "theme:name", &spec.name, false) {
        edits.push(Edit::Rename { name });
    }
    ui.label("Description");
    let description = spec.description.clone().unwrap_or_default();
    if let Some(description) = text_field(studio, ui, "theme:description", &description, true) {
        edits.push(Edit::Describe { description });
    }
    ui.add_space(6.0);
    egui::Grid::new("theme").num_columns(2).show(ui, |ui| {
        ui.label("Id");
        ui.label(egui::RichText::new(&spec.id).monospace().small());
        ui.end_row();
        ui.label("Folder");
        let folder = studio
            .project
            .as_ref()
            .and_then(|p| p.folder().map(|f| f.display().to_string()))
            .unwrap_or_else(|| "not saved yet".into());
        ui.label(folder);
        ui.end_row();
        ui.label("Page");
        ui.label(&spec.page.size);
        ui.end_row();
        let mut flow_bottom = spec.page.flow_bottom;
        optional(ui, "end of document above", &mut flow_bottom, 270.0, " mm");
        if flow_bottom != spec.page.flow_bottom {
            edits.push(Edit::SetFlowBottom { flow_bottom });
        }
        ui.label("Languages");
        ui.label(spec.labels.keys().cloned().collect::<Vec<_>>().join(", "));
        ui.end_row();
    });
}

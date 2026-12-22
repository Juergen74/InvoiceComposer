//! The inspector: forms for the selected element, text styles, colours,
//! fonts and the theme itself. Every change becomes an [`Edit`],
//! which the project checks before it takes effect.

use std::path::{Path, PathBuf};

use composer_studio::columns;
use composer_studio::project::snap;
use composer_studio::{Block, Edit, Face, FontSource};
use eframe::egui;
use invoicecomposer::theme_spec::{
    AlignSpec, ElementSpec, ImageSourceSpec, KindSpec, PageTotalSpec, TableColumnSpec,
    TextStyleSpec, ThemeSpec,
};

use crate::app::Studio;

/// The inspector's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Element,
    Styles,
    Colors,
    Fonts,
    Theme,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Element, "Element"),
    (Tab::Styles, "Text styles"),
    (Tab::Colors, "Colours"),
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

/// A colour of the theme, or none.
fn optional_colour(ui: &mut egui::Ui, id: &str, value: &mut Option<String>, options: &[String]) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.as_deref().unwrap_or("none"))
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "none");
            for option in options {
                ui.selectable_value(value, Some(option.clone()), option);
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

/// A file chosen by the user: `Ok(None)` if the dialog was cancelled, an
/// error text if the file cannot be read.
fn pick_file(
    title: &str,
    filter: &str,
    extensions: &[&str],
) -> Result<Option<(PathBuf, Vec<u8>)>, String> {
    let Some(path) = rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter, extensions)
        .pick_file()
    else {
        return Ok(None);
    };
    match read_limited(&path) {
        Ok(bytes) => Ok(Some((path, bytes))),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Collects a picked file, or reports why it cannot be read.
fn picked(
    studio: &mut Studio,
    result: Result<Option<(PathBuf, Vec<u8>)>, String>,
) -> Option<(PathBuf, Vec<u8>)> {
    match result {
        Ok(file) => file,
        Err(error) => {
            studio.refused("The file cannot be read", error);
            None
        }
    }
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

/// The block list: every element of the theme in painting order (the last
/// is drawn on top), with adding, duplicating, removing and reordering.
/// Changes are applied at once, so that a new block can be selected.
fn block_list(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec) {
    let selected = studio.selected.clone();
    let position = selected
        .as_deref()
        .and_then(|id| spec.elements.iter().position(|e| e.id == id));
    let mut action: Option<Edit> = None;
    let mut select_after: Option<String> = None;
    ui.horizontal_wrapped(|ui| {
        ui.menu_button("Add block", |ui| {
            for block in Block::ALL {
                let label = match block {
                    Block::Text => "Text",
                    Block::Logo => "Logo",
                    Block::SideImage => "Side image",
                    Block::Image => "Decoration (PNG or SVG)…",
                    Block::Rect => "Box",
                    Block::Line => "Line",
                };
                if ui.button(label).clicked() {
                    ui.close();
                    let Some(project) = studio.project.as_ref() else {
                        return;
                    };
                    if block == Block::Image {
                        let result = pick_file("Choose the image", "Image", &["svg", "png"]);
                        let Some((path, bytes)) = picked(studio, result) else {
                            return;
                        };
                        let Some(project) = studio.project.as_ref() else {
                            return;
                        };
                        let name = file_name(&path);
                        let proportions = composer_studio::project::proportions(&name, &bytes);
                        let mut element = project.new_block(block, proportions);
                        let stem = path
                            .file_stem()
                            .map(|stem| stem.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        element.id = project.new_element_id(&stem);
                        select_after = Some(element.id.clone());
                        action = Some(Edit::AddElement {
                            element,
                            index: None,
                            image: Some((name, bytes)),
                        });
                    } else {
                        let element = project.new_block(block, None);
                        select_after = Some(element.id.clone());
                        action = Some(Edit::AddElement {
                            element,
                            index: None,
                            image: None,
                        });
                    }
                }
            }
        });
        ui.add_enabled_ui(position.is_some(), |ui| {
            let id = selected.clone().unwrap_or_default();
            let index = position.unwrap_or_default();
            if ui.button("Duplicate").clicked()
                && let Some(copy) = studio
                    .project
                    .as_ref()
                    .and_then(|project| project.duplicate_element(&id))
            {
                select_after = Some(copy.id.clone());
                action = Some(Edit::AddElement {
                    element: copy,
                    index: Some(index + 1),
                    image: None,
                });
            }
            if ui.button("Remove").clicked() {
                action = Some(Edit::RemoveElement {
                    element: id.clone(),
                });
            }
            if ui
                .add_enabled(index > 0, egui::Button::new("Backward"))
                .on_hover_text("Drawn earlier: other elements may cover it")
                .clicked()
            {
                action = Some(Edit::ReorderElement {
                    element: id.clone(),
                    index: index - 1,
                });
            }
            if ui
                .add_enabled(
                    index + 1 < spec.elements.len(),
                    egui::Button::new("Forward"),
                )
                .on_hover_text("Drawn later: on top of the elements before it")
                .clicked()
            {
                action = Some(Edit::ReorderElement {
                    element: id.clone(),
                    index: index + 1,
                });
            }
        });
    });
    egui::Frame::group(ui.style()).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("blocks")
            .max_height(200.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for element in &spec.elements {
                    let is_selected = selected.as_deref() == Some(element.id.as_str());
                    let label =
                        egui::RichText::new(format!("{}   {}", element.id, element.kind.name()));
                    let response = ui.selectable_label(is_selected, label);
                    if is_selected && studio.scroll_to_selected {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        select_after = Some(element.id.clone());
                    }
                }
            });
    });
    studio.scroll_to_selected = false;
    ui.label(
        egui::RichText::new("Painting order: later blocks are drawn on top.")
            .small()
            .weak(),
    );
    let removed = matches!(action, Some(Edit::RemoveElement { .. }));
    let applied = match action {
        Some(edit) => studio.apply(edit),
        None => true,
    };
    if removed && applied {
        studio.select(None);
    } else if applied && let Some(id) = select_after {
        studio.select(Some(id));
    }
}

fn element_tab(studio: &mut Studio, ui: &mut egui::Ui, spec: &ThemeSpec, edits: &mut Vec<Edit>) {
    block_list(studio, ui, spec);
    ui.separator();
    let Some(original) = studio.selected.as_deref().and_then(|id| spec.element(id)) else {
        ui.label(
            egui::RichText::new("Click an element in the preview or in the list above.").weak(),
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
        KindSpec::Image {
            source: Some(source),
            align: a,
            ..
        } => {
            ui.label(match source {
                ImageSourceSpec::Logo => "The logo set in InvoiceTool",
                ImageSourceSpec::SideImage => "The side image set in InvoiceTool",
            });
            ui.horizontal(|ui| {
                ui.label("Alignment");
                let mut value = a.unwrap_or(AlignSpec::Center);
                align(ui, "align", &mut value);
                *a = (value != AlignSpec::Center).then_some(value);
            });
            ui.label(
                egui::RichText::new(
                    "The picture keeps its proportions inside this frame. An invoice without \
                     it leaves the frame empty.",
                )
                .small()
                .weak(),
            );
        }
        KindSpec::Image { asset, .. } => {
            ui.label(format!("Image: {}", asset.as_deref().unwrap_or_default()));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Replace image (PNG or SVG)…").clicked() {
                    let result = pick_file("Choose the image", "Image", &["svg", "png"]);
                    if let Some((path, bytes)) = picked(studio, result) {
                        edits.push(Edit::ReplaceImage {
                            element: id.clone(),
                            file_name: file_name(&path),
                            bytes,
                        });
                    }
                }
                let proportions = studio
                    .project
                    .as_ref()
                    .and_then(|project| project.image_proportions(&id));
                if let Some(proportions) = proportions
                    && ui
                        .button("Match the picture's proportions")
                        .on_hover_text("Keeps the width and sets the height")
                        .clicked()
                {
                    let [_, _, w, h] = element.kind.frame_mut();
                    *h = snap((*w / proportions).clamp(0.001, 1000.0));
                }
            });
            ui.label(
                egui::RichText::new(
                    "SVG: shapes, paths and embedded PNG pictures (no text, filters or \
                     gradients); export from Affinity or Illustrator works. PNG: printed as sRGB.",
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
            fill,
            stroke,
            stroke_width_pt,
            ..
        } => {
            egui::Grid::new("rect").num_columns(2).show(ui, |ui| {
                ui.label("Fill");
                optional_colour(ui, "rect_fill", fill, &colours);
                ui.end_row();
                ui.label("Outline");
                optional_colour(ui, "rect_stroke", stroke, &colours);
                ui.end_row();
                if stroke.is_some() {
                    optional(ui, "outline width", stroke_width_pt, 0.5, " pt");
                }
            });
        }
        KindSpec::Columns { label_gap, .. } => {
            egui::Grid::new("columns").num_columns(2).show(ui, |ui| {
                row(ui, "label–value gap", label_gap, " mm");
            });
        }
        KindSpec::PositionsTable {
            w: table_width,
            row_min_height,
            row_gap,
            row_gap_min,
            row_gap_max,
            header,
            following,
            style,
            columns,
            subtotal,
            carried_forward,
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
            column_widths(ui, columns, *table_width);
            let styles: Vec<String> = spec.text_styles.keys().cloned().collect();
            for (id, title, total) in [
                ("subtotal", "Subtotal at the foot of a page", subtotal),
                (
                    "carried_forward",
                    "Carried forward at the top of the next page",
                    carried_forward,
                ),
            ] {
                page_total(ui, id, title, total, (style, columns), &styles);
            }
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

/// The width of every column of the table, from left to right.
fn column_widths(ui: &mut egui::Ui, columns: &mut [TableColumnSpec], table_width: f64) {
    ui.label(egui::RichText::new("Column widths").strong());
    let mut order: Vec<usize> = (0..columns.len()).collect();
    order.sort_by(|&a, &b| columns[a].x.total_cmp(&columns[b].x));
    egui::Grid::new("column_widths")
        .num_columns(2)
        .show(ui, |ui| {
            for index in order {
                let mut width = columns[index].w;
                ui.label(columns[index].id.replace('_', " "));
                if number(ui, &mut width, " mm", 0.1).changed() {
                    columns::set_width(columns, index, width, table_width);
                }
                ui.end_row();
            }
        });
    if let Some(flexible) = columns::flexible_column(columns) {
        ui.label(
            egui::RichText::new(format!(
                "`{}` gives or takes the space when another column changes.",
                columns[flexible].id.replace('_', " ")
            ))
            .small()
            .weak(),
        );
    }
}

/// Whether and how the table shows the running net total where it
/// continues on another page.
fn page_total(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    total: &mut Option<PageTotalSpec>,
    (table_style, columns): (&str, &[TableColumnSpec]),
    styles: &[String],
) {
    let mut shown = total.is_some();
    if ui.checkbox(&mut shown, title).changed() {
        *total = shown
            .then(|| new_page_total(table_style, columns))
            .flatten();
    }
    if let Some(total) = total {
        egui::Grid::new(id).num_columns(2).show(ui, |ui| {
            ui.label("text style");
            choice(ui, &format!("{id}_style"), &mut total.style, styles);
            ui.end_row();
            row(ui, "height", &mut total.height, " mm");
            row(ui, "gap to the rows", &mut total.gap, " mm");
        });
    }
}

/// The label in the widest column, the amount in the last one.
fn new_page_total(style: &str, columns: &[TableColumnSpec]) -> Option<PageTotalSpec> {
    let label = columns.iter().max_by(|a, b| a.w.total_cmp(&b.w))?;
    let amount = columns.last()?;
    Some(PageTotalSpec {
        style: style.to_owned(),
        height: 6.0,
        gap: 1.5,
        label_column: label.id.clone(),
        amount_column: amount.id.clone(),
        rule: None,
    })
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
                if ui.button("Choose file…").clicked() {
                    let result = pick_file("Choose a font file", "Font", &["otf", "ttf"]);
                    if let Some((path, bytes)) = picked(studio, result) {
                        edits.push(Edit::SetFontFile {
                            role: font.role.clone(),
                            face: font.face,
                            file_name: file_name(&path),
                            bytes,
                        });
                    }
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
    });
}

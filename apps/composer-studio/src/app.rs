//! The window: menus, the preview and the inspector around a [`Project`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use composer_studio::bundled::Template;
use composer_studio::{Edit, ExportFormat, Project, documents, folder};
use eframe::egui;
use invoicecomposer::display::LaidOutDocument;
use invoicecomposer::{InvoiceDocument, Overlays, RenderOptions};

use crate::inspector::{self, Tab};

pub(crate) const TITLE: &str = "InvoiceComposer Studio";

/// The preview at 100 %: CSS pixels (96 per inch) per millimetre.
const POINTS_PER_MM: f32 = 96.0 / 25.4;

/// What waits for an answer to "save changes?".
#[derive(Debug, Clone)]
enum Pending {
    New(Template),
    Open,
    Import,
    Quit,
}

/// A dialog over the window.
#[derive(Debug, Clone)]
enum Dialog {
    /// Unsaved changes before `Pending`.
    Unsaved(Pending),
    /// Export: format and whether the font files go along.
    Export {
        format: ExportFormat,
        include_fonts: bool,
    },
    /// Duplicate under a new name.
    Duplicate { name: String },
    /// A file the user chose was not used: why.
    Refused { title: String, message: String },
}

/// The laid-out document and the texture of the shown page.
#[derive(Default)]
struct Preview {
    laid_out: Option<LaidOutDocument>,
    warnings: Vec<String>,
    error: Option<String>,
    texture: Option<egui::TextureHandle>,
    /// The scale the texture was drawn at (pixels per mm).
    px_per_mm: f32,
    layout_ms: f64,
    render_ms: f64,
    needs_layout: bool,
    needs_render: bool,
}

pub(crate) struct Studio {
    pub(crate) project: Option<Project>,
    font_dirs: Vec<PathBuf>,
    document_name: String,
    document: Option<InvoiceDocument>,
    preview: Preview,
    page: usize,
    zoom: f32,
    bounds: bool,
    pub(crate) selected: Option<String>,
    /// The block list scrolls to the selection once (after a click in the
    /// preview).
    pub(crate) scroll_to_selected: bool,
    pub(crate) tab: Tab,
    pub(crate) language: String,
    /// Text being typed into a field, by field: kept while the field has
    /// focus, so that a template can pass through invalid states.
    pub(crate) buffers: HashMap<String, String>,
    /// The name typed for a new colour.
    pub(crate) new_color: String,
    /// The last message: text and whether it is an error.
    pub(crate) status: Option<(String, bool)>,
    dialog: Option<Dialog>,
    quitting: bool,
    title: String,
}

impl Studio {
    pub(crate) fn new(
        theme: Option<&Path>,
        font_dirs: Vec<PathBuf>,
        document: Option<&Path>,
    ) -> Self {
        let mut studio = Self {
            project: None,
            font_dirs,
            document_name: String::new(),
            document: None,
            preview: Preview::default(),
            page: 0,
            zoom: 1.0,
            bounds: false,
            selected: None,
            scroll_to_selected: false,
            tab: Tab::Element,
            language: String::new(),
            buffers: HashMap::new(),
            new_color: String::new(),
            status: None,
            dialog: None,
            quitting: false,
            title: String::new(),
        };
        studio.choose_demo("domestic");
        if let Some(path) = document {
            studio.load_document(path);
        }
        if let Some(folder) = theme {
            studio.open_folder(folder);
        }
        studio
    }

    // ----- messages -----

    pub(crate) fn error(&mut self, error: impl std::fmt::Display) {
        self.status = Some((error.to_string(), true));
    }

    /// A file the user chose was not used: shown in a dialog, so that it
    /// cannot be missed, and in the status bar.
    pub(crate) fn refused(&mut self, title: &str, message: impl std::fmt::Display) {
        let message = message.to_string();
        self.status = Some((message.clone(), true));
        if self.dialog.is_none() {
            self.dialog = Some(Dialog::Refused {
                title: title.to_owned(),
                message,
            });
        }
    }

    fn info(&mut self, text: impl Into<String>) {
        self.status = Some((text.into(), false));
    }

    // ----- the theme -----

    fn set_project(&mut self, project: Project) {
        self.language = project
            .spec()
            .labels
            .keys()
            .next()
            .cloned()
            .unwrap_or_default();
        if let Err(error) = project.theme() {
            self.status = Some((error.to_string(), true));
        } else {
            self.status = None;
        }
        self.project = Some(project);
        self.selected = None;
        self.buffers.clear();
        self.page = 0;
        self.invalidate();
    }

    fn open_folder(&mut self, folder: &Path) {
        match Project::open(folder, &self.font_dirs) {
            Ok(project) => self.set_project(project),
            Err(error) => self.error(error),
        }
    }

    /// Applies an edit; a refused edit shows the composer's error.
    pub(crate) fn apply(&mut self, edit: Edit) -> bool {
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        let with_file = match &edit {
            Edit::ReplaceImage { .. } => Some("The image was not used"),
            Edit::AddElement { image: Some(_), .. } => Some("The image was not added"),
            Edit::SetFontFile { .. } => Some("The font was not used"),
            _ => None,
        };
        match project.apply(edit) {
            Ok(changed) => {
                if changed {
                    if matches!(self.status, Some((_, true))) {
                        self.status = None;
                    }
                    self.invalidate();
                }
                changed
            }
            Err(error) => {
                match with_file {
                    Some(title) => self.refused(title, error),
                    None => self.error(error),
                }
                false
            }
        }
    }

    fn undo(&mut self) {
        if let Some(project) = self.project.as_mut()
            && project.undo()
        {
            self.buffers.clear();
            self.invalidate();
        }
    }

    fn redo(&mut self) {
        if let Some(project) = self.project.as_mut()
            && project.redo()
        {
            self.buffers.clear();
            self.invalidate();
        }
    }

    pub(crate) fn set_font_dirs(&mut self, font_dirs: Vec<PathBuf>) {
        self.font_dirs = font_dirs;
        if let Some(project) = self.project.as_mut() {
            project.set_font_dirs(&self.font_dirs);
            match project.theme() {
                Ok(_) => self.status = None,
                Err(error) => self.status = Some((error.to_string(), true)),
            }
        }
        self.invalidate();
    }

    pub(crate) fn font_dirs(&self) -> &[PathBuf] {
        &self.font_dirs
    }

    fn save(&mut self) -> bool {
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        if project.folder().is_none() {
            return self.save_as();
        }
        match project.save() {
            Ok(()) => {
                self.info("Saved.");
                true
            }
            Err(error) => {
                self.error(error);
                false
            }
        }
    }

    fn save_as(&mut self) -> bool {
        let Some(project) = self.project.as_mut() else {
            return false;
        };
        let name = composer_studio::project::folder_name(&project.spec().name);
        let Some(folder) = rfd::FileDialog::new()
            .set_title("Save theme as a new folder")
            .set_file_name(&name)
            .save_file()
        else {
            return false;
        };
        match project.save_as(&folder) {
            Ok(()) => {
                self.info(format!("Saved to {}.", folder.display()));
                true
            }
            Err(error) => {
                self.error(error);
                false
            }
        }
    }

    /// Runs an action that replaces the theme, asking about unsaved
    /// changes first.
    fn request(&mut self, action: Pending) {
        if self.project.as_ref().is_some_and(Project::is_modified) {
            self.dialog = Some(Dialog::Unsaved(action));
        } else {
            self.run(action);
        }
    }

    fn run(&mut self, action: Pending) {
        match action {
            Pending::New(template) => match Project::from_template(template, &self.font_dirs) {
                Ok(project) => self.set_project(project),
                Err(error) => self.error(error),
            },
            Pending::Open => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Open a theme folder")
                    .pick_folder()
                {
                    self.open_folder(&folder);
                }
            }
            Pending::Import => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Import a theme (zip archive)")
                    .add_filter("Theme archive", &["zip"])
                    .pick_file()
                {
                    self.import(&path);
                }
            }
            Pending::Quit => self.quitting = true,
        }
    }

    fn import(&mut self, path: &Path) {
        match Project::import(path, &self.font_dirs) {
            Ok(project) => {
                self.set_project(project);
                if self.status.is_none() {
                    self.info("Imported. Use Save As to give the theme a folder.");
                }
            }
            Err(error) => self.error(error),
        }
    }

    fn export(&mut self, format: ExportFormat, include_fonts: bool) {
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let name = composer_studio::project::folder_name(&project.spec().name);
        let dialog = rfd::FileDialog::new().set_file_name(match format {
            ExportFormat::Folder => name,
            ExportFormat::Zip => format!("{name}.zip"),
        });
        let dialog = match format {
            ExportFormat::Folder => dialog.set_title("Export theme to a new folder"),
            ExportFormat::Zip => dialog
                .set_title("Export theme as a zip archive")
                .add_filter("Theme archive", &["zip"]),
        };
        let Some(target) = dialog.save_file() else {
            return;
        };
        match project.export(&target, format, include_fonts) {
            Ok(report) => {
                let mut text = format!("Exported to {}.", target.display());
                if !report.fonts_left_out.is_empty() {
                    text.push_str(&format!(
                        " Font files left out: {}.",
                        report.fonts_left_out.join(", ")
                    ));
                }
                if !report.fonts_not_in_theme.is_empty() {
                    text.push_str(&format!(
                        " Fonts from your font folders are never exported: {}.",
                        report.fonts_not_in_theme.join(", ")
                    ));
                }
                self.info(text);
            }
            Err(error) => self.error(error),
        }
    }

    fn export_pdf(&mut self) {
        let (Some(project), Some(document)) = (self.project.as_ref(), self.document.as_ref())
        else {
            return;
        };
        let pdf = match project.sample_pdf(document) {
            Ok(pdf) => pdf,
            Err(error) => return self.error(error),
        };
        let Some(target) = rfd::FileDialog::new()
            .set_title("Export a sample PDF")
            .add_filter("PDF", &["pdf"])
            .set_file_name(format!(
                "{}-{}.pdf",
                composer_studio::project::folder_name(&project.spec().name),
                composer_studio::project::folder_name(&self.document_name)
            ))
            .save_file()
        else {
            return;
        };
        match folder::write_file(&target, &pdf) {
            Ok(()) => self.info(format!("Sample PDF written to {}.", target.display())),
            Err(error) => self.error(error),
        }
    }

    // ----- the document -----

    fn choose_demo(&mut self, name: &str) {
        match documents::demo(name) {
            Ok(document) => {
                self.document = Some(document);
                self.document_name = name.to_owned();
                self.page = 0;
                self.invalidate();
            }
            Err(error) => self.error(error),
        }
    }

    fn load_document(&mut self, path: &Path) {
        match documents::load(path) {
            Ok(document) => {
                self.document = Some(document);
                self.document_name = path
                    .file_stem()
                    .map_or_else(|| "invoice".into(), |s| s.to_string_lossy().into_owned());
                self.page = 0;
                self.invalidate();
            }
            Err(error) => self.error(error),
        }
    }

    // ----- the preview -----

    fn invalidate(&mut self) {
        self.preview.needs_layout = true;
        self.preview.needs_render = true;
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        if self.preview.needs_layout {
            self.preview.needs_layout = false;
            self.preview.needs_render = true;
            let started = Instant::now();
            match (self.project.as_ref(), self.document.as_ref()) {
                (Some(project), Some(document)) => match project.layout(document) {
                    Ok((laid_out, warnings)) => {
                        self.page = self.page.min(laid_out.pages.len().saturating_sub(1));
                        self.preview.laid_out = Some(laid_out);
                        self.preview.warnings = warnings.iter().map(ToString::to_string).collect();
                        self.preview.error = None;
                    }
                    // The last good preview stays, under the error.
                    Err(error) => self.preview.error = Some(error.to_string()),
                },
                _ => {
                    self.preview.laid_out = None;
                    self.preview.error = None;
                }
            }
            self.preview.layout_ms = started.elapsed().as_secs_f64() * 1000.0;
        }
        if !self.preview.needs_render {
            return;
        }
        self.preview.needs_render = false;
        let Some(laid_out) = &self.preview.laid_out else {
            self.preview.texture = None;
            return;
        };
        let Some(page) = laid_out.pages.get(self.page) else {
            return;
        };
        // Sharp on high-density screens; never beyond the pixel budget.
        let wanted = self.zoom * POINTS_PER_MM * ctx.pixels_per_point();
        let px_per_mm = wanted.min(invoicecomposer::max_px_per_mm(
            page.size,
            invoicecomposer::MAX_PIXELS,
        ));
        let mut options = RenderOptions::new(px_per_mm);
        let mut overlays = Overlays::default();
        overlays.element_bounds = self.bounds;
        overlays.highlight_element.clone_from(&self.selected);
        options.overlays = overlays;
        let started = Instant::now();
        match invoicecomposer::render_page_with(laid_out, self.page, &options) {
            Ok(image) => {
                let size = [image.width as usize, image.height as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, &image.pixels);
                match &mut self.preview.texture {
                    Some(texture) => texture.set(color, egui::TextureOptions::LINEAR),
                    None => {
                        self.preview.texture =
                            Some(ctx.load_texture("page", color, egui::TextureOptions::LINEAR));
                    }
                }
                self.preview.px_per_mm = px_per_mm;
            }
            Err(error) => self.preview.error = Some(error.to_string()),
        }
        self.preview.render_ms = started.elapsed().as_secs_f64() * 1000.0;
    }

    pub(crate) fn select(&mut self, element: Option<String>) {
        if self.selected != element {
            self.selected = element;
            self.scroll_to_selected = true;
            self.preview.needs_render = true;
        }
    }

    // ----- the window -----

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let typing = ctx.text_edit_focused();
        let pressed = |modifiers, key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };
        if pressed(Modifiers::COMMAND, Key::S) {
            self.save();
        }
        if pressed(Modifiers::COMMAND, Key::O) {
            self.request(Pending::Open);
        }
        // Text fields have their own undo while they have focus.
        if !typing {
            if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || pressed(Modifiers::COMMAND, Key::Y)
            {
                self.redo();
            } else if pressed(Modifiers::COMMAND, Key::Z) {
                self.undo();
            }
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                ui.menu_button("New from template", |ui| {
                    for template in Template::ALL {
                        if ui.button(template.name()).clicked() {
                            self.request(Pending::New(template));
                        }
                    }
                });
                let shortcut = |key| {
                    ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                        egui::Modifiers::COMMAND,
                        key,
                    ))
                };
                let (open, save) = (shortcut(egui::Key::O), shortcut(egui::Key::S));
                if ui
                    .add(egui::Button::new("Open theme folder…").shortcut_text(open))
                    .clicked()
                {
                    self.request(Pending::Open);
                }
                if ui.button("Import zip…").clicked() {
                    self.request(Pending::Import);
                }
                ui.separator();
                let has = self.project.is_some();
                if ui
                    .add_enabled(has, egui::Button::new("Save").shortcut_text(save))
                    .clicked()
                {
                    self.save();
                }
                if ui.add_enabled(has, egui::Button::new("Save as…")).clicked() {
                    self.save_as();
                }
                if ui
                    .add_enabled(has, egui::Button::new("Duplicate…"))
                    .clicked()
                    && let Some(project) = &self.project
                {
                    self.dialog = Some(Dialog::Duplicate {
                        name: format!("{} (copy)", project.spec().name),
                    });
                }
                ui.separator();
                if ui.add_enabled(has, egui::Button::new("Export…")).clicked() {
                    self.dialog = Some(Dialog::Export {
                        format: ExportFormat::Zip,
                        include_fonts: false,
                    });
                }
                let can_pdf = self.project.as_ref().is_some_and(|p| p.theme().is_ok())
                    && self.document.is_some();
                if ui
                    .add_enabled(can_pdf, egui::Button::new("Export sample PDF…"))
                    .clicked()
                {
                    self.export_pdf();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    self.request(Pending::Quit);
                }
            });
            ui.menu_button("Edit", |ui| {
                let (undo, redo) = self
                    .project
                    .as_ref()
                    .map_or((false, false), |p| (p.can_undo(), p.can_redo()));
                if ui
                    .add_enabled(undo, egui::Button::new("Undo  ⌘Z"))
                    .clicked()
                {
                    self.undo();
                }
                if ui
                    .add_enabled(redo, egui::Button::new("Redo  ⇧⌘Z"))
                    .clicked()
                {
                    self.redo();
                }
            });
        });
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Preview");
        ui.label("Document");
        let mut demo = None;
        egui::ComboBox::from_id_salt("document")
            .selected_text(&self.document_name)
            .width(200.0)
            .show_ui(ui, |ui| {
                for (name, _) in documents::DEMOS {
                    if ui
                        .selectable_label(self.document_name == name, name)
                        .clicked()
                    {
                        demo = Some(name);
                    }
                }
            });
        if let Some(name) = demo {
            self.choose_demo(name);
        }
        if ui.button("Open invoice JSON…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Open an invoice exported by InvoiceTool")
                .add_filter("Invoice JSON", &["json"])
                .pick_file()
        {
            self.load_document(&path);
        }
        ui.separator();
        let pages = self.preview.laid_out.as_ref().map_or(0, |d| d.pages.len());
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.page > 0, egui::Button::new("<"))
                .clicked()
            {
                self.page -= 1;
                self.preview.needs_render = true;
            }
            ui.label(format!("Page {} of {pages}", (self.page + 1).min(pages)));
            if ui
                .add_enabled(self.page + 1 < pages, egui::Button::new(">"))
                .clicked()
            {
                self.page += 1;
                self.preview.needs_render = true;
            }
        });
        let zoom = ui.add(
            egui::Slider::new(&mut self.zoom, 0.25..=4.0)
                .text("zoom")
                .custom_formatter(|value, _| format!("{:.0} %", value * 100.0)),
        );
        if zoom.changed() {
            self.preview.needs_render = true;
        }
        if ui.checkbox(&mut self.bounds, "Element bounds").changed() {
            self.preview.needs_render = true;
        }
        ui.label(
            egui::RichText::new(format!(
                "layout {:.0} ms · render {:.0} ms",
                self.preview.layout_ms, self.preview.render_ms
            ))
            .small()
            .weak(),
        );
        if self.preview.px_per_mm > 0.0
            && self.preview.px_per_mm + 0.01
                < self.zoom * POINTS_PER_MM * ui.ctx().pixels_per_point()
        {
            ui.label(egui::RichText::new("Zoom limited by the preview's pixel budget.").small());
        }
        if let Some(error) = &self.preview.error {
            ui.separator();
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        for warning in &self.preview.warnings {
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        if let Some(Ok(theme)) = self.project.as_ref().map(Project::theme) {
            for warning in theme.warnings() {
                ui.colored_label(ui.visuals().warn_fg_color, warning.to_string());
            }
        }
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        if self.project.is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space(120.0);
                ui.heading("InvoiceComposer Studio");
                ui.label(
                    "Start from a bundled theme, open a theme folder or import a theme archive.",
                );
                ui.add_space(12.0);
                for template in Template::ALL {
                    if ui.button(format!("New from {}", template.name())).clicked() {
                        self.request(Pending::New(template));
                    }
                }
                if ui.button("Open theme folder…").clicked() {
                    self.request(Pending::Open);
                }
                if ui.button("Import zip…").clicked() {
                    self.request(Pending::Import);
                }
                if let Some((text, _)) = &self.status {
                    ui.add_space(12.0);
                    ui.colored_label(ui.visuals().error_fg_color, text);
                }
            });
            return;
        }
        let ppp = ui.ctx().pixels_per_point();
        egui::ScrollArea::both().show(ui, |ui| {
            let Some(texture) = &self.preview.texture else {
                return;
            };
            let size = texture.resolution_vec2() / ppp;
            let response =
                ui.add(egui::Image::new((texture.id(), size)).sense(egui::Sense::click()));
            if response.clicked()
                && let (Some(position), Some(laid_out)) =
                    (response.interact_pointer_pos(), &self.preview.laid_out)
            {
                let local = position - response.rect.min;
                // Points → pixels → millimetres, at the scale drawn.
                let mm_per_point = ppp / self.preview.px_per_mm;
                let hits = invoicecomposer::hit_test(
                    laid_out,
                    self.page,
                    local.x * mm_per_point,
                    local.y * mm_per_point,
                )
                .unwrap_or_default();
                let element = hits.into_iter().next().map(|tag| tag.element);
                self.tab = Tab::Element;
                self.select(element);
            }
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        // Taken out while shown: an action of the dialog may open another.
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let mut close = false;
        let mut next = Some(dialog.clone());
        egui::Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| match dialog {
            Dialog::Unsaved(action) => {
                ui.heading("Save changes?");
                ui.label("The theme has changes that are not saved.");
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        close = true;
                        if self.save() {
                            self.run(action.clone());
                        }
                    }
                    if ui.button("Don't save").clicked() {
                        close = true;
                        self.run(action.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            }
            Dialog::Export {
                mut format,
                mut include_fonts,
            } => {
                ui.heading("Export theme");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut format, ExportFormat::Zip, "Zip archive");
                    ui.radio_value(&mut format, ExportFormat::Folder, "Folder");
                });
                let fonts: Vec<String> = self
                    .project
                    .as_ref()
                    .map(|p| {
                        p.spec()
                            .font_files()
                            .into_iter()
                            .filter(|font| p.files().contains(font))
                            .collect()
                    })
                    .unwrap_or_default();
                ui.add_space(6.0);
                ui.label(
                    "Font files are left out: sharing a theme does not give anyone the right \
                     to use or pass on its fonts. The theme names them, and whoever opens it \
                     supplies their own licensed copies.",
                );
                if !fonts.is_empty() {
                    ui.checkbox(
                        &mut include_fonts,
                        format!(
                            "I confirm that the licences of these fonts allow me to distribute \
                             them, include them: {}",
                            fonts.join(", ")
                        ),
                    );
                }
                ui.label(
                    egui::RichText::new("Fonts from your font folders are never exported.")
                        .small()
                        .weak(),
                );
                ui.horizontal(|ui| {
                    if ui.button("Export…").clicked() {
                        close = true;
                        self.export(format, include_fonts && !fonts.is_empty());
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
                next = Some(Dialog::Export {
                    format,
                    include_fonts,
                });
            }
            Dialog::Duplicate { mut name } => {
                ui.heading("Duplicate theme");
                ui.label("The copy gets a new id. Save it into a folder of its own.");
                ui.text_edit_singleline(&mut name);
                ui.horizontal(|ui| {
                    if ui.button("Duplicate").clicked() {
                        close = true;
                        if let Some(copy) = self.project.as_ref().map(|p| p.duplicate(&name)) {
                            self.set_project(copy);
                            self.save_as();
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
                next = Some(Dialog::Duplicate { name });
            }
            Dialog::Refused { title, message } => {
                ui.heading(title);
                ui.set_max_width(460.0);
                ui.label(message);
                ui.add_space(6.0);
                if ui.button("OK").clicked() {
                    close = true;
                }
            }
        });
        if !close && self.dialog.is_none() {
            self.dialog = next;
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.project {
            Some(project) => format!(
                "{}{} — {TITLE}",
                project.spec().name,
                if project.is_modified() { " •" } else { "" }
            ),
            None => TITLE.to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Closing the window with unsaved changes asks first.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            if self.project.as_ref().is_some_and(Project::is_modified) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved(Pending::Quit));
            } else {
                self.quitting = true;
            }
        }
        if self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.shortcuts(&ctx);
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| match &self.status {
                Some((text, true)) => {
                    ui.colored_label(ui.visuals().error_fg_color, text);
                }
                Some((text, false)) => {
                    ui.label(text);
                }
                None => {
                    ui.label(
                        egui::RichText::new("Click an element in the preview to edit it.").weak(),
                    );
                }
            });
        });
        egui::Panel::left("preview_controls")
            .default_size(230.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.left_panel(ui));
            });
        if self.project.is_some() {
            egui::Panel::right("inspector")
                .default_size(380.0)
                .min_size(300.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| inspector::show(self, ui));
                });
        }
        self.refresh(&ctx);
        egui::CentralPanel::default().show(ui, |ui| self.central(ui));
        self.dialogs(&ctx);
        // A drag or a text input ends: the next edit is a new undo step.
        let idle = ctx.input(|i| !i.pointer.any_down()) && !ctx.text_edit_focused();
        if idle {
            if let Some(project) = self.project.as_mut() {
                project.seal();
            }
            self.buffers.clear();
        }
        self.update_title(&ctx);
    }
}

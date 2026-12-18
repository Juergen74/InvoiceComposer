//! The designer's core loop as a throw-away egui spike (M6, GUI framework
//! decision): theme + demo document → layout → preview texture, page
//! navigation, zoom, element bounds, click to select (hit test, highlight),
//! and a reload that times the whole loop.
//!
//! ```text
//! cargo run --release -- THEME_DIR DOCUMENT.json [--font-dir DIR]
//! cargo run --release -- THEME_DIR DOCUMENT.json [--font-dir DIR] --bench
//! ```
//!
//! `--bench` runs the loop without a window and prints the times, the
//! number the M7 acceptance (every edit visible within 0.5 s) depends on.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use invoicecomposer::display::{LaidOutDocument, SourceTag};
use invoicecomposer::{Overlays, RenderOptions, Theme, ThemeOptions};

struct Inputs {
    theme_dir: PathBuf,
    document: PathBuf,
    font_dirs: Vec<PathBuf>,
}

/// One pass of the loop: load the theme (as after an edit), lay out.
fn compose(inputs: &Inputs) -> Result<(LaidOutDocument, Duration), String> {
    let start = Instant::now();
    let mut options = ThemeOptions::new();
    for dir in &inputs.font_dirs {
        options = options.with_font_dir(dir);
    }
    let theme = Theme::load_with(&inputs.theme_dir, &options).map_err(|e| e.to_string())?;
    let json = std::fs::read_to_string(&inputs.document).map_err(|e| e.to_string())?;
    let document = invoicecomposer::parse_document(&json).map_err(|e| e.to_string())?;
    let laid_out = invoicecomposer::layout(&document, &theme).map_err(|e| e.to_string())?;
    Ok((laid_out, start.elapsed()))
}

fn render(
    laid_out: &LaidOutDocument,
    page: usize,
    px_per_mm: f32,
    overlays: Overlays,
) -> Result<(egui::ColorImage, Duration), String> {
    let start = Instant::now();
    let mut options = RenderOptions::new(px_per_mm);
    options.overlays = overlays;
    let image =
        invoicecomposer::render_page_with(laid_out, page, &options).map_err(|e| e.to_string())?;
    let size = [image.width as usize, image.height as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, &image.pixels);
    Ok((color, start.elapsed()))
}

struct Studio {
    inputs: Inputs,
    laid_out: Option<LaidOutDocument>,
    error: Option<String>,
    page: usize,
    zoom: f32,
    bounds: bool,
    selected: Option<SourceTag>,
    texture: Option<egui::TextureHandle>,
    timing: String,
    dirty: bool,
}

impl Studio {
    fn reload(&mut self) {
        match compose(&self.inputs) {
            Ok((laid_out, took)) => {
                self.page = self.page.min(laid_out.pages.len().saturating_sub(1));
                self.laid_out = Some(laid_out);
                self.error = None;
                self.timing = format!("load + layout {:.0} ms", took.as_secs_f64() * 1000.0);
            }
            Err(error) => self.error = Some(error),
        }
        self.dirty = true;
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        let Some(laid_out) = &self.laid_out else {
            return;
        };
        let mut overlays = Overlays::default();
        overlays.element_bounds = self.bounds;
        overlays.highlight = self.selected.clone();
        // Rendered at the zoom times the screen's pixel density.
        let px_per_mm = self.zoom * 96.0 / 25.4 * ctx.pixels_per_point();
        match render(laid_out, self.page, px_per_mm, overlays) {
            Ok((image, took)) => {
                self.texture = Some(ctx.load_texture("page", image, egui::TextureOptions::LINEAR));
                self.timing = format!(
                    "{} · render {:.0} ms",
                    self.timing.split(" · ").next().unwrap_or(""),
                    took.as_secs_f64() * 1000.0
                );
            }
            Err(error) => self.error = Some(error),
        }
        self.dirty = false;
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ctx = &ctx;
        egui::Panel::left("controls").show(ui, |ui| {
            ui.heading("Studio spike");
            if ui.button("Reload theme (⌘R)").clicked()
                || ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::R))
            {
                self.reload();
            }
            let pages = self.laid_out.as_ref().map_or(0, |d| d.pages.len());
            ui.horizontal(|ui| {
                if ui.button("◀").clicked() && self.page > 0 {
                    self.page -= 1;
                    self.dirty = true;
                }
                ui.label(format!("page {} of {pages}", self.page + 1));
                if ui.button("▶").clicked() && self.page + 1 < pages {
                    self.page += 1;
                    self.dirty = true;
                }
            });
            if ui
                .add(egui::Slider::new(&mut self.zoom, 0.25..=3.0).text("zoom"))
                .changed()
            {
                self.dirty = true;
            }
            if ui.checkbox(&mut self.bounds, "element bounds").changed() {
                self.dirty = true;
            }
            ui.separator();
            ui.label(&self.timing);
            if let Some(tag) = &self.selected {
                ui.separator();
                ui.label(format!("element: {}", tag.element));
                ui.label(format!("data: {}", tag.data_path.as_deref().unwrap_or("–")));
                let r = tag.rect;
                ui.label(format!(
                    "x {:.1}  y {:.1}  w {:.1}  h {:.1} mm",
                    r.origin.x.to_mm(),
                    r.origin.y.to_mm(),
                    r.size.width.to_mm(),
                    r.size.height.to_mm()
                ));
            }
            if let Some(error) = &self.error {
                ui.colored_label(egui::Color32::RED, error);
            }
        });
        if self.dirty {
            self.refresh(ctx);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::both().show(ui, |ui| {
                let Some(texture) = &self.texture else { return };
                let size = texture.resolution_vec2() / ctx.pixels_per_point();
                let response =
                    ui.add(egui::Image::new((texture.id(), size)).sense(egui::Sense::click()));
                if response.clicked()
                    && let (Some(pos), Some(laid_out)) =
                        (response.interact_pointer_pos(), &self.laid_out)
                {
                    let local = pos - response.rect.min;
                    let mm_per_point = 25.4 / 96.0 / self.zoom;
                    let hits = invoicecomposer::hit_test(
                        laid_out,
                        self.page,
                        local.x * mm_per_point,
                        local.y * mm_per_point,
                    )
                    .unwrap_or_default();
                    self.selected = hits.into_iter().next();
                    self.dirty = true;
                }
            });
        });
    }
}

fn main() -> Result<(), String> {
    let mut positional = Vec::new();
    let mut font_dirs = Vec::new();
    let mut bench = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--font-dir" => font_dirs.push(args.next().ok_or("--font-dir needs a folder")?.into()),
            "--bench" => bench = true,
            _ => positional.push(arg),
        }
    }
    let [theme_dir, document] = positional.as_slice() else {
        return Err(
            "usage: studio-egui-spike THEME_DIR DOCUMENT.json [--font-dir DIR] [--bench]".into(),
        );
    };
    let inputs = Inputs {
        theme_dir: theme_dir.into(),
        document: document.into(),
        font_dirs,
    };
    if bench {
        return run_bench(&inputs);
    }
    let mut studio = Studio {
        inputs,
        laid_out: None,
        error: None,
        page: 0,
        zoom: 1.0,
        bounds: false,
        selected: None,
        texture: None,
        timing: String::new(),
        dirty: true,
    };
    studio.reload();
    eframe::run_native(
        "InvoiceComposer studio spike",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::new(studio))),
    )
    .map_err(|e| e.to_string())
}

/// The edit loop without a window: reload + layout, then render page 1 at
/// 100 % on a 2× screen (≈ 7.6 px/mm) with the selection highlighted.
fn run_bench(inputs: &Inputs) -> Result<(), String> {
    let mut compose_times = Vec::new();
    let mut render_times = Vec::new();
    for _ in 0..10 {
        let (laid_out, took) = compose(inputs)?;
        compose_times.push(took);
        let selected =
            invoicecomposer::hit_test(&laid_out, 0, 150.0, 60.0).map_err(|e| e.to_string())?;
        let mut overlays = Overlays::default();
        overlays.element_bounds = true;
        overlays.highlight = selected.into_iter().next();
        let (_, took) = render(&laid_out, 0, 2.0 * 96.0 / 25.4, overlays)?;
        render_times.push(took);
    }
    let median = |times: &mut Vec<Duration>| {
        times.sort();
        times[times.len() / 2].as_secs_f64() * 1000.0
    };
    println!(
        "median of 10: load + layout {:.1} ms, render {:.1} ms",
        median(&mut compose_times),
        median(&mut render_times)
    );
    Ok(())
}

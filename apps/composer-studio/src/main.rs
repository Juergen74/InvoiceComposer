//! InvoiceComposer Studio: the theme designer (milestone M7).
//!
//! ```text
//! composer-studio [THEME_FOLDER] [--font-dir FOLDER]... [--document INVOICE.json]
//! ```
//!
//! `--font-dir` names folders with fonts that themes name but do not
//! contain (licensed fonts such as Rotis, which are never copied into a
//! theme). The window shows the editing state of [`composer_studio`] and
//! the preview `composer-raster` draws; see `docs/M7_THEME_DESIGNER.md`.

mod app;
mod inspector;

use std::path::PathBuf;

use eframe::egui;

fn main() -> Result<(), String> {
    let mut theme = None;
    let mut font_dirs = Vec::new();
    let mut document = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--font-dir" => font_dirs.push(PathBuf::from(
                args.next().ok_or("--font-dir needs a folder")?,
            )),
            "--document" => {
                document = Some(PathBuf::from(
                    args.next().ok_or("--document needs a JSON file")?,
                ));
            }
            "--help" | "-h" => {
                println!(
                    "usage: composer-studio [THEME_FOLDER] [--font-dir FOLDER]... [--document INVOICE.json]"
                );
                return Ok(());
            }
            other if theme.is_none() && !other.starts_with("--") => {
                theme = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown argument `{other}` (try --help)")),
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(app::TITLE)
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        app::TITLE,
        options,
        Box::new(move |_| {
            Ok(Box::new(app::Studio::new(
                theme.as_deref(),
                font_dirs,
                document.as_deref(),
            )))
        }),
    )
    .map_err(|error| error.to_string())
}

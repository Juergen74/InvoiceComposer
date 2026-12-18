//! Composes a document with a theme into a PDF and, optionally, a preview.
//!
//! ```text
//! cargo run -p invoicecomposer --example compose -- \
//!     THEME_DIR DOCUMENT.json OUT.pdf [--font-dir DIR]... [--preview OUT.ppm]
//! ```
//!
//! `--font-dir` names a folder with font files the theme describes but does
//! not ship (e.g. Rotis for the Classic theme). The preview is written at
//! 150 dpi as a binary PPM, which needs no image library.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use invoicecomposer::{PdfOptions, Theme, ThemeOptions};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut positional = Vec::new();
    let mut options = ThemeOptions::new();
    let mut preview: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--font-dir" => {
                let dir = args.next().ok_or("--font-dir needs a folder")?;
                options = options.with_font_dir(dir);
            }
            "--preview" => preview = Some(args.next().ok_or("--preview needs a file")?.into()),
            _ => positional.push(arg),
        }
    }
    let [theme_dir, document, pdf] = positional.as_slice() else {
        return Err(
            "usage: compose THEME_DIR DOCUMENT.json OUT.pdf [--font-dir DIR]... [--preview OUT.ppm]"
                .into(),
        );
    };
    let theme = Theme::load_with(Path::new(theme_dir), &options).map_err(|e| e.to_string())?;
    for warning in theme.warnings() {
        eprintln!("theme warning: {warning}");
    }
    let json = std::fs::read_to_string(document).map_err(|e| format!("{document}: {e}"))?;
    let document = invoicecomposer::parse_document(&json).map_err(|e| e.to_string())?;
    let (laid_out, warnings) =
        invoicecomposer::layout_with_warnings(&document, &theme).map_err(|e| e.to_string())?;
    for warning in warnings {
        eprintln!("layout warning: {warning}");
    }
    let bytes =
        invoicecomposer::write_pdf(&laid_out, &PdfOptions::default()).map_err(|e| e.to_string())?;
    std::fs::write(pdf, bytes).map_err(|e| format!("{pdf}: {e}"))?;
    if let Some(path) = preview {
        let image =
            invoicecomposer::render_page(&laid_out, 0, 150.0 / 25.4).map_err(|e| e.to_string())?;
        let mut ppm = format!("P6\n{} {}\n255\n", image.width, image.height).into_bytes();
        for [r, g, b, _] in image.pixels.as_chunks::<4>().0 {
            ppm.extend_from_slice(&[*r, *g, *b]);
        }
        std::fs::write(&path, ppm).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

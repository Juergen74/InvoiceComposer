//! The Classic theme for tests, with OFL stand-ins for Rotis.
//!
//! The Classic theme names Rotis Semi Sans, a commercial font that is never
//! committed. Tests copy Source Sans 3 (SIL OFL, committed in
//! `crates/composer-core/tests/fonts/`) into a folder under the Rotis file
//! names and pass it as a font folder. Every baseline of the theme is fixed
//! at 0.8 em, so positions do not depend on the font; only text widths do.
//! `INVOICECOMPOSER_ROTIS_DIR` points the local, ignored tests at the real
//! files instead.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};

use composer_core::model::v1::InvoiceDocument;
use composer_core::theme::{Theme, ThemeOptions};

pub fn workspace_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn classic_dir() -> PathBuf {
    workspace_dir().join("themes/classic")
}

/// A folder with Source Sans 3 under the Rotis file names.
pub fn stand_in_fonts() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(make_stand_in_fonts).clone()
}

fn make_stand_in_fonts() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("classic-stand-in-fonts");
    std::fs::create_dir_all(&dir).unwrap();
    let fonts = workspace_dir().join("crates/composer-core/tests/fonts");
    for (from, to) in [
        ("SourceSans3-Regular.otf", "RotisSemiSansStd.otf"),
        ("SourceSans3-Bold.otf", "RotisSemiSansStd-Bold.otf"),
    ] {
        let bytes = std::fs::read(fonts.join(from)).unwrap();
        let target = dir.join(to);
        // Rewritten only when different, through a rename, so a test binary
        // running at the same time never sees a half-written file.
        if std::fs::read(&target).ok().as_deref() != Some(bytes.as_slice()) {
            let temporary = dir.join(format!("{to}.{}", std::process::id()));
            std::fs::write(&temporary, &bytes).unwrap();
            std::fs::rename(&temporary, &target).unwrap();
        }
    }
    dir
}

/// The Classic theme with the stand-in fonts.
pub fn classic() -> Theme {
    let options = ThemeOptions::new().with_font_dir(stand_in_fonts());
    Theme::load_with(&classic_dir(), &options).unwrap_or_else(|e| panic!("{e}"))
}

/// The Classic theme with the real Rotis files, if `INVOICECOMPOSER_ROTIS_DIR`
/// is set.
pub fn classic_with_rotis() -> Option<Theme> {
    let dir = std::env::var_os("INVOICECOMPOSER_ROTIS_DIR")?;
    let options = ThemeOptions::new().with_font_dir(PathBuf::from(dir));
    Some(Theme::load_with(&classic_dir(), &options).unwrap_or_else(|e| panic!("{e}")))
}

/// A demo document from `demo/`.
pub fn demo(name: &str) -> InvoiceDocument {
    let path = workspace_dir().join("demo").join(format!("{name}.json"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    composer_core::model::from_json(&json).unwrap_or_else(|e| panic!("{name}: {e}"))
}

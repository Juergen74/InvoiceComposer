//! Test fonts: SIL OFL fonts committed in `tests/fonts/` (see the README
//! there). Lato is TrueType with 2000 units per em; Source Sans 3 is CFF
//! with 1000.

#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};

use composer_core::text::FontFace;

pub fn fonts_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fonts")
}

pub fn font_bytes(name: &str) -> Vec<u8> {
    std::fs::read(fonts_dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

pub fn load(name: &str) -> FontFace {
    FontFace::from_bytes(font_bytes(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Lato Regular (TrueType).
pub fn lato() -> FontFace {
    load("Lato-Regular.ttf")
}

/// Source Sans 3 Regular (CFF).
pub fn source_sans() -> FontFace {
    load("SourceSans3-Regular.otf")
}

/// Source Sans 3 Bold (CFF).
pub fn source_sans_bold() -> FontFace {
    load("SourceSans3-Bold.otf")
}

/// Returns a copy of an SFNT font with OS/2 `fsType` replaced. Checksums
/// are not updated; the loader does not verify them.
pub fn with_fs_type(mut data: Vec<u8>, fs_type: u16) -> Vec<u8> {
    let tables = u16::from_be_bytes([data[4], data[5]]) as usize;
    for record in 0..tables {
        let at = 12 + record * 16;
        if &data[at..at + 4] == b"OS/2" {
            let offset =
                u32::from_be_bytes([data[at + 8], data[at + 9], data[at + 10], data[at + 11]])
                    as usize;
            data[offset + 8..offset + 10].copy_from_slice(&fs_type.to_be_bytes());
            return data;
        }
    }
    panic!("no OS/2 table");
}

//! M5 acceptance: theme folders are validated when they are loaded, with an
//! error that names the problem: unknown fields, unknown bindings, paths
//! leaving the folder, missing fonts and SVG features outside the subset.
//! PNG colour information that is ignored is reported (tracked limitation
//! L2).

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::path::{Path, PathBuf};

use composer_core::theme::{SvgError, Theme, ThemeError, ThemeOptions, ThemeWarning};

/// A small valid theme: one font role (Source Sans 3), one text element, a
/// positions table and totals.
const MINIMAL: &str = r##"{
  "format": "invoicecomposer-theme",
  "format_version": 1,
  "id": "4f0c2f3e-0d7b-4b55-9f43-6a2f1c0e9b11",
  "name": "Minimal",
  "page": { "size": "A4" },
  "fonts": { "sans": { "regular": "fonts/SourceSans3-Regular.otf", "bold": "fonts/SourceSans3-Bold.otf" } },
  "colors": { "text": "#000000" },
  "text_styles": { "body": { "font": "sans", "size": 10 } },
  "document_number": { "groups": [2, 2] },
  "elements": [
    { "id": "number", "kind": "text", "x": 20, "y": 20, "w": 100, "h": 6, "style": "body", "text": "{info.number}" },
    ASSET_ELEMENT
    {
      "id": "positions", "kind": "positions_table", "x": 20, "y": 100, "w": 170, "h": 100, "style": "body",
      "row_min_height": 5, "row_gap": 1,
      "columns": [
        { "id": "description", "x": 0, "w": 150, "cell": [{ "text": "{position.description}" }] },
        { "id": "total", "x": 150, "w": 20, "align": "right", "cell": [{ "text": "{position.net_amount}" }] }
      ]
    },
    {
      "id": "totals", "kind": "totals", "x": 120, "y": 210, "w": 70, "h": 40, "style": "body",
      "row_spacing": 5, "row_height": 4,
      "rows": ["net", "vat", "gross"]
    }
  ]
}"##;

/// A fresh theme folder with the test fonts and `theme.json` = `json`.
fn folder(name: &str, json: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("themes")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fonts")).unwrap();
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    for font in ["SourceSans3-Regular.otf", "SourceSans3-Bold.otf"] {
        std::fs::copy(common::fonts_dir().join(font), dir.join("fonts").join(font)).unwrap();
    }
    std::fs::write(dir.join("theme.json"), json).unwrap();
    dir
}

fn minimal(asset_element: &str) -> String {
    MINIMAL.replace("ASSET_ELEMENT", asset_element)
}

fn load(name: &str, json: &str) -> Result<Theme, ThemeError> {
    Theme::load(&folder(name, json))
}

#[test]
fn the_minimal_theme_loads() {
    let theme = load("minimal", &minimal("")).unwrap();
    assert_eq!(theme.name(), "Minimal");
    assert!(theme.warnings().is_empty());
    assert_eq!(
        theme.element_ids().collect::<Vec<_>>(),
        ["number", "positions", "totals"]
    );
    assert!(Theme::check_json(&minimal("")).is_ok());
}

#[test]
fn an_unknown_field_is_an_error_with_its_position() {
    let json = minimal("").replace(
        r#""style": "body", "text""#,
        r#""style": "body", "colour": "red", "text""#,
    );
    match load("unknown-field", &json) {
        Err(ThemeError::UnknownField { field, line, .. }) => {
            assert_eq!(field, "colour");
            assert!(line > 1);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn document_number_groups_are_checked() {
    let with = |groups: &str| minimal("").replace("[2, 2]", groups);
    assert!(load("number-groups", &with("[2, 2]")).is_ok());
    for (name, groups) in [
        ("number-groups-empty", "[]"),
        ("number-groups-zero", "[2, 0]"),
    ] {
        match load(name, &with(groups)) {
            Err(ThemeError::InvalidValue { location, .. }) => {
                assert!(location.contains("document_number"), "{location}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_unknown_binding_is_an_error() {
    let json = minimal("").replace("{info.number}", "{info.numbr}");
    assert!(matches!(
        load("unknown-binding", &json),
        Err(ThemeError::UnknownBinding { binding, .. }) if binding == "info.numbr"
    ));
    // A label outside the fixed list.
    let json = minimal("").replace("{info.number}", "{label.invoice_nr}");
    assert!(matches!(
        load("unknown-label", &json),
        Err(ThemeError::UnknownReference { kind: "label", name, .. }) if name == "invoice_nr"
    ));
    // A position field outside the positions table.
    let json = minimal("").replace("{info.number}", "{position.description}");
    assert!(matches!(
        load("misplaced-binding", &json),
        Err(ThemeError::UnknownBinding { binding, .. }) if binding == "position.description"
    ));
}

/// Themes are free of language: the blocks that held labels and formats
/// are unknown fields.
#[test]
fn themes_have_no_labels_and_no_formats() {
    for block in ["labels", "formats"] {
        let json = minimal("").replace(
            r#""page": {"#,
            &format!(r#""{block}": {{ "de": {{}} }}, "page": {{"#),
        );
        assert!(
            matches!(
                load("language", &json),
                Err(ThemeError::UnknownField { field, .. }) if field == block
            ),
            "{block}"
        );
    }
}

/// An image element shows a file of the theme or an image of the
/// document: one of them, never both.
#[test]
fn an_image_element_has_an_asset_or_a_source() {
    let element = |what: &str| {
        minimal(&format!(
            r#"{{ "id": "logo", "kind": "image", "x": 20, "y": 30, "w": 20, "h": 10{what} }},"#
        ))
    };
    assert!(load("image-source", &element(r#", "source": "logo""#)).is_ok());
    for (name, what) in [
        ("image-nothing", ""),
        (
            "image-both",
            r#", "source": "logo", "asset": "assets/logo.svg""#,
        ),
        ("image-unknown", r#", "source": "stamp""#),
    ] {
        assert!(load(name, &element(what)).is_err(), "{name}");
    }
}

#[test]
fn paths_must_stay_inside_the_theme_folder() {
    for path in ["../outside.png", "/etc/passwd", "assets/../../outside.png"] {
        let element = format!(
            r#"{{ "id": "logo", "kind": "image", "x": 20, "y": 30, "w": 20, "h": 10, "asset": "{path}" }},"#
        );
        assert!(
            matches!(
                load("path-escape", &minimal(&element)),
                Err(ThemeError::PathEscape { path: found }) if found == path
            ),
            "{path}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_out_of_the_folder_is_a_path_escape() {
    let element = r#"{ "id": "logo", "kind": "image", "x": 20, "y": 30, "w": 20, "h": 10, "asset": "assets/logo.png" },"#;
    let dir = folder("symlink-escape", &minimal(element));
    let outside = Path::new(env!("CARGO_TARGET_TMPDIR")).join("outside.png");
    std::fs::write(&outside, b"not read").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("assets/logo.png")).unwrap();
    assert!(matches!(
        Theme::load(&dir),
        Err(ThemeError::PathEscape { .. })
    ));
}

#[test]
fn a_missing_font_names_its_role_and_can_be_supplied_from_a_font_folder() {
    let dir = folder("missing-font", &minimal(""));
    std::fs::remove_file(dir.join("fonts/SourceSans3-Bold.otf")).unwrap();
    assert_eq!(
        Theme::load(&dir).unwrap_err(),
        ThemeError::MissingFont {
            role: "sans".into(),
            path: "fonts/SourceSans3-Bold.otf".into()
        }
    );
    // The user supplies the file: found by its name in a font folder.
    let options = ThemeOptions::new().with_font_dir(common::fonts_dir());
    assert!(Theme::load_with(&dir, &options).is_ok());
}

#[test]
fn svg_features_outside_the_subset_are_errors() {
    for (svg, feature) in [
        (
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><text x="1" y="5">Logo</text></svg>"#,
            "element `text`",
        ),
        (
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><filter id="f"/><rect width="5" height="5" filter="url(#f)"/></svg>"#,
            "element `filter`",
        ),
    ] {
        let element = r#"{ "id": "logo", "kind": "image", "x": 20, "y": 30, "w": 20, "h": 10, "asset": "assets/logo.svg" },"#;
        let dir = folder("svg-subset", &minimal(element));
        std::fs::write(dir.join("assets/logo.svg"), svg).unwrap();
        assert_eq!(
            Theme::load(&dir).unwrap_err(),
            ThemeError::Svg {
                path: "assets/logo.svg".into(),
                error: SvgError::Unsupported {
                    feature: feature.into()
                }
            }
        );
    }
}

#[test]
fn ignored_png_colour_information_is_a_warning() {
    let element = r#"{ "id": "logo", "kind": "image", "x": 20, "y": 30, "w": 20, "h": 10, "asset": "assets/logo.png" },"#;
    let dir = folder("png-gamma", &minimal(element));
    std::fs::write(dir.join("assets/logo.png"), png_with_gamma()).unwrap();
    let theme = Theme::load(&dir).unwrap();
    assert_eq!(
        theme.warnings(),
        [ThemeWarning::ColorProfileIgnored {
            asset: "assets/logo.png".into(),
            chunks: vec!["gAMA"]
        }]
    );
}

/// A 1×1 RGB PNG with a gAMA chunk of 1.0 (linear) and no sRGB chunk.
fn png_with_gamma() -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        let mut crc_input = kind.to_vec();
        crc_input.extend_from_slice(data);
        out.extend_from_slice(&crc_input);
        out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    }
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    // 1×1, 8 bits, RGB.
    chunk(&mut out, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    chunk(&mut out, b"gAMA", &100_000u32.to_be_bytes());
    // zlib stream of one stored block: filter byte 0 and one red pixel.
    let raw = [0u8, 255, 0, 0];
    let mut zlib = vec![0x78, 0x01, 0x01, 4, 0, !4u8, 0xFF];
    zlib.extend_from_slice(&raw);
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[test]
fn the_bundled_theme_json_files_are_valid() {
    for name in ["classic", "modern"] {
        let json = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../themes")
                .join(name)
                .join("theme.json"),
        )
        .unwrap();
        Theme::check_json(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

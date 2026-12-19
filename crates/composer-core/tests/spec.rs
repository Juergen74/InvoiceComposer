//! M7: themes as editable data. `theme.json` reads into a `ThemeSpec` and
//! is written back as canonical text that reads into the same spec; a theme
//! folder read into memory (`ThemeFiles`) resolves to the same theme as the
//! folder loaded from disk, down to the display list.

#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "../../../testdata/themes/bundled.rs"]
mod bundled;
#[path = "../../../testdata/themes/dump.rs"]
mod dump;

use bundled::{THEMES, demo, theme, workspace_dir};
use composer_core::layout::layout;
use composer_core::theme::spec::KindSpec;
use composer_core::theme::{Theme, ThemeError, ThemeFiles, ThemeOptions, ThemeSpec};

fn options(_name: &str) -> ThemeOptions {
    ThemeOptions::new()
}

#[test]
fn canonical_text_reads_back_to_the_same_spec() {
    for name in THEMES {
        let path = workspace_dir().join("themes").join(name).join("theme.json");
        let text = std::fs::read_to_string(path).unwrap();
        let spec = ThemeSpec::from_json(&text).unwrap();
        let canonical = spec.to_json().unwrap();
        assert!(canonical.ends_with("}\n"), "{name}");
        let again = ThemeSpec::from_json(&canonical).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(again, spec, "{name}");
        assert_eq!(again.to_json().unwrap(), canonical, "{name}");
        // The canonical text is itself a valid theme.
        Theme::check_json(&canonical).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn canonical_text_is_compact_and_has_no_superfluous_fractions() {
    let text = std::fs::read_to_string(workspace_dir().join("themes/classic/theme.json")).unwrap();
    let canonical = ThemeSpec::from_json(&text).unwrap().to_json().unwrap();
    assert!(canonical.starts_with(
        "{\n  \"format\": \"invoicecomposer-theme\",\n  \"format_version\": 1,\n  \"id\": "
    ));
    assert!(
        canonical
            .contains("\"return_line\": { \"font\": \"sans\", \"size\": 7, \"color\": \"muted\" }")
    );
    assert!(canonical.contains(
        "    { \"id\": \"heading\", \"kind\": \"heading\", \"x\": 20, \"y\": 97, \"w\": 170, \"h\": 9, \
         \"style\": \"heading\" },\n"
    ));
    assert!(!canonical.contains(".0,") && !canonical.contains(".0 "));
    // Only a single long value makes a line longer than 120 columns.
    for line in canonical.lines().filter(|line| line.chars().count() >= 120) {
        assert_eq!(line.matches("\": ").count(), 1, "{line}");
    }
}

#[test]
fn a_folder_in_memory_resolves_to_the_same_layout() {
    for name in THEMES {
        let folder = workspace_dir().join("themes").join(name);
        let (spec, files) = ThemeFiles::read_folder(&folder).unwrap();
        let from_memory = Theme::from_spec(&spec, &files, &options(name)).unwrap();
        for document in ["domestic", "sixty-positions"] {
            let expected = layout(&demo(document), &theme(name)).unwrap().document;
            let actual = layout(&demo(document), &from_memory).unwrap().document;
            assert_eq!(
                dump::dump(&actual),
                dump::dump(&expected),
                "{name} × {document}"
            );
        }
    }
}

#[test]
fn reading_a_folder_keeps_every_file_but_theme_json() {
    let (_, files) = ThemeFiles::read_folder(&workspace_dir().join("themes/classic")).unwrap();
    let paths: Vec<&str> = files.iter().map(|(path, _)| path).collect();
    assert_eq!(
        paths,
        [
            "README.md",
            "assets/logo-placeholder.svg",
            "fonts/OFL-SourceSans3.txt",
            "fonts/SourceSans3-Bold.otf",
            "fonts/SourceSans3-Regular.otf",
        ]
    );
}

#[test]
fn fonts_missing_from_memory_are_looked_up_in_font_folders() {
    let folder = workspace_dir().join("themes/classic");
    let (spec, mut files) = ThemeFiles::read_folder(&folder).unwrap();
    assert!(files.remove("fonts/SourceSans3-Regular.otf"));
    assert!(files.remove("fonts/SourceSans3-Bold.otf"));
    assert!(matches!(
        Theme::from_spec(&spec, &files, &ThemeOptions::new()),
        Err(ThemeError::MissingFont { .. })
    ));
    let options = ThemeOptions::new().with_font_dir(folder.join("fonts"));
    assert!(Theme::from_spec(&spec, &files, &options).is_ok());
}

#[test]
fn edits_to_the_spec_take_effect_and_are_checked() {
    let (mut spec, files) =
        ThemeFiles::read_folder(&workspace_dir().join("themes/classic")).unwrap();
    let options = ThemeOptions::new();
    let heading = spec.element_mut("heading").unwrap();
    assert!(matches!(heading.kind, KindSpec::Heading { .. }));
    *heading.kind.frame_mut()[1] += 5.0;
    let theme = Theme::from_spec(&spec, &files, &options).unwrap();
    let before = layout(&demo("domestic"), &bundled::theme("classic"))
        .unwrap()
        .document;
    let after = layout(&demo("domestic"), &theme).unwrap().document;
    assert_ne!(dump::dump(&before), dump::dump(&after));

    // Values are checked exactly as when loading a folder.
    *spec.element_mut("heading").unwrap().kind.frame_mut()[2] = 0.0005;
    assert!(matches!(
        Theme::from_spec(&spec, &files, &options),
        Err(ThemeError::InvalidValue { .. })
    ));
}

#[test]
fn referenced_files_list_fonts_then_assets() {
    let text = std::fs::read_to_string(workspace_dir().join("themes/classic/theme.json")).unwrap();
    let spec = ThemeSpec::from_json(&text).unwrap();
    assert_eq!(
        spec.referenced_files(),
        [
            "fonts/SourceSans3-Regular.otf",
            "fonts/SourceSans3-Bold.otf",
            "assets/logo-placeholder.svg",
        ]
    );
    assert_eq!(
        spec.font_files(),
        [
            "fonts/SourceSans3-Regular.otf",
            "fonts/SourceSans3-Bold.otf"
        ]
    );
}

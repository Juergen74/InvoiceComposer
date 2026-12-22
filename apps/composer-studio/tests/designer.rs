//! M7 acceptance, without a window:
//!
//! - A theme made in the designer is saved as a folder that loads unchanged:
//!   its `theme.json` equals `tests/expected/edited-classic/theme.json` byte
//!   for byte on every CI platform, and the folder loaded from disk lays out
//!   exactly as the theme in the designer (the same display list).
//! - Invalid input (a font that may not be embedded, an SVG with text, a
//!   frame off the page) is refused with the composer's own error text and
//!   leaves the theme and its history unchanged.
//! - Undo and redo; a drag is one undo step.
//! - Export leaves font files out unless included on purpose; zip export
//!   and import round-trip; unsafe archives are refused.
//! - Saving replaces a theme folder atomically and never writes into a
//!   folder that holds something else.
//!
//! After an intended change of the expected `theme.json`, rewrite it with
//! `INVOICECOMPOSER_BLESS=1 cargo test -p composer-studio --test designer`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use composer_studio::bundled::Template;
use composer_studio::columns;
use composer_studio::documents;
use composer_studio::{Block, Edit, ExportFormat, Face, FontSource, Project, StudioError};
use invoicecomposer::theme_spec::{ElementSpec, ImageSourceSpec, KindSpec, TextStyleSpec};
use invoicecomposer::{Theme, ThemeError, ThemeOptions, TotalRole};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn data(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(name),
    )
    .unwrap()
}

/// A new, empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("designer")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The bundled Classic theme as it is in the repository (fixed id).
fn classic() -> Project {
    Project::import(&workspace().join("themes/classic"), &[]).unwrap()
}

fn style(project: &Project, name: &str) -> TextStyleSpec {
    project.spec().text_styles[name].clone()
}

/// A new decoration: an image element that shows a file of the theme.
fn ornament(project: &Project) -> ElementSpec {
    let mut element = project.new_block(Block::Image, None);
    element.id = "ornament".into();
    element
}

/// The edits of the round-trip test: one of each kind the designer offers.
fn edit_classic(project: &mut Project) {
    let edits = [
        Edit::Rename {
            name: "Studio round trip".into(),
        },
        Edit::Describe {
            description: "Made by the designer's acceptance test.".into(),
        },
        Edit::MoveElement {
            element: "heading".into(),
            frame: [20.0, 99.5, 170.0, 10.0],
        },
        Edit::SetColor {
            name: "accent".into(),
            value: "#a0522d".into(),
        },
        Edit::SetTextStyle {
            name: "heading".into(),
            style: TextStyleSpec {
                size: 20.5,
                ..style(project, "heading")
            },
        },
        Edit::SetFlowBottom {
            flow_bottom: Some(265.0),
        },
        Edit::AddElement {
            element: ornament(project),
            index: None,
            image: Some(("ornament.svg".into(), data("exported-logo.svg"))),
        },
        Edit::ReplaceImage {
            element: "ornament".into(),
            file_name: "Neues Ornament.svg".into(),
            bytes: data("logo.svg"),
        },
    ];
    for edit in edits {
        assert_eq!(project.apply(edit.clone()), Ok(true), "{edit:?}");
        project.seal();
    }
}

#[test]
fn a_theme_made_in_the_designer_loads_unchanged() {
    let mut project = classic();
    edit_classic(&mut project);
    assert!(project.is_modified());
    let folder = scratch("round-trip").join("Studio round trip");
    project.save_as(&folder).unwrap();
    assert!(!project.is_modified());
    assert_eq!(project.folder(), Some(folder.as_path()));

    // theme.json, byte for byte, on every platform.
    let saved = std::fs::read_to_string(folder.join("theme.json")).unwrap();
    let expected_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected/edited-classic/theme.json");
    if std::env::var_os("INVOICECOMPOSER_BLESS").is_some() {
        std::fs::create_dir_all(expected_path.parent().unwrap()).unwrap();
        std::fs::write(&expected_path, &saved).unwrap();
    }
    let expected = std::fs::read_to_string(&expected_path).unwrap();
    assert_eq!(saved, expected);

    // The new picture is in the folder, the one it replaced is gone.
    assert_eq!(
        std::fs::read(folder.join("assets/Neues_Ornament.svg")).unwrap(),
        data("logo.svg")
    );
    assert!(!folder.join("assets/ornament.svg").exists());
    // The fonts are the bundled ones.
    for font in ["SourceSans3-Regular.otf", "SourceSans3-Bold.otf"] {
        assert_eq!(
            std::fs::read(folder.join("fonts").join(font)).unwrap(),
            std::fs::read(workspace().join("themes/classic/fonts").join(font)).unwrap()
        );
    }

    // Loaded from disk by the library, the theme lays out exactly as in the
    // designer.
    let loaded = Theme::load(&folder).unwrap();
    for demo in ["domestic", "sixty-positions"] {
        let document = documents::demo(demo).unwrap();
        let (in_designer, _) = project.layout(&document).unwrap();
        let from_disk = invoicecomposer::layout(&document, &loaded).unwrap();
        assert_eq!(from_disk, in_designer, "{demo}");
    }
    // And it reopens as the same data.
    let reopened = Project::open(&folder, &[]).unwrap();
    assert_eq!(reopened.spec(), project.spec());
    assert_eq!(reopened.files(), project.files());
    assert!(!reopened.is_modified());
}

#[test]
fn edits_change_the_layout() {
    let mut project = classic();
    let document = documents::demo("domestic").unwrap();
    let (before, _) = project.layout(&document).unwrap();
    project
        .apply(Edit::MoveElement {
            element: "heading".into(),
            frame: [20.0, 120.0, 170.0, 9.0],
        })
        .unwrap();
    let (after, _) = project.layout(&document).unwrap();
    assert_ne!(before, after);
    // Values are put on the 1/1000 mm grid.
    project
        .apply(Edit::MoveElement {
            element: "heading".into(),
            frame: [20.000_4, 120.123_456, 170.0, 9.0],
        })
        .unwrap();
    assert_eq!(
        project.spec().element("heading").unwrap().kind.frame(),
        [20.0, 120.123, 170.0, 9.0]
    );
}

/// The error an invalid edit is refused with, after checking that it
/// changed nothing.
fn refused(project: &mut Project, edit: Edit) -> ThemeError {
    let spec = project.spec().clone();
    let files = project.files().clone();
    let (undo, modified) = (project.can_undo(), project.is_modified());
    let result = project.apply(edit);
    assert_eq!(project.spec(), &spec);
    assert_eq!(project.files(), &files);
    assert_eq!(
        (project.can_undo(), project.is_modified()),
        (undo, modified)
    );
    assert!(project.theme().is_ok());
    match result {
        Err(StudioError::Theme(error)) => error,
        other => panic!("expected a theme error, got {other:?}"),
    }
}

/// Source Sans 3 with OS/2 `fsType` = 2: restricted licence embedding.
fn not_embeddable_font() -> Vec<u8> {
    let mut font =
        std::fs::read(workspace().join("themes/classic/fonts/SourceSans3-Bold.otf")).unwrap();
    let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
    let record = (0..tables)
        .map(|index| 12 + index * 16)
        .find(|&at| &font[at..at + 4] == b"OS/2")
        .unwrap();
    let offset = u32::from_be_bytes(font[record + 8..record + 12].try_into().unwrap()) as usize;
    font[offset + 8..offset + 10].copy_from_slice(&2u16.to_be_bytes());
    font
}

#[test]
fn invalid_input_is_refused_with_the_composers_error() {
    let mut project = classic();

    let error = refused(
        &mut project,
        Edit::SetFontFile {
            role: "sans".into(),
            face: Face::Bold,
            file_name: "Restricted-Bold.otf".into(),
            bytes: not_embeddable_font(),
        },
    );
    assert!(matches!(error, ThemeError::Font { .. }), "{error}");
    assert!(
        error.to_string().contains("fonts/Restricted-Bold.otf"),
        "{error}"
    );
    assert!(error.to_string().contains("embed"), "{error}");

    let ornament = ornament(&project);
    let error = refused(
        &mut project,
        Edit::AddElement {
            element: ornament,
            index: None,
            image: Some(("text.svg".into(), data("text.svg"))),
        },
    );
    assert!(matches!(error, ThemeError::Svg { .. }), "{error}");
    assert!(
        error.to_string().starts_with("SVG `assets/text.svg`: "),
        "{error}"
    );

    let error = refused(
        &mut project,
        Edit::MoveElement {
            element: "heading".into(),
            frame: [20.0, 290.0, 170.0, 9.0],
        },
    );
    assert_eq!(
        error.to_string(),
        "element `heading` lies partly outside the page"
    );

    let error = refused(
        &mut project,
        Edit::SetColor {
            name: "accent".into(),
            value: "blue".into(),
        },
    );
    assert!(matches!(error, ThemeError::InvalidValue { .. }), "{error}");

    let mut heading = project.spec().element("heading").unwrap().clone();
    *heading.kind.style_mut().unwrap() = "no_such_style".into();
    let error = refused(&mut project, Edit::SetElement { element: heading });
    assert_eq!(
        error.to_string(),
        "element `heading`: unknown style `no_such_style`"
    );

    // Structural mistakes are refused too, without touching the theme.
    // The logo is not the theme's to replace.
    assert!(matches!(
        project.apply(Edit::ReplaceImage {
            element: "logo".into(),
            file_name: "logo.svg".into(),
            bytes: data("logo.svg"),
        }),
        Err(StudioError::Refused(_))
    ));
    assert!(matches!(
        project.apply(Edit::MoveElement {
            element: "nothing".into(),
            frame: [0.0; 4]
        }),
        Err(StudioError::Refused(_))
    ));
    assert!(!project.can_undo());
}

#[test]
fn undo_and_redo_restore_the_theme() {
    let mut project = classic();
    let original = project.spec().clone();
    // A drag: many edits of one value, one undo step.
    for y in [98.0, 99.0, 100.0, 101.0] {
        project
            .apply(Edit::MoveElement {
                element: "heading".into(),
                frame: [20.0, y, 170.0, 9.0],
            })
            .unwrap();
    }
    project.seal();
    let dragged = project.spec().clone();
    project
        .apply(Edit::SetColor {
            name: "accent".into(),
            value: "#000000".into(),
        })
        .unwrap();
    let coloured = project.spec().clone();

    assert!(project.undo());
    assert_eq!(project.spec(), &dragged);
    assert!(project.undo());
    assert_eq!(project.spec(), &original);
    assert!(!project.undo());
    assert!(project.redo());
    assert!(project.redo());
    assert_eq!(project.spec(), &coloured);
    assert!(!project.redo());

    // A new edit after undo drops the redo steps.
    assert!(project.undo());
    project
        .apply(Edit::Rename {
            name: "Other".into(),
        })
        .unwrap();
    assert!(!project.can_redo());

    // An edit that changes nothing is not a step.
    assert_eq!(
        project.apply(Edit::Rename {
            name: "Other".into()
        }),
        Ok(false)
    );
}

#[test]
fn undo_back_to_the_saved_state_is_not_modified() {
    let folder = scratch("undo-saved").join("theme");
    let mut project = classic();
    project.save_as(&folder).unwrap();
    project
        .apply(Edit::Rename {
            name: "Changed".into(),
        })
        .unwrap();
    assert!(project.is_modified());
    project.undo();
    assert!(!project.is_modified());
}

#[test]
fn export_leaves_fonts_out_unless_included() {
    let mut project = classic();
    edit_classic(&mut project);
    let dir = scratch("export");

    // Folder, default: no font files.
    let report = project
        .export(&dir.join("without-fonts"), ExportFormat::Folder, false)
        .unwrap();
    assert_eq!(
        report.fonts_left_out,
        [
            "fonts/SourceSans3-Bold.otf",
            "fonts/SourceSans3-Regular.otf"
        ]
    );
    assert!(report.fonts_not_in_theme.is_empty());
    assert!(
        !dir.join("without-fonts/fonts/SourceSans3-Bold.otf")
            .exists()
    );
    assert!(
        dir.join("without-fonts/assets/Neues_Ornament.svg")
            .is_file()
    );
    assert!(
        dir.join("without-fonts/fonts/OFL-SourceSans3.txt")
            .is_file()
    );
    // Such a theme names its fonts; whoever opens it supplies them.
    let imported = Project::import(&dir.join("without-fonts"), &[]).unwrap();
    assert!(matches!(
        imported.theme(),
        Err(ThemeError::MissingFont { .. })
    ));
    assert!(
        imported
            .font_status()
            .iter()
            .all(|status| status.source == FontSource::Missing)
    );
    let with_font_dir = Project::import(
        &dir.join("without-fonts"),
        &[workspace().join("themes/classic/fonts")],
    )
    .unwrap();
    assert!(with_font_dir.theme().is_ok());

    // Zip, default: no font files; the archive imports as the same theme.
    let zip = dir.join("Studio theme.zip");
    let report = project.export(&zip, ExportFormat::Zip, false).unwrap();
    assert_eq!(report.fonts_left_out.len(), 2);
    let imported = Project::import(&zip, &[]).unwrap();
    assert_eq!(imported.spec(), project.spec());
    assert!(!imported.files().contains("fonts/SourceSans3-Regular.otf"));

    // Zip with the fonts (after the user confirmed the right to distribute
    // them): the same theme, files and all.
    let report = project
        .export(&dir.join("with-fonts.zip"), ExportFormat::Zip, true)
        .unwrap();
    assert!(report.fonts_left_out.is_empty());
    let imported = Project::import(&dir.join("with-fonts.zip"), &[]).unwrap();
    assert_eq!(imported.spec(), project.spec());
    assert_eq!(imported.files(), project.files());
    assert!(imported.theme().is_ok());
    // The same theme gives the same archive, byte for byte.
    project
        .export(&dir.join("again.zip"), ExportFormat::Zip, true)
        .unwrap();
    let again = std::fs::read(dir.join("again.zip")).unwrap();
    let first = std::fs::read(dir.join("with-fonts.zip")).unwrap();
    // The top folder is named after the file: compare two exports with
    // the same name.
    project
        .export(&dir.join("sub/with-fonts.zip"), ExportFormat::Zip, true)
        .unwrap();
    assert_eq!(
        std::fs::read(dir.join("sub/with-fonts.zip")).unwrap(),
        first
    );
    assert_ne!(again, first);
}

#[test]
fn fonts_from_a_font_folder_are_never_exported() {
    // A theme that names fonts it does not ship (as a theme with a
    // commercial font does): Classic without its font files, which the
    // user supplies from a font folder.
    let theme = scratch("folder-fonts").join("theme");
    let original = workspace().join("themes/classic");
    std::fs::create_dir_all(&theme).unwrap();
    std::fs::copy(original.join("theme.json"), theme.join("theme.json")).unwrap();
    let fonts = original.join("fonts");
    let project = Project::open(&theme, &[]).unwrap();
    assert!(matches!(
        project.theme(),
        Err(ThemeError::MissingFont { .. })
    ));
    let mut project = project;
    project.set_font_dirs(std::slice::from_ref(&fonts));
    assert!(project.theme().is_ok());
    assert!(
        project
            .font_status()
            .iter()
            .all(|status| status.source == FontSource::FontFolder(fonts.clone()))
    );
    let dir = scratch("folder-fonts-export");
    let report = project
        .export(&dir.join("theme"), ExportFormat::Folder, true)
        .unwrap();
    assert_eq!(
        report.fonts_not_in_theme,
        [
            "fonts/SourceSans3-Regular.otf",
            "fonts/SourceSans3-Bold.otf"
        ]
    );
    assert!(!dir.join("theme/fonts/SourceSans3-Regular.otf").exists());
}

/// Every file of a folder, relative to it, without `theme.json`.
fn files_of(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path != folder.join("theme.json") {
                files.push(path.strip_prefix(folder).unwrap().to_path_buf());
            }
        }
    }
    files.sort();
    files
}

#[test]
fn bundled_themes_are_unchanged_by_the_designer() {
    // Opening a bundled theme and saving it without edits keeps every
    // file, and the saved theme lays out exactly as the original.
    for name in ["classic", "modern"] {
        let original = workspace().join("themes").join(name);
        let mut project = Project::open(&original, &[]).unwrap();
        // Give it a folder of its own and save.
        let copy = scratch(&format!("{name}-copy")).join(name);
        project.save_as(&copy).unwrap();
        let before = Theme::load_with(&original, &ThemeOptions::new()).unwrap();
        let after = Theme::load_with(&copy, &ThemeOptions::new()).unwrap();
        for demo in ["domestic", "international", "sixty-positions"] {
            let document = documents::demo(demo).unwrap();
            assert_eq!(
                invoicecomposer::layout(&document, &after).unwrap(),
                invoicecomposer::layout(&document, &before).unwrap(),
                "{name} {demo}"
            );
        }
        let files = files_of(&original);
        assert_eq!(files_of(&copy), files, "{name}");
        for file in files {
            assert_eq!(
                std::fs::read(copy.join(&file)).unwrap(),
                std::fs::read(original.join(&file)).unwrap(),
                "{name} {}",
                file.display()
            );
        }
    }
}

#[test]
fn saving_replaces_the_theme_folder_and_nothing_else() {
    let dir = scratch("save");
    let folder = dir.join("theme");
    let mut project = classic();
    project.save_as(&folder).unwrap();
    let element = ornament(&project);
    project
        .apply(Edit::AddElement {
            element,
            index: None,
            image: Some(("ornament.svg".into(), data("logo.svg"))),
        })
        .unwrap();
    project.save().unwrap();
    assert!(folder.join("assets/ornament.svg").is_file());
    project
        .apply(Edit::RemoveElement {
            element: "ornament".into(),
        })
        .unwrap();
    project.save().unwrap();
    assert!(!folder.join("assets/ornament.svg").exists());
    // No leftovers next to the folder.
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["theme"]);

    // Save as never writes into a folder that holds other things.
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("notes.txt"), "mine").unwrap();
    assert!(matches!(
        project.save_as(&other),
        Err(StudioError::Refused(_))
    ));
    assert_eq!(
        std::fs::read_to_string(other.join("notes.txt")).unwrap(),
        "mine"
    );
    // Nor over another theme.
    assert!(matches!(
        classic().save_as(&folder),
        Err(StudioError::Refused(_))
    ));
    // An empty folder is fine.
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    classic().save_as(&empty).unwrap();
    assert!(empty.join("theme.json").is_file());
    // A new theme cannot be saved without a folder.
    let mut new = Project::from_template(Template::Modern, &[]).unwrap();
    assert!(matches!(new.save(), Err(StudioError::Refused(_))));
}

#[test]
fn templates_and_duplicates_get_new_ids() {
    for template in Template::ALL {
        let project = Project::from_template(template, &[]).unwrap();
        assert!(project.theme().is_ok(), "{}", template.name());
        assert!(project.is_modified());
        assert_eq!(project.folder(), None);
        let (bundled, _) = template.load().unwrap();
        assert_ne!(project.spec().id, bundled.id);
        assert_eq!(project.spec().id.len(), 36);
        let copy = project.duplicate("Copy");
        assert_ne!(copy.spec().id, project.spec().id);
        assert_eq!(copy.spec().name, "Copy");
        assert_eq!(copy.files(), project.files());
    }
}

#[test]
fn a_sample_pdf_is_written() {
    let project = classic();
    let pdf = project
        .sample_pdf(&documents::demo("twelve-positions").unwrap())
        .unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7"));
}

#[test]
fn every_demo_document_parses() {
    for (name, _) in documents::DEMOS {
        documents::demo(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    assert!(documents::demo("nothing").is_err());
}

#[test]
fn every_demo_document_shows_the_side_image() {
    let project = classic();
    for (name, _) in documents::DEMOS {
        let (laid_out, _) = project.layout(&documents::demo(name).unwrap()).unwrap();
        assert!(
            laid_out.pages[0]
                .items
                .iter()
                .any(|item| item.source.element == "side_image"),
            "{name}"
        );
    }
}

/// InvoiceTool sends no amount still to pay, so the samples show none.
#[test]
fn no_demo_document_has_an_amount_still_to_pay() {
    for (name, json) in documents::DEMOS {
        let file = invoicecomposer::parse_document(json).unwrap();
        let sample = documents::demo(name).unwrap();
        assert_eq!(sample.totals.len(), file.totals.len() - 1, "{name}");
        assert!(sample.totals.iter().all(|t| t.role != TotalRole::Due));
    }
}

/// `(id, x, w)` of the table's columns after column `id` was resized.
fn resized(project: &mut Project, id: &str, width: f64) -> Vec<(String, f64, f64)> {
    let mut table = project.spec().element("positions").unwrap().clone();
    let KindSpec::PositionsTable { w, columns, .. } = &mut table.kind else {
        panic!("positions is a table");
    };
    let index = columns.iter().position(|column| column.id == id).unwrap();
    columns::set_width(columns, index, width, *w);
    let after = columns
        .iter()
        .map(|column| (column.id.clone(), column.x, column.w))
        .collect();
    project.apply(Edit::SetElement { element: table }).unwrap();
    after
}

/// The description gives or takes the space, the columns between move, and
/// the table stays closed and as wide as it was.
#[test]
fn resizing_a_column_moves_the_others() {
    let widths = |columns: &[(String, f64, f64)]| -> Vec<f64> {
        let mut x = 0.0;
        for (id, left, width) in columns {
            assert!((left - x).abs() < 1e-6, "{id} starts at {left}, not {x}");
            x += width;
        }
        assert!(x <= 170.0 + 1e-6, "{x}");
        columns.iter().map(|(_, _, width)| *width).collect()
    };
    let mut project = classic();
    // Right of the description, left of it, and far too wide.
    let wider = resized(&mut project, "unit", 22.0);
    assert_eq!(widths(&wider), [8.0, 71.0, 16.0, 22.0, 21.0, 11.0, 21.0]);
    let number = resized(&mut project, "number", 10.0);
    assert_eq!(widths(&number), [10.0, 69.0, 16.0, 22.0, 21.0, 11.0, 21.0]);
    // The description has no room to grow, but may shrink and grow back.
    let full = resized(&mut project, "description", 90.0);
    assert_eq!(widths(&full), widths(&number));
    let narrower = resized(&mut project, "description", 60.0);
    assert_eq!(
        widths(&narrower),
        [10.0, 60.0, 16.0, 22.0, 21.0, 11.0, 21.0]
    );
    assert_eq!(resized(&mut project, "description", 90.0), full);
    // The limits leave every column room for text.
    let limit = resized(&mut project, "amount", 500.0);
    assert_eq!(widths(&limit)[1], 4.0);
    let limit = resized(&mut project, "amount", 0.0);
    assert_eq!(widths(&limit)[6], 2.0);
}

#[test]
fn kind_specific_fields_are_edited_as_a_whole_element() {
    let mut project = classic();
    let mut table = project.spec().element("positions").unwrap().clone();
    let KindSpec::PositionsTable { row_gap, .. } = &mut table.kind else {
        panic!("positions is a table");
    };
    *row_gap += 1.0;
    let expected = *row_gap;
    project.apply(Edit::SetElement { element: table }).unwrap();
    let KindSpec::PositionsTable { row_gap, .. } =
        &project.spec().element("positions").unwrap().kind
    else {
        panic!("positions is a table");
    };
    assert_eq!(*row_gap, expected);
}

/// The block list: blocks are added, duplicated, reordered and removed,
/// each one undo step; a removed image takes its file along.
#[test]
fn blocks_are_added_duplicated_reordered_and_removed() {
    let mut project = classic();
    let count = project.spec().elements.len();
    let document = documents::demo("domestic").unwrap();

    // An image as design apps export it: an XML declaration, a DOCTYPE line
    // and a shadow as a PNG inside the SVG.
    let logo = data("exported-logo.svg");
    let proportions = composer_studio::project::proportions("company-logo.svg", &logo).unwrap();
    assert!((proportions - 4.0).abs() < 1e-3, "{proportions}");
    let mut image = project.new_block(Block::Image, Some(proportions));
    image.id = project.new_element_id("Company Logo");
    assert_eq!(image.id, "company_logo");
    assert!(
        project
            .apply(Edit::AddElement {
                element: image,
                index: None,
                image: Some(("company-logo.svg".into(), logo)),
            })
            .unwrap()
    );
    let added = project.spec().element("company_logo").unwrap();
    let KindSpec::Image {
        asset: Some(asset), ..
    } = &added.kind
    else {
        panic!("an image of the theme");
    };
    assert_eq!(asset, "assets/company-logo.svg");
    let [_, _, w, h] = added.kind.frame();
    assert!((w / h - proportions).abs() < 0.01);
    let (laid_out, _) = project.layout(&document).unwrap();
    let images = laid_out.pages[0]
        .items
        .iter()
        .filter(|item| item.source.element == "company_logo")
        .filter(|item| {
            matches!(
                item.primitive,
                invoicecomposer::display::Primitive::Image { .. }
            )
        })
        .count();
    assert_eq!(images, 1, "the embedded PNG is drawn");

    for block in [Block::Text, Block::Rect, Block::Line] {
        let element = project.new_block(block, None);
        assert_eq!(element.id, block.name());
        project
            .apply(Edit::AddElement {
                element,
                index: None,
                image: None,
            })
            .unwrap();
    }
    assert_eq!(project.spec().elements.len(), count + 4);
    project.layout(&document).unwrap();

    // Duplicate right after the original, with a new id.
    let copy = project.duplicate_element("text").unwrap();
    assert_eq!(copy.id, "text_2");
    let at = project
        .spec()
        .elements
        .iter()
        .position(|e| e.id == "text")
        .unwrap();
    project
        .apply(Edit::AddElement {
            element: copy,
            index: Some(at + 1),
            image: None,
        })
        .unwrap();
    assert_eq!(project.spec().elements[at + 1].id, "text_2");

    // Reorder: to the bottom of the painting order.
    project
        .apply(Edit::ReorderElement {
            element: "text_2".into(),
            index: 0,
        })
        .unwrap();
    assert_eq!(project.spec().elements[0].id, "text_2");

    // A duplicate id is refused.
    let mut twice = project.new_block(Block::Line, None);
    twice.id = "line".into();
    assert!(matches!(
        project.apply(Edit::AddElement {
            element: twice,
            index: None,
            image: None,
        }),
        Err(StudioError::Refused(_))
    ));

    // Removing the image removes its file.
    project
        .apply(Edit::RemoveElement {
            element: "company_logo".into(),
        })
        .unwrap();
    assert!(project.spec().element("company_logo").is_none());
    assert!(!project.files().contains("assets/company-logo.svg"));

    // Each change was one undo step: back to the template.
    while project.can_undo() {
        project.undo();
    }
    assert_eq!(project.spec(), classic().spec());
    assert_eq!(project.files(), classic().files());
}

/// The logo and the side image are places for the document's images: they
/// add no file to the theme.
#[test]
fn logo_and_side_image_blocks_show_the_images_of_the_document() {
    let mut project = classic();
    let files = project.files().clone();
    let document = documents::demo("single-position").unwrap();
    for (block, id, expected) in [
        (Block::Logo, "logo_2", ImageSourceSpec::Logo),
        (Block::SideImage, "side_image_2", ImageSourceSpec::SideImage),
    ] {
        let element = project.new_block(block, None);
        assert_eq!(element.id, id);
        assert!(matches!(
            element.kind,
            KindSpec::Image { source: Some(source), asset: None, .. } if source == expected
        ));
        project
            .apply(Edit::AddElement {
                element,
                index: None,
                image: None,
            })
            .unwrap();
        let (laid_out, _) = project.layout(&document).unwrap();
        assert!(
            laid_out.pages[0]
                .items
                .iter()
                .any(|item| item.source.element == id),
            "{id}"
        );
    }
    assert_eq!(project.files(), &files);
}

/// An element another one is placed below cannot be removed, and the
/// painting order cannot put an element before the one it is placed below.
#[test]
fn anchors_keep_blocks_in_place() {
    let mut project = classic();
    let (dependent, below) = project
        .spec()
        .elements
        .iter()
        .find_map(|e| e.kind.anchor().map(|a| (e.id.clone(), a.below.clone())))
        .expect("Classic places an element below another");
    let result = project.apply(Edit::RemoveElement {
        element: below.clone(),
    });
    match result {
        Err(StudioError::Refused(message)) => {
            assert!(message.contains(&dependent), "{message}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    refused(
        &mut project,
        Edit::ReorderElement {
            element: dependent,
            index: 0,
        },
    );
}

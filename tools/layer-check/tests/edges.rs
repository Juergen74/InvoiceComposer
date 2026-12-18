//! The real workspace passes, and each kind of forbidden edge is rejected,
//! using deliberately broken manifests in small fixture workspaces.

// Clippy exempts only `#[test]` functions, not their helpers.
#![allow(clippy::expect_used)]

mod fixture;

use std::path::Path;

use layer_check::{check, check_modules, read_metadata};

fn problems(test: &str, extra: &[(&str, &str)], without: Option<(&str, &str)>) -> Vec<String> {
    let manifest = fixture::workspace(test, extra, without);
    check(&read_metadata(&manifest).expect("fixture metadata")).problems
}

#[test]
fn this_workspace_has_the_documented_graph() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let outcome = check(&read_metadata(&root.join("Cargo.toml")).expect("metadata"));
    assert_eq!(outcome.problems, Vec::<String>::new());
    assert_eq!(
        check_modules(&root.join("crates/composer-core/src")),
        Vec::<String>::new()
    );
}

#[test]
fn the_documented_graph_is_accepted() {
    assert_eq!(problems("accepted", &[], None), Vec::<String>::new());
}

#[test]
fn pdf_depending_on_raster_is_rejected() {
    assert_eq!(
        problems(
            "pdf_to_raster",
            &[(
                "composer-pdf",
                "composer-raster = { path = \"../composer-raster\" }"
            )],
            None
        ),
        ["composer-pdf: forbidden workspace normal dependency `composer-raster`"]
    );
}

#[test]
fn raster_depending_on_pdf_is_rejected() {
    assert_eq!(
        problems(
            "raster_to_pdf",
            &[(
                "composer-raster",
                "[dev-dependencies]\ncomposer-pdf = { path = \"../composer-pdf\" }"
            )],
            None
        ),
        ["composer-raster: forbidden workspace dev dependency `composer-pdf`"]
    );
}

#[test]
fn core_depending_on_the_facade_is_rejected() {
    assert_eq!(
        problems(
            "core_to_facade",
            &[(
                "composer-core",
                "invoicecomposer = { path = \"../invoicecomposer\" }"
            )],
            None
        ),
        ["composer-core: forbidden workspace normal dependency `invoicecomposer`"]
    );
}

#[test]
fn a_library_depending_on_a_gui_crate_is_rejected() {
    for (member, gui) in [
        ("composer-core", "egui"),
        ("composer-pdf", "eframe"),
        ("composer-raster", "winit"),
        ("invoicecomposer", "iced"),
    ] {
        assert_eq!(
            problems(
                &format!("gui_{gui}"),
                &[(member, &format!("{gui} = \"1\""))],
                None
            ),
            [format!(
                "{member}: library crate depends on GUI crate `{gui}` (normal); only applications may"
            )]
        );
    }
}

#[test]
fn the_application_may_use_a_gui_framework_but_not_bypass_the_facade() {
    assert_eq!(
        problems(
            "app_gui",
            &[("composer-studio", "eframe = \"0.38\"\nrfd = \"0.18\"")],
            None
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        problems(
            "app_bypass",
            &[(
                "composer-studio",
                "composer-core = { path = \"../composer-core\" }"
            )],
            None
        ),
        ["composer-studio: forbidden workspace normal dependency `composer-core`"]
    );
    assert_eq!(
        problems(
            "app_other_gui",
            &[("composer-studio", "iced = \"0.14\"")],
            None
        ),
        ["composer-studio: forbidden external normal dependency `iced`"]
    );
}

#[test]
fn a_renamed_gui_crate_is_still_rejected() {
    assert_eq!(
        problems(
            "gui_renamed",
            &[(
                "composer-raster",
                "pixels = { package = \"softbuffer\", version = \"0.4\" }"
            )],
            None
        ),
        [
            "composer-raster: library crate depends on GUI crate `softbuffer` (normal); only applications may"
        ]
    );
}

#[test]
fn a_forbidden_external_edge_is_rejected() {
    assert_eq!(
        problems(
            "external_edge",
            &[("composer-pdf", "rust_decimal = \"1\"")],
            None
        ),
        ["composer-pdf: forbidden external normal dependency `rust_decimal`"]
    );
}

#[test]
fn a_permitted_external_edge_is_accepted() {
    assert_eq!(
        problems(
            "permitted_external",
            &[("composer-core", "serde_json = \"1\"")],
            None
        ),
        Vec::<String>::new()
    );
}

#[test]
fn a_development_only_crate_is_rejected_as_a_normal_dependency() {
    assert_eq!(
        problems(
            "dev_only_external",
            &[("invoicecomposer", "hayro = \"0.10\"")],
            None
        ),
        ["invoicecomposer: forbidden external normal dependency `hayro`"]
    );
    assert_eq!(
        problems(
            "dev_only_external_dev",
            &[("invoicecomposer", "[dev-dependencies]\nhayro = \"0.10\"")],
            None
        ),
        Vec::<String>::new()
    );
}

#[test]
fn dev_build_and_target_dependencies_are_checked() {
    assert_eq!(
        problems(
            "other_kinds",
            &[(
                "composer-core",
                "[dev-dependencies]\ntrybuild = \"1\"\n\
                 [build-dependencies]\ncc = \"1\"\n\
                 [target.'cfg(unix)'.dependencies]\nlibc = \"0.2\""
            )],
            None
        )
        .len(),
        3
    );
}

#[test]
fn a_permitted_crate_from_another_source_is_rejected() {
    assert_eq!(
        problems(
            "other_source",
            &[(
                "composer-core",
                "serde = { git = \"https://example.invalid/serde\" }"
            )],
            None
        ),
        ["composer-core: external normal dependency `serde` does not come from crates.io"]
    );
}

#[test]
fn a_missing_documented_edge_is_rejected() {
    assert_eq!(
        problems(
            "missing_edge",
            &[],
            Some(("invoicecomposer", "composer-raster"))
        ),
        ["invoicecomposer: documented workspace dependency `composer-raster` is missing"]
    );
}

#[test]
fn unknown_and_missing_members_are_rejected() {
    let metadata = serde_json::json!({"packages": [{"name": "other", "dependencies": []}]});
    let problems = check(&metadata).problems;
    assert!(problems.contains(&"other: not a known workspace member".to_string()));
    assert!(problems.contains(&"composer-core: missing from the workspace".to_string()));
}

#[test]
fn a_lower_module_using_a_higher_one_is_rejected() {
    let src = Path::new(env!("CARGO_TARGET_TMPDIR")).join("modules/src");
    fixture::write(&src.join("model/mod.rs"), "use crate::model::value;\n");
    fixture::write(
        &src.join("model/v1/validate.rs"),
        "use crate::{display::Page, model::Decimal};\n",
    );
    fixture::write(&src.join("theme.rs"), "use crate::model::v1;\n");
    fixture::write(&src.join("display.rs"), "use crate::layout::layout;\n");
    fixture::write(&src.join("geometry.rs"), "pub struct Length(i32);\n");
    fixture::write(&src.join("image.rs"), "use crate::text::FontFace;\n");
    fixture::write(
        &src.join("text/mod.rs"),
        "use crate::geometry::Length;\nuse crate::display::Page;\n",
    );
    let problems = check_modules(&src);
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(problems[0].starts_with("composer-core: module `model` uses `crate::display`"));
    assert!(problems[1].starts_with("composer-core: module `text` uses `crate::display`"));
    assert!(problems[2].starts_with("composer-core: module `image` uses `crate::text`"));
    assert!(problems[3].starts_with("composer-core: module `display` uses `crate::layout`"));
}

const STRICTPDF: &str =
    "strictpdf = { git = \"https://github.com/Juergen74/StrictPDF\", tag = \"v1.0.0\" }";

#[test]
fn strictpdf_is_allowed_only_as_a_dev_dependency_of_composer_pdf_at_its_tag() {
    let dev = format!("[dev-dependencies]\n{STRICTPDF}");
    assert_eq!(
        problems("strictpdf_dev", &[("composer-pdf", &dev)], None),
        Vec::<String>::new()
    );
    let normal = problems("strictpdf_normal", &[("composer-pdf", STRICTPDF)], None);
    assert!(
        normal.contains(&"composer-pdf: forbidden external normal dependency `strictpdf`".into()),
        "{normal:?}"
    );
    let other_member = problems("strictpdf_core", &[("composer-core", &dev)], None);
    assert!(
        other_member
            .contains(&"composer-core: forbidden external dev dependency `strictpdf`".into()),
        "{other_member:?}"
    );
    let other_tag = dev.replace("v1.0.0", "v0.9.0");
    let moved = problems("strictpdf_tag", &[("composer-pdf", &other_tag)], None);
    assert!(
        moved.contains(&"composer-pdf: forbidden external dev dependency `strictpdf`".into()),
        "{moved:?}"
    );
}

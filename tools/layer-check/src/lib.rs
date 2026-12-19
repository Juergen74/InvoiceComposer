//! Mechanical enforcement of the crate structure in `docs/ARCHITECTURE.md`
//! section 3, based on `cargo metadata`.
//!
//! - Workspace edges must match [`RULES`] exactly; a missing edge is an error
//!   too. In particular `composer-pdf` and `composer-raster` never depend on
//!   each other, and only the facade depends on all three inner crates.
//! - External crates must be permitted for the crate that uses them and come
//!   from crates.io. Some are permitted as development dependencies only. A permitted crate that is not used yet is reported as a
//!   note.
//! - No library crate may depend on a GUI crate ([`GUI_CRATES`]), even if
//!   someone adds it to the permitted list. Only an application may.
//! - Inside `composer-core`, modules import one way only ([`MODULE_RULES`]).
//!
//! Normal, dev, build and target-specific dependencies are all checked.
//! `deny.toml` asserts the same edges for transitive dependencies.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

/// Whether a member is a library, an application or a development tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Library crate: never a GUI dependency.
    Library,
    /// GUI application (`apps/`, from M7).
    App,
    /// Development tool (`tools/`).
    Tool,
}

/// The dependencies one workspace member may have.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    /// Package name.
    pub name: &'static str,
    /// Library, application or tool.
    pub kind: Kind,
    /// Exactly these workspace members.
    pub workspace: &'static [&'static str],
    /// At most these external crates.
    pub external: &'static [&'static str],
    /// External crates permitted as development dependencies only (tests,
    /// examples): never part of a product build.
    pub dev_external: &'static [&'static str],
}

/// The graph of `docs/ARCHITECTURE.md` section 3, at milestone M7
/// (external crates: serde and serde_json; skrifa and harfrust for fonts
/// and shaping, png for images and usvg for the SVG assets of themes, in
/// `composer-core` only; pdf-writer,
/// subsetter and miniz_oxide in `composer-pdf` only; tiny-skia in
/// `composer-raster` only; eframe (egui), rfd, uuid and zip in the
/// designer application `composer-studio` only). Development only: png for
/// the preview's golden images, hayro for the PDF-vs-preview comparison in
/// the facade's tests.
pub const RULES: &[Rule] = &[
    Rule {
        name: "composer-core",
        kind: Kind::Library,
        workspace: &[],
        external: &["serde", "serde_json", "skrifa", "harfrust", "png", "usvg"],
        dev_external: &[],
    },
    Rule {
        name: "composer-pdf",
        kind: Kind::Library,
        workspace: &["composer-core"],
        external: &["pdf-writer", "subsetter", "miniz_oxide"],
        dev_external: &[],
    },
    Rule {
        name: "composer-raster",
        kind: Kind::Library,
        workspace: &["composer-core"],
        external: &["tiny-skia"],
        dev_external: &["png"],
    },
    Rule {
        name: "invoicecomposer",
        kind: Kind::Library,
        workspace: &["composer-core", "composer-pdf", "composer-raster"],
        external: &[],
        dev_external: &["hayro"],
    },
    // M7: the theme designer, the only application. It reaches the library
    // through the facade only; GUI crates are permitted here and nowhere
    // else.
    Rule {
        name: "composer-studio",
        kind: Kind::App,
        workspace: &["invoicecomposer"],
        external: &["eframe", "rfd", "uuid", "zip"],
        dev_external: &[],
    },
    Rule {
        name: "layer-check",
        kind: Kind::Tool,
        workspace: &[],
        external: &["serde_json"],
        dev_external: &[],
    },
];

/// GUI frameworks and windowing crates that no library crate may use.
pub const GUI_CRATES: &[&str] = &[
    "druid",
    "dioxus",
    "eframe",
    "egui",
    "egui-wgpu",
    "egui_glow",
    "fltk",
    "floem",
    "freya",
    "glutin",
    "gpui",
    "gtk",
    "gtk4",
    "iced",
    "relm4",
    "sdl2",
    "slint",
    "softbuffer",
    "tao",
    "tauri",
    "vello",
    "wgpu",
    "winit",
    "xilem",
];

/// Inside `composer-core`: a module and the sibling modules it must not use.
/// The direction is `model` ← `theme` ← `layout` → `display`; `text` (fonts,
/// shaping, line breaking) lies below `theme`, `layout` and `display`, and
/// `geometry` (the length unit) below everything. `image` (PNG decoding)
/// sits beside `text` and imports no sibling module.
pub const MODULE_RULES: &[(&str, &[&str])] = &[
    (
        "geometry",
        &["model", "text", "image", "theme", "layout", "display"],
    ),
    ("model", &["text", "image", "theme", "layout", "display"]),
    ("text", &["model", "image", "theme", "layout", "display"]),
    ("image", &["model", "text", "theme", "layout", "display"]),
    ("theme", &["layout", "display"]),
    ("display", &["theme", "layout"]),
];

/// The only dependencies that may come from somewhere other than crates.io:
/// (member, crate, exact `cargo metadata` source). Development dependencies
/// only, so no product code depends on them. StrictPDF validates every PDF
/// the tests write (`docs/ARCHITECTURE.md` section 8.4); it is published as
/// a git repository at a fixed tag, not on crates.io.
pub const GIT_DEV_DEPENDENCIES: &[(&str, &str, &str)] = &[(
    "composer-pdf",
    "strictpdf",
    "git+https://github.com/Juergen74/StrictPDF?tag=v1.1.0",
)];

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// What a check found.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Violations. Any entry means failure.
    pub problems: Vec<String>,
    /// The edges that were found, as `from -> to`.
    pub edges: Vec<String>,
    /// Permitted external crates that are not used yet.
    pub unused: Vec<String>,
}

/// Runs `cargo metadata` for a manifest, without resolving dependencies.
pub fn read_metadata(manifest: &Path) -> Result<Value, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .arg("--manifest-path")
        .arg(manifest)
        .output()
        .map_err(|error| format!("cannot run cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cargo metadata is not valid JSON: {error}"))
}

/// Compares the metadata of a workspace with [`RULES`] and [`GUI_CRATES`].
pub fn check(metadata: &Value) -> Outcome {
    let mut outcome = Outcome::default();
    let Some(packages) = metadata["packages"].as_array() else {
        outcome.problems.push("metadata has no packages".into());
        return outcome;
    };
    for rule in RULES {
        if !packages.iter().any(|p| p["name"] == rule.name) {
            outcome
                .problems
                .push(format!("{}: missing from the workspace", rule.name));
        }
    }
    for package in packages {
        let name = package["name"].as_str().unwrap_or("?");
        match RULES.iter().find(|rule| rule.name == name) {
            Some(rule) => check_package(rule, package, &mut outcome),
            None => outcome
                .problems
                .push(format!("{name}: not a known workspace member")),
        }
    }
    outcome
}

fn check_package(rule: &Rule, package: &Value, outcome: &mut Outcome) {
    let name = rule.name;
    let Some(dependencies) = package["dependencies"].as_array() else {
        outcome
            .problems
            .push(format!("{name}: metadata has no dependency list"));
        return;
    };
    let mut seen = BTreeSet::new();
    for dependency in dependencies {
        // `name` is the real package name, also when the dependency is renamed.
        let target = dependency["name"].as_str().unwrap_or("?");
        let kind = dependency["kind"].as_str().unwrap_or("normal");
        let is_member =
            dependency["path"].is_string() && RULES.iter().any(|rule| rule.name == target);
        if rule.kind == Kind::Library && GUI_CRATES.contains(&target) {
            outcome.problems.push(format!(
                "{name}: library crate depends on GUI crate `{target}` ({kind}); only applications may"
            ));
        } else {
            let source = dependency["source"].as_str();
            let allowed_git = kind == "dev"
                && GIT_DEV_DEPENDENCIES
                    .iter()
                    .any(|&(member, krate, allowed)| {
                        member == name && krate == target && source == Some(allowed)
                    });
            let permitted = if is_member {
                rule.workspace.contains(&target)
            } else if allowed_git {
                true
            } else {
                if source != Some(CRATES_IO) {
                    outcome.problems.push(format!(
                        "{name}: external {kind} dependency `{target}` does not come from crates.io"
                    ));
                }
                rule.external.contains(&target)
                    || (kind == "dev" && rule.dev_external.contains(&target))
            };
            if !permitted {
                let origin = if is_member { "workspace" } else { "external" };
                outcome.problems.push(format!(
                    "{name}: forbidden {origin} {kind} dependency `{target}`"
                ));
            }
        }
        if seen.insert(target) {
            outcome.edges.push(format!("{name} -> {target}"));
        }
    }
    for expected in rule.workspace {
        if !seen.contains(expected) {
            outcome.problems.push(format!(
                "{name}: documented workspace dependency `{expected}` is missing"
            ));
        }
    }
    for allowed in rule.external.iter().chain(rule.dev_external) {
        if !seen.contains(allowed) {
            outcome.unused.push(format!("{name} -> {allowed}"));
        }
    }
}

/// Checks the module direction of `composer-core` under `src` (its `src`
/// folder): every `.rs` file of a module in [`MODULE_RULES`] is scanned for
/// `crate::` paths to the modules it must not use.
pub fn check_modules(src: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for (module, forbidden) in MODULE_RULES {
        let mut files = Vec::new();
        let file = src.join(format!("{module}.rs"));
        if file.is_file() {
            files.push(file);
        }
        collect_rs(&src.join(module), &mut files);
        if files.is_empty() {
            problems.push(format!("composer-core: module `{module}` not found"));
        }
        for file in files {
            match fs::read_to_string(&file) {
                Ok(text) => {
                    for used in forbidden_uses(&text, forbidden) {
                        problems.push(format!(
                            "composer-core: module `{module}` uses `crate::{used}` in {}",
                            file.display()
                        ));
                    }
                }
                Err(error) => problems.push(format!("{}: {error}", file.display())),
            }
        }
    }
    problems
}

fn collect_rs(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_rs(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

/// The forbidden modules that `text` names after `crate::`, including the
/// grouped form `crate::{a, b::c}`. Comments are not excluded: mentioning a
/// forbidden path in a comment of a lower module is suspicious anyway.
pub fn forbidden_uses(text: &str, forbidden: &[&str]) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("crate::") {
        rest = &rest[start + "crate::".len()..];
        let names: Vec<&str> = if let Some(group) = rest.strip_prefix('{') {
            let end = group.find('}').unwrap_or(group.len());
            group[..end]
                .split(',')
                .map(|part| part.trim().split("::").next().unwrap_or("").trim())
                .collect()
        } else {
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            vec![&rest[..end]]
        };
        for name in names {
            if forbidden.contains(&name) {
                found.insert(name.to_owned());
            }
        }
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_plain_and_grouped_paths() {
        let text = "use crate::model::Decimal;\nuse crate::{theme::Theme, NotImplemented};\n\
                    fn f() -> crate::layout::LayoutError { todo() }";
        assert_eq!(
            forbidden_uses(text, &["theme", "layout", "display"]),
            ["layout", "theme"]
        );
        assert!(forbidden_uses("use crate::model::v1;", &["display"]).is_empty());
        assert!(forbidden_uses("use crate::displayed;", &["display"]).is_empty());
    }
}

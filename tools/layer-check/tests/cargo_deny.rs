//! Proves that `deny.toml` rejects forbidden edges, including transitive
//! ones, using the real file on small fixture workspaces. Needs `cargo-deny`;
//! without it the test is skipped with a message, or fails if
//! `INVOICECOMPOSER_REQUIRE_CARGO_DENY` is set (as in CI).

// Clippy exempts only `#[test]` functions, not their helpers.
#![allow(clippy::expect_used)]

#[path = "fixture/mod.rs"]
mod fixture;

use std::path::Path;
use std::process::{Command, ExitCode};

/// Fixture name, extra manifest lines by member, crate expected to be rejected.
type Case = (
    &'static str,
    &'static [(&'static str, &'static str)],
    Option<&'static str>,
);

fn main() -> ExitCode {
    let available = Command::new("cargo-deny")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !available {
        if std::env::var_os("INVOICECOMPOSER_REQUIRE_CARGO_DENY").is_some() {
            eprintln!("FAILED cargo_deny: cargo-deny is required but not installed");
            return ExitCode::FAILURE;
        }
        println!("SKIPPED cargo_deny: cargo-deny is not installed");
        return ExitCode::SUCCESS;
    }

    // Stand-ins for crates.io packages, so that the test needs no network.
    // `widgets` is an innocent-looking crate that pulls in a GUI crate;
    // `eframe` is the GUI framework the designer application may use.
    let stubs = Path::new(env!("CARGO_TARGET_TMPDIR")).join("deny_stubs");
    for (name, dependencies) in [
        ("egui", ""),
        ("widgets", "egui = { path = \"../egui\" }"),
        ("eframe", "egui = { path = \"../egui\" }"),
    ] {
        fixture::write(
            &stubs.join(name).join("Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nedition = \"2024\"\n\
                 publish = false\n\n[dependencies]\n{dependencies}\n\n[workspace]\n"
            ),
        );
        fixture::write(&stubs.join(name).join("src/lib.rs"), "");
    }

    let cases: &[Case] = &[
        ("deny_accepted", &[], None),
        (
            "deny_pdf_to_raster",
            &[(
                "composer-pdf",
                "composer-raster = { path = \"../composer-raster\" }",
            )],
            Some("composer-raster"),
        ),
        (
            "deny_raster_to_pdf",
            &[(
                "composer-raster",
                "composer-pdf = { path = \"../composer-pdf\" }",
            )],
            Some("composer-pdf"),
        ),
        (
            "deny_gui_direct",
            &[(
                "composer-core",
                "egui = { path = \"../../deny_stubs/egui\" }",
            )],
            Some("egui"),
        ),
        (
            "deny_gui_transitive",
            &[(
                "invoicecomposer",
                "widgets = { path = \"../../deny_stubs/widgets\" }",
            )],
            Some("egui"),
        ),
        (
            "deny_gui_in_the_application",
            &[(
                "composer-studio",
                "eframe = { path = \"../../deny_stubs/eframe\" }",
            )],
            None,
        ),
        (
            "deny_gui_framework_in_a_library",
            &[(
                "composer-raster",
                "eframe = { path = \"../../deny_stubs/eframe\" }",
            )],
            Some("eframe"),
        ),
        (
            "deny_application_bypassing_the_facade",
            &[(
                "composer-studio",
                "composer-core = { path = \"../composer-core\" }",
            )],
            Some("composer-core"),
        ),
    ];
    let mut failed = false;
    for (name, extra, rejected) in cases {
        let manifest = fixture::workspace(name, extra, None);
        match verdict(&manifest, *rejected) {
            Ok(()) => println!("ok {name}"),
            Err(error) => {
                failed = true;
                eprintln!("FAILED {name}: {error}");
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn verdict(manifest: &Path, rejected: Option<&str>) -> Result<(), String> {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deny.toml");
    let output = Command::new("cargo-deny")
        .arg("--offline")
        .arg("--manifest-path")
        .arg(manifest)
        .arg("--config")
        .arg(config)
        .args(["check", "bans"])
        .output()
        .map_err(|error| error.to_string())?;
    let text = String::from_utf8_lossy(&output.stderr);
    match rejected {
        None if output.status.success() => Ok(()),
        None => Err(format!("should be accepted:\n{text}")),
        Some(_) if output.status.success() => Err("should be rejected".into()),
        // Make sure it failed for the intended reason.
        Some(name) if text.contains("error[banned]") && text.contains(&format!("'{name} =")) => {
            Ok(())
        }
        Some(name) => Err(format!("not rejected because of `{name}`:\n{text}")),
    }
}

//! Writing theme folders and files atomically: everything is written next
//! to the target first and then renamed into place, so a crash or a full
//! disk never leaves a half-written theme (`docs/ARCHITECTURE.md` §9).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::StudioError;

/// What may be at the target of [`write_theme_folder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replace {
    /// Nothing, or an empty folder (save as, export).
    Nothing,
    /// Also a theme folder (one with `theme.json`), which is replaced as a
    /// whole (save). Any other folder is refused.
    ThemeFolder,
}

/// A name for a file or folder next to `target` that nothing else uses.
fn sibling(target: &Path, purpose: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = target
        .file_name()
        .map_or_else(|| "theme".into(), |name| name.to_string_lossy());
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    target.with_file_name(format!(
        ".{name}.{purpose}-{}-{nanos}-{unique}",
        std::process::id()
    ))
}

fn parent_of(target: &Path) -> &Path {
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), StudioError> {
    let io = |error: std::io::Error| StudioError::io(path, &error);
    let mut file = fs::File::create(path).map_err(io)?;
    file.write_all(bytes).map_err(io)?;
    file.sync_all().map_err(io)
}

/// Writes one file atomically (a sample PDF, an exported zip): to a
/// temporary file next to it, then renamed over `target`.
pub fn write_file(target: &Path, bytes: &[u8]) -> Result<(), StudioError> {
    let parent = parent_of(target);
    fs::create_dir_all(parent).map_err(|error| StudioError::io(parent, &error))?;
    let temporary = sibling(target, "tmp");
    let result = write_synced(&temporary, bytes).and_then(|()| {
        fs::rename(&temporary, target).map_err(|error| StudioError::io(target, &error))
    });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Writes a theme folder: `theme.json` plus `files` (paths relative to the
/// folder, `/` as separator, already checked by `ThemeFiles`), into a new
/// folder next to `target`, then renames it to `target`. An existing theme
/// folder is renamed aside first and removed only after the new folder is
/// in place; if that fails, it is put back.
pub fn write_theme_folder<'a>(
    target: &Path,
    theme_json: &str,
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
    replace: Replace,
) -> Result<(), StudioError> {
    let existing = existing_target(target, replace)?;
    let parent = parent_of(target);
    fs::create_dir_all(parent).map_err(|error| StudioError::io(parent, &error))?;
    let staging = sibling(target, "saving");
    fs::create_dir(&staging).map_err(|error| StudioError::io(&staging, &error))?;
    let written = write_contents(&staging, theme_json, files);
    if let Err(error) = written {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }
    let result = match existing {
        Existing::None => fs::rename(&staging, target).map_err(|e| StudioError::io(target, &e)),
        Existing::Empty => fs::remove_dir(target)
            .and_then(|()| fs::rename(&staging, target))
            .map_err(|e| StudioError::io(target, &e)),
        Existing::Theme => {
            let aside = sibling(target, "replaced");
            match fs::rename(target, &aside) {
                Err(error) => Err(StudioError::io(target, &error)),
                Ok(()) => match fs::rename(&staging, target) {
                    Ok(()) => {
                        // The new folder is in place; the old one is only
                        // a leftover now.
                        let _ = fs::remove_dir_all(&aside);
                        Ok(())
                    }
                    Err(error) => {
                        let _ = fs::rename(&aside, target);
                        Err(StudioError::io(target, &error))
                    }
                },
            }
        }
    };
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

enum Existing {
    None,
    Empty,
    Theme,
}

fn existing_target(target: &Path, replace: Replace) -> Result<Existing, StudioError> {
    let metadata = match fs::symlink_metadata(target) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Existing::None),
        Err(error) => return Err(StudioError::io(target, &error)),
        Ok(metadata) => metadata,
    };
    if !metadata.is_dir() {
        return Err(StudioError::Refused(format!(
            "{} exists and is not a folder",
            target.display()
        )));
    }
    let mut entries = fs::read_dir(target).map_err(|error| StudioError::io(target, &error))?;
    if entries.next().is_none() {
        return Ok(Existing::Empty);
    }
    if replace == Replace::ThemeFolder && target.join("theme.json").is_file() {
        return Ok(Existing::Theme);
    }
    Err(StudioError::Refused(format!(
        "{} is not empty; choose a new or an empty folder",
        target.display()
    )))
}

fn write_contents<'a>(
    root: &Path,
    theme_json: &str,
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<(), StudioError> {
    write_synced(&root.join("theme.json"), theme_json.as_bytes())?;
    for (relative, bytes) in files {
        let path = relative
            .split('/')
            .fold(root.to_path_buf(), |path, part| path.join(part));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| StudioError::io(parent, &error))?;
        }
        write_synced(&path, bytes)?;
    }
    Ok(())
}

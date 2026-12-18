//! A theme folder held in memory: what the designer edits and saves.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::resolve::{self, FileSource, FolderFiles};
use super::{MAX_FILE_BYTES, ThemeError, ThemeOptions, ThemeSpec};

/// Most files [`ThemeFiles::read_folder`] reads from one theme folder.
pub const MAX_FOLDER_FILES: usize = 512;

/// Most bytes [`ThemeFiles::read_folder`] reads from one theme folder.
pub const MAX_FOLDER_BYTES: u64 = 256 << 20;

/// Deepest folder nesting read.
const MAX_DEPTH: usize = 8;

/// Files the operating system puts into folders; never part of a theme.
const IGNORED: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini"];

/// The files of a theme folder other than `theme.json`, by their path
/// relative to the folder (`/` as separator), in memory.
///
/// Paths are checked like the paths in `theme.json`: relative, without
/// `..`, without a drive or `\`. The bytes are shared, so cloning (for an
/// undo history) is cheap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeFiles {
    files: BTreeMap<String, Arc<[u8]>>,
}

impl ThemeFiles {
    /// No files.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads a theme folder: `theme.json` as a [`ThemeSpec`] and every
    /// other file in the folder and its subfolders. Links are followed only
    /// when they stay inside the folder ([`ThemeError::PathEscape`]
    /// otherwise). At most [`MAX_FOLDER_FILES`] files and
    /// [`MAX_FOLDER_BYTES`] bytes; system files such as `.DS_Store` are
    /// skipped. Nothing is resolved: use [`super::Theme::from_spec`].
    pub fn read_folder(folder: &Path) -> Result<(ThemeSpec, Self), ThemeError> {
        let source = FolderFiles::new(folder, &ThemeOptions::new())?;
        let spec = ThemeSpec::from_json(&source.read_json()?)?;
        let mut files = Self::new();
        let mut total = 0;
        collect(&source, source.root(), "", 0, &mut files, &mut total)?;
        Ok((spec, files))
    }

    /// Adds or replaces a file. `path` must be a safe relative path and not
    /// `theme.json`; at most [`MAX_FILE_BYTES`] bytes.
    pub fn insert(&mut self, path: &str, bytes: impl Into<Arc<[u8]>>) -> Result<(), ThemeError> {
        let key = normalize(path)?;
        if key == "theme.json" {
            return Err(ThemeError::InvalidValue {
                location: format!("file `{path}`"),
                message: "theme.json is the theme itself, not one of its files".into(),
            });
        }
        let bytes = bytes.into();
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(ThemeError::InvalidValue {
                location: format!("file `{path}`"),
                message: format!("larger than {MAX_FILE_BYTES} bytes"),
            });
        }
        self.files.insert(key, bytes);
        Ok(())
    }

    /// Removes a file; `false` if there was none.
    pub fn remove(&mut self, path: &str) -> bool {
        normalize(path).is_ok_and(|key| self.files.remove(&key).is_some())
    }

    /// The bytes of a file.
    pub fn get(&self, path: &str) -> Option<&[u8]> {
        let key = normalize(path).ok()?;
        self.files.get(&key).map(AsRef::as_ref)
    }

    /// Whether the folder has this file.
    pub fn contains(&self, path: &str) -> bool {
        self.get(path).is_some()
    }

    /// Every file with its path, sorted by path.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.files
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_ref()))
    }

    /// Number of files.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether there are no files.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// A path as the key of [`ThemeFiles`]: its plain components joined by `/`.
fn normalize(written: &str) -> Result<String, ThemeError> {
    let relative = resolve::safe_relative(written)?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let part = component
            .as_os_str()
            .to_str()
            .ok_or_else(|| ThemeError::PathEscape {
                path: written.to_owned(),
            })?;
        parts.push(part);
    }
    Ok(parts.join("/"))
}

fn collect(
    source: &FolderFiles,
    dir: &Path,
    prefix: &str,
    depth: usize,
    files: &mut ThemeFiles,
    total: &mut u64,
) -> Result<(), ThemeError> {
    let io = |path: &Path, error: std::io::Error| ThemeError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    };
    if depth > MAX_DEPTH {
        return Err(ThemeError::InvalidValue {
            location: format!("folder `{prefix}`"),
            message: format!("nested deeper than {MAX_DEPTH} folders"),
        });
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|error| io(dir, error))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|error| io(dir, error))?;
    entries.sort();
    for path in entries {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return Err(ThemeError::InvalidValue {
                location: format!("folder `{}`", path.display()),
                message: "file names must be UTF-8".into(),
            });
        };
        if IGNORED.contains(&name) || (depth == 0 && name == "theme.json") {
            continue;
        }
        let written = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        // Checks that links stay inside the folder.
        let Some(real) = source.locate(&written)? else {
            continue; // a dangling link
        };
        if real.is_dir() {
            collect(source, &path, &written, depth + 1, files, total)?;
            continue;
        }
        if files.len() >= MAX_FOLDER_FILES {
            return Err(ThemeError::InvalidValue {
                location: "theme folder".into(),
                message: format!("more than {MAX_FOLDER_FILES} files"),
            });
        }
        let bytes = resolve::read_limited(&real, &written, MAX_FILE_BYTES)?;
        *total += bytes.len() as u64;
        if *total > MAX_FOLDER_BYTES {
            return Err(ThemeError::InvalidValue {
                location: "theme folder".into(),
                message: format!("larger than {MAX_FOLDER_BYTES} bytes"),
            });
        }
        files.insert(&written, bytes)?;
    }
    Ok(())
}

/// [`ThemeFiles`] plus the font folders of the options, for the resolver.
pub(super) struct MemorySource<'a> {
    files: &'a ThemeFiles,
    font_dirs: &'a [PathBuf],
}

impl<'a> MemorySource<'a> {
    pub(super) fn new(files: &'a ThemeFiles, options: &'a ThemeOptions) -> Self {
        Self {
            files,
            font_dirs: &options.font_dirs,
        }
    }
}

impl FileSource for MemorySource<'_> {
    fn read(&self, written: &str) -> Result<Vec<u8>, ThemeError> {
        normalize(written)?;
        self.files
            .get(written)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| ThemeError::MissingFile {
                path: written.to_owned(),
            })
    }

    fn read_font(&self, role: &str, written: &str) -> Result<Vec<u8>, ThemeError> {
        normalize(written)?;
        match self.files.get(written) {
            Some(bytes) => Ok(bytes.to_vec()),
            None => resolve::read_from_font_dirs(self.font_dirs, role, written),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_normalised_and_checked() {
        let mut files = ThemeFiles::new();
        assert!(files.insert("./assets//logo.svg", b"x".to_vec()).is_ok());
        assert_eq!(files.get("assets/logo.svg"), Some(&b"x"[..]));
        assert!(files.contains("./assets/logo.svg"));
        for bad in ["../x", "/etc/passwd", "a\\b", "c:x", ""] {
            assert!(
                matches!(
                    files.insert(bad, b"x".to_vec()),
                    Err(ThemeError::PathEscape { .. })
                ),
                "{bad}"
            );
        }
        assert!(matches!(
            files.insert("theme.json", b"{}".to_vec()),
            Err(ThemeError::InvalidValue { .. })
        ));
        assert!(files.remove("assets/logo.svg"));
        assert!(files.is_empty());
    }
}

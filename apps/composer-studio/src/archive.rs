//! Themes as zip archives: export writes one folder (`<name>/theme.json`,
//! `<name>/assets/…`) with fixed timestamps and permissions, so the same
//! theme gives the same bytes on every platform; import accepts a theme at
//! the root of the archive or in its single top folder and unpacks nothing
//! to disk (the files go into memory and are checked like a folder's).

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use invoicecomposer::{MAX_FOLDER_BYTES, MAX_FOLDER_FILES, ThemeFiles, ThemeSpec};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, System, ZipArchive, ZipWriter};

use crate::StudioError;

/// Largest archive read, in bytes.
pub const MAX_ARCHIVE_BYTES: u64 = MAX_FOLDER_BYTES;

/// Largest file inside an archive, in bytes (as in a theme folder).
const MAX_ENTRY_BYTES: u64 = 32 << 20;

fn archive_error(error: impl std::fmt::Display) -> StudioError {
    StudioError::Archive(format!("zip archive: {error}"))
}

/// A zip archive of a theme folder named `top`: `theme.json` first, then
/// the files in the order given (sorted by the caller).
pub fn write_zip<'a>(
    top: &str,
    theme_json: &str,
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
) -> Result<Vec<u8>, StudioError> {
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default())
        .system(System::Unix)
        .unix_permissions(0o644);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |path: &str, bytes: &[u8]| -> Result<(), StudioError> {
        zip.start_file(format!("{top}/{path}"), options)
            .map_err(archive_error)?;
        zip.write_all(bytes).map_err(archive_error)
    };
    add("theme.json", theme_json.as_bytes())?;
    for (path, bytes) in files {
        add(path, bytes)?;
    }
    Ok(zip.finish().map_err(archive_error)?.into_inner())
}

/// Reads a theme from a zip archive in memory. Entries with unsafe paths
/// (absolute, `..`), links and encrypted entries are refused; macOS
/// metadata (`__MACOSX/`, `.DS_Store`) is skipped. At most as many files
/// and bytes as a theme folder may have.
pub fn read_zip(bytes: &[u8]) -> Result<(ThemeSpec, ThemeFiles), StudioError> {
    if bytes.len() as u64 > MAX_ARCHIVE_BYTES {
        return Err(StudioError::Archive(format!(
            "the archive is larger than {MAX_ARCHIVE_BYTES} bytes"
        )));
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(archive_error)?;
    if archive.len() > 2 * MAX_FOLDER_FILES {
        return Err(StudioError::Archive(format!(
            "the archive has more than {} entries",
            2 * MAX_FOLDER_FILES
        )));
    }
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(archive_error)?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry
            .name()
            .map_or_else(|_| "(unreadable name)".to_owned(), |name| name.into_owned());
        if entry.is_symlink() {
            return Err(StudioError::Archive(format!(
                "`{raw_name}` is a link; a theme archive holds plain files only"
            )));
        }
        let Some(path) = entry.enclosed_name() else {
            return Err(StudioError::Archive(format!(
                "`{raw_name}` would be unpacked outside the theme folder"
            )));
        };
        let parts: Vec<String> = path
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect();
        let name = parts.join("/");
        let file_name = parts.last().map_or("", String::as_str);
        if parts.first().is_some_and(|first| first == "__MACOSX")
            || matches!(file_name, ".DS_Store" | "Thumbs.db" | "desktop.ini")
        {
            continue;
        }
        if entries.len() >= MAX_FOLDER_FILES {
            return Err(StudioError::Archive(format!(
                "the archive has more than {MAX_FOLDER_FILES} files"
            )));
        }
        let mut data = Vec::new();
        (&mut entry)
            .take(MAX_ENTRY_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(archive_error)?;
        if data.len() as u64 > MAX_ENTRY_BYTES {
            return Err(StudioError::Archive(format!(
                "`{name}` is larger than {MAX_ENTRY_BYTES} bytes"
            )));
        }
        total += data.len() as u64;
        if total > MAX_FOLDER_BYTES {
            return Err(StudioError::Archive(format!(
                "the files are larger than {MAX_FOLDER_BYTES} bytes together"
            )));
        }
        entries.insert(name, data);
    }
    let prefix = theme_prefix(&entries)?;
    let json = entries
        .remove(&format!("{prefix}theme.json"))
        .unwrap_or_default();
    let json = String::from_utf8(json)
        .map_err(|_| StudioError::Archive("theme.json is not UTF-8 text".into()))?;
    let spec = ThemeSpec::from_json(&json)?;
    let mut files = ThemeFiles::new();
    for (name, data) in entries {
        let Some(relative) = name.strip_prefix(&prefix) else {
            return Err(StudioError::Archive(format!(
                "`{name}` lies outside the theme folder `{prefix}`"
            )));
        };
        files.insert(relative, data)?;
    }
    Ok((spec, files))
}

/// `""` if `theme.json` is at the root, `"<top>/"` if it is in the only
/// top folder.
fn theme_prefix(entries: &BTreeMap<String, Vec<u8>>) -> Result<String, StudioError> {
    if entries.contains_key("theme.json") {
        return Ok(String::new());
    }
    let tops: std::collections::BTreeSet<&str> = entries
        .keys()
        .filter_map(|name| name.split_once('/').map(|(top, _)| top))
        .collect();
    match tops.into_iter().collect::<Vec<_>>().as_slice() {
        [top] if entries.contains_key(&format!("{top}/theme.json")) => Ok(format!("{top}/")),
        _ => Err(StudioError::Archive(
            "the archive has no theme.json at its root or in its only top folder".into(),
        )),
    }
}

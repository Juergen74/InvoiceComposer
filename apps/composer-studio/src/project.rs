//! A theme being edited: its `theme.json` as data and its files in memory,
//! the edit commands with undo and redo, saving and exporting.

use std::path::{Path, PathBuf};

use invoicecomposer::display::LaidOutDocument;
use invoicecomposer::theme_spec::{ElementSpec, KindSpec, TextStyleSpec};
use invoicecomposer::{
    InvoiceDocument, LayoutWarning, PdfOptions, Theme, ThemeError, ThemeFiles, ThemeOptions,
    ThemeSpec,
};

use crate::bundled::Template;
use crate::folder::{self, Replace};
use crate::{StudioError, archive};

/// Most undo steps kept.
pub const MAX_UNDO: usize = 500;

/// The theme as data: what undo and redo restore, and what is saved.
#[derive(Debug, Clone, PartialEq)]
struct State {
    spec: ThemeSpec,
    files: ThemeFiles,
}

/// The regular or the bold face of a font role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// Regular.
    Regular,
    /// Bold.
    Bold,
}

/// One change to the theme. Applied with [`Project::apply`].
// One edit at a time, made by a person: the size of the largest variant
// (a whole element) does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Edit {
    /// The theme's name.
    Rename {
        /// New name.
        name: String,
    },
    /// The theme's description; empty removes it.
    Describe {
        /// New description.
        description: String,
    },
    /// An element's position and size `[x, y, w, h]` in mm (rounded to the
    /// 1/1000 mm grid).
    MoveElement {
        /// Element id.
        element: String,
        /// `[x, y, w, h]`.
        frame: [f64; 4],
    },
    /// Replaces an element's whole definition (its id stays): kind-specific
    /// fields such as spacing, styles and colours.
    SetElement {
        /// The new definition; its `id` names the element.
        element: ElementSpec,
    },
    /// Adds or changes a named colour (`#RRGGBB`).
    SetColor {
        /// Colour name.
        name: String,
        /// `#RRGGBB`.
        value: String,
    },
    /// Adds or changes a text style (the heading style is the style of the
    /// `heading` element).
    SetTextStyle {
        /// Style name.
        name: String,
        /// The style.
        style: TextStyleSpec,
    },
    /// Changes a label of one language.
    SetLabel {
        /// Language, e.g. `de`.
        language: String,
        /// Label key.
        key: String,
        /// Text (a template).
        text: String,
    },
    /// The lowest edge of the end of the document (`page.flow_bottom`).
    SetFlowBottom {
        /// mm from the top; `None` = the page height.
        flow_bottom: Option<f64>,
    },
    /// Replaces the PNG or SVG of an image element (the logo): the file is
    /// copied into the theme's `assets/` folder.
    ReplaceImage {
        /// Element id (an image element).
        element: String,
        /// The file's name, e.g. `logo.svg`.
        file_name: String,
        /// Its bytes.
        bytes: Vec<u8>,
    },
    /// Sets a font file of a role: the file is copied into the theme's
    /// `fonts/` folder. Whether it may be embedded is checked at once.
    SetFontFile {
        /// Font role, e.g. `body`.
        role: String,
        /// Regular or bold.
        face: Face,
        /// The file's name, e.g. `MyFont-Regular.otf`.
        file_name: String,
        /// Its bytes.
        bytes: Vec<u8>,
    },
}

impl Edit {
    /// Edits with the same key that follow each other without
    /// [`Project::seal`] in between are one undo step (dragging a value).
    fn key(&self) -> Option<String> {
        match self {
            Self::Rename { .. } => Some("name".into()),
            Self::Describe { .. } => Some("description".into()),
            Self::MoveElement { element, .. } => Some(format!("frame:{element}")),
            Self::SetElement { element } => Some(format!("element:{}", element.id)),
            Self::SetColor { name, .. } => Some(format!("color:{name}")),
            Self::SetTextStyle { name, .. } => Some(format!("style:{name}")),
            Self::SetLabel { language, key, .. } => Some(format!("label:{language}:{key}")),
            Self::SetFlowBottom { .. } => Some("flow_bottom".into()),
            Self::ReplaceImage { .. } | Self::SetFontFile { .. } => None,
        }
    }
}

/// Where a font file of the theme comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontSource {
    /// The theme folder contains it.
    InTheme,
    /// A font folder of the user's supplies it (a licensed font the theme
    /// does not contain, e.g. Rotis).
    FontFolder(PathBuf),
    /// Neither: the user must supply it.
    Missing,
}

/// A font file the theme names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontStatus {
    /// Font role.
    pub role: String,
    /// Regular or bold.
    pub face: Face,
    /// Path in `theme.json`.
    pub path: String,
    /// Where the file comes from.
    pub source: FontSource,
}

/// Export as a folder or a zip archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// A new folder.
    Folder,
    /// A `.zip` file holding one folder.
    Zip,
}

/// What an export wrote.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportReport {
    /// The files written besides `theme.json`.
    pub files: Vec<String>,
    /// Font files of the theme left out (the default; see
    /// [`Project::export`]).
    pub fonts_left_out: Vec<String>,
    /// Font files the theme names but does not contain (from the user's
    /// font folders, or missing): never exported.
    pub fonts_not_in_theme: Vec<String>,
}

/// A theme being edited.
#[derive(Debug)]
pub struct Project {
    folder: Option<PathBuf>,
    state: State,
    saved: Option<State>,
    modified: bool,
    undo: Vec<State>,
    redo: Vec<State>,
    open_key: Option<String>,
    options: ThemeOptions,
    theme: Result<Theme, ThemeError>,
}

/// A new theme id.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn options_with(font_dirs: &[PathBuf]) -> ThemeOptions {
    font_dirs.iter().fold(ThemeOptions::new(), |options, dir| {
        options.with_font_dir(dir)
    })
}

/// A value on the theme's 1/1000 mm grid.
pub fn snap(value: f64) -> f64 {
    if value.is_finite() {
        (value * 1000.0).round() / 1000.0
    } else {
        value
    }
}

impl Project {
    fn new(folder: Option<PathBuf>, state: State, font_dirs: &[PathBuf], saved: bool) -> Self {
        let options = options_with(font_dirs);
        let theme = Theme::from_spec(&state.spec, &state.files, &options);
        Self {
            folder,
            saved: saved.then(|| state.clone()),
            modified: !saved,
            state,
            undo: Vec::new(),
            redo: Vec::new(),
            open_key: None,
            options,
            theme,
        }
    }

    /// Opens a theme folder. A theme whose font files are missing opens
    /// too ([`Project::theme`] names them), so that the user can supply
    /// them; so does any other theme `theme.json` of which can be read,
    /// with its error.
    pub fn open(folder: &Path, font_dirs: &[PathBuf]) -> Result<Self, StudioError> {
        let (spec, files) = ThemeFiles::read_folder(folder)?;
        Ok(Self::new(
            Some(folder.to_path_buf()),
            State { spec, files },
            font_dirs,
            true,
        ))
    }

    /// A new, unsaved theme: a copy of a bundled theme with a new id.
    pub fn from_template(template: Template, font_dirs: &[PathBuf]) -> Result<Self, StudioError> {
        let (mut spec, files) = template.load()?;
        spec.id = new_id();
        spec.name = format!("{} (copy)", template.name());
        Ok(Self::new(None, State { spec, files }, font_dirs, false))
    }

    /// Imports a theme from a folder or a zip archive, unsaved: it keeps
    /// its id (the same theme on another machine) and is saved with
    /// [`Project::save_as`].
    pub fn import(path: &Path, font_dirs: &[PathBuf]) -> Result<Self, StudioError> {
        let (spec, files) = if path.is_dir() {
            ThemeFiles::read_folder(path)?
        } else {
            let bytes = read_limited(path, archive::MAX_ARCHIVE_BYTES)?;
            archive::read_zip(&bytes)?
        };
        Ok(Self::new(None, State { spec, files }, font_dirs, false))
    }

    /// A copy of this theme with a new id and name, unsaved, without
    /// history.
    pub fn duplicate(&self, name: &str) -> Self {
        let mut state = self.state.clone();
        state.spec.id = new_id();
        name.clone_into(&mut state.spec.name);
        let font_dirs = self.options.font_dirs.clone();
        Self::new(None, state, &font_dirs, false)
    }

    /// The folder the theme is saved in, `None` until it has been saved.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The theme as data.
    pub fn spec(&self) -> &ThemeSpec {
        &self.state.spec
    }

    /// The theme's files (fonts it contains, assets, other files).
    pub fn files(&self) -> &ThemeFiles {
        &self.state.files
    }

    /// The resolved theme, or why it cannot be used (e.g. a missing font).
    pub fn theme(&self) -> Result<&Theme, &ThemeError> {
        self.theme.as_ref()
    }

    /// The user's font folders.
    pub fn font_dirs(&self) -> &[PathBuf] {
        &self.options.font_dirs
    }

    /// Sets the user's font folders (where fonts the theme does not
    /// contain are looked up) and resolves the theme again.
    pub fn set_font_dirs(&mut self, font_dirs: &[PathBuf]) {
        self.options = options_with(font_dirs);
        self.resolve();
    }

    /// Whether there are changes that are not saved.
    pub fn is_modified(&self) -> bool {
        self.modified
    }

    /// Whether [`Project::undo`] would do something.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether [`Project::redo`] would do something.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn resolve(&mut self) {
        self.theme = Theme::from_spec(&self.state.spec, &self.state.files, &self.options);
    }

    fn update_modified(&mut self) {
        self.modified = self.saved.as_ref() != Some(&self.state);
    }

    /// Applies an edit. `Ok(false)` if it changes nothing. An edit that
    /// makes a valid theme invalid is refused with the composer's error and
    /// changes nothing (while the theme is invalid, e.g. a font is missing,
    /// edits are taken so that it can be repaired).
    pub fn apply(&mut self, edit: Edit) -> Result<bool, StudioError> {
        let key = edit.key();
        let mut next = self.state.clone();
        apply_to(&mut next, edit)?;
        if next == self.state {
            return Ok(false);
        }
        let theme = Theme::from_spec(&next.spec, &next.files, &self.options);
        if let (Err(error), Ok(_)) = (&theme, &self.theme) {
            return Err(StudioError::Theme(error.clone()));
        }
        if key.is_none() || key != self.open_key {
            self.undo.push(self.state.clone());
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.open_key = key;
        self.redo.clear();
        self.state = next;
        self.theme = theme;
        self.update_modified();
        Ok(true)
    }

    /// Ends the current undo step: the next edit is a step of its own even
    /// if it changes the same thing (call when a drag or a text input ends).
    pub fn seal(&mut self) {
        self.open_key = None;
    }

    /// Goes back one step; `false` if there is none.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, previous));
        self.open_key = None;
        self.resolve();
        self.update_modified();
        true
    }

    /// Goes forward one step; `false` if there is none.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.state, next));
        self.open_key = None;
        self.resolve();
        self.update_modified();
        true
    }

    /// Where each font file of the theme comes from.
    pub fn font_status(&self) -> Vec<FontStatus> {
        let mut status = Vec::new();
        for (role, font) in &self.state.spec.fonts {
            for (face, path) in [(Face::Regular, &font.regular), (Face::Bold, &font.bold)] {
                let source = if self.state.files.contains(path) {
                    FontSource::InTheme
                } else {
                    let name = Path::new(path).file_name();
                    self.options
                        .font_dirs
                        .iter()
                        .find(|dir| name.is_some_and(|name| dir.join(name).is_file()))
                        .map_or(FontSource::Missing, |dir| {
                            FontSource::FontFolder(dir.clone())
                        })
                };
                status.push(FontStatus {
                    role: role.clone(),
                    face,
                    path: path.clone(),
                    source,
                });
            }
        }
        status
    }

    /// The canonical `theme.json` text.
    pub fn theme_json(&self) -> Result<String, StudioError> {
        Ok(self.state.spec.to_json()?)
    }

    /// Saves into the theme's folder, replacing it atomically.
    pub fn save(&mut self) -> Result<(), StudioError> {
        let Some(folder) = self.folder.clone() else {
            return Err(StudioError::Refused(
                "the theme has no folder yet: use Save As".into(),
            ));
        };
        self.write(&folder, Replace::ThemeFolder)
    }

    /// Saves into a new (or empty) folder, which becomes the theme's folder.
    pub fn save_as(&mut self, folder: &Path) -> Result<(), StudioError> {
        self.write(folder, Replace::Nothing)?;
        self.folder = Some(folder.to_path_buf());
        Ok(())
    }

    fn write(&mut self, folder: &Path, replace: Replace) -> Result<(), StudioError> {
        let json = self.theme_json()?;
        folder::write_theme_folder(folder, &json, self.state.files.iter(), replace)?;
        self.saved = Some(self.state.clone());
        self.modified = false;
        self.seal();
        Ok(())
    }

    /// Exports the theme to a new folder or a zip file.
    ///
    /// Font files are left out unless `include_fonts` is set, which the
    /// designer does only after the user has confirmed the right to
    /// distribute them (font licensing boundary, `M0_REVIEW_DECISIONS.md`
    /// §4.2). Fonts the theme does not contain (the user's licensed copies
    /// in a font folder) are never exported. A theme exported without its
    /// fonts names them in `theme.json`; whoever imports it supplies them.
    pub fn export(
        &self,
        target: &Path,
        format: ExportFormat,
        include_fonts: bool,
    ) -> Result<ExportReport, StudioError> {
        let font_files = self.state.spec.font_files();
        let mut report = ExportReport::default();
        let mut files: Vec<(&str, &[u8])> = Vec::new();
        for (path, bytes) in self.state.files.iter() {
            if !include_fonts && font_files.iter().any(|font| font == path) {
                report.fonts_left_out.push(path.to_owned());
            } else {
                report.files.push(path.to_owned());
                files.push((path, bytes));
            }
        }
        report.fonts_not_in_theme = font_files
            .into_iter()
            .filter(|font| !self.state.files.contains(font))
            .collect();
        let json = self.theme_json()?;
        match format {
            ExportFormat::Folder => {
                folder::write_theme_folder(target, &json, files, Replace::Nothing)?;
            }
            ExportFormat::Zip => {
                let top = target
                    .file_stem()
                    .map(|stem| folder_name(&stem.to_string_lossy()))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| folder_name(&self.state.spec.name));
                let bytes = archive::write_zip(&top, &json, files)?;
                folder::write_file(target, &bytes)?;
            }
        }
        Ok(report)
    }

    /// Lays out a document with the theme: the preview's input, the same
    /// layout the PDF is written from.
    pub fn layout(
        &self,
        document: &InvoiceDocument,
    ) -> Result<(LaidOutDocument, Vec<LayoutWarning>), StudioError> {
        let theme = self
            .theme
            .as_ref()
            .map_err(|error| StudioError::Theme(error.clone()))?;
        Ok(invoicecomposer::layout_with_warnings(document, theme)?)
    }

    /// A sample PDF/A-3b of a document with the theme. The PDF writer
    /// checks the fonts' embedding rights again.
    pub fn sample_pdf(&self, document: &InvoiceDocument) -> Result<Vec<u8>, StudioError> {
        let theme = self
            .theme
            .as_ref()
            .map_err(|error| StudioError::Theme(error.clone()))?;
        Ok(invoicecomposer::compose_pdf(
            document,
            theme,
            &PdfOptions::default(),
        )?)
    }
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, StudioError> {
    use std::io::Read;
    let io = |error: std::io::Error| StudioError::io(path, &error);
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(io)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > limit {
        return Err(StudioError::Refused(format!(
            "{} is larger than {limit} bytes",
            path.display()
        )));
    }
    Ok(bytes)
}

/// A file or folder name from free text: letters, digits, `.`, `-`, `_`;
/// anything else becomes `_`; no leading dots.
pub fn folder_name(text: &str) -> String {
    let name: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    name.trim_start_matches('.').to_owned()
}

/// `dir/name`, or `dir/name-2.ext`, … if `dir/name` holds other bytes.
fn unique_path(dir: &str, file_name: &str, bytes: &[u8], files: &ThemeFiles) -> String {
    let mut name = folder_name(file_name);
    if name.is_empty() {
        name = "file".into();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (
            stem.to_owned(),
            format!(".{}", extension.to_ascii_lowercase()),
        ),
        _ => (name.clone(), String::new()),
    };
    let mut counter = 1;
    loop {
        let candidate = if counter == 1 {
            format!("{dir}/{stem}{extension}")
        } else {
            format!("{dir}/{stem}-{counter}{extension}")
        };
        match files.get(&candidate) {
            None => return candidate,
            Some(existing) if existing == bytes => return candidate,
            Some(_) => counter += 1,
        }
    }
}

fn no_element(id: &str) -> StudioError {
    StudioError::Refused(format!("the theme has no element `{id}`"))
}

fn apply_to(state: &mut State, edit: Edit) -> Result<(), StudioError> {
    let spec = &mut state.spec;
    match edit {
        Edit::Rename { name } => spec.name = name,
        Edit::Describe { description } => {
            spec.description = (!description.trim().is_empty()).then_some(description);
        }
        Edit::MoveElement { element, frame } => {
            let target = spec
                .element_mut(&element)
                .ok_or_else(|| no_element(&element))?;
            for (field, value) in target.kind.frame_mut().into_iter().zip(frame) {
                *field = snap(value);
            }
        }
        Edit::SetElement { element } => {
            let id = element.id.clone();
            let target = spec.element_mut(&id).ok_or_else(|| no_element(&id))?;
            *target = element;
        }
        Edit::SetColor { name, value } => {
            let value = if value.starts_with('#') {
                value.to_ascii_uppercase()
            } else {
                value
            };
            spec.colors.insert(name, value);
        }
        Edit::SetTextStyle { name, mut style } => {
            style.size = snap(style.size);
            style.line_height = style.line_height.map(snap);
            style.baseline = style.baseline.map(snap);
            spec.text_styles.insert(name, style);
        }
        Edit::SetLabel {
            language,
            key,
            text,
        } => {
            let labels = spec.labels.get_mut(&language).ok_or_else(|| {
                StudioError::Refused(format!("the theme has no language `{language}`"))
            })?;
            labels.insert(key, text);
        }
        Edit::SetFlowBottom { flow_bottom } => spec.page.flow_bottom = flow_bottom.map(snap),
        Edit::ReplaceImage {
            element,
            file_name,
            bytes,
        } => {
            let path = unique_path("assets", &file_name, &bytes, &state.files);
            let target = spec
                .element_mut(&element)
                .ok_or_else(|| no_element(&element))?;
            let KindSpec::Image { asset, .. } = &mut target.kind else {
                return Err(StudioError::Refused(format!(
                    "element `{element}` is not an image"
                )));
            };
            let old = std::mem::replace(asset, path.clone());
            state.files.insert(&path, bytes)?;
            if old != path && !spec.referenced_files().contains(&old) {
                state.files.remove(&old);
            }
        }
        Edit::SetFontFile {
            role,
            face,
            file_name,
            bytes,
        } => {
            let path = unique_path("fonts", &file_name, &bytes, &state.files);
            let font = spec.fonts.get_mut(&role).ok_or_else(|| {
                StudioError::Refused(format!("the theme has no font role `{role}`"))
            })?;
            let slot = match face {
                Face::Regular => &mut font.regular,
                Face::Bold => &mut font.bold,
            };
            let old = std::mem::replace(slot, path.clone());
            state.files.insert(&path, bytes)?;
            if old != path && !spec.referenced_files().contains(&old) {
                state.files.remove(&old);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths_are_made_safe() {
        assert_eq!(folder_name("Mein Thema/2026"), "Mein_Thema_2026");
        assert_eq!(folder_name("..hidden"), "hidden");
        let mut files = ThemeFiles::new();
        assert_eq!(
            unique_path("assets", "Logo Neu.SVG", b"a", &files),
            "assets/Logo_Neu.svg"
        );
        files.insert("assets/logo.svg", b"a".to_vec()).ok();
        assert_eq!(
            unique_path("assets", "logo.svg", b"a", &files),
            "assets/logo.svg"
        );
        assert_eq!(
            unique_path("assets", "logo.svg", b"b", &files),
            "assets/logo-2.svg"
        );
        assert_eq!(unique_path("fonts", "", b"b", &files), "fonts/file");
    }

    #[test]
    fn values_snap_to_the_grid() {
        assert_eq!(snap(12.345_67), 12.346);
        assert_eq!(snap(-0.0004), -0.0);
        assert!(snap(f64::NAN).is_nan());
    }
}

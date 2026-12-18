//! Line breaking: text runs with bold switching, broken at spaces and
//! newlines, aligned left, centred or right (`docs/ARCHITECTURE.md` §6.3).
//!
//! Each piece of text (one run between newlines) is shaped once with its
//! face; lines are then formed from the shaped clusters, so kerning and
//! ligatures inside a word are kept exactly as shaped.
//!
//! Rules, as in InvoiceTool today:
//! - `\n` always starts a new line; an empty paragraph is an empty line.
//! - Lines break only at U+0020 SPACE (and tab, which is set as a space).
//!   A no-break space (U+00A0) never breaks. No UAX #14 yet.
//! - Spaces where a line breaks are dropped; spaces at the start of a
//!   paragraph are kept (indentation), trailing spaces are dropped.
//! - A word wider than the line on its own is broken between characters
//!   where it overflows, and a [`TextWarning::LongWordBroken`] is reported.

use serde::{Deserialize, Serialize};

use super::{FontFace, FontSize, GlyphId, TextError, nm_to_length};
use crate::geometry::Length;

/// The regular and bold face of a text style. Bold is a separate font
/// file; there is no synthetic bold.
#[derive(Debug, Clone, Copy)]
pub struct FontPair<'a> {
    /// For runs that are not bold.
    pub regular: &'a FontFace,
    /// For bold runs.
    pub bold: &'a FontFace,
}

impl<'a> FontPair<'a> {
    /// A pair.
    pub fn new(regular: &'a FontFace, bold: &'a FontFace) -> Self {
        Self { regular, bold }
    }

    /// The face for a run.
    pub fn face(&self, bold: bool) -> &'a FontFace {
        if bold { self.bold } else { self.regular }
    }
}

/// A run of text in the regular or bold face. Matches the integration
/// model's `TextRun`; the layout converts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span<'a> {
    /// The text; `\n` starts a new line.
    pub text: &'a str,
    /// Set in the bold face.
    pub bold: bool,
}

impl<'a> Span<'a> {
    /// A regular run.
    pub fn regular(text: &'a str) -> Self {
        Self { text, bold: false }
    }

    /// A bold run.
    pub fn bold(text: &'a str) -> Self {
        Self { text, bold: true }
    }
}

/// Horizontal alignment of each line within the available width.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    /// Flush left.
    #[default]
    Left,
    /// Centred.
    Center,
    /// Flush right (also used for amount columns).
    Right,
}

/// A glyph placed in a run: what the display list stores.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PositionedGlyph {
    /// The glyph.
    pub glyph: GlyphId,
    /// Pen advance after the glyph, in font units (kerning included).
    pub x_advance: i32,
    /// Horizontal displacement from the pen, in font units.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub x_offset: i32,
    /// Vertical displacement from the baseline, in font units, y up.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub y_offset: i32,
    /// The characters this glyph stands for (a ligature stands for several),
    /// for text extraction (PDF `ToUnicode`). Empty for further glyphs of
    /// the same cluster.
    pub text: String,
}

impl PositionedGlyph {
    /// A glyph with an advance and the text it stands for, without offsets.
    pub fn new(glyph: GlyphId, x_advance: i32, text: impl Into<String>) -> Self {
        Self {
            glyph,
            x_advance,
            x_offset: 0,
            y_offset: 0,
            text: text.into(),
        }
    }

    /// The same glyph displaced by `x_offset` and `y_offset` font units.
    pub fn with_offset(mut self, x_offset: i32, y_offset: i32) -> Self {
        self.x_offset = x_offset;
        self.y_offset = y_offset;
        self
    }
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

/// Glyphs of one face, consecutive on a line.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LineRun {
    /// Regular or bold face.
    pub bold: bool,
    /// Start of the run from the left edge of the text box (alignment
    /// included).
    pub x: Length,
    /// Width of the run.
    pub width: Length,
    /// The glyphs, left to right.
    pub glyphs: Vec<PositionedGlyph>,
}

/// One line of a [`TextBlock`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextLine {
    /// The runs, left to right. Empty for an empty line.
    pub runs: Vec<LineRun>,
    /// Width of the set text (trailing spaces excluded).
    pub width: Length,
}

impl TextLine {
    /// The line's characters, as extracted from the glyphs.
    pub fn text(&self) -> String {
        self.runs
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .map(|glyph| glyph.text.as_str())
            .collect()
    }
}

/// Something the user should know about, which did not stop the text from
/// being set.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextWarning {
    /// A word was wider than the line and was broken between characters.
    LongWordBroken {
        /// The word.
        word: String,
    },
}

/// Text broken into lines.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextBlock {
    /// The lines, top to bottom.
    pub lines: Vec<TextLine>,
    /// Warnings, in text order.
    pub warnings: Vec<TextWarning>,
}

/// One shaped cluster: the smallest unit a line can be broken at.
struct Atom {
    piece: usize,
    glyphs: std::ops::Range<usize>,
    text: std::ops::Range<usize>,
    width_nm: i64,
    is_space: bool,
}

struct Piece<'t> {
    bold: bool,
    text: String,
    original: &'t str,
    glyphs: Vec<super::ShapedGlyph>,
}

/// Shapes `spans` and breaks them into lines of at most `max_width`,
/// aligned within it.
///
/// Errors: a missing glyph (naming the character and font) or a
/// right-to-left character, from any span.
pub fn wrap(
    spans: &[Span<'_>],
    fonts: FontPair<'_>,
    size: FontSize,
    max_width: Length,
    alignment: Alignment,
) -> Result<TextBlock, TextError> {
    let max_nm = i64::from(max_width.um().max(0)) * 1000;
    let mut block = TextBlock {
        lines: Vec::new(),
        warnings: Vec::new(),
    };
    if spans.iter().all(|span| span.text.is_empty()) {
        return Ok(block);
    }
    for paragraph in paragraphs(spans) {
        let pieces = shape_pieces(&paragraph, fonts)?;
        let atoms = atoms(&pieces, fonts, size);
        let mut breaker = Breaker {
            max_nm,
            lines: Vec::new(),
            current: Vec::new(),
            current_nm: 0,
            has_word: false,
            warnings: Vec::new(),
        };
        breaker.run(&pieces, &atoms);
        for line in breaker.lines {
            block
                .lines
                .push(assemble(&line, &pieces, &atoms, max_nm, alignment));
        }
        block.warnings.extend(breaker.warnings);
    }
    Ok(block)
}

/// Splits the spans at `\n` into paragraphs of (text, bold) pieces.
fn paragraphs<'t>(spans: &[Span<'t>]) -> Vec<Vec<(&'t str, bool)>> {
    let mut paragraphs = vec![Vec::new()];
    for span in spans {
        let mut parts = span.text.split('\n');
        if let Some(first) = parts.next()
            && !first.is_empty()
            && let Some(last) = paragraphs.last_mut()
        {
            last.push((first, span.bold));
        }
        for part in parts {
            let mut paragraph = Vec::new();
            if !part.is_empty() {
                paragraph.push((part, span.bold));
            }
            paragraphs.push(paragraph);
        }
    }
    paragraphs
}

fn shape_pieces<'t>(
    paragraph: &[(&'t str, bool)],
    fonts: FontPair<'_>,
) -> Result<Vec<Piece<'t>>, TextError> {
    paragraph
        .iter()
        .map(|&(original, bold)| {
            // A tab is set as a space (same byte length, so clusters match).
            let text = original.replace('\t', " ");
            let glyphs = fonts.face(bold).shape(&text)?;
            Ok(Piece {
                bold,
                text,
                original,
                glyphs,
            })
        })
        .collect()
}

fn atoms(pieces: &[Piece<'_>], fonts: FontPair<'_>, size: FontSize) -> Vec<Atom> {
    let mut atoms = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        let face = fonts.face(piece.bold);
        let glyphs = &piece.glyphs;
        let mut start = 0;
        while start < glyphs.len() {
            let cluster = glyphs[start].cluster;
            let mut end = start + 1;
            while end < glyphs.len() && glyphs[end].cluster == cluster {
                end += 1;
            }
            let text_end = glyphs.get(end).map_or(piece.text.len(), |g| g.cluster);
            let units: i64 = glyphs[start..end]
                .iter()
                .map(|g| i64::from(g.x_advance))
                .sum();
            let text = piece.text.get(cluster..text_end).unwrap_or("");
            atoms.push(Atom {
                piece: index,
                glyphs: start..end,
                text: cluster..text_end,
                width_nm: face.units_to_nm(units, size),
                is_space: !text.is_empty() && text.bytes().all(|b| b == b' '),
            });
            start = end;
        }
    }
    atoms
}

struct Breaker {
    max_nm: i64,
    lines: Vec<Vec<usize>>,
    current: Vec<usize>,
    current_nm: i64,
    has_word: bool,
    warnings: Vec<TextWarning>,
}

impl Breaker {
    fn run(&mut self, pieces: &[Piece<'_>], atoms: &[Atom]) {
        let mut index = 0;
        let mut pending: Vec<usize> = Vec::new();
        let mut pending_nm = 0;
        while index < atoms.len() {
            if atoms[index].is_space {
                // Leading spaces of the paragraph's first line are kept;
                // spaces at the start of a wrapped line are dropped.
                if self.has_word || self.lines.is_empty() {
                    pending.push(index);
                    pending_nm += atoms[index].width_nm;
                }
                index += 1;
                continue;
            }
            let start = index;
            while index < atoms.len() && !atoms[index].is_space {
                index += 1;
            }
            let word = start..index;
            let word_nm: i64 = atoms[word.clone()].iter().map(|a| a.width_nm).sum();
            if self.has_word && self.current_nm + pending_nm + word_nm > self.max_nm {
                self.flush();
                pending.clear();
                pending_nm = 0;
            }
            self.current.append(&mut pending);
            self.current_nm += pending_nm;
            pending_nm = 0;
            if self.current_nm + word_nm <= self.max_nm {
                self.current.extend(word);
                self.current_nm += word_nm;
            } else {
                self.break_word(word, pieces, atoms);
            }
            self.has_word = true;
        }
        // Trailing spaces (still pending) are dropped.
        self.flush_last();
    }

    /// Places a word that does not fit on the (otherwise empty) line,
    /// breaking it between clusters.
    fn break_word(&mut self, word: std::ops::Range<usize>, pieces: &[Piece<'_>], atoms: &[Atom]) {
        let text: String = atoms[word.clone()]
            .iter()
            .map(|a| pieces[a.piece].original.get(a.text.clone()).unwrap_or(""))
            .collect();
        self.warnings
            .push(TextWarning::LongWordBroken { word: text });
        for index in word {
            let width = atoms[index].width_nm;
            let has_content = self.current.iter().any(|&i| !atoms[i].is_space);
            if has_content && self.current_nm + width > self.max_nm {
                self.flush();
            }
            self.current.push(index);
            self.current_nm += width;
        }
    }

    fn flush(&mut self) {
        self.lines.push(std::mem::take(&mut self.current));
        self.current_nm = 0;
        self.has_word = false;
    }

    fn flush_last(&mut self) {
        if !self.current.is_empty() || self.lines.is_empty() {
            self.flush();
        }
    }
}

fn assemble(
    line: &[usize],
    pieces: &[Piece<'_>],
    atoms: &[Atom],
    max_nm: i64,
    alignment: Alignment,
) -> TextLine {
    let width_nm: i64 = line.iter().map(|&i| atoms[i].width_nm).sum();
    let offset_nm = match alignment {
        Alignment::Left => 0,
        Alignment::Center => ((max_nm - width_nm) / 2).max(0),
        Alignment::Right => (max_nm - width_nm).max(0),
    };
    let mut runs: Vec<LineRun> = Vec::new();
    let mut x_nm = offset_nm;
    let mut run_start_nm = x_nm;
    let mut current: Option<(usize, Vec<PositionedGlyph>)> = None;
    for &index in line {
        let atom = &atoms[index];
        let piece = &pieces[atom.piece];
        if current.as_ref().is_some_and(|(p, _)| *p != atom.piece) {
            if let Some((p, glyphs)) = current.take() {
                runs.push(run(pieces[p].bold, run_start_nm, x_nm, glyphs));
            }
            run_start_nm = x_nm;
        }
        let (_, glyphs) = current.get_or_insert_with(|| (atom.piece, Vec::new()));
        for (n, shaped) in piece.glyphs[atom.glyphs.clone()].iter().enumerate() {
            let text = if n == 0 {
                piece.original.get(atom.text.clone()).unwrap_or("")
            } else {
                ""
            };
            glyphs.push(PositionedGlyph {
                glyph: shaped.glyph,
                x_advance: shaped.x_advance,
                x_offset: shaped.x_offset,
                y_offset: shaped.y_offset,
                text: text.to_owned(),
            });
        }
        x_nm += atom.width_nm;
    }
    if let Some((p, glyphs)) = current {
        runs.push(run(pieces[p].bold, run_start_nm, x_nm, glyphs));
    }
    TextLine {
        runs,
        width: nm_to_length(width_nm),
    }
}

fn run(bold: bool, start_nm: i64, end_nm: i64, glyphs: Vec<PositionedGlyph>) -> LineRun {
    LineRun {
        bold,
        x: nm_to_length(start_nm),
        width: nm_to_length(end_nm - start_nm),
        glyphs,
    }
}

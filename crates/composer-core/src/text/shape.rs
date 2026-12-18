//! OpenType shaping with harfrust: kerning, ligatures and glyph selection
//! from the font's own tables. Left to right only (decided, Q9).

use harfrust::{Buffer, BufferFlags, ClusterLevel, Direction, ShapeOptions, ShaperFont};

use super::{FontFace, GlyphId, TextError};

/// One shaped glyph, in font units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ShapedGlyph {
    /// The glyph.
    pub glyph: GlyphId,
    /// Byte offset in the shaped text of the first character this glyph
    /// belongs to. Non-decreasing (left to right).
    pub cluster: usize,
    /// How far the pen moves after the glyph, kerning included.
    pub x_advance: i32,
    /// Horizontal displacement of the glyph from the pen (mark positioning).
    pub x_offset: i32,
    /// Vertical displacement, y up.
    pub y_offset: i32,
}

/// Rejects text with right-to-left characters: v1 has no bidirectional
/// layout, and printing Hebrew or Arabic in the wrong order would be worse
/// than refusing (`docs/ARCHITECTURE.md` §6.3).
///
/// Checked: Hebrew, Arabic, Syriac, Thaana, N'Ko, Samaritan, Mandaic and
/// their supplements and presentation forms, the right-to-left ranges of the
/// supplementary planes, and the explicit right-to-left marks and controls.
pub fn check_direction(text: &str) -> Result<(), TextError> {
    match text.chars().find(|&c| is_right_to_left(c)) {
        Some(character) => Err(TextError::RightToLeft { character }),
        None => Ok(()),
    }
}

fn is_right_to_left(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0590..=0x08FF        // Hebrew … Arabic Extended-A
        | 0xFB1D..=0xFDFF      // Hebrew and Arabic presentation forms A
        | 0xFE70..=0xFEFF      // Arabic presentation forms B (and BOM, harmless)
        | 0x10800..=0x10FFF    // Cypriot … Old Turkic and other RTL scripts
        | 0x1E800..=0x1EFFF    // Mende Kikakui, Adlam, Arabic mathematical symbols
        | 0x200F               // RIGHT-TO-LEFT MARK
        | 0x202B | 0x202E      // RLE, RLO
        | 0x2067 // RLI
    ) && c != '\u{FEFF}'
}

impl FontFace {
    /// Shapes one piece of text with this font: kerning and standard
    /// ligatures applied, left to right.
    ///
    /// Errors: a right-to-left character, or a character the font has no
    /// glyph for (named in the error, with the font). Newlines and tabs are
    /// not handled here; [`wrap`](super::wrap) splits at them first.
    pub fn shape(&self, text: &str) -> Result<Vec<ShapedGlyph>, TextError> {
        check_direction(text)?;
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.set_direction(Direction::LeftToRight);
        buffer.guess_segment_properties();
        // Separate clusters per character where the font allows, so lines
        // can be broken inside a word that is too long.
        buffer.set_cluster_level(ClusterLevel::MonotoneCharacters);
        buffer.set_flags(BufferFlags::BEGINNING_OF_TEXT | BufferFlags::END_OF_TEXT);
        let font = ShaperFont::new(self.font());
        harfrust::shape(&font, &mut buffer, ShapeOptions::new()).map_err(|error| {
            TextError::Shaping {
                font: self.display_name().to_owned(),
                message: error.to_string(),
            }
        })?;
        let mut glyphs = Vec::with_capacity(buffer.len());
        for (info, position) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
            let cluster = usize::try_from(info.cluster).unwrap_or(usize::MAX);
            let glyph = u16::try_from(info.glyph_id).unwrap_or(0);
            if glyph == 0 {
                return Err(TextError::MissingGlyph {
                    character: self.missing_character(text, cluster),
                    font: self.display_name().to_owned(),
                });
            }
            glyphs.push(ShapedGlyph {
                glyph: GlyphId::new(glyph),
                cluster,
                x_advance: position.x_advance,
                x_offset: position.x_offset,
                y_offset: position.y_offset,
            });
        }
        Ok(glyphs)
    }

    /// The character of a `.notdef` cluster that the charmap cannot map.
    fn missing_character(&self, text: &str, cluster: usize) -> char {
        let rest = text.get(cluster..).unwrap_or(text);
        rest.chars()
            .find(|&c| self.glyph_for_char(c).is_none())
            .or_else(|| rest.chars().next())
            .unwrap_or('\u{FFFD}')
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_to_left_text_is_rejected() {
        assert!(check_direction("Rechnung 2026 – Grüße, € 1.234,56").is_ok());
        assert_eq!(
            check_direction("Shalom שלום"),
            Err(TextError::RightToLeft { character: 'ש' })
        );
        assert_eq!(
            check_direction("مرحبا"),
            Err(TextError::RightToLeft { character: 'م' })
        );
        assert_eq!(
            check_direction("a\u{202E}b"),
            Err(TextError::RightToLeft {
                character: '\u{202E}'
            })
        );
        assert!(check_direction("\u{FEFF}x").is_ok());
    }
}

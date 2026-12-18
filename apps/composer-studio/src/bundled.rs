//! The themes that ship with the designer, as templates: a new theme
//! starts as a copy of one of them, with a new id (`docs/ARCHITECTURE.md`
//! §5.1: bundled themes are only templates). Classic and Modern ship
//! their fonts (SIL Open Font License, which allows redistribution);
//! LayArt is not bundled: it names Rotis, which its user supplies.

use invoicecomposer::{ThemeFiles, ThemeSpec};

use crate::StudioError;

/// A bundled theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Template {
    /// DIN 5008 letter, Source Sans 3.
    Classic,
    /// Colour band, Lato.
    Modern,
}

impl Template {
    /// Every bundled theme.
    pub const ALL: [Self; 2] = [Self::Classic, Self::Modern];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Modern => "Modern",
        }
    }

    /// `theme.json` and the files of the bundled folder (without its
    /// README, which describes the bundled theme, not a copy).
    fn contents(self) -> (&'static str, Vec<(&'static str, &'static [u8])>) {
        match self {
            Self::Classic => (
                include_str!("../../../themes/classic/theme.json"),
                vec![
                    (
                        "assets/logo-placeholder.svg",
                        include_bytes!("../../../themes/classic/assets/logo-placeholder.svg"),
                    ),
                    (
                        "fonts/OFL-SourceSans3.txt",
                        include_bytes!("../../../themes/classic/fonts/OFL-SourceSans3.txt"),
                    ),
                    (
                        "fonts/SourceSans3-Bold.otf",
                        include_bytes!("../../../themes/classic/fonts/SourceSans3-Bold.otf"),
                    ),
                    (
                        "fonts/SourceSans3-Regular.otf",
                        include_bytes!("../../../themes/classic/fonts/SourceSans3-Regular.otf"),
                    ),
                ],
            ),
            Self::Modern => (
                include_str!("../../../themes/modern/theme.json"),
                vec![
                    (
                        "assets/logo-placeholder.svg",
                        include_bytes!("../../../themes/modern/assets/logo-placeholder.svg"),
                    ),
                    (
                        "fonts/Lato-Bold.ttf",
                        include_bytes!("../../../themes/modern/fonts/Lato-Bold.ttf"),
                    ),
                    (
                        "fonts/Lato-Regular.ttf",
                        include_bytes!("../../../themes/modern/fonts/Lato-Regular.ttf"),
                    ),
                    (
                        "fonts/OFL-Lato.txt",
                        include_bytes!("../../../themes/modern/fonts/OFL-Lato.txt"),
                    ),
                ],
            ),
        }
    }

    /// The bundled theme as it ships (same id and name).
    pub fn load(self) -> Result<(ThemeSpec, ThemeFiles), StudioError> {
        let (json, contents) = self.contents();
        let spec = ThemeSpec::from_json(json)?;
        let mut files = ThemeFiles::new();
        for (path, bytes) in contents {
            files.insert(path, bytes.to_vec())?;
        }
        Ok((spec, files))
    }
}

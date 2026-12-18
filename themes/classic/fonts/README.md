# Fonts of the Classic theme

The Classic theme is set in **Rotis Semi Sans** (Regular and Bold), as
InvoiceTool's invoice is. Rotis is a commercial font: its files are not part
of this repository and must never be committed (`.gitignore` here ignores
everything but this README).

`theme.json` names the files the theme expects:

| Role    | Regular                       | Bold                               |
|---------|-------------------------------|------------------------------------|
| `rotis` | `fonts/RotisSemiSansStd.otf`  | `fonts/RotisSemiSansStd-Bold.otf`  |

Supply them in either way:

- copy your licensed files into this folder, or
- keep them where they are and pass that folder when loading the theme:
  `ThemeOptions::new().with_font_dir("…/InvoiceTool/resources/fonts")`.
  A font folder is searched by file name when a file is not in the theme.

Without the files, loading the theme fails with `ThemeError::MissingFont`
naming the role and the file.

The files are checked when the theme is loaded and again when a PDF is
written: Rotis Semi Sans Std has `fsType` 4 (preview and print), which allows
embedding a subset in the PDF.

The tests use Source Sans 3 (SIL OFL) under the Rotis file names in a
temporary folder (`testdata/themes/classic.rs`); every baseline of the theme
is fixed at 0.8 em, so positions do not depend on the font. Local tests with
the real files: `INVOICECOMPOSER_ROTIS_DIR=<folder> cargo test -p
composer-pdf --test classic -- --ignored`.

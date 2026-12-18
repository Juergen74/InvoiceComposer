# InvoiceComposer

Composes invoices from structured data and a portable theme, and renders them
to PDF/A-3b (with the Factur-X XML attached) and to a pixel preview of the same
layout. Its first client is InvoiceTool.

**Status: milestone M7** — workspace, crate boundaries, public facade
skeleton, the versioned integration model (`InvoiceDocument` v1) with JSON and
validation, display-list data types, demo fixtures, CI and dependency checks
(M1); fonts and text: font loading with the embedding-rights check, shaping,
line breaking and glyph runs in the display list (M2); the PDF/A-3b writer
for the display list with subsetted CID fonts, PNG images with transparency,
vector paths, sRGB output intent, Factur-X XMP and the XML attachment,
byte-identical for identical input and validated by StrictPDF (M3, see
[`docs/M3_PDF_BACKEND_DECISION.md`](docs/M3_PDF_BACKEND_DECISION.md)); the
raster preview of the same display list with inspection overlays and hit
testing, within the calibrated pixel tolerance G3 on every platform (M4, see
[`docs/M4_RASTER_PREVIEW.md`](docs/M4_RASTER_PREVIEW.md)); theme folders
(`theme.json` v1 with fonts, PNG and SVG assets, validated when loaded) and
the single-page layout engine that turns a document and a theme into that
display list, with InvoiceTool's invoice recreated as the LayArt theme (M5,
see [`docs/M5_LAYOUT_ENGINE.md`](docs/M5_LAYOUT_ENGINE.md)); pagination
over as many pages as an invoice needs, the bundled Classic and Modern
themes and demo invoices with 1 to 60 positions (M6, see
[`docs/M6_PAGINATION.md`](docs/M6_PAGINATION.md); the designer's GUI
framework: [`docs/M6_GUI_FRAMEWORK.md`](docs/M6_GUI_FRAMEWORK.md)); the
theme designer `composer-studio` (egui), with a live preview drawn by the
library itself, undo, atomic saving and theme export that leaves font files
out unless their distribution is confirmed (M7, see
[`docs/M7_THEME_DESIGNER.md`](docs/M7_THEME_DESIGNER.md)). See
[`docs/IMPLEMENTATION_ROADMAP.md`](docs/IMPLEMENTATION_ROADMAP.md).

## Layout

| Path | Contents |
|---|---|
| `crates/invoicecomposer` | Public facade, the only stable API |
| `crates/composer-core` | Integration model, fonts and text, PNG decoding, themes (incl. SVG import), layout, display list |
| `crates/composer-pdf` | Display list → PDF/A-3b with the Factur-X attachment (pdf-writer) |
| `crates/composer-raster` | Display list → RGBA pixels, overlays, hit testing (tiny-skia) |
| `testdata/` | Display lists, the bundled themes' set-up and display-list dumps shared by the tests |
| `themes/classic` | The bundled generic theme (Source Sans 3, OFL, included; placeholder logo) |
| `themes/modern` | The bundled alternative theme (Lato, OFL, included; placeholder logo) |
| `themes/layart` | InvoiceTool's invoice as a theme (Rotis supplied by the user, see `fonts/README.md`) |
| `apps/composer-studio` | The theme designer (egui/eframe): the only crate with GUI dependencies |
| `fuzz/` | Fuzz targets for the theme parser and SVG import (cargo-fuzz, nightly) |
| `tools/layer-check` | Asserts the allowed crate edges and module directions |
| `demo/` | Demonstration invoices (JSON); `demo/invalid/` holds rejected inputs |
| `docs/` | Architecture, integration contract, roadmap, decisions |

`composer-pdf` and `composer-raster` never depend on each other, and no library
crate depends on a GUI crate. `tools/layer-check` and `deny.toml` enforce this.

## Calculation contract

InvoiceTool supplies final, already calculated and rounded display amounts.
InvoiceComposer never performs monetary arithmetic and never rounds:
`invoicecomposer::Decimal` is a validated decimal string with no arithmetic
operations, which compile-fail tests guard. VAT rows are rendered exactly as
supplied, one per (tax category, rate). See
[`docs/INTEGRATION.md`](docs/INTEGRATION.md) §4.3.

## Development

Rust 1.95 or newer (edition 2024).

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo test --workspace --doc --locked     # includes the Decimal compile-fail tests
cargo run -p layer-check --locked
cargo deny --locked check                 # needs cargo-deny 0.22
```

The demo fixtures must stay in canonical JSON form (they are compared byte for
byte). After an intended model change, rewrite them with
`INVOICECOMPOSER_BLESS=1 cargo test -p invoicecomposer --test fixtures` and
review the diff.

The line breaks of the demo texts are compared with
`crates/composer-core/tests/expected/wrap.txt`; after an intended change,
rewrite it with `INVOICECOMPOSER_BLESS=1 cargo test -p composer-core --test wrap`
and review the diff. The display lists of every demo with every bundled theme
(`--test pagination` in `composer-core`) and the golden PDFs (`--test layart`
and `--test pages` in `composer-pdf`) are compared the same way.

Compose an invoice from the command line:

```sh
cargo run -p invoicecomposer --example compose -- themes/layart demo/domestic.json \
    out.pdf --font-dir ../InvoiceTool/resources/fonts --preview out.ppm
# A bundled theme needs no font folder; several pages give out-p1.ppm, out-p2.ppm, …
cargo run -p invoicecomposer --example compose -- themes/classic demo/sixty-positions.json \
    out.pdf --preview out.ppm
```

## Theme designer

```sh
cargo run --release -p composer-studio
# Open a theme directly; fonts a theme names but does not contain (Rotis)
# come from a font folder and are never copied into the theme:
cargo run --release -p composer-studio -- themes/layart \
    --font-dir ../InvoiceTool/resources/fonts
```

The designer's editing, saving, import and export are tested without a
window (`cargo test -p composer-studio`); the edit latency needs a release
build: `cargo test --release -p composer-studio --test latency`.

## Fonts

Tests use two SIL OFL fonts committed unmodified in
`crates/composer-core/tests/fonts/` (Lato, TrueType; Source Sans 3, CFF).
Commercial fonts are never committed. InvoiceTool's Rotis faces are checked by
a local test that is ignored by default; point it at the folder holding
`RotisSemiSansStd.otf` and `RotisSemiSansStd-Bold.otf`:

```sh
INVOICECOMPOSER_ROTIS_DIR=../InvoiceTool/resources/fonts \
    cargo test -p composer-core --test rotis -- --ignored
INVOICECOMPOSER_ROTIS_DIR=../InvoiceTool/resources/fonts \
    cargo test -p composer-pdf --test layart -- --ignored
```

# InvoiceComposer — Implementation Roadmap

Status: **M0 accepted with corrections** (2026-12-18, see `M0_REVIEW_DECISIONS.md`).
**M1 accepted** (2026-12-18; see "M1 implementation notes").
**M2–M7 accepted** (2026-12-18). **M8 merged** (2026-12-19,
[InvoiceTool PR #9](https://github.com/Juergen74/InvoiceTool/pull/9); see "M8
implementation notes"), follow-ups from the first comparison in review.

Each milestone is small, ends in something verifiable, and has written
acceptance criteria. Nothing in a later milestone is started before the earlier
one is accepted. Milestones after M8 are listed only as candidates.

## Dependency graph

```
M0 Architecture (this) ──► M1 Workspace + model + display list
                              │
            ┌─────────────────┼────────────────────┐
            ▼                 ▼                    ▼
   M2 Fonts + text       M4 Raster preview    (M3 needs M2)
            │                 ▲
            ▼                 │
   M3 PDF writer spike ───────┤
     (PDF/A-3b + XML)         │
            │                 │
            ▼                 │
   M5 Theme format + layout engine (single page) ─┘
            │
            ▼
   M6 Pagination + Classic theme + demo data
            │
     ┌──────┴──────────┐
     ▼                 ▼
 M7 Designer app   M8 InvoiceTool integration (adapter, behind a setting)
     (GUI chosen)      │
                       ▼
                  M9 Migration: retire template/overlay/PDFium in InvoiceTool
```

M2 and M4 can run in parallel once M1 is done; M4 can start with rects and
lines and gain glyphs when M2 lands. The M3 PDF items that do not need text
(paths, PNG, XMP, output intent, attachment) can be spiked before M2 is complete.

---

## M1 — Workspace, crate boundaries, integration model

**Goal:** the skeleton everything else hangs on. **No rendering of any kind.**

Scope (deliberately limited to this list):
- **Workspace structure**: Cargo workspace, lints, `deny.toml`, MSRV, as in
  StrictPDF/StrictInvoice.
- **Crate boundaries**: `composer-core`, `composer-pdf`, `composer-raster`,
  `invoicecomposer` as (mostly empty) crates with the allowed dependency edges;
  `apps/composer-studio` is not created yet.
- **Public facade skeleton**: the `invoicecomposer` API surface from
  `ARCHITECTURE.md` §4 as signatures and typed errors; functions that need later
  milestones return a typed "not implemented" error, not `todo!()`/panics.
- **Versioned `InvoiceDocument` model** (`model::v1`) and the **initial
  integration data types** (`INTEGRATION.md` §4): parties, address, invoice
  info, positions with tax category and exemption reason, totals with the
  VAT breakdown per (tax category, rate), payment, texts, custom fields,
  `Decimal` (no arithmetic, no rounding), `Date`, `LanguageTag`, `TaxCategory`.
- **Minimal display-list types**: `LaidOutDocument`, `Page`, `Item`,
  `Primitive`, `SourceTag` as data types only (nothing produces or consumes
  them yet).
- **JSON serialisation and validation** of the model with the version header;
  structural validation as in `INTEGRATION.md` §4.4.
- **Demo fixtures** in `demo/`: domestic, international, several VAT rates and
  tax categories (incl. reverse charge and exempt), long texts, 30+ positions;
  plus invalid fixtures.
- **CI and architectural dependency checks**: CI on Linux/Windows/macOS,
  `tools/layer-check` asserting the crate edges, `cargo deny`.

Explicitly **not** in M1: fonts, text shaping, layout, PDF generation,
rasterisation, theme loading, SVG/PNG handling, GUI.

Acceptance:
- `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo deny check`,
  `layer-check` pass on all three OSes.
- `layer-check` fails if `composer-pdf` and `composer-raster` depend on each
  other or if any library crate depends on a GUI crate (tested with a
  deliberately broken manifest in the tool's own tests).
- Every demo fixture round-trips JSON → model → JSON byte-identically.
- Tax categories, including unknown codes (`Other`), round-trip unchanged.
- Invalid fixtures (bad decimal, unknown version, duplicate (tax category,
  rate) VAT entry, empty number) give the documented `DocumentError`.
- A test proves `Decimal` exposes no arithmetic and no rounding (compile-fail
  test).
- Dependencies: serde, serde_json only.

### M1 implementation notes

Choices made while implementing M1, for review:

- **Facade signatures.** `render_page` and `hit_test` return `Result` (typed
  `RasterError`) instead of a bare value, so the M1 stubs can report
  "not implemented" without panicking; later they report an invalid page
  index the same way. `layout` and `compose_pdf` validate the document first.
  `Theme` exists as a type, but `Theme::load` returns
  `ThemeError::NotImplemented` until M5, so no theme can be created yet.
  Added `parse_document`, `document_to_json` and `validate_document`.
- **Display-list geometry** is stored as whole micrometres (`Length`, `i32`),
  the 1/1000 mm grid of `ARCHITECTURE.md` §6.1, so guarantee G2 holds by
  construction. M1 has the `Rect` and `Line` primitives only; `GlyphRun` (M2),
  `Path` and `Image` are added as variants of the non-exhaustive `Primitive`.
  Font and image sets join `LaidOutDocument` with them.
- **JSON form.** Decimals, dates and codes are JSON strings; a JSON number
  where a decimal is expected is rejected, so no amount ever passes through
  floating point. Tax categories are their UNTDID 5305 code (`"S"`, `"AE"`,
  unknown codes verbatim). Unknown fields are rejected. The canonical text is
  `serde_json`'s pretty form plus a final newline; absent optional values and
  empty optional lists are omitted.
- **Validation** beyond §4.4 of `INTEGRATION.md`, all structural: a service
  period must not end before it starts; custom field keys must be usable as
  `custom.<key>` bindings (`a-z`, `0-9`, `_`) and unique; texts may contain
  no control characters other than newline and tab. VAT rates are compared
  for duplicates without trailing fractional zeros (`19` = `19.00`); this
  drops zeros and never rounds.
- **Decimal** syntax is `-?[0-9]+(\.[0-9]+)?` without superfluous leading
  zeros, at most 64 characters; the scale is kept exactly.
- **Licence.** MIT, as StrictPDF and StrictInvoice (decided in the M1 review).

## M2 — Fonts and text

**Goal:** measure and shape text exactly once, for all consumers.

Scope:
- `FontFace`: load TTF/OTF from bytes, embedding permission, charmap, metrics,
  outlines (skrifa), shaping (harfrust).
- Text runs with bold switching; wrapping at spaces/newlines; alignment;
  missing-glyph error; long-word warning.
- `GlyphRun` primitive in the display list.

Acceptance:
- Unit tests with two OFL fonts (one TrueType, one CFF): advances match the
  font's `hmtx`/CFF widths; kerning pair applied; wrapping results match
  expected line breaks for the demo texts; missing glyph names the character.
- Restricted-licence font (`fsType` = 2) is rejected.
- The user's Rotis faces work in a local, uncommitted test (documented how to run).

### M2 implementation notes

Choices made while implementing M2. Reviewed 2026-12-18: the embedding check
at load (M3 still rechecks at export), rejecting variable fonts and
collections, the Zlib licence, and committing the unmodified OFL test fonts
(Rotis stays local) are **accepted**.

- **Dependencies.** skrifa 0.50 (`default-features = false`, `std`) and
  harfrust 0.16, both on read-fonts 0.47, in `composer-core` only; `deny.toml`
  and `layer-check` enforce this. New transitive licence: Zlib (foldhash).
- **Modules.** `text` (fonts, shaping, line breaking) imports no sibling
  module; `display` may use `text` (glyph types, the font set). The length
  unit moved to a new `geometry` module (still re-exported as
  `display::Length`) so `text` can measure in it without importing `display`.
  `layout::text` turns set text into glyph runs; M5 builds on it.
- **Embedding rights at load.** `FontFace::from_bytes` already rejects fonts
  that may not be embedded (`fsType` restricted licence = 2, or bitmap only),
  because every font ends up in a PDF/A file. Preview & print (Rotis) and
  editable are accepted; `fsType` bit 8 (no subsetting) is reported for M3.
  Missing OS/2 table = no restriction.
- **Also rejected at load:** font collections (`.ttc`), variable fonts
  (`fvar`; use static instances) and fonts without `glyf` or `CFF ` outlines
  (CFF2, bitmap-only). All are typed `FontError`s.
- **Exact measurement.** Shaping is in font units; font units become lengths
  with integer arithmetic only (nanometres internally, micrometres in the
  display list), so line breaks are identical on every platform (G2). Font
  sizes are `FontSize` in millipoints (10.5 pt exact).
- **`GlyphRun`** stores font id, size, colour, baseline origin and glyphs
  with advances and offsets **in font units** plus the cluster text (for
  `ToUnicode`). Back ends position glyphs from these numbers and never shape.
  `LaidOutDocument` gained `fonts: FontSet`; it now serialises only (fonts
  appear as descriptors in dumps), pages still round-trip.
- **Line breaking** as InvoiceTool: at U+0020 and tab (set as a space),
  never at no-break space; `\n` forces a line; spaces at a break are dropped,
  leading spaces of a paragraph kept; an over-long word is broken between
  characters with `TextWarning::LongWordBroken`. Bold and regular runs that
  touch without a space form one word.
- **RTL** characters (Hebrew, Arabic and other RTL blocks, RLM/RLE/RLO/RLI)
  give `TextError::RightToLeft`. Vertical metrics follow OS/2 typo metrics
  when `USE_TYPO_METRICS` is set, else `hhea`.
- **Tests.** Lato (TrueType, 2000 upem) and Source Sans 3 Regular/Bold (CFF),
  unmodified OFL files in `crates/composer-core/tests/fonts/`. Expected
  advances, kerning and ligatures come from fontTools and HarfBuzz; the demo
  text line breaks (`tests/expected/wrap.txt`) were cross-checked with an
  independent line breaker on HarfBuzz advances. The Rotis test
  (`tests/rotis.rs`) is ignored by default and was run against InvoiceTool's
  Rotis files.

## M3 — PDF feasibility spike → PDF exporter v1

**Goal:** prove PDF/A-3b output with an XML attachment from the display list.
`pdf-writer` is the initial candidate, `krilla` the alternative
(`TECHNOLOGY_ASSESSMENT.md` §5.2). The spike comes first and is small; the
exporter is only built out after its decision record.

Spike — must demonstrate, each with a StrictPDF `Compliant` result:
1. TrueType font embedding and subsetting.
2. CFF font embedding and subsetting, including a locally supplied Rotis font
   (user-provided, not committed; documented how to run).
3. Correct ToUnicode extraction.
4. PNG with transparency.
5. Vector paths.
6. PDF/A-3b metadata and sRGB output intent.
7. Factur-X XMP extension.
8. Associated XML attachment.
9. StrictPDF `Compliant` for the combined document.

If any item is disproportionately difficult with `pdf-writer`, reassess krilla
before implementing a substantial custom PDF back end.

Exporter v1 scope (after the decision): `composer-pdf` with pages, content
streams for rect/line/path/glyph runs, CID fonts with subsetting, ToUnicode,
PNG with SMask, sRGB output intent, XMP, `AssociatedFile` +
`XmpExtension::FacturX`, reproducible IDs and object order; test harness with
StrictPDF on every generated PDF and an attachment extraction check.

Acceptance:
- All nine spike items demonstrated; StrictPDF `Compliant` on each fixture.
- Extracted attachment bytes equal the input; `/AF`, `EmbeddedFiles`,
  `AFRelationship /Alternative`, `text/xml`, `fx:` properties present.
- Text in the PDF is extractable (ToUnicode) and matches the input strings.
- Guarantee G1 (`ARCHITECTURE.md` §6.6): generating twice gives byte-identical
  files, and Linux/Windows/macOS CI produce identical bytes.
- Written decision record: pdf-writer kept or krilla adopted, with reasons.

### M3 implementation notes

Choices made while implementing M3, for review. The back-end decision and the
evidence for each spike item are in `M3_PDF_BACKEND_DECISION.md`.

- **Back end.** pdf-writer 0.16 kept; subsetter 0.2 (without its
  variable-font feature, so no second skrifa) and miniz_oxide 0.9 in
  `composer-pdf` only. The spike and exporter v1 are one piece of code: the
  spike fixtures are the exporter's test suite.
- **Display list.** New primitives `Path` (move/line/cubic/close, fill with
  non-zero or even-odd rule, optional stroke; page coordinates, no
  transform) and `Image` (an `ImageId` stretched into a rectangle; the layout
  applies the fit mode). `LaidOutDocument` gained `images: ImageSet`, which
  dumps as descriptors like the font set.
- **PNG decoding** in `composer-core` (new module `image`, png 0.18, imports
  no sibling module): every colour type and bit depth becomes 8-bit grey or
  RGB plus an optional alpha channel; a fully opaque alpha is dropped; colour
  profile chunks are ignored (sRGB). Limits: 16 384 px a side, 128 MiB decoded.
- **Fonts.** Type0/Identity-H CID fonts, CIDs = subset glyph ids; `W` from
  `hmtx`, kerning and offsets written as `TJ` adjustments and `Ts` rise
  computed from integer font units, so nothing accumulates. `FontFace` gained
  `descriptor_metrics()` (bbox, italic angle, weight, style) and
  `check_embedding()`, which the writer calls before embedding each face
  (export recheck of the embedding rights, decided in the M0 review).
- **Metadata.** XMP written by hand from one template; Info always mirrors it
  (`Producer`/`Creator` "InvoiceComposer", without a version, so output does
  not change with releases that write the same objects). No dates are written
  unless `PdfOptions::timestamp` is set. `Lang` and `DisplayDocTitle` from
  the document metadata.
- **Errors.** `PdfError` lost `NotImplemented` and gained `NoPages`,
  `UnknownFont`, `UnknownImage`, `Font`, `InvalidPath`,
  `UnsupportedPrimitive` and `InvalidAttachment` (bad file name or MIME type,
  Factur-X metadata without the XML).
- **Tests.** Fixtures per spike item plus a two-page and a combined
  invoice-like page; StrictPDF on each; committed expected PDFs compared byte
  for byte on all CI platforms (`INVOICECOMPOSER_BLESS=1` rewrites them); a
  test-only reader checks `ToUnicode` text, the attachment and the font
  objects. The Rotis test is local and ignored by default:
  `INVOICECOMPOSER_ROTIS_DIR=… cargo test -p composer-pdf --test rotis -- --ignored`.
- **StrictPDF** is a dev-dependency of `composer-pdf` at tag v1.1.0 (git; v1.0.0 until M9).
  `tools/layer-check` allows exactly that git source, only as a dev
  dependency of `composer-pdf`; `deny.toml` allows the repository.

## M4 — Raster preview component

**Goal:** draw the same display list to pixels; inspect it.

Scope:
- `composer-raster`: rect, line, path, glyph run (outlines from `FontFace`),
  image; scale parameter; overlays (element bounds, margins); `hit_test`.
- Minimal standalone viewer (winit + softbuffer) or CLI that writes PNGs.

Acceptance:
- Guarantee G3 calibrated and documented: the pixel tolerance is fixed, and
  golden PNGs for the M3 display list at 2 scales match within it on all OSes.
  Pixel-identical output across OSes is not required.
- PDF-vs-preview comparison (hayro, dev-only) within an agreed tolerance for
  all fixtures.
- `hit_test` returns the right `SourceTag` for points inside each element.
- An A4 page with the demo invoice renders in < 50 ms at 150 dpi on a
  developer machine (debug-free release build).

### M4 implementation notes

Choices made while implementing M4; accepted in the M4 review (2026-12-18,
`M4_RASTER_PREVIEW.md` §8). The full record, with the calibration data, is
`M4_RASTER_PREVIEW.md`.

- **One display list, two consumers.** `composer-raster` draws the
  `LaidOutDocument` that `composer-pdf` writes: glyph runs as the outlines of
  their own faces at the positions the run states (M2 `GlyphOutlines`,
  unhinted), rects/lines/paths with the PDF's default stroke rules, images
  from the shared `ImageSet`. It never shapes, wraps or places anything.
- **tiny-skia 0.12** (no `png-format`) in `composer-raster` only; png (golden
  images) and hayro (PDF-vs-preview) are dev dependencies, which
  `tools/layer-check` now distinguishes (`dev_external`).
- **API.** `render_page`, `render_page_with(RenderOptions { px_per_mm,
  overlays })`, `hit_test`, `page_size_px`, `tolerance::{G3, compare, check}`;
  `RasterError` with typed variants instead of `NotImplemented`.
- **G3 fixed** at ≤ 2/255 on ≥ 99.99 % of pixels, max 32/255; golden PNGs of
  every fixture page at 72 and 150 dpi. PDF-vs-preview at 150 dpi on 4 × 4
  pixel blocks: ≤ 16/255 on ≥ 99.9 %, max 64/255; both proven to catch a
  moved line, a missing rule and a wrong colour.
- **Fixtures** shared in `testdata/display/` (moved from `composer-pdf`), plus
  an invoice page from `demo/many-positions.json` placed by hand until M5;
  it renders in 13 ms at 150 dpi.
- **Viewer**: the `render` example writes PNGs with optional overlays and
  timing; no window toolkit before M7.

## M5 — Theme format and layout engine (single page)

**Goal:** documents and themes produce real invoice pages.

Scope:
- `theme.json` v1 schema + JSON Schema file; theme folder loading with path
  validation; colours, fonts, text styles, labels, formats, elements
  (`text`, `address`, `fields`, `heading`, `rich_text`, `image`, `rect`,
  `line`, `columns`, `positions_table`, `totals`).
- SVG logo import through usvg with the controlled subset (§6 of the
  technology assessment), PNG assets; the sRGB assumption for PNGs is made
  visible to theme authors (tracked limitation L2).
- Layout of a single page: all elements, positions table, totals block,
  formatting of dates/amounts/quantities, overflow errors.

Acceptance:
- A theme replicating today's InvoiceTool layout positions (from
  `resources/layout.xml`) renders the demo invoice with all fields in the same
  places (± 0.1 mm) as the current renderer's documented coordinates.
- Theme validation errors for: unknown field, unknown binding, path escape
  (`../`), missing font, unsupported SVG element (e.g. `<text>`, `<filter>`).
- No business arithmetic anywhere (enforced by `Decimal`); amounts printed
  exactly as provided.
- End-to-end: JSON fixture + theme → PDF → StrictPDF `Compliant`.
- Tracked limitation L1 reassessed against the formats M5 introduces
  (no-break spaces in amounts and labels), with a fixture.
- Theme parser and SVG import fuzz targets run for a fixed time in CI without
  crashes.

### M5 implementation notes

Choices made while implementing M5; accepted in the M5 review (2026-12-18,
`M5_LAYOUT_ENGINE.md` §8). The full
record is `M5_LAYOUT_ENGINE.md`.

- **Theme folder v1**: `theme.json` (schema `docs/theme.schema.json`),
  fonts and PNG/SVG assets, validated once by `Theme::load`/`load_with`
  with typed errors (unknown field with line and column, unknown binding,
  path escape incl. links, missing font, SVG feature). Fonts the theme may
  not ship are supplied through `ThemeOptions::with_font_dir`.
- **Bindings**: a closed field catalogue (`issuer.*`, `recipient.*`,
  `info.*`, `payment.*`, `totals.*`, `custom.*`; `position.*`, `vat.*`,
  `adjustment.*` only in their rows), labels per language from the theme,
  `{a|b}` alternatives.
- **Layout**: all eleven element kinds plus anchors; text through the M2
  pipeline only; overflow is an error (`min_size` may shrink a text element
  first, with a warning); every supplied VAT row printed in order, with an
  optional note (exemption reason); formatting never rounds.
- **usvg 0.51** (no default features) in `composer-core::theme::svg` only;
  SVG artwork becomes `Path` primitives.
- **LayArt theme** (`themes/layart/`; "Classic" stays reserved for M6's
  bundled theme): Jonny's LayArt invoice without the introductory text and
  with the return line at 9 pt without the contact person, artwork
  redrawn as SVG/PNG, positions from `layout.xml` (± 0.1 mm, tested), Rotis
  supplied by the user and never committed; tests use Source Sans 3 under
  the Rotis file names.
- **L1 fixed** with `/ActualText` spans; **L2 visible** as a theme warning.
- **Fuzzing**: `fuzz/` (cargo-fuzz, outside the workspace), `theme_json` and
  `svg`, 60 s per target on every CI run, 5 minutes weekly.

## M6 — Pagination, Classic theme, demonstration data

**Goal:** complete invoices of any length with a production-quality theme.

Scope:
- First/following page templates, repeated table header, keep-together of
  positions, totals placement, "Seite x von n".
- Bundled `Classic` theme (OFL fonts, vector logo placeholder) and one
  alternative (`Modern`), both with `de` and `en` labels.
- Theme designer GUI framework decision (prototype one week, write the record).

Acceptance:
- Demo invoices with 1, 12 and 60 positions paginate as specified; no position
  is split; page numbers correct; every page passes StrictPDF.
- Overflow of fixed elements is still an error with element name and sizes.
- Golden display-list dumps for all demo × theme combinations, identical on all
  three OSes (guarantee G2).

### M6 implementation notes

Reviewed by Jonny on 2026-12-18 (decisions in `M6_PAGINATION.md` §7); the
full records are `M6_PAGINATION.md` and `M6_GUI_FRAMEWORK.md`.

- **Pagination in the existing engine** (`composer-core/src/layout/pages.rs`):
  rows set once, never split, onto as many pages as needed; the end of the
  document (`pages: "last"`: totals, closing text, payment information)
  laid out as one group under the last row, growing as its text needs,
  moving up or down within the page, taking the last position along to a
  new page when it does not fit. Flexible space between rows
  (`row_gap_min`/`row_gap_max`) squeezes the last page so the totals fit
  and stretches pages the table continues from. A single position stays on
  page 1 (never an empty table there). One `LaidOutDocument` with every
  page for PDF and preview. No carried-forward subtotals (later option:
  per-position values from InvoiceTool, displayed only).
- **Theme format** (v1; no backwards compatibility needed before release): `pages` and `multi_page_only` on
  elements, `following` and header `repeat`/`background`/`gap_after` on the
  table, `page.flow_bottom`, `{page.number}`/`{page.count}` outside the
  flow; the loader rejects page numbers and cross-flow anchors in the flow.
- **LayArt**: page 1 unchanged (M5 golden files identical); following pages
  with logo, heading line, column rules, footer; "Seite x von n" on
  multi-page invoices only.
- **Classic** (Source Sans 3) and **Modern** (Lato) bundled with their OFL
  fonts and a placeholder logo, `de` and `en`.
- **Demo data**: `single-position`, `twelve-positions` (en),
  `sixty-positions`, plus the M1 demos, all with all three themes.
- **Acceptance**: 24 golden dumps (`composer-core/tests/expected/pages/`),
  24 PDFs StrictPDF `Compliant` (`composer-pdf/tests/pages.rs`), preview =
  PDF on every page, typed overflow errors.
- **GUI framework**: egui/eframe proposed after a spike
  (`spikes/studio-egui/`, outside the workspace, deleted in M7): one edit
  ≈ 50 ms of layout and rendering, a tenth of M7's 0.5 s budget.

## M7 — Theme designer application (`composer-studio`)

**Goal:** users create and adjust themes visually.

Scope (first version):
- Open/duplicate/save themes; choose demo data or load an InvoiceTool JSON export.
- Live preview with zoom; element bounds overlay; click to select element.
- Edit: logo (PNG/SVG), fonts (regular/bold file pickers), colours, heading
  style, element position/size (numeric fields), spacing, labels.
- Undo/redo; atomic save; export/import theme as a folder or zip. Export
  leaves font files out by default and includes them only after the user
  confirms the right to distribute them (font licensing boundary, Q7).
- Export a sample PDF (embedding rights checked; non-embeddable fonts rejected).

Acceptance:
- Every edit is visible in the preview within 0.5 s.
- A theme created in the app loads unchanged on another OS (CI round trip of a
  saved theme folder).
- Invalid user inputs (non-embeddable font, unsupported SVG) show the
  composer's error text and leave the theme unchanged.
- Drag handles for positioning: optional in M7, required by the end of M7.1.

### M7 implementation notes

For review; the full record is `M7_THEME_DESIGNER.md`.

- **`apps/composer-studio`** (eframe `=0.38.1`, rfd, uuid, zip): a library
  part without GUI code (`Project`, `Edit` commands with undo/redo, atomic
  save, zip/folder import and export, templates, demo documents), tested
  headless on all platforms, and the egui window around it. The only crate
  with GUI dependencies (`tools/layer-check` rule `Kind::App`, `deny.toml`).
- **No second layout path**: the designer edits a `ThemeSpec` (the editable
  form of `theme.json`, now public) with its files in memory
  (`ThemeFiles`); `Theme::from_spec` resolves and checks it like a folder;
  the preview is `render_page_with` on the laid-out document, clicks go
  through `hit_test`. Edits that make the theme invalid are refused with
  the composer's error text and change nothing.
- **Canonical `theme.json`** (`ThemeSpec::to_json`), stable byte for byte.
- **Fonts**: chosen files are checked for embedding rights and copied into
  the theme; licensed fonts the theme must not contain come from font
  folders and are never exported; export leaves font files out unless the
  user confirms the right to distribute them.
- **L3 resolved**: pixel budget `MAX_PIXELS` (36 Mpx) in `composer-raster`.
- **Acceptance**: edit → visible 64–80 ms (release, sixty positions, 200 %
  on a 2× screen); saved theme folder byte-identical and laid out
  identically on all CI platforms; invalid font/SVG/frame refused with the
  composer's message. Drag handles: M7.1.

## M8 — InvoiceTool integration (behind a setting)

Work happens in the InvoiceTool repository, in its own task, after review.

Scope:
- `composer_adapter` in InvoiceTool: `Invoice` + snapshots + `calculate_totals`
  → `InvoiceDocument` v1; mapping as in `INTEGRATION.md` §5.
- New setting "Document theme" (folder); renderer selection: old template
  renderer (default) or InvoiceComposer.
- Final export: `compose_pdf` with XML attachment → existing StrictPDF check
  → existing atomic publication.
- Preview pane: `render_page` instead of PDFium when InvoiceComposer is selected.

Acceptance:
- Adapter golden tests: InvoiceTool fixtures → expected composer JSON.
- All existing InvoiceTool export tests pass with both renderers.
- Exported hybrid PDFs: StrictPDF `Compliant`, StrictInvoice `Valid` on the
  extracted XML, extracted XML byte-identical to the exported XML file.
- No regression in issuance workflow guarantees (numbering, atomic publish,
  draft fallback on failure).

### M8 implementation notes

Implemented in InvoiceTool (branch `claude/project-thread-1hamu0`, PR #9; its
`docs/invoicecomposer_renderer.md`). InvoiceComposer itself is unchanged; the
facade API of M7 was sufficient.

- Dependency: `invoicecomposer` as a git dependency at a fixed revision
  (`df14aa5`). InvoiceTool → `invoicecomposer` only.
- Setting "Rechnungsdarstellung": template renderer (default) or
  InvoiceComposer; `document_theme` is a theme folder, or none for the theme
  InvoiceTool bundles (`resources/themes/layart`, a copy of `themes/layart`
  whose Rotis files are found through `ThemeOptions::font_dirs` in
  InvoiceTool's own font folder).
- Adapter `composer_adapter::to_document` maps as in `INTEGRATION.md` §5.
  VAT rows come from a new `calculation::vat_breakdown`, grouped by
  (tax category, rate) like the CII export (a test compares both). Amounts are
  padded to two decimals before they cross the boundary. Golden JSON fixtures in
  InvoiceTool's `tests/fixtures/composer_adapter/`, readable by
  `parse_document` (usable as demo data in the designer).
- Final export: `compose_pdf` with `AssociatedFile::factur_x` and the Factur-X
  XMP; InvoiceTool then runs its unchanged checks on the bytes
  (`verify_facturx`, extracted XML == XML, StrictPDF) and publishes atomically.
- Preview: `layout` + `render_page` for every page, stacked; PDFium is not
  loaded when InvoiceComposer is selected.
- Tests: every InvoiceTool export test runs with both renderers; StrictPDF
  `Compliant` and StrictInvoice `Valid` with the official ZUGFeRD 2.5.2 package;
  end-to-end issuance test (failed render keeps number and draft, retry works).

### M8 follow-ups (Jonny's comparison with the old PDFs, 2026-12-19)

- Return line: LayArt prints the contact person again, like the template
  renderer ("LayArt · Jürgen Müller · Amselstraße 31 · 86956 Schongau"). New
  text option `fallback_parts`: laid out instead of `parts` when those do not
  fit even at `min_size` (warning `LayoutWarning::Fallback`); LayArt's
  fallback leaves out the contact person, who is also in the footer.
- Invoice number: printed in groups by a theme format option,
  `formats.<lang>.document_number = { "groups": [2, 2], "separator": " " }`
  (`26121042` → `26 12 1042`). Only a number of ASCII digits longer than the
  leading groups is grouped; anything else (e.g. `DRAFT`) is printed as
  supplied. Print only: the data model and the e-invoice XML keep the number,
  so InvoiceTool's data model does not change. LayArt uses `[2, 2]`.
- InvoiceTool side (its own PR): invoice-level service date = earliest to
  latest position date; country code → name table for the recipient address.
- LayArt stays bundled in InvoiceTool for now; the final InvoiceTool is meant
  to ship Classic, Modern and perhaps a very basic default theme (M9).

## M9 — Migration in InvoiceTool

Scope: make InvoiceComposer the default, convert the user's current look into
a theme, then remove `pdf_renderer.rs` overlay code, `layout.xml`, template
preparation and caching, background-template management, the lopdf Factur-X
embedding, `pdf_preview.rs` and the bundled PDFium.

Acceptance: InvoiceTool builds without lopdf (if nothing else needs it) and
pdfium-render; macOS bundle no longer contains `libpdfium.dylib`; all tests pass.

### M9 implementation notes

- Done in InvoiceTool PR #11 (v0.10.0): the composer is the only renderer;
  pdfium-render, skrifa and lopdf are gone; the Factur-X attachment is read
  back through StrictPDF v1.1 (`Validator::with_associated_files`).
- Only the generic themes ship (2026-12-19, Jonny): `themes/classic` and
  `themes/modern`. The LayArt theme left this repository; it is a private
  theme folder that carries its own Rotis files and is installed in
  InvoiceTool like any other theme. Its tests were moved to Classic
  (`crates/composer-core/tests/invoice.rs`; text fallback and
  `document_number` groups use Classic with edits to its `theme.json`);
  LayArt-only checks against InvoiceTool's old `layout.xml` went with it,
  and so did the local Rotis tests. Earlier milestone notes that mention
  LayArt are history.
- composer-pdf's StrictPDF dev-dependency is v1.1.0; its tests read the
  Factur-X attachment back through the associated-files report.

---

## Data and design split again (2026-12-22)

Decided in `M0_REVIEW_DECISIONS.md` §5, contract in `INTEGRATION.md`. The
milestone notes above describe the state of their time: the model
`InvoiceDocument`, the `Decimal` type, and `labels` and `formats` in themes no
longer exist.

- `PrintDocument` version 1 replaces `InvoiceDocument`; the demo invoices were
  converted.
- Themes: no `labels`, no `formats`; images of the document (`source`); page
  subtotals; `document_number` at the top level.
- One-page invoices with Classic and Modern look exactly as before. Longer
  ones have page subtotals and therefore break differently.

---

## Tracked limitations

Accepted simplifications that stay visible until they are resolved. L1 and L2
were raised in the M3 review, L3 in the M4 review (2026-12-18); none blocks
its milestone.

| # | Limitation | Why it matters | Revisit |
|---|---|---|---|
| L1 | **ToUnicode holds one text per glyph.** When two different texts are set with the same glyph (e.g. U+0020 space and U+00A0 no-break space sharing one glyph), the first text seen is extracted for both. The M3 fixtures prove correct extraction for their input only, not for every text sequence. | Invoices use no-break spaces (amounts, units, "Nr. 42"); copied or searched text could differ from the data. | **Fixed in M5**: other uses of a shared glyph are wrapped in `/ActualText` spans; fixture `nbsp` and the LayArt PDFs prove extraction (`M5_LAYOUT_ENGINE.md` §6). |
| L2 | **PNG colour profiles are ignored.** `iCCP`, `gAMA`, `cHRM` are dropped and samples are taken as sRGB; the sRGB output intent does not convert pixels. | A logo authored in another colour space (e.g. Display P3, Adobe RGB, a gamma-tagged PNG) prints with shifted colours. | **Visible since M5**: loading a theme reports `ThemeWarning::ColorProfileIgnored` for such a PNG. Still open: convert supported profiles to sRGB at load or embed the profile as an `ICCBased` image colour space. |
| L3 | **Preview size is limited per side only.** `MAX_SIDE_PX` (16 384 px) caps width and height, but both near the cap still allocate about 1 GiB of RGBA. | An accidental zoom or render request in the designer could exhaust memory. | **Fixed in M7**: `MAX_PIXELS` (36 million pixels, A4 at 600 dpi) is checked before anything is allocated (`RasterError::OverBudget`); callers may lower it (`RenderOptions::max_pixels`); the designer clamps its zoom with `max_px_per_mm` (`M7_THEME_DESIGNER.md` §6). |

## Candidate later milestones (not planned)

- Payment QR code (EPC/GiroCode) element.
- Additional document kinds: payment reminder, quote, delivery note.
- JPEG assets; SVG gradients and clip paths.
- Drag-and-drop layout editing refinements, snapping guides.
- Tagged PDF / PDF/A-3a or PDF/UA (accessibility).
- XRechnung-in-PDF or other Factur-X profiles (InvoiceTool passes other values).

## Realistic initial scope

The first usable result is **M1–M6**: a library that turns InvoiceTool-shaped
data plus a theme folder into a validated, multi-page PDF/A-3b invoice with
embedded XML, and a pixel preview of the same layout — without GUI. M7 (designer)
and M8 (InvoiceTool behind a setting) can then proceed in parallel.

Deliberately not in the initial scope: drag-and-drop editing, gradients,
JPEG, RTL/complex scripts, QR codes, multiple
paper sizes, CMYK, tagged PDF.

## Review status

The M0 review accepted the architecture with corrections; see
`M0_REVIEW_DECISIONS.md` for what was decided and which questions remain open.
None of the remaining questions blocks M1.

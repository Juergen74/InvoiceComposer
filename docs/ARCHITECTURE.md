# InvoiceComposer — Architecture

Status: **M0 accepted with corrections** (2026-12-18, see `M0_REVIEW_DECISIONS.md`).
Library choices referenced here are justified in `TECHNOLOGY_ASSESSMENT.md`;
the InvoiceTool side is in `INTEGRATION.md`.

## 1. Overview

```
 InvoiceTool ──► InvoiceDocument (integration model v1, plain data, no logic)
                        │
 Theme folder ──► Theme (theme.json + fonts/ + assets/, validated, resolved)
                        │
                        ▼
                ┌───────────────┐
                │ Layout engine │  text shaping, wrapping, tables, pagination,
                │               │  value formatting, overflow detection
                └───────┬───────┘
                        ▼
                ┌───────────────┐
                │ Display list  │  pages of positioned primitives in mm:
                │ (Document IR) │  glyph runs, rects, lines, paths, images
                └───┬───────┬───┘
                    │       │   (the single source of truth for both outputs)
          ┌─────────▼─┐   ┌─▼──────────────┐
          │ PDF writer│   │ Raster preview │
          │ PDF/A-3b, │   │ RGBA pixels,   │
          │ fonts, XML│   │ hit-testing    │
          └─────┬─────┘   └──────┬─────────┘
                ▼                ▼
            PDF bytes      image for any GUI
```

The central decision is the **display list**: the layout engine runs once and
produces a fully resolved, back-end-neutral description of every page. Both
the PDF writer and the preview rasterizer are "dumb" consumers of it. Neither
measures text, wraps lines, or decides positions. This is what guarantees that
the preview shows the actual layout and that the previewer can never become a
second layout engine.

## 2. Components

### 2.1 Document model (`model`)

Plain data describing *what* is to be shown. No layout, no GUI, no PDF.

- `InvoiceDocument` (integration model v1, see `INTEGRATION.md` §4): issuer,
  recipient, invoice metadata, positions, totals, payment, footer data, custom
  fields, optional attachment.
- `DocumentKind` so other simple business documents can be added later as
  additional variants (`Invoice`, `CreditNote`, `PaymentReminder`, …) that share
  the same parties/positions/totals blocks. No generic "any document" model.
- Value types: `Decimal` (exact, string-backed, **no arithmetic**), `Date`
  (ISO calendar date), `CurrencyCode`, `LanguageTag`, `Rate`.
- Rich text is limited to what InvoiceTool has: a sequence of runs with a
  `bold` flag, plus explicit line breaks.

### 2.2 Theme system (`theme`)

Defines *how* a document looks. Fully described in §5.

- Parsed from a theme folder (`theme.json`, `fonts/`, `assets/`).
- Resolved into a `ResolvedTheme`: fonts loaded and checked (embedding
  permission, required glyphs), images and SVGs decoded/normalised,
  measurements validated against the page.
- Contains no business data; contains labels (e.g. "Zwischensumme") per language.

### 2.3 Layout engine (`layout`)

Pure function: `layout(&InvoiceDocument, &ResolvedTheme, &LayoutOptions) -> Result<LaidOutDocument, LayoutError>`.

Responsibilities:

- Resolve every theme element against the document's data (field bindings).
- Format values for presentation (dates, amounts, quantities, VAT rates) with
  the locale chosen by the document language and the theme.
- Shape text (font, size, kerning), wrap it at the element width, align it.
- Lay out the positions table and paginate it across pages.
- Place fixed regions (header, address window, totals, footer) per page type.
- Detect overflow and report it with the element name and measurements.
- Emit the display list, with a **source tag** per item (theme element id and
  data path) for inspection in the designer.

### 2.4 Display list (`display`)

The shared rendering representation. Deliberately tiny (§6). Serialisable
(debug dumps, golden tests) and independent of both back ends.

### 2.5 PDF exporter (`composer-pdf` crate)

Consumes the display list, writes PDF bytes. Owns: PDF object structure, font
subsetting and embedding, image XObjects, vector paths, colour spaces, XMP
metadata, output intent, associated file (XML), deterministic IDs. §8.

### 2.6 Preview renderer (`composer-raster` crate)

Consumes the same display list, draws an RGBA pixel buffer at a chosen scale,
and answers hit-test queries. Does not depend on the PDF crate and does not read
PDF. §7.

### 2.7 Previewer and theme designer (application)

The GUI application (framework chosen separately, see
`TECHNOLOGY_ASSESSMENT.md` §3) that hosts the preview component, theme
editing and demonstration data. Only this crate knows the GUI framework.

## 3. Crate structure

One Cargo workspace, **four library crates and one application**. Splits exist
only where a dependency boundary must be enforced.

```
InvoiceComposer/
├── Cargo.toml                    # workspace
├── crates/
│   ├── composer-core/            # model, theme, layout, text, display list
│   ├── composer-pdf/             # display list -> PDF/A-3b bytes
│   ├── composer-raster/          # display list -> RGBA pixels, hit testing
│   └── invoicecomposer/          # public facade: the only stable API
├── apps/
│   └── composer-studio/          # theme designer + previewer (GUI)
├── themes/                       # bundled example themes (Classic, …)
├── demo/                         # demonstration invoice data (JSON)
├── tools/
│   └── layer-check/              # asserts allowed crate edges (as in StrictPDF)
└── docs/
```

| Crate | Contains | May depend on | Must not depend on |
|---|---|---|---|
| `composer-core` | `model`, `theme`, `text` (font loading, shaping, metrics), `layout`, `display`, `format` | serde, serde_json, skrifa, harfrust, usvg (no text feature), png, zune-jpeg | GUI, PDF writer, rasterizer |
| `composer-pdf` | PDF writer, font subsetting/embedding, XMP, output intent, attachments | `composer-core`, pdf-writer (kept after the M3 spike, `M3_PDF_BACKEND_DECISION.md`), subsetter, miniz_oxide | rasterizer, GUI |
| `composer-raster` | Rasterizer, hit testing | `composer-core`, tiny-skia | PDF writer, GUI |
| `invoicecomposer` | Facade: `compose_pdf`, `render_preview`, `inspect`, re-exported model + theme API, optional `validate` feature (StrictPDF) | the three above; strictpdf (optional) | GUI |
| `composer-studio` | GUI app | `invoicecomposer`, GUI framework | — |

Why not fewer crates: putting PDF and raster in `composer-core` would make the
preview depend on the PDF writer and vice versa, which the brief forbids; a
separate crate makes the boundary a compile error instead of a convention.
Why not more: model, theme and layout change together and share types; splitting
them would only add version friction. Inside `composer-core` they are modules
with one-way imports (`model` ← `theme` ← `layout` → `display`), checked by
review and by `layer-check` on `use` paths if needed.

InvoiceTool depends only on `invoicecomposer` (git tag), mirroring how it uses
StrictPDF and StrictInvoice. Inner crates carry no stability promise.

Conventions copied from StrictPDF/StrictInvoice: edition 2024, MSRV pinned
(1.95), `unsafe_code = "forbid"`, clippy `unwrap_used`/`expect_used`/`panic`
denied, `missing_debug_implementations` warned, `cargo deny` with a licence
allow-list, CI on Linux + Windows + macOS.

## 4. Data flow from InvoiceTool to the final PDF

```
InvoiceTool                                   InvoiceComposer
───────────                                   ───────────────
1 user edits draft
2 calculation.rs computes totals
3 issue: number + snapshots stored
4 cii_export → XML bytes
5 StrictInvoice validates XML (stop on fail)
6 adapter: Invoice + snapshots + totals
  ─► InvoiceDocument v1 (+ XML attachment)  ─► 7  validate document (structure only)
                                               8  load + resolve theme
                                               9  layout → display list (or LayoutError)
                                              10  PDF writer → PDF/A-3b bytes with
                                                  factur-x.xml as associated file
  ◄──────────────────────── PDF bytes ────────
11 StrictPDF validates the exact bytes (stop on fail)
12 (optional) structural Factur-X self-check
13 atomic publish of PDF + XML, mark issued
```

Compared with today's InvoiceTool pipeline (`docs/INTEGRATION_ASSESSMENT.md` §4),
steps 6–10 replace "render PDF/A-3b onto prepared template, then embed XML with
lopdf". The whole result is produced **in memory** (`Vec<u8>`); there is no
intermediate file, no prepared template cache and no second PDF library
rewriting the file. "The bytes validated are the bytes published" stays true.

Preview (draft editing, theme designer) uses steps 6–9 and then the raster back
end instead of 10–11. No XML is needed for previews; no PDF is produced unless
the user asks for one.

Public facade (sketch, not final):

```rust
pub fn compose_pdf(doc: &InvoiceDocument, theme: &Theme, opts: &PdfOptions) -> Result<Vec<u8>, ComposeError>;
pub fn layout(doc: &InvoiceDocument, theme: &Theme) -> Result<LaidOutDocument, ComposeError>;
pub fn render_page(laid_out: &LaidOutDocument, page: usize, px_per_mm: f32) -> RgbaImage;
pub fn hit_test(laid_out: &LaidOutDocument, page: usize, x_mm: f32, y_mm: f32) -> Vec<SourceTag>;
pub fn write_pdf(laid_out: &LaidOutDocument, opts: &PdfOptions) -> Result<Vec<u8>, PdfError>;
```

`ComposeError` is typed (theme error, layout overflow with element + sizes,
unsupported asset, missing glyph, PDF error) so InvoiceTool can show precise
messages, as it does today for `PdfValidationError`/`XmlValidationError`.

## 5. Theme system

### 5.1 Theme folder

```
Themes/
  Classic/
    theme.json        # everything visual; references files below by relative path
    fonts/            # TTF/OTF files (regular + bold at minimum)
    assets/           # logo.svg, logo.png, other graphics
    preview.png       # optional thumbnail, generated by the designer
```

- Self-contained and relocatable: all paths are relative to the theme folder,
  `..` and absolute paths are rejected, no references to system fonts or to the
  application installation. A theme folder can be zipped and exchanged as is.
- `theme.json` carries `"format": "invoicecomposer-theme"`, `"format_version": 1`
  and a theme `id` (UUID) + `name`. Unknown major versions are rejected;
  unknown fields are rejected (strict, as in the sibling projects) so typos do
  not silently do nothing.
- Bundled themes ship inside the application but are only *templates*: the
  designer copies a theme into the user's theme directory before changing it.
- **Font licensing boundary (decided, Q7).** A theme **describes** the fonts it
  needs (family, style, file name, optional SHA-256) and **may contain** font
  files only if the user is entitled to distribute them. Sharing a theme never
  implies permission to redistribute a commercial font (InvoiceTool's Rotis is
  one): the designer exports a theme **without font files by default** and
  includes them only after the user explicitly confirms the right to
  distribute them. A theme whose fonts are missing loads, names the missing
  fonts, and lets the user supply their own licensed files. Independently of
  where a font came from, the **PDF export verifies embedding rights** (OS/2
  `fsType`): a font that cannot legally be embedded (restricted licence
  embedding, or bitmap-only embedding) is rejected with an error, because
  PDF/A requires every font to be embedded.

### 5.2 What a theme defines

| Section | Content |
|---|---|
| `page` | size (A4 in v1, field kept for later), margins, background colour, optional background graphic (vector/PNG from `assets/`, drawn as normal content — not a PDF template) |
| `fonts` | named font roles, e.g. `body` = {regular: `fonts/X-Regular.otf`, bold: `fonts/X-Bold.otf`}; optional `heading`, `small` roles |
| `colors` | named palette (`primary`, `text`, `muted`, `rule`, `table_header_bg`, …) as sRGB hex |
| `text_styles` | named styles: font role, size (pt), weight, colour, line height, letter spacing (later) |
| `labels` | text per language: table headers, "Zwischensumme", "zzgl. {rate} % USt.", "Rechnungsbetrag", "IBAN", "Seite {page} von {pages}", … |
| `formats` | per language: date pattern, decimal/thousands separators, currency display (`symbol_after`, `code`), quantity format, VAT-rate format |
| `pages` | page templates: `first`, `following` (and `last` if needed) — which regions appear on which page |
| `elements` | the positioned elements (below) |
| `positions_table` | table geometry, columns, row styles, header, rules, page-break rules |
| `totals` | totals block style: rows to show, separator, background, emphasis |

### 5.3 Elements and bindings

An element is a rectangle in millimetres (top-left origin) on a page template,
with a kind and a style. Kinds are **fixed and invoice-oriented**, not a
general scripting system:

| Kind | Purpose |
|---|---|
| `text` | Static or templated text: `"{issuer.name} · {issuer.address.street_line} · {issuer.address.locality_line}"` |
| `address` | Address block bound to `recipient` or `issuer`, handles empty lines, country line rules |
| `fields` | Label/value list (e.g. invoice number, date, service date, due date, customer number) with a shared tab stop |
| `heading` | Document title from the data (`document.title`) with its own style |
| `rich_text` | Bound to a rich-text field (intro text, closing text, additional text) |
| `image` | PNG or SVG asset (logo), with fit mode (`contain`, `width`, `height`) |
| `rect`, `line` | Decorative shapes with fill/stroke colour and width |
| `columns` | Footer-style N equal or fixed-width columns, each a list of templated lines |
| `page_number` | "Seite {page} von {pages}" |
| `positions_table` | The one flowing element (exactly one per document) |
| `totals` | The totals block, anchored after the table or at a fixed position |

Templates reference a **fixed, documented field catalogue** of the integration
model (`issuer.*`, `recipient.*`, `invoice.*`, `payment.*`, `custom.<key>`,
`page.*`). The template language only substitutes values and supports one rule:
a line (or element) whose referenced fields are all empty is omitted
(`hide_if_empty`). There are no expressions, conditionals beyond that, loops or
arithmetic. Unknown field names are a theme validation error.

Visibility flags that are business decisions (e.g. InvoiceTool's
`print_vat_id_on_pdf`) are applied by InvoiceTool: it simply does not send the
value. The theme decides *where* a value goes, InvoiceTool decides *whether* it
is printed.

### 5.4 Example (abbreviated)

```json
{
  "format": "invoicecomposer-theme",
  "format_version": 1,
  "id": "6f0c…",
  "name": "Classic",
  "page": { "size": "A4", "margins_mm": { "top": 20, "right": 20, "bottom": 20, "left": 20 } },
  "fonts": { "body": { "regular": "fonts/Body-Regular.otf", "bold": "fonts/Body-Bold.otf" } },
  "colors": { "text": "#1A1A1A", "primary": "#004B87", "rule": "#B0B0B0", "totals_bg": "#E0E0E0" },
  "text_styles": {
    "body":    { "font": "body", "size_pt": 10, "line_height": 1.2, "color": "text" },
    "heading": { "font": "body", "size_pt": 16, "weight": "bold", "color": "primary" }
  },
  "pages": { "first": ["logo", "return_line", "recipient", "heading", "meta", "table", "totals", "closing", "footer"],
             "following": ["logo", "page_no", "table", "totals", "footer"] },
  "elements": {
    "logo":    { "kind": "image", "asset": "assets/logo.svg", "x": 140, "y": 15, "w": 50, "h": 20, "fit": "contain" },
    "return_line": { "kind": "text", "x": 23, "y": 46.5, "w": 79, "h": 4, "style": "small",
                     "text": "{issuer.name} · {issuer.address.street_line} · {issuer.address.locality_line}" },
    "recipient": { "kind": "address", "source": "recipient", "x": 26, "y": 57.6, "w": 90, "h": 32, "style": "body" },
    "heading": { "kind": "heading", "x": 20, "y": 104, "w": 100, "h": 8, "style": "heading" }
  },
  "labels": { "de": { "subtotal": "Zwischensumme", "gross_total": "Rechnungsbetrag", "vat_row": "+ {rate} % MwSt." },
              "en": { "subtotal": "Subtotal", "gross_total": "Total", "vat_row": "+ {rate} % VAT" } },
  "formats": { "de": { "date": "DD.MM.YYYY", "decimal": ",", "group": ".", "currency": "{amount} {symbol}" } }
}
```

The real schema is fixed in M2 and documented with a JSON Schema file for the
designer and for hand editing.

### 5.5 Why JSON

The brief suggests `theme.json`; JSON is also what the designer writes most
naturally and is easy to diff. InvoiceTool uses XML for its data; that is not a
reason to use XML here because themes are a new, independent format. (TOML was
considered: nicer by hand, worse for deeply nested element lists.) One
dependency: `serde_json`.

## 6. Layout and rendering model

### 6.1 Coordinates and units

- Layout space: **millimetres**, origin **top-left**, y downwards, `f32`
  internally after validation (theme values are parsed as decimals and checked
  for range). A4 = 210 × 297 mm.
- Font sizes in points (typographic convention), converted once.
- Conversion to PDF space (points, bottom-left origin) happens in exactly one
  function in `composer-pdf`; conversion to pixels in exactly one function in
  `composer-raster`.
- Determinism: all positions are quantised to a fixed grid (e.g. 1/1000 mm)
  when emitted into the display list, so float noise cannot produce
  platform-dependent output (guarantee G2, §6.6). This is geometry only; no
  monetary value is ever rounded by InvoiceComposer.

### 6.2 Display list

```rust
pub struct LaidOutDocument {
    pub pages: Vec<Page>,
    pub fonts: FontSet,          // the faces used, with glyph usage, shared by both back ends
    pub images: ImageSet,        // decoded rasters and normalised vector graphics
    pub metadata: DocumentMetadata, // title, author, language, dates for PDF metadata
}
pub struct Page { pub size_mm: Size, pub items: Vec<Item> }
pub struct Item { pub source: SourceTag, pub prim: Primitive }

pub enum Primitive {
    GlyphRun { font: FontId, size_pt: f32, color: Rgb, origin_mm: Point,
               glyphs: Vec<PositionedGlyph> /* glyph id, x advance, cluster text */ },
    Rect     { rect_mm: Rect, fill: Option<Rgb>, stroke: Option<Stroke> },
    Line     { from_mm: Point, to_mm: Point, stroke: Stroke },
    Path     { path: PathId, transform: Affine, fill: Option<Fill>, stroke: Option<Stroke> },
    Image    { image: ImageId, rect_mm: Rect },
    Clip/PushGroup/Pop        // only if needed for SVG clip paths; not in M1
}
```

- Text arrives at the back ends **already shaped**: glyph ids and advances.
  Back ends never shape or wrap. The PDF writer emits glyph ids (CID fonts) with
  a ToUnicode map built from the cluster text; the rasterizer draws glyph
  outlines from the same font data. Same glyphs, same positions.
- SVG logos are converted at theme-resolve time into `Path` primitives (a
  normalised vector graphic: filled/stroked Bézier paths with solid sRGB
  colours, optionally linear/radial gradients later). Both back ends draw paths,
  neither knows SVG.
- Colours: sRGB 8-bit per channel in v1. No CMYK, no spot colours.
- `SourceTag` = theme element id + optional data path (`positions[3].description`)
  + the element's laid-out rectangle. The PDF writer ignores it; the rasterizer
  uses it for hit testing and overlays.

### 6.3 Text

- Shaping with a HarfBuzz-compatible shaper (harfrust): kerning and standard
  ligatures for Latin text, correct glyph selection for all Unicode characters
  the font supports. **Documented v1 limitation (decided, Q9):** text is shaped
  but there is no bidirectional layout. Text containing right-to-left
  characters is rejected with a clear error instead of being rendered wrongly;
  scripts needing complex shaping beyond what the font's OpenType tables give
  for a single direction are not claimed as supported. German and the expected
  European invoice use cases come first.
- Line breaking: at spaces and explicit newlines, long words broken only when
  they do not fit a line on their own (current InvoiceTool behaviour, reported
  as a warning). UAX #14 line breaking can be added later if needed.
- Missing glyphs are an **error** naming the character and font (InvoiceTool
  already does this); no silent `.notdef` boxes, no font fallback in v1 — the
  theme's fonts must cover the document's text. (PDF/A also forbids
  referencing `.notdef`.)
- Bold is a separate font file (normal/bold pairing). No synthetic bold.
- Alignment: left, centre, right; decimal-tab alignment for amount columns is
  achieved by right alignment, as today.

### 6.4 Pagination

InvoiceTool currently renders one page only and reports overflow. InvoiceComposer
supports multi-page invoices from the start, but in a deliberately narrow way:

- Only the positions table flows. Every other element belongs to a page
  template (`first`, `following`, optionally `last`).
- A position (main line + description + details) is kept together; it moves to
  the next page if it does not fit. A single position taller than a page body
  is an error.
- The table header repeats on following pages (theme option).
- The totals block is placed after the last position, moving to a new page if
  it does not fit; closing text follows totals.
- Page numbers "Seite x von n" are resolved after pagination (two-pass layout).
- **No carried-forward subtotals** ("Übertrag"): they would require summing
  amounts inside InvoiceComposer. Not in v1 (decided, Q4); if introduced
  later, InvoiceTool supplies the values.

### 6.5 Formatting

Formatting is presentation and belongs here; calculation does not.

- Amounts are printed with exactly the scale InvoiceTool sends (InvoiceTool sends
  rounded currency amounts). The formatter inserts separators and currency
  symbol; it never rounds. A value with more decimals than the format allows is
  an error, not a rounding.
- Quantities and unit prices print their significant digits (as today:
  `display_quantity` normalises trailing zeros).
- Dates: pattern from the theme's `formats.<lang>`.
- Unit display (InvoiceTool's `display_unit`: "Stunden" → "Std.") is a
  presentation mapping and moves to the theme's `formats.<lang>.units` table.

### 6.6 Determinism guarantees

Three separate guarantees, each with its own test. They are deliberately
different in strength.

| # | Output | Guarantee | Verified by |
|---|---|---|---|
| G1 | **PDF output** | **Byte-identical** for identical inputs (document, theme folder bytes, `PdfOptions` including the caller-supplied dates) on every supported platform (macOS, Linux, Windows) | Golden PDF files compared byte for byte; CI on all three OSes writes the same fixtures and compares hashes |
| G2 | **Layout / display list** | **Identical** for identical inputs (document, theme, layout options): same pages, same primitives, same quantised coordinates, same glyph ids. Holds on every supported platform, because G1 depends on it | Golden JSON dumps of the display list compared exactly, on all three OSes |
| G3 | **Raster preview** | **Visually equivalent within a defined pixel tolerance** of the golden images: per-channel difference ≤ 2/255 on ≥ 99.99 % of pixels, no pixel off by more than 32/255 (calibrated in M4, `M4_RASTER_PREVIEW.md` §3; `composer_raster::tolerance::G3`; CI observed pixel-identical output on all three OSes in M4). Not promised to be pixel-identical across platforms: the rasteriser may use different SIMD code paths per CPU | Golden PNGs compared with the tolerance; PDF-vs-preview comparison (§7.4) with its own, looser tolerance (4 × 4 pixel blocks within 16/255 on ≥ 99.9 %, max 64/255) |

Pixel-identical previews across platforms would only be promised later if the
implementation proves it in CI; nothing in the architecture depends on it.

## 7. Previewer architecture

### 7.1 Separation

```
 composer-core  ──► display list ──► composer-raster ──► RGBA buffer ──► GUI widget
                                     (pure Rust, CPU)                   (framework-specific,
                                                                         10–50 lines)
```

- **Preview component** = `composer-raster`: platform-independent, no window, no
  GUI. Input: display list, page index, scale (pixels per mm), options (show
  element bounds, show margins, highlight source tag). Output: an RGBA8 image.
  Plus `hit_test(page, x_mm, y_mm) -> Vec<SourceTag>`.
- **Application UI** = whatever GUI framework is chosen; it uploads the RGBA
  image as a texture and handles zoom, scrolling and clicks, translating click
  positions back to millimetres for `hit_test`.

### 7.2 Why CPU rasterisation

An A4 page at 150 dpi is 1240 × 1754 pixels (≈ 8.7 MB RGBA); a tiny-skia
rasterisation of an invoice page (a few hundred glyphs, some rects, one logo)
takes a few milliseconds. That is fast enough to re-render on every keystroke
with the 350 ms debounce InvoiceTool already uses, and on zoom. A GPU renderer
(vello/wgpu) would add a large dependency tree, driver variability and
non-reproducible output for no visible gain on single pages. CPU rendering is
reproducible and therefore testable with golden images on all platforms,
within the tolerance of guarantee G3 (§6.6).

Glyphs are drawn from the outlines in the font files (skrifa outline pen →
tiny-skia path), so the preview uses the same fonts and glyph positions as the
PDF. Hinting is off (matches PDF viewers' scaled rendering better and keeps
output stable across platforms).

### 7.3 Inspection features (designer)

- Overlay of element rectangles, margins, the address window, baselines.
- Click on content → element + data path (from `SourceTag`) → select it in the
  theme editor.
- Overflow markers: the layout engine returns warnings/errors with element
  rectangles; the preview draws them in red.
- Zoom levels by re-rasterising at a new scale (no bitmap scaling blur).

### 7.4 Fidelity check against the PDF

The preview is a re-implementation of drawing, not of layout, so differences
can only come from rasterisation details (anti-aliasing, curve flattening).
They are controlled by a test: render each fixture with `composer-raster` and
rasterise the generated PDF with a pure-Rust PDF rasteriser used **only as a
dev-dependency** (hayro), then compare with a per-pixel tolerance. If hayro is
not suitable, the comparison can use PDFium in CI only. This never ships.

### 7.5 Consequence for InvoiceTool

InvoiceTool's preview no longer needs PDFium: it can show `render_page` output
directly in its existing egui preview pane. The bundled `libpdfium` (and its
notarisation/bundling issues documented in `docs/pdfium_bundling.md`) can be
dropped once the migration is complete.

## 8. PDF exporter architecture

The PDF library is not fixed in M0: `pdf-writer` is the initial candidate and
`krilla` the alternative (`TECHNOLOGY_ASSESSMENT.md` §5.2). The structure and
requirements below apply to either; only `composer-pdf` depends on the choice.

### 8.1 Structure written

```
%PDF-1.7 + binary comment
Catalog
 ├─ Pages → Page* (MediaBox A4, Resources: fonts, XObjects; Contents stream)
 ├─ Metadata → XMP stream (uncompressed): dc:, xmp:, pdf:, pdfaid:part=3 conformance=B,
 │             + PDF/A extension schema description + fx: properties (Factur-X)
 ├─ OutputIntents → [ /GTS_PDFA1, DestOutputProfile = sRGB ICC, OutputConditionIdentifier ]
 ├─ AF → [ Filespec ]                      (only with attachment)
 ├─ Names → EmbeddedFiles → (factur-x.xml → Filespec)
 ├─ Lang (document language)
 └─ ViewerPreferences/DisplayDocTitle (optional)
Info dictionary (consistent with XMP) — or none
Trailer /ID [ deterministic, deterministic ]
```

### 8.2 Fonts

- Each used face is subsetted to the used glyphs (subsetter crate) and
  embedded as a CID-keyed font: `CIDFontType2` + `FontFile2` for TrueType
  outlines, `CIDFontType0` + `FontFile3/CIDFontType0C` for CFF outlines
  (InvoiceTool's Rotis faces are CFF). Encoding `Identity-H`.
- `W` widths array from the same advances the layout used (PDF/A requires
  consistency between the font program and the `W` array; StrictPDF checks it).
- `ToUnicode` CMap from the shaping clusters, so text is searchable/extractable.
- Embedding permission check (`fsType`) at export time: fonts that cannot
  legally be embedded are rejected, as InvoiceTool does today (§5.1 font
  licensing boundary).
- No `CIDSet` (optional in PDF/A-3; incorrect ones are a common failure).

### 8.3 Images and vector graphics

- PNG: decoded, re-encoded as Flate image XObject (8-bit RGB or Gray), alpha as
  an `SMask`. Transparent PNG logos are allowed (decided, Q6); transparency is
  permitted in PDF/A-3 (unlike PDF/A-1) and every such output must pass
  StrictPDF.
- JPEG (optional, later): passed through as `DCTDecode` after header checks.
- SVG: never embedded as SVG. It arrives as normalised `Path` primitives and is
  written as PDF path operators (`m l c h re f S`) with DeviceRGB colours.
- Colours: DeviceRGB under the sRGB output intent (same approach as InvoiceTool's
  `pdfa.rs`, which uses the sRGB v2 "magic" ICC profile, CC0).

### 8.4 PDF/A-3b requirements and how they are met

| Requirement (ISO 19005-3, level B) | How |
|---|---|
| File header, binary comment, no encryption, no LZW, no external content | Writer only emits what it needs; feature set is closed |
| All fonts embedded, widths consistent, no `.notdef` use | §8.2; layout rejects missing glyphs |
| Device colours need a PDF/A output intent | sRGB ICC output intent `GTS_PDFA1` |
| XMP metadata with `pdfaid:part=3`, `pdfaid:conformance=B` | XMP writer |
| Info dictionary consistent with XMP (if present) | Both written from one `DocumentMetadata`; or Info omitted |
| Trailer `/ID` present | Deterministic ID = hash of content |
| Embedded files: `/AFRelationship`, `/Subtype` (MIME), `/Params/ModDate`, listed in `/AF` | Associated-file writer |
| Custom XMP properties need an extension schema in XMP | Factur-X extension schema written by the writer |
| Transparency group / blending colour space | Page group with sRGB when SMasks are used |
| No forbidden actions, JavaScript, annotations of forbidden types | Never written |

**Embedding the XML does not by itself make the document PDF/A-3b**; every item
above is necessary, and conformance is not *claimed* by the writer — it is
*verified* by StrictPDF on the produced bytes in InvoiceComposer's tests for
every fixture, and by InvoiceTool on every final export, as today.

### 8.5 Associated XML attachment

The writer has a generic, typed attachment API — not free-form XMP injection:

```rust
pub struct AssociatedFile {
    pub file_name: String,            // "factur-x.xml"
    pub mime_type: MimeType,          // text/xml
    pub relationship: AfRelationship, // Alternative | Source | Data | Supplement | Unspecified
    pub description: Option<String>,
    pub bytes: Vec<u8>,               // opaque, never parsed beyond a size check
    pub modified: DateTime,           // supplied by caller (determinism)
}
pub enum XmpExtension {
    FacturX { document_type: FxDocumentType, version: String, conformance_level: String },
}
```

InvoiceTool supplies the values it uses today (`factur-x.xml`, `text/xml`,
`Alternative`, `INVOICE`, `1.0`, `EN 16931`; see its `docs/facturx_hybrid.md`).
InvoiceComposer does not decide the e-invoice profile and does not validate
the XML; supporting XRechnung-in-PDF or other profiles later is a matter of
passing other values.

### 8.6 Determinism

Guarantee G1 (§6.6) — same input ⇒ same bytes on every supported platform: object numbers assigned in a fixed traversal order,
`BTreeMap`/`Vec` only (no `HashMap` iteration into output), fixed compression
level, creation/modification dates passed in by the caller (no clock reads in
the library), document ID derived from a hash of the content and metadata,
font subset tags derived from the glyph set. Golden-file tests compare bytes.

## 9. Application (theme designer)

Functions (from the brief): choose a theme, preview it with demo data or a real
InvoiceTool invoice (loaded through the integration model's JSON form, see
`INTEGRATION.md` §6), upload a logo, select font files, change colours, edit
the heading, move/resize elements (numeric fields first; drag handles later),
adjust sizes and spacing, save, duplicate, import and export themes.

Structure: the app holds a `Theme` value, edits it through a small command
layer (`SetElementRect`, `SetColor`, `ReplaceAsset`, … with undo), re-runs
`layout` on each change, and shows `render_page`. Persisting is writing the
theme folder atomically (temp dir + rename). The app never edits PDF.

## 10. Error model

Strict, typed, never silent:

- `ThemeError` — schema, unknown field, missing file, path escape, invalid
  colour, font not embeddable, unsupported SVG feature (with element/attribute).
- `DocumentError` — structural problems in the integration model (unknown
  version, empty mandatory field, scale exceeding the currency format).
- `LayoutError` — overflow (element, required mm, available mm), missing glyph
  (character, font), position taller than a page.
- `PdfError` — internal invariants (should not happen for validated input).

Warnings (non-fatal, e.g. a word wider than its column) are returned alongside
the result, not printed or stored in a global (InvoiceTool's
`take_layout_warnings` uses a global; the composer returns them explicitly).

## 11. Testing strategy (architecture-level)

- Unit tests per module (formatting, wrapping, pagination, path conversion).
- Display-list golden tests: JSON dumps of the laid-out fixtures.
- PDF: structural assertions (reparse with StrictPDF's facade report or a tiny
  test-only reader), byte-identical golden files, **StrictPDF `Compliant` on
  every fixture**, XML attachment round trip (extracted bytes == input bytes).
- Preview: golden PNGs with tolerance; PDF-vs-preview comparison (§7.4).
- Cross-platform CI: Linux, Windows, macOS produce byte-identical PDFs (G1) and
  identical display-list dumps (G2); previews match golden images within the
  G3 tolerance.
- Fuzzing of theme parsing and SVG normalisation (themes are exchanged files,
  i.e. untrusted input), following the StrictInvoice fuzz setup.

## 12. Decisions on the M0 open questions

All questions were decided in the M0 review; the full record with rationale is
`M0_REVIEW_DECISIONS.md`. Only Q1 is deliberately left to evidence (M3 spike).

| # | Topic | Decision |
|---|---|---|
| Q1 | PDF back end | `pdf-writer` initial candidate, `krilla` alternative; decided by the M3 feasibility spike, no custom back end committed before it proves the difficult requirements (`TECHNOLOGY_ASSESSMENT.md` §5.2). **M3 result:** all nine items shown with pdf-writer, which is kept (`M3_PDF_BACKEND_DECISION.md`, in review) |
| Q2 | Labels and table headings | Theme language resources; InvoiceTool supplies the language |
| Q3 | Document title | Data (`title`, supplied by InvoiceTool); the theme controls appearance only |
| Q4 | Carried-forward subtotals | Not in v1; if added later, InvoiceTool supplies the values |
| Q5 | Theme format | JSON |
| Q6 | Transparent PNG logos | Allowed; output must pass StrictPDF |
| Q7 | Fonts in themes | Themes describe fonts and may contain only distributable files; export without fonts by default; embedding rights checked at PDF export (§5.1) |
| Q8 | Designer location | Independent app; InvoiceTool consumes the library and rendering API, never a second designer implementation |
| Q9 | Non-Latin scripts / RTL | Shaping without bidi; RTL rejected; limitation documented (§6.3) |
| Q10 | Factur-X self-check | InvoiceTool keeps its structural check as an independent check |
| Q11 | GUI framework | Decided at M6; no GUI dependencies before; egui is a candidate. M6 proposes egui/eframe (`M6_GUI_FRAMEWORK.md`) |

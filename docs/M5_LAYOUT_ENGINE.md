# M5 — Theme Format and Layout Engine

Date: 2026-12-18 · Status: **proposed**, for Jonny's review
(`IMPLEMENTATION_ROADMAP.md` M5; `ARCHITECTURE.md` §4–§6; `INTEGRATION.md`;
`TECHNOLOGY_ASSESSMENT.md` §6)

## 1. What M5 delivers

A document and a theme folder now produce a real invoice page:

```text
InvoiceDocument (JSON from InvoiceTool)
        │                    theme folder: theme.json, fonts/, assets/
        │                           │ Theme::load / load_with (validated once)
        ▼                           ▼
   composer_core::layout::layout(document, theme)
        │  text set with the M2 pipeline (shape, wrap, text_items)
        ▼
   LaidOutDocument  ──► composer-pdf: PDF/A-3b (M3)
                    └─► composer-raster: preview (M4)
```

Jonny's five principles for M5, and where each is kept:

| Principle | How |
|---|---|
| Theme-driven layout, no hard-coded invoice coordinates | Every position, size, style, label and format comes from `theme.json`. The engine knows element *kinds* (text, address, table, totals, …), never where an invoice puts them. The Classic theme's coordinates are in `themes/classic/theme.json` only. |
| The existing text measurement and shaping pipeline | Every piece of text goes through `text::wrap` (harfrust shaping, UAX #14 breaks, M2) and `layout::text::text_items`. No second measuring code; `natural_width` is `wrap` with an unbounded width. |
| One `LaidOutDocument` for both backends | `layout()` returns `Layout { document, warnings }`; the facade's `compose_pdf`, `write_pdf` and `render_page` all take that document. A test compares the PDF (rasterised by hayro) with the preview for the Classic invoices. |
| No invoice calculations | The engine reads supplied strings (`Decimal` has no arithmetic) and only formats them: grouping, separators, padding with zeros up to `min_fraction_digits`. It never rounds: more digits than `max_fraction_digits` is a `LayoutError::Format`. Totals, VAT rows and adjustments are printed as supplied, in the supplied order. |
| Classic recreated as the first realistic theme | `themes/classic/`: the LayArt letterhead of InvoiceTool's `invoice_template.pdf` redrawn as SVG/PNG assets, field positions from `resources/layout.xml`, de/en labels (§5). |

Out of scope (later milestones, not started): pagination and following
pages (M6), the designer (M7), InvoiceTool integration (M8).

## 2. Theme folder and `theme.json` v1

```text
my-theme/
  theme.json          format "invoicecomposer-theme", format_version 1
  fonts/              the font files the theme names (or supplied, §2.3)
  assets/             PNG and SVG files
```

`docs/theme.schema.json` (JSON Schema 2020-12) describes every field for
editors; the loader is the authority and also checks what a schema cannot.

### 2.1 Sections

| Section | Content |
|---|---|
| `id`, `name`, `description` | Stable id (e.g. a UUID), display name. |
| `page` | `{"size": "A4"}` (v1: A4 only). |
| `fonts` | Role → `{regular, bold}` file paths. |
| `colors` | Name → `#RRGGBB`; styles and elements use a name or a hex value. |
| `text_styles` | Name → font role, size (pt), bold, colour, `line_height` (mm, default 1.2 em), `baseline` (em from the top of a box to the first baseline; default the ascender; 0.8 = InvoiceTool). |
| `labels` | Language → key → template. All languages have the same keys. |
| `formats` | Language → date pattern, separators, amount pattern (`{number}`, `{symbol}`, `{code}`), grouping, fraction digits, currency symbols, unit names, service-period pattern. |
| `elements` | Painted in order; each has `id`, `kind`, a frame `x y w h` (mm from the top left) and optional `anchor`. |

Element kinds: `text` (template lines, or `parts` joined by a separator with
empty parts left out; optional `min_size` to shrink to fit), `heading`
(document title), `address` (issuer or recipient), `fields` (label/value
rows with a tab stop), `rich_text` (introduction, closing, additional),
`image` (PNG or SVG; `contain` or `fill`), `rect`, `line`, `columns` (e.g.
the footer: blocks at fixed x or at natural width spread with equal gaps),
`positions_table`, `totals`. Exactly one `positions_table` and one `totals`.

`anchor: {below, gap}` moves an element down to `gap` below the bottom of an
earlier element when that is lower than its own `y` (Classic: the closing
text follows the totals block, as InvoiceTool does).

### 2.2 Bindings and labels

Templates contain literal text, `{field}`, `{label.key}`, and alternatives
`{a|b}` (first non-empty); `{{`/`}}` are braces. The field catalogue is closed:

| Prefix | Fields |
|---|---|
| `document.` | `title` |
| `issuer.`, `recipient.` | `name`, `contact_person`, `address.lines`, `address.street_line`, `address.postal_code`, `address.city`, `address.locality_line`, `address.country_code`, `address.country_name`, `contacts.phone/fax/email/website`, `tax_number`, `vat_id`, `bank.bank_name/account_holder/iban/bic`, `extra_lines` |
| `info.` | `number`, `date`, `due_date`, `service`, `currency`, `place`, `buyer_reference`, `order_reference` |
| `payment.` | `terms`, `instructions` |
| `totals.` | `net_total`, `gross_total`, `paid_amount`, `amount_due` |
| `custom.` | any key the document's custom fields carry |
| `position.` (table only) | `number`, `description`, `details`, `service`, `quantity`, `unit`, `unit_price`, `vat_rate`, `tax_category`, `tax_exemption_reason`, `net_amount` |
| `vat.` (VAT rows only) | `rate`, `taxable_amount`, `vat_amount`, `tax_category`, `exemption_reason` |
| `adjustment.` (adjustment rows only) | `label`, `amount`, `vat_rate` |

Labels (`{label.key}`) live in the theme per language (M0 decision); the
document's `language` picks them, falling back from `de-AT` to `de`. A label
may contain fields but no other labels. A language the theme does not have
is `LayoutError::Language`.

### 2.3 Loading and validation

`Theme::load(folder)` / `Theme::load_with(folder, &ThemeOptions)` read and
check everything once; layout never fails because of the theme's shape.
Errors are typed (`ThemeError`) and name the place:

| Check | Error |
|---|---|
| Not a theme / other format version | `UnsupportedFormat` |
| JSON syntax, wrong types | `Json { message, line, column }` |
| A field the format does not define (typos) | `UnknownField { field, line, column }` |
| A binding not in the catalogue, or in the wrong place (`position.*` outside the table) | `UnknownBinding { location, binding, reason }` |
| A style, colour, font role, label, element or column that does not exist | `UnknownReference` |
| Absolute path, `..`, or a link leading out of the folder (checked after resolving links) | `PathEscape` |
| A file that does not exist | `MissingFile` |
| A font file neither in the theme nor in a font folder of the options | `MissingFont { role, path }` |
| A font that is unreadable, variable, a collection, or not embeddable | `Font` |
| A PNG that cannot be decoded; an SVG outside the subset | `Image`, `Svg` |
| Lengths: finite, ≥ 0, at most 3 decimals (exact µm), elements inside the page | `InvalidValue`, `OutsidePage` |

Limits: `theme.json` ≤ 4 MiB, every file ≤ 32 MiB, SVG ≤ 4 MiB and 200 000
path segments.

**Fonts the user supplies.** A theme names its font files; the files ship
with the theme only when their licence allows it (M0 decision). Otherwise
the application passes folders in `ThemeOptions::with_font_dir`, searched by
file name. Classic uses this for Rotis (§5).

**Warnings** (`Theme::warnings`) do not stop loading:
`ColorProfileIgnored` (L2, §6).

### 2.4 SVG subset

Through usvg 0.51 (no default features: no text, no fonts, no file access),
after a pre-scan of the XML (no DTD, no entities):

- Allowed: `svg`, `g`, `defs`, `symbol`, `use` (same file), `switch`,
  `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`,
  `title`, `desc`, `metadata`, `style` (CSS without `@import`), and
  elements of other namespaces (editor metadata), which are ignored.
  Transforms, solid fills and strokes (strokes become filled outlines,
  dashes included), both fill rules.
- Rejected with the feature named: every other element (`text`, `image`,
  `filter`, `mask`, `clipPath`, gradients, patterns, `foreignObject`,
  `script`, …), `filter`/`mask`/`clip-path` attributes and styles,
  references to other files, opacity below 1 (no transparency groups in
  v1).

The result is a `VectorGraphic` of filled paths in the SVG's coordinate
system; layout maps it into the element's frame as `Path` primitives, so the
PDF gets vector artwork and the preview draws the same paths.

## 3. Layout rules

- **Units.** Everything is integer micrometres (`Length`), font sizes
  millipoints; conversions round once. The display list is identical for
  identical input (G2); a test lays out twice and compares, and golden dumps
  (`crates/composer-core/tests/expected/classic-*.txt`, with a checksum of
  every path coordinate) are compared on all three CI platforms.
- **Text in a frame.** Text is wrapped to the frame width; it needs
  `(lines − 1) × line_height + 1 em` of height. More is
  `LayoutError::Overflow { element, required, available }`, never clipping
  or silent shrinking. `min_size` on a `text` element allows shrinking in
  0.25 pt steps first, with a `LayoutWarning::Shrunk` naming the size.
- **First baseline.** `baseline` in the style (em below the top of the
  frame); line height and baseline scale with `min_size` shrinking.
- **Empty values.** A field that is empty hides its row, part, entry or
  line; `empty_entries: keep_space` keeps the slot (InvoiceTool's footer).
- **Positions table.** One row per position. In each column the first block
  sits on a shared first baseline (the main style's), later blocks
  (`gap_before`) hang below. A row is at least `row_min_height`; rows are
  `row_gap` apart; the table's height is the limit (no pagination in M5).
- **Totals.** InvoiceTool's algorithm, generalised: rows `row_spacing`
  apart from the top padding; labels right-aligned at one tab stop (the
  widest label, from the left padding); amounts right-aligned at the right
  padding; the separator stroked `gap_before` below the last row, the next
  row `gap_after` below it; the background as high as the rows. Every
  supplied VAT row is printed, in order (InvoiceTool hides 0 % rows; the
  composer does not decide that). `vat_note` prints a line under a VAT row
  when its fields are not empty, e.g. the exemption reason that § 14 UStG
  requires for exempt and reverse-charge groups. Adjustments in the
  document without an `adjustments` row are `LayoutError::NotShown`.
- **Columns.** `spread`: natural widths (labels share a tab stop per block,
  `min_width_text` sets a minimum, wrapped entries do not widen a block),
  first block at the left edge, last ending at the right edge, equal integer
  gaps. Too wide is an overflow error.
- **Formatting.** Dates by pattern; amounts by pattern with the currency
  symbol; quantities and rates with their own grouping and minimum fraction
  digits; units mapped by name (lower case) or printed as supplied. No
  rounding anywhere (see §1).
- **Metadata.** PDF title "‹document title› ‹number›", author = issuer name,
  language = document language.
- **Source tags.** Every item carries its element, frame and data path
  (`positions[2].net_amount`, `totals.vat[0]`, …) for hit testing.

## 4. API (facade)

`Theme::{load, load_with, check_json, id, name, description, languages,
warnings, element_ids}`, `ThemeOptions`, `ThemeWarning`, `ThemeError`;
`layout(&document, &theme) -> LaidOutDocument`, `layout_with_warnings`,
`LayoutWarning`, `LayoutError`, `compose_pdf`; `vector::{VectorGraphic,
SvgError}`. `NotImplemented` is gone: nothing is a placeholder any more.
`cargo run -p invoicecomposer --example compose -- THEME DOC.json OUT.pdf
[--font-dir DIR] [--preview OUT.ppm]` composes from the command line.

## 5. The Classic theme

`themes/classic/` recreates InvoiceTool's current invoice:

- **Artwork** from `invoice_template.pdf`, redrawn as native assets:
  `logo.svg` (the LayArt word mark, brush strokes and square; the letters of
  "LayArt" and "vielseitig kreativ" — ITC Eras and Nevison in the template —
  are converted to outlines, so no logo font is needed), `cursor.svg`,
  `cursor-shadow.png` (the template's soft shadow, RGBA), `sidebar.svg`
  (orange panel, grey bars, "www.layart.org" / "info@layart.org" as
  outlines). The service words in the sidebar are text (label `services`,
  de and en) in white Rotis Bold, so they can be translated; the dots are
  text too. Rules (window corners, return-address rule, fold and punch
  marks, heading and column rules, footer rule) are `line` elements with
  the template's widths and colour.
- **Positions** from `resources/layout.xml`, checked by
  `crates/composer-core/tests/classic.rs` within 0.1 mm: element frames,
  baselines (0.8 em, as InvoiceTool sets them; the heading, number and date
  share the template's baseline at 111.2565 mm), table rows, totals rows,
  footer, rules.
- **Fonts.** Rotis Semi Sans, as today. It is commercial, so its files are
  not committed (`themes/classic/fonts/.gitignore`); the user supplies them
  (`fonts/README.md`). Tests use Source Sans 3 (OFL) under the Rotis file
  names; with every baseline fixed, positions do not depend on the font.
  The real files are tested locally (`INVOICECOMPOSER_ROTIS_DIR`); both
  produce StrictPDF `Compliant` PDFs.

Differences from InvoiceTool's renderer, all deliberate:

| InvoiceTool | Classic theme | Why |
|---|---|---|
| Hides VAT rows with rate 0 | Prints every supplied row, with the exemption reason under it | The composer renders rows; grouping is InvoiceTool's decision (M0) |
| Rounds unit prices to two decimals | Prints them as supplied (`á 0,118 €`) | No rounding in the composer; InvoiceTool's adapter rounds if it wants |
| Groups the number as "26 12 0007" | Prints `info.number` as supplied | Formatting of the number belongs to the adapter (or a later format option) |
| Overflowing text: a warning, then drawn anyway | `LayoutError::Overflow` with element and sizes | M0: overflow is an error |
| Return line longer than 79 mm wraps into two lines (with a warning) | Shrinks to fit, down to 6 pt (`min_size`), with a warning | The window line must stay one line |
| Row heights from a 0.9 em "visual height" | `(lines − 1) × line height + 1 em` | One rule for all text; 0.1 em more room for the last line |

Demo results with Classic: `domestic` and `international` lay out on one
page. `long-texts` (introduction), `many-positions` (table) and `mixed-tax`
(six VAT rows, totals) are too long for one page and fail with
`Overflow` naming the element; pagination is M6.

## 6. Tracked limitations L1 and L2

**L1 (ToUnicode, one text per glyph) — fixed.** M5 introduces no-break
spaces in amounts (`1.234,56 €`), units and labels. Source Sans 3 and Lato
draw U+0020 and U+00A0 with one glyph (Rotis has two). `composer-pdf` now writes the
first text seen into `ToUnicode` and wraps every other use of that glyph in
`/Span <</ActualText (…)>> BDC … EMC` (one marked-content span per glyph;
it works for CFF and TrueType alike, without extra CIDs). Fixture `nbsp`
(`testdata/display/fixtures.rs`) and the Classic PDFs prove extraction of
both characters; StrictPDF reports `Compliant`; the earlier golden PDFs
are byte-identical (no shared glyphs there).

**L2 (PNG colour profiles ignored) — made visible.** Loading a theme
reports `ThemeWarning::ColorProfileIgnored { asset, chunks }` for a PNG with
`iCCP`, `gAMA` (other than sRGB's) or `cHRM` and no `sRGB` chunk. Converting
profiles stays open; the limitation remains in the table with the new
status.

## 7. Supply chain and checks

- New dependency: **usvg 0.51** in `composer-core` only (module
  `theme::svg`), `default-features = false`; it brings roxmltree,
  svgtypes, kurbo, tiny-skia-path and small crates, all MIT/Apache-2.0
  except tiny-skia-path (BSD-3-Clause, already allowed for tiny-skia).
  Recorded in `Cargo.toml`, `tools/layer-check` and `deny.toml`.
- **Fuzzing.** `fuzz/` (outside the workspace, cargo-fuzz): `theme_json`
  (`Theme::check_json`) and `svg` (`VectorGraphic::from_svg`), seeded with
  the Classic theme. CI runs each for 60 s on pushes and pull requests and
  for 5 minutes in the weekly run.
- **Tests added.** Theme validation (`composer-core/tests/theme.rs`),
  Classic positions, amounts, VAT rows, overflow, determinism and golden
  dumps (`composer-core/tests/classic.rs`), end to end with Factur-X and
  StrictPDF plus golden PDFs (`composer-pdf/tests/classic.rs`), PDF vs
  preview for Classic (`invoicecomposer/tests/pdf_vs_preview.rs`), facade
  `compose_pdf`, unit tests for templates, formats, SVG and resolution.

## 8. Questions for the review

1. **Name of the theme.** The roadmap's M6 plans a bundled "Classic" with
   OFL fonts and a placeholder logo. This theme is the LayArt invoice with
   Rotis. Keep it as `classic` and name M6's bundled one differently, or
   rename this one (e.g. `layart`)?
2. **Return line.** The demo issuer's return line needs 6.25–6.5 pt to fit
   79 mm. Shrinking (minimum 6 pt) or dropping the contact person from it?
3. **Exemption reason under VAT rows** (`vat_note`): wanted in Classic, or
   should the reason appear elsewhere (e.g. above the closing text)?
4. **Overlapping frames from `layout.xml`.** The recipient frame (57.6 +
   32 mm) reaches 2.6 mm into the introduction frame (87 mm); a six-line
   address (the domestic demo) runs into the introduction, as it would in
   InvoiceTool. Keep the positions exactly, or move the introduction down?

# InvoiceComposer — Implementation Roadmap

Status: **M0 proposal for review** (2026-12-18).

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
lines and gain glyphs when M2 lands.

---

## M1 — Workspace, integration model, display list

**Goal:** the skeleton everything else hangs on, with no rendering yet.

Scope:
- Cargo workspace with `composer-core`, `composer-pdf`, `composer-raster`,
  `invoicecomposer`, lints and `deny.toml` as in StrictPDF/StrictInvoice,
  `tools/layer-check`, CI on Linux/Windows/macOS.
- `model::v1`: `InvoiceDocument` and parts, `Decimal` (no arithmetic), `Date`,
  `LanguageTag`, JSON (de)serialisation with version header, structural
  validation.
- `display`: `LaidOutDocument`, `Page`, `Item`, `Primitive` (rect, line only at
  first), `SourceTag`; JSON dump for golden tests.
- `demo/` JSON fixtures: domestic, international, 3 VAT rates, long texts,
  30+ positions.

Acceptance:
- `cargo fmt --check`, `clippy -D warnings`, `cargo test`, `cargo deny check`,
  `layer-check` pass on all three OSes.
- Every demo fixture round-trips JSON → model → JSON byte-identically.
- Invalid fixtures (bad decimal, unknown version, duplicate VAT rate) give
  the documented `DocumentError`.
- A test proves `Decimal` exposes no arithmetic (compile-fail test).
- Dependencies: serde, serde_json only.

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

## M3 — PDF writer spike → PDF exporter v1

**Goal:** prove PDF/A-3b output with an XML attachment from the display list.
This is the decision point for pdf-writer vs krilla (`TECHNOLOGY_ASSESSMENT.md` §5.2).

Scope:
- `composer-pdf`: pages, content streams for rect/line/path/glyph runs, CID
  fonts with subsetting (TrueType + CFF), ToUnicode, PNG with SMask, sRGB
  output intent, XMP with PDF/A-3b identification, `AssociatedFile` +
  `XmpExtension::FacturX`, deterministic IDs and object order.
- Test harness: StrictPDF on every generated PDF; attachment extraction check.

Acceptance:
- A hand-built display list (text in two fonts, rect, line, path, PNG with
  alpha) → PDF that StrictPDF reports `Compliant`.
- Same with an XML attachment and Factur-X XMP → `Compliant`; extracted bytes
  equal the input; `/AF`, `EmbeddedFiles`, `AFRelationship /Alternative`,
  `text/xml`, `fx:` properties present.
- Text in the PDF is extractable (ToUnicode) and matches the input strings.
- Generating twice gives byte-identical files; Linux/Windows/macOS CI produce
  identical bytes.
- Written decision record: pdf-writer kept or krilla adopted, with reasons.

## M4 — Raster preview component

**Goal:** draw the same display list to pixels; inspect it.

Scope:
- `composer-raster`: rect, line, path, glyph run (outlines from `FontFace`),
  image; scale parameter; overlays (element bounds, margins); `hit_test`.
- Minimal standalone viewer (winit + softbuffer) or CLI that writes PNGs.

Acceptance:
- Golden PNGs for the M3 display list at 2 scales, compared with tolerance on
  all OSes.
- PDF-vs-preview comparison (hayro, dev-only) within an agreed tolerance for
  all fixtures.
- `hit_test` returns the right `SourceTag` for points inside each element.
- An A4 page with the demo invoice renders in < 50 ms at 150 dpi on a
  developer machine (debug-free release build).

## M5 — Theme format and layout engine (single page)

**Goal:** documents and themes produce real invoice pages.

Scope:
- `theme.json` v1 schema + JSON Schema file; theme folder loading with path
  validation; colours, fonts, text styles, labels, formats, elements
  (`text`, `address`, `fields`, `heading`, `rich_text`, `image`, `rect`,
  `line`, `columns`, `positions_table`, `totals`).
- SVG logo import through usvg with the controlled subset (§6 of the
  technology assessment), PNG assets.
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
- Theme parser and SVG import fuzz targets run for a fixed time in CI without
  crashes.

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
- Golden display-list dumps for all demo × theme combinations.

## M7 — Theme designer application (`composer-studio`)

**Goal:** users create and adjust themes visually.

Scope (first version):
- Open/duplicate/save themes; choose demo data or load an InvoiceTool JSON export.
- Live preview with zoom; element bounds overlay; click to select element.
- Edit: logo (PNG/SVG), fonts (regular/bold file pickers), colours, heading
  style, element position/size (numeric fields), spacing, labels.
- Undo/redo; atomic save; export/import theme as a folder or zip.
- Export a sample PDF.

Acceptance:
- Every edit is visible in the preview within 0.5 s.
- A theme created in the app loads unchanged on another OS (CI round trip of a
  saved theme folder).
- Invalid user inputs (non-embeddable font, unsupported SVG) show the
  composer's error text and leave the theme unchanged.
- Drag handles for positioning: optional in M7, required by the end of M7.1.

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

## M9 — Migration in InvoiceTool

Scope: make InvoiceComposer the default, convert the user's current look into
a theme, then remove `pdf_renderer.rs` overlay code, `layout.xml`, template
preparation and caching, background-template management, the lopdf Factur-X
embedding, `pdf_preview.rs` and the bundled PDFium.

Acceptance: InvoiceTool builds without lopdf (if nothing else needs it) and
pdfium-render; macOS bundle no longer contains `libpdfium.dylib`; all tests pass.

---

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
JPEG, RTL/complex scripts, carried-forward subtotals, QR codes, multiple
paper sizes, CMYK, tagged PDF.

## Review checklist before M1

The open questions in `ARCHITECTURE.md` §12 and `INTEGRATION.md` §9 should be
answered, in particular: Q1 (PDF back end — confirmed by M3 anyway), Q2/Q-I2
(labels in themes), Q3 (title from data), Q5 (JSON), Q-I1 (rounded line
amounts), Q-I3 (recreating the current template artwork as theme assets).

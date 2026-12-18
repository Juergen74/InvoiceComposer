# M0 Review — Decision Record

Date: 2026-12-18 · Reviewer: Jonny · Status: **accepted with corrections**

## 1. Decision

The M0 architecture (`PROJECT_OVERVIEW.md`, `ARCHITECTURE.md`, `INTEGRATION.md`,
`TECHNOLOGY_ASSESSMENT.md`, `IMPLEMENTATION_ROADMAP.md`) is accepted as the
foundation for InvoiceComposer. It is not to be redesigned. Accepted in
particular:

- One layout pass producing a **display list** that both the PDF exporter and
  the raster preview consume; neither back end lays out text.
- Workspace of four library crates (`composer-core`, `composer-pdf`,
  `composer-raster`, `invoicecomposer` facade) plus the designer app
  (`composer-studio`), with PDF and raster independent of each other and no
  GUI below the app.
- A dedicated, versioned integration model (`InvoiceDocument` v1) with the
  mapping adapter on InvoiceTool's side; InvoiceComposer never depends on
  InvoiceTool.
- Portable, directory-based themes (`theme.json`, `fonts/`, `assets/`).
- StrictPDF for PDF/A-3b validation, StrictInvoice only inside InvoiceTool;
  no Java, veraPDF, PdfCraft or PDFium in the product.

## 2. Corrections applied

| # | Correction | Where |
|---|---|---|
| C1 | Positions preserve InvoiceTool's **tax category** and exemption reason; unknown codes are kept verbatim and nothing is inferred from rates | `INTEGRATION.md` §4.2, §4.3, §5.4 |
| C2 | The **VAT breakdown** has one entry per (tax category, rate) and carries the category and exemption reason where applicable | `INTEGRATION.md` §2.3, §4.2, §5.5 |
| C3 | Explicit **calculation contract**: InvoiceTool supplies final, already calculated and rounded display amounts; InvoiceComposer never performs monetary arithmetic or rounding (enforced by the arithmetic-free `Decimal` type) | `INTEGRATION.md` §1, §4.3, §8; `PROJECT_OVERVIEW.md` §3 |
| C4 | **Three separate determinism guarantees**: G1 PDF byte-identical for identical inputs across supported platforms; G2 layout/display list identical for identical inputs; G3 raster preview visually equivalent within a defined pixel tolerance (no cross-platform pixel identity promised) | `ARCHITECTURE.md` §6.6 (definition), referenced from `PROJECT_OVERVIEW.md` §5, `TECHNOLOGY_ASSESSMENT.md` §2, §8, §10, roadmap M3/M4/M6 |
| C5 | **PDF back end not decided in M0**: `pdf-writer` initial candidate, `krilla` alternative; the M3 feasibility spike must demonstrate TrueType and CFF (incl. locally supplied Rotis) embedding/subsetting, ToUnicode, PNG transparency, vector paths, PDF/A-3b metadata + sRGB output intent, Factur-X XMP extension, XML attachment, StrictPDF `Compliant`; reassess krilla before building a substantial custom back end if any item is disproportionately difficult | `TECHNOLOGY_ASSESSMENT.md` §1, §5; `ARCHITECTURE.md` §3, §8, Q1; roadmap M3 |
| C6 | **M1 scope limited** to workspace, crate boundaries, facade skeleton, versioned model, integration data types, minimal display-list types, JSON serialisation/validation, demo fixtures, CI and dependency checks; no fonts, shaping, layout, PDF, rasterisation or GUI | `IMPLEMENTATION_ROADMAP.md` M1 |

Decided as a consequence: INTEGRATION Q-I1 (rounded line amounts) — InvoiceTool
sends rounded display amounts.

## 3. Remaining open decisions

None blocks M1. Where an M1 type touches a question, the proposed default is
used and can be changed cheaply.

| # | Question | Proposed default | Needed by |
|---|---|---|---|
| Q1 | PDF back end: pdf-writer or krilla | pdf-writer, unless the spike shows otherwise | M3 decision record |
| Q2 / Q-I2 | Label texts ("Zwischensumme", table headers): theme per language or InvoiceTool i18n | Theme | M5 |
| Q3 | Document title from data (`title`) or theme label per document kind | Data; theme styles it (field exists in M1 model) | M1 (default), M5 |
| Q4 | Carried-forward subtotals on multi-page invoices | Not in v1; would be supplied by InvoiceTool | M6 |
| Q5 | Theme format JSON or XML | JSON | M5 |
| Q6 | Transparent PNG logos in PDF/A-3b output | Allowed, verified by StrictPDF | M3 |
| Q7 | Exchanging themes that contain commercial fonts | Fonts in theme; designer offers export without fonts | M7 |
| Q8 | Designer as separate app, inside InvoiceTool, or both | Separate app first; preview reusable in InvoiceTool | M7 |
| Q9 | Non-Latin scripts / RTL | Shape without bidi; RTL rejected | M2 |
| Q10 | Keep InvoiceTool's structural Factur-X self-check after the switch | Keep in InvoiceTool | M8 |
| Q11 | GUI framework for the designer | Decide at M6 by prototype; egui default | M6 |
| Q-I3 | Recreate the artwork of `invoice_template.pdf` as theme assets | Yes; no PDF backgrounds | M6 |
| Q-I4 | Payment QR code (GiroCode) | Later milestone | — |
| Q-I5 | Separate light model crate for InvoiceTool's adapter | No; full facade crate | M8 |
| Q-I6 | InvoiceTool's VAT grouping by (tax category, rate) and which groups are printed | Group like the CII export; printing rule decided in InvoiceTool | M8 |

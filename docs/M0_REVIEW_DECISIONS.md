# M0 Review — Decision Record

Date: 2026-12-18 · Reviewer: Jonny · Status: **accepted with corrections; all open questions decided**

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

Settled with the corrections: Q-I1 (rounded amounts) — InvoiceTool calculates
and rounds all monetary values; InvoiceComposer receives the final display
values and never calculates, adjusts or rounds monetary amounts.

## 3. Decisions on the open questions

All 15 questions were decided by the reviewer, each agreeing with the proposed
default (two with a clarification, recorded below). Only Q1 is deliberately
left to evidence from the M3 spike.

| # | Topic | Decision | Applies in |
|---|---|---|---|
| Q1 | PDF back end | `pdf-writer` initial candidate, reconsidered at M3. No custom PDF back end is committed to until the feasibility spike proves it handles the difficult requirements | M3 |
| Q2 / Q-I2 | Labels and table headings | **Revised, see §5.** Theme language resources ("Zwischensumme", "Rechnungsnummer", table headings); InvoiceTool supplies the language | M5 |
| Q3 | Document title | InvoiceTool supplies `title` ("Rechnung", "Invoice", "Mahnung", …); the theme controls appearance, not business meaning | M1, M5 |
| Q4 | Carried-forward subtotals | **Revised, see §5.** Not in v1; if introduced later, InvoiceTool supplies the values | M6 |
| Q5 | Theme format | JSON: easy to inspect, edit, version and exchange; XML offers no advantage here | M5 |
| Q6 | Transparent PNG logos | Allowed; the generated PDF must pass StrictPDF | M3, M5 |
| Q7 | Fonts in themes | **Clarified** — see §4.2 | M5, M7 |
| Q8 | Designer location | Independent app. InvoiceTool consumes the library and its rendering API and never contains a second implementation of the designer | M7, M8 |
| Q9 | Non-Latin scripts / RTL | v1: shaping without bidi, RTL text rejected; the limitation is documented rather than pretending support | M2 |
| Q10 | InvoiceTool's Factur-X structural self-check | Kept: StrictInvoice validates the XML, StrictPDF the PDF/A, InvoiceTool its own Factur-X consistency | M8 |
| Q11 | GUI framework | Decided at M6; no GUI dependency before; egui is a reasonable candidate | M6 |
| Q-I3 | Current template artwork | Recreated as a native theme with assets; no background PDF | M6 |
| Q-I4 | Payment QR code (GiroCode) | Later; not needed for the core architecture | — |
| Q-I5 | Separate light model crate | No; the public integration API stays in `invoicecomposer` | M1 |
| Q-I6 | VAT grouping and printed groups | **Clarified** — see §4.1 | M1, M8 |

## 4. Boundaries made explicit

### 4.1 VAT grouping is a business decision, not a layout decision

- InvoiceTool groups the VAT breakdown by (tax category, rate), **matching its
  CII export**, so the embedded XML and the printed PDF can never show
  differently grouped VAT.
- InvoiceTool decides which VAT groups belong in the document and supplies the
  finished rows.
- InvoiceComposer renders exactly the supplied rows. It never combines, splits,
  omits, reorders or recomputes tax groups; themes only style them.

Documented in `INTEGRATION.md` §4.3, §5.5, §8, §9 and `PROJECT_OVERVIEW.md` §3.

### 4.2 Font licensing boundary

- Themes should be portable, but not at the expense of font licensing.
- A theme **describes** the fonts it needs and **may contain** only font files
  the user is entitled to distribute. Sharing a theme never implies permission
  to redistribute a commercial font; the designer exports without font files
  by default and includes them only after explicit confirmation.
- The PDF export **always verifies embedding rights** (OS/2 `fsType`); fonts
  that cannot legally be embedded are rejected, as PDF/A requires every font to
  be embedded.

Documented in `ARCHITECTURE.md` §5.1, §8.2, `TECHNOLOGY_ASSESSMENT.md` §4.3 and
roadmap M7.

## 5. Data and design split again (Jonny, 2026-12-22)

With InvoiceTool in daily use it became clear that themes held too much:
labels in two languages, number and date formats, unit names. A theme has to be
free of language. Decided:

- **InvoiceTool sends finished text.** Every value is text in its final form,
  every label comes with the document (revises Q2 / Q-I2 and the `Decimal`
  type of C3). Themes have no `labels` and no `formats`. The user edits the
  label texts in InvoiceTool.
- **Page subtotals** (revises Q4): InvoiceTool sends a running total with
  every position; InvoiceComposer prints that of the last position on a page.
  The theme decides whether it appears at the foot of the page
  ("Zwischensumme"), at the top of the next ("Übertrag"), or both.
- **Logo and side image** are data of the seller and come from InvoiceTool.
  Decoration stays in the theme.
- **What nobody printed is gone** from the model: document kind and status,
  currency and tax category codes, payment means, footer entries, custom
  fields. The CII XML keeps the codes; it is made by InvoiceTool.
- **No backwards compatibility.** Print document and theme format are both
  version 1 and change together with InvoiceTool.

The calculation contract is unchanged in substance: InvoiceComposer never
calculates or rounds. It now holds because there are no numbers at all.

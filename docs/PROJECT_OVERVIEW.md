# InvoiceComposer — Project Overview

Status: **M0 accepted with corrections** (2026-12-18, see `M0_REVIEW_DECISIONS.md`). M1 (workspace, integration model, display-list types) is implemented; nothing renders yet.

## 1. Purpose

InvoiceComposer is an independent, cross-platform (macOS, Linux, Windows) Rust
library and small application that **composes business documents from scratch
and renders them to PDF and to an on-screen preview**.

Its first and main client is **InvoiceTool**. InvoiceTool hands over a fully
calculated invoice plus the e-invoice XML; InvoiceComposer returns the finished
PDF/A-3b document. There is no background PDF, no overlay onto an existing PDF
and no external PDF editor in this workflow: layout, typography, graphics and
PDF output all come from one composition system.

The second deliverable is a **theme designer**: a small application in which a
user chooses a theme, previews it with demonstration or real invoice data,
changes logo, fonts, colours, heading and element positions, and saves the
theme as a portable folder.

## 2. Scope

### In scope

- A structured, versioned **document model** for invoices (and, later, a few
  other simple business documents such as credit notes, payment reminders or
  quotes).
- A **theme system**: portable theme folders containing `theme.json`, fonts and
  graphics.
- A **layout engine** that turns document + theme into positioned pages
  (A4, millimetres, origin top-left), including text wrapping and pagination
  of the positions table.
- A **display list** ("drawing instructions") shared by both output back ends.
- A **PDF exporter** with embedded, subsetted TTF/OTF fonts, PNG images, a
  controlled SVG subset for logos, sRGB output intent, PDF/A-3b metadata and an
  associated XML attachment (Factur-X/ZUGFeRD).
- A **preview rasterizer** that draws the same display list to a pixel buffer,
  plus layout inspection (element bounds, hit testing).
- A **theme designer application** (GUI framework decided separately).
- Test tooling that makes the PDF output verifiable: byte-identical PDFs,
  structural assertions, StrictPDF validation, tolerance-based visual
  comparison of preview and PDF.

### Out of scope (explicitly)

- Opening, editing, annotating or displaying arbitrary PDF files.
- Placing text over existing PDF backgrounds.
- Any invoice business logic: numbering, VAT, totals, rounding, payment state.
- Generating or validating the e-invoice XML (InvoiceTool and StrictInvoice).
- Validating PDF/A conformance (StrictPDF).
- A general-purpose publishing or desktop-publishing system: no free-flowing
  multi-column articles, footnotes, hyphenation, complex scripts or right-to-left
  text in the first versions.
- Full SVG support, CMYK/print workflows, PDF forms, encryption, signatures.

## 3. Responsibilities

| Concern | Owner |
|---|---|
| Customers, issuer settings, company data | InvoiceTool |
| Invoice creation, numbering, lifecycle (draft/issued/paid) | InvoiceTool |
| Positions, quantities, unit prices, VAT rates | InvoiceTool |
| Net/VAT/gross totals, VAT grouping and breakdown (same grouping as the CII export, including which groups are shown), rounding, discounts, paid/outstanding amounts | InvoiceTool |
| Payment terms and payment information (content) | InvoiceTool |
| Document language and document title text (Rechnung, Gutschrift, …) | InvoiceTool (passed in) |
| CII/Factur-X XML generation | InvoiceTool |
| XML validation (EN 16931, XRechnung) | StrictInvoice, called by InvoiceTool |
| Export policy (what is allowed to be published), file naming, publishing | InvoiceTool |
| Document layout, pagination, positioning | **InvoiceComposer** |
| Visual themes, typography, colours, logos, graphics | **InvoiceComposer** |
| Presentation formatting of values (number/date formats, labels) | **InvoiceComposer**, driven by theme + document locale |
| PDF generation, font embedding, images, vector graphics | **InvoiceComposer** |
| PDF/A-3b structure (XMP, output intent, associated file) | **InvoiceComposer** |
| Embedding the XML bytes it is given as an associated file | **InvoiceComposer** |
| Preview rendering and layout inspection | **InvoiceComposer** |
| PDF/A-3b validation of the produced bytes | StrictPDF (called by InvoiceTool for the final export; by InvoiceComposer's tests) |

The hard rule: **InvoiceComposer never calculates business values.** To make the
rule enforceable rather than a convention, InvoiceTool supplies final, already
calculated and rounded display amounts, and they cross the boundary as exact
decimal values that InvoiceComposer can format but has no arithmetic or
rounding for (see `INTEGRATION.md` §4.3).

## 4. Relationship with the existing projects

```
                 ┌──────────────────────────────────────────┐
                 │               InvoiceTool                │
                 │  data, business rules, CII XML, export   │
                 │  policy, publishing, GUI                 │
                 └───────┬───────────────┬──────────────┬───┘
     InvoiceDocument v1  │      XML bytes│      PDF bytes│
     + Theme + XML       │               ▼               ▼
                 ┌───────▼────────┐ ┌─────────────┐ ┌───────────┐
                 │ InvoiceComposer│ │StrictInvoice│ │ StrictPDF │
                 │ layout, render,│ │ XML rules   │ │ PDF/A-3b  │
                 │ PDF, preview   │ └─────────────┘ └─────▲─────┘
                 └───────┬────────┘                       │
                         │ PDF bytes (+ optional report) ─┘ (tests, optional API)
```

- **InvoiceTool** depends on InvoiceComposer (git dependency, like StrictPDF
  and StrictInvoice today). InvoiceComposer never depends on InvoiceTool. The
  only shared contract is InvoiceComposer's versioned integration model; a thin
  adapter inside InvoiceTool maps its own structures onto it.
- **StrictPDF** validates InvoiceComposer's PDF output. InvoiceComposer uses it
  in its own test suite on every generated fixture, and may offer an optional
  `validate` feature for callers. It never reimplements any PDF/A rule check.
- **StrictInvoice** is not a dependency of InvoiceComposer at all. InvoiceTool
  validates the XML before handing it over, exactly as `facturx.rs` does today.
  InvoiceComposer treats the XML as opaque bytes plus attachment metadata.

What InvoiceComposer replaces in InvoiceTool over time (not part of M0, and
only after review): the template-overlay renderer (`pdf_renderer.rs`,
`layout.rs`, `resources/layout.xml`), the template PDF/A preparation
(`template_pdfa.rs`, most of `pdfa.rs`), the background-template management, the
Factur-X embedding step (`facturx.rs` embedding part) and the PDFium-based
preview (`pdf_preview.rs`, bundled PDFium library). InvoiceTool keeps
`cii_export.rs`, `calculation.rs`, the validation calls and the export/publish
workflow.

## 5. Guiding principles

Taken from the StrictPDF/StrictInvoice experience and the M0 brief:

1. Small and understandable: four library crates, one app, no plugin system.
2. Business data and presentation are separate types in separate layers.
3. Few dependencies; each one is reviewed and listed in `TECHNOLOGY_ASSESSMENT.md`.
4. No GUI types below the application crate.
5. The document model knows nothing about PDF.
6. Deterministic, with three separate guarantees (defined in `ARCHITECTURE.md`
   §6.6): byte-identical PDF output for identical inputs on all supported
   platforms; an identical layout/display list for identical inputs; a raster
   preview that is visually equivalent within a defined pixel tolerance (not
   pixel-identical across platforms unless the implementation proves it).
7. Output is testable: structural tests, StrictPDF on every fixture, golden files.
8. Small, verifiable milestones with written acceptance criteria.
9. No speculative features: everything not needed for invoices waits.
10. Strict like its siblings: unsupported input (an SVG feature, a missing glyph,
    an overflowing fixed area) is reported as an error, never silently dropped.

## 6. Documents in this folder

| File | Content |
|---|---|
| `PROJECT_OVERVIEW.md` | This document |
| `ARCHITECTURE.md` | Components, crates, data flow, theme, layout, preview, PDF |
| `INTEGRATION.md` | InvoiceTool data model analysis, integration model v1, mapping, XML |
| `TECHNOLOGY_ASSESSMENT.md` | Libraries, preview/GUI options, fonts, SVG, PDF, licences |
| `IMPLEMENTATION_ROADMAP.md` | Milestones, dependencies, acceptance criteria |
| `M0_REVIEW_DECISIONS.md` | Decision record of the M0 review: accepted architecture, corrections, open decisions |

Each document ends with, or `ARCHITECTURE.md` §12 collects, the **open
questions** to settle in the review before M1 starts.

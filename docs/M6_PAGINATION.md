# M6 — Pagination, Classic and Modern themes, demonstration data

Date: 2026-12-18 · Status: **proposed**, for Jonny's review
(`IMPLEMENTATION_ROADMAP.md` M6; `ARCHITECTURE.md` §6.4; guidance in
`M5_LAYOUT_ENGINE.md` §8)

> **Changed on 2026-12-22** (`M0_REVIEW_DECISIONS.md` §5): page subtotals were
> added (§3), and themes no longer hold labels, formats or a logo. The contract is
> `INTEGRATION.md`. This document otherwise records the milestone as it was.

## 1. What M6 delivers

Invoices of any length, from the same engine and the same display list:

```text
InvoiceDocument + theme
        │
        ▼
   composer_core::layout::layout        (one engine, one text pipeline)
        │  1. set and measure every table row once
        │  2. rows onto pages (never split)
        │  3. the end of the document under the last row
        │  4. paint every page in theme order (page numbers now known)
        ▼
   LaidOutDocument { pages: [p1, p2, …] } ──► PDF/A-3b (all pages)
                                          └─► preview (any page)
```

- **Pagination** in the existing layout engine (`layout/pages.rs`), no
  second layout system: the positions table continues over following
  pages, its header repeats, no position is split, the totals stay together
  and follow the last row, closing text and payment information follow the
  totals, page templates come from the theme, every page is part of one
  `LaidOutDocument`. "Seite x von n" from the theme.
- **No carried-forward subtotals** ("Übertrag") in M6: nothing is summed, as
  decided in M0 (Q4); see §3 for what was added later. Totals are printed as supplied, once, at the end.
- **LayArt** gets following pages; page 1 is unchanged (its golden dumps and
  PDFs are byte-identical to M5).
- **Classic** (bundled generic theme, Source Sans 3) and **Modern**
  (alternative, Lato), both de and en, OFL fonts included, placeholder logo.
- **Demo data** with 1, 12 and 60 positions (`single-position`,
  `twelve-positions` (en), `sixty-positions`).
- **GUI framework decision** for the designer: see
  [`M6_GUI_FRAMEWORK.md`](M6_GUI_FRAMEWORK.md) (egui proposed).

Out of scope, not started: the designer (M7), InvoiceTool integration (M8).

## 2. Theme format additions (`format_version` 1)

The new fields are optional because their defaults are what most elements
need, which keeps themes short. Backwards compatibility is not a goal
before the first release (Jonny, 2026-12-18): the format may still change
in breaking ways where that makes it clearer. `docs/theme.schema.json` has
them all.

| Field | Where | Meaning |
|---|---|---|
| `pages` | every element but the table | `"first"` (default), `"following"`, `"all"`, `"last"` |
| `multi_page_only` | elements outside the flow | only when the document has more than one page (page numbers) |
| `following: {y, h}` | `positions_table` | the table's frame on following pages (same `x`, `w`); default its first-page frame |
| `header.repeat` | `positions_table` | repeat the header on every page with rows (default `true`) |
| `header.background`, `header.gap_after` | `positions_table` | fill behind the header row; space before the first row |
| `row_gap_min`, `row_gap_max` | `positions_table` | the range the space between rows may shrink or grow to (default `row_gap`, i.e. fixed); see §3 |
| `subtotal`, `carried_forward` | `positions_table` | the running total at the foot of a page the table continues from, and above the first row of the next (2026-12-22); see §3 |
| `page.flow_bottom` | `page` | lowest edge of the end of the document (default the page height) |
| `{page.number}`, `{page.count}` | templates | page numbers, also as `{label.page}`; outside the flow only |

**The flow** is the positions table (on every page it has rows on; it takes
no `pages`) and the **end of the document**: every element with
`pages: "last"`. The totals are always part of it (`pages` may be omitted
or `"last"`, anything else is an error).

Rules, checked when the theme is loaded:

- An element with `pages: "last"` may be anchored only below the table or
  another `last` element; elements outside the flow only below elements
  outside the flow. (The end is laid out before the pages are painted.)
- The flow cannot show page numbers, not even through a label: it is laid
  out before the page count is known. Error `UnknownBinding` naming the
  binding.
- `multi_page_only` is for elements outside the flow; `last` elements must
  end above `page.flow_bottom`; `flow_bottom` must lie on the page.

## 3. Layout rules

**Rows.** Every row is set and measured once. A row that does not fit the
rest of a page starts the next page; the first page's rows lie between the
table frame's top (plus header) and its bottom, following pages use
`following`. A row taller than page 1's table area, or than a whole following page, is
`LayoutError::Overflow { element: <table>, required: <row height>,
available: <room on that page> }`: a position is never split.

**The end of the document** is laid out as one group under the last row,
at the theme's positions with its anchors applied:

- Its elements may grow: text that needs more than the frame's `h` takes
  it (a long closing text), and what is anchored below it follows the
  text's actual bottom (as for the totals in M5). An element with nothing
  to show takes no room.
- The group moves **down** if the last row reaches into it, and **up**
  (never above the last row) if it reaches below `page.flow_bottom`. With
  fixed positions (LayArt) it keeps M5's places whenever it can; with
  anchors (Classic, Modern) it follows the rows directly.
- If it does not fit, the last row moves with it to a new page, so the
  totals are not alone there (when the page keeps at least one row);
  otherwise it goes onto a page of its own. If it does not fit even that,
  it is `Overflow` naming its lowest element, with the group's height and
  the room on an empty page.

**Flexible space between rows** (`row_gap_min` ≤ `row_gap` ≤ `row_gap_max`,
both default `row_gap`, so a theme without them keeps a fixed gap). Rows
are first placed with `row_gap`; then, never changing the order, splitting
a row or touching its content:

1. *Squeeze*: if the end of the document does not fit under the last row,
   the gaps on that page shrink, down to `row_gap_min`, to the largest gap
   (integer µm, binary search) with which it fits. Only if even
   `row_gap_min` is not enough does the last position move along with the
   end group to the next page.
2. *Stretch*: on every page the table continues from (not the last one),
   the gaps grow evenly, up to `row_gap_max`, so the rows end closer to the
   table's bottom instead of leaving a gap above the page break.

The last page keeps `row_gap` (or the squeezed gap). LayArt uses 1.75 /
3.5 / 5.25 mm (0.5×/1×/1.5×), Classic and Modern 1.1 / 2.2 / 3.3 mm.

**Page subtotals** (2026-12-22). If the theme sets `subtotal`, a page the
table continues from ends with the running total of its last position, and
keeps room for it (`gap` + `height`) when rows are placed and spread. If it sets
`carried_forward`, the first row of a following page has the same amount
above it. The amounts are the `running_total` the document supplies with each
position; nothing is summed. A page without a following page with rows has no
subtotal: the totals block follows. When the last position moves to a new
page with the end group and the subtotal does not fit under the rows that
stay, more rows move along.

**A single position** (or a first position) that fits page 1 but leaves no
room for the end of the document stays on page 1; the end group continues
on page 2 (following-page elements, no table header since no rows follow).
The last-position rule never moves the *only* row of a page, so page 1 never
shows an empty table. A first position taller than page 1's whole table area
is `LayoutError::Overflow` naming the table (required height, room on page
1) instead of an empty table on page 1 and the row on page 2.

**Pages** are painted in the theme's element order: elements of that page
(`first`/`following`/`all`, `multi_page_only` when there are several pages,
page numbers filled in), the table's header and rows, and on the last page
the end group. Anchors of elements outside the flow are geometric (frame
bottoms), so their positions do not depend on the page count; an element
hidden by `multi_page_only` keeps its place for anchors.

**The table below a growing introduction.** When the table is anchored
below an element, page 1's rows start below that element's *content*
(which may then grow beyond its own frame) and the table keeps its bottom
edge. Classic and Modern use this for the introductory text.

**Fixed elements** (outside the flow) never grow: overflow is still an
error with the element and both sizes, as in M5.

**Determinism (G2).** Fonts and images are numbered in the order the pages
first use them, independent of how often the end group was tried; golden
dumps of every demo × theme (24 files) are compared on all three CI
platforms.

## 4. Themes

### 4.1 LayArt: following pages

Page 1 is exactly M5 (positions from `layout.xml`, golden files unchanged).
The totals, closing text and signature are the end of the document; the
signature now follows the closing text (`anchor`, gap 0) so that a longer
closing text can no longer run into it, which changes nothing for texts
that fit as before.

Following pages (new, for review): the LayArt logo (with cursor), fold and
punch marks, a heading line "Rechnung Nr.: … / Ort, Datum" with the heading
rule at 44 mm, the column rules from 44 to 210 mm, the table continuing at
47 mm (to 211 mm, as on page 1), and the footer. No sidebar, return line or
recipient. "Seite x von n" in the footer style, right-aligned above the
footer rule (262.6 mm), on every page, only for documents of more than one
page. `flow_bottom` 262 mm.

Demo results: `domestic`, `international`, `long-texts` (the closing text
grows) and `single-position` on one page; `twelve-positions` and
`mixed-tax` on two (six VAT rows with exemption reasons are taller than
LayArt's totals area: the end group moves up, and the last position goes
along to page 2); `many-positions` four pages, `sixty-positions` six.

| Pages | domestic | international | long-texts | many-positions | mixed-tax | single | twelve | sixty |
|---|---|---|---|---|---|---|---|---|
| LayArt | 1 | 1 | 1 | 4 | 2 | 1 | 2 | 6 |
| Classic | 1 | 1 | 2 | 3 | 1 | 1 | 2 | 4 |
| Modern | 1 | 1 | 2 | 3 | 2 | 1 | 2 | 4 (5 with page subtotals) |

### 4.2 Classic (bundled, generic)

`themes/classic/`: a DIN 5008 letter (form B) with sensible defaults of its
own, independent of LayArt's sizes. Sender name and a placeholder logo on
every page; return line and window address; an information block
(number, date, service period, due date, references, the customer's VAT
ID; empty rows hidden); title; introduction (grows, pushes the table);
positions table with a tinted, repeated header (Pos., description with
service and details below, quantity, unit, unit price, VAT rate, amount);
totals under the last row (net, adjustments, every supplied VAT row with
its taxable amount and exemption reason, gross, paid, due); closing text,
additional text and payment information (terms, instructions, account
holder, IBAN, BIC) below; a four-column footer and "Seite x von n" on every
page of multi-page invoices. Source Sans 3 (SIL OFL 1.1, files and licence
in `fonts/`).

### 4.3 Modern (bundled alternative)

`themes/modern/`: the same content as Classic in another look: a teal band
with the sender's name, a large title, the details in two columns, a
tinted header row and totals panel. Lato (SIL OFL 1.1, in `fonts/`).

Both bundled themes: no warnings when loaded, every demo lays out.

## 5. Acceptance (roadmap M6)

| Criterion | Where |
|---|---|
| 1, 12 and 60 positions paginate as specified; no position split; positions in order; header repeated; end of document on the last page; page numbers correct | `composer-core/tests/pagination.rs` (every demo × theme), `layart.rs` |
| Every page passes StrictPDF | `composer-pdf/tests/pages.rs`: all 24 demo × theme PDFs `Compliant`, page count, text extraction, two runs byte-identical, two multi-page golden PDFs |
| Overflow of fixed elements is still an error with element name and sizes | `pagination.rs`: fixed element, row taller than a page, end taller than a page |
| Golden display-list dumps for all demo × theme, identical on all three OSes (G2) | `composer-core/tests/expected/pages/*.txt` (CI matrix) |
| Preview = PDF on every page | `invoicecomposer/tests/pdf_vs_preview.rs` (three multi-page invoices, every page) |
| Theme rules | `pagination.rs`: `pages`, anchors, page numbers in the flow, `flow_bottom`, `multi_page_only` |

`cargo run -p invoicecomposer --example compose -- THEME DOC.json OUT.pdf
--preview OUT.ppm` writes one preview per page (`OUT-p1.ppm`, …). Fuzzing
seeds now include every bundled theme and SVG.

## 6. Questions for the review (answered in §7)

1. **LayArt following pages** (§4.1): logo, short heading line, column
   rules, footer, no sidebar; page number above the footer rule on the
   right, only on multi-page invoices. Keep, or another arrangement?
2. **Last position goes along with the totals** (§3) so that a page never
   holds only the totals. Keep?
3. **LayArt with very tall totals** (`mixed-tax`): the end group moves up
   into the table area (the column rules run behind the grey totals
   block). Acceptable, or should LayArt rather move the totals to the next
   page in that case?
4. **GUI framework**: egui (`M6_GUI_FRAMEWORK.md`).

## 7. Review decisions (Jonny, 2026-12-18)

1. **LayArt following pages** (§4.1) accepted as proposed.
2. **Last position goes along with the totals** kept, with better packing:
   flexible space between rows (`row_gap_min`/`row_gap_max`, §3) first
   squeezes the last page so the totals fit, and stretches pages the table
   continues from. Order, content and rows are never changed or split;
   integer µm arithmetic; the theme controls the range, a fixed gap is the
   default.
3. **LayArt tall totals** (`mixed-tax`, six VAT rows) accepted: the grey
   totals block is drawn after the column rules (element order), so its
   background masks them.
4. **GUI framework: egui/eframe** accepted; the version is pinned in
   `composer-studio` and GUI dependencies stay inside that crate.
5. **Single position plus totals that do not fit one page**: the position
   stays on page 1, the totals continue on page 2; never a page 1 with an
   empty table. A first position taller than page 1's table area is an
   overflow error (§3). Tests: `pagination.rs`
   `a_single_position_keeps_page_one_and_the_totals_continue`,
   `page_one_never_has_an_empty_table`.
6. **Carried-forward subtotal ("Übertrag")**: not in M6 (built this way on
   2026-12-22, §3). Possible later
   model: InvoiceTool supplies a pre-calculated carry-forward amount per
   position (a display string), and the composer only shows the one of the
   last position before each page break; the composer still never sums.

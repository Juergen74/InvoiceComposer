# InvoiceComposer — Integration with InvoiceTool

Status: **current** since 2026-12-22, when the split between data and design
was redrawn with Jonny (`M0_REVIEW_DECISIONS.md` §5). It replaces the
integration model of M1.

## 1. Who owns what

**InvoiceTool owns everything that can be read on the page. A theme owns how
it looks.** InvoiceComposer puts the two together.

| Question | Owner |
|---|---|
| Amounts, VAT groups, totals, running totals, rounding | InvoiceTool |
| How a value is written: `1.234,56 €`, `18.12.2026`, `19 %`, `Std.` | InvoiceTool |
| Every word: title, labels, table headings, "Zwischensumme", "Seite {page} von {pages}" | InvoiceTool |
| Whether something is printed (e.g. the VAT ID, a delivery address) | InvoiceTool sends it or leaves it out |
| The seller's logo and side image | InvoiceTool |
| CII XML, its validation (StrictInvoice), PDF validation (StrictPDF), publishing | InvoiceTool |
| Where something is printed, its font, size, colour, lines, decoration | Theme |
| Which label names appear, in capitals or not, followed by a colon or not | Theme |
| Digit groups of the invoice number (`26 12 0007`) | Theme |
| Subtotal at the foot of a page, amount carried forward on the next, both or none | Theme |
| Page breaks, page numbers | InvoiceComposer |
| PDF/A-3b, embedding the XML it is given | InvoiceComposer |

InvoiceComposer never calculates, rounds, formats or translates. A theme is
free of language: the same theme prints a German, English or French invoice.

## 2. The boundary

```
 InvoiceTool                                │  InvoiceComposer
 ───────────                                │  ───────────────
 finalized invoice                          │
   ├─► print document  ─────────────────────┼──► PrintDocument (v1)
   └─► CII XML ─► StrictInvoice  ───────────┼──► AssociatedFile
 chosen theme ─► folder  ───────────────────┼──► Theme::load(folder)
                                            │        ▼
 Vec<u8> PDF  ◄─────────────────────────────┼──── compose_pdf(...)
 StrictPDF, publish                         │
```

Both outputs come from **one** finalized invoice in InvoiceTool, so the XML
and the printed page cannot differ. InvoiceTool depends on the
`invoicecomposer` crate only; InvoiceComposer knows nothing of InvoiceTool.

## 3. Changing the contract

There is one version of the print document and one of the theme format, both
1. As long as InvoiceTool is the only user, a breaking change is made in both
projects together and needs no transition (Jonny, 2026-12-22). Structs are
`#[non_exhaustive]`, so a new optional field breaks nobody.

## 4. The print document

`invoicecomposer::PrintDocument`; JSON header `"model":
"invoicecomposer-print", "model_version": 1`. The Rust documentation of
`model::v1` describes every field; `demo/*.json` are complete examples.

### 4.1 Content

| Field | Content |
|---|---|
| `language` | BCP 47 tag. Written to the PDF metadata; it selects nothing |
| `title` | `Rechnung`, `Gutschrift`, … |
| `labels` | Label name → text (§4.2) |
| `issuer`, `recipient` | `name`, `contact_person`, `address` (`lines`, `postal_code`, `city`, `country`), `contacts`, `tax_number`, `vat_id`, `bank`, `extra_lines` |
| `delivery` | Optional: a delivery address to print |
| `info` | `number` (empty for a draft without one), `date`, and optionally `service`, `due_date`, `place`, `buyer_reference`, `order_reference` |
| `positions` | `number`, `description` (runs, some bold), `details`, `service`, `quantity`, `unit`, `unit_price`, `vat_rate`, `net_amount`, `running_total` |
| `totals` | The rows of the totals block in printing order, each with `role`, `label`, `amount` and an optional `note` (§4.3) |
| `payment` | `terms`, `instructions` |
| `texts` | `introduction`, `closing`, `additional` |
| `images` | `logo`, `side_image` (§4.4) |

All values are **finished text**. `net_amount` is `"1.200,00 €"`, not a
number. What is not a string is not a value: a JSON number is an error.

`country` is set only if the country is to be printed.

### 4.2 Labels

The names are a fixed list (`Label::ALL`), so that a typing error is found
when the document or the theme is read:

`invoice_number`, `invoice_number_short`, `date`, `service`, `due_date`,
`buyer_reference`, `order_reference`, `customer_vat_id`, `delivery_address`,
`col_number`, `col_description`, `col_quantity`, `col_unit`,
`col_unit_price`, `col_vat`, `col_amount`, `unit_price_prefix`, `subtotal`,
`carried_forward`, `payment_terms`, `payment_instructions`,
`account_holder`, `iban`, `bic`, `phone`, `fax`, `email`, `website`,
`tax_number`, `vat_id`, `page`.

`page` contains `{page}` and `{pages}`: the only text InvoiceComposer fills
in, because only it knows the numbers.

InvoiceTool sends all of them. A theme uses those it wants
(`Theme::labels`). If one it uses is missing, layout fails with
`LayoutError::MissingLabels` naming all that are missing, rather than print
an invoice with a gap.

### 4.3 Totals and page subtotals

| `role` | Rows | Example |
|---|---|---|
| `net` | exactly one | `Summe netto` |
| `adjustment` | any number | a discount |
| `vat` | any number | `zzgl. 19 % USt. auf 1.818,40 €`; `note`: the reason for an exemption |
| `gross` | exactly one | `Rechnungsbetrag` |
| `paid`, `due` | at most one each | `Zu zahlen` |

The role tells the theme how to style a row. InvoiceTool decides which VAT
groups exist, exactly as in the CII XML. Every supplied row is printed; a
theme without a place for one is an error (`LayoutError::NotShown`), so an
invoice never silently loses an amount.

`running_total` is the net sum of the positions up to and including this
one. InvoiceTool sends it with **every** position, because it cannot know
where a page ends. InvoiceComposer prints the one of the last position on a
page, with the labels `subtotal` and `carried_forward`, if the theme asks
for it.

### 4.4 Images

`{"svg": "<svg …>"}` or `{"png": "<base64>"}`, at most 4 MiB each. SVG must be
within the subset of `M5_LAYOUT_ENGINE.md` §2.4; text must be converted to
outlines. `check_image` answers whether an image can be printed at the moment
the user picks it. A theme gives an image its place, size and alignment, and
prints nothing if there is none.

### 4.5 What is checked

`validate_document` (called by every entry point) checks what printing needs:
sizes and lengths, no control characters, one net and one gross row, amounts
that are not blank, the placeholders of the `page` label. It does **not**
check that amounts add up: they are text here. That is InvoiceTool's and
StrictInvoice's job.

## 5. The XML attachment

The XML is not part of the print document, so that previews work without it.
It is passed to the PDF step:

```rust
let mut options = PdfOptions::default();
options.attachment = Some(AssociatedFile::factur_x(xml, modified));
options.xmp_extension = Some(XmpExtension::FacturX { … });
let pdf = invoicecomposer::compose_pdf(&document, &theme, &options)?;
```

| Step | Owner |
|---|---|
| Generate and validate the CII XML | InvoiceTool, StrictInvoice |
| File name, MIME type, relationship, Factur-X XMP values, dates | InvoiceTool passes them in typed form |
| Embedded file, `/AF`, name tree, XMP extension schema | InvoiceComposer |
| Validate the resulting PDF/A-3b | StrictPDF, called by InvoiceTool; InvoiceComposer does it in its tests |

InvoiceComposer does not read the XML, and does not compare it with the page.

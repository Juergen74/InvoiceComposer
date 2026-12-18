# InvoiceComposer — Integration with InvoiceTool

Status: **M0 accepted with corrections** (2026-12-18, see `M0_REVIEW_DECISIONS.md`).
Basis: read-only inspection of InvoiceTool at commit `6ab7519` (v0.9.16),
StrictPDF and StrictInvoice at `v1.0.0`. File references below point into
InvoiceTool.

## 1. Principles

1. InvoiceComposer defines a **dedicated, versioned integration model**
   (`InvoiceDocument`, version 1). It is not a copy of InvoiceTool's structs.
2. InvoiceTool owns an **adapter** (`invoice_tool::composer_adapter`, future)
   that maps its domain objects + calculated totals onto that model. All
   knowledge of InvoiceTool internals lives in the adapter, on InvoiceTool's side.
3. The model contains **finished display values**: every amount, rate and
   total is calculated **and rounded** by InvoiceTool before it crosses the
   boundary. InvoiceComposer formats, never computes and never rounds
   (contract in §4.3).
4. The model is **plain data**: no references to GUI, storage, file paths of
   the data directory, or InvoiceTool types. It is serialisable to JSON so the
   designer can load real invoices and so integration tests can use fixtures.
5. Presentation decisions that depend on business rules (e.g. "print the VAT
   ID?") are taken by InvoiceTool, which then simply omits the value.

## 2. Analysis of InvoiceTool's current data model

### 2.1 Where the data lives

| Concept | InvoiceTool type | File |
|---|---|---|
| Issuer / company settings | `AppSettings` (+ persisted `SettingsData`) | `src/app.rs:50`, `src/storage.rs:26` |
| Issuer at issue time | `SellerSnapshot` (subset of `AppSettings`) | `src/invoice.rs:202` |
| Customer | `Customer` | `src/customer.rs:13` |
| Recipient at issue time | `CustomerSnapshot` | `src/invoice.rs:171` |
| Postal / electronic address | `PostalAddress`, `ElectronicAddress` | `src/e_invoice.rs:6,76` |
| Invoice | `Invoice` (private fields + getters) | `src/invoice.rs:301` |
| Position | `InvoicePosition` (+ `FormattedTextRun`, `ServicePeriod`) | `src/invoice.rs:17,24`, `src/e_invoice.rs:186` |
| Type / tax category codes | `InvoiceType` (380/381/384/other), `TaxCategory` (S/Z/E/O/AE/other) | `src/e_invoice.rs:82,134` |
| Totals | `calculation::InvoiceTotals`, `Invoice::subtotal/vat_totals_by_rate/total` | `src/calculation.rs:33`, `src/invoice.rs:661` |
| Layout (positions, fonts, sizes) | `Layout`, `ElementLayout`, `TableLayout`, `TotalsStyle`, `FooterLayout` | `src/layout.rs`, `resources/layout.xml` |
| Rendering | `LopdfRenderer` (`PdfRenderer` trait), `PdfA3Renderer`, `FacturXRenderer` | `src/pdf_renderer.rs`, `src/pdfa.rs`, `src/facturx.rs` |
| Preview | PDFium rasterisation of a generated PDF | `src/pdf_preview.rs` |

### 2.2 What already exists and maps directly

| Requirement | InvoiceTool source | Notes |
|---|---|---|
| Company name | `SellerSnapshot.company` / `AppSettings.company` | |
| Contact person | `.contact_person` | |
| Address | `.structured_address: Option<PostalAddress>` | legacy multiline `address` fallback must be handled by the adapter |
| Telephone, fax, e-mail, website | `.telephone/.fax/.email/.website` | |
| Tax number, VAT ID | `.tax_number`, `.vat_id` | `print_*_on_pdf` flags decide inclusion (adapter) |
| Bank details | `.bank_name/.account_holder/.iban/.bic` | single bank account |
| Electronic address | `.electronic_address` | XML only today, optional on PDF |
| Customer name, contact person, address | `CustomerSnapshot` / `Customer` | snapshot for issued, record for drafts |
| Customer phone, e-mail, VAT ID | `CustomerSnapshot.telephone/.email/.vat_id` | not printed today |
| Invoice number | `Invoice::number()` (`YYMMNNNN`) | display grouping "YY MM NNNN" is done in the renderer today → becomes a theme format option |
| Invoice date | `Invoice::date()` | |
| Due date | `Invoice::due_date()` | not printed today |
| Currency | `Invoice::currency_code()` | renderer hard-codes "€" today |
| Payment terms | `Invoice::payment_terms()` (copied from settings) | |
| Introductory / closing text | `introductory_text()`, `closing_text()` | intro text is stored but not rendered today |
| Buyer reference, order reference | `buyer_reference()`, `order_reference()` | not printed today |
| Delivery address | `delivery_address()` | not printed today |
| Position description incl. bold runs | `description`, `description_runs` | |
| Additional description | `details: Option<String>` | explicit newlines preserved |
| Service date / period per position | `service_period` | |
| Quantity, unit, unit code | `quantity`, `unit`, `unit_code` | |
| Unit price (net) | `unit_price_net` | |
| VAT rate, tax category, exemption reason | `vat_rate`, `tax_category`, `tax_exemption_reason` | |
| Net subtotal, VAT by rate, gross | `calculation::calculate_totals` | |
| Embedded XML | `cii_export::export_cii_xml(&Invoice)` | validated by StrictInvoice before embedding |

### 2.3 Gaps: requirement without an InvoiceTool source

| Requirement | Status in InvoiceTool | Proposed handling |
|---|---|---|
| Position number (printed) | Positions have UUID `id`, no display number | Adapter numbers 1..n; model field `number: String` so other schemes are possible |
| Position net amount | Computed in the renderer (`net_amount()`), not stored | Adapter computes with `calculation::net_amount_per_position` and rounds it to currency precision with InvoiceTool's rule (`round_currency`) before handing it over |
| VAT breakdown per category and rate | `vat_by_rate` groups by rate only and returns rate → VAT; taxable base per group and the tax category are not exposed | Adapter supplies one entry per (tax category, rate) with category, exemption reason, rounded taxable base and rounded VAT (calculation helper needed in InvoiceTool) |
| Service/delivery date at invoice level | Only per position; `latest_supply_date()` derives one | Adapter passes `service_date` or `service_period` explicitly |
| Discounts / surcharges | Not modelled (CII export writes none) | Model has optional `adjustments`; adapter sends none for now |
| Amount already paid / outstanding | Only `paid: bool`; no amounts | Model has optional `paid_amount`, `amount_due`; adapter sends `amount_due = gross` or omits |
| Document title text | Template artwork contains "Rechnung"; type code 380/381/384 exists | Adapter sends `title` from type (+ language); the theme only styles it (decided, Q3) |
| Payment reminder ("Mahnung") | Not an InvoiceTool document type | Model allows `DocumentKind::PaymentReminder`; not used until InvoiceTool supports it |
| Document language | Only UI `language`; PDF labels hard-coded German | Model carries `language`; v1 adapter sends `de` |
| Labels ("Zwischensumme", "IBAN", "MwSt.") | Hard-coded in `pdf_renderer.rs` | Move to theme labels per language |
| Unit display mapping ("Stunden" → "Std.") | `display_unit` in the renderer | Theme `formats.units` table |
| Currency formatting | `format_german_currency` hard-codes `1.234,56 €` | Theme format per language + model currency code |
| Logo, colours, fonts | Template PDF + `layout.xml` | Theme |
| Customer number | Not present (UUID only) | Optional `custom_fields` |
| Several bank accounts, payment QR code (GiroCode) | Not present | Model allows a list of bank accounts; QR code is a later feature (decided, Q-I4) |
| Custom fields | Not present | `custom_fields: Vec<CustomField>` (key, label, value) |

### 2.4 Business logic currently inside InvoiceTool's renderer

These must stay in InvoiceTool (moved into the adapter), because
InvoiceComposer must not calculate:

- `invoice.positions()[i].net_amount()` and `invoice.vat_totals_by_rate()` are
  called during rendering (`pdf_renderer.rs` `render_positions`, `render_totals`).
- Choice of snapshot vs live customer/settings (`render()` start), including
  the error "issued invoice is missing its recipient snapshot".
- `print_vat_id_on_pdf` / `print_tax_number_on_pdf` decisions.
- `"DRAFT"` number placeholder for drafts.
- Issuer city derived from the postal-code/city line (`issuer_city`) for
  "Ort, Datum".

And these are presentation and move to InvoiceComposer/theme: label texts,
number/date/currency formatting, unit abbreviations, invoice-number grouping,
recipient address line rules (German addresses omit the country), footer
column distribution, totals block appearance.

## 3. The integration boundary

```
 InvoiceTool                                │  InvoiceComposer
 ───────────                                │  ───────────────
 Invoice, Customer(Snapshot),               │
 AppSettings/SellerSnapshot,                │
 calculation::calculate_totals              │
            │                               │
            ▼                               │
 composer_adapter::to_document(...)  ───────┼──► invoicecomposer::InvoiceDocument (v1)
 cii_export + StrictInvoice  ─► XML  ───────┼──► AssociatedFile
 theme selection (settings) ─► path  ───────┼──► Theme::load(path)
                                            │        │
                                            │        ▼
 Vec<u8> PDF  ◄─────────────────────────────┼──── compose_pdf(...)
 StrictPDF, publish                         │
```

Dependency direction: InvoiceTool → `invoicecomposer` only. InvoiceComposer
never imports InvoiceTool, egui, or InvoiceTool's storage.

## 4. Proposed integration model (v1)

### 4.1 Versioning

- Rust module `invoicecomposer::model::v1`; the facade re-exports the current
  version. Breaking changes create `v2`; v1 stays accepted (converted) for at
  least one release, so InvoiceTool can upgrade on its own schedule.
- The JSON form has `"model": "invoicecomposer-invoice", "model_version": 1`.
- Structs are `#[non_exhaustive]` and built through constructors/builders, so
  adding optional fields is not a breaking change for InvoiceTool's adapter.

### 4.2 Sketch

```rust
pub struct InvoiceDocument {
    pub kind: DocumentKind,            // Invoice | CreditNote | CorrectedInvoice | PaymentReminder (later)
    pub language: LanguageTag,         // "de", "en" – selects theme labels and formats
    pub title: String,                 // "Rechnung", "Gutschrift", … (supplied by InvoiceTool)
    pub issuer: Party,
    pub recipient: Party,
    pub info: InvoiceInfo,
    pub positions: Vec<Position>,
    pub totals: Totals,
    pub payment: Payment,
    pub texts: Texts,
    pub footer: Vec<FooterEntry>,      // optional extra lines beyond the issuer data
    pub custom_fields: Vec<CustomField>,
    pub status: RenderStatus,          // Final | Draft (enables a theme "draft" marker)
}

pub struct Party {
    pub name: String,
    pub contact_person: Option<String>,
    pub address: Address,
    pub contacts: Contacts,            // phone, fax, email, website: Option<String>
    pub tax_ids: Vec<TaxId>,           // kind: VatId | TaxNumber | Other(label) ; value
    pub bank_accounts: Vec<BankAccount>, // bank_name, account_holder, iban, bic
    pub extra_lines: Vec<String>,      // "additional recipient information", c/o, department
}

pub struct Address {
    pub lines: Vec<String>,            // street line(s), address addition — already composed
    pub postal_code: String,
    pub city: String,
    pub country_code: Option<String>,  // ISO 3166-1 alpha-2
    pub country_name: Option<String>,  // printed name, if it is to be printed
}

pub struct InvoiceInfo {
    pub number: String,                // "26120007" or "DRAFT"
    pub date: Date,
    pub service: Option<ServiceDate>,  // Date(d) | Period(start, end)
    pub due_date: Option<Date>,
    pub currency: CurrencyCode,        // "EUR"
    pub place: Option<String>,         // "Musterstadt" for "Ort, Datum"
    pub buyer_reference: Option<String>,
    pub order_reference: Option<String>,
}

pub struct Position {
    pub number: String,                // "1"
    pub description: RichText,         // runs with bold flag
    pub details: Option<String>,       // additional description, newlines kept
    pub service: Option<ServiceDate>,
    pub quantity: Decimal,
    pub unit: String,                  // as entered; theme may abbreviate
    pub unit_price: Decimal,           // net
    pub vat_rate: Decimal,             // percent, e.g. "19"
    pub tax_category: Option<TaxCategory>,     // preserved from InvoiceTool, never inferred
    pub tax_exemption_reason: Option<String>,  // preserved from InvoiceTool
    pub net_amount: Decimal,           // calculated and rounded by InvoiceTool
}

/// UNTDID 5305 tax category code, as InvoiceTool's `e_invoice::TaxCategory`.
/// Unknown codes are preserved, never mapped to a known one.
pub enum TaxCategory {
    StandardRated,    // S
    ZeroRated,        // Z
    Exempt,           // E
    NotSubjectToTax,  // O
    ReverseCharge,    // AE
    Other(String),    // any other code, kept verbatim
}

pub struct Totals {
    pub net_total: Decimal,
    pub adjustments: Vec<Adjustment>,  // label, amount (signed), optional vat_rate + tax_category – optional
    pub vat: Vec<VatLine>,             // VAT breakdown, one entry per (tax_category, rate)
    pub gross_total: Decimal,
    pub paid_amount: Option<Decimal>,
    pub amount_due: Option<Decimal>,
}

pub struct VatLine {
    pub tax_category: Option<TaxCategory>,     // where applicable; None only if InvoiceTool has none
    pub rate: Decimal,                         // percent
    pub taxable_amount: Decimal,               // rounded, from InvoiceTool
    pub vat_amount: Decimal,                   // rounded, from InvoiceTool
    pub exemption_reason: Option<String>,      // e.g. reverse charge / exemption text for this group
}

pub struct Payment {
    pub terms: Option<String>,         // "Zahlbar innerhalb von 14 Tagen …"
    pub instructions: Option<String>,  // free text, e.g. "Bitte Rechnungsnummer angeben"
    pub means_code: Option<String>,    // informational (UNTDID 4461), not interpreted
}

pub struct Texts {
    pub introduction: Option<RichText>,
    pub closing: Option<RichText>,
    pub additional: Option<RichText>,
}

pub struct CustomField { pub key: String, pub label: String, pub value: String }
```

The XML attachment is **not** part of `InvoiceDocument` (the document must be
renderable for previews without it); it is passed to the PDF step:

```rust
let pdf = invoicecomposer::compose_pdf(&doc, &theme, &PdfOptions {
    attachment: Some(AssociatedFile::factur_x(xml_bytes, modified_utc)),
    xmp_extension: Some(XmpExtension::FacturX { document_type: Invoice, version: "1.0".into(),
                                                conformance_level: "EN 16931".into() }),
    metadata: DocumentMetadata { title, author, subject, creation_date, … },
    ..Default::default()
})?;
```

### 4.3 Calculation contract and the `Decimal` boundary type

**Contract.** InvoiceTool supplies **final, already calculated and already
rounded display amounts**: position net amounts, net total, every VAT
breakdown entry (taxable amount and VAT amount), adjustments, gross total, paid
amount and amount due. It also decides the display precision of quantities and
unit prices. Which VAT rows exist, and with which tax category, is InvoiceTool's
decision. InvoiceComposer **never performs monetary arithmetic and never
rounds**: it does not add, subtract, multiply, compare totals, derive missing
values, or reduce the number of decimals of any value. It only formats the
digits it receives (decimal and grouping separators, currency symbol, sign
placement). If printed line amounts do not add up to a printed total because of
InvoiceTool's rounding policy, that is InvoiceTool's documented behaviour, not
something InvoiceComposer corrects or checks.

**Type.** `invoicecomposer::Decimal` is a validated, canonical decimal string
(`-?[0-9]+(\.[0-9]+)?`) with **no arithmetic operations and no rounding
function**. InvoiceTool converts its rounded `rust_decimal::Decimal` with
`to_string()`; InvoiceComposer can only format it. Effects:

- "InvoiceComposer never calculates or rounds invoice values" is a property of
  the type system, not a review rule.
- No floating point for money anywhere (the layout uses `f32` only for
  geometry).
- InvoiceComposer does not need `rust_decimal`.

Amounts are printed at exactly the scale they arrive with. A theme format that
would need fewer decimals than a value has (that would be rounding) is a
`DocumentError`; padding with trailing zeros to a theme's minimum scale is
allowed because it does not change the value.

**VAT grouping is a business decision, not a layout decision.** InvoiceTool
groups the VAT breakdown by (tax category, rate) exactly as in its CII export,
decides which groups belong in the document, and supplies the finished rows.
InvoiceComposer renders the supplied rows in the supplied order; it never
combines, splits, omits, reorders or recomputes VAT groups, and a theme cannot
filter them (a theme only styles the rows).

**Tax categories** are passed through unchanged, as on InvoiceTool's positions
(`InvoicePosition::tax_category`, never inferred from the rate, see InvoiceTool
`docs/e_invoice_data_model.md`). InvoiceComposer uses them only for
presentation: a theme can show a category-specific label or note (e.g. a
reverse-charge note, "steuerfrei") per position or per VAT breakdown entry. It
never derives a category from a rate or a rate from a category.

### 4.4 Validation of the model

InvoiceComposer checks only what it needs to render safely and consistently:
known model version, non-empty number/date, currency code shape, decimal
syntax, consistent VAT breakdown (no duplicate (tax category, rate) entries), text length limits
(hostile-input protection). It does **not** check that amounts add up — that is
InvoiceTool's and StrictInvoice's job.

## 5. Mapping

### 5.1 Issuer (`SellerSnapshot` for issued invoices, `AppSettings` for drafts)

| Model | Source | Rule |
|---|---|---|
| `issuer.name` | `company` | |
| `issuer.contact_person` | `contact_person` | empty → None |
| `issuer.address.lines` | `structured_address.street_line()`, `address_addition` | fallback: legacy `address` parsed as today (`legacy_issuer_address_parts`) |
| `issuer.address.postal_code/city/country_code` | `structured_address` | |
| `issuer.contacts.*` | `telephone`, `fax`, `email`, `website` | empty → None |
| `issuer.tax_ids` | `tax_number`, `vat_id` | included only if `print_tax_number_on_pdf` / `print_vat_id_on_pdf` |
| `issuer.bank_accounts[0]` | `bank_name`, `account_holder`, `iban`, `bic` | omitted if all empty |
| `info.place` | city of `structured_address` | as `issuer_city` today |

### 5.2 Recipient (`CustomerSnapshot` for issued, `Customer` for drafts)

| Model | Source | Rule |
|---|---|---|
| `recipient.name` | `name` | |
| `recipient.contact_person` | `contact_person` | printed as today ("c/o …" or plain line: theme decides) |
| `recipient.address.*` | `address: PostalAddress` | `country_name` set only for foreign addresses (today: German addresses omit country) |
| `recipient.contacts` | `telephone`, `email` | optional; not printed by the default theme |
| `recipient.tax_ids` | `vat_id` | e.g. needed for reverse charge invoices |
| `recipient.extra_lines` | — | future (department, customer number) |

### 5.3 Invoice information

| Model | Source |
|---|---|
| `kind` | `invoice_type()`: 380 → Invoice, 381 → CreditNote, 384 → CorrectedInvoice, other → Invoice + `title` |
| `title` | Adapter: from `kind` + language ("Rechnung", "Gutschrift", "Rechnungskorrektur") |
| `info.number` | `number()` or `"DRAFT"`; `status = Draft` |
| `info.date` | `date()` |
| `info.service` | `latest_supply_date()` or common period across positions (adapter rule) |
| `info.due_date` | `due_date()` |
| `info.currency` | `currency_code()` |
| `info.buyer_reference`, `order_reference` | same-named getters |
| `payment.terms` | `payment_terms()` |
| `payment.means_code` | `payment_means_code()` |
| `texts.introduction/closing` | `introductory_text()`, `closing_text()` (plain → single run) |

### 5.4 Positions

| Model | Source |
|---|---|
| `number` | index + 1 |
| `description` | `description` + `description_runs` → `RichText` |
| `details` | `details` |
| `service` | `service_period` (start only → Date, start+end → Period) |
| `quantity` | `quantity.normalize().to_string()` |
| `unit` | `unit` (theme abbreviates) |
| `unit_price` | `unit_price_net` |
| `vat_rate` | `vat_rate.normalize()` |
| `tax_category` | `tax_category` (code preserved, `Other(code)` kept verbatim, never inferred) |
| `tax_exemption_reason` | `tax_exemption_reason` |
| `net_amount` | `round_currency(calculation::net_amount_per_position(..))` — rounded by InvoiceTool |

### 5.5 Totals

| Model | Source |
|---|---|
| `net_total` | `round_currency(calculate_totals().net_subtotal)` |
| `vat[]` | One entry per (tax category, rate) from a new InvoiceTool helper next to `calculate_totals` (today it groups by rate only): category, rate, rounded taxable amount, rounded VAT amount, exemption reason. **The grouping must match InvoiceTool's CII export**, so the XML and the PDF never show differently grouped VAT. Which groups belong in the document (e.g. zero-rate or reverse-charge groups) is InvoiceTool's decision; today's PDF shows non-zero rates only |
| `gross_total` | `calculate_totals().gross_total` |
| `adjustments` | none (not modelled yet) |
| `paid_amount` / `amount_due` | none, or `amount_due = gross_total` |

### 5.6 Settings that are *not* mapped

`appearance`, `language` (UI), `default_*` values, `validation_package`,
`active_background_template` are InvoiceTool application settings. The last one
is replaced by a new setting "active theme" (theme folder id) in InvoiceTool.
`layout.xml` is superseded by the theme; a one-off converter from the current
`layout.xml` + template to a "Classic" theme is part of the roadmap so the
existing invoice look is preserved (minus template artwork, which has to be
recreated as theme graphics — decided, Q-I3: the existing design is recreated as a native theme, no background PDF).

## 6. JSON form of the model (designer and tests)

The model derives `serde::Serialize/Deserialize` in JSON with the version header.
Uses:

- Demonstration data shipped with InvoiceComposer (`demo/*.json`): domestic,
  international, many positions (multi-page), multiple VAT rates, long texts.
- InvoiceTool can export "current invoice as composer JSON" so the designer
  previews a theme with real data. This is a file the user creates on purpose;
  there is no live coupling and no shared data directory.
- Integration tests in InvoiceTool compare the adapter output with committed
  JSON fixtures, which catches accidental mapping changes.

## 7. XML attachment integration

| Step | Owner |
|---|---|
| Generate CII XML from issued snapshots | InvoiceTool (`cii_export.rs`) |
| Validate XML (EN 16931 profile, package loaded by user) | InvoiceTool via StrictInvoice |
| Decide file name, MIME type, relationship, Factur-X XMP values | InvoiceTool (passes them in typed form) |
| Write embedded file stream, Filespec, `/AF`, `EmbeddedFiles` name tree, XMP extension schema + `fx:` properties | InvoiceComposer |
| Validate the resulting PDF/A-3b | StrictPDF (InvoiceTool for exports; InvoiceComposer in tests) |
| Optional structural self-check (XML extracted == XML given, one filespec, XMP consistent) | InvoiceTool keeps `verify_facturx` as an independent check (decided, Q10) |

Values used today (InvoiceTool `docs/facturx_hybrid.md`): `factur-x.xml`,
`text/xml`, `/AFRelationship /Alternative`, schema URI
`urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#`, prefix `fx`,
`DocumentType INVOICE`, `Version 1.0`, `ConformanceLevel EN 16931`. These are
passed in, so InvoiceComposer does not hard-code the e-invoice profile; it does
own the correct *form* of the extension schema description.

The embedded file stream: uncompressed (as today, for maximum tool
compatibility; open to change), `/Params << /Size n /ModDate … >>`, modification
date supplied by InvoiceTool for determinism.

## 8. Separation of responsibilities (summary)

| Question | Answer |
|---|---|
| Who computes and rounds a line total, totals and VAT breakdown? | InvoiceTool |
| Who decides a position's or VAT group's tax category? | InvoiceTool (passed through unchanged) |
| Who decides how VAT is grouped, and which groups are shown? | InvoiceTool (business decision, same grouping as its CII export; sends the finished rows) |
| Who may combine, omit or reorder VAT groups? | Nobody in InvoiceComposer: it renders exactly the supplied rows |
| Who decides the label "+ 19 % MwSt." and its position? | Theme |
| Who decides whether the VAT ID is printed? | InvoiceTool (sends or omits it) |
| Who decides where it is printed and in which font? | Theme |
| Who decides "Rechnung" vs "Gutschrift"? | InvoiceTool (`kind`, `title`) |
| Who decides how the title looks? | Theme |
| Who validates the XML? | StrictInvoice, called by InvoiceTool |
| Who validates the PDF? | StrictPDF |
| Who embeds the XML? | InvoiceComposer |
| Who publishes files and marks the invoice issued? | InvoiceTool |

## 9. Integration decisions (M0 review)

All integration questions are decided; full record in `M0_REVIEW_DECISIONS.md`.

| # | Topic | Decision |
|---|---|---|
| Q-I1 | Rounded amounts | InvoiceTool calculates and rounds all monetary values; InvoiceComposer receives final display values and never calculates, adjusts or rounds them (§4.3) |
| Q-I2 | Labels and formats | Theme language resources; InvoiceTool supplies the language |
| Q-I3 | Current template artwork | Recreated as a native theme with SVG/PNG assets; no background PDF |
| Q-I4 | Payment QR code (GiroCode) | Later; not needed for the core architecture |
| Q-I5 | Separate model crate | No; the public integration API stays in `invoicecomposer` |
| Q-I6 | VAT grouping and printed groups | InvoiceTool groups by (tax category, rate) as in its CII export, decides which groups belong in the document and supplies the finished rows; InvoiceComposer only renders them (§4.3) |

//! Integration model, version 1 (`docs/INTEGRATION.md` §4).
//!
//! Plain data: finished, already calculated and rounded display values from
//! InvoiceTool. No logic, no GUI, no storage, no InvoiceTool types.
//!
//! Every struct is `#[non_exhaustive]`: build it with its `new` function, which
//! takes the required fields, then set the public optional fields. Adding an
//! optional field is therefore not a breaking change for InvoiceTool's adapter.
//!
//! # JSON form
//!
//! The JSON form starts with `"model": "invoicecomposer-invoice"` and
//! `"model_version": 1`, followed by the fields in declaration order. Unknown
//! fields are rejected. Absent optional values and empty optional lists are
//! left out; `false` flags are left out. Values of the types in
//! [`crate::model`] (decimals, dates, codes) are JSON strings. The canonical
//! text is `serde_json`'s pretty form with two-space indentation and a final
//! newline, see [`crate::model::to_json`].

mod validate;

use serde::{Deserialize, Serialize};

pub use crate::model::value::{
    CountryCode, CurrencyCode, Date, Decimal, LanguageTag, OtherTaxCode, TaxCategory,
};
pub use validate::validate;

/// Value of the `"model"` header field.
pub const MODEL_NAME: &str = "invoicecomposer-invoice";

/// Value of the `"model_version"` header field for this module.
pub const MODEL_VERSION: u32 = 1;

/// The document InvoiceTool hands to InvoiceComposer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct InvoiceDocument {
    model: header::Model,
    model_version: header::Version,
    /// What kind of business document this is.
    pub kind: DocumentKind,
    /// Selects the theme's labels and formats, e.g. `de`, `en`.
    pub language: LanguageTag,
    /// Printed title, e.g. "Rechnung", "Gutschrift"; supplied by InvoiceTool.
    pub title: String,
    /// Draft or final; a theme may mark drafts.
    #[serde(default, skip_serializing_if = "RenderStatus::is_final")]
    pub status: RenderStatus,
    /// The seller.
    pub issuer: Party,
    /// The buyer.
    pub recipient: Party,
    /// Number, dates, currency, references.
    pub info: InvoiceInfo,
    /// The invoice lines, in printing order.
    pub positions: Vec<Position>,
    /// Final, rounded totals and the VAT breakdown.
    pub totals: Totals,
    /// Payment terms and instructions.
    #[serde(default, skip_serializing_if = "Payment::is_empty")]
    pub payment: Payment,
    /// Introductory, closing and additional text.
    #[serde(default, skip_serializing_if = "Texts::is_empty")]
    pub texts: Texts,
    /// Extra footer lines beyond the issuer data.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footer: Vec<FooterEntry>,
    /// Additional labelled values a theme can bind as `custom.<key>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_fields: Vec<CustomField>,
}

impl InvoiceDocument {
    /// A final document with no positions, payment data, texts, footer or
    /// custom fields; add those through the public fields.
    pub fn new(
        kind: DocumentKind,
        language: LanguageTag,
        title: impl Into<String>,
        issuer: Party,
        recipient: Party,
        info: InvoiceInfo,
        totals: Totals,
    ) -> Self {
        Self {
            model: header::Model,
            model_version: header::Version,
            kind,
            language,
            title: title.into(),
            status: RenderStatus::Final,
            issuer,
            recipient,
            info,
            positions: Vec::new(),
            totals,
            payment: Payment::default(),
            texts: Texts::default(),
            footer: Vec::new(),
            custom_fields: Vec::new(),
        }
    }
}

/// Kind of business document. Other simple documents may be added as variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DocumentKind {
    /// Commercial invoice (type code 380).
    Invoice,
    /// Credit note (381).
    CreditNote,
    /// Corrected invoice (384).
    CorrectedInvoice,
    /// Payment reminder; not produced by InvoiceTool yet.
    PaymentReminder,
}

/// Whether the document is final or a draft preview.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RenderStatus {
    /// An issued document.
    #[default]
    Final,
    /// A draft; the number is typically `"DRAFT"`.
    Draft,
}

impl RenderStatus {
    fn is_final(&self) -> bool {
        *self == Self::Final
    }
}

/// Issuer or recipient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Party {
    /// Company or person name.
    pub name: String,
    /// Contact person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_person: Option<String>,
    /// Postal address.
    pub address: Address,
    /// Phone, fax, e-mail, website.
    #[serde(default, skip_serializing_if = "Contacts::is_empty")]
    pub contacts: Contacts,
    /// Tax identifiers InvoiceTool decided to print.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tax_ids: Vec<TaxId>,
    /// Bank accounts, in printing order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bank_accounts: Vec<BankAccount>,
    /// Additional lines such as department or "c/o".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_lines: Vec<String>,
}

impl Party {
    /// A party with only a name and an address.
    pub fn new(name: impl Into<String>, address: Address) -> Self {
        Self {
            name: name.into(),
            contact_person: None,
            address,
            contacts: Contacts::default(),
            tax_ids: Vec::new(),
            bank_accounts: Vec::new(),
            extra_lines: Vec::new(),
        }
    }
}

/// A postal address, already composed into printable parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Address {
    /// Street line(s) and address additions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// Postal code.
    pub postal_code: String,
    /// City.
    pub city: String,
    /// Country code, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_code: Option<CountryCode>,
    /// Printed country name; set only if the country is to be printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_name: Option<String>,
}

impl Address {
    /// An address with postal code and city only.
    pub fn new(postal_code: impl Into<String>, city: impl Into<String>) -> Self {
        Self {
            lines: Vec::new(),
            postal_code: postal_code.into(),
            city: city.into(),
            country_code: None,
            country_name: None,
        }
    }
}

/// Contact channels.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Contacts {
    /// Telephone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// Fax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fax: Option<String>,
    /// E-mail address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// Website.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
}

impl Contacts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A tax identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TaxId {
    /// What kind of identifier.
    pub kind: TaxIdKind,
    /// The identifier as printed.
    pub value: String,
}

impl TaxId {
    /// A tax identifier.
    pub fn new(kind: TaxIdKind, value: impl Into<String>) -> Self {
        Self {
            kind,
            value: value.into(),
        }
    }
}

/// Kind of a [`TaxId`]. JSON: `"vat_id"`, `"tax_number"` or `{"other": "label"}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TaxIdKind {
    /// VAT identification number (USt-IdNr.).
    VatId,
    /// National tax number (Steuernummer).
    TaxNumber,
    /// Another identifier, with its printed label.
    Other(String),
}

/// A bank account for payment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BankAccount {
    /// Name of the bank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank_name: Option<String>,
    /// Account holder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_holder: Option<String>,
    /// IBAN, as printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iban: Option<String>,
    /// BIC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bic: Option<String>,
}

impl BankAccount {
    /// An account with an IBAN only.
    pub fn new(iban: impl Into<String>) -> Self {
        Self {
            iban: Some(iban.into()),
            ..Self::default()
        }
    }
}

/// Invoice number, dates, currency and references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct InvoiceInfo {
    /// Invoice number as printed, e.g. `"26120007"` or `"DRAFT"`. Must not be empty.
    pub number: String,
    /// Invoice date.
    pub date: Date,
    /// Service or delivery date at invoice level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ServiceDate>,
    /// Due date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<Date>,
    /// Currency of all amounts.
    pub currency: CurrencyCode,
    /// Place for "Ort, Datum".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Buyer reference (e.g. Leitweg-ID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_reference: Option<String>,
    /// Order reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_reference: Option<String>,
}

impl InvoiceInfo {
    /// Number, date and currency only.
    pub fn new(number: impl Into<String>, date: Date, currency: CurrencyCode) -> Self {
        Self {
            number: number.into(),
            date,
            service: None,
            due_date: None,
            currency,
            place: None,
            buyer_reference: None,
            order_reference: None,
        }
    }
}

/// A service or delivery date, or a period.
/// JSON: `{"date": "2026-12-01"}` or `{"period": {"start": …, "end": …}}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ServiceDate {
    /// A single date.
    Date(Date),
    /// A period; `start` must not be after `end`.
    Period(ServicePeriod),
}

/// A service period, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ServicePeriod {
    /// First day.
    pub start: Date,
    /// Last day.
    pub end: Date,
}

impl ServicePeriod {
    /// A period; [`validate`] rejects one that ends before it starts.
    pub fn new(start: Date, end: Date) -> Self {
        Self { start, end }
    }
}

/// Text with bold runs. Line breaks are `\n` inside a run.
/// JSON: an array of runs, e.g. `[{"text": "Hello "}, {"text": "World", "bold": true}]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RichText {
    /// The runs, in order.
    pub runs: Vec<TextRun>,
}

impl RichText {
    /// One plain run.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            runs: vec![TextRun::new(text, false)],
        }
    }
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TextRun {
    /// The text; may contain `\n`.
    pub text: String,
    /// Printed in the bold face.
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
}

impl TextRun {
    /// A run.
    pub fn new(text: impl Into<String>, bold: bool) -> Self {
        Self {
            text: text.into(),
            bold,
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One invoice line, with values calculated and rounded by InvoiceTool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Position {
    /// Printed position number, e.g. `"1"`.
    pub number: String,
    /// Description with bold runs.
    pub description: RichText,
    /// Additional description; newlines are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Service date or period of this line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ServiceDate>,
    /// Quantity, at the precision InvoiceTool wants printed.
    pub quantity: Decimal,
    /// Unit as entered; a theme may abbreviate it.
    pub unit: String,
    /// Net unit price.
    pub unit_price: Decimal,
    /// VAT rate in percent, e.g. `"19"`.
    pub vat_rate: Decimal,
    /// Tax category from InvoiceTool, never inferred from the rate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_category: Option<TaxCategory>,
    /// Exemption reason from InvoiceTool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_exemption_reason: Option<String>,
    /// Net line amount, calculated and rounded by InvoiceTool.
    pub net_amount: Decimal,
}

impl Position {
    /// A line without details, service date, tax category or exemption reason.
    pub fn new(
        number: impl Into<String>,
        description: RichText,
        quantity: Decimal,
        unit: impl Into<String>,
        unit_price: Decimal,
        vat_rate: Decimal,
        net_amount: Decimal,
    ) -> Self {
        Self {
            number: number.into(),
            description,
            details: None,
            service: None,
            quantity,
            unit: unit.into(),
            unit_price,
            vat_rate,
            tax_category: None,
            tax_exemption_reason: None,
            net_amount,
        }
    }
}

/// Final totals. Nothing here is computed or checked by InvoiceComposer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Totals {
    /// Net total.
    pub net_total: Decimal,
    /// Discounts and surcharges, in printing order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adjustments: Vec<Adjustment>,
    /// VAT breakdown: one entry per (tax category, rate), in printing order.
    pub vat: Vec<VatLine>,
    /// Gross total.
    pub gross_total: Decimal,
    /// Amount already paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_amount: Option<Decimal>,
    /// Amount still due.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount_due: Option<Decimal>,
}

impl Totals {
    /// Net and gross total with an empty VAT breakdown.
    pub fn new(net_total: Decimal, gross_total: Decimal) -> Self {
        Self {
            net_total,
            adjustments: Vec::new(),
            vat: Vec::new(),
            gross_total,
            paid_amount: None,
            amount_due: None,
        }
    }
}

/// A document-level discount or surcharge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Adjustment {
    /// Printed label.
    pub label: String,
    /// Signed amount.
    pub amount: Decimal,
    /// VAT rate it applies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vat_rate: Option<Decimal>,
    /// Tax category it applies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_category: Option<TaxCategory>,
}

impl Adjustment {
    /// An adjustment without rate or category.
    pub fn new(label: impl Into<String>, amount: Decimal) -> Self {
        Self {
            label: label.into(),
            amount,
            vat_rate: None,
            tax_category: None,
        }
    }
}

/// One row of the VAT breakdown, supplied finished by InvoiceTool and printed
/// as it is: never combined, split, omitted, reordered or recomputed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct VatLine {
    /// Tax category of the group; `None` only if InvoiceTool has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_category: Option<TaxCategory>,
    /// Rate in percent.
    pub rate: Decimal,
    /// Taxable amount, rounded by InvoiceTool.
    pub taxable_amount: Decimal,
    /// VAT amount, rounded by InvoiceTool.
    pub vat_amount: Decimal,
    /// Exemption or reverse-charge text for this group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exemption_reason: Option<String>,
}

impl VatLine {
    /// A row with category, rate and amounts.
    pub fn new(
        tax_category: Option<TaxCategory>,
        rate: Decimal,
        taxable_amount: Decimal,
        vat_amount: Decimal,
    ) -> Self {
        Self {
            tax_category,
            rate,
            taxable_amount,
            vat_amount,
            exemption_reason: None,
        }
    }
}

/// Payment terms and instructions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Payment {
    /// E.g. "Zahlbar innerhalb von 14 Tagen ohne Abzug."
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<String>,
    /// Free text, e.g. "Bitte Rechnungsnummer angeben."
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// UNTDID 4461 payment means code; informational, not interpreted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub means_code: Option<String>,
}

impl Payment {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Free texts of the document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Texts {
    /// Text before the positions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduction: Option<RichText>,
    /// Text after the totals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing: Option<RichText>,
    /// Any further text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional: Option<RichText>,
}

impl Texts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// An extra footer line, optionally with a label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct FooterEntry {
    /// Printed label, e.g. "Geschäftsführer".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The text.
    pub text: String,
}

impl FooterEntry {
    /// An unlabelled line.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            label: None,
            text: text.into(),
        }
    }
}

/// A labelled value a theme can bind as `custom.<key>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct CustomField {
    /// Binding key: 1–64 of `a-z`, `0-9`, `_`, unique in the document.
    pub key: String,
    /// Printed label.
    pub label: String,
    /// Printed value.
    pub value: String,
}

impl CustomField {
    /// A custom field.
    pub fn new(key: impl Into<String>, label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            value: value.into(),
        }
    }
}

/// The JSON header fields, as zero-sized markers that only accept the values
/// of this version. [`crate::model::from_json`] checks the header before the
/// full parse, so these errors are reached only by direct `serde` use.
mod header {
    use std::fmt;

    use serde::de::{self, Visitor};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) struct Model;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) struct Version;

    impl Serialize for Model {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_str(super::MODEL_NAME)
        }
    }

    impl Serialize for Version {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_u32(super::MODEL_VERSION)
        }
    }

    impl<'de> Deserialize<'de> for Model {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct V;
            impl Visitor<'_> for V {
                type Value = Model;
                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    write!(f, "\"{}\"", super::MODEL_NAME)
                }
                fn visit_str<E: de::Error>(self, text: &str) -> Result<Model, E> {
                    if text == super::MODEL_NAME {
                        Ok(Model)
                    } else {
                        Err(E::invalid_value(de::Unexpected::Str(text), &self))
                    }
                }
            }
            deserializer.deserialize_str(V)
        }
    }

    impl<'de> Deserialize<'de> for Version {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let version = u64::deserialize(deserializer)?;
            if version == u64::from(super::MODEL_VERSION) {
                Ok(Version)
            } else {
                Err(de::Error::invalid_value(
                    de::Unexpected::Unsigned(version),
                    &"model version 1",
                ))
            }
        }
    }
}

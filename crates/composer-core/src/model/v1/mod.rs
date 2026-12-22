//! The print document, version 1 (`docs/INTEGRATION.md` §4).
//!
//! Everything InvoiceTool wants printed, as **finished text**: values already
//! calculated, rounded and formatted, and every label in the invoice's
//! language. InvoiceComposer places the text and changes none of it. The only
//! text it fills in is the page number and page count.
//!
//! Every struct is `#[non_exhaustive]`: build it with `new` or `default`, then
//! set the public fields. Adding an optional field is therefore not a breaking
//! change for InvoiceTool's adapter.
//!
//! # JSON form
//!
//! The JSON form starts with `"model": "invoicecomposer-print"` and
//! `"model_version": 1`, followed by the fields in declaration order. Unknown
//! fields and unknown label names are rejected. Absent optional values, empty
//! optional lists and `false` flags are left out. The canonical text is
//! `serde_json`'s pretty form with two-space indentation and a final newline,
//! see [`crate::model::to_json`].

mod validate;

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

pub use crate::model::language::LanguageTag;
pub use validate::validate;

/// Value of the `"model"` header field.
pub const MODEL_NAME: &str = "invoicecomposer-print";

/// Value of the `"model_version"` header field.
pub const MODEL_VERSION: u32 = 1;

/// One document to print: title, labels, parties, invoice information,
/// positions, totals, texts and images.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct PrintDocument {
    /// Always [`MODEL_NAME`]; exists so the JSON form carries it.
    model: header::Model,
    /// Always [`MODEL_VERSION`]; exists so the JSON form carries it.
    model_version: header::Version,
    /// The language of the text: PDF metadata only, it selects nothing.
    pub language: LanguageTag,
    /// Printed title, e.g. `Rechnung`.
    pub title: String,
    /// The words around the values, by name. A theme uses the names it needs;
    /// one that is missing here is an error when the document is laid out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<Label, String>,
    /// Seller.
    pub issuer: Party,
    /// Buyer.
    pub recipient: Party,
    /// Where the goods went, if that is to be printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Party>,
    /// Invoice number, dates and references.
    pub info: InvoiceInfo,
    /// The positions, in printing order.
    pub positions: Vec<Position>,
    /// The rows of the totals block, in printing order.
    pub totals: Vec<TotalLine>,
    /// Payment terms and instructions.
    #[serde(default, skip_serializing_if = "Payment::is_empty")]
    pub payment: Payment,
    /// Free texts around the positions table.
    #[serde(default, skip_serializing_if = "Texts::is_empty")]
    pub texts: Texts,
    /// The seller's images.
    #[serde(default, skip_serializing_if = "Images::is_empty")]
    pub images: Images,
}

impl PrintDocument {
    /// A document without labels, positions, totals, texts or images; set
    /// them afterwards.
    pub fn new(
        language: LanguageTag,
        title: impl Into<String>,
        issuer: Party,
        recipient: Party,
        info: InvoiceInfo,
    ) -> Self {
        Self {
            model: header::Model,
            model_version: header::Version,
            language,
            title: title.into(),
            labels: BTreeMap::new(),
            issuer,
            recipient,
            delivery: None,
            info,
            positions: Vec::new(),
            totals: Vec::new(),
            payment: Payment::default(),
            texts: Texts::default(),
            images: Images::default(),
        }
    }
}

/// Declares [`Label`] with its names, so that the enum, the JSON names and
/// [`Label::ALL`] cannot drift apart.
macro_rules! labels {
    ($($(#[$doc:meta])* $variant:ident = $name:literal,)*) => {
        /// The names of the labels: the fixed list InvoiceTool, the print
        /// document and themes share. A theme refers to one as
        /// `{label.<name>}`.
        ///
        /// The labels of the totals rows are not here: each
        /// [`TotalLine`] brings its own.
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[non_exhaustive]
        pub enum Label {
            $($(#[$doc])* #[serde(rename = $name)] $variant,)*
        }

        impl Label {
            /// Every label, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// The name, as in the JSON form and in themes.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }
    };
}

labels! {
    /// Before the invoice number, e.g. `Rechnungsnr.`.
    InvoiceNumber = "invoice_number",
    /// A short form of it for a heading, e.g. `Nr.`.
    InvoiceNumberShort = "invoice_number_short",
    /// Invoice date.
    Date = "date",
    /// Service date or period.
    Service = "service",
    /// Due date.
    DueDate = "due_date",
    /// The buyer's reference.
    BuyerReference = "buyer_reference",
    /// The buyer's order.
    OrderReference = "order_reference",
    /// The buyer's VAT ID.
    CustomerVatId = "customer_vat_id",
    /// Delivery address.
    DeliveryAddress = "delivery_address",
    /// Column heading: position number.
    ColNumber = "col_number",
    /// Column heading: description.
    ColDescription = "col_description",
    /// Column heading: quantity.
    ColQuantity = "col_quantity",
    /// Column heading: unit.
    ColUnit = "col_unit",
    /// Column heading: unit price.
    ColUnitPrice = "col_unit_price",
    /// Column heading: VAT rate.
    ColVat = "col_vat",
    /// Column heading: net amount.
    ColAmount = "col_amount",
    /// Before a unit price inside a row, e.g. `à`.
    UnitPricePrefix = "unit_price_prefix",
    /// The net total so far, at the foot of a page, e.g. `Zwischensumme`.
    Subtotal = "subtotal",
    /// The same amount at the top of the next page, e.g. `Übertrag`.
    CarriedForward = "carried_forward",
    /// Payment terms.
    PaymentTerms = "payment_terms",
    /// Payment instructions.
    PaymentInstructions = "payment_instructions",
    /// Holder of the bank account.
    AccountHolder = "account_holder",
    /// IBAN.
    Iban = "iban",
    /// BIC.
    Bic = "bic",
    /// The seller's phone number.
    Phone = "phone",
    /// The seller's fax number.
    Fax = "fax",
    /// The seller's email address.
    Email = "email",
    /// The seller's website.
    Website = "website",
    /// The seller's tax number.
    TaxNumber = "tax_number",
    /// The seller's VAT ID.
    VatId = "vat_id",
    /// The page number, with `{page}` and `{pages}` where InvoiceComposer
    /// fills in the numbers, e.g. `Seite {page} von {pages}`.
    Page = "page",
}

impl Label {
    /// The label with this name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|label| label.name() == name)
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A seller, buyer or delivery address.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Party {
    /// Company or person.
    pub name: String,
    /// Contact person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_person: Option<String>,
    /// Postal address.
    #[serde(default, skip_serializing_if = "Address::is_empty")]
    pub address: Address,
    /// Phone, fax, email and website.
    #[serde(default, skip_serializing_if = "Contacts::is_empty")]
    pub contacts: Contacts,
    /// Tax number, if it is to be printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tax_number: Option<String>,
    /// VAT ID, if it is to be printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vat_id: Option<String>,
    /// Bank account.
    #[serde(default, skip_serializing_if = "BankAccount::is_empty")]
    pub bank: BankAccount,
    /// Lines between the contact person and the street, e.g. a department.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_lines: Vec<String>,
}

impl Party {
    /// A party with a name and an address.
    pub fn new(name: impl Into<String>, address: Address) -> Self {
        Self {
            name: name.into(),
            address,
            ..Self::default()
        }
    }
}

/// A postal address.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Address {
    /// Street and further lines above the postal code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    /// Postal code.
    pub postal_code: String,
    /// City.
    pub city: String,
    /// Country as printed, e.g. `ÖSTERREICH`; none for the seller's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
}

impl Address {
    /// An address with postal code and city.
    pub fn new(postal_code: impl Into<String>, city: impl Into<String>) -> Self {
        Self {
            postal_code: postal_code.into(),
            city: city.into(),
            ..Self::default()
        }
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Contact details.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Contacts {
    /// Phone number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// Fax number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fax: Option<String>,
    /// Email address.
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

/// A bank account.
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
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Invoice number, dates and references, as printed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct InvoiceInfo {
    /// Invoice number; empty for a draft that has none yet.
    pub number: String,
    /// Invoice date, e.g. `22.12.2026`.
    pub date: String,
    /// Service date or period, e.g. `01.12.2026 – 15.12.2026`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Due date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    /// Place of issue, printed before the date by some themes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// The buyer's reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_reference: Option<String>,
    /// The buyer's order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_reference: Option<String>,
}

impl InvoiceInfo {
    /// Number and date.
    pub fn new(number: impl Into<String>, date: impl Into<String>) -> Self {
        Self {
            number: number.into(),
            date: date.into(),
            ..Self::default()
        }
    }
}

/// Text with bold parts. Newlines are kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RichText {
    /// The runs, concatenated without separators.
    pub runs: Vec<TextRun>,
}

impl RichText {
    /// Text without bold parts.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            runs: vec![TextRun::new(text, false)],
        }
    }
}

/// Part of a [`RichText`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TextRun {
    /// The text.
    pub text: String,
    /// Set in the bold face.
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

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// One position, as printed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Position {
    /// Position number.
    pub number: String,
    /// What was delivered.
    pub description: RichText,
    /// Further text below the description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// Service date or period of this position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// Quantity, e.g. `6,5`.
    pub quantity: String,
    /// Unit, e.g. `Std.`.
    pub unit: String,
    /// Unit price, e.g. `80,00 €`.
    pub unit_price: String,
    /// VAT rate, e.g. `19 %`.
    pub vat_rate: String,
    /// Net amount, e.g. `520,00 €`.
    pub net_amount: String,
    /// The net amounts of this and all earlier positions added up. A theme
    /// can print the value of the last position on a page as the page's
    /// subtotal and carry it forward to the next page.
    pub running_total: String,
}

/// What a row of the totals block is, so that a theme can style it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum TotalRole {
    /// Net total. Exactly one.
    Net,
    /// A discount or surcharge on the whole invoice.
    Adjustment,
    /// VAT of one category and rate.
    Vat,
    /// Invoice total. Exactly one.
    Gross,
    /// Already paid. At most one.
    Paid,
    /// Still to pay. At most one.
    Due,
}

impl TotalRole {
    /// The name, as in the JSON form and in themes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Net => "net",
            Self::Adjustment => "adjustment",
            Self::Vat => "vat",
            Self::Gross => "gross",
            Self::Paid => "paid",
            Self::Due => "due",
        }
    }
}

/// A row of the totals block, as printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct TotalLine {
    /// What the row is.
    pub role: TotalRole,
    /// E.g. `zzgl. 19 % USt. auf 520,00 €`.
    pub label: String,
    /// E.g. `98,80 €`.
    pub amount: String,
    /// Printed below the row, e.g. why no VAT is charged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl TotalLine {
    /// A row without a note.
    pub fn new(role: TotalRole, label: impl Into<String>, amount: impl Into<String>) -> Self {
        Self {
            role,
            label: label.into(),
            amount: amount.into(),
            note: None,
        }
    }
}

/// How to pay.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Payment {
    /// Payment terms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<String>,
    /// Payment instructions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
}

impl Payment {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Free texts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Texts {
    /// Above the positions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduction: Option<RichText>,
    /// Below the totals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing: Option<RichText>,
    /// Further text, where the theme has a place for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional: Option<RichText>,
}

impl Texts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The seller's images. A theme sets only their place and size, and prints
/// nothing for one that is missing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Images {
    /// The logo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<PrintImage>,
    /// An image at the side of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_image: Option<PrintImage>,
}

impl Images {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// An image file: SVG text or the bytes of a PNG file.
///
/// In JSON `{ "svg": "<svg …>" }` or `{ "png": "<base64>" }`. Text inside an
/// SVG must be converted to outlines. The content is checked when the
/// document is laid out, or earlier with the facade's `check_image`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PrintImage {
    /// The text of an SVG file.
    Svg(String),
    /// The bytes of a PNG file.
    #[serde(with = "png_bytes")]
    Png(Vec<u8>),
}

impl PrintImage {
    /// Size of the file in bytes.
    pub fn len(&self) -> usize {
        match self {
            Self::Svg(text) => text.len(),
            Self::Png(bytes) => bytes.len(),
        }
    }

    /// Whether the file is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl fmt::Debug for PrintImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Svg(_) => "Svg",
            Self::Png(_) => "Png",
        };
        write!(f, "{kind}({} bytes)", self.len())
    }
}

/// PNG bytes as a base64 string.
mod png_bytes {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::model::base64;

    pub(super) fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&base64::encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        base64::decode(&text).ok_or_else(|| D::Error::custom("the PNG image is not base64"))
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

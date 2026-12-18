//! Templates: text with `{…}` placeholders, and the field catalogue they
//! may name (`docs/ARCHITECTURE.md` §5.3).
//!
//! A placeholder names a field of the document (`{info.number}`), a label
//! of the theme (`{label.subtotal}`), or alternatives (`{a|b}`: the first
//! that is not empty). `{{` and `}}` are literal braces. There are no
//! expressions, conditions, loops or arithmetic. One rule hides text: a line
//! whose placeholders all name empty fields is left out (`hide_if_empty`);
//! labels do not count as fields for that rule.
//!
//! Every placeholder is checked when the theme is loaded: an unknown field
//! is a [`super::ThemeError::UnknownBinding`]. Some fields exist only where
//! a row is being set: `position.*` in the positions table, `vat.*` in a
//! VAT row of the totals, `adjustment.*` in an adjustment row.

use std::fmt;

/// Where a template is evaluated, which decides the fields it may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Context {
    /// Anywhere on the page: document-level fields only.
    Document,
    /// A cell of the positions table: also `position.*`.
    Position,
    /// A VAT row of the totals: also `vat.*`.
    VatRow,
    /// An adjustment row of the totals: also `adjustment.*`.
    AdjustmentRow,
}

impl fmt::Display for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Document => "the page",
            Self::Position => "a positions table cell",
            Self::VatRow => "a VAT row",
            Self::AdjustmentRow => "an adjustment row",
        })
    }
}

/// Issuer or recipient.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PartyRole {
    Issuer,
    Recipient,
}

impl PartyRole {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Issuer => "issuer",
            Self::Recipient => "recipient",
        }
    }
}

/// A field of a party.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PartyField {
    Name,
    ContactPerson,
    /// All address lines, one per line.
    AddressLines,
    /// The address lines joined with spaces.
    StreetLine,
    PostalCode,
    City,
    /// Postal code and city.
    LocalityLine,
    CountryCode,
    CountryName,
    Phone,
    Fax,
    Email,
    Website,
    TaxNumber,
    VatId,
    BankName,
    AccountHolder,
    Iban,
    Bic,
    /// Extra lines, one per line.
    ExtraLines,
}

const PARTY_FIELDS: &[(&str, PartyField)] = &[
    ("name", PartyField::Name),
    ("contact_person", PartyField::ContactPerson),
    ("address.lines", PartyField::AddressLines),
    ("address.street_line", PartyField::StreetLine),
    ("address.postal_code", PartyField::PostalCode),
    ("address.city", PartyField::City),
    ("address.locality_line", PartyField::LocalityLine),
    ("address.country_code", PartyField::CountryCode),
    ("address.country_name", PartyField::CountryName),
    ("contacts.phone", PartyField::Phone),
    ("contacts.fax", PartyField::Fax),
    ("contacts.email", PartyField::Email),
    ("contacts.website", PartyField::Website),
    ("tax_number", PartyField::TaxNumber),
    ("vat_id", PartyField::VatId),
    ("bank.bank_name", PartyField::BankName),
    ("bank.account_holder", PartyField::AccountHolder),
    ("bank.iban", PartyField::Iban),
    ("bank.bic", PartyField::Bic),
    ("extra_lines", PartyField::ExtraLines),
];

/// A field of the invoice information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum InfoField {
    Number,
    Date,
    DueDate,
    Service,
    Currency,
    Place,
    BuyerReference,
    OrderReference,
}

const INFO_FIELDS: &[(&str, InfoField)] = &[
    ("number", InfoField::Number),
    ("date", InfoField::Date),
    ("due_date", InfoField::DueDate),
    ("service", InfoField::Service),
    ("currency", InfoField::Currency),
    ("place", InfoField::Place),
    ("buyer_reference", InfoField::BuyerReference),
    ("order_reference", InfoField::OrderReference),
];

/// A field of one position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PositionField {
    Number,
    /// Rich text: keeps its bold runs.
    Description,
    Details,
    Service,
    Quantity,
    /// The unit, through the format's unit table.
    Unit,
    UnitPrice,
    VatRate,
    TaxCategory,
    TaxExemptionReason,
    NetAmount,
}

const POSITION_FIELDS: &[(&str, PositionField)] = &[
    ("number", PositionField::Number),
    ("description", PositionField::Description),
    ("details", PositionField::Details),
    ("service", PositionField::Service),
    ("quantity", PositionField::Quantity),
    ("unit", PositionField::Unit),
    ("unit_price", PositionField::UnitPrice),
    ("vat_rate", PositionField::VatRate),
    ("tax_category", PositionField::TaxCategory),
    ("tax_exemption_reason", PositionField::TaxExemptionReason),
    ("net_amount", PositionField::NetAmount),
];

/// A field of one VAT row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum VatField {
    Rate,
    TaxableAmount,
    VatAmount,
    TaxCategory,
    ExemptionReason,
}

const VAT_FIELDS: &[(&str, VatField)] = &[
    ("rate", VatField::Rate),
    ("taxable_amount", VatField::TaxableAmount),
    ("vat_amount", VatField::VatAmount),
    ("tax_category", VatField::TaxCategory),
    ("exemption_reason", VatField::ExemptionReason),
];

/// A field of one adjustment row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AdjustmentField {
    Label,
    Amount,
    VatRate,
}

const ADJUSTMENT_FIELDS: &[(&str, AdjustmentField)] = &[
    ("label", AdjustmentField::Label),
    ("amount", AdjustmentField::Amount),
    ("vat_rate", AdjustmentField::VatRate),
];

/// A totals amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TotalsField {
    NetTotal,
    GrossTotal,
    PaidAmount,
    AmountDue,
}

const TOTALS_FIELDS: &[(&str, TotalsField)] = &[
    ("net_total", TotalsField::NetTotal),
    ("gross_total", TotalsField::GrossTotal),
    ("paid_amount", TotalsField::PaidAmount),
    ("amount_due", TotalsField::AmountDue),
];

/// A field of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Field {
    DocumentTitle,
    Party(PartyRole, PartyField),
    Info(InfoField),
    PaymentTerms,
    PaymentInstructions,
    Totals(TotalsField),
    Custom(String),
    /// The number of the page being laid out, from 1.
    PageNumber,
    /// The number of pages of the document.
    PageCount,
    Position(PositionField),
    Vat(VatField),
    Adjustment(AdjustmentField),
}

impl Field {
    /// Looks a dotted path up in the catalogue.
    pub(crate) fn parse(path: &str) -> Option<Self> {
        fn find<T: Copy>(table: &[(&str, T)], key: &str) -> Option<T> {
            table
                .iter()
                .find(|(name, _)| *name == key)
                .map(|&(_, value)| value)
        }
        let (head, rest) = path.split_once('.')?;
        match head {
            "document" => (rest == "title").then_some(Self::DocumentTitle),
            "issuer" => find(PARTY_FIELDS, rest).map(|f| Self::Party(PartyRole::Issuer, f)),
            "recipient" => find(PARTY_FIELDS, rest).map(|f| Self::Party(PartyRole::Recipient, f)),
            "info" => find(INFO_FIELDS, rest).map(Self::Info),
            "payment" => match rest {
                "terms" => Some(Self::PaymentTerms),
                "instructions" => Some(Self::PaymentInstructions),
                _ => None,
            },
            "totals" => find(TOTALS_FIELDS, rest).map(Self::Totals),
            "page" => match rest {
                "number" => Some(Self::PageNumber),
                "count" => Some(Self::PageCount),
                _ => None,
            },
            "custom" => (!rest.is_empty()
                && rest.len() <= 64
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
            .then(|| Self::Custom(rest.to_owned())),
            "position" => find(POSITION_FIELDS, rest).map(Self::Position),
            "vat" => find(VAT_FIELDS, rest).map(Self::Vat),
            "adjustment" => find(ADJUSTMENT_FIELDS, rest).map(Self::Adjustment),
            _ => None,
        }
    }

    /// Whether the field is a page number (`page.*`): known only once the
    /// document is paginated, so not usable in the flow (the positions
    /// table and the elements on the last page).
    pub(crate) fn is_page(&self) -> bool {
        matches!(self, Self::PageNumber | Self::PageCount)
    }

    /// The context the field needs, or `None` if it is usable everywhere.
    pub(crate) fn context(&self) -> Option<Context> {
        match self {
            Self::Position(_) => Some(Context::Position),
            Self::Vat(_) => Some(Context::VatRow),
            Self::Adjustment(_) => Some(Context::AdjustmentRow),
            _ => None,
        }
    }
}

/// One piece of a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    /// Literal text.
    Text(String),
    /// A field, or alternatives tried in order.
    Field {
        /// The alternatives.
        fields: Vec<Field>,
        /// The placeholder as written, for messages and data paths.
        source: String,
    },
    /// A label of the theme, looked up in the document's language.
    Label(String),
}

/// A parsed template.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Template {
    pub(crate) pieces: Vec<Piece>,
}

/// Why a template could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TemplateError {
    /// A `{` without `}`, a lone `}`, or an empty placeholder.
    Syntax(String),
    /// A placeholder that is not in the catalogue.
    UnknownBinding(String),
    /// A field that does not exist where the template is used.
    WrongContext { binding: String, context: Context },
    /// A label placeholder inside a label.
    NestedLabel(String),
}

impl Template {
    /// Parses `text`, checking every field against `context` (`None`: any
    /// context, for labels, whose fields are checked where they are used).
    /// Labels are allowed if `allow_labels`; their own fields are checked by
    /// the caller.
    pub(crate) fn parse(
        text: &str,
        context: Option<Context>,
        allow_labels: bool,
    ) -> Result<Self, TemplateError> {
        let mut pieces = Vec::new();
        let mut literal = String::new();
        let mut chars = text.char_indices().peekable();
        while let Some((index, c)) = chars.next() {
            match c {
                '{' if chars.peek().map(|&(_, n)| n) == Some('{') => {
                    chars.next();
                    literal.push('{');
                }
                '}' if chars.peek().map(|&(_, n)| n) == Some('}') => {
                    chars.next();
                    literal.push('}');
                }
                '}' => {
                    return Err(TemplateError::Syntax(format!(
                        "`}}` without `{{` at byte {index} (write `}}}}` for a brace)"
                    )));
                }
                '{' => {
                    let mut inner = String::new();
                    let mut closed = false;
                    for (_, c) in chars.by_ref() {
                        if c == '}' {
                            closed = true;
                            break;
                        }
                        inner.push(c);
                    }
                    if !closed {
                        return Err(TemplateError::Syntax(format!(
                            "`{{` at byte {index} is not closed"
                        )));
                    }
                    let inner = inner.trim();
                    if inner.is_empty() {
                        return Err(TemplateError::Syntax(format!(
                            "empty placeholder at byte {index}"
                        )));
                    }
                    if !literal.is_empty() {
                        pieces.push(Piece::Text(std::mem::take(&mut literal)));
                    }
                    pieces.push(placeholder(inner, context, allow_labels)?);
                }
                c => literal.push(c),
            }
        }
        if !literal.is_empty() {
            pieces.push(Piece::Text(literal));
        }
        Ok(Self { pieces })
    }

    /// A template that is one field.
    pub(crate) fn field(field: Field, source: &str) -> Self {
        Self {
            pieces: vec![Piece::Field {
                fields: vec![field],
                source: source.to_owned(),
            }],
        }
    }

    /// The labels the template names.
    pub(crate) fn labels(&self) -> impl Iterator<Item = &str> {
        self.pieces.iter().filter_map(|piece| match piece {
            Piece::Label(key) => Some(key.as_str()),
            _ => None,
        })
    }

    /// The fields the template names.
    #[cfg(test)]
    pub(crate) fn fields(&self) -> impl Iterator<Item = &Field> {
        self.pieces.iter().flat_map(|piece| match piece {
            Piece::Field { fields, .. } => fields.as_slice(),
            _ => &[],
        })
    }

    /// Splits the template at literal newlines into one template per line.
    pub(crate) fn lines(&self) -> Vec<Self> {
        let mut lines = vec![Self::default()];
        for piece in &self.pieces {
            match piece {
                Piece::Text(text) => {
                    let mut parts = text.split('\n');
                    if let Some(first) = parts.next()
                        && !first.is_empty()
                        && let Some(line) = lines.last_mut()
                    {
                        line.pieces.push(Piece::Text(first.to_owned()));
                    }
                    for part in parts {
                        let mut line = Self::default();
                        if !part.is_empty() {
                            line.pieces.push(Piece::Text(part.to_owned()));
                        }
                        lines.push(line);
                    }
                }
                other => {
                    if let Some(line) = lines.last_mut() {
                        line.pieces.push(other.clone());
                    }
                }
            }
        }
        lines
    }
}

fn placeholder(
    inner: &str,
    context: Option<Context>,
    allow_labels: bool,
) -> Result<Piece, TemplateError> {
    if let Some(key) = inner.strip_prefix("label.") {
        if !allow_labels {
            return Err(TemplateError::NestedLabel(inner.to_owned()));
        }
        if key.is_empty() || !key.bytes().all(is_key_byte) {
            return Err(TemplateError::UnknownBinding(inner.to_owned()));
        }
        return Ok(Piece::Label(key.to_owned()));
    }
    let mut fields = Vec::new();
    for alternative in inner.split('|') {
        let alternative = alternative.trim();
        let field = Field::parse(alternative)
            .ok_or_else(|| TemplateError::UnknownBinding(alternative.to_owned()))?;
        if let Some(context) = context {
            check_context(&field, alternative, context)?;
        }
        fields.push(field);
    }
    Ok(Piece::Field {
        fields,
        source: inner.to_owned(),
    })
}

/// Checks that `field` may be used in `context`.
pub(crate) fn check_context(
    field: &Field,
    binding: &str,
    context: Context,
) -> Result<(), TemplateError> {
    match field.context() {
        Some(needed) if needed != context => Err(TemplateError::WrongContext {
            binding: binding.to_owned(),
            context,
        }),
        _ => Ok(()),
    }
}

/// Keys of labels, colours, styles, fonts and element ids: `a-z`, `0-9`,
/// `_` and `-`.
pub(crate) fn is_key_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fields_labels_alternatives_and_braces() {
        let template = Template::parse(
            "{label.number} {info.number} {{x}} {issuer.bank.account_holder|issuer.name}",
            Some(Context::Document),
            true,
        )
        .unwrap();
        assert_eq!(template.pieces.len(), 5);
        assert_eq!(template.pieces[0], Piece::Label("number".into()));
        assert_eq!(template.pieces[3], Piece::Text(" {x} ".into()));
        assert_eq!(template.fields().count(), 3);
    }

    #[test]
    fn rejects_unknown_and_misplaced_bindings() {
        assert_eq!(
            Template::parse("{info.numbr}", Some(Context::Document), true),
            Err(TemplateError::UnknownBinding("info.numbr".into()))
        );
        assert_eq!(
            Template::parse("{position.quantity}", Some(Context::Document), true),
            Err(TemplateError::WrongContext {
                binding: "position.quantity".into(),
                context: Context::Document
            })
        );
        assert!(Template::parse("{position.quantity}", Some(Context::Position), true).is_ok());
        assert!(matches!(
            Template::parse("{info.number", Some(Context::Document), true),
            Err(TemplateError::Syntax(_))
        ));
        assert!(matches!(
            Template::parse("a } b", Some(Context::Document), true),
            Err(TemplateError::Syntax(_))
        ));
        assert_eq!(
            Template::parse("{label.x}", Some(Context::Document), false),
            Err(TemplateError::NestedLabel("label.x".into()))
        );
        assert!(Template::parse("{custom.po_box}", Some(Context::Document), true).is_ok());
        assert!(Template::parse("{custom.PO}", Some(Context::Document), true).is_err());
    }

    #[test]
    fn splits_lines_at_literal_newlines() {
        let template = Template::parse(
            "a {info.number}\nb\n\n{info.date}",
            Some(Context::Document),
            true,
        )
        .unwrap();
        let lines = template.lines();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].pieces.len(), 2);
        assert!(lines[2].pieces.is_empty());
    }
}

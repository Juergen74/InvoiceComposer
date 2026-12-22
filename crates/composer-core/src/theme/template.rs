//! Templates: text with `{…}` placeholders, and the field catalogue they
//! may name (`docs/ARCHITECTURE.md` §5.3).
//!
//! A placeholder names a field of the print document (`{info.number}`), a
//! label it supplies (`{label.iban}`, from the fixed list
//! [`crate::model::v1::Label`]), or alternatives (`{a|b}`: the first that is
//! not empty). `{label.phone:upper}` sets a label in capitals. `{{` and `}}`
//! are literal braces. There are no expressions, conditions, loops or
//! arithmetic. One rule hides text: a line whose placeholders all name empty
//! fields is left out (`hide_if_empty`); labels do not count as fields for
//! that rule.
//!
//! Every placeholder is checked when the theme is loaded: an unknown field
//! is a [`super::ThemeError::UnknownBinding`], an unknown label a
//! [`super::ThemeError::UnknownReference`]. The `position.*` fields exist only
//! in the positions table.

use std::fmt;

use crate::model::v1::{Label, TotalRole};

/// Where a template is evaluated, which decides the fields it may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Context {
    /// Anywhere on the page: document-level fields only.
    Document,
    /// A cell of the positions table: also `position.*`.
    Position,
}

impl fmt::Display for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Document => "the page",
            Self::Position => "a positions table cell",
        })
    }
}

/// Issuer, recipient or delivery address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PartyRole {
    Issuer,
    Recipient,
    Delivery,
}

impl PartyRole {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Issuer => "issuer",
            Self::Recipient => "recipient",
            Self::Delivery => "delivery",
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
    Country,
    /// The whole postal address, name first, one line each.
    AddressBlock,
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
    ("address.country", PartyField::Country),
    ("address_block", PartyField::AddressBlock),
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
    Place,
    BuyerReference,
    OrderReference,
}

const INFO_FIELDS: &[(&str, InfoField)] = &[
    ("number", InfoField::Number),
    ("date", InfoField::Date),
    ("due_date", InfoField::DueDate),
    ("service", InfoField::Service),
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
    Unit,
    UnitPrice,
    VatRate,
    NetAmount,
    RunningTotal,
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
    ("net_amount", PositionField::NetAmount),
    ("running_total", PositionField::RunningTotal),
];

/// The amounts of the totals block there is one of.
const TOTALS_FIELDS: &[(&str, TotalRole)] = &[
    ("net", TotalRole::Net),
    ("gross", TotalRole::Gross),
    ("paid", TotalRole::Paid),
    ("due", TotalRole::Due),
];

/// A field of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Field {
    DocumentTitle,
    Party(PartyRole, PartyField),
    Info(InfoField),
    PaymentTerms,
    PaymentInstructions,
    Totals(TotalRole),
    /// The number of the page being laid out, from 1.
    PageNumber,
    /// The number of pages of the document.
    PageCount,
    Position(PositionField),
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
            "delivery" => find(PARTY_FIELDS, rest).map(|f| Self::Party(PartyRole::Delivery, f)),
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
            "position" => find(POSITION_FIELDS, rest).map(Self::Position),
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
    /// A label the document supplies.
    Label {
        /// Which one.
        label: Label,
        /// Set in capitals.
        upper: bool,
    },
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
    /// A label that is not in the fixed list.
    UnknownLabel(String),
}

impl Template {
    /// Parses `text`, checking every field against `context`.
    pub(crate) fn parse(text: &str, context: Context) -> Result<Self, TemplateError> {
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
                    pieces.push(placeholder(inner, context)?);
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
    pub(crate) fn labels(&self) -> impl Iterator<Item = Label> {
        self.pieces.iter().filter_map(|piece| match piece {
            Piece::Label { label, .. } => Some(*label),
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

fn placeholder(inner: &str, context: Context) -> Result<Piece, TemplateError> {
    if let Some(written) = inner.strip_prefix("label.") {
        let (name, upper) = match written.strip_suffix(":upper") {
            Some(name) => (name, true),
            None => (written, false),
        };
        let label =
            Label::from_name(name).ok_or_else(|| TemplateError::UnknownLabel(name.to_owned()))?;
        return Ok(Piece::Label { label, upper });
    }
    let mut fields = Vec::new();
    for alternative in inner.split('|') {
        let alternative = alternative.trim();
        let field = Field::parse(alternative)
            .ok_or_else(|| TemplateError::UnknownBinding(alternative.to_owned()))?;
        check_context(&field, alternative, context)?;
        fields.push(field);
    }
    Ok(Piece::Field {
        fields,
        source: inner.to_owned(),
    })
}

/// Checks that `field` may be used in `context`.
fn check_context(field: &Field, binding: &str, context: Context) -> Result<(), TemplateError> {
    match field.context() {
        Some(needed) if needed != context => Err(TemplateError::WrongContext {
            binding: binding.to_owned(),
            context,
        }),
        _ => Ok(()),
    }
}

/// Keys of colours, styles, fonts and element ids: `a-z`, `0-9`,
/// `_` and `-`.
pub(crate) fn is_key_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> Result<Template, TemplateError> {
        Template::parse(text, Context::Document)
    }

    #[test]
    fn parses_fields_labels_alternatives_and_braces() {
        let template = document(
            "{label.invoice_number} {info.number} {{x}} {issuer.bank.account_holder|issuer.name}",
        )
        .unwrap();
        assert_eq!(template.pieces.len(), 5);
        assert_eq!(
            template.pieces[0],
            Piece::Label {
                label: Label::InvoiceNumber,
                upper: false
            }
        );
        assert_eq!(template.pieces[3], Piece::Text(" {x} ".into()));
        assert_eq!(template.fields().count(), 3);
        assert_eq!(
            document("{label.phone:upper}").unwrap().pieces,
            [Piece::Label {
                label: Label::Phone,
                upper: true
            }]
        );
    }

    #[test]
    fn rejects_unknown_and_misplaced_bindings() {
        assert_eq!(
            document("{info.numbr}"),
            Err(TemplateError::UnknownBinding("info.numbr".into()))
        );
        assert_eq!(
            document("{position.quantity}"),
            Err(TemplateError::WrongContext {
                binding: "position.quantity".into(),
                context: Context::Document
            })
        );
        assert!(Template::parse("{position.quantity}", Context::Position).is_ok());
        assert!(matches!(
            document("{info.number"),
            Err(TemplateError::Syntax(_))
        ));
        assert!(matches!(document("a } b"), Err(TemplateError::Syntax(_))));
        for (text, name) in [
            ("{label.x}", "x"),
            ("{label.phone:lower}", "phone:lower"),
            ("{label.}", ""),
        ] {
            assert_eq!(
                document(text),
                Err(TemplateError::UnknownLabel(name.into()))
            );
        }
    }

    #[test]
    fn splits_lines_at_literal_newlines() {
        let template = document("a {info.number}\nb\n\n{info.date}").unwrap();
        let lines = template.lines();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].pieces.len(), 2);
        assert!(lines[2].pieces.is_empty());
    }
}

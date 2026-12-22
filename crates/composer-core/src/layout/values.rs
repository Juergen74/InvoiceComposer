//! Template expansion: the values and labels of the print document, exactly
//! as supplied. The only changes are the grouping of the document number's
//! digits, labels in capitals, both where the theme asks for it, and the page
//! numbers.

use crate::model::v1::{Label, Party, Position, PrintDocument, TextRun};
use crate::theme::DocumentNumberFormat;
use crate::theme::template::{
    Field, InfoField, PartyField, PartyRole, Piece, PositionField, Template,
};

/// The row a template is expanded for.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Row<'d> {
    None,
    Position(usize, &'d Position),
}

/// Text with bold runs: `(text, bold)`.
pub(crate) type Runs = Vec<(String, bool)>;

/// An expanded template.
#[derive(Debug, Clone, Default)]
pub(crate) struct Expanded {
    pub(crate) runs: Runs,
    /// Whether the template names a field.
    pub(crate) has_field: bool,
    /// Whether every field it names was empty.
    pub(crate) all_empty: bool,
    /// The data path of the first non-empty field.
    pub(crate) data_path: Option<String>,
}

impl Expanded {
    /// Left out by the `hide_if_empty` rule, or empty anyway.
    pub(crate) fn is_hidden(&self) -> bool {
        (self.has_field && self.all_empty) || self.runs.iter().all(|(text, _)| text.is_empty())
    }
}

/// What expansion needs from the document and theme.
pub(crate) struct Values<'a> {
    pub(crate) document: &'a PrintDocument,
    pub(crate) document_number: Option<&'a DocumentNumberFormat>,
    /// The page being laid out and the page count, once known.
    pub(crate) page: Option<(usize, usize)>,
}

impl<'a> Values<'a> {
    /// Expands a template for a row.
    pub(crate) fn expand(&self, template: &Template, row: Row<'_>) -> Expanded {
        let mut out = Expanded {
            all_empty: true,
            ..Expanded::default()
        };
        for piece in &template.pieces {
            match piece {
                Piece::Text(text) => push(&mut out.runs, text, false),
                Piece::Label { label, upper } => {
                    let text = self.label(*label);
                    let text = if *upper { text.to_uppercase() } else { text };
                    push(&mut out.runs, &text, false);
                }
                Piece::Field { fields, .. } => {
                    out.has_field = true;
                    for field in fields {
                        let (value, path) = self.value(field, row);
                        if value.iter().any(|(text, _)| !text.trim().is_empty()) {
                            out.all_empty = false;
                            if out.data_path.is_none() {
                                out.data_path = Some(path);
                            }
                            for (text, bold) in value {
                                push(&mut out.runs, &text, bold);
                            }
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    /// A label of the document, with the page numbers filled into the page
    /// label. Every label the theme uses is there (checked before layout).
    pub(crate) fn label(&self, label: Label) -> String {
        let text = self.document.labels.get(&label).map_or("", String::as_str);
        match (label, self.page) {
            (Label::Page, Some((page, pages))) => text
                .replace("{page}", &page.to_string())
                .replace("{pages}", &pages.to_string()),
            _ => text.to_owned(),
        }
    }

    /// The party of a role; none if there is no delivery address.
    pub(crate) fn party(&self, role: PartyRole) -> Option<&'a Party> {
        match role {
            PartyRole::Issuer => Some(&self.document.issuer),
            PartyRole::Recipient => Some(&self.document.recipient),
            PartyRole::Delivery => self.document.delivery.as_ref(),
        }
    }

    /// One field's value and data path.
    fn value(&self, field: &Field, row: Row<'_>) -> (Runs, String) {
        let document = self.document;
        let plain = |text: &str| vec![(text.to_owned(), false)];
        let opt = |text: &Option<String>| plain(text.as_deref().unwrap_or(""));
        match field {
            Field::DocumentTitle => (plain(&document.title), "title".into()),
            Field::Party(role, field) => {
                let value = self
                    .party(*role)
                    .map(|party| party_value(party, *field))
                    .unwrap_or_default();
                (
                    plain(&value),
                    format!("{}.{}", role.name(), party_path(*field)),
                )
            }
            Field::Info(field) => {
                let info = &document.info;
                let (value, name) = match field {
                    InfoField::Number => (
                        plain(&document_number(&info.number, self.document_number)),
                        "number",
                    ),
                    InfoField::Date => (plain(&info.date), "date"),
                    InfoField::DueDate => (opt(&info.due_date), "due_date"),
                    InfoField::Service => (opt(&info.service), "service"),
                    InfoField::Place => (opt(&info.place), "place"),
                    InfoField::BuyerReference => (opt(&info.buyer_reference), "buyer_reference"),
                    InfoField::OrderReference => (opt(&info.order_reference), "order_reference"),
                };
                (value, format!("info.{name}"))
            }
            Field::PaymentTerms => (opt(&document.payment.terms), "payment.terms".into()),
            Field::PaymentInstructions => (
                opt(&document.payment.instructions),
                "payment.instructions".into(),
            ),
            Field::Totals(role) => {
                let found = document
                    .totals
                    .iter()
                    .enumerate()
                    .find(|(_, line)| line.role == *role);
                match found {
                    Some((index, line)) => (plain(&line.amount), format!("totals[{index}].amount")),
                    None => (Vec::new(), String::new()),
                }
            }
            // Outside the flow only (checked when the theme is loaded); the
            // flow is laid out before the page count is known.
            Field::PageNumber | Field::PageCount => {
                let (page, pages) = self.page.unwrap_or_default();
                if matches!(field, Field::PageNumber) {
                    (plain(&page.to_string()), "page.number".into())
                } else {
                    (plain(&pages.to_string()), "page.count".into())
                }
            }
            Field::Position(field) => {
                let Row::Position(index, position) = row else {
                    return (Vec::new(), String::new());
                };
                let (value, name) = match field {
                    PositionField::Number => (plain(&position.number), "number"),
                    PositionField::Description => (runs(&position.description.runs), "description"),
                    PositionField::Details => (opt(&position.details), "details"),
                    PositionField::Service => (opt(&position.service), "service"),
                    PositionField::Quantity => (plain(&position.quantity), "quantity"),
                    PositionField::Unit => (plain(&position.unit), "unit"),
                    PositionField::UnitPrice => (plain(&position.unit_price), "unit_price"),
                    PositionField::VatRate => (plain(&position.vat_rate), "vat_rate"),
                    PositionField::NetAmount => (plain(&position.net_amount), "net_amount"),
                    PositionField::RunningTotal => {
                        (plain(&position.running_total), "running_total")
                    }
                };
                (value, format!("positions[{index}].{name}"))
            }
        }
    }
}

/// The runs of a rich text.
pub(crate) fn runs(runs: &[TextRun]) -> Runs {
    runs.iter()
        .map(|run| (run.text.clone(), run.bold))
        .collect()
}

/// A document number as printed: digits in groups where the theme asks for
/// it (`26121042` → `26 12 1042`); any other number, and one too short for a
/// last group, as it is.
fn document_number(value: &str, format: Option<&DocumentNumberFormat>) -> String {
    let Some(format) = format else {
        return value.to_owned();
    };
    let leading: usize = format.groups.iter().sum();
    if !value.bytes().all(|b| b.is_ascii_digit()) || value.len() <= leading {
        return value.to_owned();
    }
    let mut out = String::new();
    let mut rest = value;
    for &group in &format.groups {
        // ASCII digits only: every index is a character boundary.
        let (head, tail) = rest.split_at(group);
        out.push_str(head);
        out.push_str(&format.separator);
        rest = tail;
    }
    out.push_str(rest);
    out
}

fn push(runs: &mut Runs, text: &str, bold: bool) {
    if text.is_empty() {
        return;
    }
    match runs.last_mut() {
        Some((last, last_bold)) if *last_bold == bold => last.push_str(text),
        _ => runs.push((text.to_owned(), bold)),
    }
}

fn party_path(field: PartyField) -> &'static str {
    match field {
        PartyField::Name => "name",
        PartyField::ContactPerson => "contact_person",
        PartyField::AddressLines | PartyField::StreetLine => "address.lines",
        PartyField::PostalCode => "address.postal_code",
        PartyField::City | PartyField::LocalityLine => "address.city",
        PartyField::Country => "address.country",
        PartyField::AddressBlock => "address",
        PartyField::Phone => "contacts.phone",
        PartyField::Fax => "contacts.fax",
        PartyField::Email => "contacts.email",
        PartyField::Website => "contacts.website",
        PartyField::TaxNumber => "tax_number",
        PartyField::VatId => "vat_id",
        PartyField::BankName => "bank.bank_name",
        PartyField::AccountHolder => "bank.account_holder",
        PartyField::Iban => "bank.iban",
        PartyField::Bic => "bank.bic",
        PartyField::ExtraLines => "extra_lines",
    }
}

/// Postal code and city, as one line.
fn locality(party: &Party) -> String {
    let address = &party.address;
    [address.postal_code.trim(), address.city.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The postal address, name first, without blank lines except the one before
/// the locality if asked for.
pub(crate) fn address_block(party: &Party, blank_line_before_locality: bool) -> String {
    let mut lines: Vec<&str> = std::iter::once(party.name.as_str())
        .chain(party.contact_person.as_deref())
        .chain(party.extra_lines.iter().map(String::as_str))
        .chain(party.address.lines.iter().map(String::as_str))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let locality = locality(party);
    if !locality.is_empty() {
        if blank_line_before_locality && !lines.is_empty() {
            lines.push("");
        }
        lines.push(&locality);
    }
    let country = party.address.country.as_deref().unwrap_or("").trim();
    if !country.is_empty() {
        lines.push(country);
    }
    lines.join("\n")
}

fn party_value(party: &Party, field: PartyField) -> String {
    let opt = |text: &Option<String>| text.clone().unwrap_or_default();
    match field {
        PartyField::Name => party.name.clone(),
        PartyField::ContactPerson => opt(&party.contact_person),
        PartyField::AddressLines => party.address.lines.join("\n"),
        PartyField::StreetLine => party.address.lines.join(" "),
        PartyField::PostalCode => party.address.postal_code.clone(),
        PartyField::City => party.address.city.clone(),
        PartyField::LocalityLine => locality(party),
        PartyField::Country => opt(&party.address.country),
        PartyField::AddressBlock => address_block(party, false),
        PartyField::Phone => opt(&party.contacts.phone),
        PartyField::Fax => opt(&party.contacts.fax),
        PartyField::Email => opt(&party.contacts.email),
        PartyField::Website => opt(&party.contacts.website),
        PartyField::TaxNumber => opt(&party.tax_number),
        PartyField::VatId => opt(&party.vat_id),
        PartyField::BankName => opt(&party.bank.bank_name),
        PartyField::AccountHolder => opt(&party.bank.account_holder),
        PartyField::Iban => opt(&party.bank.iban),
        PartyField::Bic => opt(&party.bank.bic),
        PartyField::ExtraLines => party.extra_lines.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_numbers_are_grouped_only_when_they_are_digits() {
        let format = DocumentNumberFormat {
            groups: vec![2, 2],
            separator: " ".into(),
        };
        assert_eq!(document_number("26121042", None), "26121042");
        for (number, printed) in [
            ("26121042", "26 12 1042"),
            ("26121", "26 12 1"),
            ("2612", "2612"),
            ("", ""),
            ("DRAFT", "DRAFT"),
            ("RE-2026-1042", "RE-2026-1042"),
            ("２６１２１０４２", "２６１２１０４２"),
        ] {
            assert_eq!(document_number(number, Some(&format)), printed);
        }
    }
}

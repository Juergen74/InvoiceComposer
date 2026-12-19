//! Template expansion: the values of catalogue fields, formatted for print.

use super::format::{self, FormatError};
use crate::model::v1::{Adjustment, InvoiceDocument, Party, Position, TaxIdKind, VatLine};
use crate::theme::Formats;
use crate::theme::template::{
    AdjustmentField, Field, InfoField, PartyField, PartyRole, Piece, PositionField, Template,
    TotalsField, VatField,
};

/// The row a template is expanded for.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Row<'d> {
    None,
    Position(usize, &'d Position),
    Vat(usize, &'d VatLine),
    Adjustment(usize, &'d Adjustment),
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
    pub(crate) document: &'a InvoiceDocument,
    pub(crate) formats: &'a Formats,
    pub(crate) labels: &'a std::collections::BTreeMap<String, Template>,
    /// The page being laid out and the page count, once known.
    pub(crate) page: Option<(usize, usize)>,
}

impl Values<'_> {
    /// Expands a template for a row.
    pub(crate) fn expand(
        &self,
        template: &Template,
        row: Row<'_>,
    ) -> Result<Expanded, FormatError> {
        let mut expanded = Expanded {
            all_empty: true,
            ..Expanded::default()
        };
        self.expand_into(template, row, &mut expanded, true)?;
        Ok(expanded)
    }

    fn expand_into(
        &self,
        template: &Template,
        row: Row<'_>,
        out: &mut Expanded,
        labels: bool,
    ) -> Result<(), FormatError> {
        for piece in &template.pieces {
            match piece {
                Piece::Text(text) => push(&mut out.runs, text, false),
                Piece::Label(key) => {
                    if labels && let Some(label) = self.labels.get(key) {
                        self.expand_into(label, row, out, false)?;
                    }
                }
                Piece::Field { fields, .. } => {
                    out.has_field = true;
                    for field in fields {
                        let (value, path) = self.value(field, row)?;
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
        Ok(())
    }

    /// One field's value and data path.
    fn value(&self, field: &Field, row: Row<'_>) -> Result<(Runs, String), FormatError> {
        let document = self.document;
        let formats = self.formats;
        let currency = document.info.currency.as_str();
        let plain = |text: String| vec![(text, false)];
        let opt = |text: Option<&String>| plain(text.cloned().unwrap_or_default());
        let amount = |value: &crate::model::Decimal| format::amount(value, currency, formats);
        Ok(match field {
            Field::DocumentTitle => (plain(document.title.clone()), "title".into()),
            Field::Party(role, party_field) => {
                let party = match role {
                    PartyRole::Issuer => &document.issuer,
                    PartyRole::Recipient => &document.recipient,
                };
                (
                    plain(party_value(party, *party_field)),
                    format!("{}.{}", role.name(), party_path(*party_field)),
                )
            }
            Field::Info(info_field) => {
                let info = &document.info;
                let text = match info_field {
                    InfoField::Number => format::document_number(&info.number, formats),
                    InfoField::Date => format::date(info.date, formats),
                    InfoField::DueDate => info
                        .due_date
                        .map(|date| format::date(date, formats))
                        .unwrap_or_default(),
                    InfoField::Service => info
                        .service
                        .map(|service| format::service(service, formats))
                        .unwrap_or_default(),
                    InfoField::Currency => info.currency.as_str().to_owned(),
                    InfoField::Place => info.place.clone().unwrap_or_default(),
                    InfoField::BuyerReference => info.buyer_reference.clone().unwrap_or_default(),
                    InfoField::OrderReference => info.order_reference.clone().unwrap_or_default(),
                };
                let name = match info_field {
                    InfoField::Number => "number",
                    InfoField::Date => "date",
                    InfoField::DueDate => "due_date",
                    InfoField::Service => "service",
                    InfoField::Currency => "currency",
                    InfoField::Place => "place",
                    InfoField::BuyerReference => "buyer_reference",
                    InfoField::OrderReference => "order_reference",
                };
                (plain(text), format!("info.{name}"))
            }
            Field::PaymentTerms => (opt(document.payment.terms.as_ref()), "payment.terms".into()),
            Field::PaymentInstructions => (
                opt(document.payment.instructions.as_ref()),
                "payment.instructions".into(),
            ),
            Field::Totals(totals_field) => {
                let totals = &document.totals;
                let (value, name) = match totals_field {
                    TotalsField::NetTotal => (Some(&totals.net_total), "net_total"),
                    TotalsField::GrossTotal => (Some(&totals.gross_total), "gross_total"),
                    TotalsField::PaidAmount => (totals.paid_amount.as_ref(), "paid_amount"),
                    TotalsField::AmountDue => (totals.amount_due.as_ref(), "amount_due"),
                };
                let text = value.map(amount).transpose()?.unwrap_or_default();
                (plain(text), format!("totals.{name}"))
            }
            Field::Custom(key) => {
                let index = document.custom_fields.iter().position(|c| &c.key == key);
                let text = index
                    .map(|i| document.custom_fields[i].value.clone())
                    .unwrap_or_default();
                (plain(text), format!("custom_fields.{key}"))
            }
            // Outside the flow only (checked when the theme is loaded); the
            // flow is laid out before the page count is known.
            Field::PageNumber => (
                plain(
                    self.page
                        .map(|(number, _)| number.to_string())
                        .unwrap_or_default(),
                ),
                "page.number".into(),
            ),
            Field::PageCount => (
                plain(
                    self.page
                        .map(|(_, count)| count.to_string())
                        .unwrap_or_default(),
                ),
                "page.count".into(),
            ),
            Field::Position(position_field) => {
                let Row::Position(index, position) = row else {
                    return Ok((Vec::new(), String::new()));
                };
                let (runs, name) = match position_field {
                    PositionField::Number => (plain(position.number.clone()), "number"),
                    PositionField::Description => (
                        position
                            .description
                            .runs
                            .iter()
                            .map(|run| (run.text.clone(), run.bold))
                            .collect(),
                        "description",
                    ),
                    PositionField::Details => (opt(position.details.as_ref()), "details"),
                    PositionField::Service => (
                        plain(
                            position
                                .service
                                .map(|service| format::service(service, formats))
                                .unwrap_or_default(),
                        ),
                        "service",
                    ),
                    PositionField::Quantity => (
                        plain(format::number(
                            &position.quantity,
                            formats.quantity,
                            formats,
                        )),
                        "quantity",
                    ),
                    PositionField::Unit => (plain(format::unit(&position.unit, formats)), "unit"),
                    PositionField::UnitPrice => {
                        (plain(amount(&position.unit_price)?), "unit_price")
                    }
                    PositionField::VatRate => (
                        plain(format::number(&position.vat_rate, formats.rate, formats)),
                        "vat_rate",
                    ),
                    PositionField::TaxCategory => (
                        plain(
                            position
                                .tax_category
                                .as_ref()
                                .map(|c| c.code().to_owned())
                                .unwrap_or_default(),
                        ),
                        "tax_category",
                    ),
                    PositionField::TaxExemptionReason => (
                        opt(position.tax_exemption_reason.as_ref()),
                        "tax_exemption_reason",
                    ),
                    PositionField::NetAmount => {
                        (plain(amount(&position.net_amount)?), "net_amount")
                    }
                };
                (runs, format!("positions[{index}].{name}"))
            }
            Field::Vat(vat_field) => {
                let Row::Vat(index, line) = row else {
                    return Ok((Vec::new(), String::new()));
                };
                let (text, name) = match vat_field {
                    VatField::Rate => (format::number(&line.rate, formats.rate, formats), "rate"),
                    VatField::TaxableAmount => (amount(&line.taxable_amount)?, "taxable_amount"),
                    VatField::VatAmount => (amount(&line.vat_amount)?, "vat_amount"),
                    VatField::TaxCategory => (
                        line.tax_category
                            .as_ref()
                            .map(|c| c.code().to_owned())
                            .unwrap_or_default(),
                        "tax_category",
                    ),
                    VatField::ExemptionReason => (
                        line.exemption_reason.clone().unwrap_or_default(),
                        "exemption_reason",
                    ),
                };
                (plain(text), format!("totals.vat[{index}].{name}"))
            }
            Field::Adjustment(adjustment_field) => {
                let Row::Adjustment(index, adjustment) = row else {
                    return Ok((Vec::new(), String::new()));
                };
                let (text, name) = match adjustment_field {
                    AdjustmentField::Label => (adjustment.label.clone(), "label"),
                    AdjustmentField::Amount => (amount(&adjustment.amount)?, "amount"),
                    AdjustmentField::VatRate => (
                        adjustment
                            .vat_rate
                            .as_ref()
                            .map(|rate| format::number(rate, formats.rate, formats))
                            .unwrap_or_default(),
                        "vat_rate",
                    ),
                };
                (plain(text), format!("totals.adjustments[{index}].{name}"))
            }
        })
    }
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
        PartyField::AddressLines => "address.lines",
        PartyField::StreetLine => "address.lines",
        PartyField::PostalCode => "address.postal_code",
        PartyField::City => "address.city",
        PartyField::LocalityLine => "address.city",
        PartyField::CountryCode => "address.country_code",
        PartyField::CountryName => "address.country_name",
        PartyField::Phone => "contacts.phone",
        PartyField::Fax => "contacts.fax",
        PartyField::Email => "contacts.email",
        PartyField::Website => "contacts.website",
        PartyField::TaxNumber | PartyField::VatId => "tax_ids",
        PartyField::BankName | PartyField::AccountHolder | PartyField::Iban | PartyField::Bic => {
            "bank_accounts[0]"
        }
        PartyField::ExtraLines => "extra_lines",
    }
}

/// Postal code and city, as one line.
pub(crate) fn locality(party: &Party) -> String {
    let address = &party.address;
    [address.postal_code.trim(), address.city.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn party_value(party: &Party, field: PartyField) -> String {
    let tax_id = |kind: TaxIdKind| {
        party
            .tax_ids
            .iter()
            .find(|id| id.kind == kind)
            .map(|id| id.value.clone())
            .unwrap_or_default()
    };
    let bank = party.bank_accounts.first();
    let from_bank = |get: fn(&crate::model::v1::BankAccount) -> Option<&String>| {
        bank.and_then(get).cloned().unwrap_or_default()
    };
    match field {
        PartyField::Name => party.name.clone(),
        PartyField::ContactPerson => party.contact_person.clone().unwrap_or_default(),
        PartyField::AddressLines => party.address.lines.join("\n"),
        PartyField::StreetLine => party.address.lines.join(" "),
        PartyField::PostalCode => party.address.postal_code.clone(),
        PartyField::City => party.address.city.clone(),
        PartyField::LocalityLine => locality(party),
        PartyField::CountryCode => party
            .address
            .country_code
            .as_ref()
            .map(|code| code.as_str().to_owned())
            .unwrap_or_default(),
        PartyField::CountryName => party.address.country_name.clone().unwrap_or_default(),
        PartyField::Phone => party.contacts.phone.clone().unwrap_or_default(),
        PartyField::Fax => party.contacts.fax.clone().unwrap_or_default(),
        PartyField::Email => party.contacts.email.clone().unwrap_or_default(),
        PartyField::Website => party.contacts.website.clone().unwrap_or_default(),
        PartyField::TaxNumber => tax_id(TaxIdKind::TaxNumber),
        PartyField::VatId => tax_id(TaxIdKind::VatId),
        PartyField::BankName => from_bank(|b| b.bank_name.as_ref()),
        PartyField::AccountHolder => from_bank(|b| b.account_holder.as_ref()),
        PartyField::Iban => from_bank(|b| b.iban.as_ref()),
        PartyField::Bic => from_bank(|b| b.bic.as_ref()),
        PartyField::ExtraLines => party.extra_lines.join("\n"),
    }
}

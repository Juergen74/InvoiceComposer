//! Structural validation of a v1 document (`docs/INTEGRATION.md` §4.4).
//!
//! Checks only what rendering needs to be safe and consistent: a non-empty
//! invoice number, text limits (hostile input), a VAT breakdown without
//! duplicate (tax category, rate) entries, periods that do not end before
//! they start, and usable custom field keys. Version, decimal syntax, dates
//! and code shapes are already guaranteed by the types and the JSON parser.
//!
//! It does **not** check that amounts add up: that is InvoiceTool's and
//! StrictInvoice's job, and InvoiceComposer never calculates.

use std::collections::HashMap;

use super::{InvoiceDocument, Party, RichText, ServiceDate, TaxCategory};
use crate::model::{DocumentError, limits};

/// Checks `document`; returns the first problem found, in field order.
pub fn validate(document: &InvoiceDocument) -> Result<(), DocumentError> {
    let mut check = Check;
    check.text("title", &document.title)?;
    check.party("issuer", &document.issuer)?;
    check.party("recipient", &document.recipient)?;

    let info = &document.info;
    check.non_empty("info.number", &info.number)?;
    check.text("info.number", &info.number)?;
    if let Some(service) = &info.service {
        check.service("info.service", service)?;
    }
    check.optional("info.place", info.place.as_deref())?;
    check.optional("info.buyer_reference", info.buyer_reference.as_deref())?;
    check.optional("info.order_reference", info.order_reference.as_deref())?;

    check.count("positions", document.positions.len())?;
    for (i, position) in document.positions.iter().enumerate() {
        let path = format!("positions[{i}]");
        check.text(&format!("{path}.number"), &position.number)?;
        check.rich(&format!("{path}.description"), &position.description)?;
        check.optional(&format!("{path}.details"), position.details.as_deref())?;
        if let Some(service) = &position.service {
            check.service(&format!("{path}.service"), service)?;
        }
        check.text(&format!("{path}.unit"), &position.unit)?;
        check.optional(
            &format!("{path}.tax_exemption_reason"),
            position.tax_exemption_reason.as_deref(),
        )?;
    }

    let totals = &document.totals;
    check.count("totals.adjustments", totals.adjustments.len())?;
    for (i, adjustment) in totals.adjustments.iter().enumerate() {
        check.text(&format!("totals.adjustments[{i}].label"), &adjustment.label)?;
    }
    check.count("totals.vat", totals.vat.len())?;
    let mut groups: HashMap<(Option<&TaxCategory>, &str), usize> = HashMap::new();
    for (index, line) in totals.vat.iter().enumerate() {
        check.optional(
            &format!("totals.vat[{index}].exemption_reason"),
            line.exemption_reason.as_deref(),
        )?;
        // "19", "19.0" and "19.00" are the same rate: compare without
        // trailing fractional zeros (no rounding involved).
        let key = (line.tax_category.as_ref(), line.rate.trimmed());
        if let Some(&first_index) = groups.get(&key) {
            return Err(DocumentError::DuplicateVatEntry {
                index,
                first_index,
                tax_category: line.tax_category.as_ref().map(|c| c.code().to_owned()),
                rate: line.rate.as_str().to_owned(),
            });
        }
        groups.insert(key, index);
    }

    let payment = &document.payment;
    check.optional("payment.terms", payment.terms.as_deref())?;
    check.optional("payment.instructions", payment.instructions.as_deref())?;
    check.optional("payment.means_code", payment.means_code.as_deref())?;

    let texts = &document.texts;
    for (name, text) in [
        ("introduction", &texts.introduction),
        ("closing", &texts.closing),
        ("additional", &texts.additional),
    ] {
        if let Some(text) = text {
            check.rich(&format!("texts.{name}"), text)?;
        }
    }

    check.count("footer", document.footer.len())?;
    for (i, entry) in document.footer.iter().enumerate() {
        check.optional(&format!("footer[{i}].label"), entry.label.as_deref())?;
        check.text(&format!("footer[{i}].text"), &entry.text)?;
    }

    check.count("custom_fields", document.custom_fields.len())?;
    let mut keys: HashMap<&str, usize> = HashMap::new();
    for (i, field) in document.custom_fields.iter().enumerate() {
        let path = format!("custom_fields[{i}]");
        let key = field.key.as_str();
        let key_ok = (1..=64).contains(&key.len())
            && key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        if !key_ok {
            return Err(DocumentError::InvalidCustomFieldKey {
                path: format!("{path}.key"),
            });
        }
        if let Some(&first_index) = keys.get(key) {
            return Err(DocumentError::DuplicateCustomFieldKey {
                index: i,
                first_index,
                key: key.to_owned(),
            });
        }
        keys.insert(key, i);
        check.text(&format!("{path}.label"), &field.label)?;
        check.text(&format!("{path}.value"), &field.value)?;
    }
    Ok(())
}

struct Check;

impl Check {
    fn text(&mut self, path: &str, text: &str) -> Result<(), DocumentError> {
        let length = text.chars().count();
        if length > limits::MAX_TEXT_CHARS {
            return Err(DocumentError::TooLong {
                path: path.to_owned(),
                length,
                limit: limits::MAX_TEXT_CHARS,
            });
        }
        if text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(DocumentError::ControlCharacter {
                path: path.to_owned(),
            });
        }
        Ok(())
    }

    fn optional(&mut self, path: &str, text: Option<&str>) -> Result<(), DocumentError> {
        text.map_or(Ok(()), |text| self.text(path, text))
    }

    fn non_empty(&mut self, path: &str, text: &str) -> Result<(), DocumentError> {
        if text.trim().is_empty() {
            Err(DocumentError::EmptyField {
                path: path.to_owned(),
            })
        } else {
            Ok(())
        }
    }

    fn count(&mut self, path: &str, count: usize) -> Result<(), DocumentError> {
        if count > limits::MAX_ITEMS {
            Err(DocumentError::TooManyItems {
                path: path.to_owned(),
                count,
                limit: limits::MAX_ITEMS,
            })
        } else {
            Ok(())
        }
    }

    fn rich(&mut self, path: &str, text: &RichText) -> Result<(), DocumentError> {
        self.count(path, text.runs.len())?;
        for (i, run) in text.runs.iter().enumerate() {
            self.text(&format!("{path}[{i}].text"), &run.text)?;
        }
        Ok(())
    }

    fn service(&mut self, path: &str, service: &ServiceDate) -> Result<(), DocumentError> {
        match service {
            ServiceDate::Period(period) if period.start > period.end => {
                Err(DocumentError::InvalidPeriod {
                    path: path.to_owned(),
                })
            }
            _ => Ok(()),
        }
    }

    fn party(&mut self, path: &str, party: &Party) -> Result<(), DocumentError> {
        self.text(&format!("{path}.name"), &party.name)?;
        self.optional(
            &format!("{path}.contact_person"),
            party.contact_person.as_deref(),
        )?;
        let address = &party.address;
        self.count(&format!("{path}.address.lines"), address.lines.len())?;
        for (i, line) in address.lines.iter().enumerate() {
            self.text(&format!("{path}.address.lines[{i}]"), line)?;
        }
        self.text(&format!("{path}.address.postal_code"), &address.postal_code)?;
        self.text(&format!("{path}.address.city"), &address.city)?;
        self.optional(
            &format!("{path}.address.country_name"),
            address.country_name.as_deref(),
        )?;
        let contacts = &party.contacts;
        for (name, value) in [
            ("phone", &contacts.phone),
            ("fax", &contacts.fax),
            ("email", &contacts.email),
            ("website", &contacts.website),
        ] {
            self.optional(&format!("{path}.contacts.{name}"), value.as_deref())?;
        }
        self.count(&format!("{path}.tax_ids"), party.tax_ids.len())?;
        for (i, id) in party.tax_ids.iter().enumerate() {
            if let super::TaxIdKind::Other(label) = &id.kind {
                self.text(&format!("{path}.tax_ids[{i}].kind.other"), label)?;
            }
            self.text(&format!("{path}.tax_ids[{i}].value"), &id.value)?;
        }
        self.count(&format!("{path}.bank_accounts"), party.bank_accounts.len())?;
        for (i, account) in party.bank_accounts.iter().enumerate() {
            for (name, value) in [
                ("bank_name", &account.bank_name),
                ("account_holder", &account.account_holder),
                ("iban", &account.iban),
                ("bic", &account.bic),
            ] {
                self.optional(
                    &format!("{path}.bank_accounts[{i}].{name}"),
                    value.as_deref(),
                )?;
            }
        }
        self.count(&format!("{path}.extra_lines"), party.extra_lines.len())?;
        for (i, line) in party.extra_lines.iter().enumerate() {
            self.text(&format!("{path}.extra_lines[{i}]"), line)?;
        }
        Ok(())
    }
}

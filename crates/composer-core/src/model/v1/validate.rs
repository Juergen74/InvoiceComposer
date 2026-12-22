//! Structural validation of a print document (`docs/INTEGRATION.md` §4.4).
//!
//! Checks only what printing needs to be safe and complete: size limits
//! (hostile input), no control characters, one net and one gross total,
//! amounts that are not blank, and a page label whose placeholders exist.
//! An empty invoice number is allowed: a draft may have none.
//!
//! It does **not** check that amounts add up: they are text here. That is
//! InvoiceTool's and StrictInvoice's job.

use super::{Label, Party, PrintDocument, RichText, TotalRole};
use crate::model::{DocumentError, limits};

/// Checks `document`; returns the first problem found, in field order.
pub fn validate(document: &PrintDocument) -> Result<(), DocumentError> {
    text("title", &document.title)?;
    for (label, value) in &document.labels {
        text(&format!("labels.{label}"), value)?;
    }
    if let Some(page) = document.labels.get(&Label::Page) {
        page_label(page)?;
    }
    party("issuer", &document.issuer)?;
    party("recipient", &document.recipient)?;
    if let Some(delivery) = &document.delivery {
        party("delivery", delivery)?;
    }

    let info = &document.info;
    text("info.number", &info.number)?;
    text("info.date", &info.date)?;
    for (name, value) in [
        ("service", &info.service),
        ("due_date", &info.due_date),
        ("place", &info.place),
        ("buyer_reference", &info.buyer_reference),
        ("order_reference", &info.order_reference),
    ] {
        optional(&format!("info.{name}"), value.as_deref())?;
    }

    count("positions", document.positions.len())?;
    for (index, position) in document.positions.iter().enumerate() {
        let path = |name: &str| format!("positions[{index}].{name}");
        text(&path("number"), &position.number)?;
        rich(&path("description"), &position.description)?;
        optional(&path("details"), position.details.as_deref())?;
        optional(&path("service"), position.service.as_deref())?;
        text(&path("quantity"), &position.quantity)?;
        text(&path("unit"), &position.unit)?;
        text(&path("unit_price"), &position.unit_price)?;
        text(&path("vat_rate"), &position.vat_rate)?;
        amount(&path("net_amount"), &position.net_amount)?;
        amount(&path("running_total"), &position.running_total)?;
    }

    count("totals", document.totals.len())?;
    for (index, line) in document.totals.iter().enumerate() {
        text(&format!("totals[{index}].label"), &line.label)?;
        amount(&format!("totals[{index}].amount"), &line.amount)?;
        optional(&format!("totals[{index}].note"), line.note.as_deref())?;
    }
    for (role, required) in [
        (TotalRole::Net, true),
        (TotalRole::Gross, true),
        (TotalRole::Paid, false),
        (TotalRole::Due, false),
    ] {
        let count = document.totals.iter().filter(|l| l.role == role).count();
        if count > 1 || (required && count == 0) {
            return Err(DocumentError::TotalRows { role, count });
        }
    }

    optional("payment.terms", document.payment.terms.as_deref())?;
    optional(
        "payment.instructions",
        document.payment.instructions.as_deref(),
    )?;

    let texts = &document.texts;
    for (name, value) in [
        ("introduction", &texts.introduction),
        ("closing", &texts.closing),
        ("additional", &texts.additional),
    ] {
        if let Some(value) = value {
            rich(&format!("texts.{name}"), value)?;
        }
    }

    let images = &document.images;
    for (name, image) in [("logo", &images.logo), ("side_image", &images.side_image)] {
        if let Some(image) = image
            && image.len() > limits::MAX_IMAGE_BYTES
        {
            return Err(DocumentError::ImageTooLarge {
                path: format!("images.{name}"),
                size: image.len(),
                limit: limits::MAX_IMAGE_BYTES,
            });
        }
    }
    Ok(())
}

/// The page label may contain `{page}` and `{pages}`, and no other brace:
/// a mistyped placeholder would otherwise be printed on every page.
fn page_label(value: &str) -> Result<(), DocumentError> {
    let rest = value.replace("{page}", "").replace("{pages}", "");
    if rest.contains(['{', '}']) {
        return Err(DocumentError::PageLabel {
            value: value.to_owned(),
        });
    }
    Ok(())
}

fn text(path: &str, value: &str) -> Result<(), DocumentError> {
    let length = value.chars().count();
    if length > limits::MAX_TEXT_CHARS {
        return Err(DocumentError::TooLong {
            path: path.to_owned(),
            length,
            limit: limits::MAX_TEXT_CHARS,
        });
    }
    if value
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(DocumentError::ControlCharacter {
            path: path.to_owned(),
        });
    }
    Ok(())
}

fn optional(path: &str, value: Option<&str>) -> Result<(), DocumentError> {
    value.map_or(Ok(()), |value| text(path, value))
}

/// An amount that is always printed: text, not blank.
fn amount(path: &str, value: &str) -> Result<(), DocumentError> {
    if value.trim().is_empty() {
        return Err(DocumentError::EmptyField {
            path: path.to_owned(),
        });
    }
    text(path, value)
}

fn count(path: &str, count: usize) -> Result<(), DocumentError> {
    if count > limits::MAX_ITEMS {
        return Err(DocumentError::TooManyItems {
            path: path.to_owned(),
            count,
            limit: limits::MAX_ITEMS,
        });
    }
    Ok(())
}

fn rich(path: &str, value: &RichText) -> Result<(), DocumentError> {
    count(path, value.runs.len())?;
    for (index, run) in value.runs.iter().enumerate() {
        text(&format!("{path}[{index}].text"), &run.text)?;
    }
    Ok(())
}

fn party(path: &str, party: &Party) -> Result<(), DocumentError> {
    let address = &party.address;
    text(&format!("{path}.name"), &party.name)?;
    text(&format!("{path}.address.postal_code"), &address.postal_code)?;
    text(&format!("{path}.address.city"), &address.city)?;
    for (name, lines) in [
        ("address.lines", &address.lines),
        ("extra_lines", &party.extra_lines),
    ] {
        count(&format!("{path}.{name}"), lines.len())?;
        for (index, line) in lines.iter().enumerate() {
            text(&format!("{path}.{name}[{index}]"), line)?;
        }
    }
    for (name, value) in [
        ("contact_person", &party.contact_person),
        ("address.country", &address.country),
        ("contacts.phone", &party.contacts.phone),
        ("contacts.fax", &party.contacts.fax),
        ("contacts.email", &party.contacts.email),
        ("contacts.website", &party.contacts.website),
        ("tax_number", &party.tax_number),
        ("vat_id", &party.vat_id),
        ("bank.bank_name", &party.bank.bank_name),
        ("bank.account_holder", &party.bank.account_holder),
        ("bank.iban", &party.bank.iban),
        ("bank.bic", &party.bank.bic),
    ] {
        optional(&format!("{path}.{name}"), value.as_deref())?;
    }
    Ok(())
}

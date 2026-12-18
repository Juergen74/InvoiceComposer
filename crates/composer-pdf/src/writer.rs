//! Assembles the file (`docs/ARCHITECTURE.md` §8.1).
//!
//! Object numbers are assigned in one fixed order: catalog, page tree, pages
//! with their content streams, fonts (font-set order), images (image-set
//! order), output intent profile, metadata, attachment, Info. Only `BTreeMap`
//! and `Vec` feed the output, every number is quantised (`units`), dates come
//! from the caller, and the trailer `/ID` is a hash of everything before it
//! (guarantee G1).

use std::collections::{BTreeMap, BTreeSet};

use composer_core::display::{FontId, ImageId, LaidOutDocument, Primitive};
use pdf_writer::types::{AssociationKind, OutputIntentSubtype};
use pdf_writer::{Date, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use crate::content::{Resources, page_content};
use crate::font::{EmbeddedFont, GlyphUsage};
use crate::hash::Fnv128;
use crate::units::length;
use crate::xmp::{XmpData, packet};
use crate::{AfRelationship, AssociatedFile, PdfError, PdfOptions, Timestamp, XmpExtension};

/// The sRGB v2 "magic" profile from saucecontrol/Compact-ICC-Profiles
/// (CC0 1.0), the profile InvoiceTool uses for its output intent.
const SRGB_ICC: &[u8] = include_bytes!("../resources/sRGB-v2-magic.icc");

/// Output condition of the sRGB output intent.
const OUTPUT_CONDITION: &str = "sRGB IEC61966-2.1";

/// `Producer` and `xmp:CreatorTool`. No version number, so the same input
/// gives the same bytes across InvoiceComposer releases that write the same
/// objects.
const PRODUCER: &str = "InvoiceComposer";

pub(crate) fn write(document: &LaidOutDocument, options: &PdfOptions) -> Result<Vec<u8>, PdfError> {
    if document.pages.is_empty() {
        return Err(PdfError::NoPages);
    }
    check_options(options)?;

    // What the pages use.
    let mut usage: BTreeMap<FontId, GlyphUsage> = BTreeMap::new();
    let mut used_images: BTreeSet<ImageId> = BTreeSet::new();
    let mut page_fonts: Vec<BTreeSet<FontId>> = Vec::new();
    let mut page_images: Vec<BTreeSet<ImageId>> = Vec::new();
    let mut page_transparency: Vec<bool> = Vec::new();
    for page in &document.pages {
        let mut fonts = BTreeSet::new();
        let mut images = BTreeSet::new();
        let mut transparency = false;
        for item in &page.items {
            match &item.primitive {
                Primitive::GlyphRun { font, glyphs, .. } => {
                    if document.fonts.get(*font).is_none() {
                        return Err(PdfError::UnknownFont(*font));
                    }
                    let entry = usage.entry(*font).or_default();
                    for glyph in glyphs {
                        entry.add(glyph.glyph, &glyph.text);
                    }
                    fonts.insert(*font);
                }
                Primitive::Image { image, .. } => {
                    let raster = document
                        .images
                        .get(*image)
                        .ok_or(PdfError::UnknownImage(*image))?;
                    transparency |= raster.alpha().is_some();
                    used_images.insert(*image);
                    images.insert(*image);
                }
                _ => {}
            }
        }
        page_fonts.push(fonts);
        page_images.push(images);
        page_transparency.push(transparency);
    }

    let mut fonts = BTreeMap::new();
    for (id, glyphs) in usage {
        let face = document.fonts.get(id).ok_or(PdfError::UnknownFont(id))?;
        fonts.insert(id, EmbeddedFont::new(id, face, glyphs)?);
    }
    let image_names: BTreeMap<ImageId, String> = used_images
        .iter()
        .map(|&id| (id, format!("Im{}", id.index())))
        .collect();

    let mut next = Ref::new(1);
    let catalog_id = next.bump();
    let pages_id = next.bump();
    let page_ids: Vec<(Ref, Ref)> = document
        .pages
        .iter()
        .map(|_| (next.bump(), next.bump()))
        .collect();
    let font_ids: BTreeMap<FontId, Ref> = fonts.keys().map(|&id| (id, next.bump())).collect();
    let image_ids: BTreeMap<ImageId, Ref> =
        used_images.iter().map(|&id| (id, next.bump())).collect();

    let mut pdf = Pdf::new();
    pdf.set_version(1, 7);

    // Pages.
    pdf.pages(pages_id)
        .kids(page_ids.iter().map(|(page, _)| *page))
        .count(i32::try_from(page_ids.len()).unwrap_or(i32::MAX));
    let resources = Resources {
        fonts: &fonts,
        images: &image_names,
    };
    for (index, (page, (page_id, content_id))) in document.pages.iter().zip(&page_ids).enumerate() {
        let mut writer = pdf.page(*page_id);
        writer
            .parent(pages_id)
            .media_box(Rect::new(
                0.0,
                0.0,
                length(page.size.width),
                length(page.size.height),
            ))
            .contents(*content_id);
        let mut page_resources = writer.resources();
        if let Some(used) = page_fonts.get(index).filter(|used| !used.is_empty()) {
            let mut dict = page_resources.fonts();
            for id in used {
                if let (Some(font), Some(reference)) = (fonts.get(id), font_ids.get(id)) {
                    dict.pair(Name(font.resource.as_bytes()), *reference);
                }
            }
        }
        if let Some(used) = page_images.get(index).filter(|used| !used.is_empty()) {
            let mut dict = page_resources.x_objects();
            for id in used {
                if let (Some(name), Some(reference)) = (image_names.get(id), image_ids.get(id)) {
                    dict.pair(Name(name.as_bytes()), *reference);
                }
            }
        }
        page_resources.finish();
        if page_transparency.get(index).copied().unwrap_or(false) {
            writer.group().transparency().color_space().device_rgb();
        }
        writer.finish();
        let content = page_content(page, &resources)?;
        pdf.stream(*content_id, &crate::deflate(&content))
            .filter(Filter::FlateDecode);
    }

    // Fonts and images.
    for (id, font) in &fonts {
        if let Some(reference) = font_ids.get(id) {
            font.write(&mut pdf, *reference, &mut next)?;
        }
    }
    for (id, reference) in &image_ids {
        if let Some(image) = document.images.get(*id) {
            crate::image::write(&mut pdf, image, *reference, &mut next);
        }
    }

    // Output intent profile.
    let icc_id = next.bump();
    let icc = crate::deflate(SRGB_ICC);
    let mut profile = pdf.icc_profile(icc_id, &icc);
    profile.n(3).alternate_name(Name(b"DeviceRGB"));
    profile.filter(Filter::FlateDecode);
    profile.finish();

    // Metadata.
    let metadata = &document.metadata;
    let attachment = options.attachment.as_ref();
    let xmp = packet(&XmpData {
        title: metadata.title.as_deref(),
        author: metadata.author.as_deref(),
        subject: metadata.subject.as_deref(),
        language: metadata.language.as_ref().map(|tag| tag.as_str()),
        producer: PRODUCER,
        creator_tool: PRODUCER,
        timestamp: options.timestamp,
        extension: options
            .xmp_extension
            .as_ref()
            .zip(attachment.map(|file| file.file_name.as_str())),
    });
    let metadata_id = next.bump();
    pdf.metadata(metadata_id, xmp.as_bytes());

    // Attachment.
    let attachment_ids = attachment.map(|file| (file, next.bump(), next.bump()));
    if let Some((file, spec_id, data_id)) = attachment_ids {
        write_attachment(&mut pdf, file, spec_id, data_id);
    }

    // Info, consistent with the XMP packet.
    let info_id = next.bump();
    let mut info = pdf.document_info(info_id);
    if let Some(title) = &metadata.title {
        info.title(TextStr(title));
    }
    if let Some(author) = &metadata.author {
        info.author(TextStr(author));
    }
    if let Some(subject) = &metadata.subject {
        info.subject(TextStr(subject));
    }
    info.creator(TextStr(PRODUCER)).producer(TextStr(PRODUCER));
    if let Some(timestamp) = options.timestamp {
        info.creation_date(pdf_date(timestamp))
            .modified_date(pdf_date(timestamp));
    }
    info.finish();

    // Catalog.
    let mut catalog = pdf.catalog(catalog_id);
    catalog.pages(pages_id).metadata(metadata_id);
    if let Some(language) = &metadata.language {
        catalog.lang(TextStr(language.as_str()));
    }
    if metadata.title.is_some() {
        catalog.viewer_preferences().display_doc_title(true);
    }
    catalog
        .output_intents()
        .push()
        .subtype(OutputIntentSubtype::PDFA)
        .output_condition_identifier(TextStr(OUTPUT_CONDITION))
        .info(TextStr(OUTPUT_CONDITION))
        .dest_output_profile(icc_id);
    if let Some((file, spec_id, _)) = attachment_ids {
        catalog
            .names()
            .embedded_files()
            .names()
            .insert(Str(file.file_name.as_bytes()), spec_id);
        catalog.insert(Name(b"AF")).array().item(spec_id);
    }
    catalog.finish();

    // The ID hashes every object written, the options' bytes included.
    let id = Fnv128::new().write(pdf.as_bytes()).digest().to_vec();
    pdf.set_file_id((id.clone(), id));
    Ok(pdf.finish())
}

fn write_attachment(pdf: &mut Pdf, file: &AssociatedFile, spec_id: Ref, data_id: Ref) {
    let mut spec = pdf.file_spec(spec_id);
    spec.path(Str(file.file_name.as_bytes()))
        .unic_file(TextStr(&file.file_name));
    if let Some(description) = &file.description {
        spec.description(TextStr(description));
    }
    spec.embedded_file_with_unicode(data_id)
        .association_kind(match file.relationship {
            AfRelationship::Source => AssociationKind::Source,
            AfRelationship::Data => AssociationKind::Data,
            AfRelationship::Alternative => AssociationKind::Alternative,
            AfRelationship::Supplement => AssociationKind::Supplement,
            AfRelationship::Unspecified => AssociationKind::Unspecified,
        });
    spec.finish();

    let compressed = crate::deflate(&file.data);
    let mut embedded = pdf.embedded_file(data_id, &compressed);
    embedded.subtype(Name(file.mime_type.as_bytes()));
    embedded
        .params()
        .size(i32::try_from(file.data.len()).unwrap_or(i32::MAX))
        .modification_date(pdf_date(file.modified));
    embedded.filter(Filter::FlateDecode);
    embedded.finish();
}

fn pdf_date(timestamp: Timestamp) -> Date {
    let date = timestamp.date();
    let (hour, minute, second) = timestamp.time();
    Date::new(date.year())
        .month(date.month())
        .day(date.day())
        .hour(hour)
        .minute(minute)
        .second(second)
        .utc_offset_hour(0)
        .utc_offset_minute(0)
}

/// Checks what the options ask for before anything is written.
fn check_options(options: &PdfOptions) -> Result<(), PdfError> {
    if let Some(file) = &options.attachment {
        let name_ok = !file.file_name.is_empty()
            && file.file_name.len() <= 255
            && !file
                .file_name
                .chars()
                .any(|c| c.is_control() || c == '/' || c == '\\');
        if !name_ok {
            return Err(PdfError::InvalidAttachment {
                reason: format!("file name {:?} is not a plain file name", file.file_name),
            });
        }
        let mime_ok = file
            .mime_type
            .split_once('/')
            .is_some_and(|(kind, subtype)| {
                let token = |s: &str| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&b))
                };
                token(kind) && token(subtype)
            });
        if !mime_ok {
            return Err(PdfError::InvalidAttachment {
                reason: format!("MIME type {:?} is not type/subtype", file.mime_type),
            });
        }
        if i32::try_from(file.data.len()).is_err() {
            return Err(PdfError::InvalidAttachment {
                reason: "the file is larger than 2 GiB".into(),
            });
        }
    }
    if let Some(XmpExtension::FacturX {
        version,
        conformance_level,
        ..
    }) = &options.xmp_extension
    {
        if options.attachment.is_none() {
            return Err(PdfError::InvalidAttachment {
                reason: "Factur-X metadata needs the XML attachment".into(),
            });
        }
        if version.trim().is_empty() || conformance_level.trim().is_empty() {
            return Err(PdfError::InvalidAttachment {
                reason: "Factur-X version and conformance level must not be empty".into(),
            });
        }
    }
    Ok(())
}

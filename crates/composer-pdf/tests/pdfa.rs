//! M3 acceptance: every fixture is PDF/A-3b `Compliant` according to
//! StrictPDF, text is extractable through `ToUnicode`, the attachment comes
//! back unchanged, and output is byte-identical (guarantee G1).
//!
//! The expected files in `tests/expected/` are compared byte for byte on
//! every CI platform. After an intended change, rewrite them with
//! `INVOICECOMPOSER_BLESS=1 cargo test -p composer-pdf --test pdfa`, check
//! them, and review the diff. `INVOICECOMPOSER_PDF_OUT=<dir>` also writes the
//! files there for a viewer.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::path::Path;

use common::pdf::{extract_runs, objects};
use common::{
    assert_compliant, combined, expected_runs, factur_x_options, factur_x_xml, fixtures, keep,
    lato, source_sans, write,
};
use composer_core::display::{FontId, ImageId, Item, LaidOutDocument, Primitive, SourceTag};
use composer_pdf::{AssociatedFile, PdfError, PdfOptions, write_pdf};

#[test]
fn every_fixture_is_pdfa_3b_compliant() {
    for (name, document, options) in fixtures() {
        let bytes = write(&document, &options);
        keep(name, &bytes);
        assert_compliant(name, &bytes);
    }
}

#[test]
fn output_is_byte_identical_and_matches_the_expected_files() {
    let bless = std::env::var_os("INVOICECOMPOSER_BLESS").is_some();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expected");
    for (name, document, options) in fixtures() {
        let first = write(&document, &options);
        let second = write(&document.clone(), &options.clone());
        assert!(first == second, "{name}: two runs differ");
        let path = dir.join(format!("{name}.pdf"));
        if bless {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &first).unwrap();
        } else {
            let expected = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("{}: {e} (bless to create it)", path.display()));
            assert!(
                first == expected,
                "{name}: output differs from {} ({} vs {} bytes)",
                path.display(),
                first.len(),
                expected.len()
            );
        }
    }
}

#[test]
fn text_is_extracted_through_to_unicode() {
    for (name, document, options) in fixtures() {
        let bytes = write(&document, &options);
        let expected = expected_runs(&document);
        assert_eq!(extract_runs(&bytes), expected, "{name}");
        if name != "png" && name != "paths" && name != "two-pages" {
            assert!(!expected.is_empty(), "{name}: no text");
        }
    }
    // The sample text survives in full, umlauts, € and the "fi" ligature
    // included.
    let runs = extract_runs(&write(&common::truetype(), &PdfOptions::default()));
    let joined = runs.join("\n");
    for needle in ["Wäsche", "Größe", "1.234,56 €", "offizielle", "AVATAR"] {
        assert!(joined.contains(needle), "{needle} missing in {joined}");
    }
}

#[test]
fn fonts_are_subsetted_cid_fonts() {
    for (name, document, format, original) in [
        (
            "truetype",
            common::truetype(),
            "/FontFile2",
            lato().data().len(),
        ),
        (
            "cff",
            common::cff(),
            "/FontFile3",
            source_sans().data().len(),
        ),
    ] {
        let bytes = write(&document, &PdfOptions::default());
        let objects = objects(&bytes);
        let descriptors: Vec<_> = objects
            .values()
            .filter(|o| o.text.contains("/Type /FontDescriptor"))
            .collect();
        assert!(!descriptors.is_empty(), "{name}");
        for descriptor in descriptors {
            assert!(
                descriptor.text.contains(format),
                "{name}: {}",
                descriptor.text
            );
            let font_name = descriptor.value("FontName").unwrap();
            assert_eq!(
                font_name.as_bytes()[7],
                b'+',
                "{name}: subset tag in {font_name}"
            );
            let file = descriptor
                .reference(&format[1..])
                .map(|n| objects[&n].data())
                .unwrap();
            assert!(
                file.len() * 4 < original,
                "{name}: font program of {} bytes is not a subset of {original}",
                file.len()
            );
        }
        let type0 = objects
            .values()
            .find(|o| o.text.contains("/Subtype /Type0"))
            .unwrap();
        assert_eq!(type0.value("Encoding").as_deref(), Some("/Identity-H"));
        assert!(type0.reference("ToUnicode").is_some());
    }
}

#[test]
fn the_factur_x_attachment_is_associated_and_unchanged() {
    let bytes = write(&combined(), &factur_x_options());
    let objects = objects(&bytes);
    let catalog = objects
        .values()
        .find(|o| o.text.contains("/Type /Catalog"))
        .unwrap();
    assert!(catalog.text.contains("/EmbeddedFiles"), "{}", catalog.text);
    assert!(catalog.text.contains("(factur-x.xml)"), "{}", catalog.text);
    let af = catalog.text.split("/AF").nth(1).unwrap();
    let spec_number: u32 = af
        .trim_start()
        .trim_start_matches('[')
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let spec = &objects[&spec_number];
    assert!(spec.text.contains("/Type /Filespec"), "{}", spec.text);
    assert_eq!(
        spec.value("AFRelationship").as_deref(),
        Some("/Alternative")
    );
    assert!(spec.text.contains("/F (factur-x.xml)"), "{}", spec.text);
    assert!(spec.text.contains("/UF (factur-x.xml)"), "{}", spec.text);
    let file = objects
        .values()
        .find(|o| o.text.contains("/Type /EmbeddedFile"))
        .unwrap();
    assert_eq!(file.value("Subtype").as_deref(), Some("/text#2Fxml"));
    assert!(
        file.text.contains("/ModDate (D:20261218123000Z)"),
        "{}",
        file.text
    );
    assert_eq!(file.data(), factur_x_xml(), "attachment bytes changed");
    let metadata = objects
        .values()
        .find(|o| o.text.contains("/Type /Metadata"))
        .unwrap();
    let xmp = String::from_utf8(metadata.data()).unwrap();
    for needle in [
        "<pdfaid:part>3</pdfaid:part>",
        "<pdfaid:conformance>B</pdfaid:conformance>",
        "<pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>",
        "<pdfaSchema:prefix>fx</pdfaSchema:prefix>",
        "<fx:DocumentType>INVOICE</fx:DocumentType>",
        "<fx:DocumentFileName>factur-x.xml</fx:DocumentFileName>",
        "<fx:Version>1.0</fx:Version>",
        "<fx:ConformanceLevel>EN 16931</fx:ConformanceLevel>",
        "<xmp:CreateDate>2026-12-18T12:30:00Z</xmp:CreateDate>",
    ] {
        assert!(xmp.contains(needle), "{needle} missing in XMP");
    }
    let intent = catalog.text.split("/OutputIntents").nth(1).unwrap();
    assert!(intent.contains("/S /GTS_PDFA1"), "{intent}");
    assert!(intent.contains("(sRGB IEC61966-2.1)"), "{intent}");
}

/// StrictPDF reads the attachment back as a reader would: one associated
/// file, the Factur-X file of the document, with the bytes that were
/// written and the Factur-X XMP values.
#[test]
fn strictpdf_reads_the_factur_x_attachment_back() {
    let bytes = write(&combined(), &factur_x_options());
    let report = strictpdf::Validator::pdfa3b()
        .with_associated_files(true)
        .validate(&bytes);
    assert!(report.is_compliant(), "{}", report.status);
    let files = report.associated_files.as_ref().unwrap();
    assert!(files.incomplete.is_none(), "{:?}", files.incomplete);
    assert_eq!(files.files.len(), 1);
    let file = &files.files[0];
    assert_eq!(file.name(), Some("factur-x.xml"));
    assert!(file.associated_with_document && file.in_embedded_files);
    assert_eq!(file.mime_type.as_deref(), Some("text/xml"));
    let xml = factur_x_xml();
    assert_eq!(file.data(), Some(xml.as_slice()));
    assert_eq!(
        files.factur_x_xml().and_then(|file| file.data()),
        Some(xml.as_slice())
    );
    let fx = files.factur_x.as_ref().unwrap();
    assert_eq!(fx.document_file_name.as_deref(), Some("factur-x.xml"));
    assert_eq!(fx.document_type.as_deref(), Some("INVOICE"));
    assert_eq!(fx.conformance_level.as_deref(), Some("EN 16931"));
}

#[test]
fn bad_references_and_options_are_typed_errors() {
    let mut document = LaidOutDocument::new(vec![composer_core::display::Page::new(
        composer_core::display::Size::A4,
    )]);
    let tag = SourceTag::new("x", common::rect(0, 0, 1, 1));
    document.pages[0].items.push(Item::new(
        tag.clone(),
        Primitive::Image {
            image: ImageId::default(),
            rect: common::rect(0, 0, 1, 1),
        },
    ));
    assert_eq!(
        write_pdf(&document, &PdfOptions::default()),
        Err(PdfError::UnknownImage(ImageId::default()))
    );
    document.pages[0].items = vec![Item::new(
        tag,
        Primitive::GlyphRun {
            font: FontId::default(),
            size: composer_core::text::FontSize::from_points(10),
            color: composer_core::display::Rgb::new(0, 0, 0),
            origin: common::point(10, 10),
            glyphs: Vec::new(),
        },
    )];
    assert_eq!(
        write_pdf(&document, &PdfOptions::default()),
        Err(PdfError::UnknownFont(FontId::default()))
    );

    let page_only = LaidOutDocument::new(vec![composer_core::display::Page::new(
        composer_core::display::Size::A4,
    )]);
    let mut options = factur_x_options();
    options.attachment = None;
    assert!(matches!(
        write_pdf(&page_only, &options),
        Err(PdfError::InvalidAttachment { .. })
    ));
    let mut options = PdfOptions::default();
    let mut file = AssociatedFile::factur_x(b"<x/>".to_vec(), common::timestamp());
    file.mime_type = "xml".to_owned();
    options.attachment = Some(file);
    assert!(matches!(
        write_pdf(&page_only, &options),
        Err(PdfError::InvalidAttachment { .. })
    ));
    // An empty page is fine on its own.
    assert_compliant("empty", &write(&page_only, &PdfOptions::default()));
}

/// The harness itself: StrictPDF does reject a copy with a wrong PDF/A part
/// or without the output intent, so the `Compliant` results above mean
/// something.
#[test]
fn strictpdf_rejects_broken_copies() {
    let bytes = write(&combined(), &factur_x_options());
    for (from, to) in [
        (&b"<pdfaid:part>3"[..], &b"<pdfaid:part>2"[..]),
        (&b"/OutputIntents"[..], &b"/OutputIntentX"[..]),
    ] {
        let at = bytes.windows(from.len()).position(|w| w == from).unwrap();
        let mut broken = bytes.clone();
        broken[at..at + to.len()].copy_from_slice(to);
        let report = strictpdf::validate_pdfa3b(&broken);
        assert!(
            !report.is_compliant(),
            "{} accepted",
            String::from_utf8_lossy(to)
        );
    }
}

/// Tracked limitation L1: one glyph for space and no-break space. The
/// first text seen goes into `ToUnicode`; the other uses are wrapped in
/// `/ActualText` spans, so extraction returns each character as set.
#[test]
fn no_break_spaces_survive_extraction_through_actual_text() {
    let face = source_sans();
    assert_eq!(
        face.glyph_for_char(' '),
        face.glyph_for_char('\u{a0}'),
        "the fixture needs a font that shares the glyph"
    );
    let document = common::nbsp();
    let bytes = write(&document, &PdfOptions::default());
    assert_compliant("nbsp", &bytes);
    let runs = extract_runs(&bytes);
    assert_eq!(runs, expected_runs(&document));
    assert!(runs[0].contains("1.234,56\u{a0}€"), "{runs:?}");
    assert!(runs[0].contains("26 12 0007"), "{runs:?}");
    // The first use (a space) goes into `ToUnicode`; each no-break space
    // gets a span.
    let objects = objects(&bytes);
    let spans: usize = objects
        .values()
        .map(|object| {
            let data = object.data();
            String::from_utf8_lossy(&data)
                .matches("/ActualText")
                .count()
        })
        .sum();
    assert_eq!(spans, 4, "one span per no-break space");
}

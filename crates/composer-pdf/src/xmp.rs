//! The XMP metadata packet (`docs/ARCHITECTURE.md` §8.1, §8.4).
//!
//! Written by hand, as one fixed template: PDF/A identification
//! (`pdfaid:part 3`, `conformance B`), the document metadata mirrored in the
//! Info dictionary, and, for a Factur-X attachment, the PDF/A extension
//! schema description of the `fx:` namespace followed by the `fx:`
//! properties, in the form of the Factur-X specification's XMP example
//! (as InvoiceTool's `facturx.rs` writes it today).

use std::fmt::Write as _;

use crate::{FacturXDocumentType, Timestamp, XmpExtension};

/// The Factur-X namespace (Factur-X 1.0 specification, 6.3.1).
pub(crate) const FACTURX_NAMESPACE: &str = "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#";

/// What the packet describes. Every value is also written to the Info
/// dictionary, so both always agree.
#[derive(Debug)]
pub(crate) struct XmpData<'a> {
    pub(crate) title: Option<&'a str>,
    pub(crate) author: Option<&'a str>,
    pub(crate) subject: Option<&'a str>,
    pub(crate) language: Option<&'a str>,
    pub(crate) producer: &'a str,
    pub(crate) creator_tool: &'a str,
    pub(crate) timestamp: Option<Timestamp>,
    /// The extension and the attachment's file name.
    pub(crate) extension: Option<(&'a XmpExtension, &'a str)>,
}

/// The packet, UTF-8, with a byte-order mark in the `begin` attribute.
pub(crate) fn packet(data: &XmpData<'_>) -> String {
    let mut xmp = String::new();
    xmp.push_str("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
    xmp.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n");
    xmp.push_str("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");

    xmp.push_str(
        "<rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n\
         <pdfaid:part>3</pdfaid:part>\n\
         <pdfaid:conformance>B</pdfaid:conformance>\n\
         </rdf:Description>\n",
    );

    xmp.push_str(
        "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
         <dc:format>application/pdf</dc:format>\n",
    );
    if let Some(title) = data.title {
        let _ = writeln!(
            xmp,
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>",
            escape(title)
        );
    }
    if let Some(author) = data.author {
        let _ = writeln!(
            xmp,
            "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>",
            escape(author)
        );
    }
    if let Some(subject) = data.subject {
        let _ = writeln!(
            xmp,
            "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>",
            escape(subject)
        );
    }
    if let Some(language) = data.language {
        let _ = writeln!(
            xmp,
            "<dc:language><rdf:Bag><rdf:li>{}</rdf:li></rdf:Bag></dc:language>",
            escape(language)
        );
    }
    xmp.push_str("</rdf:Description>\n");

    xmp.push_str("<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n");
    let _ = writeln!(
        xmp,
        "<xmp:CreatorTool>{}</xmp:CreatorTool>",
        escape(data.creator_tool)
    );
    if let Some(timestamp) = data.timestamp {
        let date = iso_date(timestamp);
        let _ = writeln!(xmp, "<xmp:CreateDate>{date}</xmp:CreateDate>");
        let _ = writeln!(xmp, "<xmp:ModifyDate>{date}</xmp:ModifyDate>");
        let _ = writeln!(xmp, "<xmp:MetadataDate>{date}</xmp:MetadataDate>");
    }
    xmp.push_str("</rdf:Description>\n");

    let _ = write!(
        xmp,
        "<rdf:Description rdf:about=\"\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">\n\
         <pdf:Producer>{}</pdf:Producer>\n\
         </rdf:Description>\n",
        escape(data.producer)
    );

    if let Some((
        XmpExtension::FacturX {
            document_type,
            version,
            conformance_level,
        },
        file_name,
    )) = data.extension
    {
        facturx(
            &mut xmp,
            *document_type,
            version,
            conformance_level,
            file_name,
        );
    }

    xmp.push_str("</rdf:RDF>\n</x:xmpmeta>\n");
    // Padding lets editors update the packet in place.
    for _ in 0..20 {
        xmp.push_str(&" ".repeat(99));
        xmp.push('\n');
    }
    xmp.push_str("<?xpacket end=\"w\"?>");
    xmp
}

fn facturx(
    xmp: &mut String,
    document_type: FacturXDocumentType,
    version: &str,
    conformance_level: &str,
    file_name: &str,
) {
    const PROPERTIES: [(&str, &str); 4] = [
        ("DocumentFileName", "The name of the embedded XML document"),
        (
            "DocumentType",
            "The type of the hybrid document in capital letters, e.g. INVOICE or ORDER",
        ),
        (
            "Version",
            "The actual version of the standard applying to the embedded XML document",
        ),
        (
            "ConformanceLevel",
            "The conformance level of the embedded XML document",
        ),
    ];
    let _ = write!(
        xmp,
        "<rdf:Description rdf:about=\"\" \
         xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" \
         xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" \
         xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">\n\
         <pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType=\"Resource\">\n\
         <pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>\n\
         <pdfaSchema:namespaceURI>{FACTURX_NAMESPACE}</pdfaSchema:namespaceURI>\n\
         <pdfaSchema:prefix>fx</pdfaSchema:prefix>\n\
         <pdfaSchema:property><rdf:Seq>\n"
    );
    for (name, description) in PROPERTIES {
        let _ = writeln!(
            xmp,
            "<rdf:li rdf:parseType=\"Resource\">\
             <pdfaProperty:name>{name}</pdfaProperty:name>\
             <pdfaProperty:valueType>Text</pdfaProperty:valueType>\
             <pdfaProperty:category>external</pdfaProperty:category>\
             <pdfaProperty:description>{description}</pdfaProperty:description>\
             </rdf:li>"
        );
    }
    xmp.push_str(
        "</rdf:Seq></pdfaSchema:property>\n\
         </rdf:li></rdf:Bag></pdfaExtension:schemas>\n\
         </rdf:Description>\n",
    );
    let _ = write!(
        xmp,
        "<rdf:Description rdf:about=\"\" xmlns:fx=\"{FACTURX_NAMESPACE}\">\n\
         <fx:DocumentType>{}</fx:DocumentType>\n\
         <fx:DocumentFileName>{}</fx:DocumentFileName>\n\
         <fx:Version>{}</fx:Version>\n\
         <fx:ConformanceLevel>{}</fx:ConformanceLevel>\n\
         </rdf:Description>\n",
        document_type_name(document_type),
        escape(file_name),
        escape(version),
        escape(conformance_level),
    );
}

fn document_type_name(document_type: FacturXDocumentType) -> &'static str {
    match document_type {
        FacturXDocumentType::Invoice => "INVOICE",
        FacturXDocumentType::Order => "ORDER",
        FacturXDocumentType::OrderResponse => "ORDER_RESPONSE",
        FacturXDocumentType::OrderChange => "ORDER_CHANGE",
    }
}

/// `YYYY-MM-DDThh:mm:ssZ`.
pub(crate) fn iso_date(timestamp: Timestamp) -> String {
    let (hour, minute, second) = timestamp.time();
    format!("{}T{hour:02}:{minute:02}:{second:02}Z", timestamp.date())
}

/// XML character data and attribute escaping.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaping_covers_markup() {
        assert_eq!(
            escape("A & B <c> \"d\" 'e'"),
            "A &amp; B &lt;c&gt; &quot;d&quot; &apos;e&apos;"
        );
    }
}

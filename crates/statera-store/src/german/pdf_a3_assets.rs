//! ISO 19005-3 (`PDF/A-3b`) embedded assets & XMP extension schema for `ZUGFeRD 2.3` / `Factur-X`.
//!
//! Assets:
//! - `assets/liberation_sans_winansi.ttf` & `assets/liberation_mono_winansi.ttf` (Liberation Fonts, SIL OFL 1.1)
//! - `assets/sRGB.icc` (Argyll CMS IEC sRGB v2 profile, zlib/public domain)

use super::xml_escape;

pub const LIBERATION_SANS_TTF: &[u8] = include_bytes!("assets/liberation_sans_winansi.ttf");
pub const LIBERATION_MONO_TTF: &[u8] = include_bytes!("assets/liberation_mono_winansi.ttf");
pub const SRGB_ICC_PROFILE: &[u8] = include_bytes!("assets/sRGB.icc");

pub const SANS_WIDTHS: &str = "278 278 355 556 556 889 667 191 333 333 389 584 278 333 278 278 556 556 556 556 556 556 556 556 556 556 278 278 584 584 584 556 1015 667 667 722 722 667 611 778 722 278 500 667 556 833 722 778 667 778 722 667 611 722 667 944 667 667 611 278 278 278 469 556 333 556 556 500 556 556 278 556 556 222 222 500 222 833 556 556 556 556 333 500 278 556 500 722 500 500 500 334 260 334 584 750 556 750 222 750 333 750 750 750 750 750 750 750 750 750 750 750 750 222 222 333 333 350 556 1000 750 750 750 750 750 750 750 750 278 333 556 556 556 556 260 556 333 737 370 556 584 333 737 552 400 549 333 333 333 576 537 333 333 333 365 556 834 834 834 611 667 667 667 667 667 667 1000 722 667 667 667 667 278 278 278 278 722 722 778 778 778 778 778 584 778 722 722 722 722 667 667 611 556 556 556 556 556 556 889 500 556 556 556 556 278 278 278 278 556 556 556 556 556 556 556 549 611 556 556 556 556 500 556 500";

pub fn mono_widths() -> String {
    std::iter::repeat_n("600", 224).collect::<Vec<_>>().join(" ")
}

/// Build an ISO 19005-3 (`PDF/A-3b`) compliant XMP metadata packet with full `Factur-X 1.0`
/// `pdfaExtension:schemas` property declarations (`DocumentFileName`, `DocumentType`, `Version`,
/// `ConformanceLevel`) and consistent `dc:title`/`dc:creator`/`pdf:Producer` values.
pub fn build_xmp_pdfa3b(
    title: &str,
    author: &str,
    invoice_no: &str,
    producer: &str,
    is_quote: bool,
    _is_credit_note: bool,
) -> String {
    // Factur-X 1.0 / ZUGFeRD 2.3 BR-HYBRID-06: fx:DocumentType MUST always be "INVOICE"
    // (including for type-381 credit notes, which are marked via <ram:TypeCode>381</ram:TypeCode> inside factur-x.xml).
    let fx_block = if is_quote {
        String::new()
    } else {
        "    <rdf:Description rdf:about=\"\" xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">\n\
      <pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType=\"Resource\">\n\
        <pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema>\n\
        <pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI>\n\
        <pdfaSchema:prefix>fx</pdfaSchema:prefix>\n\
        <pdfaSchema:property><rdf:Seq>\n\
          <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>DocumentFileName</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The name of the embedded XML document</pdfaProperty:description></rdf:li>\n\
          <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>DocumentType</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The type of the hybrid document (INVOICE)</pdfaProperty:description></rdf:li>\n\
          <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>Version</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The actual version of the standard applying to the embedded XML document</pdfaProperty:description></rdf:li>\n\
          <rdf:li rdf:parseType=\"Resource\"><pdfaProperty:name>ConformanceLevel</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The conformance level of the embedded XML document</pdfaProperty:description></rdf:li>\n\
        </rdf:Seq></pdfaSchema:property>\n\
      </rdf:li></rdf:Bag></pdfaExtension:schemas>\n\
    </rdf:Description>\n\
    <rdf:Description rdf:about=\"\" xmlns:fx=\"urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#\">\n\
      <fx:DocumentType>INVOICE</fx:DocumentType>\n\
      <fx:DocumentFileName>factur-x.xml</fx:DocumentFileName>\n\
      <fx:Version>1.0</fx:Version>\n\
      <fx:ConformanceLevel>EN 16931</fx:ConformanceLevel>\n\
    </rdf:Description>\n".to_owned()
    };
    format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
  <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
    <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n\
      <pdfaid:part>3</pdfaid:part>\n\
      <pdfaid:conformance>B</pdfaid:conformance>\n\
    </rdf:Description>\n\
    <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
      <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n\
      <dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n\
      <dc:identifier>{}</dc:identifier>\n\
    </rdf:Description>\n\
    <rdf:Description rdf:about=\"\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">\n\
      <pdf:Producer>{}</pdf:Producer>\n\
    </rdf:Description>\n{fx_block}  </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>",
        xml_escape(title),
        xml_escape(author),
        xml_escape(invoice_no),
        xml_escape(producer),
    )
}

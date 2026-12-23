//! Unit tests for Wave 1.3a German/EU open-standard fiscal, banking, e-invoice & `PAdES` suite.

use std::io::Cursor;

use statera_core::idempotency::InvoiceLine;
use statera_core::ledger::MoveState;
use statera_core::security::ConsolidationMode;
use zip::ZipArchive;

use crate::db::StateraDb;
use crate::german::{
    DeInvoiceExtended, DeInvoiceSpec, ElsterKasseSpec, ElsterOssRow, ElsterZmRow, PadesSignSpec,
    QuoteDisplayMode, SepaCreditTransfer, SepaDirectDebitItem, build_de_invoice_move,
    build_gobd_z3_zip, lint_datev_extf_csv, parse_camt053_entries, render_datev_extf_csv,
    render_din5008_zugferd_pdfa3, render_elster_kasse_146a_xml, render_elster_oss_xml,
    render_elster_ustva_xml, render_elster_zm_xml, render_facturx_cii_xml, render_pades_signed_pdf,
    render_sepa_pain001_batch_xml, render_sepa_pain008_batch_xml, render_xrechnung_ubl_xml,
};

#[test]
fn xrechnung_facturx_zugferd_and_pades_roundtrip() {
    let spec = DeInvoiceSpec {
        invoice_number: "RE-2026-0042".to_owned(),
        issue_date: "2026-12-09".to_owned(),
        seller_name: "Alpine Gastro GmbH".to_owned(),
        seller_vat_id: "DE123456789".to_owned(),
        buyer_name: "Musterkunde AG".to_owned(),
        buyer_vat_id: "DE987654321".to_owned(),
        buyer_reference: "LEITWEG-991-00000-19".to_owned(),
        lines: vec![
            InvoiceLine {
                description: "Catering 19%".to_owned(),
                net_minor: 100_000,
                rate_bps: 1900,
            },
            InvoiceLine {
                description: "Speisen Ausser-Haus 7%".to_owned(),
                net_minor: 50_000,
                rate_bps: 700,
            },
        ],
    };
    let ubl_bare = render_xrechnung_ubl_xml(&spec);
    assert!(ubl_bare.contains("xrechnung_3.0"));
    assert!(ubl_bare.contains("<cbc:DueDate>2026-12-09</cbc:DueDate>"));
    assert!(!ubl_bare.contains("<cbc:EndpointID schemeID=\"EM\"></cbc:EndpointID>"), "must not emit blank EndpointID");
    let mut no_vat_spec = spec.clone();
    no_vat_spec.seller_vat_id.clear();
    no_vat_spec.buyer_vat_id.clear();
    assert!(!render_xrechnung_ubl_xml(&no_vat_spec).contains("<cbc:CompanyID></cbc:CompanyID>"));
    let cii_bare = render_facturx_cii_xml(&DeInvoiceExtended::from_base(no_vat_spec));
    assert!(!cii_bare.contains("<ram:PostcodeCode></ram:PostcodeCode>"));
    assert!(!cii_bare.contains("<ram:IBANID></ram:IBANID>"));
    assert!(!cii_bare.contains("<ram:SpecifiedTaxRegistration>"));
    assert!(crate::german::validate_xrechnung_br_de(&DeInvoiceExtended::from_base(spec.clone())).is_err());

    let mut ext = DeInvoiceExtended::from_base(spec.clone());
    ext.seller_contact_email = "billing@alpine-gastro.de".to_owned();
    ext.seller_contact_phone = "+49 30 5550100".to_owned();
    ext.seller_postal_code = "10117".to_owned();
    ext.buyer_email = "ap@musterkunde.de".to_owned();
    ext.buyer_city = "Berlin".to_owned();
    ext.buyer_postal_code = "10115".to_owned();
    ext.seller_city = "Berlin".to_owned();
    ext.seller_iban = "DE89370400440532013000".to_owned();
    crate::german::validate_xrechnung_br_de(&ext).expect("complete BR-DE fields valid");
    let ubl = crate::german::render_xrechnung_ubl_extended(&ext);
    assert!(ubl.contains("<cbc:EndpointID schemeID=\"EM\">billing@alpine-gastro.de</cbc:EndpointID>"));
    assert!(ubl.contains("<cbc:PayableAmount currencyID=\"EUR\">1725.00</cbc:PayableAmount>"));
    let cii = render_facturx_cii_xml(&ext);
    assert!(cii.contains("CrossIndustryInvoice"));
    assert!(cii.contains("urn:cen.eu:en16931:2017"));
    assert!(cii.contains("<ram:GrandTotalAmount>1725.00</ram:GrandTotalAmount>"));

    for mode in [
        QuoteDisplayMode::Itemized,
        QuoteDisplayMode::Grouped,
        QuoteDisplayMode::LumpSum,
    ] {
        let pdf = render_din5008_zugferd_pdfa3(&ext, mode);
        assert!(pdf.starts_with(b"%PDF-1.7"));
        let txt = String::from_utf8_lossy(&pdf);
        assert!(txt.contains("factur-x.xml"));
        assert!(txt.contains("pdfaExtension:schemas"));
        assert!(txt.contains("<pdfaid:part>3</pdfaid:part>"));
        assert!(txt.contains("EN 16931"));
        assert!(txt.contains("/AF ["));
        assert!(txt.contains("/OutputIntents ["));
        assert!(txt.contains("/FontFile2 "));
    }

    let pades = render_pades_signed_pdf(&PadesSignSpec {
        title: "Eventvertrag 2026".to_owned(),
        company_name: "Alpine Gastro GmbH".to_owned(),
        body_markdown: "Paragraph 1: Leistungsumfang.\nParagraph 2: Zahlung.".to_owned(),
        signer_name: "Max Mustermann".to_owned(),
        signer_email: "max@example.de".to_owned(),
        signed_at_utc: "2026-12-09T12:00:00Z".to_owned(),
        signature_text: "/s/ Max Mustermann".to_owned(),
        countersigner_name: Some("Geschaeftsfuehrung".to_owned()),
        document_sha3_hex: "aa".repeat(32),
        ml_dsa_65_sig_hex: "bb".repeat(64),
        tsa_timestamp_utc: Some("2026-12-09T12:00:01Z".to_owned()),
    });
    assert!(pades.starts_with(b"%PDF-1.7"));
    let pades_txt = String::from_utf8_lossy(&pades);
    assert!(pades_txt.contains("Statera Audit-Trail Certificate"));
    assert!(pades_txt.contains("Detached FIPS 204"));

    let (mut mv, sum) = build_de_invoice_move(1, 1, 202_612, &spec);
    assert_eq!(sum.gross_total, 172_500);
    mv.state = MoveState::Posted;
    let datev = render_datev_extf_csv("Alpine Gastro GmbH", &[mv]);
    let rows = lint_datev_extf_csv(&datev).expect("valid DATEV EXTF v700");
    assert_eq!(rows, 4);
    assert!(datev.contains("1000,00;H;EUR"));
}

#[test]
fn camt053_namespaced_pdng_filter_and_sepa_batches() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<camt:Document xmlns:camt="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08">
  <camt:BkToCstmrStmt>
    <camt:Stmt>
      <camt:Ntry>
        <camt:Amt Ccy="EUR">1725.00</camt:Amt>
        <camt:CdtDbtInd>CRDT</camt:CdtDbtInd>
        <camt:Sts><camt:Cd>BOOK</camt:Cd></camt:Sts>
        <camt:BookgDt><camt:Dt>2026-12-09</camt:Dt></camt:BookgDt>
        <camt:AcctSvcrRef>BANK-BOOK-001</camt:AcctSvcrRef>
        <camt:NtryDtls><camt:TxDtls><camt:RmtInf><camt:Ustrd>RE-2026-0042</camt:Ustrd></camt:RmtInf></camt:TxDtls></camt:NtryDtls>
      </camt:Ntry>
      <camt:Ntry>
        <camt:Amt Ccy="EUR">999.99</camt:Amt>
        <camt:CdtDbtInd>CRDT</camt:CdtDbtInd>
        <camt:Sts><camt:Cd>PDNG</camt:Cd></camt:Sts>
        <camt:AcctSvcrRef>BANK-PDNG-002</camt:AcctSvcrRef>
      </camt:Ntry>
    </camt:Stmt>
  </camt:BkToCstmrStmt>
</camt:Document>"#;
    let entries = parse_camt053_entries(xml).expect("valid camt053");
    assert!(parse_camt053_entries("<Document><Broken").is_err());
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].bank_tx_id, "BANK-BOOK-001");
    assert_eq!(entries[0].amount_minor, 172_500);
    assert!(entries[0].is_credit);

    let pain001 = render_sepa_pain001_batch_xml(
        "MSG-BATCH-1",
        "2026-12-10",
        "Alpine Gastro GmbH",
        "DE89 3704 0044 0532 0130 00",
        &[
            SepaCreditTransfer {
                msg_id: "E2E-1".to_owned(),
                execution_date: "2026-12-10".to_owned(),
                debtor_name: "Alpine Gastro GmbH".to_owned(),
                debtor_iban: "DE89370400440532013000".to_owned(),
                creditor_name: "Lieferant A".to_owned(),
                creditor_iban: "DE44500105175407324931".to_owned(),
                amount_minor: 50_000,
                remittance_info: "INV-1".to_owned(),
            },
            SepaCreditTransfer {
                msg_id: "E2E-2".to_owned(),
                execution_date: "2026-12-10".to_owned(),
                debtor_name: "Alpine Gastro GmbH".to_owned(),
                debtor_iban: "DE89370400440532013000".to_owned(),
                creditor_name: "Lieferant B".to_owned(),
                creditor_iban: "DE02120300000000202051".to_owned(),
                amount_minor: 75_000,
                remittance_info: "INV-2".to_owned(),
            },
        ],
    );
    assert!(pain001.contains("pain.001.001.09"));
    assert!(pain001.contains("<NbOfTxs>2</NbOfTxs>"));
    assert!(pain001.contains("<CtrlSum>1250.00</CtrlSum>"));

    let pain008 = render_sepa_pain008_batch_xml(
        "DD-BATCH-1",
        "2026-12-12",
        "Alpine Gastro GmbH",
        "DE89370400440532013000",
        "DE98ZZZ09999999999",
        "CORE",
        "RCUR",
        &[SepaDirectDebitItem {
            end_to_end_id: "DD-1".to_owned(),
            mandate_ref: "MNDT-001".to_owned(),
            mandate_signed_date: "2026-01-15".to_owned(),
            debtor_name: "Abo Kunde GmbH".to_owned(),
            debtor_iban: "DE44500105175407324931".to_owned(),
            amount_minor: 19_900,
            remittance_info: "Monatsabo 12/2026".to_owned(),
        }],
    );
    assert!(pain008.contains("pain.008.001.08"));
    assert!(pain008.contains("<MndtId>MNDT-001</MndtId>"));
}

#[test]
fn skr04_personenkonto_organschaft_gobd_zip_and_elster() {
    let mut db = StateraDb::open_in_memory().expect("open");
    let (parent_id, _key_id) = db
        .init_company("Organtraeger GmbH", "DE", "de_skr03", "DE111111111")
        .expect("parent");
    let sub = db
        .upsert_company_entity(
            "Tochter Gastro GmbH",
            "GmbH",
            "DE222222222",
            "DE89370400440532013000",
            "Berlin",
            ConsolidationMode::ControlledFull,
            10_000,
        )
        .expect("sub");
    db.seed_chart_preset(sub.id, "de_skr04").expect("skr04");
    let deb = db
        .allocate_personenkonto(parent_id, false, "Kunde Alpha")
        .expect("debtor");
    let cred = db
        .allocate_personenkonto(parent_id, true, "Lieferant Beta")
        .expect("creditor");
    assert_eq!(deb, 10_000);
    assert_eq!(cred, 70_000);

    db.set_tax_group_parent(sub.id, Some(parent_id))
        .expect("organschaft");
    let (ids, ustva) = db
        .compute_organschaft_ustva(parent_id, 202_612, true)
        .expect("ustva");
    assert_eq!(ids, vec![parent_id, sub.id]);

    let ustva_xml = render_elster_ustva_xml("11/123/45678", "Organtraeger GmbH", &ustva, true);
    assert!(ustva_xml.contains("<Testmerker>700000004</Testmerker>"));
    assert!(ustva_xml.contains("<DatenArt>UStVA</DatenArt>"));

    let zm = render_elster_zm_xml(
        "DE111111111",
        2026,
        12,
        &[ElsterZmRow {
            buyer_vat_id: "ATU12345678".to_owned(),
            amount_eur: 5000,
            kind_code: "L".to_owned(),
        }],
    );
    assert!(zm.contains("<DatenArt>ZMDO</DatenArt>"));
    let oss = render_elster_oss_xml(
        "DE111111111",
        2026,
        4,
        &[ElsterOssRow {
            country_code: "AT".to_owned(),
            vat_rate_bps: 2000,
            taxable_minor: 100_000,
            vat_minor: 20_000,
        }],
    );
    assert!(oss.contains("quarter=\"Q4\""));
    let kasse = render_elster_kasse_146a_xml(&ElsterKasseSpec {
        steuernummer: "11/123/45678".to_owned(),
        company_name: "Organtraeger GmbH".to_owned(),
        betriebsstaette: "Hauptstandort Berlin".to_owned(),
        kasse_serial: "KASSE-01".to_owned(),
        tse_serial: "TSE-HEX-01".to_owned(),
        tse_cert_id: "BSI-K-TR-0404-2024".to_owned(),
        acquired_date: "2026-01-01".to_owned(),
    });
    assert!(kasse.contains("<DatenArt>Kassenmeldung</DatenArt>"));

    let zip_bytes = build_gobd_z3_zip(&db, parent_id).expect("gobd zip");
    let mut z = ZipArchive::new(Cursor::new(zip_bytes)).expect("valid zip");
    assert!(z.by_name("gdpdu-01-08-2002.dtd").is_ok());
    assert!(z.by_name("index.xml").is_ok());
    assert!(z.by_name("Verfahrensdokumentation.md").is_ok());
}

#[test]
fn tax_cockpit_bwa_susa_euer_ebilanz_and_two_step_filing_work() {
    use crate::german::tax_suite::{
        render_elster_euer_xml, render_hgb_ebilanz_xbrl, render_susa_csv,
    };
    let mut db = StateraDb::open_in_memory().expect("db");
    db.init_company("TaxSuite GmbH", "DE", "skr03", "DE123456789").expect("init");
    let snap = db.compute_tax_cockpit(1, 410, true).expect("cockpit");
    assert_eq!(snap.hebesatz_pct, 410);
    assert!(snap.dauerfrist);
    assert!(!snap.bwa_lines.is_empty());
    assert!(!snap.deadlines.is_empty());

    let euer_xml = render_elster_euer_xml(&snap, 2026);
    assert!(euer_xml.contains("<DatenArt>EUER</DatenArt>"));
    let xbrl = render_hgb_ebilanz_xbrl(&snap, 2026);
    assert!(xbrl.contains("de-gaap-ci:bs.ass"));
    let csv = render_susa_csv(&snap.susa_rows);
    assert!(csv.starts_with("Konto;Bezeichnung;"));

    let staged = db
        .stage_tax_filing(1, "ustva", "2026-12", snap.ustva_zahllast_minor, &euer_xml, "owner@statera.demo")
        .expect("stage");
    assert_eq!(staged.status, "awaiting_confirm");
    let sealed = db
        .mark_tax_filing_submitted(1, staged.id, "mein_elster_xml_sealed", "SEALED-TEST-1")
        .expect("seal");
    assert_eq!(sealed.status, "sealed_for_manual_upload");
    // Re-finalizing an already finalized filing must be rejected
    assert!(
        db.mark_tax_filing_submitted(1, staged.id, "eric_sidecar", "REPLAY")
            .is_err()
    );

    let staged2 = db
        .stage_tax_filing(1, "euer", "2026", snap.eur.profit_minor, &euer_xml, "owner@statera.demo")
        .expect("stage2");
    let sub2 = db
        .mark_tax_filing_submitted(1, staged2.id, "eric_sidecar", "ERIC-2026-0001")
        .expect("submit eric");
    assert_eq!(sub2.status, "submitted");

    // Pre-Audit Betriebsprüfungs-Simulator & 4-section GoBD Verfahrensdokumentation
    let audit = db.compute_tax_audit_readiness(1, 2026).expect("audit readiness");
    assert_eq!(audit.checks.len(), 10);
    assert!(audit.nachschau_ready);
    let vd_md = db.render_verfahrensdokumentation_md(1).expect("vd md");
    assert!(vd_md.contains("## 1. Allgemeine Beschreibung"));
    assert!(vd_md.contains("## 2. Anwenderdokumentation"));
    assert!(vd_md.contains("`betriebspruefer`"));
    assert!(vd_md.contains("## 3. Technische Systemdokumentation"));
    assert!(vd_md.contains("## 4. Betriebsdokumentation"));
    let vd_html = db.render_verfahrensdokumentation_html(1).expect("vd html");
    assert!(vd_html.contains("Verfahrensdokumentation"));
    assert!(db.verify_all().expect("verify").ok);
}

#[test]
fn sepa_dispatch_xml_and_facturx_br_hybrid_hardening() {
    use crate::german::{SepaPostalAddress, SepaStructuredTransfer, VopStatus, render_sepa_pain001_v09_structured_xml_checked, validate_sepa_pain001_dispatch_xml};
    let adr = SepaPostalAddress { street_name: "Musterstr.".into(), building_no: "1".into(), postal_code: "10115".into(), town_name: "Berlin".into(), country: "DE".into() };
    let ok_xml = render_sepa_pain001_v09_structured_xml_checked(
        "MSG-1", "2027-08-15", "Nordlicht GmbH", "DE89370400440532013000", &adr,
        &[SepaStructuredTransfer { msg_id: "E2E-1".into(), creditor_name: "Lieferant GmbH".into(), creditor_iban: "DE44500105175407324931".into(), creditor_address: adr.clone(), amount_minor: 15_000, remittance_info: "INV-1".into(), vop_status: VopStatus::Match }],
        false,
    ).expect("valid xml");
    validate_sepa_pain001_dispatch_xml(&ok_xml, "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).expect("valid dispatch");
    // Reject wrong debtor IBAN, unstructured AdrLine, missing CtrlSum, mismatched NbOfTxs
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml, "DE44500105175407324931", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("<TwnNm>Berlin</TwnNm>", "<AdrLine>Berlin</AdrLine><TwnNm>Berlin</TwnNm>"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("<CtrlSum>150.00</CtrlSum>", ""), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("<NbOfTxs>1</NbOfTxs>", "<NbOfTxs>2</NbOfTxs>"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    // Reject CDATA/comment smuggling, wrong root namespace, missing Ccy="EUR", and missing Dbtr address in a second PmtInf
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("150.00", "<![CDATA[150.00]]>"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("150.00", "150<!--x-->.00"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("pain.001.001.09", "pain.001.001.03"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace(" Ccy=\"EUR\"", ""), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    // Reject XML smuggling: nested elements inside InstdAmt, prefixed Ccy="USD" x:Ccy="EUR", nested CdtTrfTxInf
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("150.00", "999<x/>150.00"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("Ccy=\"EUR\"", "Ccy=\"USD\" xmlns:x=\"urn:x\" x:Ccy=\"EUR\""), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("<CdtTrfTxInf>", "<CdtTrfTxInf><CdtTrfTxInf>").replace("</CdtTrfTxInf>", "</CdtTrfTxInf></CdtTrfTxInf>"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    // Factur-X BR-HYBRID-06: XMP DocumentType is ALWAYS INVOICE even for type-381 credit notes, and CII emits DefinedTradeContact & URIUniversalCommunication
    let xmp_cn = crate::german::pdf_a3_assets::build_xmp_pdfa3b("GS-1", "Nordlicht", "GS-1", "Statera", false, true);
    assert!(xmp_cn.contains("<fx:DocumentType>INVOICE</fx:DocumentType>") && !xmp_cn.contains("CREDIT_NOTE"));
    let mut ext = crate::german::DeInvoiceExtended::from_base(DeInvoiceSpec {
        invoice_number: "GS-1".into(), issue_date: "2027-01-10".into(), seller_name: "Nordlicht GmbH".into(),
        seller_vat_id: "DE123456789".into(), buyer_name: "Kunde AG".into(), buyer_vat_id: "DE987654321".into(),
        buyer_reference: "REF-1".into(), lines: vec![InvoiceLine { description: "Storno".into(), net_minor: 1000, rate_bps: 1900 }],
    });
    ext.invoice_type_code = 381;
    ext.seller_contact_email = "ap@nordlicht.de".into();
    ext.buyer_email = "in@kunde.de".into();
    let cii = render_facturx_cii_xml(&ext);
    assert!(cii.contains("<ram:TypeCode>381</ram:TypeCode>") && cii.contains("<ram:DefinedTradeContact>") && cii.contains("<ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">ap@nordlicht.de</ram:URIID>") && cii.contains("<ram:ID schemeID=\"VA\">DE987654321</ram:ID>"));
    // Pass 18 SEPA XML smuggling & strict ISO-20022 hardening checks
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("<MsgId>MSG-1</MsgId>", "<MsgId>MSG-1</MsgId><MsgId>MSG-2</MsgId>"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("<IBAN>DE44500105175407324931</IBAN>", "<IBAN>DE44500105175407324931</IBAN><Othr><Id>EVIL</Id></Othr>"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("150.00", "150,00"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("150.00", "150."), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&ok_xml.replace("Ccy=\"EUR\"", "Ccy=\" EUR \""), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    assert!(validate_sepa_pain001_dispatch_xml(&format!("{ok_xml}{ok_xml}"), "DE89370400440532013000", "DE44500105175407324931", 15_000, VopStatus::Match, false).is_err());
    // Pass 18 Inbound e-invoice parser: root element routing + doc AllowanceCharge VAT reconciliation
    let mut ubl_with_cii_text = crate::german::render_xrechnung_ubl_extended(&ext);
    ubl_with_cii_text = ubl_with_cii_text.replace("Storno", "CrossIndustryInvoice reference item");
    let parsed_ubl = crate::german::parse_inbound_einvoice_bytes(ubl_with_cii_text.as_bytes()).expect("UBL mentioning CrossIndustryInvoice in item name must parse as UBL");
    assert_eq!(parsed_ubl.format, "xrechnung_ubl");
    let tampered_ubl = ubl_with_cii_text
        .replace("<cbc:TaxExclusiveAmount currencyID=\"EUR\">10.00</cbc:TaxExclusiveAmount>", "<cbc:AllowanceTotalAmount currencyID=\"EUR\">1.00</cbc:AllowanceTotalAmount><cbc:TaxExclusiveAmount currencyID=\"EUR\">9.00</cbc:TaxExclusiveAmount>")
        .replace("<cbc:TaxAmount currencyID=\"EUR\">1.90</cbc:TaxAmount>", "<cbc:TaxAmount currencyID=\"EUR\">0.00</cbc:TaxAmount>")
        .replace("<cbc:TaxInclusiveAmount currencyID=\"EUR\">11.90</cbc:TaxInclusiveAmount>", "<cbc:TaxInclusiveAmount currencyID=\"EUR\">9.00</cbc:TaxInclusiveAmount>");
    assert!(crate::german::parse_inbound_einvoice_bytes(tampered_ubl.as_bytes()).is_err(), "synthetic AllowanceTotalAmount without AllowanceCharge/VAT reconciliation must fail");
    // Zero-basis VAT line must still emit BG-23 breakdown in UBL & CII
    let zero_line_spec = DeInvoiceSpec {
        invoice_number: "RE-ZERO-1".into(), issue_date: "2027-01-10".into(), seller_name: "Nordlicht GmbH".into(),
        seller_vat_id: "DE123456789".into(), buyer_name: "Kunde AG".into(), buyer_vat_id: "DE987654321".into(),
        buyer_reference: "REF-Z".into(), lines: vec![InvoiceLine { description: "Gratisprobe".into(), net_minor: 0, rate_bps: 1900 }],
    };
    let z_ubl = render_xrechnung_ubl_xml(&zero_line_spec);
    assert!(z_ubl.contains("<cac:TaxSubtotal>") && z_ubl.contains("<cbc:Percent>19.00</cbc:Percent>"));
    let z_cii = render_facturx_cii_xml(&DeInvoiceExtended::from_base(zero_line_spec));
    assert!(z_cii.contains("<ram:BasisAmount>0.00</ram:BasisAmount>") && z_cii.contains("<ram:RateApplicablePercent>19.00</ram:RateApplicablePercent>"));
}

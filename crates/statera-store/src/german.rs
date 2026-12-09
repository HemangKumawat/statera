//! Clean-room German accounting exports & imports (100% MIT/Apache-2.0 — zero LGPL code):
//! - Public standard SKR03 core chart of accounts
//! - EN 16931 / `XRechnung` UBL 2.1 XML generator (using Lean-proved `summarize_de_invoice`)
//! - DATEV EXTF Buchungsstapel CSV export
//! - CAMT.053 bank statement XML parser (idempotent via `<AcctSvcrRef>` / `<EndToEndId>`)

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use statera_core::idempotency::{DocumentTaxSummary, InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{AccountId, CompanyId, MinorUnits, PeriodId};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkrAccount {
    pub code: u64,
    pub parent_code: Option<u64>,
    pub name_en: String,
    pub name_de: String,
    pub kind: String,
}

/// Clean-room minimal German SKR03 core chart (public HGB/DATEV standard numbering).
pub fn clean_room_de_skr03_accounts() -> Vec<SkrAccount> {
    vec![
        SkrAccount { code: 200, parent_code: None, name_en: "Accumulated Depreciation".to_owned(), name_de: "Kumulierte Abschreibungen".to_owned(), kind: "asset".to_owned() },
        SkrAccount { code: 1000, parent_code: None, name_en: "Cash".to_owned(), name_de: "Kasse".to_owned(), kind: "asset_cash".to_owned() },
        SkrAccount { code: 1200, parent_code: None, name_en: "Bank".to_owned(), name_de: "Bank".to_owned(), kind: "asset_cash".to_owned() },
        SkrAccount { code: 1400, parent_code: None, name_en: "Accounts Receivable".to_owned(), name_de: "Forderungen aus Lieferungen und Leistungen".to_owned(), kind: "asset_receivable".to_owned() },
        SkrAccount { code: 1571, parent_code: Some(1570), name_en: "Input VAT 7%".to_owned(), name_de: "Abziehbare Vorsteuer 7%".to_owned(), kind: "asset_current".to_owned() },
        SkrAccount { code: 1576, parent_code: Some(1570), name_en: "Input VAT 19%".to_owned(), name_de: "Abziehbare Vorsteuer 19%".to_owned(), kind: "asset_current".to_owned() },
        SkrAccount { code: 1600, parent_code: None, name_en: "Accounts Payable".to_owned(), name_de: "Verbindlichkeiten aus Lieferungen und Leistungen".to_owned(), kind: "liability_payable".to_owned() },
        SkrAccount { code: 1718, parent_code: Some(1710), name_en: "Gift Vouchers & Deposits".to_owned(), name_de: "Erhaltene Anzahlungen und Gutscheine".to_owned(), kind: "liability_current".to_owned() },
        SkrAccount { code: 1771, parent_code: Some(1770), name_en: "Output VAT 7%".to_owned(), name_de: "Umsatzsteuer 7%".to_owned(), kind: "liability_current".to_owned() },
        SkrAccount { code: 1776, parent_code: Some(1770), name_en: "Output VAT 19%".to_owned(), name_de: "Umsatzsteuer 19%".to_owned(), kind: "liability_current".to_owned() },
        SkrAccount { code: 3000, parent_code: None, name_en: "Cost of Goods Sold".to_owned(), name_de: "Wareneinsatz".to_owned(), kind: "expense".to_owned() },
        SkrAccount { code: 3400, parent_code: None, name_en: "Goods Purchased 19%".to_owned(), name_de: "Wareneingang 19% Vorsteuer".to_owned(), kind: "expense".to_owned() },
        SkrAccount { code: 3980, parent_code: None, name_en: "Inventory Stock Valuation".to_owned(), name_de: "Bestand Waren".to_owned(), kind: "asset".to_owned() },
        SkrAccount { code: 4120, parent_code: None, name_en: "Wages and Salaries".to_owned(), name_de: "Gehaelter".to_owned(), kind: "expense".to_owned() },
        SkrAccount { code: 4210, parent_code: None, name_en: "Rent".to_owned(), name_de: "Miete".to_owned(), kind: "expense".to_owned() },
        SkrAccount { code: 4830, parent_code: None, name_en: "Depreciation Expense".to_owned(), name_de: "Abschreibungen auf Sachanlagen".to_owned(), kind: "expense".to_owned() },
        SkrAccount { code: 4980, parent_code: None, name_en: "Operating Expenses".to_owned(), name_de: "Betriebsbedarf".to_owned(), kind: "expense".to_owned() },
        SkrAccount { code: 8100, parent_code: Some(8000), name_en: "Tax-Exempt Revenue 0%".to_owned(), name_de: "Steuerfreie Umsaetze".to_owned(), kind: "income".to_owned() },
        SkrAccount { code: 8300, parent_code: Some(8000), name_en: "Revenue 7% VAT".to_owned(), name_de: "Erloese 7% USt".to_owned(), kind: "income".to_owned() },
        SkrAccount { code: 8400, parent_code: Some(8000), name_en: "Revenue 19% VAT".to_owned(), name_de: "Erloese 19% USt".to_owned(), kind: "income".to_owned() },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeInvoiceSpec {
    pub invoice_number: String,
    pub issue_date: String,
    pub seller_name: String,
    pub seller_vat_id: String,
    pub buyer_name: String,
    pub buyer_vat_id: String,
    pub buyer_reference: String,
    pub lines: Vec<InvoiceLine>,
}

/// Build a guaranteed-balanced double-entry sales invoice move from the canonical EN 16931 summary.
pub fn build_de_invoice_move(
    move_id: u64,
    company_id: CompanyId,
    period_id: PeriodId,
    spec: &DeInvoiceSpec,
) -> (JournalMove, DocumentTaxSummary) {
    let summary = summarize_de_invoice(&spec.lines);
    let mut lines = Vec::new();
    if summary.gross_total > 0 {
        lines.push(JournalLine {
            company_id,
            account_id: 1400,
            debit: summary.gross_total,
            credit: 0,
            label: format!("AR {} ({})", spec.invoice_number, spec.buyer_name),
        });
    }
    if summary.net_19 > 0 {
        lines.push(JournalLine {
            company_id,
            account_id: 8400,
            debit: 0,
            credit: summary.net_19,
            label: "Revenue 19%".to_owned(),
        });
    }
    if summary.vat_19 > 0 {
        lines.push(JournalLine {
            company_id,
            account_id: 1776,
            debit: 0,
            credit: summary.vat_19,
            label: "USt 19%".to_owned(),
        });
    }
    if summary.net_7 > 0 {
        lines.push(JournalLine {
            company_id,
            account_id: 8300,
            debit: 0,
            credit: summary.net_7,
            label: "Revenue 7%".to_owned(),
        });
    }
    if summary.vat_7 > 0 {
        lines.push(JournalLine {
            company_id,
            account_id: 1771,
            debit: 0,
            credit: summary.vat_7,
            label: "USt 7%".to_owned(),
        });
    }
    if summary.net_0 > 0 {
        lines.push(JournalLine {
            company_id,
            account_id: 8100,
            debit: 0,
            credit: summary.net_0,
            label: "Revenue 0%".to_owned(),
        });
    }
    let mv = JournalMove {
        id: move_id,
        company_id,
        period_id,
        state: MoveState::Draft,
        reference: spec.invoice_number.clone(),
        lines,
    };
    (mv, summary)
}

fn format_eur(minor: MinorUnits) -> String {
    format!("{}.{:02}", minor / 100, minor % 100)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Render an EN 16931 / `XRechnung` 3.0 UBL 2.1 XML e-invoice whose VAT totals are
/// derived identically from `summarize_de_invoice` (`proof/Idempotency.lean`).
pub fn render_xrechnung_ubl_xml(spec: &DeInvoiceSpec) -> String {
    let s = summarize_de_invoice(&spec.lines);
    let net_total = s.net_19 + s.net_7 + s.net_0;
    let vat_total = s.vat_19 + s.vat_7;
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<Invoice xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\" ");
    xml.push_str("xmlns:cac=\"urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2\" ");
    xml.push_str("xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">\n");
    xml.push_str("  <cbc:CustomizationID>urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0</cbc:CustomizationID>\n");
    xml.push_str("  <cbc:ProfileID>urn:fdc:peppol.eu:2017:poacc:billing:01:1.0</cbc:ProfileID>\n");
    let _ = writeln!(xml, "  <cbc:ID>{}</cbc:ID>", xml_escape(&spec.invoice_number));
    let _ = writeln!(xml, "  <cbc:IssueDate>{}</cbc:IssueDate>", xml_escape(&spec.issue_date));
    xml.push_str("  <cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode>\n");
    xml.push_str("  <cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>\n");
    let _ = writeln!(xml, "  <cbc:BuyerReference>{}</cbc:BuyerReference>", xml_escape(&spec.buyer_reference));
    let _ = writeln!(
        xml,
        "  <cac:AccountingSupplierParty><cac:Party><cac:PartyLegalEntity><cbc:RegistrationName>{}</cbc:RegistrationName></cac:PartyLegalEntity><cac:PartyTaxScheme><cbc:CompanyID>{}</cbc:CompanyID><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme></cac:Party></cac:AccountingSupplierParty>",
        xml_escape(&spec.seller_name),
        xml_escape(&spec.seller_vat_id)
    );
    let _ = writeln!(
        xml,
        "  <cac:AccountingCustomerParty><cac:Party><cac:PartyLegalEntity><cbc:RegistrationName>{}</cbc:RegistrationName></cac:PartyLegalEntity><cac:PartyTaxScheme><cbc:CompanyID>{}</cbc:CompanyID><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme></cac:Party></cac:AccountingCustomerParty>",
        xml_escape(&spec.buyer_name),
        xml_escape(&spec.buyer_vat_id)
    );
    let _ = write!(
        xml,
        "  <cac:TaxTotal><cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount>",
        format_eur(vat_total)
    );
    if s.net_19 > 0 {
        let _ = write!(
            xml,
            "<cac:TaxSubtotal><cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount><cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount><cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>19.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory></cac:TaxSubtotal>",
            format_eur(s.net_19), format_eur(s.vat_19)
        );
    }
    if s.net_7 > 0 {
        let _ = write!(
            xml,
            "<cac:TaxSubtotal><cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount><cbc:TaxAmount currencyID=\"EUR\">{}</cbc:TaxAmount><cac:TaxCategory><cbc:ID>S</cbc:ID><cbc:Percent>7.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory></cac:TaxSubtotal>",
            format_eur(s.net_7), format_eur(s.vat_7)
        );
    }
    if s.net_0 > 0 {
        let _ = write!(
            xml,
            "<cac:TaxSubtotal><cbc:TaxableAmount currencyID=\"EUR\">{}</cbc:TaxableAmount><cbc:TaxAmount currencyID=\"EUR\">0.00</cbc:TaxAmount><cac:TaxCategory><cbc:ID>Z</cbc:ID><cbc:Percent>0.00</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:TaxCategory></cac:TaxSubtotal>",
            format_eur(s.net_0)
        );
    }
    xml.push_str("</cac:TaxTotal>\n");
    let _ = writeln!(
        xml,
        "  <cac:LegalMonetaryTotal><cbc:LineExtensionAmount currencyID=\"EUR\">{}</cbc:LineExtensionAmount><cbc:TaxExclusiveAmount currencyID=\"EUR\">{}</cbc:TaxExclusiveAmount><cbc:TaxInclusiveAmount currencyID=\"EUR\">{}</cbc:TaxInclusiveAmount><cbc:PayableAmount currencyID=\"EUR\">{}</cbc:PayableAmount></cac:LegalMonetaryTotal>",
        format_eur(net_total), format_eur(net_total), format_eur(s.gross_total), format_eur(s.gross_total)
    );
    for (idx, line) in spec.lines.iter().enumerate() {
        let pct = format!("{}.{:02}", line.rate_bps / 100, line.rate_bps % 100);
        let cat = if line.rate_bps == 0 { "Z" } else { "S" };
        let _ = writeln!(
            xml,
            "  <cac:InvoiceLine><cbc:ID>{}</cbc:ID><cbc:InvoicedQuantity unitCode=\"C62\">1</cbc:InvoicedQuantity><cbc:LineExtensionAmount currencyID=\"EUR\">{}</cbc:LineExtensionAmount><cac:Item><cbc:Name>{}</cbc:Name><cac:ClassifiedTaxCategory><cbc:ID>{cat}</cbc:ID><cbc:Percent>{pct}</cbc:Percent><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:ClassifiedTaxCategory></cac:Item><cac:Price><cbc:PriceAmount currencyID=\"EUR\">{}</cbc:PriceAmount></cac:Price></cac:InvoiceLine>",
            idx + 1,
            format_eur(line.net_minor),
            xml_escape(&line.description),
            format_eur(line.net_minor)
        );
    }
    xml.push_str("</Invoice>\n");
    xml
}

/// Render German DATEV EXTF Buchungsstapel CSV for tax advisers (Steuerberater).
pub fn render_datev_extf_csv(company_name: &str, moves: &[JournalMove]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\"EXTF\";700;21;\"Buchungsstapel\";13;;;;;\"{}\";;;;;\"EUR\";;;;;;",
        company_name.replace('"', "'")
    );
    out.push_str("Umsatz (ohne Soll/Haben-Kz);Soll/Haben-Kennzeichen;WKZ Umsatz;Konto;Gegenkonto (ohne BU-Schluessel);Belegfeld 1;Buchungstext\n");
    for mv in moves {
        if mv.state != MoveState::Posted {
            continue;
        }
        let primary_account: AccountId = mv.lines.first().map_or(1200, |l| l.account_id);
        for line in mv.lines.iter().skip(1) {
            let (amt, sh) = if line.debit > 0 {
                (line.debit, "S")
            } else {
                (line.credit, "H")
            };
            let amount_de = format!("{},{:02}", amt / 100, amt % 100);
            let _ = writeln!(
                out,
                "{amount_de};{sh};EUR;{};{};\"{}\";\"{}\"",
                line.account_id,
                primary_account,
                mv.reference.replace('"', "'"),
                line.label.replace('"', "'")
            );
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Camt053Entry {
    pub bank_tx_id: String,
    pub amount_minor: MinorUnits,
    pub is_credit: bool,
    pub booking_date: String,
    pub remittance_info: String,
}

fn extract_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start_idx = block.find(&open)?;
    let after_open = &block[start_idx..];
    let gt = after_open.find('>')?;
    let content_start = start_idx + gt + 1;
    let close = format!("</{tag}>");
    let end_rel = block[content_start..].find(&close)?;
    Some(block[content_start..content_start + end_rel].trim().to_owned())
}

fn parse_decimal_minor(s: &str) -> Option<MinorUnits> {
    let cleaned = s.trim();
    if let Some((whole, frac)) = cleaned.split_once('.') {
        let w: u64 = whole.parse().ok()?;
        let f_padded = match frac.len() {
            0 => "00".to_owned(),
            1 => format!("{frac}0"),
            _ => frac[..2].to_owned(),
        };
        let f: u64 = f_padded.parse().ok()?;
        w.checked_mul(100)?.checked_add(f)
    } else {
        let w: u64 = cleaned.parse().ok()?;
        w.checked_mul(100)
    }
}

/// Parse ISO 20022 CAMT.053 `<Ntry>` blocks into idempotency-keyed bank transactions.
pub fn parse_camt053_entries(xml: &str) -> Vec<Camt053Entry> {
    let mut entries = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Ntry>") {
        let after = &rest[start + 6..];
        let Some(end) = after.find("</Ntry>") else {
            break;
        };
        let block = &after[..end];
        rest = &after[end + 7..];
        let amount_minor = extract_tag(block, "Amt")
            .and_then(|s| parse_decimal_minor(&s))
            .unwrap_or(0);
        if amount_minor == 0 {
            continue;
        }
        let is_credit = extract_tag(block, "CdtDbtInd").as_deref() == Some("CRDT");
        let bank_tx_id = extract_tag(block, "AcctSvcrRef")
            .or_else(|| extract_tag(block, "EndToEndId"))
            .unwrap_or_else(|| format!("camt-auto-{}", entries.len()));
        let booking_date = extract_tag(block, "Dt").unwrap_or_else(|| "2026-12-06".to_owned());
        let remittance_info = extract_tag(block, "Ustrd").unwrap_or_default();
        entries.push(Camt053Entry {
            bank_tx_id,
            amount_minor,
            is_credit,
            booking_date,
            remittance_info,
        });
    }
    entries
}

/// German monthly VAT return (`UStVA` / ELSTER Kennzahlen) mirroring `proof/ApprovalAndUstva.lean`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UstvaReturn {
    pub period_id: u64,
    /// `KZ 81`: 19% taxable sales base (full euros rounded down per ELSTER rule, plus exact minor).
    pub kz81_net19_minor: i128,
    /// `KZ 86`: 7% taxable sales base.
    pub kz86_net7_minor: i128,
    /// Posted output VAT (`1776` + `1771`).
    pub output_vat_minor: i128,
    /// `KZ 66`: Deductible input VAT (`1576` + `1571`).
    pub kz66_input_vat_minor: i128,
    /// Net VAT payable (`Zahllast` > 0) or refund (< 0): `output_vat_minor - kz66_input_vat_minor`.
    pub zahllast_minor: i128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaCreditTransfer {
    pub msg_id: String,
    pub execution_date: String,
    pub debtor_name: String,
    pub debtor_iban: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub amount_minor: MinorUnits,
    pub remittance_info: String,
}

/// Render ISO 20022 SEPA Credit Transfer `pain.001.001.09` XML for German bank submission.
pub fn render_sepa_pain001_xml(tx: &SepaCreditTransfer) -> String {
    let amt = format_eur(tx.amount_minor);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:pain.001.001.09\">\n\
  <CstmrCdtTrfInitn>\n\
    <GrpHdr>\n\
      <MsgId>{}</MsgId>\n\
      <CreDtTm>{}T12:00:00Z</CreDtTm>\n\
      <NbOfTxs>1</NbOfTxs>\n\
      <CtrlSum>{amt}</CtrlSum>\n\
      <InitgPty><Nm>{}</Nm></InitgPty>\n\
    </GrpHdr>\n\
    <PmtInf>\n\
      <PmtInfId>{}-PMT</PmtInfId>\n\
      <PmtMtd>TRF</PmtMtd>\n\
      <NbOfTxs>1</NbOfTxs>\n\
      <CtrlSum>{amt}</CtrlSum>\n\
      <ReqdExctnDt><Dt>{}</Dt></ReqdExctnDt>\n\
      <Dbtr><Nm>{}</Nm></Dbtr>\n\
      <DbtrAcct><Id><IBAN>{}</IBAN></Id></DbtrAcct>\n\
      <CdtTrfTxInf>\n\
        <PmtId><EndToEndId>{}</EndToEndId></PmtId>\n\
        <Amt><InstdAmt Ccy=\"EUR\">{amt}</InstdAmt></Amt>\n\
        <Cdtr><Nm>{}</Nm></Cdtr>\n\
        <CdtrAcct><Id><IBAN>{}</IBAN></Id></CdtrAcct>\n\
        <RmtInf><Ustrd>{}</Ustrd></RmtInf>\n\
      </CdtTrfTxInf>\n\
    </PmtInf>\n\
  </CstmrCdtTrfInitn>\n\
</Document>\n",
        xml_escape(&tx.msg_id),
        xml_escape(&tx.execution_date),
        xml_escape(&tx.debtor_name),
        xml_escape(&tx.msg_id),
        xml_escape(&tx.execution_date),
        xml_escape(&tx.debtor_name),
        xml_escape(&tx.debtor_iban),
        xml_escape(&tx.msg_id),
        xml_escape(&tx.creditor_name),
        xml_escape(&tx.creditor_iban),
        xml_escape(&tx.remittance_info),
    )
}

/// Render German `GoBD` / `GDPdU` Z3 `index.xml` descriptor referencing the exported CSV tables.
pub fn render_gobd_index_xml(company_name: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<DataSet>\n\
  <Version>1.0</Version>\n\
  <DataSupplier><Name>{}</Name><Comment>Statera Formally Verified PQC Ledger (ML-DSA-65)</Comment></DataSupplier>\n\
  <Media>\n\
    <Name>Statera GoBD Z3 Export</Name>\n\
    <Table><URL>journal_moves.csv</URL><Name>JournalMoves</Name><UTF8/><VariableLength><ColumnDelimiter>;</ColumnDelimiter></VariableLength></Table>\n\
    <Table><URL>journal_lines.csv</URL><Name>JournalLines</Name><UTF8/><VariableLength><ColumnDelimiter>;</ColumnDelimiter></VariableLength></Table>\n\
    <Table><URL>audit_chain.csv</URL><Name>PqAuditChain</Name><UTF8/><VariableLength><ColumnDelimiter>;</ColumnDelimiter></VariableLength></Table>\n\
  </Media>\n\
</DataSet>\n",
        xml_escape(company_name)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xrechnung_and_datev_and_camt053_roundtrip() {
        let spec = DeInvoiceSpec {
            invoice_number: "RE-2026-0042".to_owned(),
            issue_date: "2026-12-06".to_owned(),
            seller_name: "Statera GmbH".to_owned(),
            seller_vat_id: "DE123456789".to_owned(),
            buyer_name: "Beispiel Gastro GmbH".to_owned(),
            buyer_vat_id: "DE987654321".to_owned(),
            buyer_reference: "LEITWEG-04011000".to_owned(),
            lines: vec![InvoiceLine {
                description: "Consulting".to_owned(),
                net_minor: 10_000,
                rate_bps: 1900,
            }],
        };
        let (mv, summary) = build_de_invoice_move(1, 1, 202_612, &spec);
        assert_eq!(summary.gross_total, 11_900);
        assert!(statera_core::ledger::is_balanced(&mv.lines).expect("balanced"));

        let xml = render_xrechnung_ubl_xml(&spec);
        assert!(xml.contains("xrechnung_3.0"));
        assert!(xml.contains("<cbc:PayableAmount currencyID=\"EUR\">119.00</cbc:PayableAmount>"));

        let camt = "<BkToCstmrStmt><Stmt><Ntry><Amt Ccy=\"EUR\">119.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-06</Dt></BookgDt><AcctSvcrRef>BANK-TX-991</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>RE-2026-0042</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry></Stmt></BkToCstmrStmt>";
        let parsed = parse_camt053_entries(camt);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].bank_tx_id, "BANK-TX-991");
        assert_eq!(parsed[0].amount_minor, 11_900);
    }
}

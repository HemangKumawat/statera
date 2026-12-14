//! German statutory exports & validators (`Wave 1.3a`, `D12`, `L1`, `L3`):
//! - `DATEV EXTF v700` Buchungsstapel CSV + strict format-spec linter (`lint_datev_extf_csv`)
//! - `GoBD Z3 IDEA ZIP` (`gdpdu-01-08-2002.dtd` + `<VariableColumn>` `index.xml` + CSVs + `Verfahrensdokumentation.md`)
//! - `ELSTER` XML generators (`UStVA`, `ZM`, `EU OSS`, `§ 146a(4) AO` Kassenmeldung)

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use statera_core::ledger::{JournalMove, MoveState};
use statera_core::{AccountId, CompanyId, MinorUnits};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::db::{StateraDb, StoreError};
use crate::german::{UstvaReturn, xml_escape};

/// Official German `GDPdU` / `GoBD Z3` DTD (`gdpdu-01-08-2002.dtd`) matching the BMF schema.
pub const GDPDU_01_08_2002_DTD: &str = r"<!ELEMENT DataSet (Version, DataSupplier?, Command?, Media+)>
<!ELEMENT Version (#PCDATA)>
<!ELEMENT DataSupplier (Name, Location, Comment)>
<!ELEMENT Name (#PCDATA)>
<!ELEMENT Location (#PCDATA)>
<!ELEMENT Comment (#PCDATA)>
<!ELEMENT Command (#PCDATA)>
<!ELEMENT Media (Name, Table+)>
<!ELEMENT Table (URL, Name?, Description?, Validity?, (UTF8 | ANSI | UTF16 | UTF7)?, DecimalSymbol?, DigitGroupingSymbol?, SkipNumBytes?, (VariableLength | FixedLength))>
<!ELEMENT URL (#PCDATA)>
<!ELEMENT Description (#PCDATA)>
<!ELEMENT Validity (Range, Format?)>
<!ELEMENT Range (From, To?)>
<!ELEMENT From (#PCDATA)>
<!ELEMENT To (#PCDATA)>
<!ELEMENT Format (#PCDATA)>
<!ELEMENT UTF8 EMPTY>
<!ELEMENT ANSI EMPTY>
<!ELEMENT UTF16 EMPTY>
<!ELEMENT UTF7 EMPTY>
<!ELEMENT DecimalSymbol (#PCDATA)>
<!ELEMENT DigitGroupingSymbol (#PCDATA)>
<!ELEMENT SkipNumBytes (#PCDATA)>
<!ELEMENT VariableLength (ColumnDelimiter?, RecordDelimiter?, TextEncapsulator?, VariablePrimaryKey*, VariableColumn*, ForeignKey*)>
<!ELEMENT FixedLength (Length?, FixedPrimaryKey*, FixedColumn*, ForeignKey*)>
<!ELEMENT ColumnDelimiter (#PCDATA)>
<!ELEMENT RecordDelimiter (#PCDATA)>
<!ELEMENT TextEncapsulator (#PCDATA)>
<!ELEMENT Length (#PCDATA)>
<!ELEMENT VariablePrimaryKey (Name, Description?, (AlphaNumeric | Numeric | Date), Map*)>
<!ELEMENT VariableColumn (Name, Description?, (AlphaNumeric | Numeric | Date), Map*)>
<!ELEMENT FixedPrimaryKey (Name, Description?, (AlphaNumeric | Numeric | Date), FixedRange, Map*)>
<!ELEMENT FixedColumn (Name, Description?, (AlphaNumeric | Numeric | Date), FixedRange, Map*)>
<!ELEMENT AlphaNumeric EMPTY>
<!ELEMENT Numeric (ImpliedAccuracy | Accuracy)?>
<!ELEMENT ImpliedAccuracy (#PCDATA)>
<!ELEMENT Accuracy (#PCDATA)>
<!ELEMENT Date (Format?)>
<!ELEMENT FixedRange (From, (To | Length))>
<!ELEMENT Map (Description?, From, To)>
<!ELEMENT ForeignKey (Name+, References, Alias?)>
<!ELEMENT References (#PCDATA)>
<!ELEMENT Alias (From, To)>
";

/// Render German `DATEV EXTF v700` Buchungsstapel CSV (`skr_code`: `"03"`, `"04"`, or `"42"`).
pub fn render_datev_extf_csv(company_name: &str, moves: &[JournalMove]) -> String {
    render_datev_extf_csv_for_skr(company_name, moves, "03")
}

pub fn render_datev_extf_csv_for_skr(company_name: &str, moves: &[JournalMove], skr_code: &str) -> String {
    let now_ts = Utc::now().format("%Y%m%d%H%M%S000");
    let year = Utc::now().format("%Y");
    let clean_name = company_name.replace('"', "'");
    let skr = match skr_code.trim() { "04" => "04", "42" => "42", _ => "03" };
    let mut out = String::new();
    let _ = writeln!(out, "\"EXTF\";700;21;\"Buchungsstapel\";13;{now_ts};;\"ST\";\"Statera\";\"\";10001;10001;{year}0101;4;{year}0101;{year}1231;\"{clean_name}\";\"ST\";1;0;0;\"EUR\";;;;\"\";{skr};;\"\";\"\"");
    out.push_str("Umsatz (ohne Soll/Haben-Kz);Soll/Haben-Kennzeichen;WKZ Umsatz;Kurs;Basis-Umsatz;WKZ Basis-Umsatz;Konto;Gegenkonto (ohne BU-Schluessel);BU-Schluessel;Belegdatum;Belegfeld 1;Belegfeld 2;Skonto;Buchungstext\n");
    for mv in moves.iter().filter(|m| m.state == MoveState::Posted) {
        let belegdatum = if mv.period_id >= 10_000_000 {
            let mm = ((mv.period_id / 100) % 100).clamp(1, 12);
            let dd = (mv.period_id % 100).clamp(1, 31);
            format!("{dd:02}{mm:02}")
        } else {
            format!("01{:02}", (mv.period_id % 100).clamp(1, 12))
        };
        let has_explicit_vat = mv.lines.iter().any(|l| matches!(l.account_id, 1776 | 1771 | 1576 | 1571 | 3806 | 3801 | 1406 | 1401));
        let primary_account: AccountId = mv.lines.first().map_or(1200, |l| l.account_id);
        for line in mv.lines.iter().skip(1) {
            let (amt, sh) = if line.debit > 0 { (line.debit, "S") } else { (line.credit, "H") };
            if amt == 0 { continue; }
            let bu_key = if has_explicit_vat { "" } else {
                match (skr, line.account_id) {
                    ("03", 8400) | ("04" | "42", 4400) => "3",
                    ("03", 8300) | ("04" | "42", 4300) => "2",
                    ("03", 3400) | ("04" | "42", 5400) => "9",
                    ("03", 3300) | ("04" | "42", 5300) => "8",
                    _ => "",
                }
            };
            let clean_ref = mv.reference.replace([';', '\r', '\n'], " ").replace('"', "'");
            let clean_lbl = line.label.replace([';', '\r', '\n'], " ").replace('"', "'");
            let _ = writeln!(out, "{},{:02};{sh};EUR;;;;{};{};{bu_key};{belegdatum};\"{clean_ref}\";;;\"{clean_lbl}\"",
                amt / 100, amt % 100, line.account_id, primary_account);
        }
    }
    out
}

/// Strict `DATEV EXTF v700` format-spec linter returning `Ok(row_count)` or descriptive errors.
pub fn lint_datev_extf_csv(csv_text: &str) -> Result<usize, Vec<String>> {
    let mut errs = Vec::new();
    let mut lines = csv_text.lines();
    let Some(hdr) = lines.next() else {
        return Err(vec!["missing EXTF header row".to_owned()]);
    };
    let hdr_fields: Vec<&str> = hdr.split(';').collect();
    if hdr_fields.len() < 22 {
        errs.push(format!("EXTF header has {} fields (< 22)", hdr_fields.len()));
    }
    if hdr_fields.first().copied() != Some("\"EXTF\"") {
        errs.push("EXTF header field 1 must be \"EXTF\"".to_owned());
    }
    if hdr_fields.get(1).copied() != Some("700") {
        errs.push("EXTF header field 2 must be version 700".to_owned());
    }
    if hdr_fields.get(2).copied() != Some("21") {
        errs.push("EXTF header field 3 must be category 21 (Buchungsstapel)".to_owned());
    }
    let Some(cols) = lines.next() else {
        errs.push("missing column header line 2".to_owned());
        return Err(errs);
    };
    let col_count = cols.split(';').count();
    if col_count < 14 {
        errs.push(format!("column header too short ({col_count} columns)"));
    }

    let mut data_rows = 0usize;
    for (idx, row) in lines.enumerate() {
        if row.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = row.split(';').collect();
        if fields.len() != col_count {
            errs.push(format!(
                "row {} has {} fields (expected {col_count})",
                idx + 3,
                fields.len()
            ));
            continue;
        }
        if !fields[0].contains(',') {
            errs.push(format!("row {} Umsatz '{}' missing German decimal comma", idx + 3, fields[0]));
        }
        if !matches!(fields[1], "S" | "H") {
            errs.push(format!("row {} invalid S/H indicator '{}'", idx + 3, fields[1]));
        }
        if fields[2] != "EUR" {
            errs.push(format!("row {} invalid currency '{}'", idx + 3, fields[2]));
        }
        data_rows += 1;
    }

    if errs.is_empty() {
        Ok(data_rows)
    } else {
        Err(errs)
    }
}

/// Render DTD-valid `GoBD Z3` / `GDPdU` `index.xml` referencing `gdpdu-01-08-2002.dtd`
/// with complete `<VariablePrimaryKey>` and `<VariableColumn>` definitions.
pub fn render_gobd_index_xml(company_name: &str) -> String {
    let name = xml_escape(company_name);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE DataSet SYSTEM \"gdpdu-01-08-2002.dtd\">\n\
<DataSet>\n\
  <Version>1.0</Version>\n\
  <DataSupplier>\n\
    <Name>{name}</Name>\n\
    <Location>DE</Location>\n\
    <Comment>Statera Formally Verified PQC Ledger (ML-DSA-65, GoBD Z3)</Comment>\n\
  </DataSupplier>\n\
  <Media>\n\
    <Name>Statera GoBD Z3 IDEA Export</Name>\n\
    <Table>\n\
      <URL>accounts.csv</URL>\n\
      <Name>Accounts</Name>\n\
      <Description>Chart of Accounts (SKR03/SKR04)</Description>\n\
      <UTF8/>\n\
      <DecimalSymbol>.</DecimalSymbol>\n\
      <VariableLength>\n\
        <ColumnDelimiter>;</ColumnDelimiter>\n\
        <VariablePrimaryKey><Name>code</Name><Numeric/></VariablePrimaryKey>\n\
        <VariableColumn><Name>name_de</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>kind</Name><AlphaNumeric/></VariableColumn>\n\
      </VariableLength>\n\
    </Table>\n\
    <Table>\n\
      <URL>journal_moves.csv</URL>\n\
      <Name>JournalMoves</Name>\n\
      <Description>Posted Double-Entry Journal Headers</Description>\n\
      <UTF8/>\n\
      <DecimalSymbol>.</DecimalSymbol>\n\
      <VariableLength>\n\
        <ColumnDelimiter>;</ColumnDelimiter>\n\
        <VariablePrimaryKey><Name>move_id</Name><Numeric/></VariablePrimaryKey>\n\
        <VariableColumn><Name>period_id</Name><Numeric/></VariableColumn>\n\
        <VariableColumn><Name>reference</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>state</Name><AlphaNumeric/></VariableColumn>\n\
      </VariableLength>\n\
    </Table>\n\
    <Table>\n\
      <URL>journal_lines.csv</URL>\n\
      <Name>JournalLines</Name>\n\
      <Description>Posted Double-Entry Journal Lines (Minor Units EUR)</Description>\n\
      <UTF8/>\n\
      <DecimalSymbol>.</DecimalSymbol>\n\
      <VariableLength>\n\
        <ColumnDelimiter>;</ColumnDelimiter>\n\
        <VariableColumn><Name>move_id</Name><Numeric/></VariableColumn>\n\
        <VariableColumn><Name>account_code</Name><Numeric/></VariableColumn>\n\
        <VariableColumn><Name>debit_minor</Name><Numeric/></VariableColumn>\n\
        <VariableColumn><Name>credit_minor</Name><Numeric/></VariableColumn>\n\
        <VariableColumn><Name>label</Name><AlphaNumeric/></VariableColumn>\n\
      </VariableLength>\n\
    </Table>\n\
    <Table>\n\
      <URL>audit_chain.csv</URL>\n\
      <Name>PqAuditChain</Name>\n\
      <Description>FIPS 204 ML-DSA-65 Tamper-Evident Audit Chain</Description>\n\
      <UTF8/>\n\
      <DecimalSymbol>.</DecimalSymbol>\n\
      <VariableLength>\n\
        <ColumnDelimiter>;</ColumnDelimiter>\n\
        <VariablePrimaryKey><Name>seq</Name><Numeric/></VariablePrimaryKey>\n\
        <VariableColumn><Name>event_type</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>entry_hash_hex</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>signature_hex</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>created_at</Name><AlphaNumeric/></VariableColumn>\n\
      </VariableLength>\n\
    </Table>\n\
  </Media>\n\
</DataSet>\n"
    )
}

/// Build a complete `GoBD Z3 IDEA ZIP` archive containing `gdpdu-01-08-2002.dtd`, DTD-valid
/// `index.xml`, `accounts.csv`, `journal_moves.csv`, `journal_lines.csv`, `audit_chain.csv`,
/// and `Verfahrensdokumentation.md` (`L1`).
pub fn build_gobd_z3_zip(db: &StateraDb, company_id: CompanyId) -> Result<Vec<u8>, StoreError> {
    let comp = db.get_company(company_id)?;
    let moves = db.list_journal_moves(company_id)?;
    let tb = db.trial_balance(company_id)?;
    let ver = db.verify_company(company_id)?;
    if !ver.ok {
        return Err(StoreError::Integrity(format!(
            "GoBD Z3 export aborted (fail-closed): ledger/audit verification failed ({})",
            ver.issues.join("; ")
        )));
    }

    let csv_cell = |s: &str| s.replace([';', '\r', '\n'], " ");
    let mut accounts_csv = String::new();
    for r in &tb {
        let _ = writeln!(accounts_csv, "{};{};account", r.code, csv_cell(&r.name));
    }
    let mut moves_csv = String::new();
    let mut lines_csv = String::new();
    for mv in moves.iter().filter(|m| m.state == MoveState::Posted) {
        let _ = writeln!(moves_csv, "{};{};{};posted", mv.id, mv.period_id, csv_cell(&mv.reference));
        for l in &mv.lines {
            let _ = writeln!(lines_csv, "{};{};{};{};{}", mv.id, l.account_id, l.debit, l.credit, csv_cell(&l.label));
        }
    }

    let mut audit_csv = String::new();
    let mut stmt = db.conn_ref().prepare(
        "SELECT seq, event_type, entry_hash_hex, signature_hex, created_at FROM audit_chain ORDER BY seq ASC",
    )?;
    let audit_rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (seq, ev, hash, sig, ts) in audit_rows {
        let _ = writeln!(audit_csv, "{seq};{};{hash};{sig};{ts}", csv_cell(&ev));
    }

    let verfahren = db.render_verfahrensdokumentation_md(company_id)?;

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in [
            ("gdpdu-01-08-2002.dtd", GDPDU_01_08_2002_DTD.as_bytes()),
            ("index.xml", render_gobd_index_xml(&comp.name).as_bytes()),
            ("accounts.csv", accounts_csv.as_bytes()),
            ("journal_moves.csv", moves_csv.as_bytes()),
            ("journal_lines.csv", lines_csv.as_bytes()),
            ("audit_chain.csv", audit_csv.as_bytes()),
            ("Verfahrensdokumentation.md", verfahren.as_bytes()),
        ] {
            zw.start_file(name, opts)
                .map_err(|e| StoreError::Integrity(format!("GoBD ZIP write {name}: {e}")))?;
            zw.write_all(data)
                .map_err(|e| StoreError::Integrity(format!("GoBD ZIP data {name}: {e}")))?;
        }
        zw.finish()
            .map_err(|e| StoreError::Integrity(format!("GoBD ZIP finalize: {e}")))?;
    }
    Ok(cursor.into_inner())
}

fn format_signed_eur(minor: i128) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

/// Render German `ELSTER` `UStVA` (`Umsatzsteuer-Voranmeldung`) XML supporting standalone & `Organschaft`.
pub fn render_elster_ustva_xml(
    steuernummer: &str,
    company_name: &str,
    ustva: &UstvaReturn,
    test_mode: bool,
) -> String {
    let year = ustva.period_id / 100;
    let month = ustva.period_id % 100;
    let kz81_eur = ustva.kz81_net19_minor / 100;
    let kz86_eur = ustva.kz86_net7_minor / 100;
    let kz66 = format_signed_eur(ustva.kz66_input_vat_minor);
    let kz83 = format_signed_eur(ustva.zahllast_minor);
    let testmerker = if test_mode { "<Testmerker>700000004</Testmerker>" } else { "" };
    let bufa_digits: String = steuernummer.chars().filter(char::is_ascii_digit).take(4).collect();
    let empfaenger_bufa = if test_mode { "9198" } else if bufa_digits.len() == 4 { bufa_digits.as_str() } else { "" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
  <TransferHeader version=\"11\">\n\
    <Verfahren>ElsterAnmeldung</Verfahren>\n\
    <DatenArt>UStVA</DatenArt>\n\
    <Vorgang>send-Auth</Vorgang>\n\
    {testmerker}\n\
    <HerstellerID>74931</HerstellerID>\n\
    <DatenLieferant>{}</DatenLieferant>\n\
  </TransferHeader>\n\
  <DatenTeil>\n\
    <Nutzdatenblock>\n\
      <NutzdatenHeader version=\"11\"><NutzdatenTicket>USTVA-{}</NutzdatenTicket><Empfaenger id=\"F\">{empfaenger_bufa}</Empfaenger></NutzdatenHeader>\n\
      <Nutzdaten>\n\
        <Anmeldungssteuern art=\"UStVA\" version=\"{year}01\">\n\
          <Steuerfall>\n\
            <Umsatzsteuervoranmeldung>\n\
              <Jahr>{year}</Jahr>\n\
              <Zeitraum>{month:02}</Zeitraum>\n\
              <Steuernummer>{}</Steuernummer>\n\
              <Kz81>{kz81_eur}</Kz81>\n\
              <Kz86>{kz86_eur}</Kz86>\n\
              <Kz66>{kz66}</Kz66>\n\
              <Kz83>{kz83}</Kz83>\n\
            </Umsatzsteuervoranmeldung>\n\
          </Steuerfall>\n\
        </Anmeldungssteuern>\n\
      </Nutzdaten>\n\
    </Nutzdatenblock>\n\
  </DatenTeil>\n\
</Elster>\n",
        xml_escape(company_name),
        ustva.period_id,
        xml_escape(steuernummer),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElsterZmRow {
    pub buyer_vat_id: String,
    pub amount_eur: u64,
    pub kind_code: String, // "L" (Lieferung) | "S" (Sonstige Leistung)
}

/// Render German `ELSTER ZM` (`Zusammenfassende Meldung` § 18a `UStG`) XML.
pub fn render_elster_zm_xml(sender_vat_id: &str, year: u32, month: u32, rows: &[ElsterZmRow]) -> String {
    let mut items = String::new();
    for r in rows {
        let _ = writeln!(
            items,
            "          <ZmZeile><UStIdNr>{}</UStIdNr><Betrag>{}</Betrag><Art>{}</Art></ZmZeile>",
            xml_escape(&r.buyer_vat_id),
            r.amount_eur,
            xml_escape(&r.kind_code)
        );
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
  <TransferHeader version=\"11\"><Verfahren>ElsterAnmeldung</Verfahren><DatenArt>ZMDO</DatenArt><Vorgang>send-Auth</Vorgang></TransferHeader>\n\
  <DatenTeil><Nutzdatenblock><Nutzdaten><ZusammenfassendeMeldung><MelderUStIdNr>{}</MelderUStIdNr><Jahr>{year}</Jahr><Zeitraum>{month:02}</Zeitraum>\n{items}        </ZusammenfassendeMeldung></Nutzdaten></Nutzdatenblock></DatenTeil>\n\
</Elster>\n",
        xml_escape(sender_vat_id)
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElsterOssRow {
    pub country_code: String,
    pub vat_rate_bps: u64,
    pub taxable_minor: MinorUnits,
    pub vat_minor: MinorUnits,
}

/// Render EU `OSS` (`One-Stop-Shop` § 18j `UStG`) quarterly XML summary.
pub fn render_elster_oss_xml(vat_id: &str, year: u32, quarter: u32, rows: &[ElsterOssRow]) -> String {
    let mut items = String::new();
    for r in rows {
        let _ = writeln!(
            items,
            "      <OssPosition><Country>{}</Country><RatePct>{}.{:02}</RatePct><TaxableEUR>{}.{:02}</TaxableEUR><VatEUR>{}.{:02}</VatEUR></OssPosition>",
            xml_escape(&r.country_code),
            r.vat_rate_bps / 100,
            r.vat_rate_bps % 100,
            r.taxable_minor / 100,
            r.taxable_minor % 100,
            r.vat_minor / 100,
            r.vat_minor % 100,
        );
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ElsterOssReturn vatId=\"{}\" year=\"{year}\" quarter=\"Q{quarter}\">\n{items}</ElsterOssReturn>\n",
        xml_escape(vat_id)
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElsterKasseSpec {
    pub steuernummer: String,
    pub company_name: String,
    pub betriebsstaette: String,
    pub kasse_serial: String,
    pub tse_serial: String,
    pub tse_cert_id: String,
    pub acquired_date: String,
}

/// Render German `§ 146a Abs. 4 AO` (`Kassenmeldung`) ELSTER XML registration payload per physical `Kasse`.
pub fn render_elster_kasse_146a_xml(spec: &ElsterKasseSpec) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n\
  <TransferHeader version=\"11\"><Verfahren>ElsterMitteilung</Verfahren><DatenArt>Kassenmeldung</DatenArt><Vorgang>send-Auth</Vorgang></TransferHeader>\n\
  <DatenTeil><Nutzdatenblock><Nutzdaten>\n\
    <Kassenmeldung146a>\n\
      <Steuernummer>{}</Steuernummer>\n\
      <Steuerpflichtiger>{}</Steuerpflichtiger>\n\
      <Betriebsstaette>{}</Betriebsstaette>\n\
      <ElektronischesAufzeichnungssystem>\n\
        <Seriennummer>{}</Seriennummer>\n\
        <TseSeriennummer>{}</TseSeriennummer>\n\
        <TseZertifizierungsId>{}</TseZertifizierungsId>\n\
        <Anschaffungsdatum>{}</Anschaffungsdatum>\n\
      </ElektronischesAufzeichnungssystem>\n\
    </Kassenmeldung146a>\n\
  </Nutzdaten></Nutzdatenblock></DatenTeil>\n\
</Elster>\n",
        xml_escape(&spec.steuernummer),
        xml_escape(&spec.company_name),
        xml_escape(&spec.betriebsstaette),
        xml_escape(&spec.kasse_serial),
        xml_escape(&spec.tse_serial),
        xml_escape(&spec.tse_cert_id),
        xml_escape(&spec.acquired_date),
    )
}

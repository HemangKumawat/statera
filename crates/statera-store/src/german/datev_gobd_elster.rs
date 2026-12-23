//! German statutory exports & validators (`Wave 1.3a`, `D12`, `L1`, `L3`):
//! - `DATEV EXTF v700` Buchungsstapel CSV + strict format-spec linter (`lint_datev_extf_csv`)
//! - `GoBD Z3 IDEA ZIP` (`gdpdu-01-08-2002.dtd` + `<VariableColumn>` `index.xml` + CSVs + `Verfahrensdokumentation.md`)
//! - `ELSTER` XML generators (`UStVA`, `ZM`, `EU OSS`, `§ 146a(4) AO` Kassenmeldung)

use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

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
<!ELEMENT Table (URL, Name?, Description?, Validity?, (UTF8 | ANSI | UTF16 | UTF7)?, DecimalSymbol?, DigitGroupingSymbol?, SkipNumBytes?, Range?, (VariableLength | FixedLength))>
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
pub fn render_datev_extf_csv(company_name: &str, moves: &[JournalMove]) -> String { render_datev_extf_csv_for_skr(company_name, moves, "03") }

pub fn render_datev_extf_csv_for_skr(company_name: &str, moves: &[JournalMove], skr_code: &str) -> String {
    let empty = std::collections::HashMap::new();
    render_datev_extf_csv_with_meta(company_name, "", "", moves, skr_code, &empty)
}

pub fn render_datev_extf_csv_with_meta<S: std::hash::BuildHasher>(
    company_name: &str,
    beraternummer: &str,
    mandantennummer: &str,
    moves: &[JournalMove],
    skr_code: &str,
    booking_dates: &std::collections::HashMap<u64, String, S>,
) -> String {
    render_datev_extf_csv_with_meta_year(company_name, beraternummer, mandantennummer, moves, skr_code, booking_dates, None)
}

fn csv_cell(s: &str) -> String {
    let cleaned = s.replace([';', '\r', '\n'], " ");
    let trimmed = cleaned.trim();
    if trimmed.starts_with(['=', '+', '-', '@', '\t']) { format!("'{trimmed}") } else { trimmed.to_owned() }
}

fn datev_text_cell(s: &str, max_chars: usize) -> String {
    csv_cell(s).replace('"', "'").chars().take(max_chars).collect()
}

pub fn render_datev_extf_csv_with_meta_year<S: std::hash::BuildHasher>(
    company_name: &str,
    beraternummer: &str,
    mandantennummer: &str,
    moves: &[JournalMove],
    skr_code: &str,
    booking_dates: &std::collections::HashMap<u64, String, S>,
    explicit_year: Option<u32>,
) -> String {
    let berlin = crate::slice9::berlin_now();
    let now_ts = berlin.format("%Y%m%d%H%M%S000");
    let year = berlin.format("%Y");
    let clean_name = datev_text_cell(company_name, 30);
    let skr = match skr_code.trim() { "04" => "04", "42" => "42", _ => "03" };
    let mut out = String::new();
    let clean_berater = if !beraternummer.is_empty() && beraternummer.chars().all(|c| c.is_ascii_digit()) { beraternummer } else { "10001" };
    let clean_mandant = if !mandantennummer.is_empty() && mandantennummer.chars().all(|c| c.is_ascii_digit()) { mandantennummer } else { "10001" };
    let derived_year_u = explicit_year.map(u64::from).or_else(|| {
        moves.iter().filter(|m| m.state == MoveState::Posted && m.period_id >= 200_001)
            .map(|m| if m.period_id >= 10_000_000 { m.period_id / 10_000 } else { m.period_id / 100 })
            .max()
    });
    let derived_year = derived_year_u.map_or_else(|| year.to_string(), |y| y.to_string());
    // EXTF v700 header (31 fields): Field 26 = Reserviert (MUST be empty), Field 27 = Sachkontenrahmen ("03"/"04"/"42"), Field 31 = Anwendungsinformation.
    let _ = writeln!(out, "\"EXTF\";700;21;\"Buchungsstapel\";13;{now_ts};;\"ST\";\"Statera\";\"\";{clean_berater};{clean_mandant};{derived_year}0101;4;{derived_year}0101;{derived_year}1231;\"{clean_name}\";\"ST\";1;0;0;\"EUR\";;;;;\"{skr}\";;;;\"Statera\"");
    out.push_str("Umsatz (ohne Soll/Haben-Kz);Soll/Haben-Kennzeichen;WKZ Umsatz;Kurs;Basis-Umsatz;WKZ Basis-Umsatz;Konto;Gegenkonto (ohne BU-Schluessel);BU-Schluessel;Belegdatum;Belegfeld 1;Belegfeld 2;Skonto;Buchungstext\n");
    for mv in moves.iter().filter(|m| {
        if m.state != MoveState::Posted { return false; }
        if let Some(ey) = explicit_year && m.period_id >= 200_001 {
            let my = if m.period_id >= 10_000_000 { m.period_id / 10_000 } else { m.period_id / 100 };
            return my == u64::from(ey);
        }
        true
    }) {
        let belegdatum = booking_dates
            .get(&mv.id)
            .and_then(|d| {
                let parts: Vec<&str> = d.trim().split('-').collect();
                let mm = parts.get(1).copied()?;
                let dd: String = parts.get(2)?.chars().take(2).collect();
                (parts.len() == 3 && mm.len() == 2 && mm.bytes().all(|b| b.is_ascii_digit())
                    && dd.len() == 2 && dd.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| format!("{dd}{mm}"))
            })
            .unwrap_or_else(|| {
                if mv.period_id >= 10_000_000 {
                    let mm = ((mv.period_id / 100) % 100).clamp(1, 12);
                    let dd = (mv.period_id % 100).clamp(1, 31);
                    format!("{dd:02}{mm:02}")
                } else {
                    format!("01{:02}", (mv.period_id % 100).clamp(1, 12))
                }
            });
        // Statera books every VAT line explicitly in double-entry; suppress DATEV Automatik-Konten
        // with BU=40 (Aufhebung der Automatik) on both explicit-VAT and 0%/§ 19 UStG moves so DATEV
        // never double-extracts VAT or invents 19% Vorsteuer on Kleinunternehmer/0% vendor bills.
        let debits: Vec<_> = mv.lines.iter().filter(|l| l.debit > 0).collect();
        let credits: Vec<_> = mv.lines.iter().filter(|l| l.credit > 0).collect();
        let anchor_single_debit = debits.len() == 1 && !credits.iter().any(|c| c.account_id == debits[0].account_id);
        let anchor_single_credit = credits.len() == 1 && !debits.iter().any(|d| d.account_id == credits[0].account_id);
        let (anchor_acc, paired_lines): (AccountId, Vec<(&statera_core::ledger::JournalLine, &str)>) = if anchor_single_debit {
            (debits[0].account_id, credits.into_iter().map(|l| (l, "H")).collect())
        } else if anchor_single_credit {
            (credits[0].account_id, debits.into_iter().map(|l| (l, "S")).collect())
        } else {
            let preferred_transit: AccountId = if skr == "03" { 1590 } else { 1370 };
            let clearing = [preferred_transit, 1591, 1371, 9998, 9999]
                .into_iter()
                .find(|c| !mv.lines.iter().any(|l| l.account_id == *c))
                .unwrap_or(9999);
            (clearing, mv.lines.iter().map(|l| (l, if l.debit > 0 { "S" } else { "H" })).collect())
        };
        let is_auto = |acc: AccountId| matches!(
            (skr, acc),
            ("03", 8400 | 8736 | 8300 | 8731 | 3400 | 3300 | 3123 | 3125)
                | ("04" | "42", 4400 | 4736 | 4300 | 4731 | 5400 | 5300 | 5923 | 5925)
                | ("42", 4610)
        );
        for (line, sh) in paired_lines {
            let amt = if line.debit > 0 { line.debit } else { line.credit };
            if amt == 0 { continue; }
            let bu_key = if is_auto(line.account_id) || is_auto(anchor_acc) { "40" } else { "" };
            let clean_ref = datev_text_cell(&mv.reference, 36);
            let clean_lbl = datev_text_cell(&line.label, 60);
            let _ = writeln!(out, "{},{:02};{sh};EUR;;;;{};{};{bu_key};{belegdatum};\"{clean_ref}\";;;\"{clean_lbl}\"", amt / 100, amt % 100, line.account_id, anchor_acc);
        }
    }
    out
}

/// Strict `DATEV EXTF v700` format-spec linter returning `Ok(row_count)` or descriptive errors.
pub fn lint_datev_extf_csv(csv_text: &str) -> Result<usize, Vec<String>> {
    let mut errs = Vec::new();
    let mut lines = csv_text.lines();
    let Some(hdr) = lines.next() else { return Err(vec!["missing EXTF header row".to_owned()]); };
    let hf: Vec<&str> = hdr.split(';').collect();
    if hf.len() < 31 { errs.push(format!("EXTF header has {} fields (< 31)", hf.len())); }
    if hf.first().copied() != Some("\"EXTF\"") { errs.push("EXTF header field 1 must be \"EXTF\"".to_owned()); }
    if hf.get(1).copied() != Some("700") { errs.push("EXTF header field 2 must be version 700".to_owned()); }
    if hf.get(2).copied() != Some("21") { errs.push("EXTF header field 3 must be category 21 (Buchungsstapel)".to_owned()); }
    if hf.get(25).is_some_and(|v| !v.is_empty()) { errs.push("EXTF header field 26 (Reserviert) must be empty".to_owned()); }
    if !matches!(hf.get(26).copied(), Some("\"03\"" | "\"04\"" | "\"42\"")) {
        errs.push("EXTF header field 27 (Sachkontenrahmen) must be \"03\", \"04\", or \"42\"".to_owned());
    }
    let Some(cols) = lines.next() else {
        errs.push("missing column header line 2".to_owned());
        return Err(errs);
    };
    let col_count = cols.split(';').count();
    if col_count < 14 { errs.push(format!("column header too short ({col_count} columns)")); }
    let mut data_rows = 0usize;
    for (idx, row) in lines.enumerate() {
        if row.trim().is_empty() { continue; }
        let fields: Vec<&str> = row.split(';').collect();
        if fields.len() != col_count {
            errs.push(format!("row {} has {} fields (expected {col_count})", idx + 3, fields.len()));
            continue;
        }
        if !fields[0].contains(',') { errs.push(format!("row {} Umsatz '{}' missing German decimal comma", idx + 3, fields[0])); }
        if !matches!(fields[1], "S" | "H") { errs.push(format!("row {} invalid S/H indicator '{}'", idx + 3, fields[1])); }
        if fields[2] != "EUR" { errs.push(format!("row {} invalid currency '{}'", idx + 3, fields[2])); }
        if !fields[6].is_empty() && fields[6] == fields[7] {
            errs.push(format!("row {} illegal self-posting Konto==Gegenkonto ({})", idx + 3, fields[6]));
        }
        data_rows += 1;
    }
    if errs.is_empty() { Ok(data_rows) } else { Err(errs) }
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
    <Comment>Statera Verified Double-Entry Ledger (GoBD Z3)</Comment>\n\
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
        <VariableColumn><Name>booking_date</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>reference</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>state</Name><AlphaNumeric/></VariableColumn>\n\
      </VariableLength>\n\
    </Table>\n\
    <Table>\n\
      <URL>journal_lines.csv</URL>\n\
      <Name>JournalLines</Name>\n\
      <Description>Posted Double-Entry Journal Lines (EUR, 2 Implied Decimals)</Description>\n\
      <UTF8/>\n\
      <DecimalSymbol>.</DecimalSymbol>\n\
      <VariableLength>\n\
        <ColumnDelimiter>;</ColumnDelimiter>\n\
        <VariableColumn><Name>move_id</Name><Numeric/></VariableColumn>\n\
        <VariableColumn><Name>account_code</Name><Numeric/></VariableColumn>\n\
        <VariableColumn><Name>debit_minor</Name><Numeric><ImpliedAccuracy>2</ImpliedAccuracy></Numeric></VariableColumn>\n\
        <VariableColumn><Name>credit_minor</Name><Numeric><ImpliedAccuracy>2</ImpliedAccuracy></Numeric></VariableColumn>\n\
        <VariableColumn><Name>label</Name><AlphaNumeric/></VariableColumn>\n\
      </VariableLength>\n\
    </Table>\n\
    <Table>\n\
      <URL>audit_chain.csv</URL>\n\
      <Name>AuditChain</Name>\n\
      <Description>FIPS 204 Tamper-Evident Audit Chain</Description>\n\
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
    <Table>\n\
      <URL>belege_index.csv</URL>\n\
      <Name>BelegeIndex</Name>\n\
      <Description>Archived Voucher Register (SHA3-256 &amp; Retention)</Description>\n\
      <UTF8/>\n\
      <DecimalSymbol>.</DecimalSymbol>\n\
      <VariableLength>\n\
        <ColumnDelimiter>;</ColumnDelimiter>\n\
        <VariablePrimaryKey><Name>doc_id</Name><Numeric/></VariablePrimaryKey>\n\
        <VariableColumn><Name>doc_date</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>doc_ref</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>counterparty</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>amount_minor</Name><Numeric><ImpliedAccuracy>2</ImpliedAccuracy></Numeric></VariableColumn>\n\
        <VariableColumn><Name>canonical_rel_path</Name><AlphaNumeric/></VariableColumn>\n\
        <VariableColumn><Name>sha3_256</Name><AlphaNumeric/></VariableColumn>\n\
      </VariableLength>\n\
    </Table>\n\
  </Media>\n\
</DataSet>\n"
    )
}

/// Build a complete `GoBD Z3 IDEA ZIP` archive (`gdpdu-01-08-2002.dtd`, DTD-valid `index.xml`,
/// `accounts.csv`, `journal_moves.csv`, `journal_lines.csv`, `audit_chain.csv`, `belege_index.csv`,
/// and `Verfahrensdokumentation.md`).
pub fn build_gobd_z3_zip(db: &StateraDb, company_id: CompanyId) -> Result<Vec<u8>, StoreError> { build_gobd_z3_zip_scoped(db, company_id, false) }
pub fn build_gobd_z3_zip_scoped(db: &StateraDb, company_id: CompanyId, exclude_sensitive_docs: bool) -> Result<Vec<u8>, StoreError> {
    let comp = db.get_company(company_id)?;
    let moves = db.list_standalone_journal_moves(company_id)?;
    let tb = db.trial_balance(company_id)?;
    let ver = db.verify_company(company_id)?;
    if !ver.ok { return Err(StoreError::Integrity(format!("GoBD Z3 export aborted: {}", ver.issues.join("; ")))); }
    let mut accounts_csv = String::new();
    let mut astmt = db.conn_ref().prepare("SELECT code, name_de, kind FROM accounts WHERE company_id = ?1 AND code IS NOT NULL ORDER BY code ASC")?;
    let acct_rows: Vec<(i64, String, String)> = astmt.query_map(rusqlite::params![crate::db::to_i64(company_id)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
    let mut seen_codes = std::collections::BTreeSet::new();
    for (code, name_de, kind) in &acct_rows {
        seen_codes.insert(*code);
        let _ = writeln!(accounts_csv, "{code};{};{}", csv_cell(name_de), csv_cell(kind));
    }
    for r in &tb {
        let c_i = i64::try_from(r.code).unwrap_or(0);
        if seen_codes.insert(c_i) { let _ = writeln!(accounts_csv, "{};{};account", r.code, csv_cell(&r.name)); }
    }
    let (mut moves_csv, mut lines_csv) = (String::new(), String::new());
    let date_map = db.journal_move_booking_dates(company_id)?;
    for mv in moves.iter().filter(|m| m.state == MoveState::Posted) {
        let bdate = date_map.get(&mv.id).map_or("", String::as_str);
        let _ = writeln!(moves_csv, "{};{};{};{};posted", mv.id, mv.period_id, csv_cell(bdate), csv_cell(&mv.reference));
        for l in &mv.lines { let _ = writeln!(lines_csv, "{};{};{};{};{}", mv.id, l.account_id, l.debit, l.credit, csv_cell(&l.label)); }
    }
    let mut audit_csv = String::new();
    let mut stmt = db.conn_ref().prepare(
        "SELECT seq, event_type, entry_hash_hex, signature_hex, created_at FROM audit_chain WHERE company_id = ?1 OR (company_id = 0 AND event_type IN ('system.fiscal_latch', 'audit.key_init', 'system.init')) ORDER BY seq ASC",
    )?;
    for row in stmt.query_map(rusqlite::params![crate::db::to_i64(company_id)?], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?)))? {
        let (seq, ev, hash, sig, ts) = row?;
        let _ = writeln!(audit_csv, "{seq};{};{hash};{sig};{ts}", csv_cell(&ev));
    }
    let mut belege_csv = String::new();
    for d in db.list_doc_vault(company_id)?.into_iter().filter(|d| !exclude_sensitive_docs || !statera_core::docvault::is_non_fiscal_restricted_doc_category(d.category.as_str())) {
        let _ = writeln!(belege_csv, "{};{};{};{};{};{};{}", d.id, csv_cell(&d.doc_date), csv_cell(&d.doc_ref), csv_cell(&d.counterparty), d.amount_minor, csv_cell(&d.canonical_rel_path), d.sha3_256);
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
            ("belege_index.csv", belege_csv.as_bytes()),
            ("Verfahrensdokumentation.md", verfahren.as_bytes()),
        ] {
            zw.start_file(name, opts).map_err(|e| StoreError::Integrity(format!("GoBD ZIP {name}: {e}")))?;
            zw.write_all(data).map_err(|e| StoreError::Integrity(format!("GoBD ZIP data {name}: {e}")))?;
        }
        zw.finish().map_err(|e| StoreError::Integrity(format!("GoBD ZIP finalize: {e}")))?;
    }
    Ok(cursor.into_inner())
}

fn format_signed_eur(minor: i128) -> String {
    let abs = minor.unsigned_abs();
    format!("{}{}.{:02}", if minor < 0 { "-" } else { "" }, abs / 100, abs % 100)
}

/// Render German `ELSTER` `UStVA` XML with strict `de_prod` `HerstellerID` enforcement.
pub fn render_elster_ustva_xml_checked(steuernummer: &str, company_name: &str, ustva: &UstvaReturn, test_mode: bool) -> Result<String, StoreError> {
    render_elster_ustva_xml_checked_opt(steuernummer, company_name, ustva, test_mode, None)
}

pub fn validate_elster_steuernummer(steuernummer: &str, test_mode: bool) -> Result<String, StoreError> {
    if test_mode && (steuernummer.trim().is_empty() || steuernummer == "SANDBOX_STEUERNUMMER_UNSET") { return Ok("SANDBOX_STEUERNUMMER_UNSET".to_owned()); }
    let digits: String = steuernummer.chars().filter(char::is_ascii_digit).collect();
    if !test_mode && digits.len() != 13 { return Err(StoreError::Conflict(format!("Production ELSTER export requires a valid 13-digit Bundesschema Steuernummer (got {} digits)", digits.len()))); }
    if digits.len() < 10 { return Err(StoreError::Conflict("ELSTER export requires a configured German Steuernummer (min 10 digits in test mode, 13-digit Bundesschema in de_prod)".to_owned())); }
    Ok(digits)
}

pub fn render_elster_ustva_xml_checked_opt(steuernummer: &str, company_name: &str, ustva: &UstvaReturn, test_mode: bool, hersteller_override: Option<&str>) -> Result<String, StoreError> {
    let hersteller_id = crate::german::tax_exports::resolve_elster_hersteller_id_opt(hersteller_override, test_mode)?;
    let clean_stnr = validate_elster_steuernummer(steuernummer, test_mode)?;
    Ok(render_elster_ustva_xml_with_id(&clean_stnr, company_name, ustva, test_mode, &hersteller_id))
}

/// Render German `ELSTER` `UStVA` (`Umsatzsteuer-Voranmeldung`) XML (test-mode helper).
pub fn render_elster_ustva_xml(steuernummer: &str, company_name: &str, ustva: &UstvaReturn, test_mode: bool) -> String {
    let hersteller_id = crate::german::tax_exports::resolve_elster_hersteller_id(test_mode).unwrap_or_else(|_| "74931".to_owned());
    render_elster_ustva_xml_with_id(steuernummer, company_name, ustva, test_mode, &hersteller_id)
}

fn render_elster_ustva_xml_with_id(
    steuernummer: &str, company_name: &str, ustva: &UstvaReturn, test_mode: bool, hersteller_id: &str,
) -> String {
    let (year, month) = if ustva.period_id >= 10_000_000 { (ustva.period_id / 10_000, (ustva.period_id / 100) % 100) } else { (ustva.period_id / 100, ustva.period_id % 100) };
    let (kz81_eur, kz86_eur) = (ustva.kz81_net19_minor / 100, ustva.kz86_net7_minor / 100);
    let (kz66, kz83) = (format_signed_eur(ustva.kz66_input_vat_minor), format_signed_eur(ustva.zahllast_minor));
    let mut rc_xml = String::new();
    if ustva.kz47_rc_vat_minor != 0 || ustva.kz46_rc_base_minor != 0 {
        let _ = write!(rc_xml, "\n              <Kz46>{}</Kz46>\n              <Kz47>{}</Kz47>",
            ustva.kz46_rc_base_minor / 100, format_signed_eur(ustva.kz47_rc_vat_minor));
    }
    if ustva.kz85_rc_noneu_vat_minor != 0 || ustva.kz84_rc_noneu_base_minor != 0 {
        let _ = write!(rc_xml, "\n              <Kz84>{}</Kz84>\n              <Kz85>{}</Kz85>",
            ustva.kz84_rc_noneu_base_minor / 100, format_signed_eur(ustva.kz85_rc_noneu_vat_minor));
    }
    if ustva.kz67_rc_input_vat_minor != 0 {
        let _ = write!(rc_xml, "\n              <Kz67>{}</Kz67>", format_signed_eur(ustva.kz67_rc_input_vat_minor));
    }
    let testmerker = if test_mode { "<Testmerker>700000004</Testmerker>" } else { "" };
    let bufa_digits: String = steuernummer.chars().filter(char::is_ascii_digit).take(4).collect();
    let empfaenger_bufa = if test_mode { "9198" } else if bufa_digits.len() == 4 { bufa_digits.as_str() } else { "" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n  <TransferHeader version=\"11\">\n    <Verfahren>ElsterAnmeldung</Verfahren>\n    <DatenArt>UStVA</DatenArt>\n    <Vorgang>send-Auth</Vorgang>\n    {testmerker}\n    <HerstellerID>{hersteller_id}</HerstellerID>\n    <DatenLieferant>{}</DatenLieferant>\n  </TransferHeader>\n  <DatenTeil>\n    <Nutzdatenblock>\n      <NutzdatenHeader version=\"11\"><NutzdatenTicket>USTVA-{}</NutzdatenTicket><Empfaenger id=\"F\">{empfaenger_bufa}</Empfaenger></NutzdatenHeader>\n      <Nutzdaten>\n        <Anmeldungssteuern art=\"UStVA\" version=\"{year}01\">\n          <Steuerfall>\n            <Umsatzsteuervoranmeldung>\n              <Jahr>{year}</Jahr>\n              <Zeitraum>{month:02}</Zeitraum>\n              <Steuernummer>{}</Steuernummer>\n              <Kz81>{kz81_eur}</Kz81>\n              <Kz86>{kz86_eur}</Kz86>{rc_xml}\n              <Kz66>{kz66}</Kz66>\n              <Kz83>{kz83}</Kz83>\n            </Umsatzsteuervoranmeldung>\n          </Steuerfall>\n        </Anmeldungssteuern>\n      </Nutzdaten>\n    </Nutzdatenblock>\n  </DatenTeil>\n</Elster>\n",
        xml_escape(company_name), ustva.period_id, xml_escape(steuernummer),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElsterZmRow { pub buyer_vat_id: String, pub amount_eur: u64, pub kind_code: String }

/// Render German `ELSTER ZM` (`Zusammenfassende Meldung` § 18a `UStG`) preview XML (Steuerberater/ERiC mapping summary).
pub fn render_elster_zm_xml(sender_vat_id: &str, year: u32, month: u32, rows: &[ElsterZmRow]) -> String {
    let mut items = String::new();
    for r in rows {
        let _ = writeln!(items, "          <ZmZeile><UStIdNr>{}</UStIdNr><Betrag>{}</Betrag><Art>{}</Art></ZmZeile>", xml_escape(&r.buyer_vat_id), r.amount_eur, xml_escape(&r.kind_code));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- Statera internal ZM preview summary; map via ERiC/Steuerberater before live ElsterAnmeldung transmission -->\n<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n  <TransferHeader version=\"11\"><Verfahren>ElsterAnmeldung</Verfahren><DatenArt>ZMDO</DatenArt><Vorgang>send-Auth</Vorgang><Testmerker>700000004</Testmerker></TransferHeader>\n  <DatenTeil><Nutzdatenblock><NutzdatenHeader version=\"11\"><NutzdatenTicket>ZM-{year}{month:02}</NutzdatenTicket><Empfaenger id=\"L\">BZSt</Empfaenger></NutzdatenHeader><Nutzdaten><ZusammenfassendeMeldung><MelderUStIdNr>{}</MelderUStIdNr><Jahr>{year}</Jahr><Zeitraum>{month:02}</Zeitraum>\n{items}        </ZusammenfassendeMeldung></Nutzdaten></Nutzdatenblock></DatenTeil>\n</Elster>\n",
        xml_escape(sender_vat_id)
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElsterOssRow { pub country_code: String, pub vat_rate_bps: u64, pub taxable_minor: MinorUnits, pub vat_minor: MinorUnits }

/// Render EU `OSS` (`One-Stop-Shop` § 18j `UStG`) quarterly XML summary.
pub fn render_elster_oss_xml(vat_id: &str, year: u32, quarter: u32, rows: &[ElsterOssRow]) -> String {
    let mut items = String::new();
    for r in rows {
        let _ = writeln!(items, "      <OssPosition><Country>{}</Country><RatePct>{}.{:02}</RatePct><TaxableEUR>{}.{:02}</TaxableEUR><VatEUR>{}.{:02}</VatEUR></OssPosition>",
            xml_escape(&r.country_code), r.vat_rate_bps / 100, r.vat_rate_bps % 100, r.taxable_minor / 100, r.taxable_minor % 100, r.vat_minor / 100, r.vat_minor % 100);
    }
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ElsterOssReturn vatId=\"{}\" year=\"{year}\" quarter=\"Q{quarter}\">\n{items}</ElsterOssReturn>\n", xml_escape(vat_id))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElsterKasseSpec { pub steuernummer: String, pub company_name: String, pub betriebsstaette: String, pub kasse_serial: String, pub tse_serial: String, pub tse_cert_id: String, pub acquired_date: String }

/// Render German `§ 146a Abs. 4 AO` (`Kassenmeldung`) preview XML with strict `de_prod` checks.
pub fn render_elster_kasse_146a_xml_checked(spec: &ElsterKasseSpec, test_mode: bool, hersteller_override: Option<&str>) -> Result<String, StoreError> {
    let hersteller = crate::german::tax_exports::resolve_elster_hersteller_id_opt(hersteller_override, test_mode)?;
    let clean_stnr = validate_elster_steuernummer(&spec.steuernummer, test_mode)?;
    let bad_cert = spec.tse_cert_id.trim().is_empty() || spec.tse_cert_id.to_ascii_uppercase().contains("SANDBOX") || crate::vault_pq::is_redacted_sentinel(&spec.tse_cert_id);
    let bad_serial = spec.tse_serial.trim().is_empty() || spec.tse_serial.to_ascii_uppercase().contains("SANDBOX") || crate::vault_pq::is_redacted_sentinel(&spec.tse_serial);
    if !test_mode && (bad_cert || bad_serial) { return Err(StoreError::Conflict("Production Kassenmeldung requires verified BSI tse_cert_id and tse_serial".to_owned())); }
    let mut clean_spec = spec.clone(); clean_spec.steuernummer = clean_stnr;
    Ok(render_elster_kasse_146a_xml_with_id(&clean_spec, &hersteller, test_mode))
}

/// Render German `§ 146a Abs. 4 AO` (`Kassenmeldung`) preview XML (test-mode helper).
pub fn render_elster_kasse_146a_xml(spec: &ElsterKasseSpec) -> String {
    let hersteller = crate::german::tax_exports::resolve_elster_hersteller_id(true).unwrap_or_else(|_| "74931".to_owned());
    render_elster_kasse_146a_xml_with_id(spec, &hersteller, true)
}

fn render_elster_kasse_146a_xml_with_id(spec: &ElsterKasseSpec, hersteller: &str, test_mode: bool) -> String {
    let tm = if test_mode { "<Testmerker>700000004</Testmerker>" } else { "" };
    let bufa: String = spec.steuernummer.chars().filter(char::is_ascii_digit).take(4).collect();
    let empfaenger = if test_mode { "9198" } else if bufa.len() == 4 { bufa.as_str() } else { "9198" };
    let (ts, tc) = (if crate::vault_pq::is_redacted_sentinel(&spec.tse_serial) { "" } else { spec.tse_serial.as_str() }, if crate::vault_pq::is_redacted_sentinel(&spec.tse_cert_id) { "" } else { spec.tse_cert_id.as_str() });
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- Statera § 146a Abs. 4 AO preview summary; map via Mein ELSTER / ERiC ElsterMitteilung before transmission -->\n<Elster xmlns=\"http://www.elster.de/elsterxml/schema/v11\">\n  <TransferHeader version=\"11\"><Verfahren>ElsterMitteilung</Verfahren><DatenArt>Kassenmeldung</DatenArt><Vorgang>send-Auth</Vorgang>{tm}<HerstellerID>{hersteller}</HerstellerID></TransferHeader>\n  <DatenTeil><Nutzdatenblock><NutzdatenHeader version=\"11\"><NutzdatenTicket>KASSE-{}</NutzdatenTicket><Empfaenger id=\"F\">{empfaenger}</Empfaenger></NutzdatenHeader><Nutzdaten>\n    <Kassenmeldung146a><Steuernummer>{}</Steuernummer><Steuerpflichtiger>{}</Steuerpflichtiger><Betriebsstaette>{}</Betriebsstaette><ElektronischesAufzeichnungssystem><Seriennummer>{}</Seriennummer><TseSeriennummer>{}</TseSeriennummer><TseZertifizierungsId>{}</TseZertifizierungsId><Anschaffungsdatum>{}</Anschaffungsdatum></ElektronischesAufzeichnungssystem></Kassenmeldung146a>\n  </Nutzdaten></Nutzdatenblock></DatenTeil>\n</Elster>\n",
        xml_escape(&spec.kasse_serial), xml_escape(&spec.steuernummer), xml_escape(&spec.company_name), xml_escape(&spec.betriebsstaette),
        xml_escape(&spec.kasse_serial), xml_escape(ts), xml_escape(tc), xml_escape(&spec.acquired_date),
    )
}

//! Lean-4-mirrored Auto-Sorting & Auto-Renaming `GoBD` Document Vault kernel.
//!
//! Runs 100% standalone on any CPU-only server (zero GPU required), automatically
//! inspecting document content (invoices, `XRechnung` XML, `camt.053` bank statements,
//! Finanzamt/DATEV notices, leases/contracts, HR payroll, banquet/event sheets, POS
//! Z-Bons / TSE exports), extracting metadata (category, venue, counterparty, date,
//! reference number, gross EUR amount), and planning a strictly path-traversal-safe,
//! canonical `GoBD` folder & filename:
//!
//! `{YYYY}/{category_folder}/{YYYY-MM-DD}_{venue}_{counterparty}_{doc_type}_{eur}_{short_sha3}.{ext}`
//!
//! Optional local GPU/Ollama LLM hints can override category/counterparty/date/summary
//! while still passing through the exact Lean-proved `doc_path_safe` and `evaluate_doc_ingest`
//! invariants (`proof/HospitalityAndDocs.lean`). `#![forbid(unsafe_code)]`.

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocCategory {
    IncomingInvoice,
    OutgoingInvoice,
    BankStatement,
    TaxNotice,
    ContractLease,
    PayrollHr,
    EventBanquet,
    PosZReport,
    General,
}

impl DocCategory {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "incoming_invoice" | "eingangsrechnung" | "01_eingangsrechnungen" | "supplier_invoice" => {
                Self::IncomingInvoice
            }
            "outgoing_invoice" | "ausgangsrechnung" | "02_ausgangsrechnungen" | "customer_invoice" => {
                Self::OutgoingInvoice
            }
            "bank_statement" | "kontoauszug" | "camt053" | "03_kontoauszuege" => Self::BankStatement,
            "tax_notice" | "steuer" | "finanzamt" | "datev" | "04_steuer_finanzamt_datev" => {
                Self::TaxNotice
            }
            "contract_lease" | "vertrag" | "miete" | "lease" | "05_vertraege_miete" => {
                Self::ContractLease
            }
            "payroll_hr" | "personal" | "lohn" | "gehalt" | "06_personal_lohn" => Self::PayrollHr,
            "event_banquet" | "event" | "bankett" | "hochzeit" | "catering" | "07_events_bankett" => {
                Self::EventBanquet
            }
            "pos_z_report" | "kasse" | "zbon" | "tse" | "08_kasse_pos_tse" => Self::PosZReport,
            _ => Self::General,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IncomingInvoice => "incoming_invoice",
            Self::OutgoingInvoice => "outgoing_invoice",
            Self::BankStatement => "bank_statement",
            Self::TaxNotice => "tax_notice",
            Self::ContractLease => "contract_lease",
            Self::PayrollHr => "payroll_hr",
            Self::EventBanquet => "event_banquet",
            Self::PosZReport => "pos_z_report",
            Self::General => "general",
        }
    }

    pub const fn folder_name(self) -> &'static str {
        match self {
            Self::IncomingInvoice => "01_Eingangsrechnungen",
            Self::OutgoingInvoice => "02_Ausgangsrechnungen",
            Self::BankStatement => "03_Kontoauszuege",
            Self::TaxNotice => "04_Steuer_Finanzamt_DATEV",
            Self::ContractLease => "05_Vertraege_Miete",
            Self::PayrollHr => "06_Personal_Lohn",
            Self::EventBanquet => "07_Events_Bankett",
            Self::PosZReport => "08_Kasse_POS_TSE",
            Self::General => "09_Sonstiges",
        }
    }

    pub const fn short_type_tag(self) -> &'static str {
        match self {
            Self::IncomingInvoice => "Eingangsrechnung",
            Self::OutgoingInvoice => "Ausgangsrechnung",
            Self::BankStatement => "Kontoauszug",
            Self::TaxNotice => "Steuer-Finanzamt",
            Self::ContractLease => "Vertrag",
            Self::PayrollHr => "Lohn-Personal",
            Self::EventBanquet => "Bankett-Event",
            Self::PosZReport => "Kasse-TSE",
            Self::General => "Dokument",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocIngestOutcome {
    Stored,
    DuplicateExisting,
    RejectedUnsafePath,
    RejectedUnsignedPqc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocMutation {
    Delete,
    Overwrite,
    Supersede,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocMutationOutcome {
    Allowed,
    DenyGobdImmutable,
    DenyUnsignedPqc,
}

/// Mirrors `Statera.HospitalityAndDocs.gobdRetentionYears`.
pub const fn gobd_retention_years(cat: DocCategory) -> u32 {
    match cat {
        DocCategory::IncomingInvoice
        | DocCategory::OutgoingInvoice
        | DocCategory::BankStatement
        | DocCategory::TaxNotice
        | DocCategory::PosZReport => 10,
        DocCategory::ContractLease | DocCategory::PayrollHr | DocCategory::EventBanquet => 6,
        DocCategory::General => 2,
    }
}

/// Mirrors `Statera.HospitalityAndDocs.docPathSafe`.
#[expect(clippy::fn_params_excessive_bools, reason = "1-to-1 mirror of Lean 4 predicate docPathSafe")]
pub const fn doc_path_safe(
    has_dot_dot: bool,
    starts_with_slash: bool,
    has_null_byte: bool,
    slug_empty: bool,
) -> bool {
    !has_dot_dot && !starts_with_slash && !has_null_byte && !slug_empty
}

/// Evaluate `doc_path_safe` on a concrete candidate relative path string.
pub fn is_canonical_rel_path_safe(rel_path: &str) -> bool {
    let trimmed = rel_path.trim();
    let has_dot_dot = trimmed.contains("..") || trimmed.contains('\\');
    let starts_with_slash = trimmed.starts_with('/') || trimmed.starts_with('\\');
    let has_null_byte = trimmed.bytes().any(|b| b == 0);
    let slug_empty = trimmed.is_empty();
    doc_path_safe(has_dot_dot, starts_with_slash, has_null_byte, slug_empty)
}

/// Mirrors `Statera.HospitalityAndDocs.evaluateDocIngest`.
pub const fn evaluate_doc_ingest(
    sha3_seen: bool,
    path_safe: bool,
    pqc_signed: bool,
) -> DocIngestOutcome {
    if !path_safe {
        DocIngestOutcome::RejectedUnsafePath
    } else if sha3_seen {
        DocIngestOutcome::DuplicateExisting
    } else if !pqc_signed {
        DocIngestOutcome::RejectedUnsignedPqc
    } else {
        DocIngestOutcome::Stored
    }
}

/// Mirrors `Statera.HospitalityAndDocs.evaluateDocMutation`.
pub const fn evaluate_doc_mutation(
    gobd_locked: bool,
    pqc_signed: bool,
    op: DocMutation,
) -> DocMutationOutcome {
    match op {
        DocMutation::Delete | DocMutation::Overwrite => {
            if gobd_locked {
                DocMutationOutcome::DenyGobdImmutable
            } else {
                DocMutationOutcome::Allowed
            }
        }
        DocMutation::Supersede => {
            if pqc_signed {
                DocMutationOutcome::Allowed
            } else {
                DocMutationOutcome::DenyUnsignedPqc
            }
        }
    }
}

/// Optional structured hints from a local GPU/Ollama model (or user override) that
/// refine the pure-Rust classifier before Lean-proved path sanitization.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClassifierHint {
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub venue: Option<String>,
    #[serde(default)]
    pub counterparty: Option<String>,
    #[serde(default)]
    pub doc_date: Option<String>,
    #[serde(default)]
    pub doc_ref: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
}

/// Planned auto-classification, auto-rename, and canonical `GoBD` vault path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentSortPlan {
    pub category: DocCategory,
    pub folder: String,
    pub venue_slug: String,
    pub counterparty_slug: String,
    pub doc_date: String,
    pub doc_ref: String,
    pub amount_minor: MinorUnits,
    pub retention_years: u32,
    pub canonical_filename: String,
    pub canonical_rel_path: String,
    pub path_safe: bool,
    pub summary: String,
}

/// Sanitize arbitrary text into a strict ASCII-only filename slug (German umlauts normalized).
pub fn sanitize_slug(raw: &str, max_len: usize) -> String {
    let folded = raw
        .replace('ä', "ae")
        .replace('ö', "oe")
        .replace('ü', "ue")
        .replace('Ä', "Ae")
        .replace('Ö', "Oe")
        .replace('Ü', "Ue")
        .replace('ß', "ss");
    let mut out = String::with_capacity(folded.len().min(max_len));
    let mut prev_dash = true;
    for ch in folded.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= max_len {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn sanitize_extension(original_filename: &str) -> String {
    let ext = original_filename
        .rsplit_once('.')
        .map_or("txt", |(_, e)| e)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    if ext.is_empty() {
        "txt".to_owned()
    } else {
        ext
    }
}

fn valid_ymd(y: u32, m: u32, d: u32) -> bool {
    (2000..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
}

/// Extract the first plausible document date in `YYYY-MM-DD` (handles ISO `YYYY-MM-DD`
/// and German `DD.MM.YYYY`).
pub fn extract_document_date(text: &str, fallback_date: &str) -> String {
    let bytes = text.as_bytes();
    // 1. ISO YYYY-MM-DD
    if bytes.len() >= 10 {
        for i in 0..=bytes.len() - 10 {
            let s = &bytes[i..i + 10];
            if s[4] == b'-'
                && s[7] == b'-'
                && s[0..4].iter().all(u8::is_ascii_digit)
                && s[5..7].iter().all(u8::is_ascii_digit)
                && s[8..10].iter().all(u8::is_ascii_digit)
                && let Ok(seg) = std::str::from_utf8(s)
            {
                let y: u32 = seg[0..4].parse().unwrap_or(0);
                let m: u32 = seg[5..7].parse().unwrap_or(0);
                let d: u32 = seg[8..10].parse().unwrap_or(0);
                if valid_ymd(y, m, d) {
                    return seg.to_owned();
                }
            }
        }
        // 2. German DD.MM.YYYY
        for i in 0..=bytes.len() - 10 {
            let s = &bytes[i..i + 10];
            if s[2] == b'.'
                && s[5] == b'.'
                && s[0..2].iter().all(u8::is_ascii_digit)
                && s[3..5].iter().all(u8::is_ascii_digit)
                && s[6..10].iter().all(u8::is_ascii_digit)
                && let Ok(seg) = std::str::from_utf8(s)
            {
                let d: u32 = seg[0..2].parse().unwrap_or(0);
                let m: u32 = seg[3..5].parse().unwrap_or(0);
                let y: u32 = seg[6..10].parse().unwrap_or(0);
                if valid_ymd(y, m, d) {
                    return format!("{y:04}-{m:02}-{d:02}");
                }
            }
        }
    }
    fallback_date.to_owned()
}

fn parse_amount_token(token: &str) -> Option<MinorUnits> {
    let cleaned = token
        .trim()
        .trim_matches(|c: char| !c.is_ascii_digit() && c != ',' && c != '.');
    if cleaned.len() < 4 {
        return None;
    }
    // German format 1.234,56 or 123,45
    if let Some((whole_part, frac_part)) = cleaned.rsplit_once(',')
        && frac_part.len() == 2
        && frac_part.chars().all(|c| c.is_ascii_digit())
    {
        let digits: String = whole_part
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() && whole_part.chars().all(|c| c.is_ascii_digit() || c == '.') {
            let w: u64 = digits.parse().ok()?;
            let f: u64 = frac_part.parse().ok()?;
            return w.checked_mul(100)?.checked_add(f);
        }
    }
    // ISO / XML decimal 1234.56
    if let Some((whole_part, frac_part)) = cleaned.rsplit_once('.')
        && frac_part.len() == 2
        && frac_part.chars().all(|c| c.is_ascii_digit())
        && !whole_part.is_empty()
        && whole_part.chars().all(|c| c.is_ascii_digit() || c == ',')
    {
        let digits: String = whole_part
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        let w: u64 = digits.parse().ok()?;
        let f: u64 = frac_part.parse().ok()?;
        return w.checked_mul(100)?.checked_add(f);
    }
    None
}

/// Extract the primary/gross EUR amount in minor units from document text or XML tags.
pub fn extract_gross_amount_minor(text: &str) -> MinorUnits {
    // 1. Structured XML amount tags first (XRechnung / CAMT.053)
    for tag in ["PayableAmount", "TaxInclusiveAmount", "Amt"] {
        let open = format!("<{tag}");
        let open_cbc = format!("<cbc:{tag}");
        for marker in [open.as_str(), open_cbc.as_str()] {
            if let Some(pos) = text.find(marker) {
                let tail = &text[pos..];
                if let Some(gt) = tail.find('>') {
                    let after = &tail[gt + 1..];
                    if let Some(lt) = after.find('<')
                        && let Some(minor) = parse_amount_token(&after[..lt])
                    {
                        return minor;
                    }
                }
            }
        }
    }

    // 2. Lines mentioning total/gross/Brutto/Gesamtbetrag/Endbetrag/Summe/Miete/Netto
    let mut preferred: Vec<MinorUnits> = Vec::new();
    let mut fallback_max: MinorUnits = 0;
    for line in text.lines() {
        let low = line.to_ascii_lowercase();
        let is_total_line = low.contains("gesamt")
            || low.contains("brutto")
            || low.contains("endbetrag")
            || low.contains("zahlbetrag")
            || low.contains("summe")
            || low.contains("total")
            || low.contains("miete")
            || low.contains("betrag")
            || low.contains("auszahlung")
            || low.contains("zahllast");
        for tok in line.split(|c: char| c.is_whitespace() || matches!(c, '€' | ';' | ':' | '(' | ')'))
        {
            if let Some(minor) = parse_amount_token(tok)
                && minor > 0
                && minor < 10_000_000_000
            {
                if is_total_line {
                    preferred.push(minor);
                }
                if minor > fallback_max {
                    fallback_max = minor;
                }
            }
        }
    }
    preferred.into_iter().max().unwrap_or(fallback_max)
}

/// Extract an invoice/document reference code (e.g. `RE-2026-0042`, `INV-2026-101`, `Z-BON-0412`).
pub fn extract_doc_ref(text: &str) -> String {
    // XML <cbc:ID> or <AcctSvcrRef>
    for tag in ["cbc:ID", "AcctSvcrRef", "EndToEndId", "MsgId"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if let Some(s) = text.find(&open) {
            let after = &text[s + open.len()..];
            if let Some(e) = after.find(&close) {
                let candidate = sanitize_slug(&after[..e], 24);
                if candidate.len() >= 3 {
                    return candidate;
                }
            }
        }
    }
    let prefixes = [
        "RE-", "RG-", "INV-", "SO-", "EV-", "Z-", "TSE-", "BELEG-", "UST-", "MV-", "LOHN-",
    ];
    for tok in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '(' | ')' | '"')) {
        let up = tok.to_ascii_uppercase();
        if prefixes.iter().any(|p| up.starts_with(p)) && tok.len() >= 5 {
            return sanitize_slug(tok, 24);
        }
    }
    String::new()
}

fn extract_xml_tag_in_block(text: &str, block_tag: &str, inner_tag: &str) -> Option<String> {
    let open_b = format!("<{block_tag}>");
    let close_b = format!("</{block_tag}>");
    let bs = text.find(&open_b)?;
    let rest = &text[bs + open_b.len()..];
    let be = rest.find(&close_b)?;
    let blk = &rest[..be];
    let open_i = format!("<{inner_tag}>");
    let close_i = format!("</{inner_tag}>");
    let is = blk.find(&open_i)?;
    let irest = &blk[is + open_i.len()..];
    let ie = irest.find(&close_i)?;
    Some(irest[..ie].trim().to_owned())
}

fn extract_counterparty(text: &str, category: DocCategory, venue_hint: &str) -> String {
    // 1. Structured XRechnung UBL XML: outgoing -> customer party; incoming -> supplier party
    if category == DocCategory::OutgoingInvoice
        && let Some(cust) = extract_xml_tag_in_block(text, "cac:AccountingCustomerParty", "cbc:RegistrationName")
    {
        let slug = sanitize_slug(&cust, 28);
        if !slug.is_empty() {
            return slug;
        }
    }
    if let Some(sup) = extract_xml_tag_in_block(text, "cac:AccountingSupplierParty", "cbc:RegistrationName") {
        let slug = sanitize_slug(&sup, 28);
        if !slug.is_empty() && !slug.eq_ignore_ascii_case(venue_hint) {
            return slug;
        }
    }
    for tag in ["cbc:RegistrationName", "Nm"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if let Some(s) = text.find(&open) {
            let after = &text[s + open.len()..];
            if let Some(e) = after.find(&close) {
                let slug = sanitize_slug(&after[..e], 28);
                if !slug.is_empty() && slug != venue_hint {
                    return slug;
                }
            }
        }
    }

    // 2. Explicit labeled headers (Lieferant:, Absender:, Vermieter:, Kunde:, Bank:, Behoerde:, Mitarbeiter:)
    let labels = [
        "lieferant:",
        "absender:",
        "vermieter:",
        "aussteller:",
        "kunde:",
        "auftraggeber:",
        "bank:",
        "institut:",
        "finanzamt",
        "mitarbeiter:",
        "brautpaar:",
        "veranstalter:",
    ];
    for line in text.lines().take(30) {
        let trimmed = line.trim();
        let low = trimmed.to_ascii_lowercase();
        for lbl in labels {
            if low.starts_with(lbl) {
                let rest = if lbl.ends_with(':') {
                    trimmed[lbl.len()..].trim()
                } else {
                    trimmed
                };
                let slug = sanitize_slug(rest, 28);
                if !slug.is_empty() {
                    return slug;
                }
            }
        }
    }

    // 3. Company legal suffix line (GmbH, AG, KG, OHG, e.K., Sparkasse, Metro, Brauerei)
    for line in text.lines().take(20) {
        let trimmed = line.trim();
        let low = trimmed.to_ascii_lowercase();
        let has_org = low.contains("gmbh")
            || low.contains(" ag")
            || low.contains(" kg")
            || low.contains("sparkasse")
            || low.contains("finanzamt")
            || low.contains("metro")
            || low.contains("brauerei")
            || low.contains("getraenke")
            || low.contains("getränke")
            || low.contains("steuerberatung");
        if has_org && trimmed.len() <= 80 {
            let slug = sanitize_slug(trimmed, 28);
            if !slug.is_empty() && !slug.eq_ignore_ascii_case(venue_hint) {
                return slug;
            }
        }
    }

    match category {
        DocCategory::BankStatement => "Bank".to_owned(),
        DocCategory::TaxNotice => "Finanzamt".to_owned(),
        DocCategory::PosZReport => "Kasse-TSE".to_owned(),
        DocCategory::PayrollHr => "Personal".to_owned(),
        _ => "Unbekannt".to_owned(),
    }
}

fn detect_category(original_filename: &str, text: &str, default_venue: &str) -> DocCategory {
    let combined = format!("{original_filename}\n{text}");
    let low = combined.to_ascii_lowercase();

    // Structural XML first (100% deterministic)
    if low.contains("<bktocstmrstmt") || low.contains("camt.053") || low.contains("kontoauszug") || low.contains("kontostand") {
        return DocCategory::BankStatement;
    }
    if low.contains("z-bon")
        || low.contains("z-bericht")
        || low.contains("kassenbericht")
        || low.contains("tagesabschluss")
        || low.contains("dsfinv-k")
        || low.contains("bsi-tse")
        || (low.contains("tse") && low.contains("kasse"))
    {
        return DocCategory::PosZReport;
    }
    if low.contains("finanzamt")
        || low.contains("ustva")
        || low.contains("umsatzsteuer-voranmeldung")
        || low.contains("steuerbescheid")
        || low.contains("datev")
        || low.contains("elster")
    {
        return DocCategory::TaxNotice;
    }
    if low.contains("lohnabrechnung")
        || low.contains("gehaltsabrechnung")
        || low.contains("entgeltabrechnung")
        || low.contains("sozialversicherung")
        || low.contains("minijob")
        || low.contains("personalbogen")
    {
        return DocCategory::PayrollHr;
    }
    if low.contains("mietvertrag")
        || low.contains("pachtvertrag")
        || low.contains("arbeitsvertrag")
        || low.contains("rahmenvertrag")
        || low.contains("vertragslaufzeit")
        || low.contains("kuendigungsfrist")
        || low.contains("kündigungsfrist")
    {
        return DocCategory::ContractLease;
    }
    if low.contains("bankett")
        || low.contains("hochzeit")
        || low.contains("menuevorschlag")
        || low.contains("menüvorschlag")
        || low.contains("veranstaltungsplan")
        || low.contains("buffet")
        || low.contains("catering-angebot")
        || low.contains("tischplan")
    {
        return DocCategory::EventBanquet;
    }
    // Distinguish outgoing vs incoming invoices
    let is_invoice = low.contains("<invoice")
        || low.contains("xrechnung")
        || low.contains("rechnung")
        || low.contains("invoice")
        || low.contains("quittung")
        || low.contains("beleg");
    if is_invoice {
        if let Some(sup) =
            extract_xml_tag_in_block(text, "cac:AccountingSupplierParty", "cbc:RegistrationName")
            && !default_venue.trim().is_empty()
            && sup
                .to_ascii_lowercase()
                .contains(&default_venue.trim().to_ascii_lowercase())
        {
            return DocCategory::OutgoingInvoice;
        }
        if low.contains("ausgangsrechnung")
            || low.contains("rechnungsausgang")
            || low.contains("wir berechnen ihnen")
            || low.contains("vielen dank fuer ihren besuch")
            || low.contains("vielen dank für ihren besuch")
            || low.contains("bitte ueberweisen sie auf unser konto")
            || low.contains("bitte überweisen sie auf unser konto")
        {
            return DocCategory::OutgoingInvoice;
        }
        return DocCategory::IncomingInvoice;
    }
    DocCategory::General
}

fn detect_venue(text: &str, known_venues: &[String], default_venue: &str) -> String {
    let low = text.to_ascii_lowercase();
    for v in known_venues {
        let needle = v.trim().to_ascii_lowercase();
        if needle.len() >= 4 && low.contains(&needle) {
            let slug = sanitize_slug(v, 24);
            if !slug.is_empty() {
                return slug;
            }
        }
        // Also match primary distinctive token (e.g. "Seeterrassen", "Neumanns", "Neffes")
        for part in needle.split(|c: char| !c.is_ascii_alphanumeric()) {
            if part.len() >= 6
                && !matches!(part, "restaurant" | "gastro" | "berlin" | "holding" | "kitchen")
                && low.contains(part)
            {
                let slug = sanitize_slug(v, 24);
                if !slug.is_empty() {
                    return slug;
                }
            }
        }
    }
    let def = sanitize_slug(default_venue, 24);
    if def.is_empty() {
        "Statera".to_owned()
    } else {
        def
    }
}

/// Pure-Rust server-native document intelligence engine:
/// classifies content, extracts entities, plans an auto-renamed canonical `GoBD` path,
/// and validates it against the Lean-4-proved `doc_path_safe` invariant.
pub fn classify_and_plan_document(
    original_filename: &str,
    extracted_text: &str,
    sha3_hex: &str,
    known_venues: &[String],
    default_venue: &str,
    fallback_date: &str,
    hint: Option<&ClassifierHint>,
) -> DocumentSortPlan {
    let mut category = detect_category(original_filename, extracted_text, default_venue);
    if let Some(h) = hint
        && let Some(cat_str) = &h.category
    {
        let parsed = DocCategory::parse(cat_str);
        if parsed != DocCategory::General || category == DocCategory::General {
            category = parsed;
        }
    }

    let venue_slug = hint
        .and_then(|h| h.venue.as_deref())
        .map(|s| sanitize_slug(s, 24))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| detect_venue(extracted_text, known_venues, default_venue));

    let doc_date = hint
        .and_then(|h| h.doc_date.as_deref())
        .filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-')
        .map_or_else(
            || extract_document_date(extracted_text, fallback_date),
            ToOwned::to_owned,
        );

    let counterparty_slug = hint
        .and_then(|h| h.counterparty.as_deref())
        .map(|s| sanitize_slug(s, 28))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extract_counterparty(extracted_text, category, &venue_slug));

    let doc_ref = hint
        .and_then(|h| h.doc_ref.as_deref())
        .map(|s| sanitize_slug(s, 24))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extract_doc_ref(extracted_text));

    let amount_minor = extract_gross_amount_minor(extracted_text);
    let retention_years = gobd_retention_years(category);
    let folder = category.folder_name().to_owned();
    let year = doc_date.get(..4).unwrap_or("2026");
    let ext = sanitize_extension(original_filename);
    let short_hash = sha3_hex.get(..8).unwrap_or("00000000");

    let amount_part = if amount_minor > 0 {
        format!("_{}-{:02}EUR", amount_minor / 100, amount_minor % 100)
    } else {
        String::new()
    };
    let ref_part = if doc_ref.is_empty() {
        String::new()
    } else {
        format!("_{doc_ref}")
    };

    let canonical_filename = format!(
        "{doc_date}_{venue_slug}_{counterparty_slug}_{}{ref_part}{amount_part}_{short_hash}.{ext}",
        category.short_type_tag()
    );
    let canonical_rel_path = format!("{year}/{folder}/{canonical_filename}");
    let path_safe = is_canonical_rel_path_safe(&canonical_rel_path);

    let summary = hint
        .and_then(|h| h.summary.as_deref())
        .filter(|s| !s.trim().is_empty())
        .map_or_else(
            || {
                let amt_str = if amount_minor > 0 {
                    format!(" | EUR {}.{:02}", amount_minor / 100, amount_minor % 100)
                } else {
                    String::new()
                };
                format!(
                    "{} ({}) — {} [{doc_date}{amt_str}]",
                    category.short_type_tag(),
                    venue_slug,
                    counterparty_slug
                )
            },
            |s| s.trim().chars().take(180).collect(),
        );

    DocumentSortPlan {
        category,
        folder,
        venue_slug,
        counterparty_slug,
        doc_date,
        doc_ref,
        amount_minor,
        retention_years,
        canonical_filename,
        canonical_rel_path,
        path_safe,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_classifies_and_renames_messy_hospitality_docs() {
        let venues = vec![
            "Seeblick Pavillon".to_owned(),
            "Kaminhaus Bistro".to_owned(),
            "Ecklokal Nord".to_owned(),
        ];

        let plan_inv = classify_and_plan_document(
            "IMG_4921.txt",
            "Metro Cash & Carry GmbH\nRechnung RE-2026-8812\nDatum: 14.11.2026\nLieferung an Seeblick Pavillon\nGesamtbetrag Brutto: 1.482,50 EUR",
            "abcdef1234567890",
            &venues,
            "Alpine Gastro Group",
            "2026-12-08",
            None,
        );
        assert_eq!(plan_inv.category, DocCategory::IncomingInvoice);
        assert_eq!(plan_inv.venue_slug, "Seeblick-Pavillon");
        assert_eq!(plan_inv.doc_date, "2026-11-14");
        assert_eq!(plan_inv.amount_minor, 148_250);
        assert_eq!(plan_inv.retention_years, 10);
        assert!(plan_inv.path_safe);
        assert!(plan_inv.canonical_rel_path.starts_with("2026/01_Eingangsrechnungen/2026-11-14_Seeblick-Pavillon_"));

        let plan_event = classify_and_plan_document(
            "scan009.txt",
            "Hochzeit & Bankett Menuevorschlag\nVeranstalter: Familie Becker\nOrt: Kaminhaus Bistro\nDatum: 2026-09-19\nPauschale Gesamt: 6.400,00 EUR",
            "1122334455667788",
            &venues,
            "Alpine Gastro Group",
            "2026-12-08",
            None,
        );
        assert_eq!(plan_event.category, DocCategory::EventBanquet);
        assert_eq!(plan_event.venue_slug, "Kaminhaus-Bistro");
        assert_eq!(plan_event.retention_years, 6);
        assert!(plan_event.canonical_rel_path.starts_with("2026/07_Events_Bankett/"));

        assert!(!is_canonical_rel_path_safe("../etc/passwd"));
        assert!(!is_canonical_rel_path_safe("/etc/passwd"));
        assert_eq!(
            evaluate_doc_mutation(true, true, DocMutation::Delete),
            DocMutationOutcome::DenyGobdImmutable
        );
    }
}

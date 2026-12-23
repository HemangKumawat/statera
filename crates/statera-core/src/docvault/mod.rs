//! Lean-4-mirrored Auto-Sorting & Auto-Renaming `GoBD` Document Vault kernel.
//!
//! Mirrors `proof/HospitalityAndDocs.lean`. `#![forbid(unsafe_code)]`.

mod classifier;
mod extract;

pub use classifier::classify_and_plan_document;
pub use extract::{extract_doc_ref, extract_document_date, extract_gross_amount_minor};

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
}

/// Categories excluded from external fiscal (`Betriebspruefer` / `TaxAdvisor`), `AiAgent`, and `GoBD` Z3 fiscal-only scopes.
pub fn is_non_fiscal_restricted_doc_category(category: &str) -> bool {
    matches!(category.trim(), "payroll_hr" | "contract_lease" | "event_banquet" | "general")
}

impl DocCategory {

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

/// Mirrors `Statera.HospitalityAndDocs.gobdRetentionYears` (`BEG IV` § 147 Abs. 3 AO).
pub const fn gobd_retention_years(cat: DocCategory) -> u32 {
    match cat {
        DocCategory::TaxNotice => 10,
        DocCategory::IncomingInvoice
        | DocCategory::OutgoingInvoice
        | DocCategory::BankStatement
        | DocCategory::PosZReport => 8,
        DocCategory::ContractLease | DocCategory::PayrollHr | DocCategory::EventBanquet => 6,
        DocCategory::General => 2,
    }
}

/// Mirrors `Statera.HospitalityAndDocs.docPathSafe`.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "1-to-1 mirror of Lean 4 predicate docPathSafe"
)]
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

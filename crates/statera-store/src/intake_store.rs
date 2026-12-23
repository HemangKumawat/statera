//! Universal Raw-Data Intake Staging, Confidence Review & Atomic Domain Commit (`Phase 21`).
//!
//! Enables any LLM or onboarding script to ingest raw business files, emails, invoices, menus,
//! contracts, leases, contacts, deals, and bookings into a deduplicated staging queue
//! (`UNIQUE(company_id, source_sha3_256, target_domain)`), letting owners approve or reassign
//! uncertain items in one click before filing into canonical Statera tables.

use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use statera_core::CompanyId;
use statera_core::attribution::SixChannel;
use statera_core::docvault::ClassifierHint;
use statera_core::hospitality::DiningMode;
use statera_pqc::sha3_256_hex;

use crate::compliance::{NewContractEntry, NewPropertyLease};
use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice6::NewOpportunity;
use crate::slice8::{DocIngestRequest, NewMenuItem};
use crate::slice9::NewBanquetBooking;
use crate::slice10::NewVendorBill;

pub const ALLOWED_INTAKE_DOMAINS: &[&str] = &[
    "document", "vendor_bill", "email", "contact", "opportunity",
    "banquet_booking", "menu_item", "property_lease", "contract",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntakeItemRow {
    pub id: u64, pub company_id: CompanyId, pub batch_key: String, pub source_kind: String, pub source_path: String,
    pub source_sha3_256: String, pub target_domain: String, pub title: String, pub summary: String, pub confidence_bps: u32,
    pub reasoning: String, pub proposed_payload_json: String, pub raw_excerpt: String, pub status: String,
    pub committed_entity_type: String, pub committed_entity_id: Option<u64>, pub created_by: String,
    pub reviewed_by: String, pub created_at: String, pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntakeSummary {
    pub staged: u64, pub high_confidence: u64, pub needs_review: u64, pub committed: u64, pub rejected: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StageIntakeInput {
    #[serde(default)] pub batch_key: String,
    #[serde(default = "def_source_kind")] pub source_kind: String,
    #[serde(default)] pub source_path: String,
    #[serde(default)] pub source_sha3_256: String,
    pub target_domain: String,
    pub title: String,
    #[serde(default)] pub summary: String,
    #[serde(default = "def_conf")] pub confidence_bps: u32,
    #[serde(default)] pub reasoning: String,
    #[serde(default = "def_obj")] pub proposed_payload: Value,
    #[serde(default)] pub raw_excerpt: String,
}

fn def_source_kind() -> String { "file".to_owned() }
const fn def_conf() -> u32 { 8500 }
fn def_obj() -> Value { serde_json::json!({}) }

#[derive(Debug, Clone, Serialize)]
pub struct StageIntakeResult {
    pub created: bool,
    pub item: IntakeItemRow,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommitIntakeResult {
    pub item: IntakeItemRow,
    pub entity_type: String,
    pub entity_id: u64,
}

fn map_intake_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<IntakeItemRow> {
    let ent_id: Option<i64> = r.get(15)?;
    Ok(IntakeItemRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
        batch_key: r.get(2)?,
        source_kind: r.get(3)?,
        source_path: r.get(4)?,
        source_sha3_256: r.get(5)?,
        target_domain: r.get(6)?,
        title: r.get(7)?,
        summary: r.get(8)?,
        confidence_bps: u32::try_from(r.get::<_, i64>(9)?.clamp(0, 10_000)).unwrap_or(8000),
        reasoning: r.get(10)?,
        proposed_payload_json: r.get(11)?,
        raw_excerpt: r.get(12)?,
        status: r.get(13)?,
        committed_entity_type: r.get(14)?,
        committed_entity_id: ent_id.and_then(|v| u64::try_from(v).ok()),
        created_by: r.get(16)?,
        reviewed_by: r.get(17)?,
        created_at: r.get(18)?,
        updated_at: r.get(19)?,
    })
}

const SELECT_INTAKE_COLS: &str = "id, company_id, batch_key, source_kind, source_path, source_sha3_256,
    target_domain, title, summary, confidence_bps, reasoning, proposed_payload_json, raw_excerpt,
    status, committed_entity_type, committed_entity_id, created_by, reviewed_by, created_at, updated_at";

impl StateraDb {
    pub fn get_intake_item(
        &self,
        company_id: CompanyId,
        id: u64,
    ) -> Result<IntakeItemRow, StoreError> {
        let sql = format!(
            "SELECT {SELECT_INTAKE_COLS} FROM intake_items WHERE company_id = ?1 AND id = ?2"
        );
        self.conn_ref()
            .query_row(&sql, params![to_i64(company_id)?, to_i64(id)?], map_intake_row)
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("intake item #{id}")))
    }

    pub fn list_intake_items(
        &self,
        company_id: CompanyId,
        status_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<IntakeItemRow>, StoreError> {
        let cap = limit.clamp(1, 500);
        let enabled = self.list_company_modules(company_id)?.enabled_ids;
        let status = status_filter.map(str::trim).filter(|s| !s.is_empty() && *s != "all");
        let rows: Vec<IntakeItemRow> = if let Some(st) = status {
            let sql = format!("SELECT {SELECT_INTAKE_COLS} FROM intake_items WHERE company_id = ?1 AND status = ?2 ORDER BY id DESC");
            let mut stmt = self.conn_ref().prepare(&sql)?;
            stmt.query_map(params![to_i64(company_id)?, st], map_intake_row)?.collect::<Result<Vec<_>, _>>()?
        } else {
            let sql = format!("SELECT {SELECT_INTAKE_COLS} FROM intake_items WHERE company_id = ?1 ORDER BY id DESC");
            let mut stmt = self.conn_ref().prepare(&sql)?;
            stmt.query_map(params![to_i64(company_id)?], map_intake_row)?.collect::<Result<Vec<_>, _>>()?
        };
        Ok(rows
            .into_iter()
            .filter(|r| intake_domain_required_module(&r.target_domain).is_none_or(|m| enabled.iter().any(|e| e == m)))
            .take(cap)
            .collect())
    }

    pub fn intake_summary(&self, company_id: CompanyId) -> Result<IntakeSummary, StoreError> {
        let enabled = self.list_company_modules(company_id)?.enabled_ids;
        let mut stmt = self.conn_ref().prepare(
            "SELECT target_domain, status, confidence_bps FROM intake_items WHERE company_id = ?1",
        )?;
        let mut out = IntakeSummary { staged: 0, high_confidence: 0, needs_review: 0, committed: 0, rejected: 0 };
        for row in stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })? {
            let (domain, status, conf) = row?;
            if let Some(m) = intake_domain_required_module(&domain) && !enabled.iter().any(|e| e == m) {
                continue;
            }
            match status.as_str() {
                "staged" => {
                    out.staged += 1;
                    if conf >= 9000 { out.high_confidence += 1; } else { out.needs_review += 1; }
                }
                "committed" => out.committed += 1,
                "rejected" => out.rejected += 1,
                _ => {}
            }
        }
        Ok(out)
    }

    /// Idempotently stage a classified raw-data item for review or auto-commit.
    pub fn stage_intake_item(&mut self, company_id: CompanyId, inp: &StageIntakeInput, created_by: &str) -> Result<StageIntakeResult, StoreError> {
        let domain = inp.target_domain.trim().to_ascii_lowercase();
        if !ALLOWED_INTAKE_DOMAINS.contains(&domain.as_str()) {
            return Err(StoreError::Integrity(format!("Unsupported intake target_domain '{domain}' (allowed: {})", ALLOWED_INTAKE_DOMAINS.join(", "))));
        }
        if let Some(req_mod) = intake_domain_required_module(&domain) && !self.is_module_enabled(company_id, req_mod)? {
            return Err(StoreError::Forbidden(format!("Module '{req_mod}' is disabled; cannot stage intake domain '{domain}'")));
        }
        let title = inp.title.trim();
        if title.is_empty() {
            return Err(StoreError::Integrity("Intake item title is required".to_owned()));
        }
        let payload_json = serde_json::to_string(&inp.proposed_payload)?;
        if payload_json.len() > 12 * 1024 * 1024 {
            return Err(StoreError::Integrity("Intake proposed_payload exceeds 12 MiB cap".to_owned()));
        }
        let hash = if inp.source_sha3_256.trim().is_empty() {
            sha3_256_hex(format!("{}|{}|{}|{}|{}", inp.source_kind.trim(), inp.source_path.trim(), domain, title, payload_json).as_bytes())
        } else {
            inp.source_sha3_256.trim().to_ascii_lowercase()
        };
        let now = Utc::now().to_rfc3339();
        let excerpt: String = inp.raw_excerpt.trim().chars().take(2000).collect();
        let conf = i64::from(inp.confidence_bps.min(10_000));
        let inserted = self.conn_mut().execute(
            "INSERT OR IGNORE INTO intake_items
             (company_id, batch_key, source_kind, source_path, source_sha3_256, target_domain,
              title, summary, confidence_bps, reasoning, proposed_payload_json, raw_excerpt,
              status, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'staged', ?13, ?14, ?14)",
            params![
                to_i64(company_id)?, inp.batch_key.trim(), inp.source_kind.trim(),
                inp.source_path.trim(), hash, domain, title, inp.summary.trim(), conf,
                inp.reasoning.trim(), payload_json, excerpt, created_by.trim(), now,
            ],
        )?;
        let id = if inserted > 0 {
            to_u64(self.conn_ref().last_insert_rowid())?
        } else {
            let eid: i64 = self.conn_ref().query_row(
                "SELECT id FROM intake_items WHERE company_id = ?1 AND source_sha3_256 = ?2 AND target_domain = ?3",
                params![to_i64(company_id)?, hash, domain],
                |r| r.get(0),
            )?;
            to_u64(eid)?
        };
        Ok(StageIntakeResult { created: inserted > 0, item: self.get_intake_item(company_id, id)? })
    }

    pub fn reject_intake_item(
        &mut self,
        company_id: CompanyId,
        id: u64,
        reviewer: &str,
    ) -> Result<IntakeItemRow, StoreError> {
        let item = self.get_intake_item(company_id, id)?;
        if let Some(req_mod) = intake_domain_required_module(&item.target_domain)
            && !self.is_module_enabled(company_id, req_mod)?
        {
            return Err(StoreError::Forbidden(format!(
                "Module '{req_mod}' is disabled; cannot reject intake domain '{}'",
                item.target_domain
            )));
        }
        if item.status == "committed" {
            return Err(StoreError::Conflict(format!("intake item #{id} is already committed")));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_mut().execute(
            "UPDATE intake_items SET status = 'rejected', reviewed_by = ?1, updated_at = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![reviewer.trim(), now, to_i64(company_id)?, to_i64(id)?],
        )?;
        self.get_intake_item(company_id, id)
    }

    /// Reassign a staged intake item to a different legal entity before committing.
    pub fn reassign_intake_company(
        &mut self,
        from_company_id: CompanyId,
        id: u64,
        to_company_id: CompanyId,
        reviewer: &str,
    ) -> Result<IntakeItemRow, StoreError> {
        let item = self.get_intake_item(from_company_id, id)?;
        if let Some(req_mod) = intake_domain_required_module(&item.target_domain)
            && !self.is_module_enabled(from_company_id, req_mod)?
        {
            return Err(StoreError::Forbidden(format!(
                "Module '{req_mod}' is disabled for source entity #{from_company_id}; cannot reassign '{}'",
                item.target_domain
            )));
        }
        if item.status != "staged" {
            return Err(StoreError::Conflict(format!(
                "only staged intake items can be reassigned (status={})",
                item.status
            )));
        }
        let _ = self.get_company(to_company_id)?;
        if let Some(req_mod) = intake_domain_required_module(&item.target_domain)
            && !self.is_module_enabled(to_company_id, req_mod)?
        {
            return Err(StoreError::Forbidden(format!(
                "Module '{req_mod}' is disabled for target entity #{to_company_id}; cannot reassign '{}'",
                item.target_domain
            )));
        }
        let dup: Option<i64> = self.conn_ref().query_row(
            "SELECT id FROM intake_items WHERE company_id = ?1 AND source_sha3_256 = ?2 AND target_domain = ?3",
            params![to_i64(to_company_id)?, item.source_sha3_256, item.target_domain],
            |r| r.get(0),
        ).optional()?;
        if dup.is_some() && to_company_id != from_company_id {
            return Err(StoreError::Conflict(format!("target entity #{to_company_id} already has this item staged")));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_mut().execute(
            "UPDATE intake_items SET company_id = ?1, reviewed_by = ?2, updated_at = ?3
             WHERE company_id = ?4 AND id = ?5 AND status = 'staged'",
            params![to_i64(to_company_id)?, reviewer.trim(), now, to_i64(from_company_id)?, to_i64(id)?],
        )?;
        self.get_intake_item(to_company_id, id)
    }

    /// Commit a staged raw-data item atomically into its canonical Statera domain table and seal the audit log.
    pub fn commit_intake_item(
        &mut self,
        company_id: CompanyId,
        id: u64,
        vault_root: Option<&Path>,
        reviewer: &str,
    ) -> Result<CommitIntakeResult, StoreError> {
        self.run_atomic_tx("sp_commit_intake", |db| {
            let item = db.get_intake_item(company_id, id)?;
            if item.status == "committed" {
                return Ok(CommitIntakeResult {
                    entity_type: item.committed_entity_type.clone(),
                    entity_id: item.committed_entity_id.unwrap_or(0),
                    item,
                });
            }
            if item.status != "staged" {
                return Err(StoreError::Conflict(format!("intake item #{id} cannot be committed (status={})", item.status)));
            }
            let p: Value = serde_json::from_str(&item.proposed_payload_json)?;
            let (entity_type, entity_id) = db.dispatch_intake_commit(company_id, &item, &p, vault_root)?;
            let done_at = Utc::now().to_rfc3339();
            let updated_rows = db.conn_mut().execute(
                "UPDATE intake_items SET status = 'committed', committed_entity_type = ?1,
                 committed_entity_id = ?2, reviewed_by = ?3, updated_at = ?4 WHERE company_id = ?5 AND id = ?6 AND status = 'staged'",
                params![entity_type, to_i64(entity_id)?, reviewer.trim(), done_at, to_i64(company_id)?, to_i64(id)?],
            )?;
            if updated_rows != 1 {
                return Err(StoreError::Conflict(format!("intake item #{id} already claimed")));
            }
            let updated = db.get_intake_item(company_id, id)?;
            Ok(CommitIntakeResult { item: updated, entity_type: entity_type.to_owned(), entity_id })
        })
    }

    fn dispatch_intake_commit(&mut self, cid: CompanyId, item: &IntakeItemRow, p: &Value, vault_root: Option<&Path>) -> Result<(&'static str, u64), StoreError> {
        if let Some(req_mod) = intake_domain_required_module(item.target_domain.as_str()) && !self.is_module_enabled(cid, req_mod)? {
            return Err(StoreError::Forbidden(format!("Module '{req_mod}' is disabled; cannot commit intake domain '{}'", item.target_domain)));
        }
        match item.target_domain.as_str() {
            "document" => {
                let filename = str_field(p, "original_filename")
                    .or_else(|| {
                        let base = Path::new(&item.source_path).file_name().and_then(|s| s.to_str());
                        base.map(ToOwned::to_owned)
                    })
                    .unwrap_or_else(|| format!("{}.txt", item.title));
                let raw_bytes = match p.get("content_base64").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    Some(b) => {
                        let decoded = B64.decode(b).map_err(|_| StoreError::Integrity("invalid base64 in intake document".to_owned()))?;
                        if decoded.len() > 10 * 1024 * 1024 {
                            return Err(StoreError::Integrity("intake document exceeds 10 MiB limit".to_owned()));
                        }
                        decoded
                    }
                    None => str_field(p, "content_text").unwrap_or_else(|| item.raw_excerpt.clone()).into_bytes(),
                };
                let text_override = str_field(p, "content_text").or_else(|| {
                    if item.raw_excerpt.is_empty() { None } else { Some(item.raw_excerpt.clone()) }
                });
                let hint: Option<ClassifierHint> = p
                    .get("hint")
                    .and_then(|v| serde_json::from_value(v.clone()).ok());
                let res = self.ingest_and_autosort_document(
                    cid,
                    vault_root,
                    &DocIngestRequest {
                        original_filename: filename,
                        raw_bytes,
                        text_override,
                        hint,
                        classifier_source: format!("intake:{}", item.created_by),
                    },
                )?;
                Ok(("doc_vault", res.document.id))
            }
            "vendor_bill" => {
                let spec: NewVendorBill = serde_json::from_value(p.clone())?;
                let row = self.create_vendor_bill(cid, &spec)?;
                Ok(("vendor_bills", row.id))
            }
            "email" => {
                let from_email = str_field(p, "from_email").unwrap_or_else(|| "unknown@sender.local".to_owned());
                let from_name = str_field(p, "from_name").unwrap_or_else(|| from_email.clone());
                let subject = str_field(p, "subject").unwrap_or_else(|| item.title.clone());
                let body = str_field(p, "body").unwrap_or_else(|| item.raw_excerpt.clone());
                let ext_ref = str_field(p, "external_ref")
                    .unwrap_or_else(|| format!("intake:{}", item.source_sha3_256));
                if let Some(existing_mid) = self.conn_ref().query_row(
                    "SELECT id FROM crm_inbox_messages WHERE company_id = ?1 AND external_ref = ?2 LIMIT 1",
                    params![to_i64(cid)?, ext_ref],
                    |r| r.get::<_, i64>(0),
                ).optional()? {
                    return Ok(("crm_inbox_messages", to_u64(existing_mid)?));
                }
                let (contact, _) = self.find_or_create_public_crm_contact(cid, &from_name, &from_email, "", "intake")?;
                let full_body = if subject.is_empty() { body } else { format!("[{subject}] {body}") };
                let meta = crate::slice7::InboundEmailMeta { subject, ..Default::default() };
                let row = self.ingest_inbox_email_rich_with_vault(cid, contact.id, SixChannel::Email, "email_inbound", &full_body, &ext_ref, &meta, vault_root)?;
                Ok(("crm_inbox_messages", row.id))
            }
            "contact" => {
                let name = str_field(p, "name").unwrap_or_else(|| item.title.clone());
                let email = str_field(p, "email").unwrap_or_default();
                let phone = str_field(p, "phone").unwrap_or_default();
                let src = str_field(p, "source_utm").unwrap_or_else(|| "intake".to_owned());
                let row = self.upsert_crm_contact(cid, &name, &email, &phone, &src, None)?;
                Ok(("crm_contacts", row.id))
            }
            "opportunity" => {
                let contact_id = if let Some(id) = p.get("contact_id").and_then(Value::as_u64) {
                    id
                } else {
                    let cname = str_field(p, "contact_name").unwrap_or_else(|| item.title.clone());
                    let cemail = str_field(p, "contact_email").unwrap_or_default();
                    let cphone = str_field(p, "contact_phone").unwrap_or_default();
                    self.upsert_crm_contact(cid, &cname, &cemail, &cphone, "intake", None)?.id
                };
                let pipeline = str_field(p, "pipeline_name").unwrap_or_else(|| "Banquet & Events".to_owned());
                let stage = str_field(p, "stage_name").unwrap_or_else(|| "Anfrage".to_owned());
                let title = str_field(p, "title").unwrap_or_else(|| item.title.clone());
                let val = p.get("monetary_value_minor").and_then(Value::as_u64).unwrap_or(0);
                let row = self.create_crm_opportunity(&NewOpportunity {
                    company_id: cid,
                    contact_id,
                    pipeline_name: &pipeline,
                    stage_name: &stage,
                    title: &title,
                    monetary_value_minor: val,
                    vendor_id: None,
                })?;
                Ok(("crm_opportunities", row.id))
            }
            "banquet_booking" => {
                let spec: NewBanquetBooking = serde_json::from_value(p.clone())?;
                let row = self.create_banquet_booking(cid, &spec)?;
                Ok(("banquet_bookings", row.id))
            }
            "menu_item" => {
                let mode = DiningMode::parse(str_field(p, "dining_mode").as_deref().unwrap_or("dine_in"));
                let spec = NewMenuItem {
                    venue_name: str_field(p, "venue_name").unwrap_or_else(|| "Main Venue".to_owned()),
                    category: str_field(p, "category").unwrap_or_else(|| "Speisen".to_owned()),
                    name: str_field(p, "name").unwrap_or_else(|| item.title.clone()),
                    price_minor: p.get("price_minor").and_then(Value::as_u64).unwrap_or(0),
                    dining_mode: mode,
                    allergens: str_field(p, "allergens").unwrap_or_default(),
                };
                let row = self.add_menu_item(cid, &spec)?;
                Ok(("hospitality_menu_items", row.id))
            }
            "property_lease" => {
                let spec: NewPropertyLease = serde_json::from_value(p.clone())?;
                let row = self.add_property_lease(cid, &spec)?;
                Ok(("property_leases", row.id))
            }
            "contract" => {
                let spec: NewContractEntry = serde_json::from_value(p.clone())?;
                let row = self.add_contract_entry(cid, &spec)?;
                Ok(("contract_register", row.id))
            }
            other => Err(StoreError::Integrity(format!("unknown intake domain: {other}"))),
        }
    }
}

pub fn intake_domain_required_module(domain: &str) -> Option<&'static str> {
    match domain {
        "email" | "contact" | "opportunity" => Some("inbox-crm"),
        "banquet_booking" => Some("banquet-events"),
        "menu_item" => Some("hospitality-pos"),
        "property_lease" | "contract" => Some("compliance-estate"),
        _ => None,
    }
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

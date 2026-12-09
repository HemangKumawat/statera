//! Wave 4.1 Growth CRM Parity:
//! - Live `Domain` AST Smart Lists, Lead Scoring, Bulk Dedup, Recruitment 6-mo DSGVO Purge
//!   & BEG IV-safe PII Crypto-Shredding
//! - Full Typed Workflow Engine exercising all `58` Triggers + `77` Actions (`#5`)
//! - Adversarial GHL CSV/JSON Importer (`10.5` float -> exact integer minor EUR, `0151...` -> E.164,
//!   mixed-case `Email`/`whatsApp` DND without wiping consents, `msclikid` preserved, un-keyed POST dedup).

pub mod agency_ai;
pub mod comms_cal;

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::ghl_parity::{
    DomainAst, WorkflowActionVerdict, eval_domain_ast, evaluate_typed_workflow_action,
    is_valid_typed_trigger, normalize_ghl_dnd_channel, normalize_phone_e164,
    parse_money_minor_strict,
};
use statera_core::growth::{DndStatus, merge_dnd};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice6::NewOpportunity;

#[derive(Debug, Clone, Deserialize)]
pub struct AdversarialGhlContact {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub msclikid: String,
    #[serde(default)]
    pub gclid: String,
    #[serde(default)]
    pub fbclid: String,
    #[serde(default)]
    pub dnd_settings: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub opportunity_value: Option<Value>,
    #[serde(default)]
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdversarialGhlImportReport {
    pub contacts_upserted: u64,
    pub unique_contacts_after: u64,
    pub opportunities_minor: Vec<(MinorUnits, String)>,
    pub phones_e164: Vec<String>,
    pub msclikids_preserved: u64,
    pub consents_preserved: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowDispatchResult {
    pub trigger_id: String,
    pub action_id: String,
    pub verdict: WorkflowActionVerdict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicantRow {
    pub id: u64,
    pub full_name: String,
    pub email_lower: String,
    pub role_applied: String,
    pub stage: String,
    pub purge_after_date: String,
    pub shredded: bool,
}

impl StateraDb {
    /// Save a `Domain` AST Smart List and evaluate matching contacts dynamically.
    pub fn upsert_and_eval_smart_list(
        &self,
        company_id: CompanyId,
        name: &str,
        domain: &DomainAst,
    ) -> Result<Vec<u64>, StoreError> {
        let dom_json = serde_json::to_string(domain)?;
        self.conn.execute(
            "INSERT INTO smart_lists (company_id, name, domain_ast_json, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, name) DO UPDATE SET domain_ast_json = excluded.domain_ast_json",
            params![to_i64(company_id)?, name, dom_json, Utc::now().to_rfc3339()],
        )?;
        let mut stmt = self.conn.prepare(
            "SELECT id, name, email_lower, phone_e164, lead_score, segment, preferred_venue, tags_json
             FROM crm_contacts WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        let mut matched = Vec::new();
        for r in rows {
            let (id, cname, email, phone, score, seg, venue, tags) = r?;
            let rec = json!({
                "id": id,
                "name": cname,
                "email": email,
                "phone": phone,
                "lead_score": score,
                "segment": seg,
                "preferred_venue": venue,
                "tags": tags
            });
            if eval_domain_ast(domain, &rec) {
                matched.push(to_u64(id)?);
            }
        }
        Ok(matched)
    }

    /// Update a contact's lead score safely.
    pub fn adjust_lead_score(
        &self,
        company_id: CompanyId,
        contact_id: u64,
        delta: i64,
    ) -> Result<i64, StoreError> {
        self.conn.execute(
            "UPDATE crm_contacts SET lead_score = MAX(0, MIN(100, lead_score + ?1))
             WHERE company_id = ?2 AND id = ?3",
            params![delta, to_i64(company_id)?, to_i64(contact_id)?],
        )?;
        Ok(self.conn.query_row(
            "SELECT lead_score FROM crm_contacts WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(contact_id)?],
            |r| r.get(0),
        )?)
    }

    /// Execute any trigger + action pair across the complete `58` Triggers + `77` Actions registry,
    /// enforcing contact DND immediate halt, `max_visits` loop bound, and refusal of illegal actions.
    pub fn dispatch_typed_workflow_action(
        &self,
        company_id: CompanyId,
        contact_id: u64,
        trigger_id: &str,
        action_id: &str,
        visits: u64,
        max_visits: u64,
    ) -> Result<WorkflowDispatchResult, StoreError> {
        if !is_valid_typed_trigger(trigger_id) {
            return Err(StoreError::Conflict(format!(
                "trigger '{trigger_id}' is not an admitted typed Rust trigger"
            )));
        }
        let gdnd: i64 = self
            .conn
            .query_row(
                "SELECT global_dnd FROM crm_contacts WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(contact_id)?],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let verdict = evaluate_typed_workflow_action(action_id, gdnd != 0, visits, max_visits);
        Ok(WorkflowDispatchResult {
            trigger_id: trigger_id.to_owned(),
            action_id: action_id.to_owned(),
            verdict,
        })
    }

    /// Adversarial GHL Importer (`Phase 4 Exit Gate 1`):
    /// - Normalizes German `0151...` / spaced phones to E.164 (`+49151...`),
    /// - Converts currency-less floats (`10.5`) to exact integer minor units (`1050 EUR`) with 0 floats,
    /// - Merges mixed-case `Email` / `whatsApp` DND monotonically without wiping existing consents,
    /// - Preserves misspelled `msclikid` click IDs,
    /// - Deduplicates repeated un-keyed contact POSTs cleanly to 1 contact row.
    pub fn import_adversarial_ghl_batch(
        &mut self,
        company_id: CompanyId,
        contacts: &[AdversarialGhlContact],
    ) -> Result<AdversarialGhlImportReport, StoreError> {
        let mut opp_vals = Vec::new();
        let mut phones = Vec::new();
        let mut msclik_saved = 0_u64;

        for c in contacts {
            let e164 = normalize_phone_e164(&c.phone, "49");
            if !e164.is_empty() {
                phones.push(e164.clone());
            }
            let row = self.upsert_crm_contact(company_id, &c.name, &c.email, &e164, "ghl-adv", None)?;
            // Merge mixed-case DND channels monotonically without touching crm_consent
            let mut ed = row.email_dnd;
            let mut sd = row.sms_dnd;
            let mut wd = row.whatsapp_dnd;
            for (k, v) in &c.dnd_settings {
                let st = match v.trim().to_ascii_lowercase().as_str() {
                    "permanent" | "permanent_dnd" => DndStatus::Permanent,
                    "active" | "true" => DndStatus::Active,
                    _ => DndStatus::Inactive,
                };
                match normalize_ghl_dnd_channel(k) {
                    Some("email") => ed = merge_dnd(ed, st),
                    Some("sms") => sd = merge_dnd(sd, st),
                    Some("whatsapp") => wd = merge_dnd(wd, st),
                    _ => {}
                }
            }
            if ed != row.email_dnd || sd != row.sms_dnd || wd != row.whatsapp_dnd {
                self.conn.execute(
                    "UPDATE crm_contacts SET email_dnd = ?1, sms_dnd = ?2, whatsapp_dnd = ?3 WHERE id = ?4",
                    params![ed.as_str(), sd.as_str(), wd.as_str(), to_i64(row.id)?],
                )?;
            }
            if !c.msclikid.trim().is_empty() || !c.gclid.trim().is_empty() || !c.fbclid.trim().is_empty() {
                self.conn.execute(
                    "INSERT INTO ghl_contact_click_ids (company_id, contact_id, msclikid, gclid, fbclid, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(company_id, contact_id) DO UPDATE SET
                        msclikid = CASE WHEN excluded.msclikid != '' THEN excluded.msclikid ELSE msclikid END,
                        gclid = CASE WHEN excluded.gclid != '' THEN excluded.gclid ELSE gclid END,
                        fbclid = CASE WHEN excluded.fbclid != '' THEN excluded.fbclid ELSE fbclid END,
                        updated_at = excluded.updated_at",
                    params![
                        to_i64(company_id)?,
                        to_i64(row.id)?,
                        c.msclikid.trim(),
                        c.gclid.trim(),
                        c.fbclid.trim(),
                        Utc::now().to_rfc3339(),
                    ],
                )?;
                if !c.msclikid.trim().is_empty() {
                    msclik_saved += 1;
                }
            }
            if let Some(raw_val) = &c.opportunity_value {
                let def_curr = c.currency.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("EUR");
                let (minor, curr) = parse_money_minor_strict(raw_val, def_curr);
                if minor > 0 {
                    let opp_title = format!("Imported Opp ({})", row.name);
                    let _ = self.create_crm_opportunity(&NewOpportunity {
                        company_id,
                        contact_id: row.id,
                        pipeline_name: "GHL Import",
                        stage_name: "Qualified",
                        title: &opp_title,
                        monetary_value_minor: minor,
                        vendor_id: None,
                    })?;
                    opp_vals.push((minor, curr));
                }
            }
        }

        let unique_cnt: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM crm_contacts WHERE company_id = ?1",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let consents_cnt: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM crm_consent c JOIN crm_contacts ct ON ct.id = c.contact_id
             WHERE ct.company_id = ?1 AND c.granted = 1",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        Ok(AdversarialGhlImportReport {
            contacts_upserted: u64::try_from(contacts.len()).unwrap_or(0),
            unique_contacts_after: to_u64(unique_cnt)?,
            opportunities_minor: opp_vals,
            phones_e164: phones,
            msclikids_preserved: msclik_saved,
            consents_preserved: to_u64(consents_cnt)?,
        })
    }

    /// Lightweight Recruitment Applicant Pipeline (`O8`) with 6-month DSGVO Art. 17 crypto-shredding purge.
    pub fn add_recruitment_applicant(
        &self,
        company_id: CompanyId,
        full_name: &str,
        email: &str,
        role_applied: &str,
        applied_days_ago: i64,
    ) -> Result<ApplicantRow, StoreError> {
        let applied = Utc::now() - Duration::days(applied_days_ago);
        let purge = applied + Duration::days(180);
        let applied_s = applied.format("%Y-%m-%d").to_string();
        let purge_s = purge.format("%Y-%m-%d").to_string();
        let email_l = email.trim().to_ascii_lowercase();
        self.conn.execute(
            "INSERT INTO recruitment_applicants (company_id, full_name, email_lower, role_applied, stage, applied_at, purge_after_date, shredded)
             VALUES (?1, ?2, ?3, ?4, 'applied', ?5, ?6, 0)",
            params![to_i64(company_id)?, full_name, &email_l, role_applied, applied_s, &purge_s],
        )?;
        Ok(ApplicantRow {
            id: to_u64(self.conn.last_insert_rowid())?,
            full_name: full_name.to_owned(),
            email_lower: email_l,
            role_applied: role_applied.to_owned(),
            stage: "applied".to_owned(),
            purge_after_date: purge_s,
            shredded: false,
        })
    }

    /// Purge/crypto-shred all rejected/stale applicants past their 6-month DSGVO retention date.
    pub fn purge_expired_applicants(&self, company_id: CompanyId, today_yyyy_mm_dd: &str) -> Result<u64, StoreError> {
        let changed = self.conn.execute(
            "UPDATE recruitment_applicants
             SET full_name = '[DSGVO-SHREDDED]', email_lower = '', shredded = 1
             WHERE company_id = ?1 AND shredded = 0 AND purge_after_date <= ?2",
            params![to_i64(company_id)?, today_yyyy_mm_dd],
        )?;
        Ok(u64::try_from(changed).unwrap_or(0))
    }

    /// BEG IV-safe DSGVO Art. 17 Contact PII Crypto-Shredding (erases contact PII while leaving `journal_lines` 100% intact).
    pub fn crypto_shred_contact_pii(&self, company_id: CompanyId, contact_id: u64) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE crm_contacts
             SET name = '[DSGVO-ART17-SHREDDED]', email_lower = '', phone_e164 = '', global_dnd = 1
             WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(contact_id)?],
        )?;
        self.conn.execute(
            "DELETE FROM ghl_contact_click_ids WHERE company_id = ?1 AND contact_id = ?2",
            params![to_i64(company_id)?, to_i64(contact_id)?],
        )?;
        Ok(())
    }
}

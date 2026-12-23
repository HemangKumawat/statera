//! Phase 2 Wave 2.1 & 2.2 Operational Hospitality Suite:
//! - Server-persisted `ink.js` canvas annotations (`ink_annotations`, `D23`)
//! - Projects + Decision Cards + idempotent Huly bundle importer
//! - SOP Checklists
//! - Mail Triage Console with strict non-zeroing `merge_facts`
//! - Venue Website/Menu/Events CMS, Signage & `L7`/`L8`/`L9` Linter (`cms_lint`)
//! - Native Rust Social Planner, Media/Photo Vault & 0%-Fee Event Ticketing (`social_ticketing`)

pub mod cms_html_guard;
pub mod cms_lint;
pub mod social_ticketing;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

pub use cms_lint::{
    CmsLintReport, CmsMenuItem, CmsReleaseRow, SignageItem, SignageScreenRow, VenueCmsSiteRow,
    lint_venue_cms_bundle,
};
pub use social_ticketing::{
    EventRow, EventTicketRow, MediaAssetRow, NewPublicEvent, SocialPostRow,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InkAnnotationRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub scope_key: String,
    pub author_email: String,
    pub strokes_json: String,
    pub revision: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionCardRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub project_name: String,
    pub title: String,
    pub context_md: String,
    pub options_json: String,
    pub decision_text: String,
    pub status: String,
    pub owner_email: String,
    pub decided_at: Option<String>,
    pub source_model: Option<String>,
    pub source_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HulyImportItem {
    pub source_id: String,
    pub project_name: String,
    pub title: String,
    #[serde(default)]
    pub context_md: String,
    #[serde(default)]
    pub decision_text: String,
    #[serde(default = "default_proposed")]
    pub status: String,
    #[serde(default)]
    pub owner_email: String,
}

fn default_proposed() -> String {
    "proposed".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SopChecklistRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub title: String,
    pub category: String,
    pub items_json: String,
    pub completed_count: u64,
    pub total_count: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MailTriageRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub thread_ref: String,
    pub sender_email: String,
    pub subject: String,
    pub status: String,
    pub facts_json: String,
    pub summary: String,
    pub updated_at: String,
}

fn is_empty_fact(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Number(n) => n.as_i64() == Some(0) || n.as_u64() == Some(0) || n.as_f64() == Some(0.0),
        Value::Array(a) => a.is_empty(),
        Value::Object(m) => m.is_empty(),
        Value::Bool(_) => false,
    }
}

/// Non-zeroing `merge_facts` (`Wave 2.2`): incoming `null`, `""`, `0`, or `[]` NEVER erases an
/// existing populated fact when re-triaging an email or conversation thread.
pub fn merge_facts_non_zeroing(existing: &Value, incoming: &Value) -> Value {
    match (existing, incoming) {
        (Value::Object(ex_map), Value::Object(in_map)) => {
            let mut merged: Map<String, Value> = ex_map.clone();
            for (k, new_val) in in_map {
                match merged.get(k) {
                    Some(old_val) if !is_empty_fact(old_val) && is_empty_fact(new_val) => {
                        // Preserve existing non-zero fact!
                    }
                    Some(old_val) if old_val.is_object() && new_val.is_object() => {
                        merged.insert(k.clone(), merge_facts_non_zeroing(old_val, new_val));
                    }
                    _ => {
                        merged.insert(k.clone(), new_val.clone());
                    }
                }
            }
            Value::Object(merged)
        }
        (old, new) if !is_empty_fact(old) && is_empty_fact(new) => old.clone(),
        (_, new) => new.clone(),
    }
}

impl StateraDb {
    pub fn get_ink_annotation(
        &self,
        company_id: CompanyId,
        scope_key: &str,
    ) -> Result<Option<InkAnnotationRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, scope_key, author_email, strokes_json, revision, updated_at
                 FROM ink_annotations WHERE company_id = ?1 AND scope_key = ?2",
                params![to_i64(company_id)?, scope_key.trim()],
                |r| {
                    Ok(InkAnnotationRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id,
                        scope_key: r.get(1)?,
                        author_email: r.get(2)?,
                        strokes_json: r.get(3)?,
                        revision: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(1),
                        updated_at: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn save_ink_annotation(
        &mut self,
        company_id: CompanyId,
        scope_key: &str,
        author_email: &str,
        strokes_json: &str,
    ) -> Result<InkAnnotationRow, StoreError> {
        let key = scope_key.trim();
        if key.is_empty() {
            return Err(StoreError::Integrity("ink scope_key must not be empty".to_owned()));
        }
        let _: Value = serde_json::from_str(strokes_json)
            .map_err(|e| StoreError::Integrity(format!("invalid strokes_json: {e}")))?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO ink_annotations (company_id, scope_key, author_email, strokes_json, revision, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5)
             ON CONFLICT(company_id, scope_key) DO UPDATE SET
               author_email = excluded.author_email,
               strokes_json = excluded.strokes_json,
               revision = ink_annotations.revision + 1,
               updated_at = excluded.updated_at",
            params![to_i64(company_id)?, key, author_email.trim(), strokes_json, now],
        )?;
        self.get_ink_annotation(company_id, key)?
            .ok_or_else(|| StoreError::NotFound(format!("ink annotation {key}")))
    }

    #[expect(clippy::too_many_arguments, reason = "decision card fields")]
    pub fn upsert_decision_card(
        &mut self,
        company_id: CompanyId,
        project_name: &str,
        title: &str,
        context_md: &str,
        options_json: &str,
        decision_text: &str,
        status: &str,
        owner_email: &str,
        source_model: Option<&str>,
        source_id: Option<&str>,
    ) -> Result<DecisionCardRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let decided_at = if status == "decided" { Some(now.clone()) } else { None };
        if let (Some(sm), Some(sid)) = (source_model, source_id) {
            let existing: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT id FROM decision_cards WHERE company_id = ?1 AND source_model = ?2 AND source_id = ?3",
                    params![to_i64(company_id)?, sm, sid],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(eid) = existing {
                self.conn_ref().execute(
                    "UPDATE decision_cards
                     SET project_name = ?1, title = ?2, context_md = ?3, options_json = ?4,
                         decision_text = ?5, status = ?6, owner_email = ?7, decided_at = COALESCE(?8, decided_at)
                     WHERE id = ?9",
                    params![project_name, title, context_md, options_json, decision_text, status, owner_email, decided_at, eid],
                )?;
                return self.list_decision_cards(company_id)?
                    .into_iter()
                    .find(|d| d.id == u64::try_from(eid).unwrap_or(0))
                    .ok_or_else(|| StoreError::NotFound(format!("decision #{eid}")));
            }
        }
        self.conn_ref().execute(
            "INSERT INTO decision_cards
             (company_id, project_name, title, context_md, options_json, decision_text, status, owner_email, decided_at, source_model, source_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                to_i64(company_id)?, project_name, title, context_md, options_json, decision_text,
                status, owner_email, decided_at, source_model, source_id, now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(DecisionCardRow {
            id,
            company_id,
            project_name: project_name.to_owned(),
            title: title.to_owned(),
            context_md: context_md.to_owned(),
            options_json: options_json.to_owned(),
            decision_text: decision_text.to_owned(),
            status: status.to_owned(),
            owner_email: owner_email.to_owned(),
            decided_at,
            source_model: source_model.map(ToOwned::to_owned),
            source_id: source_id.map(ToOwned::to_owned),
            created_at: now,
        })
    }

    pub fn list_decision_cards(&self, company_id: CompanyId) -> Result<Vec<DecisionCardRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, project_name, title, context_md, options_json, decision_text, status,
                    owner_email, decided_at, source_model, source_id, created_at
             FROM decision_cards WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(DecisionCardRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    project_name: r.get(1)?,
                    title: r.get(2)?,
                    context_md: r.get(3)?,
                    options_json: r.get(4)?,
                    decision_text: r.get(5)?,
                    status: r.get(6)?,
                    owner_email: r.get(7)?,
                    decided_at: r.get(8)?,
                    source_model: r.get(9)?,
                    source_id: r.get(10)?,
                    created_at: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Idempotent Huly projects/decisions bundle importer (`Wave 2.2`).
    pub fn import_huly_decisions(
        &mut self,
        company_id: CompanyId,
        items: &[HulyImportItem],
    ) -> Result<Vec<DecisionCardRow>, StoreError> {
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            let row = self.upsert_decision_card(
                company_id,
                &it.project_name,
                &it.title,
                &it.context_md,
                "[]",
                &it.decision_text,
                &it.status,
                &it.owner_email,
                Some("huly.issue"),
                Some(&it.source_id),
            )?;
            out.push(row);
        }
        Ok(out)
    }

    pub fn upsert_sop_checklist(
        &mut self,
        company_id: CompanyId,
        venue_name: &str,
        title: &str,
        category: &str,
        items_json: &str,
    ) -> Result<SopChecklistRow, StoreError> {
        let arr: Vec<Value> = serde_json::from_str(items_json).unwrap_or_default();
        let total = u64::try_from(arr.len()).unwrap_or(0);
        let done = u64::try_from(
            arr.iter()
                .filter(|v| v.get("done").and_then(Value::as_bool).unwrap_or(false))
                .count(),
        )
        .unwrap_or(0);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO sop_checklists (company_id, venue_name, title, category, items_json, completed_count, total_count, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![to_i64(company_id)?, venue_name, title, category, items_json, to_i64(done)?, to_i64(total)?, now],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(SopChecklistRow {
            id,
            company_id,
            venue_name: venue_name.to_owned(),
            title: title.to_owned(),
            category: category.to_owned(),
            items_json: items_json.to_owned(),
            completed_count: done,
            total_count: total,
            updated_at: now,
        })
    }

    /// Upsert a Mail Triage item applying non-zeroing `merge_facts_non_zeroing` so re-triaging
    /// never destroys previously captured guest counts, dates, venues, or budgets.
    #[expect(clippy::too_many_arguments, reason = "mail triage thread fields")]
    pub fn upsert_mail_triage_item(
        &mut self,
        company_id: CompanyId,
        thread_ref: &str,
        sender_email: &str,
        subject: &str,
        status: &str,
        incoming_facts: &Value,
        summary: &str,
    ) -> Result<MailTriageRow, StoreError> {
        let existing: Option<String> = self
            .conn_ref()
            .query_row(
                "SELECT facts_json FROM mail_triage_items WHERE company_id = ?1 AND thread_ref = ?2",
                params![to_i64(company_id)?, thread_ref.trim()],
                |r| r.get(0),
            )
            .optional()?;
        let merged = if let Some(prev_s) = existing {
            let prev: Value = serde_json::from_str(&prev_s).unwrap_or_else(|_| json!({}));
            merge_facts_non_zeroing(&prev, incoming_facts)
        } else {
            incoming_facts.clone()
        };
        let facts_json = serde_json::to_string(&merged)?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO mail_triage_items (company_id, thread_ref, sender_email, subject, status, facts_json, summary, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(company_id, thread_ref) DO UPDATE SET
               sender_email = CASE WHEN excluded.sender_email = '' THEN mail_triage_items.sender_email ELSE excluded.sender_email END,
               subject = CASE WHEN excluded.subject = '' THEN mail_triage_items.subject ELSE excluded.subject END,
               status = excluded.status,
               facts_json = excluded.facts_json,
               summary = CASE WHEN excluded.summary = '' THEN mail_triage_items.summary ELSE excluded.summary END,
               updated_at = excluded.updated_at",
            params![to_i64(company_id)?, thread_ref.trim(), sender_email.trim(), subject.trim(), status, facts_json, summary.trim(), now],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM mail_triage_items WHERE company_id = ?1 AND thread_ref = ?2",
            params![to_i64(company_id)?, thread_ref.trim()],
            |r| r.get(0),
        )?;
        Ok(MailTriageRow {
            id: to_u64(id)?,
            company_id,
            thread_ref: thread_ref.trim().to_owned(),
            sender_email: sender_email.trim().to_owned(),
            subject: subject.trim().to_owned(),
            status: status.to_owned(),
            facts_json,
            summary: summary.trim().to_owned(),
            updated_at: now,
        })
    }
}

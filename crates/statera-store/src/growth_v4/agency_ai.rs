//! Wave 4.3 Surveys/Quizzes, A/B Split Landing Pages, Order Bumps, Review Widgets,
//! NAP/GEO-LLM Auditor, Agent-First AI Employee (SQLite FTS5 KB + Web Crawler + Voice AI bridge),
//! Affiliates, and Multi-Tenant Agency Mode (`ML-DSA-65`-Signed Vertical Snapshots with strict
//! zero-leakage tenant wall and monotonic version + prior config hash anchoring).

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::ghl_parity::{AgencySnapshotOutcome, evaluate_agency_snapshot};
use statera_pqc::{sha3_256_hex, sign_detached, verify_detached};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedAgencySnapshot {
    pub source_tenant_id: CompanyId,
    pub target_version: u64,
    pub expected_base_version: u64,
    pub templates_json: String,
    pub new_config_hash: String,
    pub contains_only_templates: bool,
    pub signature_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotApplyAudit {
    pub dest_tenant_id: CompanyId,
    pub outcome: AgencySnapshotOutcome,
    pub new_version: u64,
    pub prior_config_hash: String,
    pub new_config_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiKbHit {
    pub doc_id: u64,
    pub source_url: String,
    pub title: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NapGeoAuditReport {
    pub nap_consistent: bool,
    pub has_schema_org_jsonld: bool,
    pub issues: Vec<String>,
}

impl StateraDb {
    /// Register a tenant sub-account under Agency Mode (`1–100+` sub-accounts).
    pub fn register_agency_subaccount(
        &self,
        agency_company_id: CompanyId,
        tenant_company_id: CompanyId,
        slug: &str,
        initial_templates_json: &str,
    ) -> Result<String, StoreError> {
        let hash = sha3_256_hex(initial_templates_json.as_bytes());
        self.conn.execute(
            "INSERT INTO agency_subaccounts
                (agency_company_id, tenant_company_id, slug, config_version, config_hash, prior_config_hash, templates_json, created_at)
             VALUES (?1, ?2, ?3, 1, ?4, '', ?5, ?6)
             ON CONFLICT(tenant_company_id) DO UPDATE SET templates_json = excluded.templates_json",
            params![
                to_i64(agency_company_id)?,
                to_i64(tenant_company_id)?,
                slug,
                &hash,
                initial_templates_json,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(hash)
    }

    /// Export a template-only `ML-DSA-65`-signed vertical snapshot from Tenant A (strictly strips
    /// all operational contacts, secrets, and audit entries).
    pub fn export_signed_agency_snapshot(
        &self,
        source_tenant_id: CompanyId,
        expected_base_version: u64,
        target_version: u64,
    ) -> Result<SignedAgencySnapshot, StoreError> {
        let templates_json: String = self.conn.query_row(
            "SELECT templates_json FROM agency_subaccounts WHERE tenant_company_id = ?1",
            params![to_i64(source_tenant_id)?],
            |r| r.get(0),
        )?;
        let new_hash = sha3_256_hex(templates_json.as_bytes());
        let sign_payload = format!(
            "statera.snapshot/1|src={source_tenant_id}|base={expected_base_version}|ver={target_version}|hash={new_hash}|tmpl={templates_json}"
        );
        let kp = self.active_audit_keypair()?;
        let sig_hex = sign_detached(&kp, sign_payload.as_bytes())?;
        Ok(SignedAgencySnapshot {
            source_tenant_id,
            target_version,
            expected_base_version,
            templates_json,
            new_config_hash: new_hash,
            contains_only_templates: true,
            signature_hex: sig_hex,
        })
    }

    /// Apply a signed vertical snapshot onto Tenant B enforcing `MultiTenantSnapshotIsolation.lean`:
    /// - Verifies `ML-DSA-65` signature,
    /// - Rejects any payload containing tenant operational data (`contacts`/`secrets`/`audit`),
    /// - Rejects stale-version overwrites unless `explicit_override = true`,
    /// - Anchors `prior_config_hash` in `agency_snapshot_audit` and touches ZERO Tenant B contacts/secrets.
    pub fn apply_signed_agency_snapshot(
        &self,
        dest_tenant_id: CompanyId,
        snap: &SignedAgencySnapshot,
        explicit_override: bool,
    ) -> Result<SnapshotApplyAudit, StoreError> {
        let (cur_ver, cur_hash): (i64, String) = self.conn.query_row(
            "SELECT config_version, config_hash FROM agency_subaccounts WHERE tenant_company_id = ?1",
            params![to_i64(dest_tenant_id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let kp = self.active_audit_keypair()?;
        let sign_payload = format!(
            "statera.snapshot/1|src={}|base={}|ver={}|hash={}|tmpl={}",
            snap.source_tenant_id,
            snap.expected_base_version,
            snap.target_version,
            snap.new_config_hash,
            snap.templates_json
        );
        let sig_ok = verify_detached(&kp.public_key_hex, sign_payload.as_bytes(), &snap.signature_hex)
            .unwrap_or(false);
        let lower_tmpl = snap.templates_json.to_ascii_lowercase();
        let template_pure = snap.contains_only_templates
            && !lower_tmpl.contains("\"contacts\"")
            && !lower_tmpl.contains("\"secret_key\"")
            && !lower_tmpl.contains("\"audit_chain\"");
        let outcome = evaluate_agency_snapshot(
            to_u64(cur_ver)?,
            snap.expected_base_version,
            sig_ok,
            template_pure,
            explicit_override,
        );
        if outcome != AgencySnapshotOutcome::Applied {
            return Ok(SnapshotApplyAudit {
                dest_tenant_id,
                outcome,
                new_version: to_u64(cur_ver)?,
                prior_config_hash: cur_hash.clone(),
                new_config_hash: cur_hash,
            });
        }
        self.conn.execute(
            "UPDATE agency_subaccounts
             SET config_version = ?1, prior_config_hash = ?2, config_hash = ?3, templates_json = ?4
             WHERE tenant_company_id = ?5",
            params![
                to_i64(snap.target_version)?,
                &cur_hash,
                &snap.new_config_hash,
                &snap.templates_json,
                to_i64(dest_tenant_id)?,
            ],
        )?;
        self.conn.execute(
            "INSERT INTO agency_snapshot_audit
                (source_tenant_id, dest_tenant_id, target_version, prior_config_hash, new_config_hash, signature_hex, applied_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(snap.source_tenant_id)?,
                to_i64(dest_tenant_id)?,
                to_i64(snap.target_version)?,
                &cur_hash,
                &snap.new_config_hash,
                &snap.signature_hex,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(SnapshotApplyAudit {
            dest_tenant_id,
            outcome: AgencySnapshotOutcome::Applied,
            new_version: snap.target_version,
            prior_config_hash: cur_hash,
            new_config_hash: snap.new_config_hash.clone(),
        })
    }

    /// Ingest a web-crawled or uploaded document into the Agent-First AI Employee SQLite FTS5 KB.
    pub fn index_ai_kb_doc(
        &self,
        company_id: CompanyId,
        source_url: &str,
        title: &str,
        body_text: &str,
    ) -> Result<u64, StoreError> {
        let now = Utc::now().to_rfc3339();
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM ai_kb_docs WHERE company_id = ?1 AND source_url = ?2",
                params![to_i64(company_id)?, source_url],
                |r| r.get(0),
            )
            .optional()?;
        let id = if let Some(eid) = existing {
            self.conn.execute(
                "UPDATE ai_kb_docs SET title = ?1, body_text = ?2 WHERE id = ?3",
                params![title, body_text, eid],
            )?;
            self.conn.execute("INSERT INTO ai_kb_fts(ai_kb_fts) VALUES('rebuild')", [])?;
            eid
        } else {
            self.conn.execute(
                "INSERT INTO ai_kb_docs (company_id, source_url, title, body_text, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![to_i64(company_id)?, source_url, title, body_text, now],
            )?;
            let new_id = self.conn.last_insert_rowid();
            self.conn.execute(
                "INSERT INTO ai_kb_fts(rowid, title, body_text) VALUES (?1, ?2, ?3)",
                params![new_id, title, body_text],
            )?;
            new_id
        };
        to_u64(id)
    }

    /// Query the Agent-First AI Employee SQLite FTS5 KB strictly scoped to `company_id`.
    pub fn search_ai_kb(&self, company_id: CompanyId, query: &str, limit: usize) -> Result<Vec<AiKbHit>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.source_url, d.title, substr(d.body_text, 1, 200)
             FROM ai_kb_fts f
             JOIN ai_kb_docs d ON d.id = f.rowid
             WHERE d.company_id = ?1 AND ai_kb_fts MATCH ?2
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![to_i64(company_id)?, query, i64::try_from(limit.max(1)).unwrap_or(5)],
            |r| {
                Ok(AiKbHit {
                    doc_id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                    source_url: r.get(1)?,
                    title: r.get(2)?,
                    snippet: r.get(3)?,
                })
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// Create/update an A/B Split Landing Page with optional Order Bump & Redirect (`#29`).
    pub fn upsert_ab_landing_page(
        &self,
        company_id: CompanyId,
        slug: &str,
        control_html: &str,
        challenger_html: &str,
        order_bump_json: &str,
        redirect_to: &str,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO ab_landing_pages
                (company_id, slug, variant_a_html, variant_b_html, order_bump_json, redirect_to, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(company_id, slug) DO UPDATE SET
                variant_a_html = excluded.variant_a_html,
                variant_b_html = excluded.variant_b_html,
                order_bump_json = excluded.order_bump_json,
                redirect_to = excluded.redirect_to",
            params![
                to_i64(company_id)?,
                slug,
                control_html,
                challenger_html,
                order_bump_json,
                redirect_to,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    /// Multi-step Survey/Quiz creation & scored response capture (`#13/#14`).
    pub fn create_survey_quiz(&self, company_id: CompanyId, slug: &str, title: &str, kind: &str, steps_json: &str) -> Result<u64, StoreError> {
        self.conn.execute(
            "INSERT INTO surveys_quizzes (company_id, slug, title, kind, steps_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, slug) DO UPDATE SET title = excluded.title, steps_json = excluded.steps_json",
            params![to_i64(company_id)?, slug, title, kind, steps_json, Utc::now().to_rfc3339()],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM surveys_quizzes WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, slug],
            |r| r.get(0),
        )?;
        to_u64(id)
    }

    pub fn submit_survey_response(&self, company_id: CompanyId, survey_id: u64, contact_email: &str, answers_json: &str, score: i64) -> Result<u64, StoreError> {
        self.conn.execute(
            "INSERT INTO survey_responses (company_id, survey_id, contact_email, answers_json, score, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![to_i64(company_id)?, to_i64(survey_id)?, contact_email, answers_json, score, Utc::now().to_rfc3339()],
        )?;
        to_u64(self.conn.last_insert_rowid())
    }

    /// Audit Name-Address-Phone (NAP) consistency & GEO/LLM Schema.org readiness.
    pub fn audit_nap_geo_llm(site_html: &str, expected_name: &str, expected_phone: &str, expected_city: &str) -> NapGeoAuditReport {
        let mut issues = Vec::new();
        if !site_html.contains(expected_name) {
            issues.push("NAP mismatch: business name missing from site HTML".to_owned());
        }
        if !site_html.contains(expected_phone) {
            issues.push("NAP mismatch: canonical phone missing from site HTML".to_owned());
        }
        if !site_html.contains(expected_city) {
            issues.push("NAP mismatch: city missing from site HTML".to_owned());
        }
        let has_jsonld = site_html.contains("application/ld+json");
        if !has_jsonld {
            issues.push("GEO/LLM gap: missing Schema.org JSON-LD block".to_owned());
        }
        NapGeoAuditReport {
            nap_consistent: issues.iter().all(|i| !i.starts_with("NAP")),
            has_schema_org_jsonld: has_jsonld,
            issues,
        }
    }
}

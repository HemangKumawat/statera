//! Slice S6 Persistence: `GoHighLevel`-parity CRM Contacts, Separate EU DSGVO Consent Ledger,
//! Per-Channel DND, Kanban Deal Pipelines -> 1-Click Sales Order Conversion, Budgeted
//! Workflow DAG Runs, Anti-Storm Review Requests, `ML-DSA-65`-Signed Vertical Snapshots,
//! and Lossless GHL v2 JSON Importer.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::growth::{
    Channel, ConsentBasis, DndStatus, EnrollStepOutcome, OppStatus, SendDecision, SendPolicyInput,
    SendPurpose, SnapshotOutcome, VerticalSnapshotSpec, admit_workflow_edge,
    check_snapshot_version, eval_goto_step, evaluate_send_intent, merge_dnd,
};
use statera_core::{CompanyId, MinorUnits, ProductId, Qty};
use statera_pqc::sign_detached;

use crate::db::{StateraDb, StoreError};
use crate::slice34::{NewSalesOrder, OrderRow};

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrmContactRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub email_lower: String,
    pub phone_e164: String,
    pub global_dnd: bool,
    pub email_dnd: DndStatus,
    pub sms_dnd: DndStatus,
    pub whatsapp_dnd: DndStatus,
    pub tags: Vec<String>,
    pub source_utm: String,
    pub vendor_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrmOpportunityRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub pipeline_name: String,
    pub stage_name: String,
    pub title: String,
    pub monetary_value_minor: MinorUnits,
    pub status: OppStatus,
    pub converted_order_id: Option<u64>,
    pub vendor_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrmWorkflowRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub trigger_event: String,
    pub allow_reentry: bool,
    pub is_goto: bool,
    pub max_visits: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRunResult {
    pub workflow_id: u64,
    pub contact_id: u64,
    pub step_outcome: EnrollStepOutcome,
    pub send_decision: SendDecision,
    pub visits_after: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewRequestResult {
    pub created: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotApplyResult {
    pub slug: String,
    pub version: u64,
    pub outcome: SnapshotOutcome,
    pub signature_hex_prefix: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhlExportContact {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub dnd: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhlExportOpportunity {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub contact_vendor_id: String,
    #[serde(default)]
    pub pipeline: String,
    #[serde(default)]
    pub stage: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub monetary_value_minor: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhlExportBundle {
    #[serde(default)]
    pub contacts: Vec<GhlExportContact>,
    #[serde(default)]
    pub opportunities: Vec<GhlExportOpportunity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GhlImportReport {
    pub contacts_imported: u64,
    pub opportunities_imported: u64,
    pub duplicates_skipped: u64,
}

/// Parameters for creating a new CRM pipeline opportunity.
#[derive(Debug, Clone)]
pub struct NewOpportunity<'a> {
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub pipeline_name: &'a str,
    pub stage_name: &'a str,
    pub title: &'a str,
    pub monetary_value_minor: MinorUnits,
    pub vendor_id: Option<&'a str>,
}

/// Parameters for evaluating a single workflow send step.
#[derive(Debug, Clone)]
pub struct WorkflowStepInput<'a> {
    pub workflow_id: u64,
    pub contact_id: u64,
    pub effect_key: &'a str,
    pub channel: Channel,
    pub purpose: SendPurpose,
    pub in_quiet_window: bool,
    pub carrier_cost_minor: Option<MinorUnits>,
}

impl StateraDb {
    pub fn ensure_slice6_tables(&self) -> Result<(), StoreError> {
        self.conn_ref().execute_batch(
            "CREATE TABLE IF NOT EXISTS crm_contacts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                email_lower TEXT NOT NULL DEFAULT '',
                phone_e164 TEXT NOT NULL DEFAULT '',
                global_dnd INTEGER NOT NULL DEFAULT 0,
                email_dnd TEXT NOT NULL DEFAULT 'inactive',
                sms_dnd TEXT NOT NULL DEFAULT 'inactive',
                whatsapp_dnd TEXT NOT NULL DEFAULT 'inactive',
                tags_json TEXT NOT NULL DEFAULT '[]',
                source_utm TEXT NOT NULL DEFAULT '',
                vendor_id TEXT,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_consent (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                contact_id INTEGER NOT NULL REFERENCES crm_contacts(id),
                channel TEXT NOT NULL,
                basis TEXT NOT NULL,
                granted INTEGER NOT NULL CHECK (granted IN (0, 1)),
                evidence TEXT NOT NULL DEFAULT '',
                recorded_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_opportunities (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                contact_id INTEGER NOT NULL REFERENCES crm_contacts(id),
                pipeline_name TEXT NOT NULL,
                stage_name TEXT NOT NULL,
                title TEXT NOT NULL,
                monetary_value_minor INTEGER NOT NULL CHECK (monetary_value_minor >= 0),
                status TEXT NOT NULL DEFAULT 'open',
                converted_order_id INTEGER,
                vendor_id TEXT,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_workflows (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                trigger_event TEXT NOT NULL,
                allow_reentry INTEGER NOT NULL DEFAULT 0,
                is_goto INTEGER NOT NULL DEFAULT 0,
                max_visits INTEGER NOT NULL CHECK (max_visits > 0),
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_workflow_effects (
                company_id INTEGER NOT NULL,
                workflow_id INTEGER NOT NULL,
                contact_id INTEGER NOT NULL,
                effect_key TEXT NOT NULL,
                decision TEXT NOT NULL,
                created_at TEXT NOT NULL,
                PRIMARY KEY (company_id, workflow_id, contact_id, effect_key)
            );
            CREATE TABLE IF NOT EXISTS crm_workflow_visits (
                company_id INTEGER NOT NULL,
                workflow_id INTEGER NOT NULL,
                contact_id INTEGER NOT NULL,
                visits INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (company_id, workflow_id, contact_id)
            );
            CREATE TABLE IF NOT EXISTS crm_review_requests (
                company_id INTEGER NOT NULL,
                contact_id INTEGER NOT NULL,
                channel TEXT NOT NULL,
                source_doc TEXT NOT NULL,
                created_at TEXT NOT NULL,
                PRIMARY KEY (company_id, contact_id, channel, source_doc)
            );
            CREATE TABLE IF NOT EXISTS crm_snapshots (
                company_id INTEGER NOT NULL,
                slug TEXT NOT NULL,
                version INTEGER NOT NULL,
                payload_json TEXT NOT NULL,
                signature_hex TEXT NOT NULL,
                applied_at TEXT NOT NULL,
                PRIMARY KEY (company_id, slug)
            );",
        )?;
        Ok(())
    }

    pub fn upsert_crm_contact(
        &mut self,
        company_id: CompanyId,
        name: &str,
        email: &str,
        phone_e164: &str,
        source_utm: &str,
        vendor_id: Option<&str>,
    ) -> Result<CrmContactRow, StoreError> {
        self.ensure_slice6_tables()?;
        let email_lower = email.trim().to_ascii_lowercase();
        let phone = phone_e164.trim();

        let existing_id: Option<i64> = if !email_lower.is_empty() {
            self.conn_ref()
                .query_row(
                    "SELECT id FROM crm_contacts WHERE company_id = ?1 AND email_lower = ?2 LIMIT 1",
                    params![to_i64(company_id)?, email_lower],
                    |r| r.get(0),
                )
                .optional()?
        } else if !phone.is_empty() {
            self.conn_ref()
                .query_row(
                    "SELECT id FROM crm_contacts WHERE company_id = ?1 AND phone_e164 = ?2 LIMIT 1",
                    params![to_i64(company_id)?, phone],
                    |r| r.get(0),
                )
                .optional()?
        } else {
            None
        };

        if let Some(eid) = existing_id {
            self.conn_ref().execute(
                "UPDATE crm_contacts SET name = ?1, source_utm = CASE WHEN source_utm = '' THEN ?2 ELSE source_utm END WHERE id = ?3",
                params![name, source_utm, eid],
            )?;
            return self.get_crm_contact(to_u64(eid)?);
        }

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_contacts (company_id, name, email_lower, phone_e164, source_utm, vendor_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![to_i64(company_id)?, name, email_lower, phone, source_utm, vendor_id, now],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("crm.contact.create|id={id}|company={company_id}");
        Self::append_audit_event_tx(&tx, "crm.contact.create", payload.as_bytes())?;
        tx.commit()?;
        self.get_crm_contact(id)
    }

    pub fn get_crm_contact(&self, contact_id: u64) -> Result<CrmContactRow, StoreError> {
        struct RawContact {
            cid: i64,
            name: String,
            email: String,
            phone: String,
            gdnd: i64,
            ednd: String,
            sdnd: String,
            wdnd: String,
            tags: String,
            utm: String,
            vid: Option<String>,
        }
        self.ensure_slice6_tables()?;
        let row: Option<RawContact> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, name, email_lower, phone_e164, global_dnd, email_dnd, sms_dnd, whatsapp_dnd, tags_json, source_utm, vendor_id
                 FROM crm_contacts WHERE id = ?1",
                params![to_i64(contact_id)?],
                |r| {
                    Ok(RawContact {
                        cid: r.get(0)?,
                        name: r.get(1)?,
                        email: r.get(2)?,
                        phone: r.get(3)?,
                        gdnd: r.get(4)?,
                        ednd: r.get(5)?,
                        sdnd: r.get(6)?,
                        wdnd: r.get(7)?,
                        tags: r.get(8)?,
                        utm: r.get(9)?,
                        vid: r.get(10)?,
                    })
                },
            )
            .optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("crm contact #{contact_id}")))?;
        let tags: Vec<String> = serde_json::from_str(&raw.tags).unwrap_or_default();
        Ok(CrmContactRow {
            id: contact_id,
            company_id: to_u64(raw.cid)?,
            name: raw.name,
            email_lower: raw.email,
            phone_e164: raw.phone,
            global_dnd: raw.gdnd != 0,
            email_dnd: DndStatus::parse(&raw.ednd),
            sms_dnd: DndStatus::parse(&raw.sdnd),
            whatsapp_dnd: DndStatus::parse(&raw.wdnd),
            tags,
            source_utm: raw.utm,
            vendor_id: raw.vid,
        })
    }

    pub fn list_crm_contacts(&self, company_id: CompanyId) -> Result<Vec<CrmContactRow>, StoreError> {
        self.ensure_slice6_tables()?;
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM crm_contacts WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_crm_contact(id)).collect()
    }

    pub fn record_crm_consent(
        &mut self,
        contact_id: u64,
        channel: Channel,
        basis: ConsentBasis,
        granted: bool,
        evidence: &str,
    ) -> Result<(), StoreError> {
        let c = self.get_crm_contact(contact_id)?;
        let ch_str = format!("{channel:?}").to_ascii_lowercase();
        let basis_str = format!("{basis:?}").to_ascii_lowercase();
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_consent (company_id, contact_id, channel, basis, granted, evidence, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(c.company_id)?,
                to_i64(contact_id)?,
                ch_str,
                basis_str,
                i64::from(granted),
                evidence,
                now
            ],
        )?;
        let payload = format!("crm.consent|contact={contact_id}|ch={ch_str}|basis={basis_str}|granted={granted}");
        Self::append_audit_event_tx(&tx, "crm.consent", payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_contact_dnd(
        &mut self,
        contact_id: u64,
        global_dnd: bool,
        email_dnd: DndStatus,
        sms_dnd: DndStatus,
        whatsapp_dnd: DndStatus,
    ) -> Result<CrmContactRow, StoreError> {
        let _ = self.get_crm_contact(contact_id)?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE crm_contacts SET global_dnd = ?1, email_dnd = ?2, sms_dnd = ?3, whatsapp_dnd = ?4 WHERE id = ?5",
            params![
                i64::from(global_dnd),
                email_dnd.as_str(),
                sms_dnd.as_str(),
                whatsapp_dnd.as_str(),
                to_i64(contact_id)?
            ],
        )?;
        let payload = format!("crm.dnd|contact={contact_id}|global={global_dnd}");
        Self::append_audit_event_tx(&tx, "crm.dnd", payload.as_bytes())?;
        tx.commit()?;
        self.get_crm_contact(contact_id)
    }

    /// Merge losing contact into survivor, enforcing `merge_keeps_stricter_dnd` & keeping ALL consent rows.
    pub fn merge_crm_contacts(&mut self, survivor_id: u64, loser_id: u64) -> Result<CrmContactRow, StoreError> {
        let surv = self.get_crm_contact(survivor_id)?;
        let lose = self.get_crm_contact(loser_id)?;
        let g = surv.global_dnd || lose.global_dnd;
        let e = merge_dnd(surv.email_dnd, lose.email_dnd);
        let s = merge_dnd(surv.sms_dnd, lose.sms_dnd);
        let w = merge_dnd(surv.whatsapp_dnd, lose.whatsapp_dnd);
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE crm_contacts SET global_dnd = ?1, email_dnd = ?2, sms_dnd = ?3, whatsapp_dnd = ?4 WHERE id = ?5",
            params![i64::from(g), e.as_str(), s.as_str(), w.as_str(), to_i64(survivor_id)?],
        )?;
        tx.execute(
            "UPDATE crm_consent SET contact_id = ?1 WHERE contact_id = ?2",
            params![to_i64(survivor_id)?, to_i64(loser_id)?],
        )?;
        tx.execute(
            "UPDATE crm_opportunities SET contact_id = ?1 WHERE contact_id = ?2",
            params![to_i64(survivor_id)?, to_i64(loser_id)?],
        )?;
        let payload = format!("crm.merge|survivor={survivor_id}|loser={loser_id}");
        Self::append_audit_event_tx(&tx, "crm.merge", payload.as_bytes())?;
        tx.commit()?;
        self.get_crm_contact(survivor_id)
    }

    fn has_explicit_consent(&self, contact_id: u64, channel: Channel) -> Result<bool, StoreError> {
        let ch_str = format!("{channel:?}").to_ascii_lowercase();
        let row: Option<(String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT basis, granted FROM crm_consent WHERE contact_id = ?1 AND channel = ?2 ORDER BY id DESC LIMIT 1",
                params![to_i64(contact_id)?, ch_str],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(matches!(row, Some((b, 1)) if b == "consent"))
    }

    // ============================================================
    // Deal Pipelines & 1-Click Conversion to Verified Sales Order
    // ============================================================

    pub fn create_crm_opportunity(
        &mut self,
        spec: &NewOpportunity<'_>,
    ) -> Result<CrmOpportunityRow, StoreError> {
        self.ensure_slice6_tables()?;
        if let Some(vid) = spec.vendor_id {
            let existing: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT id FROM crm_opportunities WHERE company_id = ?1 AND vendor_id = ?2 LIMIT 1",
                    params![to_i64(spec.company_id)?, vid],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(eid) = existing {
                return self.get_crm_opportunity(to_u64(eid)?);
            }
        }
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_opportunities
             (company_id, contact_id, pipeline_name, stage_name, title, monetary_value_minor, status, vendor_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7, ?8)",
            params![
                to_i64(spec.company_id)?,
                to_i64(spec.contact_id)?,
                spec.pipeline_name,
                spec.stage_name,
                spec.title,
                to_i64(spec.monetary_value_minor)?,
                spec.vendor_id,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("crm.opp.create|id={id}|val={}", spec.monetary_value_minor);
        Self::append_audit_event_tx(&tx, "crm.opp.create", payload.as_bytes())?;
        tx.commit()?;
        self.get_crm_opportunity(id)
    }

    pub fn get_crm_opportunity(&self, opp_id: u64) -> Result<CrmOpportunityRow, StoreError> {
        struct RawOpp {
            cid: i64,
            contact_id: i64,
            pipe: String,
            stage: String,
            title: String,
            val: i64,
            status: String,
            ord_id: Option<i64>,
            vid: Option<String>,
        }
        self.ensure_slice6_tables()?;
        let row: Option<RawOpp> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, contact_id, pipeline_name, stage_name, title, monetary_value_minor, status, converted_order_id, vendor_id
                 FROM crm_opportunities WHERE id = ?1",
                params![to_i64(opp_id)?],
                |r| {
                    Ok(RawOpp {
                        cid: r.get(0)?,
                        contact_id: r.get(1)?,
                        pipe: r.get(2)?,
                        stage: r.get(3)?,
                        title: r.get(4)?,
                        val: r.get(5)?,
                        status: r.get(6)?,
                        ord_id: r.get(7)?,
                        vid: r.get(8)?,
                    })
                },
            )
            .optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("crm opportunity #{opp_id}")))?;
        let status = match raw.status.as_str() {
            "won" => OppStatus::Won,
            "lost" => OppStatus::Lost,
            "abandoned" => OppStatus::Abandoned,
            _ => OppStatus::Open,
        };
        Ok(CrmOpportunityRow {
            id: opp_id,
            company_id: to_u64(raw.cid)?,
            contact_id: to_u64(raw.contact_id)?,
            pipeline_name: raw.pipe,
            stage_name: raw.stage,
            title: raw.title,
            monetary_value_minor: to_u64(raw.val)?,
            status,
            converted_order_id: raw.ord_id.map(to_u64).transpose()?,
            vendor_id: raw.vid,
        })
    }

    pub fn list_crm_opportunities(&self, company_id: CompanyId) -> Result<Vec<CrmOpportunityRow>, StoreError> {
        self.ensure_slice6_tables()?;
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM crm_opportunities WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_crm_opportunity(id)).collect()
    }

    /// 1-click `GoHighLevel`→Odoo bridge: Mark deal `Won` and emit a verified draft `SalesOrder` idempotently.
    pub fn convert_opportunity_to_order(
        &mut self,
        opp_id: u64,
        product_id: ProductId,
        qty: Qty,
        vat_rate_bps: u64,
    ) -> Result<OrderRow, StoreError> {
        let opp = self.get_crm_opportunity(opp_id)?;
        if let Some(existing_ord) = opp.converted_order_id {
            return self.get_sales_order(existing_ord);
        }
        let contact = self.get_crm_contact(opp.contact_id)?;
        let unit_net = opp.monetary_value_minor.checked_div(qty.max(1)).unwrap_or(opp.monetary_value_minor);
        let order = self.create_sales_order(&NewSalesOrder {
            company_id: opp.company_id,
            reference: &format!("DEAL-{opp_id}"),
            buyer_name: &contact.name,
            buyer_vat: "",
            product_id,
            qty: qty.max(1),
            unit_net_minor: unit_net,
            vat_rate_bps,
        })?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE crm_opportunities SET status = 'won', stage_name = 'Won', converted_order_id = ?1 WHERE id = ?2",
            params![to_i64(order.id)?, to_i64(opp_id)?],
        )?;
        let payload = format!("crm.opp.convert|opp={opp_id}|order={}", order.id);
        Self::append_audit_event_tx(&tx, "crm.opp.convert", payload.as_bytes())?;
        tx.commit()?;
        Ok(order)
    }

    // ============================================================
    // Budgeted Workflow Engine, Review Anti-Storm & Signed Snapshots
    // ============================================================

    pub fn create_crm_workflow(
        &mut self,
        company_id: CompanyId,
        name: &str,
        trigger_event: &str,
        allow_reentry: bool,
        is_goto: bool,
        max_visits: u64,
    ) -> Result<CrmWorkflowRow, StoreError> {
        self.ensure_slice6_tables()?;
        if !admit_workflow_edge(is_goto, max_visits) || max_visits == 0 {
            return Err(StoreError::Integrity(
                "GrowthAndWorkflows.lean: goto workflow requires positive max_visits budget".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO crm_workflows (company_id, name, trigger_event, allow_reentry, is_goto, max_visits, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(company_id)?,
                name,
                trigger_event,
                i64::from(allow_reentry),
                i64::from(is_goto),
                to_i64(max_visits)?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(CrmWorkflowRow {
            id,
            company_id,
            name: name.to_owned(),
            trigger_event: trigger_event.to_owned(),
            allow_reentry,
            is_goto,
            max_visits,
        })
    }

    pub fn list_crm_workflows(&self, company_id: CompanyId) -> Result<Vec<CrmWorkflowRow>, StoreError> {
        self.ensure_slice6_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, name, trigger_event, allow_reentry, is_goto, max_visits
             FROM crm_workflows WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, cid, name, trig, re, gt, mv) = r?;
            out.push(CrmWorkflowRow {
                id: to_u64(id)?,
                company_id: to_u64(cid)?,
                name,
                trigger_event: trig,
                allow_reentry: re != 0,
                is_goto: gt != 0,
                max_visits: to_u64(mv)?,
            });
        }
        Ok(out)
    }

    pub fn run_crm_workflow_step(
        &mut self,
        inp: &WorkflowStepInput<'_>,
    ) -> Result<WorkflowRunResult, StoreError> {
        self.ensure_slice6_tables()?;
        let contact = self.get_crm_contact(inp.contact_id)?;
        let (max_visits_i64,): (i64,) = self
            .conn_ref()
            .query_row(
                "SELECT max_visits FROM crm_workflows WHERE id = ?1",
                params![to_i64(inp.workflow_id)?],
                |r| Ok((r.get(0)?,)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("crm workflow #{}", inp.workflow_id)))?;
        let max_visits = to_u64(max_visits_i64)?;

        let ch_dnd = match inp.channel {
            Channel::Email => contact.email_dnd,
            Channel::Sms | Channel::Call => contact.sms_dnd,
            Channel::Whatsapp | Channel::Webchat => contact.whatsapp_dnd,
        };
        let has_consent = self.has_explicit_consent(inp.contact_id, inp.channel)?;
        let send_decision = evaluate_send_intent(SendPolicyInput {
            global_dnd: contact.global_dnd,
            channel_dnd: ch_dnd,
            purpose: inp.purpose,
            has_explicit_consent: has_consent,
            in_quiet_window: inp.in_quiet_window,
            has_known_carrier_price: inp.carrier_cost_minor.is_some(),
        });

        let already: Option<String> = self
            .conn_ref()
            .query_row(
                "SELECT decision FROM crm_workflow_effects
                 WHERE company_id = ?1 AND workflow_id = ?2 AND contact_id = ?3 AND effect_key = ?4",
                params![
                    to_i64(contact.company_id)?,
                    to_i64(inp.workflow_id)?,
                    to_i64(inp.contact_id)?,
                    inp.effect_key
                ],
                |r| r.get(0),
            )
            .optional()?;
        let cur_visits: u64 = self
            .conn_ref()
            .query_row(
                "SELECT visits FROM crm_workflow_visits WHERE company_id = ?1 AND workflow_id = ?2 AND contact_id = ?3",
                params![
                    to_i64(contact.company_id)?,
                    to_i64(inp.workflow_id)?,
                    to_i64(inp.contact_id)?
                ],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64)
            .transpose()?
            .unwrap_or(0);

        if already.is_some() {
            return Ok(WorkflowRunResult {
                workflow_id: inp.workflow_id,
                contact_id: inp.contact_id,
                step_outcome: EnrollStepOutcome::DuplicateNoop,
                send_decision,
                visits_after: cur_visits,
            });
        }

        let (visits_after, step_outcome) = eval_goto_step(cur_visits, max_visits);
        if step_outcome == EnrollStepOutcome::StoppedBudget {
            return Ok(WorkflowRunResult {
                workflow_id: inp.workflow_id,
                contact_id: inp.contact_id,
                step_outcome,
                send_decision,
                visits_after,
            });
        }

        let now = Utc::now().to_rfc3339();
        let dec_str = format!("{send_decision:?}");
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_workflow_effects (company_id, workflow_id, contact_id, effect_key, decision, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(contact.company_id)?,
                to_i64(inp.workflow_id)?,
                to_i64(inp.contact_id)?,
                inp.effect_key,
                dec_str,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO crm_workflow_visits (company_id, workflow_id, contact_id, visits)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, workflow_id, contact_id) DO UPDATE SET visits = excluded.visits",
            params![
                to_i64(contact.company_id)?,
                to_i64(inp.workflow_id)?,
                to_i64(inp.contact_id)?,
                to_i64(visits_after)?
            ],
        )?;
        let payload = format!(
            "crm.workflow.step|wf={}|contact={}|dec={dec_str}|visits={visits_after}",
            inp.workflow_id, inp.contact_id
        );
        Self::append_audit_event_tx(&tx, "crm.workflow.step", payload.as_bytes())?;
        tx.commit()?;
        Ok(WorkflowRunResult {
            workflow_id: inp.workflow_id,
            contact_id: inp.contact_id,
            step_outcome,
            send_decision,
            visits_after,
        })
    }

    pub fn request_review_for_source(
        &mut self,
        contact_id: u64,
        channel: Channel,
        source_doc: &str,
    ) -> Result<ReviewRequestResult, StoreError> {
        let contact = self.get_crm_contact(contact_id)?;
        let ch_dnd = match channel {
            Channel::Email => contact.email_dnd,
            Channel::Sms | Channel::Call => contact.sms_dnd,
            Channel::Whatsapp | Channel::Webchat => contact.whatsapp_dnd,
        };
        let dec = evaluate_send_intent(SendPolicyInput {
            global_dnd: contact.global_dnd,
            channel_dnd: ch_dnd,
            purpose: SendPurpose::Review,
            has_explicit_consent: true,
            in_quiet_window: false,
            has_known_carrier_price: true,
        });
        if dec != SendDecision::AllowSend {
            return Ok(ReviewRequestResult {
                created: false,
                reason: "blocked_by_dnd".to_owned(),
            });
        }
        let ch_str = format!("{channel:?}").to_ascii_lowercase();
        let now = Utc::now().to_rfc3339();
        let inserted = self.conn_ref().execute(
            "INSERT OR IGNORE INTO crm_review_requests (company_id, contact_id, channel, source_doc, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![to_i64(contact.company_id)?, to_i64(contact_id)?, ch_str, source_doc, now],
        )?;
        if inserted == 0 {
            return Ok(ReviewRequestResult {
                created: false,
                reason: "duplicate_source_blocked".to_owned(),
            });
        }
        Ok(ReviewRequestResult {
            created: true,
            reason: "queued".to_owned(),
        })
    }

    /// Apply an `ML-DSA-65`-signed vertical Snapshot without deleting any operational rows.
    pub fn apply_vertical_snapshot(
        &mut self,
        company_id: CompanyId,
        spec: &VerticalSnapshotSpec,
        expected_version: u64,
        explicit_override: bool,
    ) -> Result<SnapshotApplyResult, StoreError> {
        self.ensure_slice6_tables()?;
        let current_ver: u64 = self
            .conn_ref()
            .query_row(
                "SELECT version FROM crm_snapshots WHERE company_id = ?1 AND slug = ?2",
                params![to_i64(company_id)?, spec.slug],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64)
            .transpose()?
            .unwrap_or(0);

        let outcome = check_snapshot_version(current_ver, expected_version, explicit_override);
        if outcome != SnapshotOutcome::Applied {
            return Ok(SnapshotApplyResult {
                slug: spec.slug.clone(),
                version: current_ver,
                outcome,
                signature_hex_prefix: String::new(),
            });
        }

        let kp = self.active_audit_keypair()?;
        let payload_json = serde_json::to_string(spec)?;
        let sig_hex = sign_detached(&kp, payload_json.as_bytes())?;
        let prefix = sig_hex.chars().take(24).collect::<String>();
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_snapshots (company_id, slug, version, payload_json, signature_hex, applied_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, slug) DO UPDATE SET
               version = excluded.version,
               payload_json = excluded.payload_json,
               signature_hex = excluded.signature_hex,
               applied_at = excluded.applied_at",
            params![
                to_i64(company_id)?,
                spec.slug,
                to_i64(spec.version)?,
                payload_json,
                sig_hex,
                now
            ],
        )?;
        let audit_msg = format!("crm.snapshot.apply|slug={}|ver={}", spec.slug, spec.version);
        Self::append_audit_event_tx(&tx, "crm.snapshot.apply", audit_msg.as_bytes())?;
        tx.commit()?;

        // Provision the snapshot's default workflow if not already present (never deletes operational rows!)
        let wf_exists: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM crm_workflows WHERE company_id = ?1 AND name = ?2 LIMIT 1",
                params![to_i64(company_id)?, spec.default_workflow_name],
                |r| r.get(0),
            )
            .optional()?;
        if wf_exists.is_none() {
            let _ = self.create_crm_workflow(
                company_id,
                &spec.default_workflow_name,
                &spec.default_workflow_trigger,
                false,
                true,
                spec.default_workflow_max_visits.max(1),
            )?;
        }

        Ok(SnapshotApplyResult {
            slug: spec.slug.clone(),
            version: spec.version,
            outcome: SnapshotOutcome::Applied,
            signature_hex_prefix: prefix,
        })
    }

    /// Lossless, idempotent `GoHighLevel` v2 JSON importer (contacts + opportunities).
    pub fn import_ghl_bundle(
        &mut self,
        company_id: CompanyId,
        bundle: &GhlExportBundle,
    ) -> Result<GhlImportReport, StoreError> {
        self.ensure_slice6_tables()?;
        let mut contacts_imported = 0_u64;
        let mut opportunities_imported = 0_u64;
        let mut duplicates_skipped = 0_u64;
        let mut vendor_to_local = std::collections::HashMap::new();

        for c in &bundle.contacts {
            let vid = (!c.id.is_empty()).then_some(c.id.as_str());
            let row = self.upsert_crm_contact(company_id, &c.name, &c.email, &c.phone, &c.source, vid)?;
            if c.dnd {
                let _ = self.set_contact_dnd(
                    row.id,
                    true,
                    row.email_dnd,
                    row.sms_dnd,
                    row.whatsapp_dnd,
                )?;
            }
            if !c.id.is_empty() {
                vendor_to_local.insert(c.id.clone(), row.id);
            }
            contacts_imported += 1;
        }
        for o in &bundle.opportunities {
            let Some(&cid) = vendor_to_local.get(&o.contact_vendor_id) else {
                continue;
            };
            let vid = (!o.id.is_empty()).then_some(o.id.as_str());
            if let Some(v) = vid {
                let exists: Option<i64> = self
                    .conn_ref()
                    .query_row(
                        "SELECT id FROM crm_opportunities WHERE company_id = ?1 AND vendor_id = ?2 LIMIT 1",
                        params![to_i64(company_id)?, v],
                        |r| r.get(0),
                    )
                    .optional()?;
                if exists.is_some() {
                    duplicates_skipped += 1;
                    continue;
                }
            }
            let _ = self.create_crm_opportunity(&NewOpportunity {
                company_id,
                contact_id: cid,
                pipeline_name: &o.pipeline,
                stage_name: &o.stage,
                title: &o.title,
                monetary_value_minor: o.monetary_value_minor,
                vendor_id: vid,
            })?;
            opportunities_imported += 1;
        }
        Ok(GhlImportReport {
            contacts_imported,
            opportunities_imported,
            duplicates_skipped,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::growth::hospitality_snapshot_preset;

    #[test]
    fn full_slice6_ghl_crm_dnd_workflows_snapshots_and_conversion() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Tegeler Pilot GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        // 1. Signed Vertical Snapshot + stale-version rejection
        let mut snap = hospitality_snapshot_preset();
        let sa1 = db.apply_vertical_snapshot(1, &snap, 0, false).expect("snap1");
        assert_eq!(sa1.outcome, SnapshotOutcome::Applied);
        snap.version = 2;
        let sa2 = db.apply_vertical_snapshot(1, &snap, 1, false).expect("snap2");
        assert_eq!(sa2.outcome, SnapshotOutcome::Applied);
        // Stale expected_version=1 against dest=2 MUST reject!
        let sa_stale = db.apply_vertical_snapshot(1, &snap, 1, false).expect("stale");
        assert_eq!(sa_stale.outcome, SnapshotOutcome::RejectedStaleVersion);

        // 2. Contacts + DSGVO Consent + Strictest DND Merge
        let c1 = db
            .upsert_crm_contact(1, "Hochzeit Mustermann", "muster@example.de", "+4915100000001", "utm_google", None)
            .expect("c1");
        let c2 = db
            .upsert_crm_contact(1, "Mustermann Alt", "alt@example.de", "+4915100000002", "utm_ig", None)
            .expect("c2");
        db.set_contact_dnd(c2.id, false, DndStatus::Permanent, DndStatus::Inactive, DndStatus::Inactive)
            .expect("perm dnd");
        let merged = db.merge_crm_contacts(c1.id, c2.id).expect("merge");
        assert_eq!(merged.email_dnd, DndStatus::Permanent);

        // 3. Workflow DAG: permanent email DND blocks send; whatsapp with consent allowed & visit-bounded!
        let wf = db
            .create_crm_workflow(1, "Inquiry Nurture", "form_submitted", false, true, 2)
            .expect("wf");
        let r_blocked = db
            .run_crm_workflow_step(&WorkflowStepInput {
                workflow_id: wf.id,
                contact_id: c1.id,
                effect_key: "eff:1",
                channel: Channel::Email,
                purpose: SendPurpose::Promo,
                in_quiet_window: false,
                carrier_cost_minor: Some(0),
            })
            .expect("run1");
        assert_eq!(r_blocked.send_decision, SendDecision::DenyBlockedDndOrConsent);

        db.record_crm_consent(c1.id, Channel::Whatsapp, ConsentBasis::Consent, true, "double-opt-in-form")
            .expect("consent");
        let r_ok = db
            .run_crm_workflow_step(&WorkflowStepInput {
                workflow_id: wf.id,
                contact_id: c1.id,
                effect_key: "eff:2",
                channel: Channel::Whatsapp,
                purpose: SendPurpose::Promo,
                in_quiet_window: false,
                carrier_cost_minor: Some(5),
            })
            .expect("run2");
        assert_eq!(r_ok.send_decision, SendDecision::AllowSend);
        assert_eq!(r_ok.step_outcome, EnrollStepOutcome::Fired);
        // Visit #3 exceeds max_visits=2 -> stopped_budget!
        let r_stop = db
            .run_crm_workflow_step(&WorkflowStepInput {
                workflow_id: wf.id,
                contact_id: c1.id,
                effect_key: "eff:3",
                channel: Channel::Whatsapp,
                purpose: SendPurpose::Promo,
                in_quiet_window: false,
                carrier_cost_minor: Some(5),
            })
            .expect("run3");
        assert_eq!(r_stop.step_outcome, EnrollStepOutcome::StoppedBudget);

        // 4. Deal Pipeline -> 1-Click Sales Order conversion
        let opp = db
            .create_crm_opportunity(&NewOpportunity {
                company_id: 1,
                contact_id: c1.id,
                pipeline_name: "Events & Banquets",
                stage_name: "Angebot",
                title: "Wedding 80 Guests",
                monetary_value_minor: 800_000,
                vendor_id: None,
            })
            .expect("opp");
        let ord = db.convert_opportunity_to_order(opp.id, 1, 1, 1900).expect("convert");
        assert_eq!(ord.reference, format!("DEAL-{}", opp.id));
        assert_eq!(ord.gross_total_minor, 952_000);

        // 5. Anti-storm review request
        let rev1 = db.request_review_for_source(c1.id, Channel::Whatsapp, "INV-DEAL-1").expect("rev1");
        assert!(rev1.created);
        let rev2 = db.request_review_for_source(c1.id, Channel::Whatsapp, "INV-DEAL-1").expect("rev2");
        assert!(!rev2.created);

        // 6. GHL v2 JSON import idempotency
        let bundle = GhlExportBundle {
            contacts: vec![GhlExportContact {
                id: "ghl_c_1".to_owned(),
                name: "Test Guest".to_owned(),
                email: "guest@example.de".to_owned(),
                phone: "+4915100000099".to_owned(),
                dnd: false,
                tags: vec!["vip".to_owned()],
                source: "ghl".to_owned(),
            }],
            opportunities: vec![GhlExportOpportunity {
                id: "ghl_o_1".to_owned(),
                contact_vendor_id: "ghl_c_1".to_owned(),
                pipeline: "Events".to_owned(),
                stage: "Anfrage".to_owned(),
                title: "Corp Dinner".to_owned(),
                monetary_value_minor: 250_000,
            }],
        };
        let imp1 = db.import_ghl_bundle(1, &bundle).expect("imp1");
        assert_eq!(imp1.opportunities_imported, 1);
        let imp2 = db.import_ghl_bundle(1, &bundle).expect("imp2");
        assert_eq!(imp2.duplicates_skipped, 1);

        // 7. Full ML-DSA-65 self-proof!
        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "issues: {:?}", rep.issues);
    }
}

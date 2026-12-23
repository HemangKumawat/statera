//! Unified `transport_outbox` CAPI conversions (`ML-DSA-65` signed), ad spend, and posted-cash ROAS.

use chrono::Utc;
use rusqlite::{TransactionBehavior, params};
use statera_core::attribution::{
    AdDestination, CapiDecision, CapiInput, compute_roas_bps, evaluate_capi_dispatch,
};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::{hash_pii_email_sha256, hash_pii_phone_e164_sha256, sign_detached};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice7::{CapiDispatchRequest, CapiOutboxRow, CashRoasSummary};

impl StateraDb {
    /// Evaluate and enqueue a Post-Quantum (`ML-DSA-65`) signed, DSGVO-gated server-side
    /// conversion into the canonical `transport_outbox` (`channel = 'capi'`).
    pub fn queue_capi_conversion(
        &mut self,
        req: &CapiDispatchRequest,
    ) -> Result<CapiOutboxRow, StoreError> {
        let contact = self.get_crm_contact(req.contact_id)?;
        if contact.company_id != req.company_id {
            return Err(StoreError::Forbidden(format!(
                "contact #{} does not belong to company #{}",
                req.contact_id, req.company_id
            )));
        }
        // Check the LATEST consent decision per channel (append-only ledger: revocations append granted=0).
        let consent_count: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_consent c
             WHERE c.contact_id = ?1 AND c.basis = 'consent' AND c.granted = 1
               AND c.id = (SELECT MAX(c2.id) FROM crm_consent c2
                           WHERE c2.contact_id = c.contact_id AND c2.channel = c.channel)",
            params![to_i64(req.contact_id)?],
            |r| r.get(0),
        )?;
        let has_tracking_consent = consent_count > 0;

        let seen_count: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM transport_outbox
             WHERE company_id = ?1 AND channel = 'capi' AND destination = ?2
               AND event_id = ?3 AND decision = 'admitted'",
            params![
                to_i64(req.company_id)?,
                req.destination.as_str(),
                req.event_id.trim()
            ],
            |r| r.get(0),
        )?;
        let event_id_seen = seen_count > 0;

        let email_sha256 = hash_pii_email_sha256(&contact.email_lower);
        let phone_sha256 = hash_pii_phone_e164_sha256(&contact.phone_e164);
        let pii_hashed = !email_sha256.is_empty() || !phone_sha256.is_empty();

        let click_id = self
            .get_attribution(req.contact_id)?
            .map_or_else(String::new, |a| {
                let first_cid = a.first_touch.primary_click_id();
                if first_cid.is_empty() {
                    a.last_touch.primary_click_id()
                } else {
                    first_cid
                }
            });

        let payload_obj = serde_json::json!({
            "destination": req.destination.as_str(),
            "event_name": req.event_name,
            "event_id": req.event_id,
            "source_doc": req.source_doc,
            "value_minor": req.revenue_minor,
            "currency": "EUR",
            "user_data": {
                "em": email_sha256,
                "ph": phone_sha256,
                "click_id": click_id
            }
        });
        let payload_json = serde_json::to_string(&payload_obj)?;
        let signer = self.audit_signer()?;
        let sig_hex = sign_detached(&signer.keypair, payload_json.as_bytes())?;
        let pqc_signed = !sig_hex.is_empty();

        let decision = evaluate_capi_dispatch(CapiInput {
            has_tracking_consent,
            global_dnd: contact.global_dnd,
            pii_hashed,
            event_id_seen,
            requires_posted_revenue: req.requires_posted_revenue,
            source_posted: req.source_posted,
            revenue_minor: req.revenue_minor,
            pqc_signed,
        });

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO transport_outbox (
                company_id, contact_id, channel, destination, recipient, subject, body,
                event_name, event_id, source_doc, revenue_minor, email_sha256, phone_sha256,
                click_id, decision, payload_json, ml_dsa_sig_hex, mode, status, created_at
             ) VALUES (?1, ?2, 'capi', ?3, '', ?4, '', ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'capi', ?11, ?14)",
            params![
                to_i64(req.company_id)?,
                to_i64(req.contact_id)?,
                req.destination.as_str(),
                req.event_name.trim(),
                req.event_id.trim(),
                req.source_doc.trim(),
                to_i64(req.revenue_minor)?,
                email_sha256,
                phone_sha256,
                click_id,
                decision.as_str(),
                payload_json,
                sig_hex,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "crm.capi.outbox|id={id}|dest={}|event_id={}|decision={}",
            req.destination.as_str(),
            req.event_id.trim(),
            decision.as_str()
        );
        signer.append_tx_company(&tx, req.company_id, "crm.capi.outbox", audit.as_bytes())?;
        tx.commit()?;

        if decision == CapiDecision::Admitted {
            let dest = req.destination.as_str();
            let idem = format!("capi:{}:{dest}:{}", req.company_id, req.event_id.trim());
            self.enqueue_outbox_job(&crate::transports::NewOutboxJob {
                company_id: req.company_id,
                channel: dest,
                contact_id: Some(req.contact_id),
                thread_key: &format!("capi:{dest}:{}", req.event_id.trim()),
                destination: dest,
                subject: req.event_name.trim(),
                payload_json: &payload_json,
                idempotency_key: &idem,
                max_attempts: 4,
            })?;
        }

        Ok(CapiOutboxRow {
            id,
            company_id: req.company_id,
            contact_id: req.contact_id,
            destination: req.destination,
            event_name: req.event_name.trim().to_owned(),
            event_id: req.event_id.trim().to_owned(),
            source_doc: req.source_doc.trim().to_owned(),
            revenue_minor: req.revenue_minor,
            email_sha256,
            phone_sha256,
            click_id,
            decision,
            ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(),
            created_at: now,
        })
    }

    pub fn list_capi_outbox(
        &self,
        company_id: CompanyId,
        limit: u64,
    ) -> Result<Vec<CapiOutboxRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, COALESCE(contact_id, 0), destination, event_name, event_id, source_doc,
                    revenue_minor, email_sha256, phone_sha256, click_id, decision,
                    ml_dsa_sig_hex, created_at
             FROM transport_outbox
             WHERE company_id = ?1 AND channel = 'capi'
             ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(limit.max(1))?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, cid, dest, ev_name, ev_id, src_doc, rev, em_h, ph_h, click_token, dec_s, sig, created_at) = item?;
            let decision = match dec_s.as_str() {
                "admitted" => CapiDecision::Admitted,
                "deny_global_dnd" => CapiDecision::DenyGlobalDnd,
                "deny_unhashed_pii" => CapiDecision::DenyUnHashedPii,
                "deny_unverified_revenue" => CapiDecision::DenyUnverifiedRevenue,
                "deny_unsigned_pqc" => CapiDecision::DenyUnsignedPqc,
                "duplicate_noop" => CapiDecision::DuplicateNoop,
                _ => CapiDecision::DenyNoConsent,
            };
            out.push(CapiOutboxRow {
                id: to_u64(id)?,
                company_id,
                contact_id: to_u64(cid)?,
                destination: AdDestination::parse(&dest),
                event_name: ev_name,
                event_id: ev_id,
                source_doc: src_doc,
                revenue_minor: to_u64(rev)?,
                email_sha256: em_h,
                phone_sha256: ph_h,
                click_id: click_token,
                decision,
                ml_dsa_sig_prefix: sig.chars().take(24).collect(),
                created_at,
            });
        }
        Ok(out)
    }

    pub fn record_ad_spend(
        &mut self,
        company_id: CompanyId,
        platform: &str,
        campaign: &str,
        spend_minor: MinorUnits,
        period_ym: &str,
    ) -> Result<u64, StoreError> {
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_ad_spend (company_id, platform, campaign, spend_minor, period_ym, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                platform.trim(),
                campaign.trim(),
                to_i64(spend_minor)?,
                period_ym.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("crm.ad_spend|id={id}|platform={}|minor={spend_minor}", platform.trim());
        signer.append_tx_company(&tx, company_id, "crm.ad_spend", audit.as_bytes())?;
        tx.commit()?;
        Ok(id)
    }

    /// Compute true Posted-Cash ROAS by joining real invoiced Sales Orders + POS/TSE register sales against Ad Spend.
    pub fn compute_cash_roas_summary(
        &self,
        company_id: CompanyId,
    ) -> Result<CashRoasSummary, StoreError> {
        let orders = self.list_sales_orders(company_id)?;
        let posted_orders_revenue_minor: u64 = orders
            .iter()
            .filter(|o| o.invoiced)
            .map(|o| o.gross_total_minor)
            .fold(0_u64, u64::saturating_add);
        let pos_sessions = self.list_pos_sessions(company_id)?;
        let posted_pos_revenue_minor: u64 = pos_sessions
            .iter()
            .map(|p| p.cash_sales_minor.saturating_add(p.card_sales_minor))
            .fold(0_u64, u64::saturating_add);
        let total_posted_revenue_minor =
            posted_orders_revenue_minor.saturating_add(posted_pos_revenue_minor);

        let total_ad_spend_i64: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(spend_minor), 0) FROM crm_ad_spend WHERE company_id = ?1",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let total_ad_spend_minor = to_u64(total_ad_spend_i64)?;
        let cash_roas_bps = compute_roas_bps(total_posted_revenue_minor, total_ad_spend_minor);

        let capi_admitted_i64: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM transport_outbox
             WHERE company_id = ?1 AND channel = 'capi' AND decision = 'admitted'",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let capi_blocked_i64: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM transport_outbox
             WHERE company_id = ?1 AND channel = 'capi' AND decision != 'admitted'",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;

        Ok(CashRoasSummary {
            posted_orders_revenue_minor,
            posted_pos_revenue_minor,
            total_posted_revenue_minor,
            total_ad_spend_minor,
            cash_roas_bps,
            capi_admitted_count: to_u64(capi_admitted_i64)?,
            capi_blocked_count: to_u64(capi_blocked_i64)?,
        })
    }
}

//! Slice S2 store operations: `statera.thread/1` HMAC-verified webhooks, Human Approval Queue,
//! German `UStVA` monthly VAT return, `GoBD` Z3 export, and lossless Legacy ERP JSON importer.

mod fiscal;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::connectors::{ProposalStatus, ThreadWebhookEvent, WebhookOutcome};
use statera_core::idempotency::{ApplyOutcome, InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, PeriodId};
use statera_pqc::verify_hmac_sha256_hex;

use crate::db::{PostResult, StateraDb, StoreError, to_i64, to_u64};

pub fn current_period_id() -> PeriodId {
    let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
    let y = today.get(0..4).and_then(|s| s.parse::<u64>().ok()).unwrap_or(2026);
    let m = today.get(5..7).and_then(|s| s.parse::<u64>().ok()).unwrap_or(1);
    y * 100 + m
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalProposalRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub source_event_id: String,
    pub summary: String,
    pub status: ProposalStatus,
    pub draft_move: JournalMove,
    pub posted_move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadEventRow {
    pub event_id: String,
    pub source: String,
    pub event_type: String,
    pub actor_email: String,
    pub model: String,
    pub record_id: String,
    pub url: String,
    pub audit_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookIngestResult {
    pub outcome: WebhookOutcome,
    pub audit_seq: Option<u64>,
    pub created_proposal_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpPartnerRecord {
    pub name: String,
    #[serde(default)]
    pub vat: String,
    #[serde(default)]
    pub tax_number: String,
    #[serde(default)]
    pub peppol_id: String,
    #[serde(default)]
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpExportBundle {
    #[serde(default)]
    pub partners: Vec<ErpPartnerRecord>,
    #[serde(default)]
    pub moves: Vec<JournalMove>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErpImportReport {
    pub partners_imported: u64,
    pub moves_committed: u64,
    pub moves_duplicate: u64,
    pub verified_ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GobdExportReport {
    pub out_dir: String,
    pub moves_exported: u64,
    pub lines_exported: u64,
    pub audit_links_exported: u64,
}

impl StateraDb {
    pub fn ensure_slice2_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }

    /// Ingest a `statera.thread/1` webhook verified by HMAC-SHA256 (`aws-lc-rs`), deduplicated
    /// by `event.id`, anchored into the `ML-DSA-65` audit chain, and automatically drafting
    /// Paperless-ngx vendor bills into the human approval queue (never mutating live trial balance).
    pub fn ingest_thread_webhook(
        &mut self,
        raw_body: &[u8],
        signature_hex: &str,
        secret: &[u8],
        event: &ThreadWebhookEvent,
    ) -> Result<WebhookIngestResult, StoreError> {
        if !verify_hmac_sha256_hex(secret, raw_body, signature_hex) {
            return Ok(WebhookIngestResult {
                outcome: WebhookOutcome::RejectedBadHmac,
                audit_seq: None,
                created_proposal_id: None,
            });
        }

        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT audit_seq FROM thread_events WHERE event_id = ?1",
                params![event.id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Ok(WebhookIngestResult {
                outcome: WebhookOutcome::DuplicateNoop,
                audit_seq: None,
                created_proposal_id: None,
            });
        }

        let now = Utc::now().to_rfc3339();
        let payload_json = serde_json::to_string(event)?;
        let audit_seq = signer.append_tx(
            &tx,
            &format!("thread.{}", event.source),
            payload_json.as_bytes(),
        )?;
        tx.execute(
            "INSERT INTO thread_events
             (event_id, source, event_type, actor_email, model, record_id, url, payload_json, audit_seq, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                event.id,
                event.source,
                event.event_type,
                event.actor.email,
                event.thread.model,
                event.thread.id,
                event.url,
                payload_json,
                to_i64(audit_seq)?,
                now
            ],
        )?;

        let mut proposal_id = None;
        if event.source == "paperless"
            && let Some(net_minor) = event.data.get("net_minor").and_then(serde_json::Value::as_u64)
            && net_minor > 0
        {
            let company_id = event
                .data
                .get("company_id")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1);
            let rate_bps = event
                .data
                .get("rate_bps")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1900);
            crate::db::ledger::validate_de_vat_rate_bps(rate_bps)?;
            let supplier = event
                .data
                .get("supplier")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Supplier");
            let inv_ref = event
                .data
                .get("invoice_number")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&event.id);
            let period_id = event
                .data
                .get("period_id")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or_else(current_period_id);

            let sum = summarize_de_invoice(&[InvoiceLine {
                description: format!("{supplier} {inv_ref}"),
                net_minor,
                rate_bps,
            }]);
            let preset_s: String = tx
                .query_row("SELECT preset FROM companies WHERE id = ?1", params![to_i64(company_id)?], |r| r.get(0))
                .optional()?
                .unwrap_or_default();
            let ca = if Self::is_skr04_preset(&preset_s) {
                crate::db::ChartAccounts::SKR04
            } else {
                crate::db::ChartAccounts::SKR03
            };
            let is_ku: bool = tx
                .query_row("SELECT COALESCE(kleinunternehmer_active, 0) FROM company_legal_profiles WHERE company_id = ?1", params![to_i64(company_id)?], |r| r.get::<_, i64>(0))
                .optional()?
                .is_some_and(|v| v != 0);
            let mut lines = if is_ku {
                // § 19 Abs. 1 S. 4 UStG: Kleinunternehmer cannot claim input VAT (Vorsteuer); book gross to expense.
                vec![JournalLine {
                    company_id,
                    account_id: ca.cogs,
                    debit: sum.gross_total,
                    credit: 0,
                    label: format!("Vendor Bill {inv_ref} ({supplier}) § 19 UStG"),
                }]
            } else {
                let mut ls = vec![JournalLine {
                    company_id,
                    account_id: ca.cogs,
                    debit: net_minor,
                    credit: 0,
                    label: format!("Vendor Bill {inv_ref} ({supplier})"),
                }];
                if sum.vat_19 > 0 {
                    ls.push(JournalLine {
                        company_id,
                        account_id: ca.input_vat19,
                        debit: sum.vat_19,
                        credit: 0,
                        label: "Vorsteuer 19%".to_owned(),
                    });
                }
                if sum.vat_7 > 0 {
                    ls.push(JournalLine {
                        company_id,
                        account_id: ca.input_vat7,
                        debit: sum.vat_7,
                        credit: 0,
                        label: "Vorsteuer 7%".to_owned(),
                    });
                }
                ls
            };
            lines.push(JournalLine {
                company_id,
                account_id: ca.ap,
                debit: 0,
                credit: sum.gross_total,
                label: format!("AP {supplier} {inv_ref}"),
            });
            let draft = JournalMove {
                id: 0,
                company_id,
                period_id,
                state: MoveState::Draft,
                reference: inv_ref.to_owned(),
                lines,
            };
            let draft_json = serde_json::to_string(&draft)?;
            let summary = format!(
                "Paperless draft bill {inv_ref} from {supplier}: gross {}.{:02} EUR",
                sum.gross_total / 100,
                sum.gross_total % 100
            );
            tx.execute(
                "INSERT INTO approval_proposals
                 (company_id, source_event_id, summary, status, draft_move_json, created_at)
                 VALUES (?1, ?2, ?3, 'pending', ?4, ?5)",
                params![to_i64(company_id)?, event.id, summary, draft_json, now],
            )?;
            proposal_id = Some(to_u64(tx.last_insert_rowid())?);
        }

        tx.commit()?;
        Ok(WebhookIngestResult {
            outcome: WebhookOutcome::Ingested,
            audit_seq: Some(audit_seq),
            created_proposal_id: proposal_id,
        })
    }

    pub fn list_thread_events(&self) -> Result<Vec<ThreadEventRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT event_id, source, event_type, actor_email, model, record_id, url, audit_seq
             FROM thread_events ORDER BY audit_seq ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (event_id, source, event_type, actor_email, model, record_id, url, seq) = r?;
            out.push(ThreadEventRow {
                event_id,
                source,
                event_type,
                actor_email,
                model,
                record_id,
                url,
                audit_seq: to_u64(seq)?,
            });
        }
        Ok(out)
    }

    pub fn list_proposals(&self) -> Result<Vec<ApprovalProposalRow>, StoreError> {
        self.list_proposals_opt(None)
    }

    /// Company-scoped proposal listing (prevents cross-tenant reads in multi-entity workspaces).
    pub fn list_proposals_for_company(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<ApprovalProposalRow>, StoreError> {
        self.list_proposals_opt(Some(company_id))
    }

    fn list_proposals_opt(
        &self,
        company_filter: Option<CompanyId>,
    ) -> Result<Vec<ApprovalProposalRow>, StoreError> {
        let sql = if company_filter.is_some() {
            "SELECT id, company_id, source_event_id, summary, status, draft_move_json, posted_move_id
             FROM approval_proposals WHERE company_id = ?1 ORDER BY id ASC"
        } else {
            "SELECT id, company_id, source_event_id, summary, status, draft_move_json, posted_move_id
             FROM approval_proposals ORDER BY id ASC"
        };
        let mut stmt = self.conn_ref().prepare(sql)?;
        let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<_> {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        };
        let raw_rows: Vec<_> = if let Some(cid) = company_filter {
            stmt.query_map(params![to_i64(cid)?], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?
        };
        let mut out = Vec::new();
        for (id, cid, src, summary, status_s, draft_json, posted_id) in raw_rows {
            let status = match status_s.as_str() {
                "approved" => ProposalStatus::Approved,
                "rejected" => ProposalStatus::Rejected,
                _ => ProposalStatus::Pending,
            };
            out.push(ApprovalProposalRow {
                id: to_u64(id)?,
                company_id: to_u64(cid)?,
                source_event_id: src,
                summary,
                status,
                draft_move: serde_json::from_str(&draft_json)?,
                posted_move_id: posted_id.map(to_u64).transpose()?,
            });
        }
        Ok(out)
    }

    /// Company-scoped proposal approval (closes cross-tenant IDOR on bare `proposal_id`).
    pub fn approve_proposal_for_company(
        &mut self,
        company_id: CompanyId,
        proposal_id: u64,
    ) -> Result<PostResult, StoreError> {
        let owner: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT company_id FROM approval_proposals WHERE id = ?1",
                params![to_i64(proposal_id)?],
                |r| r.get(0),
            )
            .optional()?;
        match owner {
            Some(c) if to_u64(c)? == company_id => self.approve_proposal(proposal_id),
            _ => Err(StoreError::NotFound(format!("proposal #{proposal_id}"))),
        }
    }

    /// Human co-sign approval (`ApprovalAndUstva.lean::approval_is_idempotent`):
    /// posts the pending draft bill exactly once; re-approving returns `DuplicateNoop`.
    pub fn approve_proposal(&mut self, proposal_id: u64) -> Result<PostResult, StoreError> {
        let row: Option<(String, String, String, Option<i64>)> = self
            .conn_ref()
            .query_row(
                "SELECT source_event_id, status, draft_move_json, posted_move_id
                 FROM approval_proposals WHERE id = ?1",
                params![to_i64(proposal_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (src_event_id, status, draft_json, posted_id) =
            row.ok_or_else(|| StoreError::NotFound(format!("proposal #{proposal_id}")))?;
        if status == "approved" {
            return Ok(PostResult {
                outcome: ApplyOutcome::DuplicateNoop,
                move_id: posted_id.map(to_u64).transpose()?,
                audit_seq: None,
            });
        }
        let draft: JournalMove = serde_json::from_str(&draft_json)?;
        let idem_key = format!("proposal:{proposal_id}:{src_event_id}");
        self.run_atomic_tx("approve_proposal", |db| {
            let res = db.post_journal_move(&idem_key, &draft)?;
            if let Some(mid) = res.move_id {
                db.conn_ref().execute(
                    "UPDATE approval_proposals SET status = 'approved', posted_move_id = ?1 WHERE id = ?2",
                    params![to_i64(mid)?, to_i64(proposal_id)?],
                )?;
            }
            Ok(res)
        })
    }
}

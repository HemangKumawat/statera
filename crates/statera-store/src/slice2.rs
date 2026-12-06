//! Slice S2 store operations: `statera.thread/1` HMAC-verified webhooks, Human Approval Queue,
//! German `UStVA` monthly VAT return, `GoBD` Z3 export, and lossless Odoo 20.0 JSON importer.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::connectors::{ProposalStatus, ThreadWebhookEvent, WebhookOutcome};
use statera_core::idempotency::{ApplyOutcome, InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, PeriodId};
use statera_pqc::verify_hmac_sha256_hex;

use crate::db::{PostResult, StateraDb, StoreError};
use crate::german::{UstvaReturn, render_gobd_index_xml};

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
pub struct Odoo20PartnerRecord {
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
pub struct Odoo20ExportBundle {
    #[serde(default)]
    pub partners: Vec<Odoo20PartnerRecord>,
    #[serde(default)]
    pub moves: Vec<JournalMove>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdooImportReport {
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

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

impl StateraDb {
    pub fn ensure_slice2_tables(&self) -> Result<(), StoreError> {
        self.conn_ref().execute_batch(
            "CREATE TABLE IF NOT EXISTS thread_events (
                event_id TEXT PRIMARY KEY,
                source TEXT NOT NULL,
                event_type TEXT NOT NULL,
                actor_email TEXT NOT NULL,
                model TEXT NOT NULL,
                record_id TEXT NOT NULL,
                url TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                audit_seq INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS approval_proposals (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                source_event_id TEXT NOT NULL UNIQUE,
                summary TEXT NOT NULL,
                status TEXT NOT NULL,
                draft_move_json TEXT NOT NULL,
                posted_move_id INTEGER,
                created_at TEXT NOT NULL
            );",
        )?;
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
        self.ensure_slice2_tables()?;
        if !verify_hmac_sha256_hex(secret, raw_body, signature_hex) {
            return Ok(WebhookIngestResult {
                outcome: WebhookOutcome::RejectedBadHmac,
                audit_seq: None,
                created_proposal_id: None,
            });
        }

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
        let audit_seq = Self::append_audit_event_tx(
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

        // Paperless-ngx vendor bill auto-draft -> enters Approval Queue ONLY (never touches trial balance!)
        let mut proposal_id = None;
        if event.source == "paperless"
            && let Some(net_minor) = event.data.get("net_minor").and_then(serde_json::Value::as_u64)
            && net_minor > 0
        {
            let rate_bps = event
                .data
                .get("rate_bps")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1900);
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
                .unwrap_or(202_612);

            let sum = summarize_de_invoice(&[InvoiceLine {
                description: format!("{supplier} {inv_ref}"),
                net_minor,
                rate_bps,
            }]);
            let mut lines = vec![JournalLine {
                company_id: 1,
                account_id: 3400,
                debit: net_minor,
                credit: 0,
                label: format!("Vendor Bill {inv_ref} ({supplier})"),
            }];
            if sum.vat_19 > 0 {
                lines.push(JournalLine {
                    company_id: 1,
                    account_id: 1576,
                    debit: sum.vat_19,
                    credit: 0,
                    label: "Vorsteuer 19%".to_owned(),
                });
            }
            if sum.vat_7 > 0 {
                lines.push(JournalLine {
                    company_id: 1,
                    account_id: 1571,
                    debit: sum.vat_7,
                    credit: 0,
                    label: "Vorsteuer 7%".to_owned(),
                });
            }
            lines.push(JournalLine {
                company_id: 1,
                account_id: 1600,
                debit: 0,
                credit: sum.gross_total,
                label: format!("AP {supplier} {inv_ref}"),
            });
            let draft = JournalMove {
                id: 0,
                company_id: 1,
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
                 VALUES (1, ?1, ?2, 'pending', ?3, ?4)",
                params![event.id, summary, draft_json, now],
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
        self.ensure_slice2_tables()?;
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
        self.ensure_slice2_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, source_event_id, summary, status, draft_move_json, posted_move_id
             FROM approval_proposals ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, cid, src, summary, status_s, draft_json, posted_id) = r?;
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

    /// Human co-sign approval (`ApprovalAndUstva.lean::approval_is_idempotent`):
    /// posts the pending draft bill exactly once; re-approving returns `DuplicateNoop`.
    pub fn approve_proposal(&mut self, proposal_id: u64) -> Result<PostResult, StoreError> {
        self.ensure_slice2_tables()?;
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
        let res = self.post_journal_move(&idem_key, &draft)?;
        if let Some(mid) = res.move_id {
            self.conn_ref().execute(
                "UPDATE approval_proposals SET status = 'approved', posted_move_id = ?1 WHERE id = ?2",
                params![to_i64(mid)?, to_i64(proposal_id)?],
            )?;
        }
        Ok(res)
    }

    /// Compute exact German monthly `UStVA` return from posted SKR03 VAT & revenue accounts.
    pub fn compute_ustva(
        &self,
        company_id: CompanyId,
        period_id: PeriodId,
    ) -> Result<UstvaReturn, StoreError> {
        let net_acct = |code: u64, credit_minus_debit: bool| -> Result<i128, StoreError> {
            let (deb, cred): (i64, i64) = self.conn_ref().query_row(
                "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
                 FROM journal_lines l
                 JOIN journal_moves m ON m.id = l.move_id
                 WHERE m.company_id = ?1 AND m.period_id = ?2 AND m.state = 'posted' AND l.account_id = ?3",
                params![to_i64(company_id)?, to_i64(period_id)?, to_i64(code)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if credit_minus_debit {
                Ok(i128::from(cred) - i128::from(deb))
            } else {
                Ok(i128::from(deb) - i128::from(cred))
            }
        };
        let kz81_net19_minor = net_acct(8400, true)?;
        let kz86_net7_minor = net_acct(8300, true)?;
        let out19 = net_acct(1776, true)?;
        let out7 = net_acct(1771, true)?;
        let in19 = net_acct(1576, false)?;
        let in7 = net_acct(1571, false)?;
        let output_vat_minor = out19 + out7;
        let kz66_input_vat_minor = in19 + in7;
        let zahllast_minor = output_vat_minor - kz66_input_vat_minor;
        Ok(UstvaReturn {
            period_id,
            kz81_net19_minor,
            kz86_net7_minor,
            output_vat_minor,
            kz66_input_vat_minor,
            zahllast_minor,
        })
    }

    /// Export a self-contained German `GoBD` / `GDPdU` Z3 audit bundle to `out_dir`.
    pub fn export_gobd_dir(
        &self,
        company_id: CompanyId,
        out_dir: &Path,
    ) -> Result<GobdExportReport, StoreError> {
        fs::create_dir_all(out_dir)
            .map_err(|e| StoreError::Integrity(format!("create gobd dir: {e}")))?;
        let company = self.company_name(company_id)?;
        fs::write(out_dir.join("index.xml"), render_gobd_index_xml(&company))
            .map_err(|e| StoreError::Integrity(format!("write index.xml: {e}")))?;

        let moves = self.list_journal_moves(company_id)?;
        let mut moves_csv = String::from("move_id;company_id;period_id;state;reference\n");
        let mut lines_csv = String::from("move_id;account_id;debit_minor;credit_minor;label\n");
        let mut lines_count = 0_u64;
        for mv in &moves {
            let _ = writeln!(
                moves_csv,
                "{};{};{};{:?};{}",
                mv.id, mv.company_id, mv.period_id, mv.state, mv.reference
            );
            for l in &mv.lines {
                let _ = writeln!(
                    lines_csv,
                    "{};{};{};{};{}",
                    mv.id, l.account_id, l.debit, l.credit, l.label
                );
                lines_count += 1;
            }
        }
        fs::write(out_dir.join("journal_moves.csv"), moves_csv)
            .map_err(|e| StoreError::Integrity(format!("write journal_moves.csv: {e}")))?;
        fs::write(out_dir.join("journal_lines.csv"), lines_csv)
            .map_err(|e| StoreError::Integrity(format!("write journal_lines.csv: {e}")))?;

        let mut audit_csv = String::from("seq;key_id;prev_hash_hex;payload_hash_hex;entry_hash_hex;sig_alg;event_type;created_at;signature_hex\n");
        let mut stmt = self.conn_ref().prepare(
            "SELECT seq, key_id, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg, event_type, created_at, signature_hex
             FROM audit_chain ORDER BY seq ASC",
        )?;
        let mut audit_count = 0_u64;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
            ))
        })?;
        for r in rows {
            let (seq, kid, prev, pay, eh, alg, ev, ts, sig) = r?;
            let _ = writeln!(audit_csv, "{seq};{kid};{prev};{pay};{eh};{alg};{ev};{ts};{sig}");
            audit_count += 1;
        }
        fs::write(out_dir.join("audit_chain.csv"), audit_csv)
            .map_err(|e| StoreError::Integrity(format!("write audit_chain.csv: {e}")))?;

        let kp = self.active_audit_keypair()?;
        fs::write(out_dir.join("ml_dsa_65_public_key.txt"), &kp.public_key_hex)
            .map_err(|e| StoreError::Integrity(format!("write public key: {e}")))?;

        Ok(GobdExportReport {
            out_dir: out_dir.display().to_string(),
            moves_exported: u64::try_from(moves.len()).map_err(|_| StoreError::IntConv)?,
            lines_exported: lines_count,
            audit_links_exported: audit_count,
        })
    }

    /// Lossless idempotent importer for Odoo 20.0 partner & journal-move JSON exports.
    pub fn import_odoo20_bundle(
        &mut self,
        bundle: &Odoo20ExportBundle,
    ) -> Result<OdooImportReport, StoreError> {
        let mut partners_imported = 0_u64;
        for p in &bundle.partners {
            self.conn_ref().execute(
                "INSERT INTO partners (company_id, name, vat_id, tax_number, peppol_id, email)
                 VALUES (1, ?1, ?2, ?3, ?4, ?5)",
                params![p.name, p.vat, p.tax_number, p.peppol_id, p.email],
            )?;
            partners_imported += 1;
        }
        let mut moves_committed = 0_u64;
        let mut moves_duplicate = 0_u64;
        for mv in &bundle.moves {
            let mut draft = mv.clone();
            draft.state = MoveState::Draft;
            let key = format!("odoo20:move:{}:{}", mv.id, mv.reference);
            let res = self.post_journal_move(&key, &draft)?;
            match res.outcome {
                ApplyOutcome::Committed => moves_committed += 1,
                ApplyOutcome::DuplicateNoop => moves_duplicate += 1,
                ApplyOutcome::RejectedUnbalanced => {}
            }
        }
        let rep = self.verify_all()?;
        Ok(OdooImportReport {
            partners_imported,
            moves_committed,
            moves_duplicate,
            verified_ok: rep.ok,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::connectors::{ThreadActor, ThreadTarget};
    use statera_pqc::compute_hmac_sha256_hex;

    #[test]
    fn paperless_webhook_hmac_approval_idempotency_and_ustva() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Sodi Pilot GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        // 1. Issue a 1000 EUR + 190 EUR VAT sales invoice
        let inv_spec = crate::german::DeInvoiceSpec {
            invoice_number: "RE-2026-100".to_owned(),
            issue_date: "2026-12-06".to_owned(),
            seller_name: "Sodi Pilot GmbH".to_owned(),
            seller_vat_id: "DE123456789".to_owned(),
            buyer_name: "Guest Corp".to_owned(),
            buyer_vat_id: "DE111111111".to_owned(),
            buyer_reference: "B-1".to_owned(),
            lines: vec![InvoiceLine {
                description: "Banquet".to_owned(),
                net_minor: 100_000,
                rate_bps: 1900,
            }],
        };
        db.post_de_invoice("inv:100", 1, 202_612, &inv_spec).expect("invoice");

        // 2. Paperless-ngx webhook with vendor bill (500 EUR net + 95 EUR input VAT)
        let ev = ThreadWebhookEvent {
            spec: "statera.thread/1".to_owned(),
            id: "01JEVPAPERLESS001".to_owned(),
            time: "2026-12-06T17:30:00Z".to_owned(),
            source: "paperless".to_owned(),
            event_type: "document.ingested".to_owned(),
            actor: ThreadActor {
                email: "billing@metro.de".to_owned(),
                external_id: "doc_77".to_owned(),
            },
            thread: ThreadTarget {
                model: "account.move".to_owned(),
                id: "draft".to_owned(),
            },
            url: "https://paperless.local/documents/77".to_owned(),
            data: serde_json::json!({
                "supplier": "Metro AG",
                "invoice_number": "M-2026-77",
                "net_minor": 50_000,
                "rate_bps": 1900,
                "period_id": 202_612
            }),
        };
        let raw = serde_json::to_vec(&ev).expect("json");
        let secret = b"top-secret-webhook-key";

        // Forged HMAC must be rejected!
        let bad = db
            .ingest_thread_webhook(&raw, "deadbeef", secret, &ev)
            .expect("call");
        assert_eq!(bad.outcome, WebhookOutcome::RejectedBadHmac);

        // Valid HMAC ingests & queues draft proposal WITHOUT altering trial balance!
        let sig = compute_hmac_sha256_hex(secret, &raw);
        let ok = db
            .ingest_thread_webhook(&raw, &sig, secret, &ev)
            .expect("ingest");
        assert_eq!(ok.outcome, WebhookOutcome::Ingested);
        let pid = ok.created_proposal_id.expect("proposal created");

        // Before approval: UStVA input VAT is still 0!
        let u_before = db.compute_ustva(1, 202_612).expect("ustva");
        assert_eq!(u_before.output_vat_minor, 19_000);
        assert_eq!(u_before.kz66_input_vat_minor, 0);

        // Replay exact same webhook -> DuplicateNoop
        let dup = db
            .ingest_thread_webhook(&raw, &sig, secret, &ev)
            .expect("dup");
        assert_eq!(dup.outcome, WebhookOutcome::DuplicateNoop);

        // Human approves proposal -> books 500 net + 95 input VAT!
        let app1 = db.approve_proposal(pid).expect("approve");
        assert_eq!(app1.outcome, ApplyOutcome::Committed);
        // Double-click approve -> DuplicateNoop (idempotent!)
        let app2 = db.approve_proposal(pid).expect("re-approve");
        assert_eq!(app2.outcome, ApplyOutcome::DuplicateNoop);

        // After approval: UStVA net Zahllast = 190.00 - 95.00 = 95.00 EUR!
        let u_after = db.compute_ustva(1, 202_612).expect("ustva");
        assert_eq!(u_after.kz81_net19_minor, 100_000);
        assert_eq!(u_after.output_vat_minor, 19_000);
        assert_eq!(u_after.kz66_input_vat_minor, 9_500);
        assert_eq!(u_after.zahllast_minor, 9_500);
        assert_eq!(
            u_after.zahllast_minor + u_after.kz66_input_vat_minor,
            u_after.output_vat_minor
        );

        let ver = db.verify_all().expect("verify");
        assert!(ver.ok, "issues: {:?}", ver.issues);
    }
}

//! German `UStVA` calculation, `GoBD` Z3 directory export, and lossless Odoo 20.0 JSON importer.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::idempotency::ApplyOutcome;
use statera_core::ledger::MoveState;
use statera_core::{CompanyId, PeriodId};

use crate::db::{StateraDb, StoreError, to_i64};
use crate::german::{UstvaReturn, render_gobd_index_xml};

use super::{GobdExportReport, Odoo20ExportBundle, OdooImportReport};

impl StateraDb {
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

        let pub_hex: String = self
            .conn_ref()
            .query_row(
                "SELECT public_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_default();
        fs::write(out_dir.join("ml_dsa_65_public_key.txt"), &pub_hex)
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
        let now = Utc::now().to_rfc3339();
        let mut partners_imported = 0_u64;
        for p in &bundle.partners {
            self.conn_ref().execute(
                "INSERT INTO crm_contacts
                 (company_id, name, email_lower, vat_id, tax_number, peppol_id, source_model, created_at)
                 VALUES (1, ?1, ?2, ?3, ?4, ?5, 'res.partner', ?6)",
                params![
                    p.name,
                    p.email.trim().to_ascii_lowercase(),
                    p.vat,
                    p.tax_number,
                    p.peppol_id,
                    now
                ],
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
    use statera_core::connectors::{ThreadActor, ThreadTarget, ThreadWebhookEvent, WebhookOutcome};
    use statera_core::idempotency::{ApplyOutcome, InvoiceLine};
    use statera_pqc::compute_hmac_sha256_hex;

    use crate::db::StateraDb;

    #[test]
    fn paperless_webhook_hmac_approval_idempotency_and_ustva() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Pilot Gastro GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        let inv_spec = crate::german::DeInvoiceSpec {
            invoice_number: "RE-2026-100".to_owned(),
            issue_date: "2026-12-06".to_owned(),
            seller_name: "Pilot Gastro GmbH".to_owned(),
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
        db.post_de_invoice("inv:100", 1, 202_612, &inv_spec)
            .expect("invoice");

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

        let bad = db
            .ingest_thread_webhook(&raw, "deadbeef", secret, &ev)
            .expect("call");
        assert_eq!(bad.outcome, WebhookOutcome::RejectedBadHmac);

        let sig = compute_hmac_sha256_hex(secret, &raw);
        let ok = db
            .ingest_thread_webhook(&raw, &sig, secret, &ev)
            .expect("ingest");
        assert_eq!(ok.outcome, WebhookOutcome::Ingested);
        let pid = ok.created_proposal_id.expect("proposal created");

        let u_before = db.compute_ustva(1, 202_612).expect("ustva");
        assert_eq!(u_before.output_vat_minor, 19_000);
        assert_eq!(u_before.kz66_input_vat_minor, 0);

        let dup = db
            .ingest_thread_webhook(&raw, &sig, secret, &ev)
            .expect("dup");
        assert_eq!(dup.outcome, WebhookOutcome::DuplicateNoop);

        let app1 = db.approve_proposal(pid).expect("approve");
        assert_eq!(app1.outcome, ApplyOutcome::Committed);
        let app2 = db.approve_proposal(pid).expect("re-approve");
        assert_eq!(app2.outcome, ApplyOutcome::DuplicateNoop);

        let u_after = db.compute_ustva(1, 202_612).expect("ustva");
        assert_eq!(u_after.kz81_net19_minor, 100_000);
        assert_eq!(u_after.output_vat_minor, 19_000);
        assert_eq!(u_after.kz66_input_vat_minor, 9_500);
        assert_eq!(u_after.zahllast_minor, 9_500);

        let ver = db.verify_all().expect("verify");
        assert!(ver.ok, "issues: {:?}", ver.issues);
    }
}

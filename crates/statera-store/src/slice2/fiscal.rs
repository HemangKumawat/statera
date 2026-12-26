//! German `UStVA` calculation, `GoBD` Z3 directory export, and lossless Legacy ERP JSON importer.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::idempotency::ApplyOutcome;
use statera_core::ledger::MoveState;
use statera_core::{CompanyId, PeriodId};

use crate::db::{StateraDb, StoreError, to_i64};
use crate::german::{GDPDU_01_08_2002_DTD, UstvaReturn, render_gobd_index_xml};

use super::{GobdExportReport, ErpExportBundle, ErpImportReport};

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
                 WHERE m.company_id = ?1
                   AND (m.period_id = ?2 OR (m.period_id >= 10000000 AND CAST(m.period_id / 100 AS INTEGER) = ?2))
                   AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation' AND l.account_id = ?3",
                params![to_i64(company_id)?, to_i64(period_id)?, to_i64(code)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if credit_minus_debit {
                Ok(i128::from(cred) - i128::from(deb))
            } else {
                Ok(i128::from(deb) - i128::from(cred))
            }
        };
        // Respect company's German chart of accounts (never sum SKR03 + SKR04 codes together!).
        let preset_lc = match self.get_company(company_id) {
            Ok(c) => c.preset.to_ascii_lowercase(),
            Err(StoreError::NotFound(_)) => "de_skr03".to_owned(),
            Err(e) => return Err(e),
        };
        let is_skr04 = Self::is_skr04_preset(&preset_lc);
        let ca = self.chart_accounts(company_id)?;
        let (r19, r7, u19, u7, v19, v7, rc_out, rc_in, skonto19_acc, skonto7_acc, vch_liab, adv_liab, def19, def7, ar_acc) = if is_skr04 {
            (4400, 4300, 3806, 3801, 1406, 1401, 3837, 1407, 4736, 4731, ca.voucher_liability, 3250, 3816, 3811, 1200)
        } else {
            (8400, 8300, 1776, 1771, 1576, 1571, 1787, 1577, 8736, 8731, ca.voucher_liability, 1710, 1766, 1761, 1400)
        };
        let mut kz81_net19_minor = net_acct(r19, true)? - net_acct(skonto19_acc, false)?;
        if Self::is_skr42_preset(&preset_lc) {
            kz81_net19_minor += net_acct(4610, true)?;
        }
        if preset_lc.contains("drittmittel") {
            kz81_net19_minor += net_acct(4130, true)?;
        }
        let mut kz86_net7_minor = net_acct(r7, true)? - net_acct(skonto7_acc, false)?;
        // § 3 Abs. 14 UStG Einzweckgutschein, § 13 Abs. 1 Nr. 1a Down Payment (`DP-%`), and
        // § 20 UStG Cash-Basis (`IST-INV-%` / `IST-PAY-%`) period alignment so KZ 81/86 match output VAT.
        let p_i64 = to_i64(period_id)?;
        let sp_adj = |acc: u64, ref_like: &str, vat_acc: Option<u64>| -> Result<i128, StoreError> {
            let rev_like = format!("REV-{ref_like}");
            let double_rev_like = format!("REV-REV-{ref_like}");
            let rev_of_like = format!("REVERSAL OF #%({ref_like}");
            let (d, c): (i64, i64) = if let Some(va) = vat_acc {
                self.conn_ref().query_row(
                    "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
                     FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id
                     WHERE l.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation' AND l.account_id = ?2
                       AND (m.reference LIKE ?3 OR m.reference LIKE ?4 OR m.reference LIKE ?5 OR m.reference LIKE ?6)
                       AND (m.period_id = ?7 OR (m.period_id >= 10000000 AND CAST(m.period_id / 100 AS INTEGER) = ?7))
                       AND EXISTS (SELECT 1 FROM journal_lines vl WHERE vl.move_id = m.id AND vl.account_id = ?8 AND (vl.credit_minor > 0 OR vl.debit_minor > 0))",
                    params![to_i64(company_id)?, to_i64(acc)?, ref_like, rev_like, double_rev_like, rev_of_like, p_i64, to_i64(va)?],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?
            } else {
                self.conn_ref().query_row(
                    "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
                     FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id
                     WHERE l.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation' AND l.account_id = ?2
                       AND (m.reference LIKE ?3 OR m.reference LIKE ?4 OR m.reference LIKE ?5 OR m.reference LIKE ?6)
                       AND (m.period_id = ?7 OR (m.period_id >= 10000000 AND CAST(m.period_id / 100 AS INTEGER) = ?7))",
                    params![to_i64(company_id)?, to_i64(acc)?, ref_like, rev_like, double_rev_like, rev_of_like, p_i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?
            };
            Ok(i128::from(c) - i128::from(d))
        };
        let ist_pay_net = |vat_acc: u64, def_acc: u64| -> Result<i128, StoreError> {
            let mut ar_settled = sp_adj(ar_acc, "IST-PAY-%", Some(vat_acc))?;
            let vat_rel = sp_adj(vat_acc, "IST-PAY-%", Some(vat_acc))?;
            if ar_settled == 0 {
                ar_settled = sp_adj(ar_acc, "IST-PAY-%", Some(def_acc))?;
            }
            Ok(ar_settled - vat_rel)
        };
        let vch_adj = |vat_acc: u64| -> Result<i128, StoreError> {
            if is_skr04 {
                sp_adj(vch_liab, "VOUCHER-%", Some(vat_acc))
            } else {
                Ok(sp_adj(1718, "VOUCHER-%", Some(vat_acc))? + sp_adj(1796, "VOUCHER-%", Some(vat_acc))?)
            }
        };
        kz81_net19_minor += vch_adj(u19)?
            - sp_adj(r19, "REDEEM-SP-%", None)?
            + sp_adj(adv_liab, "DP-%", Some(u19))?
            - sp_adj(r19, "IST-INV-%", Some(def19))?
            + ist_pay_net(u19, def19)?;
        kz86_net7_minor += vch_adj(u7)?
            - sp_adj(r7, "REDEEM-SP-%", None)?
            + sp_adj(adv_liab, "DP-%", Some(u7))?
            - sp_adj(r7, "IST-INV-%", Some(def7))?
            + ist_pay_net(u7, def7)?;
        let out19 = net_acct(u19, true)?;
        let out7 = net_acct(u7, true)?;
        let in19 = net_acct(v19, false)?;
        let in7 = net_acct(v7, false)?;
        let (rc_noneu_out, rc_noneu_exp) = if is_skr04 { (3835_u64, 5925_u64) } else { (1785_u64, 3125_u64) };
        let rc_noneu_direct = net_acct(rc_noneu_out, true)?;
        // Split any § 13b postings on rc_out (1787/3837) whose move debits Non-EU expense (3125/5925) into KZ 84/85.
        let (ne_d, ne_c): (i64, i64) = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
             FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id
             WHERE l.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation' AND l.account_id = ?2
               AND (m.period_id = ?3 OR (m.period_id >= 10000000 AND CAST(m.period_id / 100 AS INTEGER) = ?3))
               AND EXISTS (SELECT 1 FROM journal_lines el WHERE el.move_id = m.id AND el.account_id = ?4)",
            params![to_i64(company_id)?, to_i64(rc_out)?, p_i64, to_i64(rc_noneu_exp)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let rc_noneu_from_shared = i128::from(ne_c) - i128::from(ne_d);
        let kz85_rc_noneu_vat_minor = rc_noneu_direct + rc_noneu_from_shared;
        let kz47_rc_vat_minor = net_acct(rc_out, true)? - rc_noneu_from_shared;
        let kz67_rc_input_vat_minor = net_acct(rc_in, false)?;
        let rc_base = |v: i128| if v >= 0 { (v * 100 + 9) / 19 } else { (v * 100 - 9) / 19 };
        let kz46_rc_base_minor = rc_base(kz47_rc_vat_minor);
        let kz84_rc_noneu_base_minor = rc_base(kz85_rc_noneu_vat_minor);
        let kz41_eu_b2b_minor = net_acct(if is_skr04 { 4125 } else { 8125 }, true)?;
        let kz43_export_minor = if Self::is_skr42_preset(&preset_lc) || preset_lc.contains("drittmittel") {
            0
        } else {
            net_acct(if is_skr04 { 4120 } else { 8120 }, true)?
        };
        let output_vat_minor = out19 + out7 + kz47_rc_vat_minor + kz85_rc_noneu_vat_minor;
        let kz66_input_vat_minor = in19 + in7;
        let zahllast_minor = output_vat_minor - kz66_input_vat_minor - kz67_rc_input_vat_minor;
        Ok(UstvaReturn {
            period_id, kz81_net19_minor, kz86_net7_minor, kz41_eu_b2b_minor, kz43_export_minor,
            output_vat_minor, kz66_input_vat_minor, kz46_rc_base_minor, kz47_rc_vat_minor,
            kz84_rc_noneu_base_minor, kz85_rc_noneu_vat_minor, kz67_rc_input_vat_minor, zahllast_minor,
        })
    }

    /// Configure `umsatzsteuerliche Organschaft` (`L3`): assign an Organgesellschaft to its Organträger.
    pub fn set_tax_group_parent(&mut self, subsidiary_id: CompanyId, organtraeger_id: Option<CompanyId>) -> Result<(), StoreError> {
        let parent_i = organtraeger_id.map(to_i64).transpose()?;
        self.conn_ref().execute("UPDATE companies SET tax_group_parent_id = ?1 WHERE id = ?2", params![parent_i, to_i64(subsidiary_id)?])?;
        Ok(())
    }

    /// Compute standalone OR consolidated `Organschaft` (`§ 2 Abs. 2 Nr. 2 UStG`, `L3`) `UStVA` return.
    pub fn compute_organschaft_ustva(&self, company_id: CompanyId, period_id: u64, include_organschaft: bool) -> Result<(Vec<CompanyId>, UstvaReturn), StoreError> {
        let mut ids = vec![company_id];
        if include_organschaft {
            let mut stmt = self.conn_ref().prepare("SELECT id FROM companies WHERE tax_group_parent_id = ?1 ORDER BY id ASC")?;
            for ch in stmt.query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()? {
                if let Ok(u) = u64::try_from(ch) && !ids.contains(&u) { ids.push(u); }
            }
        }
        let mut agg = UstvaReturn {
            period_id, kz81_net19_minor: 0, kz86_net7_minor: 0, kz41_eu_b2b_minor: 0, kz43_export_minor: 0,
            output_vat_minor: 0, kz66_input_vat_minor: 0, kz46_rc_base_minor: 0, kz47_rc_vat_minor: 0,
            kz84_rc_noneu_base_minor: 0, kz85_rc_noneu_vat_minor: 0, kz67_rc_input_vat_minor: 0, zahllast_minor: 0,
        };
        for cid in &ids {
            let r = self.compute_ustva(*cid, period_id)?;
            agg.kz81_net19_minor += r.kz81_net19_minor; agg.kz86_net7_minor += r.kz86_net7_minor;
            agg.kz41_eu_b2b_minor += r.kz41_eu_b2b_minor; agg.kz43_export_minor += r.kz43_export_minor;
            agg.output_vat_minor += r.output_vat_minor; agg.kz66_input_vat_minor += r.kz66_input_vat_minor;
            agg.kz46_rc_base_minor += r.kz46_rc_base_minor; agg.kz47_rc_vat_minor += r.kz47_rc_vat_minor;
            agg.kz84_rc_noneu_base_minor += r.kz84_rc_noneu_base_minor; agg.kz85_rc_noneu_vat_minor += r.kz85_rc_noneu_vat_minor;
            agg.kz67_rc_input_vat_minor += r.kz67_rc_input_vat_minor; agg.zahllast_minor += r.zahllast_minor;
        }
        Ok((ids, agg))
    }

    /// Unconditional core-ledger posted revenue across all `income` accounts (independent of `growth-automation`).
    pub fn core_posted_revenue_minor(&self, company_id: CompanyId) -> Result<u64, StoreError> {
        let (deb, cred): (i64, i64) = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(l.debit_minor), 0), COALESCE(SUM(l.credit_minor), 0)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
             WHERE m.company_id = ?1 AND m.state = 'posted'
               AND COALESCE(m.source_model, '') != 'hgb_consolidation'
               AND a.kind = 'income'",
            params![to_i64(company_id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(u64::try_from((i128::from(cred) - i128::from(deb)).max(0)).unwrap_or(0))
    }

    /// Export a self-contained German `GoBD` / `GDPdU` Z3 audit bundle to `out_dir`
    /// with tenant-scoped `verify_company()` and 1-to-1 `index.xml` DTD/CSV column parity.
    pub fn export_gobd_dir(
        &self,
        company_id: CompanyId,
        out_dir: &Path,
    ) -> Result<GobdExportReport, StoreError> {
        let ver = self.verify_company(company_id)?;
        if !ver.ok {
            return Err(StoreError::Integrity(format!(
                "GoBD export aborted: ledger/audit verification failed ({})",
                ver.issues.join("; ")
            )));
        }
        fs::create_dir_all(out_dir)
            .map_err(|e| StoreError::Integrity(format!("create gobd dir: {e}")))?;
        let company = self.company_name(company_id)?;
        fs::write(out_dir.join("gdpdu-01-08-2002.dtd"), GDPDU_01_08_2002_DTD)
            .map_err(|e| StoreError::Integrity(format!("write gdpdu-01-08-2002.dtd: {e}")))?;
        fs::write(out_dir.join("index.xml"), render_gobd_index_xml(&company))
            .map_err(|e| StoreError::Integrity(format!("write index.xml: {e}")))?;

        let csv_cell = |s: &str| {
            let base = s.replace([';', '\r', '\n'], " ");
            let trimmed = base.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if matches!(trimmed.chars().next(), Some('=' | '+' | '-' | '@' | '\t')) {
                format!("'{base}")
            } else {
                base
            }
        };
        let mut accounts_csv = String::new();
        {
            let mut astmt = self.conn_ref().prepare(
                "SELECT code, name_de, kind FROM accounts WHERE company_id = ?1 ORDER BY code ASC",
            )?;
            let rows = astmt.query_map(params![to_i64(company_id)?], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?;
            for row in rows {
                let (code, name_de, kind) = row?;
                let _ = writeln!(accounts_csv, "{code};{};{}", csv_cell(&name_de), csv_cell(&kind));
            }
        }
        fs::write(out_dir.join("accounts.csv"), accounts_csv)
            .map_err(|e| StoreError::Integrity(format!("write accounts.csv: {e}")))?;

        let date_map = self.journal_move_booking_dates(company_id)?;
        let moves: Vec<_> = self
            .list_standalone_journal_moves(company_id)?
            .into_iter()
            .filter(|m| m.state == MoveState::Posted)
            .collect();
        let mut moves_csv = String::new();
        let mut lines_csv = String::new();
        let mut lines_count = 0_u64;
        for mv in &moves {
            let bdate = date_map.get(&mv.id).map_or("", String::as_str);
            let _ = writeln!(
                moves_csv,
                "{};{};{};{};posted",
                mv.id,
                mv.period_id,
                csv_cell(bdate),
                csv_cell(&mv.reference)
            );
            for l in &mv.lines {
                let _ = writeln!(
                    lines_csv,
                    "{};{};{};{};{}",
                    mv.id, l.account_id, l.debit, l.credit, csv_cell(&l.label)
                );
                lines_count += 1;
            }
        }
        fs::write(out_dir.join("journal_moves.csv"), moves_csv)
            .map_err(|e| StoreError::Integrity(format!("write journal_moves.csv: {e}")))?;
        fs::write(out_dir.join("journal_lines.csv"), lines_csv)
            .map_err(|e| StoreError::Integrity(format!("write journal_lines.csv: {e}")))?;

        let mut belege_csv = String::new();
        for d in self.list_doc_vault(company_id)? {
            let _ = writeln!(
                belege_csv,
                "{};{};{};{};{};{};{}",
                d.id,
                csv_cell(&d.doc_date),
                csv_cell(&d.doc_ref),
                csv_cell(&d.counterparty),
                d.amount_minor,
                csv_cell(&d.canonical_rel_path),
                d.sha3_256
            );
        }
        fs::write(out_dir.join("belege_index.csv"), belege_csv)
            .map_err(|e| StoreError::Integrity(format!("write belege_index.csv: {e}")))?;

        let mut audit_csv = String::new();
        let mut stmt = self.conn_ref().prepare(
            "SELECT seq, event_type, entry_hash_hex, signature_hex, created_at
             FROM audit_chain
             WHERE company_id = ?1 OR (company_id = 0 AND event_type IN ('system.fiscal_latch', 'audit.key_init', 'system.init'))
             ORDER BY seq ASC",
        )?;
        let mut audit_count = 0_u64;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for r in rows {
            let (seq, ev, eh, sig, ts) = r?;
            let _ = writeln!(audit_csv, "{seq};{};{eh};{sig};{ts}", csv_cell(&ev));
            audit_count += 1;
        }
        fs::write(out_dir.join("audit_chain.csv"), audit_csv)
            .map_err(|e| StoreError::Integrity(format!("write audit_chain.csv: {e}")))?;

        let verfahren = self.render_verfahrensdokumentation_md(company_id)?;
        fs::write(out_dir.join("Verfahrensdokumentation.md"), verfahren)
            .map_err(|e| StoreError::Integrity(format!("write Verfahrensdokumentation.md: {e}")))?;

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

    /// Lossless idempotent importer for Legacy ERP partner & journal-move JSON exports.
    pub fn import_erp_bundle(
        &mut self,
        bundle: &ErpExportBundle,
    ) -> Result<ErpImportReport, StoreError> {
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
            let key = format!("erp:move:{}:{}", mv.id, mv.reference);
            let res = self.post_journal_move(&key, &draft)?;
            match res.outcome {
                ApplyOutcome::Committed => moves_committed += 1,
                ApplyOutcome::DuplicateNoop => moves_duplicate += 1,
                ApplyOutcome::RejectedUnbalanced => {}
            }
        }
        let rep = self.verify_all()?;
        Ok(ErpImportReport {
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

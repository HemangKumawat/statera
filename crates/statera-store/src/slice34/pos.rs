//! POS sessions, BSI TSE receipt booking, Z-report GL posting (company-scoped), `DSFinV-K`
//! export, unified passkey registration, and scoped bearer tokens.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::idempotency::ApplyOutcome;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::pos::{
    PaymentMethod, PosOutcome, PosReceiptInput, PosSession, SessionState, TseProviderKind,
    TseStamp, close_session, expected_drawer_cash, record_sale, total_session_sales,
};
use statera_core::{CompanyId, MinorUnits, PeriodId};

use crate::db::{PostResult, StateraDb, StoreError, to_i64, to_u64};

use super::{DsfinvkExportReport, PosCloseResult};

impl StateraDb {
    pub fn open_pos_session(
        &mut self,
        company_id: CompanyId,
        opening_cash_minor: MinorUnits,
    ) -> Result<PosSession, StoreError> {
        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let tx = self.conn_mut().savepoint()?;
        tx.execute(
            "INSERT INTO pos_sessions (company_id, state, opening_cash_minor, opened_at)
             VALUES (?1, 'opened', ?2, ?3)",
            params![to_i64(company_id)?, to_i64(opening_cash_minor)?, now],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("pos.open|company={company_id}|id={id}|opening_cash={opening_cash_minor}");
        signer.append_tx(&tx, "pos.open", payload.as_bytes())?;
        tx.commit()?;
        self.get_pos_session(id)
    }

    pub fn get_pos_session(&self, session_id: u64) -> Result<PosSession, StoreError> {
        let row: Option<(String, i64, i64, i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT state, opening_cash_minor, cash_sales_minor, card_sales_minor, z_report_posted
                 FROM pos_sessions WHERE id = ?1",
                params![to_i64(session_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let (st, open_c, cash_s, card_s, zp) =
            row.ok_or_else(|| StoreError::NotFound(format!("POS session #{session_id}")))?;
        let state = match st.as_str() {
            "opened" => SessionState::Opened,
            "closed" => SessionState::Closed,
            _ => SessionState::OpeningControl,
        };
        Ok(PosSession {
            id: session_id,
            state,
            opening_cash_minor: to_u64(open_c)?,
            cash_sales_minor: to_u64(cash_s)?,
            card_sales_minor: to_u64(card_s)?,
            z_report_posted: zp != 0,
            z_report_count: u64::from(zp != 0),
        })
    }

    pub fn list_pos_sessions(&self, company_id: CompanyId) -> Result<Vec<PosSession>, StoreError> {
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM pos_sessions WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_pos_session(id)).collect()
    }

    /// Record a POS sale enforcing `PosTse.lean` (`KassenSichV` BSI TSE in DE mode) & idempotency.
    pub fn record_pos_sale(
        &mut self,
        session_id: u64,
        idempotency_key: &str,
        vat_rate_bps: u64,
        input: &PosReceiptInput,
    ) -> Result<(PosSession, PosOutcome), StoreError> {
        self.record_pos_sale_flagged(session_id, idempotency_key, vat_rate_bps, false, input)
    }

    /// Record an employee tip receipt (`§ 3 Nr. 51 EStG` pass-through liability -> `ca.tip_clearing`).
    pub fn record_pos_tip_sale(
        &mut self,
        session_id: u64,
        idempotency_key: &str,
        input: &PosReceiptInput,
    ) -> Result<(PosSession, PosOutcome), StoreError> {
        self.record_pos_sale_flagged(session_id, idempotency_key, 0, true, input)
    }

    fn record_pos_sale_flagged(
        &mut self,
        session_id: u64,
        idempotency_key: &str,
        vat_rate_bps: u64,
        is_tip: bool,
        input: &PosReceiptInput,
    ) -> Result<(PosSession, PosOutcome), StoreError> {
        crate::db::ledger::validate_de_vat_rate_bps(vat_rate_bps)?;
        let existing: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM pos_receipts WHERE idempotency_key = ?1",
                params![idempotency_key],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_some() {
            return Ok((self.get_pos_session(session_id)?, PosOutcome::Recorded));
        }

        let current = self.get_pos_session(session_id)?;
        let (next, outcome) = record_sale(&current, input);
        if outcome != PosOutcome::Recorded {
            return Ok((current, outcome));
        }

        let stamp = input.tse.clone().unwrap_or(TseStamp {
            provider: TseProviderKind::SandboxUnverified,
            tse_serial: String::new(),
            transaction_number: 0,
            signature_counter: 0,
            signature_value: String::new(),
            certified_bsi: false,
        });
        let method_str = match input.method {
            PaymentMethod::Cash => "cash",
            PaymentMethod::Card => "card",
        };
        let prov_str = match stamp.provider {
            TseProviderKind::FiskalyCloudV2 => "fiskaly_cloud_v2",
            TseProviderKind::SwissbitLocal => "swissbit_local",
            TseProviderKind::SandboxUnverified => "sandbox_unverified",
        };
        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let tx = self.conn_mut().savepoint()?;
        tx.execute(
            "INSERT INTO pos_receipts
             (session_id, idempotency_key, amount_minor, method, vat_rate_bps, is_tip, tse_provider, tse_serial, tse_tx_number, tse_sig_counter, tse_sig_value, certified_bsi, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                to_i64(session_id)?,
                idempotency_key,
                to_i64(input.amount_minor)?,
                method_str,
                to_i64(vat_rate_bps)?,
                i64::from(is_tip),
                prov_str,
                stamp.tse_serial,
                to_i64(stamp.transaction_number)?,
                to_i64(stamp.signature_counter)?,
                stamp.signature_value,
                i64::from(stamp.certified_bsi),
                now
            ],
        )?;
        tx.execute(
            "UPDATE pos_sessions SET cash_sales_minor = ?1, card_sales_minor = ?2 WHERE id = ?3",
            params![
                to_i64(next.cash_sales_minor)?,
                to_i64(next.card_sales_minor)?,
                to_i64(session_id)?
            ],
        )?;
        let payload = format!(
            "pos.sale|session={session_id}|amt={}|method={method_str}|tse_ctr={}",
            input.amount_minor, stamp.signature_counter
        );
        signer.append_tx(&tx, "pos.sale", payload.as_bytes())?;
        tx.commit()?;
        Ok((next, PosOutcome::Recorded))
    }

    /// Close a POS session idempotently and post ONE balanced daily Z-report journal entry
    /// under the session's true owning `company_id` with exact per-VAT-rate splits.
    pub fn close_pos_session(
        &mut self,
        session_id: u64,
        period_id: PeriodId,
    ) -> Result<PosCloseResult, StoreError> {
        self.run_atomic_tx("close_pos_session", |db| {
            let session_company_id = to_u64(db.conn_ref().query_row(
                "SELECT company_id FROM pos_sessions WHERE id = ?1",
                params![to_i64(session_id)?],
                |r| r.get::<_, i64>(0),
            )?)?;
            let current = db.get_pos_session(session_id)?;
            let (closed, outcome) = close_session(&current);
            if outcome != PosOutcome::ClosedAndBooked {
                let existing_mid: Option<i64> = db
                    .conn_ref()
                    .query_row(
                        "SELECT z_report_move_id FROM pos_sessions WHERE id = ?1",
                        params![to_i64(session_id)?],
                        |r| r.get(0),
                    )
                    .optional()?
                    .flatten();
                return Ok(PosCloseResult {
                    session_id,
                    outcome,
                    expected_drawer_cash_minor: expected_drawer_cash(&closed),
                    total_sales_minor: total_session_sales(&closed),
                    z_report_move_id: existing_mid.map(to_u64).transpose()?,
                });
            }

            let tot = total_session_sales(&closed);
            let mut z_move_id = None;
            if tot > 0 {
                let mut vat_stmt = db.conn_ref().prepare(
                    "SELECT vat_rate_bps, is_tip, COALESCE(SUM(amount_minor), 0)
                     FROM pos_receipts WHERE session_id = ?1 GROUP BY vat_rate_bps, is_tip",
                )?;
                let buckets: Vec<(u64, bool, u64)> = vat_stmt
                    .query_map(params![to_i64(session_id)?], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .map(|(b, t, a)| Ok((to_u64(b)?, t != 0, to_u64(a)?)))
                    .collect::<Result<Vec<_>, StoreError>>()?;
                drop(vat_stmt);

                let ca = db.chart_accounts(session_company_id)?;
                let mut lines = Vec::new();
                if closed.cash_sales_minor > 0 {
                    lines.push(JournalLine { company_id: session_company_id, account_id: ca.cash, debit: closed.cash_sales_minor, credit: 0, label: format!("POS Session #{session_id} Cash") });
                }
                if closed.card_sales_minor > 0 {
                    lines.push(JournalLine { company_id: session_company_id, account_id: ca.bank, debit: closed.card_sales_minor, credit: 0, label: format!("POS Session #{session_id} Card") });
                }
                let effective_buckets = if buckets.is_empty() { vec![(1900_u64, false, tot)] } else { buckets };
                for (bps, is_tip, gross_b) in effective_buckets {
                    if gross_b == 0 { continue; }
                    if is_tip {
                        db.conn_ref().execute(
                            "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Employee Tips Clearing (§ 3 Nr. 51 EStG)', 'Trinkgeld durchlaufend § 3 Nr. 51 EStG', 'liability')",
                            params![to_i64(session_company_id)?, to_i64(ca.tip_clearing)?],
                        )?;
                        lines.push(JournalLine { company_id: session_company_id, account_id: ca.tip_clearing, debit: 0, credit: gross_b, label: format!("POS Z-Report #{session_id} Trinkgeld § 3 Nr. 51 EStG") });
                        continue;
                    }
                    crate::db::ledger::validate_de_vat_rate_bps(bps)?;
                    let denom = 10_000_u128 + u128::from(bps);
                    let net_u128 = (u128::from(gross_b) * 10_000 + (denom / 2)) / denom;
                    let net = u64::try_from(net_u128).map_err(|_| StoreError::IntConv)?;
                    let vat = gross_b.saturating_sub(net);
                    let (rev_acct, vat_acct) = match bps {
                        700 => (ca.rev7, ca.output_vat7),
                        0 => (ca.rev0, ca.output_vat19),
                        _ => (ca.rev19, ca.output_vat19),
                    };
                    if net > 0 {
                        lines.push(JournalLine { company_id: session_company_id, account_id: rev_acct, debit: 0, credit: net, label: format!("POS Z-Report #{session_id} Net {bps}bps") });
                    }
                    if vat > 0 {
                        lines.push(JournalLine { company_id: session_company_id, account_id: vat_acct, debit: 0, credit: vat, label: format!("POS Z-Report #{session_id} USt {bps}bps") });
                    }
                }
                let draft = JournalMove {
                    id: 0, company_id: session_company_id, period_id, state: MoveState::Draft,
                    reference: format!("POS-Z-{session_id}"), lines,
                };
                let PostResult { move_id, outcome: po, .. } =
                    db.post_journal_move(&format!("pos:session:{session_id}:zreport"), &draft)?;
                if po == ApplyOutcome::Committed || po == ApplyOutcome::DuplicateNoop {
                    z_move_id = move_id;
                }
            }

            let now = Utc::now().to_rfc3339();
            db.conn_ref().execute(
                "UPDATE pos_sessions SET state = 'closed', z_report_posted = 1, z_report_move_id = ?1, closed_at = ?2 WHERE id = ?3",
                params![z_move_id.map(to_i64).transpose()?, now, to_i64(session_id)?],
            )?;

            Ok(PosCloseResult {
                session_id,
                outcome: PosOutcome::ClosedAndBooked,
                expected_drawer_cash_minor: expected_drawer_cash(&closed),
                total_sales_minor: tot,
                z_report_move_id: z_move_id,
            })
        })
    }

    /// Export German `DSFinV-K` 2.4 fiscal till audit package (`bonkopf.csv`, `tse_transaktionen.csv`, `index.xml`).
    pub fn export_dsfinvk_dir(&self, out_dir: &Path) -> Result<DsfinvkExportReport, StoreError> {
        struct RawReceipt {
            id: i64,
            sid: i64,
            amt: i64,
            method: String,
            prov: String,
            ser: String,
            tx: i64,
            ctr: i64,
            sig: String,
            cert: i64,
            ts: String,
        }
        fs::create_dir_all(out_dir)
            .map_err(|e| StoreError::Integrity(format!("create dsfinvk dir: {e}")))?;

        let sessions = self.list_pos_sessions(1)?;
        let mut bonkopf = String::from("Z_NR;BON_ID;BON_TYP;BRUTTO;ZAHLART;DATUM\n");
        let mut tse_csv = String::from("Z_NR;BON_ID;TSE_PROVIDER;TSE_SERIAL;TSE_TA_NR;TSE_SIG_ZAEHLER;TSE_SIG;BSI_CERTIFIED\n");
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, session_id, amount_minor, method, tse_provider, tse_serial, tse_tx_number, tse_sig_counter, tse_sig_value, certified_bsi, created_at
             FROM pos_receipts ORDER BY id ASC",
        )?;
        let mut rc = 0_u64;
        let rows = stmt.query_map([], |r| {
            Ok(RawReceipt {
                id: r.get(0)?,
                sid: r.get(1)?,
                amt: r.get(2)?,
                method: r.get(3)?,
                prov: r.get(4)?,
                ser: r.get(5)?,
                tx: r.get(6)?,
                ctr: r.get(7)?,
                sig: r.get(8)?,
                cert: r.get(9)?,
                ts: r.get(10)?,
            })
        })?;
        for r in rows {
            let rec = r?;
            let eur = format!("{},{:02}", rec.amt / 100, rec.amt % 100);
            let _ = writeln!(bonkopf, "{};{};Beleg;{eur};{};{}", rec.sid, rec.id, rec.method, rec.ts);
            let _ = writeln!(
                tse_csv,
                "{};{};{};{};{};{};{};{}",
                rec.sid, rec.id, rec.prov, rec.ser, rec.tx, rec.ctr, rec.sig, rec.cert != 0
            );
            rc += 1;
        }
        let index_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<DataSet><Version>DSFinV-K 2.4</Version><Media><Name>Statera POS Fiscal Export</Name><Table><URL>bonkopf.csv</URL><Name>Bonkopf</Name></Table><Table><URL>tse_transaktionen.csv</URL><Name>TSETransaktionen</Name></Table></Media></DataSet>\n";
        fs::write(out_dir.join("index.xml"), index_xml)
            .map_err(|e| StoreError::Integrity(format!("write dsfinvk index.xml: {e}")))?;
        fs::write(out_dir.join("bonkopf.csv"), bonkopf)
            .map_err(|e| StoreError::Integrity(format!("write bonkopf.csv: {e}")))?;
        fs::write(out_dir.join("tse_transaktionen.csv"), tse_csv)
            .map_err(|e| StoreError::Integrity(format!("write tse_transaktionen.csv: {e}")))?;

        Ok(DsfinvkExportReport {
            out_dir: out_dir.display().to_string(),
            sessions_exported: u64::try_from(sessions.len()).map_err(|_| StoreError::IntConv)?,
            receipts_exported: rc,
        })
    }
}

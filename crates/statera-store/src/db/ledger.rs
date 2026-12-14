//! Double-entry ledger posting, unified period locks, reversals, CAMT import,
//! single-entity trial balance, and HGB § 290 controlled-only consolidated trial balance.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::idempotency::ApplyOutcome;
use statera_core::ledger::{
    JournalLine, JournalMove, MoveState, build_reversal_draft, post_move,
};
use statera_core::{CompanyId, PeriodId};

use crate::german::{
    Camt053Entry, DeInvoiceSpec, build_de_invoice_move_for_preset, render_xrechnung_ubl_xml,
};

use super::{PostResult, StateraDb, StoreError, TrialBalanceRow, to_i64, to_u64};

/// Preset-aware German chart of accounts (`SKR03` vs `SKR04`/`SKR42`/`Drittmittel`).
#[derive(Debug, Clone, Copy)]
pub struct ChartAccounts {
    pub cash: u64, pub bank: u64, pub bank_clearing: u64, pub transit: u64, pub ar: u64, pub ap: u64,
    pub chargeback: u64, pub fees: u64, pub input_vat19: u64, pub input_vat7: u64,
    pub output_vat19: u64, pub output_vat7: u64, pub deferred_vat19: u64, pub deferred_vat7: u64,
    pub rev19: u64, pub rev7: u64, pub rev0: u64, pub cogs: u64, pub cogs_fifo: u64, pub stock: u64,
    pub depreciation: u64, pub fixed_asset: u64, pub fx_gain: u64, pub fx_loss: u64,
    pub travel_expense: u64, pub tip_clearing: u64, pub voucher_liability: u64, pub ic_rev_elim: u64, pub ic_exp_elim: u64,
}
impl ChartAccounts {
    pub const SKR03: Self = Self {
        cash: 1000, bank: 1200, bank_clearing: 1360, transit: 1590, ar: 1400, ap: 1600, chargeback: 1460, fees: 4970,
        input_vat19: 1576, input_vat7: 1571, output_vat19: 1776, output_vat7: 1771, deferred_vat19: 1766, deferred_vat7: 1761,
        rev19: 8400, rev7: 8300, rev0: 8100, cogs: 3400, cogs_fifo: 3000, stock: 3980, depreciation: 4830, fixed_asset: 200,
        fx_gain: 2660, fx_loss: 2150, travel_expense: 4660, tip_clearing: 1748, voucher_liability: 1718, ic_rev_elim: 8990, ic_exp_elim: 4990,
    };
    pub const SKR04: Self = Self {
        cash: 1600, bank: 1800, bank_clearing: 1460, transit: 1370, ar: 1200, ap: 3300, chargeback: 1240, fees: 6855,
        input_vat19: 1406, input_vat7: 1401, output_vat19: 3806, output_vat7: 3801, deferred_vat19: 3816, deferred_vat7: 3811,
        rev19: 4400, rev7: 4300, rev0: 4100, cogs: 5400, cogs_fifo: 5000, stock: 1140, depreciation: 6220, fixed_asset: 440,
        fx_gain: 4840, fx_loss: 6880, travel_expense: 6650, tip_clearing: 3790, voucher_liability: 3272, ic_rev_elim: 4990, ic_exp_elim: 6990,
    };
}
pub(crate) fn validate_de_vat_rate_bps(bps: u64) -> Result<(), StoreError> {
    if matches!(bps, 0 | 700 | 1900) { Ok(()) } else { Err(StoreError::Integrity(format!("Unsupported German VAT rate {bps} bps (allowed: 0, 700, 1900)"))) }
}

impl StateraDb {
    fn normalize_period_yyyymm_and_date(period_id: PeriodId) -> Result<(PeriodId, u64), StoreError> {
        if (100_000..=999_999).contains(&period_id) {
            let (y, m) = (period_id / 100, period_id % 100);
            if !(2000..=2100).contains(&y) || !(1..=12).contains(&m) {
                return Err(StoreError::Integrity(format!("invalid YYYYMM period_id {period_id}")));
            }
            return Ok((period_id, period_id.saturating_mul(100).saturating_add(1)));
        }
        if (10_000_000..=99_999_999).contains(&period_id) {
            let (y, m, d) = (period_id / 10_000, (period_id / 100) % 100, period_id % 100);
            let ok = i32::try_from(y).ok()
                .and_then(|yi| u32::try_from(m).ok().and_then(|mi| u32::try_from(d).ok().and_then(|di| chrono::NaiveDate::from_ymd_opt(yi, mi, di))))
                .is_some();
            if !(2000..=2100).contains(&y) || !ok {
                return Err(StoreError::Integrity(format!("invalid YYYYMMDD period_id {period_id}")));
            }
            return Ok((period_id / 100, period_id));
        }
        Err(StoreError::Integrity(format!("period_id {period_id} must be canonical YYYYMM or YYYYMMDD")))
    }

    fn period_hits_lock_thresholds(period_id: PeriodId, fy_lock: i64, hard_lock: i64) -> bool {
        let Ok((_, post_date)) = Self::normalize_period_yyyymm_and_date(period_id) else {
            return true;
        };
        let hl = to_u64(hard_lock).unwrap_or(0);
        let fl = to_u64(fy_lock).unwrap_or(0);
        (hl > 0 && post_date <= hl) || (fl > 0 && post_date <= fl)
    }

    pub(crate) fn locked_periods_in_tx(
        tx: &rusqlite::Connection,
        company_id: CompanyId,
        target_period: Option<PeriodId>,
    ) -> Result<Vec<PeriodId>, StoreError> {
        let row: Option<(i64, i64, String)> = tx
            .query_row(
                "SELECT fiscalyear_lock, hard_lock, closed_periods_json
                 FROM company_lock_dates WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((fy_lock, hard_lock, json_str)) = row else {
            return Ok(Vec::new());
        };
        let mut list: Vec<u64> = if json_str.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(&json_str).map_err(|e| {
                StoreError::Integrity(format!("corrupt closed_periods_json for company {company_id}: {e}"))
            })?
        };
        if let Some(pid) = target_period {
            let norm_ym = Self::normalize_period_yyyymm_and_date(pid).map_or(pid, |(ym, _)| ym);
            let ym_closed = list.iter().any(|&c| c == pid || c == norm_ym || (c >= 10_000_000 && c / 100 == norm_ym));
            if (ym_closed || Self::period_hits_lock_thresholds(pid, fy_lock, hard_lock)) && !list.contains(&pid) {
                list.push(pid);
            }
        }
        Ok(list)
    }

    pub(crate) fn is_skr04_preset(preset: &str) -> bool {
        let p = preset.to_ascii_lowercase();
        p.contains("skr04") || p.contains("skr42") || p.contains("drittmittel") || p.contains("ngo")
    }

    pub fn company_is_skr04(&self, company_id: CompanyId) -> Result<bool, StoreError> {
        match self.get_company(company_id) {
            Ok(c) => Ok(Self::is_skr04_preset(&c.preset)),
            Err(StoreError::NotFound(_)) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub(crate) fn chart_accounts(&self, company_id: CompanyId) -> Result<ChartAccounts, StoreError> {
        Ok(if self.company_is_skr04(company_id)? { ChartAccounts::SKR04 } else { ChartAccounts::SKR03 })
    }

    pub fn is_period_locked(&self, company_id: CompanyId, period_id: PeriodId) -> Result<bool, StoreError> {
        let row: Option<(i64, i64, String)> = self
            .conn
            .query_row(
                "SELECT fiscalyear_lock, hard_lock, closed_periods_json FROM company_lock_dates WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((fy_lock, hard_lock, json_str)) = row else { return Ok(false); };
        let closed: Vec<u64> = if json_str.trim().is_empty() { Vec::new() } else {
            serde_json::from_str(&json_str).map_err(|e| StoreError::Integrity(format!("corrupt closed_periods_json for company {company_id}: {e}")))?
        };
        let norm_ym = Self::normalize_period_yyyymm_and_date(period_id).map_or(period_id, |(ym, _)| ym);
        if closed.iter().any(|&c| c == period_id || c == norm_ym || (c >= 10_000_000 && c / 100 == norm_ym)) {
            return Ok(true);
        }
        Ok(Self::period_hits_lock_thresholds(period_id, fy_lock, hard_lock))
    }

    pub fn lock_period(&mut self, company_id: CompanyId, period_id: PeriodId) -> Result<(), StoreError> {
        let (norm_ym, _) = Self::normalize_period_yyyymm_and_date(period_id)?;
        let signer = self.audit_signer()?;
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT OR IGNORE INTO company_lock_dates (company_id) VALUES (?1)", params![to_i64(company_id)?])?;
        let mut closed = Self::locked_periods_in_tx(&tx, company_id, None)?;
        if !closed.contains(&norm_ym) {
            closed.push(norm_ym);
            closed.sort_unstable();
            tx.execute("UPDATE company_lock_dates SET closed_periods_json = ?1 WHERE company_id = ?2", params![serde_json::to_string(&closed)?, to_i64(company_id)?])?;
        }
        signer.append_tx(&tx, "period.lock", format!("period.lock|company={company_id}|period={norm_ym}").as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Post a double-entry journal move atomically with idempotency and PQ audit signing.
    pub fn post_journal_move(
        &mut self,
        idempotency_key: &str,
        draft: &JournalMove,
    ) -> Result<PostResult, StoreError> {
        let (_, post_date) = Self::normalize_period_yyyymm_and_date(draft.period_id)?;
        let signer = self.audit_signer()?;
        let tx = self.conn.savepoint()?;
        let cid_i = to_i64(draft.company_id)?;

        let existing: Option<i64> = tx
            .query_row(
                "SELECT result_id FROM seen_commands WHERE company_id = ?1 AND kind = 'ledger.post' AND idempotency_key = ?2",
                params![cid_i, idempotency_key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prev_id) = existing {
            return Ok(PostResult {
                outcome: ApplyOutcome::DuplicateNoop,
                move_id: Some(to_u64(prev_id)?),
                audit_seq: None,
            });
        }

        let locked = Self::locked_periods_in_tx(&tx, draft.company_id, Some(draft.period_id))?;
        let lock_row: Option<(i64, i64, i64, i64, i64)> = tx
            .query_row(
                "SELECT fiscalyear_lock, tax_lock, sale_lock, purchase_lock, hard_lock
                 FROM company_lock_dates WHERE company_id = ?1",
                params![cid_i],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        if let Some((fy, tl, sl, pl, hl)) = lock_row {
            let preset_lc: String = tx
                .query_row("SELECT preset FROM companies WHERE id = ?1", params![cid_i], |r| r.get::<_, String>(0))
                .optional()?.unwrap_or_default();
            let is_skr04 = Self::is_skr04_preset(&preset_lc);
            let locks = statera_core::reconcile::LockDates {
                fiscalyear_lock: to_u64(fy).unwrap_or(0), tax_lock: to_u64(tl).unwrap_or(0),
                sale_lock: to_u64(sl).unwrap_or(0), purchase_lock: to_u64(pl).unwrap_or(0), hard_lock: to_u64(hl).unwrap_or(0),
            };
            let nz = |l: &JournalLine| l.debit > 0 || l.credit > 0;
            let has_tax = draft.lines.iter().filter(|l| nz(l)).any(|l| if is_skr04 {
                matches!(l.account_id, 1400..=1499 | 3800..=3899)
            } else {
                matches!(l.account_id, 1570..=1579 | 1770..=1799)
            });
            let touches_sale = draft.lines.iter().filter(|l| nz(l)).any(|l| if is_skr04 {
                l.account_id == 1200 || (4000..5000).contains(&l.account_id) || (3800..3900).contains(&l.account_id)
            } else {
                l.account_id == 1400 || (8000..9000).contains(&l.account_id)
            });
            let touches_purchase = draft.lines.iter().filter(|l| nz(l)).any(|l| if is_skr04 {
                l.account_id == 3300 || (5000..7000).contains(&l.account_id) || (1400..1500).contains(&l.account_id)
            } else {
                l.account_id == 1600 || (3000..5000).contains(&l.account_id)
            });
            let mut kinds = Vec::new();
            if touches_sale { kinds.push(statera_core::reconcile::JournalKind::Sale); }
            if touches_purchase { kinds.push(statera_core::reconcile::JournalKind::Purchase); }
            if kinds.is_empty() { kinds.push(statera_core::reconcile::JournalKind::General); }
            for kind in kinds {
                let dec = statera_core::reconcile::check_post_date(locks, post_date, kind, has_tax);
                if dec != statera_core::reconcile::LockDecision::Allowed {
                    return Err(StoreError::Integrity(format!("period locked by five-tier lock hierarchy: {dec:?}")));
                }
            }
        }
        let posted = post_move(&locked, draft)?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO journal_moves (company_id, period_id, state, reference, created_at)
             VALUES (?1, ?2, 'posted', ?3, ?4)",
            params![to_i64(posted.company_id)?, to_i64(posted.period_id)?, posted.reference, now],
        )?;
        let move_id = to_u64(tx.last_insert_rowid())?;
        for line in &posted.lines {
            tx.execute(
                "INSERT INTO journal_lines (move_id, company_id, account_id, debit_minor, credit_minor, label)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![to_i64(move_id)?, to_i64(line.company_id)?, to_i64(line.account_id)?, to_i64(line.debit)?, to_i64(line.credit)?, line.label],
            )?;
        }
        tx.execute(
            "INSERT INTO seen_commands (company_id, kind, idempotency_key, result_id, created_at)
             VALUES (?1, 'ledger.post', ?2, ?3, ?4)",
            params![cid_i, idempotency_key, to_i64(move_id)?, now],
        )?;
        let audit_payload = serde_json::to_vec(&posted)?;
        let seq = signer.append_tx(&tx, "ledger.post", &audit_payload)?;
        tx.commit()?; self.flush_committed_anchors();
        Ok(PostResult { outcome: ApplyOutcome::Committed, move_id: Some(move_id), audit_seq: Some(seq) })
    }

    /// Issue & post a German EN 16931 invoice, returning both its `PostResult` and `XRechnung` XML.
    pub fn post_de_invoice(
        &mut self,
        idempotency_key: &str,
        company_id: CompanyId,
        period_id: PeriodId,
        spec: &DeInvoiceSpec,
    ) -> Result<(PostResult, String), StoreError> {
        if spec.lines.iter().any(|l| !matches!(l.rate_bps, 0 | 700 | 1900)) {
            return Err(StoreError::Integrity("German EN 16931 invoice lines only support VAT rates 0, 700 (7%), or 1900 (19%) bps".to_owned()));
        }
        let is_skr04 = self.company_is_skr04(company_id)?;
        let (draft, _) = build_de_invoice_move_for_preset(0, company_id, period_id, spec, is_skr04);
        let xml = render_xrechnung_ubl_xml(spec);
        let res = self.post_journal_move(idempotency_key, &draft)?;
        Ok((res, xml))
    }

    /// Create and post a balanced reversal for an existing posted move (`GoBD`-compliant correction).
    pub fn reverse_journal_move(
        &mut self,
        idempotency_key: &str,
        original_move_id: u64,
    ) -> Result<PostResult, StoreError> {
        let orig = self.get_journal_move(original_move_id)?;
        let rev_draft = build_reversal_draft(0, &orig)?;
        self.post_journal_move(idempotency_key, &rev_draft)
    }

    /// Import CAMT.053 bank entries idempotently using `bank_tx_id` as the external command key
    /// and the company's German chart of accounts (`SKR03` vs `SKR04`/`SKR42`).
    pub fn import_camt053_entries(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        entries: &[Camt053Entry],
    ) -> Result<(u64, u64), StoreError> {
        let preset_lc = match self.get_company(company_id) {
            Ok(c) => c.preset.to_ascii_lowercase(),
            Err(StoreError::NotFound(_)) => "de_skr03".to_owned(),
            Err(e) => return Err(e),
        };
        let is_skr04 = preset_lc.contains("skr04")
            || preset_lc.contains("skr42")
            || preset_lc.contains("drittmittel")
            || preset_lc.contains("ngo");
        let (bank_code, receivable_code, payable_code) = if is_skr04 {
            (1800, 1200, 3300)
        } else {
            (1200, 1400, 1600)
        };
        let mut committed = 0_u64;
        let mut duplicates = 0_u64;
        for e in entries {
            let key = format!("camt053:{company_id}:{}", e.bank_tx_id);
            let lines = if e.is_credit {
                vec![
                    JournalLine {
                        company_id,
                        account_id: bank_code,
                        debit: e.amount_minor,
                        credit: 0,
                        label: format!("Bank CRDT {}", e.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: receivable_code,
                        debit: 0,
                        credit: e.amount_minor,
                        label: format!("Clear AR {}", e.remittance_info),
                    },
                ]
            } else {
                vec![
                    JournalLine {
                        company_id,
                        account_id: payable_code,
                        debit: e.amount_minor,
                        credit: 0,
                        label: format!("Clear AP {}", e.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: bank_code,
                        debit: 0,
                        credit: e.amount_minor,
                        label: format!("Bank DBIT {}", e.remittance_info),
                    },
                ]
            };
            let draft = JournalMove {
                id: 0,
                company_id,
                period_id,
                state: MoveState::Draft,
                reference: e.bank_tx_id.clone(),
                lines,
            };
            let res = self.post_journal_move(&key, &draft)?;
            match res.outcome {
                ApplyOutcome::Committed => committed += 1,
                ApplyOutcome::DuplicateNoop => duplicates += 1,
                ApplyOutcome::RejectedUnbalanced => {}
            }
        }
        Ok((committed, duplicates))
    }

    pub fn get_journal_move(&self, move_id: u64) -> Result<JournalMove, StoreError> {
        let header: Option<(i64, i64, String, String)> = self
            .conn
            .query_row(
                "SELECT company_id, period_id, state, reference FROM journal_moves WHERE id = ?1",
                params![to_i64(move_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (company_id, period_id, state_str, reference) =
            header.ok_or_else(|| StoreError::NotFound(format!("journal move #{move_id}")))?;
        let state = match state_str.as_str() {
            "draft" => MoveState::Draft,
            "posted" => MoveState::Posted,
            "cancelled" => MoveState::Cancelled,
            other => return Err(StoreError::Integrity(format!("corrupt journal_moves.state '{other}'"))),
        };
        let mut stmt = self.conn.prepare(
            "SELECT company_id, account_id, debit_minor, credit_minor, label
             FROM journal_lines WHERE move_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(move_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut lines = Vec::new();
        for r in rows {
            let (cid, aid, deb, cred, label) = r?;
            lines.push(JournalLine {
                company_id: to_u64(cid)?,
                account_id: to_u64(aid)?,
                debit: to_u64(deb)?,
                credit: to_u64(cred)?,
                label,
            });
        }
        Ok(JournalMove {
            id: move_id,
            company_id: to_u64(company_id)?,
            period_id: to_u64(period_id)?,
            state,
            reference,
            lines,
        })
    }

    pub fn list_journal_moves(&self, company_id: CompanyId) -> Result<Vec<JournalMove>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM journal_moves WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_journal_move(id)).collect()
    }

    pub fn trial_balance(&self, company_id: CompanyId) -> Result<Vec<TrialBalanceRow>, StoreError> {
        self.trial_balance_for_year(company_id, None)
    }

    pub fn trial_balance_for_year(
        &self,
        company_id: CompanyId,
        fiscal_year: Option<u32>,
    ) -> Result<Vec<TrialBalanceRow>, StoreError> {
        let (month_min, month_max, day_min, day_max) = if let Some(y) = fiscal_year {
            let y64 = i64::from(y);
            (y64 * 100 + 1, y64 * 100 + 12, y64 * 10_000 + 101, y64 * 10_000 + 1231)
        } else {
            (0, i64::MAX, 0, i64::MAX)
        };
        let mut stmt = self.conn.prepare(
            "SELECT l.account_id, COALESCE(a.name_en, 'Account ' || l.account_id),
                    SUM(l.debit_minor), SUM(l.credit_minor)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
             WHERE m.company_id = ?1 AND m.state = 'posted'
               AND ((m.period_id BETWEEN ?2 AND ?3) OR (m.period_id BETWEEN ?4 AND ?5))
             GROUP BY l.account_id ORDER BY l.account_id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, month_min, month_max, day_min, day_max], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (aid, name, deb, cred) = r?;
            let code = to_u64(aid)?;
            out.push(TrialBalanceRow { account_id: code, code, name, debit_minor: to_u64(deb)?, credit_minor: to_u64(cred)? });
        }
        Ok(out)
    }

    /// HGB § 290 controlled-only consolidated trial balance.
    ///
    /// Strictly includes ONLY entities with `consolidation_mode = 'controlled_full'` and
    /// `ownership_bps > 5000` (and within `allowed_companies`). Minority/associate entities
    /// (e.g. 29% per § 311 HGB) and standalone personal portfolios contribute ZERO rows.
    pub fn consolidated_trial_balance(&self, allowed_companies: &[CompanyId]) -> Result<Vec<TrialBalanceRow>, StoreError> {
        let mut controlled: Vec<CompanyId> = self.controlled_company_ids()?.into_iter().filter(|id| allowed_companies.contains(id)).collect();
        controlled.sort_unstable();
        if controlled.is_empty() { return Ok(Vec::new()); }
        let mut by_code: std::collections::BTreeMap<u64, TrialBalanceRow> = std::collections::BTreeMap::new();
        for cid in controlled {
            for row in self.trial_balance(cid)? {
                by_code.entry(row.code).and_modify(|acc| {
                    acc.debit_minor = acc.debit_minor.saturating_add(row.debit_minor);
                    acc.credit_minor = acc.credit_minor.saturating_add(row.credit_minor);
                }).or_insert(row);
            }
        }
        Ok(by_code.into_values().collect())
    }
}

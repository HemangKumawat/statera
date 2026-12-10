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
    Camt053Entry, DeInvoiceSpec, build_de_invoice_move, render_xrechnung_ubl_xml,
};

use super::{PostResult, StateraDb, StoreError, TrialBalanceRow, to_i64, to_u64};

impl StateraDb {
    fn period_hits_lock_thresholds(period_id: PeriodId, fy_lock: i64, hard_lock: i64) -> bool {
        let period_end_yyyymmdd = if (100_000..=999_999).contains(&period_id) {
            period_id.saturating_mul(100).saturating_add(28)
        } else {
            period_id
        };
        let hl = to_u64(hard_lock).unwrap_or(0);
        let fl = to_u64(fy_lock).unwrap_or(0);
        (hl > 0 && period_end_yyyymmdd <= hl) || (fl > 0 && period_end_yyyymmdd <= fl)
    }

    pub(crate) fn locked_periods_in_tx(
        tx: &rusqlite::Transaction<'_>,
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
        if let Some(pid) = target_period
            && Self::period_hits_lock_thresholds(pid, fy_lock, hard_lock)
            && !list.contains(&pid)
        {
            list.push(pid);
        }
        Ok(list)
    }

    pub fn is_period_locked(
        &self,
        company_id: CompanyId,
        period_id: PeriodId,
    ) -> Result<bool, StoreError> {
        let row: Option<(i64, i64, String)> = self
            .conn
            .query_row(
                "SELECT fiscalyear_lock, hard_lock, closed_periods_json
                 FROM company_lock_dates WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((fy_lock, hard_lock, json_str)) = row else {
            return Ok(false);
        };
        let closed: Vec<u64> = if json_str.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str(&json_str).map_err(|e| {
                StoreError::Integrity(format!("corrupt closed_periods_json for company {company_id}: {e}"))
            })?
        };
        if closed.contains(&period_id) {
            return Ok(true);
        }
        Ok(Self::period_hits_lock_thresholds(period_id, fy_lock, hard_lock))
    }

    pub fn lock_period(&mut self, company_id: CompanyId, period_id: PeriodId) -> Result<(), StoreError> {
        let signer = self.audit_signer()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO company_lock_dates (company_id) VALUES (?1)",
            params![to_i64(company_id)?],
        )?;
        let mut closed = Self::locked_periods_in_tx(&tx, company_id, None)?;
        if !closed.contains(&period_id) {
            closed.push(period_id);
            closed.sort_unstable();
            let updated = serde_json::to_string(&closed)?;
            tx.execute(
                "UPDATE company_lock_dates SET closed_periods_json = ?1 WHERE company_id = ?2",
                params![updated, to_i64(company_id)?],
            )?;
        }
        let payload = format!("period.lock|company={company_id}|period={period_id}");
        signer.append_tx(&tx, "period.lock", payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Post a double-entry journal move atomically with idempotency and PQ audit signing.
    pub fn post_journal_move(
        &mut self,
        idempotency_key: &str,
        draft: &JournalMove,
    ) -> Result<PostResult, StoreError> {
        let signer = self.audit_signer()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        let existing: Option<i64> = tx
            .query_row(
                "SELECT result_id FROM seen_commands WHERE idempotency_key = ?1",
                params![idempotency_key],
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
        let posted = post_move(&locked, draft)?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO journal_moves (company_id, period_id, state, reference, created_at)
             VALUES (?1, ?2, 'posted', ?3, ?4)",
            params![
                to_i64(posted.company_id)?,
                to_i64(posted.period_id)?,
                posted.reference,
                now
            ],
        )?;
        let move_id = to_u64(tx.last_insert_rowid())?;
        for line in &posted.lines {
            tx.execute(
                "INSERT INTO journal_lines (move_id, company_id, account_id, debit_minor, credit_minor, label)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    to_i64(move_id)?,
                    to_i64(line.company_id)?,
                    to_i64(line.account_id)?,
                    to_i64(line.debit)?,
                    to_i64(line.credit)?,
                    line.label
                ],
            )?;
        }
        tx.execute(
            "INSERT INTO seen_commands (idempotency_key, kind, result_id, created_at)
             VALUES (?1, 'ledger.post', ?2, ?3)",
            params![idempotency_key, to_i64(move_id)?, now],
        )?;
        let audit_payload = serde_json::to_vec(&posted)?;
        let seq = signer.append_tx(&tx, "ledger.post", &audit_payload)?;
        tx.commit()?;
        Ok(PostResult {
            outcome: ApplyOutcome::Committed,
            move_id: Some(move_id),
            audit_seq: Some(seq),
        })
    }

    /// Issue & post a German EN 16931 invoice, returning both its `PostResult` and `XRechnung` XML.
    pub fn post_de_invoice(
        &mut self,
        idempotency_key: &str,
        company_id: CompanyId,
        period_id: PeriodId,
        spec: &DeInvoiceSpec,
    ) -> Result<(PostResult, String), StoreError> {
        let (draft, _) = build_de_invoice_move(0, company_id, period_id, spec);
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

    /// Import CAMT.053 bank entries idempotently using `bank_tx_id` as the external command key.
    pub fn import_camt053_entries(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        entries: &[Camt053Entry],
    ) -> Result<(u64, u64), StoreError> {
        let mut committed = 0_u64;
        let mut duplicates = 0_u64;
        for e in entries {
            let key = format!("camt053:{company_id}:{}", e.bank_tx_id);
            let lines = if e.is_credit {
                vec![
                    JournalLine {
                        company_id,
                        account_id: 1200,
                        debit: e.amount_minor,
                        credit: 0,
                        label: format!("Bank CRDT {}", e.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: 1400,
                        debit: 0,
                        credit: e.amount_minor,
                        label: format!("Clear AR {}", e.remittance_info),
                    },
                ]
            } else {
                vec![
                    JournalLine {
                        company_id,
                        account_id: 1600,
                        debit: e.amount_minor,
                        credit: 0,
                        label: format!("Clear AP {}", e.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: 1200,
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
            _ => MoveState::Cancelled,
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
        let mut stmt = self.conn.prepare(
            "SELECT l.account_id, COALESCE(a.name_en, 'Account ' || l.account_id),
                    SUM(l.debit_minor), SUM(l.credit_minor)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
             WHERE m.company_id = ?1 AND m.state = 'posted'
             GROUP BY l.account_id
             ORDER BY l.account_id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (aid, name, deb, cred) = r?;
            let code = to_u64(aid)?;
            out.push(TrialBalanceRow {
                account_id: code,
                code,
                name,
                debit_minor: to_u64(deb)?,
                credit_minor: to_u64(cred)?,
            });
        }
        Ok(out)
    }

    /// HGB § 290 controlled-only consolidated trial balance.
    ///
    /// Strictly includes ONLY entities with `consolidation_mode = 'controlled_full'` and
    /// `ownership_bps > 5000` (and within `allowed_companies`). Minority/associate entities
    /// (e.g. 29% per § 311 HGB) and standalone personal portfolios contribute ZERO rows.
    pub fn consolidated_trial_balance(
        &self,
        allowed_companies: &[CompanyId],
    ) -> Result<Vec<TrialBalanceRow>, StoreError> {
        let mut controlled: Vec<CompanyId> = self
            .controlled_company_ids()?
            .into_iter()
            .filter(|id| allowed_companies.contains(id))
            .collect();
        controlled.sort_unstable();
        if controlled.is_empty() {
            return Ok(Vec::new());
        }
        let mut by_code: std::collections::BTreeMap<u64, TrialBalanceRow> =
            std::collections::BTreeMap::new();
        for cid in controlled {
            for row in self.trial_balance(cid)? {
                by_code
                    .entry(row.code)
                    .and_modify(|acc| {
                        acc.debit_minor = acc.debit_minor.saturating_add(row.debit_minor);
                        acc.credit_minor = acc.credit_minor.saturating_add(row.credit_minor);
                    })
                    .or_insert(row);
            }
        }
        Ok(by_code.into_values().collect())
    }
}

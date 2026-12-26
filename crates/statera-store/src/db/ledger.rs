//! Double-entry ledger posting, unified period locks, reversals, CAMT import,
//! single-entity trial balance, and HGB § 290 controlled-only consolidated trial balance.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::idempotency::ApplyOutcome;
use statera_core::ledger::{JournalLine, JournalMove, MoveState, build_reversal_draft, post_move};
use statera_core::{CompanyId, PeriodId};
use crate::german::{Camt053Entry, DeInvoiceSpec, build_de_invoice_move_classified, is_third_country_export_ref};
use super::{PostResult, StateraDb, StoreError, TrialBalanceRow, to_i64, to_u64};

/// Preset-aware German chart of accounts (`SKR03` vs `SKR04`/`SKR42`/`Drittmittel`).
#[derive(Debug, Clone, Copy)]
pub struct ChartAccounts {
    pub cash: u64, pub bank: u64, pub bank_clearing: u64, pub transit: u64, pub ar: u64, pub ap: u64,
    pub chargeback: u64, pub fees: u64, pub input_vat19: u64, pub input_vat7: u64, pub input_vat_13b: u64,
    pub output_vat19: u64, pub output_vat7: u64, pub output_vat_13b: u64, pub deferred_vat19: u64, pub deferred_vat7: u64,
    pub rev19: u64, pub rev7: u64, pub rev0: u64, pub cogs: u64, pub cogs_fifo: u64, pub stock: u64,
    pub depreciation: u64, pub fixed_asset: u64, pub fx_gain: u64, pub fx_loss: u64,
    pub dunning_income: u64, pub arap: u64, pub prap: u64, pub cash_diff: u64,
    pub travel_expense: u64, pub tip_clearing: u64, pub voucher_liability: u64, pub customer_advance_liability: u64, pub pfand_liability: u64, pub ic_rev_elim: u64, pub ic_exp_elim: u64,
}
impl ChartAccounts {
    pub const SKR03: Self = Self {
        cash: 1000, bank: 1200, bank_clearing: 1360, transit: 1590, ar: 1400, ap: 1600, chargeback: 1460, fees: 4970,
        input_vat19: 1576, input_vat7: 1571, input_vat_13b: 1577, output_vat19: 1776, output_vat7: 1771, output_vat_13b: 1787, deferred_vat19: 1766, deferred_vat7: 1761,
        rev19: 8400, rev7: 8300, rev0: 8100, cogs: 3400, cogs_fifo: 3000, stock: 3980, depreciation: 4830, fixed_asset: 200,
        fx_gain: 2660, fx_loss: 2150, dunning_income: 2740, arap: 980, prap: 990, cash_diff: 2300,
        travel_expense: 4660, tip_clearing: 1748, voucher_liability: 1718, customer_advance_liability: 1710, pfand_liability: 1719, ic_rev_elim: 8990, ic_exp_elim: 4990,
    };
    pub const SKR04: Self = Self {
        cash: 1600, bank: 1800, bank_clearing: 1460, transit: 1370, ar: 1200, ap: 3300, chargeback: 1240, fees: 6855,
        input_vat19: 1406, input_vat7: 1401, input_vat_13b: 1407, output_vat19: 3806, output_vat7: 3801, output_vat_13b: 3837, deferred_vat19: 3816, deferred_vat7: 3811,
        rev19: 4400, rev7: 4300, rev0: 4100, cogs: 5400, cogs_fifo: 5000, stock: 1140, depreciation: 6220, fixed_asset: 440,
        fx_gain: 4840, fx_loss: 6880, dunning_income: 4830, arap: 1900, prap: 3900, cash_diff: 6895,
        travel_expense: 6650, tip_clearing: 3790, voucher_liability: 3272, customer_advance_liability: 3250, pfand_liability: 3273, ic_rev_elim: 4990, ic_exp_elim: 6990,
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
        let Ok((_, post_date)) = Self::normalize_period_yyyymm_and_date(period_id) else { return true; };
        let (hl, fl) = (to_u64(hard_lock).unwrap_or(0), to_u64(fy_lock).unwrap_or(0));
        (hl > 0 && post_date <= hl) || (fl > 0 && post_date <= fl)
    }

    pub(crate) fn locked_periods_in_tx(
        tx: &rusqlite::Connection, company_id: CompanyId, target_period: Option<PeriodId>,
    ) -> Result<Vec<PeriodId>, StoreError> {
        let row: Option<(i64, i64, String)> = tx.query_row(
            "SELECT fiscalyear_lock, hard_lock, closed_periods_json FROM company_lock_dates WHERE company_id = ?1",
            params![to_i64(company_id)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        let Some((fy_lock, hard_lock, json_str)) = row else { return Ok(Vec::new()); };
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

    pub(crate) fn is_skr42_preset(preset: &str) -> bool {
        let p = preset.to_ascii_lowercase();
        p.contains("skr42") || p.contains("ngo") || p.contains("verein")
    }

    pub(crate) fn is_skr04_preset(preset: &str) -> bool {
        let p = preset.to_ascii_lowercase();
        Self::is_skr42_preset(&p) || p.contains("skr04") || p.contains("drittmittel")
    }

    pub fn company_is_skr04(&self, company_id: CompanyId) -> Result<bool, StoreError> {
        match self.get_company(company_id) {
            Ok(c) => Ok(Self::is_skr04_preset(&c.preset)),
            Err(StoreError::NotFound(_)) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn chart_accounts(&self, company_id: CompanyId) -> Result<ChartAccounts, StoreError> {
        let is_skr04 = self.company_is_skr04(company_id)?;
        let mut ca = if is_skr04 { ChartAccounts::SKR04 } else { ChartAccounts::SKR03 };
        if let Ok(c) = self.get_company(company_id) && ((is_skr04 && c.voucher_liability_account == 3272) || (!is_skr04 && matches!(c.voucher_liability_account, 1718 | 1796))) {
            ca.voucher_liability = c.voucher_liability_account;
        }
        Ok(ca)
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
    pub fn post_journal_move(&mut self, idempotency_key: &str, draft: &JournalMove) -> Result<PostResult, StoreError> {
        self.post_journal_move_with_source(idempotency_key, draft, None, None)
    }

    pub fn post_journal_move_with_source(
        &mut self,
        idempotency_key: &str,
        draft: &JournalMove,
        source_model: Option<&str>,
        source_id: Option<&str>,
    ) -> Result<PostResult, StoreError> {
        let (_, post_date) = Self::normalize_period_yyyymm_and_date(draft.period_id)?;
        let nz_lines: Vec<&JournalLine> = draft.lines.iter().filter(|l| l.debit > 0 || l.credit > 0).collect();
        if nz_lines.is_empty() {
            return Err(StoreError::Integrity("Journal move must have positive debit/credit amounts (zero-value moves are rejected)".to_owned()));
        }
        let mut net_by_acct: std::collections::BTreeMap<u64, i128> = std::collections::BTreeMap::new();
        for l in &nz_lines {
            *net_by_acct.entry(l.account_id).or_insert(0) += i128::from(l.debit) - i128::from(l.credit);
        }
        if net_by_acct.values().all(|&net| net == 0) {
            return Err(StoreError::Integrity("Illegal wash/self-posting journal move: every account nets to zero".to_owned()));
        }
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
                (matches!(l.account_id, 1400..=1499) && l.account_id != ChartAccounts::SKR04.bank_clearing)
                    || matches!(l.account_id, 3800..=3899)
            } else {
                matches!(l.account_id, 1570..=1579 | 1761 | 1766 | 1770..=1799)
            });
            let touches_sale = draft.lines.iter().filter(|l| nz(l)).any(|l| if is_skr04 {
                l.account_id == 1200 || (4000..5000).contains(&l.account_id) || (3800..3900).contains(&l.account_id)
            } else {
                l.account_id == 1400 || (8000..9000).contains(&l.account_id) || (1770..1800).contains(&l.account_id)
            });
            let touches_purchase = draft.lines.iter().filter(|l| nz(l)).any(|l| if is_skr04 {
                l.account_id == 3300
                    || (5000..7000).contains(&l.account_id)
                    || ((1400..1500).contains(&l.account_id) && l.account_id != ChartAccounts::SKR04.bank_clearing)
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
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let booking_date = if (19_900_101..=21_001_231).contains(&posted.period_id) {
            format!("{:04}-{:02}-{:02}", posted.period_id / 10_000, (posted.period_id / 100) % 100, posted.period_id % 100)
        } else if (199_001..=210_012).contains(&posted.period_id) {
            let ym = format!("{:04}-{:02}", posted.period_id / 100, posted.period_id % 100);
            if today.starts_with(&ym) { today } else { format!("{ym}-01") }
        } else { today };
        tx.execute(
            "INSERT INTO journal_moves (company_id, period_id, state, reference, booking_date, source_model, source_id, created_at)
             VALUES (?1, ?2, 'posted', ?3, ?4, ?5, ?6, ?7)",
            params![to_i64(posted.company_id)?, to_i64(posted.period_id)?, posted.reference, booking_date, source_model, source_id, now],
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
        let (eff_spec, is_ku) = self.enforce_kleinunternehmer_invoice_for_period(company_id, period_id, spec)?;
        let comp = self.get_company(company_id)?;
        let seller_vat = eff_spec.seller_vat_id.trim();
        let seller_stnr = comp.steuernummer.trim();
        if seller_vat.is_empty() && seller_stnr.is_empty() {
            return Err(StoreError::Integrity("German § 14 Abs. 4 Nr. 2 UStG requires seller USt-IdNr. (BT-31) or Steuernummer (BT-32) before posting an invoice".to_owned()));
        }
        let is_intra_eu_b2b = statera_core::hospitality::is_eu_non_de_vat_id(&eff_spec.buyer_vat_id);
        if is_intra_eu_b2b && seller_vat.is_empty() {
            return Err(StoreError::Integrity("Intra-EU B2B invoice requires seller EU USt-IdNr. (BT-31) under § 14a UStG".to_owned()));
        }
        let is_skr04 = self.company_is_skr04(company_id)?;
        let is_export = !is_ku && !is_intra_eu_b2b && is_third_country_export_ref(&eff_spec.buyer_vat_id, &eff_spec.buyer_reference);
        let (draft, _) = build_de_invoice_move_classified(0, company_id, period_id, &eff_spec, is_skr04, is_ku);
        let mut ext = crate::german::DeInvoiceExtended::from_base(eff_spec);
        if is_ku { ext.zero_vat_category = crate::german::ZeroVatCategory::KleinunternehmerE; }
        else if is_intra_eu_b2b && ext.base.lines.iter().all(|l| l.rate_bps == 0) { ext.zero_vat_category = crate::german::ZeroVatCategory::IntraEuK; }
        else if is_export && ext.base.lines.iter().all(|l| l.rate_bps == 0) { ext.zero_vat_category = crate::german::ZeroVatCategory::ExportG; }
        if !seller_stnr.is_empty() { seller_stnr.clone_into(&mut ext.seller_tax_number); }
        if !comp.hrb_ref.trim().is_empty() { comp.hrb_ref.trim().clone_into(&mut ext.seller_legal_id); } else if ext.base.seller_vat_id.trim().is_empty() { ext.seller_id = format!("STATERA-CO-{}", comp.id); }
        if !comp.street.trim().is_empty() { comp.street.trim().clone_into(&mut ext.seller_street); }
        if !comp.postal_code.trim().is_empty() { comp.postal_code.trim().clone_into(&mut ext.seller_postal_code); }
        if !comp.city.trim().is_empty() { comp.city.trim().clone_into(&mut ext.seller_city); }
        if !comp.country.trim().is_empty() { comp.country.trim().clone_into(&mut ext.seller_country); }
        if !comp.iban.trim().is_empty() { ext.seller_iban = comp.iban.trim().replace(' ', ""); }
        if !comp.phone.trim().is_empty() { comp.phone.trim().clone_into(&mut ext.seller_contact_phone); }
        if !comp.email.trim().is_empty() { comp.email.trim().clone_into(&mut ext.seller_contact_email); }
        if let Ok(contacts) = self.list_crm_contacts(company_id) && let Some(c) = contacts.into_iter().find(|c| c.name.eq_ignore_ascii_case(&ext.base.buyer_name)) {
            if !c.email_lower.trim().is_empty() { ext.buyer_email = c.email_lower; }
            if let Ok(metas) = self.list_contact_metas() && let Some(meta) = metas.into_iter().find(|m| m.contact_id == c.id) && let Ok(cf) = serde_json::from_str::<serde_json::Value>(&meta.custom_fields_json) {
                if let Some(s) = cf.get("street").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_street); }
                if let Some(s) = cf.get("city").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_city); }
                if let Some(s) = cf.get("postal_code").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_postal_code); }
            }
        }
        let xml = match crate::german::validate_xrechnung_br_de(&ext) {
            Ok(()) => crate::german::render_xrechnung_ubl_extended(&ext),
            Err(msg) if self.is_latched_de_prod()? => return Err(StoreError::Integrity(msg)),
            Err(_) => String::new(),
        };
        let res = self.post_journal_move(idempotency_key, &draft)?;
        Ok((res, xml))
    }

    pub fn reverse_journal_move(&mut self, idempotency_key: &str, original_move_id: u64) -> Result<PostResult, StoreError> {
        let orig = self.get_journal_move(original_move_id)?;
        self.reverse_journal_move_in_period(idempotency_key, original_move_id, orig.period_id)
    }

    pub fn reverse_journal_move_in_period(&mut self, idempotency_key: &str, original_move_id: u64, target_period_id: PeriodId) -> Result<PostResult, StoreError> {
        let orig = self.get_journal_move(original_move_id)?;
        let seen: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM seen_commands WHERE company_id = ?1 AND kind = 'ledger.post' AND idempotency_key = ?2",
            params![to_i64(orig.company_id)?, idempotency_key],
            |r| r.get(0),
        )?;
        if seen == 0 {
            let already: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM journal_moves WHERE company_id = ?1 AND (reference LIKE ?2 OR reference = ?3)",
                params![to_i64(orig.company_id)?, format!("REVERSAL OF #{original_move_id} %"), format!("STORNO-{}", orig.reference)],
                |r| r.get(0),
            )?;
            let credited_ord: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM sales_orders WHERE company_id = ?1 AND invoice_move_id = ?2 AND state = 'credited'",
                params![to_i64(orig.company_id)?, to_i64(original_move_id)?],
                |r| r.get(0),
            )?;
            if already > 0 || credited_ord > 0 {
                return Err(StoreError::Conflict(format!("journal move #{original_move_id} has already been reversed")));
            }
        }
        let orig_source_model: Option<String> = self.conn
            .query_row("SELECT source_model FROM journal_moves WHERE id = ?1", params![to_i64(original_move_id)?], |r| r.get(0))
            .optional()?.flatten();
        let mut rev_draft = build_reversal_draft(0, &orig)?;
        rev_draft.period_id = target_period_id;
        // Preserve `source_model` (so `hgb_consolidation` reversals stay excluded from standalone books)
        // while keeping `source_id = None` so reversing externally migrated moves never hits `idx_journal_moves_ext` UNIQUE.
        self.post_journal_move_with_source(idempotency_key, &rev_draft, orig_source_model.as_deref(), None)
    }

    /// Import CAMT.053 bank entries idempotently using `bank_tx_id` as the external command key
    /// and the company's German chart of accounts (`SKR03` vs `SKR04`/`SKR42`).
    pub fn import_camt053_entries(&mut self, company_id: CompanyId, period_id: PeriodId, entries: &[Camt053Entry]) -> Result<(u64, u64), StoreError> {
        let is_skr04 = self.company_is_skr04(company_id)?;
        let (bank_code, receivable_code, payable_code) = if is_skr04 { (1800, 1200, 3300) } else { (1200, 1400, 1600) };
        let (mut committed, mut duplicates) = (0_u64, 0_u64);
        for e in entries {
            let key = format!("camt053:{company_id}:{}", e.bank_tx_id);
            let lines = if e.is_credit {
                vec![
                    JournalLine { company_id, account_id: bank_code, debit: e.amount_minor, credit: 0, label: format!("Bank CRDT {}", e.remittance_info) },
                    JournalLine { company_id, account_id: receivable_code, debit: 0, credit: e.amount_minor, label: format!("Clear AR {}", e.remittance_info) },
                ]
            } else {
                vec![
                    JournalLine { company_id, account_id: payable_code, debit: e.amount_minor, credit: 0, label: format!("Clear AP {}", e.remittance_info) },
                    JournalLine { company_id, account_id: bank_code, debit: 0, credit: e.amount_minor, label: format!("Bank DBIT {}", e.remittance_info) },
                ]
            };
            let entry_period_id = e.booking_date.trim().get(..10)
                .filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-')
                .and_then(|d| d.replace('-', "").parse::<u64>().ok())
                .filter(|&p| (19_900_101..=21_001_231).contains(&p)).unwrap_or(period_id);
            let draft = JournalMove { id: 0, company_id, period_id: entry_period_id, state: MoveState::Draft, reference: e.bank_tx_id.clone(), lines };
            match self.post_journal_move(&key, &draft)?.outcome {
                ApplyOutcome::Committed => committed += 1,
                ApplyOutcome::DuplicateNoop => duplicates += 1,
                ApplyOutcome::RejectedUnbalanced => {}
            }
        }
        Ok((committed, duplicates))
    }

    pub fn get_journal_move(&self, move_id: u64) -> Result<JournalMove, StoreError> {
        let header: Option<(i64, i64, String, String)> = self.conn.query_row(
            "SELECT company_id, period_id, state, reference FROM journal_moves WHERE id = ?1",
            params![to_i64(move_id)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).optional()?;
        let (company_id, period_id, state_str, reference) = header.ok_or_else(|| StoreError::NotFound(format!("journal move #{move_id}")))?;
        let state = match state_str.as_str() {
            "draft" => MoveState::Draft, "posted" => MoveState::Posted, "cancelled" => MoveState::Cancelled,
            other => return Err(StoreError::Integrity(format!("corrupt journal_moves.state '{other}'"))),
        };
        let mut stmt = self.conn.prepare("SELECT company_id, account_id, debit_minor, credit_minor, label FROM journal_lines WHERE move_id = ?1 ORDER BY id ASC")?;
        let mut lines = Vec::new();
        for r in stmt.query_map(params![to_i64(move_id)?], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?)))? {
            let (cid, aid, deb, cred, label) = r?;
            lines.push(JournalLine { company_id: to_u64(cid)?, account_id: to_u64(aid)?, debit: to_u64(deb)?, credit: to_u64(cred)?, label });
        }
        Ok(JournalMove { id: move_id, company_id: to_u64(company_id)?, period_id: to_u64(period_id)?, state, reference, lines })
    }

    pub fn list_journal_moves(&self, company_id: CompanyId) -> Result<Vec<JournalMove>, StoreError> {
        let mut stmt = self.conn.prepare("SELECT id FROM journal_moves WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt.query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?.into_iter().map(to_u64).collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_journal_move(id)).collect()
    }
    pub fn list_standalone_journal_moves(&self, company_id: CompanyId) -> Result<Vec<JournalMove>, StoreError> {
        let mut stmt = self.conn.prepare("SELECT id FROM journal_moves WHERE company_id = ?1 AND COALESCE(source_model, '') != 'hgb_consolidation' ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt.query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?.into_iter().map(to_u64).collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_journal_move(id)).collect()
    }
    pub fn journal_move_booking_dates(&self, company_id: CompanyId) -> Result<std::collections::HashMap<u64, String>, StoreError> {
        let mut stmt = self.conn.prepare("SELECT id, booking_date, created_at FROM journal_moves WHERE company_id = ?1")?;
        let mut out = std::collections::HashMap::new();
        for row in stmt.query_map(params![to_i64(company_id)?], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
            let (id, bd, ca) = row?;
            if let Ok(u) = to_u64(id) { out.insert(u, if bd.trim().is_empty() { crate::slice9::rfc3339_to_berlin_date(&ca) } else { bd }); }
        }
        Ok(out)
    }
    pub fn trial_balance(&self, company_id: CompanyId) -> Result<Vec<TrialBalanceRow>, StoreError> { self.trial_balance_for_year(company_id, None) }
    pub fn trial_balance_for_year(&self, company_id: CompanyId, fiscal_year: Option<u32>) -> Result<Vec<TrialBalanceRow>, StoreError> { self.trial_balance_for_year_mode(company_id, fiscal_year, false) }
    fn trial_balance_for_year_mode(&self, company_id: CompanyId, fiscal_year: Option<u32>, include_consol: bool) -> Result<Vec<TrialBalanceRow>, StoreError> {
        let (month_min, month_max, day_min, day_max) = if let Some(y) = fiscal_year { let y64 = i64::from(y); (y64 * 100 + 1, y64 * 100 + 12, y64 * 10_000 + 101, y64 * 10_000 + 1231) } else { (0, i64::MAX, 0, i64::MAX) };
        let mut stmt = self.conn.prepare(
            "SELECT l.account_id, COALESCE(a.name_en, 'Account ' || l.account_id), SUM(l.debit_minor), SUM(l.credit_minor)
             FROM journal_lines l JOIN journal_moves m ON m.id = l.move_id LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
             WHERE m.company_id = ?1 AND m.state = 'posted' AND (?6 = 1 OR COALESCE(m.source_model, '') != 'hgb_consolidation') AND ((m.period_id BETWEEN ?2 AND ?3) OR (m.period_id BETWEEN ?4 AND ?5))
             GROUP BY l.account_id ORDER BY l.account_id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, month_min, month_max, day_min, day_max, i64::from(include_consol)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)))?;
        let mut out = Vec::new();
        for r in rows { let (aid, name, deb, cred) = r?; let code = to_u64(aid)?; out.push(TrialBalanceRow { account_id: code, code, name, debit_minor: to_u64(deb)?, credit_minor: to_u64(cred)? }); }
        Ok(out)
    }
    pub fn consolidated_trial_balance(&self, allowed_companies: &[CompanyId]) -> Result<Vec<TrialBalanceRow>, StoreError> {
        let mut controlled: Vec<CompanyId> = self.controlled_company_ids()?.into_iter().filter(|id| allowed_companies.contains(id)).collect();
        controlled.sort_unstable();
        if controlled.is_empty() { return Ok(Vec::new()); }
        let mut first_chart: Option<(CompanyId, bool)> = None;
        for &cid in &controlled {
            let is_04 = self.company_is_skr04(cid)?;
            if let Some((prev, prev_04)) = first_chart && prev_04 != is_04 {
                return Err(StoreError::Conflict(format!("Cannot consolidate mixed SKR03 and SKR04/SKR42 entities (#{prev} vs #{cid}): account 1200 collides between Bank and Accounts Receivable")));
            }
            first_chart = Some((cid, is_04));
        }
        let mut by_code: std::collections::BTreeMap<u64, TrialBalanceRow> = std::collections::BTreeMap::new();
        for cid in controlled {
            for row in self.trial_balance_for_year_mode(cid, None, true)? {
                by_code.entry(row.code).and_modify(|acc| { acc.debit_minor = acc.debit_minor.saturating_add(row.debit_minor); acc.credit_minor = acc.credit_minor.saturating_add(row.credit_minor); }).or_insert(row);
            }
        }
        Ok(by_code.into_values().collect())
    }
}

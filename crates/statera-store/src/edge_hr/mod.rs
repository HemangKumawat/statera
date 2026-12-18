//! Wave 3.3 Offline-First Edge POS Delta Sync (`ML-DSA-65` + per-Kasse TSE),
//! Staff Kiosk Timeclock (`L10` ArbZG/MiLoG, `L11` Cross-Entity Minijob over parameterized cap,
//! `§ 3b EStG` night/Sunday/holiday surcharges, **DATEV LODAS** export), Leave/eAU overlap guard,
//! and Expenses (`O3, O5, O7, O8`).

pub mod service_desk;

use std::fmt::Write as _;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::enterprise_math::{
    ArbzgVerdict, EntityWage, MinijobVerdict, evaluate_minijob_cap, evaluate_shift_compliance,
};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::{sha3_256_hex, sign_detached, verify_detached};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgePosReceipt {
    pub local_receipt_uid: String,
    pub kasse_client_id: String,
    pub tse_counter: u64,
    pub net_19_minor: MinorUnits,
    pub vat_19_minor: MinorUnits,
    pub net_7_minor: MinorUnits,
    pub vat_7_minor: MinorUnits,
    pub tip_minor: MinorUnits,
    pub change_minor: MinorUnits,
    pub voucher_redeemed_minor: MinorUnits,
    pub promo_discount_minor: MinorUnits,
    pub cash_paid_minor: MinorUnits,
    pub card_paid_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgePosSyncReport {
    pub synced_new: u64,
    pub skipped_duplicates: u64,
    pub highest_tse_counter: u64,
    pub total_net_minor: MinorUnits,
    pub total_vat_minor: MinorUnits,
    pub total_tip_minor: MinorUnits,
    pub signature_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayrollSettingsRow {
    pub minijob_cap_minor: MinorUnits,
    pub warn_margin_minor: MinorUnits,
    pub night_surcharge_bps: u64,
    pub sunday_surcharge_bps: u64,
    pub holiday_surcharge_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffClockInput {
    pub company_id: CompanyId,
    pub worker_id: u64,
    pub work_date: String,
    pub net_work_mins: u64,
    pub break_mins: u64,
    pub rest_since_prior_mins: u64,
    pub night_mins: u64,
    pub sunday_mins: u64,
    pub holiday_mins: u64,
    pub hospitality_exception: bool,
    pub days_lag_to_record: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffClockResult {
    pub entry_id: u64,
    pub arbzg_verdict: ArbzgVerdict,
    pub gross_minor: MinorUnits,
    pub tax_free_surcharge_minor: MinorUnits,
    pub cross_entity_month_gross_minor: MinorUnits,
    pub minijob_verdict: MinijobVerdict,
}

impl StateraDb {
    fn ensure_edge_hr_accounts(&self, company_id: CompanyId, ca: &crate::db::ledger::ChartAccounts) -> Result<(), StoreError> {
        for (id, name, kind) in [
            (ca.cash, "Kasse (Bargeld)", "asset"),
            (ca.bank, "Bank / EC-Karten", "asset"),
            (ca.bank_clearing, "Geldtransit / Wechselgeld", "asset"),
            (ca.ap, "Verbindlichkeiten (Mitarbeiter/Auslagen)", "liability"),
            (ca.output_vat7, "USt 7%", "liability"),
            (ca.output_vat19, "USt 19%", "liability"),
            (ca.input_vat19, "Vorsteuer 19%", "asset"),
            (ca.input_vat7, "Vorsteuer 7%", "asset"),
            (ca.voucher_liability, "Gutscheine / Anzahlungen", "liability"),
            (ca.tip_clearing, "Trinkgeld durchlaufend § 3 Nr. 51 EStG", "liability"),
            (ca.travel_expense, "Reisekosten / Spesen", "expense"),
            (ca.rev7, "Erloese 7%", "revenue"),
            (ca.rev19, "Erloese 19%", "revenue"),
        ] {
            self.conn.execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, ?3, ?3, ?4)",
                params![to_i64(company_id)?, to_i64(id)?, name, kind],
            )?;
        }
        Ok(())
    }

    /// Sign an offline Edge POS batch payload bound cryptographically to `company_id` via `ML-DSA-65`.
    pub fn sign_edge_pos_batch(
        &self,
        company_id: CompanyId,
        receipts: &[EdgePosReceipt],
    ) -> Result<(Vec<u8>, String), StoreError> {
        let payload = serde_json::to_vec(receipts)
            .map_err(|e| StoreError::Conflict(format!("serialize edge batch: {e}")))?;
        let kp = self.active_audit_keypair()?;
        let mut msg = format!("statera.edge_pos.v2|c={company_id}|").into_bytes();
        msg.extend_from_slice(&payload);
        let sig_hex = sign_detached(&kp, &msg)?;
        Ok((payload, sig_hex))
    }

    /// Sync an offline Edge POS receipt batch into Primary GL:
    /// - Verifies `ML-DSA-65` batch signature bound to `company_id` (prevents cross-tenant replay),
    /// - Enforces strictly monotonic per-Kasse TSE counters for new receipts,
    /// - Deduplicates idempotently by `(company_id, local_receipt_uid)` (`0` duplicates on replay),
    /// - Posts balanced GL splitting 19%/7% VAT, vouchers, promotions, split tender (cash+card),
    ///   and `§ 3 Nr. 51 EStG` tax-free `Trinkgeld`.
    pub fn sync_edge_pos_batch(
        &mut self,
        company_id: CompanyId,
        payload_bytes: &[u8],
        signature_hex: &str,
    ) -> Result<EdgePosSyncReport, StoreError> {
        let kp = self.active_audit_keypair()?;
        let mut msg = format!("statera.edge_pos.v2|c={company_id}|").into_bytes();
        msg.extend_from_slice(payload_bytes);
        if !verify_detached(&kp.public_key_hex, &msg, signature_hex).unwrap_or(false) {
            return Err(StoreError::Conflict("Edge POS ML-DSA-65 batch signature invalid for company".to_owned()));
        }
        let receipts: Vec<EdgePosReceipt> = serde_json::from_slice(payload_bytes)
            .map_err(|e| StoreError::Conflict(format!("invalid edge pos batch JSON: {e}")))?;
        self.run_atomic_tx("sync_edge_pos_batch", |db| {
            let ca = db.chart_accounts(company_id)?;
            db.ensure_edge_hr_accounts(company_id, &ca)?;
            let (mut synced_new, mut skipped, mut max_ctr) = (0_u64, 0_u64, 0_u64);
            let (mut sum_net, mut sum_vat, mut sum_tip) = (0_u64, 0_u64, 0_u64);
            let period_id = current_period_id();
            let now = Utc::now().to_rfc3339();

            for r in receipts {
                let exists: Option<i64> = db.conn.query_row(
                    "SELECT tse_counter FROM edge_pos_sync_log WHERE company_id = ?1 AND local_receipt_uid = ?2",
                    params![to_i64(company_id)?, &r.local_receipt_uid], |row| row.get(0),
                ).optional()?;
                if let Some(ctr) = exists {
                    skipped += 1;
                    max_ctr = max_ctr.max(to_u64(ctr)?);
                    continue;
                }
                let prev_max: i64 = db.conn.query_row(
                    "SELECT COALESCE(MAX(tse_counter), 0) FROM edge_pos_sync_log WHERE company_id = ?1 AND kasse_client_id = ?2",
                    params![to_i64(company_id)?, &r.kasse_client_id], |row| row.get(0),
                )?;
                if r.tse_counter <= to_u64(prev_max)? {
                    return Err(StoreError::Conflict(format!(
                        "non-monotonic TSE counter {} for Kasse {} (prev={prev_max})", r.tse_counter, r.kasse_client_id
                    )));
                }
                let total_net = r.net_19_minor.saturating_add(r.net_7_minor);
                let total_vat = r.vat_19_minor.saturating_add(r.vat_7_minor);
                let total_credits = total_net.saturating_add(total_vat).saturating_add(r.tip_minor);
                let total_debits = r.cash_paid_minor.saturating_add(r.card_paid_minor).saturating_add(r.voucher_redeemed_minor);
                if total_debits != total_credits {
                    return Err(StoreError::Conflict(format!(
                        "Edge POS receipt {} tender {} != revenue+vat+tip {}", r.local_receipt_uid, total_debits, total_credits
                    )));
                }
                let mut lines = Vec::new();
                if r.cash_paid_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.cash, debit: r.cash_paid_minor, credit: 0, label: format!("Cash POS {}", r.local_receipt_uid) }); }
                if r.card_paid_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.bank, debit: r.card_paid_minor, credit: 0, label: format!("Card POS {}", r.local_receipt_uid) }); }
                if r.voucher_redeemed_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.voucher_liability, debit: r.voucher_redeemed_minor, credit: 0, label: format!("Voucher redeem {}", r.local_receipt_uid) }); }
                if r.net_19_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.rev19, debit: 0, credit: r.net_19_minor, label: format!("POS 19% net {}", r.local_receipt_uid) }); }
                if r.vat_19_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.output_vat19, debit: 0, credit: r.vat_19_minor, label: format!("POS 19% VAT {}", r.local_receipt_uid) }); }
                if r.net_7_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.rev7, debit: 0, credit: r.net_7_minor, label: format!("POS 7% net {}", r.local_receipt_uid) }); }
                if r.vat_7_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.output_vat7, debit: 0, credit: r.vat_7_minor, label: format!("POS 7% VAT {}", r.local_receipt_uid) }); }
                if r.tip_minor > 0 { lines.push(JournalLine { company_id, account_id: ca.tip_clearing, debit: 0, credit: r.tip_minor, label: format!("Trinkgeld § 3 Nr. 51 {}", r.local_receipt_uid) }); }
                let mv = db.post_journal_move(&format!("C{company_id}:EDGE-POS-{}", r.local_receipt_uid), &JournalMove {
                    id: 0, company_id, period_id, state: MoveState::Draft, reference: format!("EDGE-POS-{}", r.local_receipt_uid), lines,
                })?;
                if mv.outcome == statera_core::idempotency::ApplyOutcome::DuplicateNoop {
                    skipped += 1;
                    continue;
                }
                let pay_method = match (r.cash_paid_minor > 0, r.card_paid_minor > 0) {
                    (true, true) => "split", (true, false) => "cash", (false, true) => "card", (false, false) => "voucher",
                };
                db.conn.execute(
                    "INSERT INTO edge_pos_sync_log
                        (company_id, kasse_client_id, local_receipt_uid, tse_counter, net_minor, vat_minor,
                         tip_minor, change_minor, voucher_minor, promo_discount_minor, payment_method, signature_hex, gl_move_id, synced_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                    params![
                        to_i64(company_id)?, &r.kasse_client_id, &r.local_receipt_uid, to_i64(r.tse_counter)?,
                        to_i64(total_net)?, to_i64(total_vat)?, to_i64(r.tip_minor)?, to_i64(r.change_minor)?,
                        to_i64(r.voucher_redeemed_minor)?, to_i64(r.promo_discount_minor)?, pay_method,
                        signature_hex, to_i64(mv.move_id.unwrap_or(0))?, &now,
                    ],
                )?;
                synced_new += 1;
                max_ctr = max_ctr.max(r.tse_counter);
                sum_net = sum_net.saturating_add(total_net);
                sum_vat = sum_vat.saturating_add(total_vat);
                sum_tip = sum_tip.saturating_add(r.tip_minor);
            }

            Ok(EdgePosSyncReport {
                synced_new, skipped_duplicates: skipped, highest_tse_counter: max_ctr,
                total_net_minor: sum_net, total_vat_minor: sum_vat, total_tip_minor: sum_tip,
                signature_verified: true,
            })
        })
    }

    /// Update parameterized payroll constants (`minijob_cap_minor`, `§ 3b EStG` surcharge rates).
    pub fn upsert_payroll_settings(&self, s: &PayrollSettingsRow) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO payroll_settings (id, minijob_cap_minor, warn_margin_minor, night_surcharge_bps, sunday_surcharge_bps, holiday_surcharge_bps, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                minijob_cap_minor = excluded.minijob_cap_minor,
                warn_margin_minor = excluded.warn_margin_minor,
                night_surcharge_bps = excluded.night_surcharge_bps,
                sunday_surcharge_bps = excluded.sunday_surcharge_bps,
                holiday_surcharge_bps = excluded.holiday_surcharge_bps,
                updated_at = excluded.updated_at",
            params![
                to_i64(s.minijob_cap_minor)?,
                to_i64(s.warn_margin_minor)?,
                to_i64(s.night_surcharge_bps)?,
                to_i64(s.sunday_surcharge_bps)?,
                to_i64(s.holiday_surcharge_bps)?,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn get_payroll_settings(&self) -> Result<PayrollSettingsRow, StoreError> {
        let row: Option<(i64, i64, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT minijob_cap_minor, warn_margin_minor, night_surcharge_bps, sunday_surcharge_bps, holiday_surcharge_bps
                 FROM payroll_settings WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        Ok(if let Some((cap_m, warn_m, night_b, sun_b, hol_b)) = row {
            PayrollSettingsRow {
                minijob_cap_minor: to_u64(cap_m)?,
                warn_margin_minor: to_u64(warn_m)?,
                night_surcharge_bps: to_u64(night_b)?,
                sunday_surcharge_bps: to_u64(sun_b)?,
                holiday_surcharge_bps: to_u64(hol_b)?,
            }
        } else {
            let today = Utc::now().format("%Y-%m-%d").to_string();
            let rp = statera_core::statutory_rules::embedded_de_rulepack();
            let active = statera_core::statutory_rules::resolve_mindestlohn(&rp, &today);
            PayrollSettingsRow {
                minijob_cap_minor: active.minijob_cap_minor,
                warn_margin_minor: 5_000,
                night_surcharge_bps: 2_500,
                sunday_surcharge_bps: 5_000,
                holiday_surcharge_bps: 12_500,
            }
        })
    }

    /// Register a worker (shared across group entities so cross-entity Minijob aggregation works automatically).
    /// Enforces the active effective-dated German statutory `Mindestlohn` (`€13.90` 2026 -> `€14.60` 2027).
    pub fn register_staff_worker(
        &self,
        full_name: &str,
        kiosk_pin: &str,
        minijob_flag: bool,
        hourly_rate_minor: MinorUnits,
        personal_nr: &str,
    ) -> Result<u64, StoreError> {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let rp = statera_core::statutory_rules::embedded_de_rulepack();
        let active = statera_core::statutory_rules::resolve_mindestlohn(&rp, &today);
        if hourly_rate_minor > 0
            && statera_core::statutory_rules::eval_mindestlohn(&rp, &today, hourly_rate_minor)
                == statera_core::statutory_rules::WageCheckDecision::RejectBelowMindestlohn
        {
            return Err(StoreError::Integrity(format!(
                "Hourly wage €{:.2} is below active statutory German Mindestlohn €{:.2}/h ({})",
                f64::from(u32::try_from(hourly_rate_minor).unwrap_or(u32::MAX)) / 100.0,
                f64::from(u32::try_from(active.hourly_minor).unwrap_or(u32::MAX)) / 100.0,
                active.source
            )));
        }
        let pin_hash = sha3_256_hex(kiosk_pin.as_bytes());
        self.conn.execute(
            "INSERT INTO staff_workers (full_name, pin_sha3_hex, minijob_flag, hourly_rate_minor, tax_class, personal_nr, created_at)
             VALUES (?1, ?2, ?3, ?4, 'I', ?5, ?6)
             ON CONFLICT(personal_nr) DO UPDATE SET hourly_rate_minor = excluded.hourly_rate_minor, minijob_flag = excluded.minijob_flag",
            params![full_name, pin_hash, i64::from(minijob_flag), to_i64(hourly_rate_minor)?, personal_nr, Utc::now().to_rfc3339()],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM staff_workers WHERE personal_nr = ?1",
            params![personal_nr],
            |r| r.get(0),
        )?;
        to_u64(id)
    }

    /// Record approved vacation or eAU sick leave (which blocks overlapping shift clock-ins).
    pub fn record_staff_leave(
        &self,
        company_id: CompanyId,
        worker_id: u64,
        kind: &str,
        start_date: &str,
        end_date: &str,
        eau_ref: &str,
    ) -> Result<u64, StoreError> {
        self.conn.execute(
            "INSERT INTO staff_leave_requests (company_id, worker_id, kind, start_date, end_date, eau_ref, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'approved', ?7)",
            params![
                to_i64(company_id)?,
                to_i64(worker_id)?,
                kind,
                start_date,
                end_date,
                eau_ref,
                Utc::now().to_rfc3339(),
            ],
        )?;
        to_u64(self.conn.last_insert_rowid())
    }

    /// Record a staff kiosk shift enforcing:
    /// 1. Approved leave / eAU overlap rejection,
    /// 2. `ArbZG` (`10h` max, breaks, `11h`/`10h` rest) + `§ 17 MiLoG` (`<= 7d` lag),
    /// 3. `§ 3b EStG` tax-free night/Sunday/holiday surcharges,
    /// 4. Cross-entity Minijob monthly aggregation over parameterized `minijob_cap_minor`.
    pub fn record_staff_shift(&self, inp: &StaffClockInput) -> Result<StaffClockResult, StoreError> {
        self.record_staff_shift_scoped(inp, None)
    }

    /// Record a staff shift enforcing canonical `YYYY-MM-DD`, minute/overflow bounds, and optional tenant isolation.
    pub fn record_staff_shift_scoped(&self, inp: &StaffClockInput, allowed_companies: Option<&[CompanyId]>) -> Result<StaffClockResult, StoreError> {
        let work_date = inp.work_date.trim();
        let valid_date = work_date.len() == 10
            && chrono::NaiveDate::parse_from_str(work_date, "%Y-%m-%d").is_ok();
        if !valid_date {
            return Err(StoreError::Integrity(format!("work_date '{work_date}' must be canonical YYYY-MM-DD")));
        }
        if inp.net_work_mins > 1440
            || inp.night_mins > inp.net_work_mins
            || inp.sunday_mins > inp.net_work_mins
            || inp.holiday_mins > inp.net_work_mins
        {
            return Err(StoreError::Integrity("shift minutes exceed 24h or surcharge minutes exceed net_work_mins".to_owned()));
        }
        if let Some(allowed) = allowed_companies {
            let mut stmt = self.conn.prepare(
                "SELECT company_id FROM staff_time_entries WHERE worker_id = ?1
                 UNION SELECT company_id FROM staff_leave_requests WHERE worker_id = ?1",
            )?;
            let foreign = stmt
                .query_map(params![to_i64(inp.worker_id)?], |r| r.get::<_, i64>(0))?
                .filter_map(|r| r.ok().and_then(|v| u64::try_from(v).ok()))
                .any(|c| !allowed.contains(&c));
            if foreign {
                return Err(StoreError::Forbidden(format!("worker #{} belongs to an unauthorized legal entity", inp.worker_id)));
            }
        }
        let on_leave = self.conn.query_row(
            "SELECT 1 FROM staff_leave_requests WHERE worker_id = ?1 AND status = 'approved' AND start_date <= ?2 AND end_date >= ?2 LIMIT 1",
            params![to_i64(inp.worker_id)?, work_date],
            |_| Ok(true),
        ).optional()?.unwrap_or(false);
        if on_leave {
            return Err(StoreError::Conflict(format!("shift blocked: worker {} has approved leave/eAU covering {work_date}", inp.worker_id)));
        }
        let verdict = evaluate_shift_compliance(inp.net_work_mins, inp.break_mins, inp.rest_since_prior_mins, inp.hospitality_exception, inp.days_lag_to_record);
        let hourly_rate: i64 = self.conn.query_row("SELECT hourly_rate_minor FROM staff_workers WHERE id = ?1", params![to_i64(inp.worker_id)?], |r| r.get(0))?;
        let rate_u = to_u64(hourly_rate)?;
        let settings = self.get_payroll_settings()?;
        let gross_minor = u64::try_from((u128::from(rate_u) * u128::from(inp.net_work_mins)) / 60)
            .map_err(|_| StoreError::Integrity("shift gross wage overflow".to_owned()))?;
        let sc = |mins: u64, bps: u64| -> Result<MinorUnits, StoreError> {
            u64::try_from((u128::from(rate_u) * u128::from(mins) * u128::from(bps)) / 600_000)
                .map_err(|_| StoreError::Integrity("shift surcharge overflow".to_owned()))
        };
        let tax_free_surcharge = sc(inp.night_mins, settings.night_surcharge_bps)?
            .checked_add(sc(inp.sunday_mins, settings.sunday_surcharge_bps)?)
            .and_then(|v| sc(inp.holiday_mins, settings.holiday_surcharge_bps).ok().and_then(|h| v.checked_add(h)))
            .ok_or_else(|| StoreError::Integrity("shift surcharge total overflow".to_owned()))?;
        let month_key = work_date.get(0..7).unwrap_or("2026-01").to_owned();
        self.conn.execute(
            "INSERT INTO staff_time_entries (company_id, worker_id, work_date, month_key, net_work_mins, break_mins, rest_since_prior_mins,
                night_mins, sunday_mins, holiday_mins, hospitality_exception, days_lag_to_record, arbzg_verdict, gross_minor, tax_free_surcharge_minor, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![
                to_i64(inp.company_id)?, to_i64(inp.worker_id)?, work_date, &month_key,
                to_i64(inp.net_work_mins)?, to_i64(inp.break_mins)?, to_i64(inp.rest_since_prior_mins)?,
                to_i64(inp.night_mins)?, to_i64(inp.sunday_mins)?, to_i64(inp.holiday_mins)?,
                i64::from(inp.hospitality_exception), to_i64(inp.days_lag_to_record)?,
                verdict.as_str(), to_i64(gross_minor)?, to_i64(tax_free_surcharge)?, Utc::now().to_rfc3339(),
            ],
        )?;
        let entry_id = to_u64(self.conn.last_insert_rowid())?;
        let mut stmt = self.conn.prepare(
            "SELECT company_id, COALESCE(SUM(gross_minor), 0) FROM staff_time_entries WHERE worker_id = ?1 AND month_key = ?2 GROUP BY company_id",
        )?;
        let wages: Vec<EntityWage> = stmt
            .query_map(params![to_i64(inp.worker_id)?, &month_key], |r| {
                Ok(EntityWage { company_id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0), gross_minor: to_u64(r.get::<_, i64>(1)?).unwrap_or(0) })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|w| allowed_companies.is_none_or(|ac| ac.contains(&w.company_id)))
            .collect();
        let total_cross: MinorUnits = wages.iter().fold(0_u64, |a, w| a.saturating_add(w.gross_minor));
        let mj = evaluate_minijob_cap(settings.minijob_cap_minor, settings.warn_margin_minor, &wages);
        Ok(StaffClockResult { entry_id, arbzg_verdict: verdict, gross_minor, tax_free_surcharge_minor: tax_free_surcharge, cross_entity_month_gross_minor: total_cross, minijob_verdict: mj })
    }

    /// Generate a **DATEV LODAS** ASCII wage-data import file (`[Allgemein]` + `[Satzbeschreibung]` + `[Bewegungsdaten]`).
    pub fn export_datev_lodas(&self, company_id: CompanyId, month_key: &str) -> Result<String, StoreError> {
        let mut out = String::from(
            "[Allgemein]\r\nZiel=LODAS\r\nVersion_SST=1.0\r\nBeraterNr=1001\r\nMandantenNr=1\r\n\r\n\
             [Satzbeschreibung]\r\n1;u_lod_bwd_buchung_standard;pnr#bwd;la_eigene#bwd;bs_nr#bwd;wert#bwd;abrechnung_monat#bwd;\r\n\r\n\
             [Bewegungsdaten]\r\n",
        );
        let mut stmt = self.conn.prepare(
            "SELECT w.personal_nr, COALESCE(SUM(e.net_work_mins), 0), COALESCE(SUM(e.gross_minor), 0), COALESCE(SUM(e.tax_free_surcharge_minor), 0)
             FROM staff_time_entries e
             JOIN staff_workers w ON w.id = e.worker_id
             WHERE e.company_id = ?1 AND e.month_key = ?2
             GROUP BY w.personal_nr ORDER BY w.personal_nr",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, month_key], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
        })?;
        for row in rows {
            let (pnr, mins, gross, sur) = row?;
            let _ = write!(out, "1;{pnr};200;1;{}.{:02};{month_key};\r\n", gross / 100, gross.abs() % 100);
            if sur > 0 {
                let _ = write!(out, "1;{pnr};305;1;{}.{:02};{month_key};\r\n", sur / 100, sur.abs() % 100);
            }
            let _ = write!(out, ";hours_mins={mins}\r\n");
        }
        Ok(out)
    }
}

//! Restaurant POS floor-plan tables, open checks, and honest `FiscalMode` checkout (`D3`).

use std::collections::BTreeMap;

use chrono::{Datelike as _, Timelike as _, Utc};
use rusqlite::{TransactionBehavior, params};
use statera_core::pos::{PaymentMethod, PosReceiptInput, SessionState, TseProviderKind, TseStamp};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::slice9::{FiscalMode, PosCheckItem, PosTableRow};

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "explicit floor-plan table geometry")]
    pub fn upsert_pos_table(
        &mut self,
        company_id: CompanyId,
        venue_name: &str,
        floor_name: &str,
        table_number: u64,
        label: &str,
        seats: u64,
        x_pct: u64,
        y_pct: u64,
        shape: &str,
    ) -> Result<u64, StoreError> {
        self.conn_ref().execute(
            "INSERT INTO pos_tables
             (company_id, venue_name, floor_name, table_number, label, seats, x_pct, y_pct, shape, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'free')
             ON CONFLICT(company_id, venue_name, floor_name, table_number) DO UPDATE SET
               label = excluded.label, seats = excluded.seats, x_pct = excluded.x_pct, y_pct = excluded.y_pct, shape = excluded.shape",
            params![
                to_i64(company_id)?,
                venue_name,
                floor_name,
                to_i64(table_number)?,
                label,
                to_i64(seats)?,
                to_i64(x_pct)?,
                to_i64(y_pct)?,
                shape
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM pos_tables WHERE company_id = ?1 AND venue_name = ?2 AND floor_name = ?3 AND table_number = ?4",
            params![to_i64(company_id)?, venue_name, floor_name, to_i64(table_number)?],
            |r| r.get(0),
        )?;
        to_u64(id)
    }

    pub fn list_pos_tables(&self, company_id: CompanyId) -> Result<Vec<PosTableRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT t.id, t.venue_name, t.floor_name, t.table_number, t.label, t.seats,
                    t.x_pct, t.y_pct, t.shape, t.status,
                    COALESCE(c.guest_count, 0), COALESCE(c.note, ''), COALESCE(c.items_json, '[]')
             FROM pos_tables t
             LEFT JOIN pos_table_checks c ON c.table_id = t.id
             WHERE t.company_id = ?1
             ORDER BY t.venue_name ASC, t.floor_name ASC, t.table_number ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        let (today, _) = berlin_today_and_hhmm();
        let active_res = self.list_pos_table_reservations(company_id, None).unwrap_or_default();
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, floor_name, table_number, label, seats, x_pct, y_pct, shape, raw_status, guest_count, check_note, items_json) = item?;
            let tid = to_u64(id)?;
            let gc = to_u64(guest_count)?;
            let items: Vec<PosCheckItem> = serde_json::from_str(&items_json).unwrap_or_default();
            let check_total_minor: u64 = items
                .iter()
                .map(|i| i.unit_minor.saturating_mul(i.qty))
                .sum();
            let res_for_tbl = active_res
                .iter()
                .find(|r| r.table_id == tid && r.status == "seated")
                .or_else(|| active_res.iter().find(|r| r.table_id == tid && r.res_date == today && r.status == "booked"))
                .or_else(|| active_res.iter().find(|r| r.table_id == tid && r.status == "booked"))
                .cloned();
            let status = if !items.is_empty() || gc > 0 {
                "occupied".to_owned()
            } else if res_for_tbl.as_ref().is_some_and(|r| r.status == "booked" && r.res_date == today)
                || raw_status == "reserved"
            {
                "reserved".to_owned()
            } else {
                "free".to_owned()
            };
            out.push(PosTableRow {
                id: tid,
                company_id,
                venue_name,
                floor_name,
                table_number: to_u64(table_number)?,
                label,
                seats: to_u64(seats)?,
                x_pct: to_u64(x_pct)?,
                y_pct: to_u64(y_pct)?,
                shape,
                status,
                guest_count: gc,
                check_note,
                items,
                check_total_minor,
                active_reservation: res_for_tbl,
            });
        }
        Ok(out)
    }

    pub fn save_pos_table_check(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        guest_count: u64,
        note: &str,
        items: &[PosCheckItem],
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        let items_json = serde_json::to_string(items)?;
        let status = if items.is_empty() && guest_count == 0 {
            "free"
        } else {
            "occupied"
        };
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(table_id) DO UPDATE SET
               guest_count = excluded.guest_count, note = excluded.note, items_json = excluded.items_json, updated_at = excluded.updated_at",
            params![
                to_i64(table_id)?,
                to_i64(company_id)?,
                to_i64(guest_count)?,
                note,
                items_json,
                now
            ],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = ?1 WHERE company_id = ?2 AND id = ?3",
            params![status, to_i64(company_id)?, to_i64(table_id)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Checkout a restaurant POS table with honest `FiscalMode` enforcement (`D3`):
    /// - `DeProd` strictly refuses uncertified/missing BSI TSE stamps BEFORE any mutation.
    /// - `DevSandbox` stamps honestly as `SandboxUnverified` with `certified_bsi = false`.
    /// - Splits mixed VAT rates (`19%`, `7%`, `0%`) per check item rather than item 0.
    /// - Allows €0 payable after 100% gift-voucher redemption (never forces a €1 floor).
    #[expect(clippy::too_many_arguments, reason = "explicit checkout fiscal mode and certified TSE stamp")]
    pub fn checkout_pos_table(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        method: PaymentMethod,
        tip_minor: MinorUnits,
        voucher_code: Option<&str>,
        fiscal_mode: FiscalMode,
        certified_tse: Option<TseStamp>,
    ) -> Result<crate::slice34::PosReceiptRow, StoreError> {
        let tables = self.list_pos_tables(company_id)?;
        let Some(table) = tables.into_iter().find(|t| t.id == table_id) else {
            return Err(StoreError::NotFound(format!("pos table {table_id}")));
        };
        if table.check_total_minor == 0 {
            return Err(StoreError::Integrity(
                "Cannot checkout an empty table check".to_owned(),
            ));
        }

        let (is_german_fiscal, resolved_stamp) = match fiscal_mode {
            FiscalMode::DeProd => {
                let Some(stamp) = certified_tse else {
                    return Err(StoreError::Forbidden(
                        "German KassenSichV de_prod mode requires a certified BSI TSE stamp (Fiskaly Cloud v2 or Swissbit USB)".to_owned(),
                    ));
                };
                if !stamp.certified_bsi
                    || stamp.provider == TseProviderKind::SandboxUnverified
                    || stamp.tse_serial.trim().is_empty()
                    || stamp.signature_counter == 0
                {
                    return Err(StoreError::Forbidden(
                        "Uncertified or sandbox TSE stamp rejected in de_prod mode".to_owned(),
                    ));
                }
                (true, stamp)
            }
            FiscalMode::DevSandbox => {
                let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
                let stamp = certified_tse.unwrap_or_else(|| {
                    let serial = format!(
                        "SANDBOX-UNVERIFIED-{}",
                        table
                            .venue_name
                            .chars()
                            .filter(char::is_ascii_alphanumeric)
                            .take(4)
                            .collect::<String>()
                            .to_ascii_uppercase()
                    );
                    let sig = sha3_256_hex(format!("sandbox|{table_id}|{now_ms}|{serial}").as_bytes());
                    TseStamp {
                        provider: TseProviderKind::SandboxUnverified,
                        tse_serial: serial,
                        transaction_number: now_ms,
                        signature_counter: now_ms,
                        signature_value: sig,
                        certified_bsi: false,
                    }
                });
                (false, stamp)
            }
        };

        let gross_before_voucher = table.check_total_minor.saturating_add(tip_minor);
        let mut payable = gross_before_voucher;
        if let Some(code) = voucher_code
            && !code.trim().is_empty()
        {
            let vouchers = self.list_gift_vouchers(company_id)?;
            if let Some(v) = vouchers
                .into_iter()
                .find(|v| v.code.eq_ignore_ascii_case(code.trim()) && v.balance_minor > 0)
            {
                let redeem = payable.min(v.balance_minor);
                if redeem > 0 {
                    let _ = self.redeem_gift_voucher(
                        company_id,
                        current_period_id(),
                        &v.code,
                        redeem,
                        &table.venue_name,
                    )?;
                    payable = payable.saturating_sub(redeem);
                }
            }
        }

        let open_session_id = {
            let sessions = self.list_pos_sessions(company_id)?;
            if let Some(open) = sessions
                .into_iter()
                .find(|s| s.state == SessionState::Opened)
            {
                open.id
            } else {
                self.open_pos_session(company_id, 20_000)?.id
            }
        };

        let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
        let mut primary_vat_bps = 1900_u64;
        if payable > 0 {
            let mut raw_buckets: BTreeMap<u64, u64> = BTreeMap::new();
            for item in &table.items {
                let line_gross = item.unit_minor.saturating_mul(item.qty);
                if line_gross > 0 {
                    *raw_buckets.entry(u64::from(item.vat_bps)).or_insert(0) += line_gross;
                }
            }
            if tip_minor > 0 {
                *raw_buckets.entry(0).or_insert(0) += tip_minor;
            }
            let total_raw: u64 = raw_buckets.values().copied().sum();
            let mut scaled: Vec<(u64, u64)> = Vec::new();
            if total_raw > 0 {
                let mut allocated = 0_u64;
                let keys: Vec<u64> = raw_buckets.keys().copied().collect();
                for (idx, bps) in keys.iter().enumerate() {
                    let raw = raw_buckets[bps];
                    let part = if idx + 1 == keys.len() {
                        payable.saturating_sub(allocated)
                    } else {
                        u64::try_from((u128::from(raw) * u128::from(payable)) / u128::from(total_raw))
                            .unwrap_or(0)
                    };
                    allocated = allocated.saturating_add(part);
                    if part > 0 {
                        scaled.push((*bps, part));
                    }
                }
            }
            if scaled.is_empty() {
                scaled.push((1900, payable));
            }
            primary_vat_bps = scaled
                .iter()
                .max_by_key(|(_, amt)| *amt)
                .map_or(1900, |(bps, _)| *bps);

            for (idx, (bps, bucket_minor)) in scaled.into_iter().enumerate() {
                let key = format!("pos-table-{table_id}-{now_ms}-vat{bps}-{idx}");
                let (_sess, outcome) = self.record_pos_sale(
                    open_session_id,
                    &key,
                    bps,
                    &PosReceiptInput {
                        amount_minor: bucket_minor,
                        method,
                        is_german_fiscal,
                        tse: Some(resolved_stamp.clone()),
                    },
                )?;
                if outcome != statera_core::pos::PosOutcome::Recorded {
                    return Err(StoreError::Integrity(format!(
                        "POS sale rejected by Lean invariant: {outcome:?}"
                    )));
                }
            }
        }

        // Once a table has paid in full, mark it immediately empty (`free`, 0 covers),
        // complete ONLY seated or already-started today reservations (both `status` and `dining_stage`),
        // and release any secondary tables in `combined_table_ids_json`.
        self.save_pos_table_check(company_id, table_id, 0, "", &[])?;
        let (today, now_hhmm) = berlin_today_and_hhmm();
        let combined_jsons: Vec<String> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT COALESCE(combined_table_ids_json, '[]') FROM pos_table_reservations
                 WHERE company_id = ?1 AND table_id = ?2
                   AND (status = 'seated'
                        OR (status = 'booked' AND res_date = ?3 AND start_time <= ?4))",
            )?;
            stmt.query_map(params![to_i64(company_id)?, to_i64(table_id)?, today, now_hhmm], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?
        };
        self.conn_ref().execute(
            "UPDATE pos_table_reservations
             SET status = 'completed', dining_stage = 'completed'
             WHERE company_id = ?1 AND table_id = ?2
               AND (status = 'seated'
                    OR (status = 'booked' AND res_date = ?3 AND start_time <= ?4))",
            params![to_i64(company_id)?, to_i64(table_id)?, today, now_hhmm],
        )?;
        for cj in combined_jsons {
            if let Ok(ids) = serde_json::from_str::<Vec<u64>>(&cj) {
                for sec_tid in ids {
                    if sec_tid != table_id {
                        let _ = self.save_pos_table_check(company_id, sec_tid, 0, "", &[]);
                    }
                }
            }
        }
        // Automatically promote next fitting same-venue waitlist guest for today onto the cleared table.
        let venue_for_wl: String = self
            .conn_ref()
            .query_row(
                "SELECT venue_name FROM pos_tables WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(table_id)?],
                |r| r.get(0),
            )
            .unwrap_or_default();
        let _ = self.auto_promote_next_waitlist_for_table(company_id, table_id, &today, &venue_for_wl);
        Ok(crate::slice34::PosReceiptRow {
            id: now_ms,
            session_id: open_session_id,
            amount_minor: payable,
            method,
            vat_rate_bps: primary_vat_bps,
            tse_serial: if payable == 0 {
                "VOUCHER-SETTLED".to_owned()
            } else {
                resolved_stamp.tse_serial
            },
            tse_tx_number: resolved_stamp.transaction_number,
            tse_sig_counter: resolved_stamp.signature_counter,
            tse_sig_value: resolved_stamp.signature_value,
            certified_bsi: resolved_stamp.certified_bsi,
            created_at: Utc::now().to_rfc3339(),
        })
    }
}

/// Exact EU Central European Time (`CET` UTC+1 / `CEST` UTC+2) local date & `HH:MM` without extra timezone crates.
pub fn berlin_today_and_hhmm() -> (String, String) {
    let utc = Utc::now();
    let last_sunday = |year: i32, month: u32| -> u32 {
        let d = chrono::NaiveDate::from_ymd_opt(year, month, 31).unwrap_or_else(|| utc.date_naive());
        31_u32.saturating_sub(d.weekday().num_days_from_sunday())
    };
    let (y, m, day, hour) = (utc.year(), utc.month(), utc.day(), utc.hour());
    let in_cest = match m {
        4..=9 => true,
        3 => {
            let ls = last_sunday(y, 3);
            day > ls || (day == ls && hour >= 1)
        }
        10 => {
            let ls = last_sunday(y, 10);
            day < ls || (day == ls && hour < 1)
        }
        _ => false,
    };
    let berlin = utc + chrono::Duration::hours(if in_cest { 2 } else { 1 });
    (berlin.format("%Y-%m-%d").to_string(), berlin.format("%H:%M").to_string())
}

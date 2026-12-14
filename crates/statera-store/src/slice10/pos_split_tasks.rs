//! Split-bill POS checkout (`D3`) and project/checklist tasks.

use std::collections::BTreeMap;

use chrono::Utc;
use rusqlite::{OptionalExtension as _, params};
use statera_core::pos::{PaymentMethod, PosOutcome, PosReceiptInput, SessionState, TseProviderKind, TseStamp};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::slice9::FiscalMode;
use crate::slice10::ProjectTaskRow;

impl StateraDb {
    /// Partial per-item split-bill checkout enforcing `FiscalMode` (`D3`) and exact mixed VAT splits.
    #[expect(clippy::too_many_arguments, reason = "explicit split-bill checkout parameters")]
    pub fn checkout_pos_table_items(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        selected_indices: &[usize],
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
        let unique_indices: std::collections::BTreeSet<usize> =
            selected_indices.iter().copied().collect();
        if unique_indices.is_empty()
            || unique_indices.iter().any(|&i| i >= table.items.len())
        {
            return Err(StoreError::Conflict(
                "split selection empty or out of range — reload check before settling".to_owned(),
            ));
        }
        if unique_indices.len() == table.items.len() {
            return self.checkout_pos_table(
                company_id,
                table_id,
                method,
                tip_minor,
                voucher_code,
                fiscal_mode,
                certified_tse,
            );
        }
        let mut selected = Vec::new();
        let mut remaining = Vec::new();
        for (idx, item) in table.items.iter().enumerate() {
            if unique_indices.contains(&idx) {
                selected.push(item.clone());
            } else {
                remaining.push(item.clone());
            }
        }
        if selected.is_empty() {
            return Err(StoreError::Integrity(
                "Select at least one check item for split-bill settlement".to_owned(),
            ));
        }
        if tip_minor > 100_000 {
            return Err(StoreError::Integrity("POS tip exceeds maximum (€1,000)".to_owned()));
        }
        let split_subtotal: u64 = selected
            .iter()
            .try_fold(0_u64, |acc, i| i.unit_minor.checked_mul(i.qty).and_then(|g| acc.checked_add(g)))
            .ok_or_else(|| StoreError::Integrity("split checkout subtotal overflow".to_owned()))?;
        let gross_before_voucher = split_subtotal
            .checked_add(tip_minor)
            .ok_or_else(|| StoreError::Integrity("split checkout total overflow".to_owned()))?;
        if gross_before_voucher == 0 {
            return Err(StoreError::Integrity("Split checkout requires a positive subtotal or tip".to_owned()));
        }
        let mut voucher_to_redeem: Option<(String, u64)> = None;
        let mut payable = gross_before_voucher;
        if let Some(code) = voucher_code && !code.trim().is_empty() {
            let v = self.list_gift_vouchers(company_id)?.into_iter()
                .find(|v| v.code.eq_ignore_ascii_case(code.trim()) && v.balance_minor > 0)
                .ok_or_else(|| StoreError::Integrity(format!("Gift voucher '{}' not found or has zero balance", code.trim())))?;
            let redeem = payable.min(v.balance_minor);
            if redeem > 0 {
                voucher_to_redeem = Some((v.code, redeem));
                payable = payable.saturating_sub(redeem);
            }
        }
        let expected_tse_gross = if payable > 0 { payable } else { gross_before_voucher };
        let (is_german_fiscal, resolved_stamp) = match fiscal_mode {
            FiscalMode::DeProd => {
                let Some(stamp) = certified_tse else {
                    return Err(StoreError::Forbidden("German KassenSichV de_prod mode requires a certified BSI TSE stamp".to_owned()));
                };
                self.verify_server_certified_tse_stamp(company_id, &stamp, expected_tse_gross)?;
                (true, stamp)
            }
            FiscalMode::DevSandbox => {
                let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
                let stamp = certified_tse.unwrap_or_else(|| {
                    let serial = "SANDBOX-UNVERIFIED-SPLIT".to_owned();
                    let sig = sha3_256_hex(format!("sandbox-split|{table_id}|{now_ms}").as_bytes());
                    TseStamp { provider: TseProviderKind::SandboxUnverified, tse_serial: serial, transaction_number: now_ms, signature_counter: now_ms, signature_value: sig, certified_bsi: false }
                });
                (false, stamp)
            }
        };

        let open_session_id = {
            let sessions = self.list_pos_sessions(company_id)?;
            if let Some(open) = sessions.into_iter().find(|s| s.state == SessionState::Opened) {
                open.id
            } else {
                self.open_pos_session(company_id, 20_000)?.id
            }
        };
        let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
        let nonce = statera_pqc::random_token_hex(6)?;
        let mut paid_seats = std::collections::BTreeSet::new();
        for it in &selected { if let Some(s) = it.seat_no { paid_seats.insert(s); } }
        let mut remaining_seats = std::collections::BTreeSet::new();
        for it in &remaining { if let Some(s) = it.seat_no { remaining_seats.insert(s); } }
        let departed = u64::try_from(paid_seats.difference(&remaining_seats).count()).unwrap_or(0);
        let next_guest_count = table.guest_count.saturating_sub(departed).max(1);

        let primary_vat_bps = self.run_atomic_tx("pos_split_checkout", |db| {
            if is_german_fiscal {
                db.mark_tse_stamp_consumed(company_id, &resolved_stamp)?;
            }
            if let Some((vcode, redeem)) = voucher_to_redeem {
                let vres = db.redeem_gift_voucher(company_id, current_period_id(), &vcode, redeem, &table.venue_name)?;
                if !matches!(vres.outcome, statera_core::hospitality::VoucherRedeemOutcome::Redeemed { .. }) {
                    return Err(StoreError::Conflict(format!(
                        "Gift voucher '{vcode}' could not be redeemed concurrently ({:?})", vres.outcome
                    )));
                }
            }
            let mut primary_vat = 1900_u64;
            if payable > 0 {
                let tip_payable = tip_minor.min(payable);
                let food_payable = payable.saturating_sub(tip_payable);
                let mut raw_buckets: BTreeMap<u64, u128> = BTreeMap::new();
                for item in &selected {
                    let line_gross = u128::from(item.unit_minor) * u128::from(item.qty);
                    if line_gross > 0 { *raw_buckets.entry(u64::from(item.vat_bps)).or_insert(0) += line_gross; }
                }
                let total_raw: u128 = raw_buckets.values().copied().sum();
                let mut scaled = Vec::new();
                if food_payable > 0 && total_raw > 0 {
                    let mut allocated = 0_u64;
                    let keys: Vec<u64> = raw_buckets.keys().copied().collect();
                    for (idx, bps) in keys.iter().enumerate() {
                        let raw = raw_buckets[bps];
                        let part = if idx + 1 == keys.len() { food_payable.saturating_sub(allocated) } else {
                            (raw * u128::from(food_payable)).checked_div(total_raw).and_then(|v| u64::try_from(v).ok()).unwrap_or(0)
                        };
                        allocated = allocated.saturating_add(part);
                        if part > 0 { scaled.push((*bps, part)); }
                    }
                }
                if food_payable > 0 && scaled.is_empty() { scaled.push((1900, food_payable)); }
                primary_vat = scaled.iter().max_by_key(|(_, amt)| *amt).map_or(if tip_payable > 0 { 0 } else { 1900 }, |(bps, _)| *bps);
                for (idx, (bps, bucket_minor)) in scaled.into_iter().enumerate() {
                    let key = format!("pos-split-{table_id}-{now_ms}-{nonce}-vat{bps}-{idx}");
                    let (_sess, outcome) = db.record_pos_sale(
                        open_session_id, &key, bps,
                        &PosReceiptInput { amount_minor: bucket_minor, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) },
                    )?;
                    if outcome != PosOutcome::Recorded {
                        return Err(StoreError::Integrity(format!("Split POS sale rejected by Lean invariant: {outcome:?}")));
                    }
                }
                if tip_payable > 0 {
                    let tip_key = format!("pos-split-{table_id}-{now_ms}-{nonce}-tip");
                    let (_sess, outcome) = db.record_pos_tip_sale(
                        open_session_id, &tip_key,
                        &PosReceiptInput { amount_minor: tip_payable, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) },
                    )?;
                    if outcome != PosOutcome::Recorded {
                        return Err(StoreError::Integrity(format!("Split POS tip rejected by Lean invariant: {outcome:?}")));
                    }
                }
            }
            db.save_pos_table_check_for_checkout(company_id, table_id, next_guest_count, &table.check_note, &remaining)?;
            Ok(primary_vat)
        })?;
        let real_receipt_id: u64 = if payable > 0 {
            let prefix = format!("pos-split-{table_id}-{now_ms}-{nonce}-%");
            self.conn_ref()
                .query_row(
                    "SELECT id FROM pos_receipts WHERE session_id = ?1 AND idempotency_key LIKE ?2 ORDER BY is_tip ASC, id DESC LIMIT 1",
                    params![to_i64(open_session_id)?, prefix],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .and_then(|v| to_u64(v).ok())
                .unwrap_or(now_ms)
        } else {
            now_ms
        };
        Ok(crate::slice34::PosReceiptRow {
            id: real_receipt_id,
            session_id: open_session_id,
            amount_minor: payable,
            method,
            vat_rate_bps: primary_vat_bps,
            tse_serial: if payable == 0 && !is_german_fiscal {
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

    #[expect(clippy::too_many_arguments, reason = "explicit project task attributes")]
    pub fn create_project_task(
        &mut self,
        company_id: CompanyId,
        project_name: &str,
        venue_name: &str,
        title: &str,
        description: &str,
        assignee: &str,
        priority: &str,
        due_date: &str,
        linked_booking_id: Option<u64>,
    ) -> Result<ProjectTaskRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO project_tasks
             (company_id, project_name, venue_name, title, description, assignee, priority, stage, due_date, linked_booking_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'todo', ?8, ?9, ?10)",
            params![
                to_i64(company_id)?,
                project_name.trim(),
                venue_name.trim(),
                title.trim(),
                description.trim(),
                assignee.trim(),
                priority.trim(),
                due_date.trim(),
                linked_booking_id.map(to_i64).transpose()?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(ProjectTaskRow {
            id,
            company_id,
            project_name: project_name.to_owned(),
            venue_name: venue_name.to_owned(),
            title: title.to_owned(),
            description: description.to_owned(),
            assignee: assignee.to_owned(),
            priority: priority.to_owned(),
            stage: "todo".to_owned(),
            due_date: due_date.to_owned(),
            linked_booking_id,
            created_at: now,
        })
    }

    pub fn move_project_task(
        &mut self,
        company_id: CompanyId,
        task_id: u64,
        stage: &str,
    ) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "UPDATE project_tasks SET stage = ?1 WHERE company_id = ?2 AND id = ?3",
            params![stage.trim(), to_i64(company_id)?, to_i64(task_id)?],
        )?;
        Ok(())
    }

    pub fn list_project_tasks(&self, company_id: CompanyId) -> Result<Vec<ProjectTaskRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, project_name, venue_name, title, description, assignee, priority, stage, due_date, linked_booking_id, created_at
             FROM project_tasks WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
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
                r.get::<_, Option<i64>>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, proj, venue, title, desc, assignee, prio, stage, due, linked, created) = item?;
            out.push(ProjectTaskRow {
                id: to_u64(id)?,
                company_id,
                project_name: proj,
                venue_name: venue,
                title,
                description: desc,
                assignee,
                priority: prio,
                stage,
                due_date: due,
                linked_booking_id: linked.map(to_u64).transpose()?,
                created_at: created,
            });
        }
        Ok(out)
    }
}

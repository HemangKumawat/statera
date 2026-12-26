//! Split-bill POS checkout (`D3`) and project/checklist tasks.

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
        let unique_indices: std::collections::BTreeSet<usize> =
            selected_indices.iter().copied().collect();
        if unique_indices.is_empty() {
            return Err(StoreError::Conflict(
                "split selection empty — reload check before settling".to_owned(),
            ));
        }
        if tip_minor > 100_000 {
            return Err(StoreError::Integrity("POS tip exceeds maximum (€1,000)".to_owned()));
        }
        let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
        let nonce = statera_pqc::random_token_hex(6)?;
        let vcode_opt = voucher_code.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        let (open_session_id, payable, primary_vat_bps, is_german_fiscal, resolved_stamp) =
            self.run_atomic_tx("pos_split_checkout", |db| {
            let table = db.list_pos_tables(company_id)?.into_iter().find(|t| t.id == table_id)
                .ok_or_else(|| StoreError::NotFound(format!("pos table {table_id}")))?;
            if table.paid_minor > 0 {
                return Err(StoreError::Integrity(format!(
                    "Table check already has {} minor units settled via equal-split; settle the remaining balance via equal-split checkout",
                    table.paid_minor
                )));
            }
            if unique_indices.iter().any(|&i| i >= table.items.len()) {
                return Err(StoreError::Conflict("split selection out of range — reload check before settling".to_owned()));
            }
            let (mut selected, mut remaining) = (Vec::new(), Vec::new());
            for (idx, item) in table.items.iter().enumerate() {
                if unique_indices.contains(&idx) { selected.push(item.clone()); } else { remaining.push(item.clone()); }
            }
            if selected.is_empty() {
                return Err(StoreError::Integrity("Select at least one check item for split-bill settlement".to_owned()));
            }
            let split_subtotal: u64 = selected.iter()
                .try_fold(0_u64, |acc, i| i.unit_minor.checked_mul(i.qty).and_then(|g| acc.checked_add(g)))
                .ok_or_else(|| StoreError::Integrity("split checkout subtotal overflow".to_owned()))?;
            let gross_before_voucher = split_subtotal.checked_add(tip_minor)
                .ok_or_else(|| StoreError::Integrity("split checkout total overflow".to_owned()))?;
            if gross_before_voucher == 0 {
                return Err(StoreError::Integrity("Split checkout requires a positive subtotal or tip".to_owned()));
            }
            let pre_pfand: u64 = selected.iter()
                .filter(|i| statera_core::hospitality::is_pfand_deposit_text(&i.name))
                .map(|i| i.unit_minor.saturating_mul(i.qty)).sum();
            let non_pfand_split = split_subtotal.saturating_sub(pre_pfand);
            let is_ku = db.check_kleinunternehmer_for_sale(company_id, non_pfand_split)?;
            let (mut raw_0, mut raw_7, mut raw_19, mut raw_pfand) = (0_u64, 0_u64, 0_u64, 0_u64);
            for item in &selected {
                let g = item.unit_minor.saturating_mul(item.qty);
                if statera_core::hospitality::is_pfand_deposit_text(&item.name) { raw_pfand = raw_pfand.saturating_add(g); }
                else if is_ku { raw_0 = raw_0.saturating_add(g); }
                else { match item.vat_bps {
                    0 => raw_0 = raw_0.saturating_add(g),
                    700 => raw_7 = raw_7.saturating_add(g),
                    1900 => raw_19 = raw_19.saturating_add(g),
                    other => return Err(StoreError::Integrity(format!("unsupported German VAT rate {other} bps on split item '{}'", item.name))),
                } }
            }
            let mut voucher_to_redeem: Option<(String, u64, u64)> = None;
            let mut payable = gross_before_voucher;
            if let Some(ref code) = vcode_opt {
                let v = db.list_gift_vouchers(company_id)?.into_iter()
                    .find(|v| v.code.eq_ignore_ascii_case(code) && v.balance_minor > 0)
                    .ok_or_else(|| StoreError::Integrity(format!("Gift voucher '{code}' not found or has zero balance")))?;
                let (max_cover, sp_bps) = if v.voucher_kind == "single_purpose" && v.vat_rate_bps > 0 {
                    let bkt = match v.vat_rate_bps { 1900 => raw_19, 700 => raw_7, _ => 0 };
                    if bkt == 0 {
                        return Err(StoreError::Conflict(format!("Einzweckgutschein ({}% USt) requires matching {}% items on the split check (blocked under 0% / § 19 UStG)", v.vat_rate_bps / 100, v.vat_rate_bps / 100)));
                    }
                    (bkt, v.vat_rate_bps)
                } else { (payable, 0) };
                let redeem = max_cover.min(v.balance_minor);
                if redeem == 0 {
                    return Err(StoreError::Conflict(format!("Gift voucher '{code}' has zero applicable redemption amount on this split check")));
                }
                voucher_to_redeem = Some((v.code, redeem, sp_bps));
                payable = payable.saturating_sub(redeem);
            }
            let (redeemed_minor, sp_bps) = voucher_to_redeem.as_ref().map_or((0, 0), |(_, r, b)| (*r, *b));
            let (exp_v19, exp_v7, exp_v0) = if sp_bps == 1900 && redeemed_minor > 0 {
                let sh = redeemed_minor.min(raw_19);
                (raw_19.saturating_sub(sh), raw_7, raw_0.saturating_add(sh).saturating_add(raw_pfand).saturating_add(tip_minor))
            } else if sp_bps == 700 && redeemed_minor > 0 {
                let sh = redeemed_minor.min(raw_7);
                (raw_19, raw_7.saturating_sub(sh), raw_0.saturating_add(sh).saturating_add(raw_pfand).saturating_add(tip_minor))
            } else {
                (raw_19, raw_7, raw_0.saturating_add(raw_pfand).saturating_add(tip_minor))
            };
            let eff_mode = if db.is_latched_de_prod()? { FiscalMode::DeProd } else { fiscal_mode };
            let (is_german_fiscal, resolved_stamp, verified_tok) = match eff_mode {
                FiscalMode::DeProd => {
                    let Some(stamp) = certified_tse else {
                        return Err(StoreError::Forbidden("German KassenSichV de_prod mode requires a certified BSI TSE stamp".to_owned()));
                    };
                    let tok = db.verify_and_consume_certified_tse_stamp(company_id, &stamp, gross_before_voucher, Some((exp_v19, exp_v7, exp_v0)), Some(&table.venue_name))?;
                    (true, stamp, Some(tok))
                }
                FiscalMode::DevSandbox => {
                    let stamp = certified_tse.unwrap_or_else(|| {
                        let serial = "SANDBOX-UNVERIFIED-SPLIT".to_owned();
                        let sig = sha3_256_hex(format!("sandbox-split|{table_id}|{now_ms}").as_bytes());
                        TseStamp { provider: TseProviderKind::SandboxUnverified, tse_serial: serial, transaction_number: now_ms, signature_counter: now_ms, signature_value: sig, certified_bsi: false }
                    });
                    (false, stamp, None)
                }
            };
            let open_session_id = match db.list_pos_sessions(company_id)?.into_iter().find(|s| s.state == SessionState::Opened) {
                Some(open) => open.id,
                None => db.open_pos_session(company_id, 20_000)?.id,
            };
            let mut paid_seats = std::collections::BTreeSet::new();
            for it in &selected { if let Some(s) = it.seat_no { paid_seats.insert(s); } }
            let mut remaining_seats = std::collections::BTreeSet::new();
            for it in &remaining { if let Some(s) = it.seat_no { remaining_seats.insert(s); } }
            let departed = u64::try_from(paid_seats.difference(&remaining_seats).count()).unwrap_or(0);
            let next_guest_count = table.guest_count.saturating_sub(departed).max(1);
            let sp = if sp_bps == 1900 {
                let v19 = redeemed_minor.min(raw_19);
                crate::slice8::PosTenderSplit { v_0: 0, v_7: 0, v_19: v19, v_tip: 0, pay_0: raw_0, pay_7: raw_7, pay_19: raw_19.saturating_sub(v19), pay_tip: tip_minor }
            } else if sp_bps == 700 {
                let v7 = redeemed_minor.min(raw_7);
                crate::slice8::PosTenderSplit { v_0: 0, v_7: v7, v_19: 0, v_tip: 0, pay_0: raw_0, pay_7: raw_7.saturating_sub(v7), pay_19: raw_19, pay_tip: tip_minor }
            } else {
                crate::slice8::split_pos_voucher_and_tender(raw_0, raw_7, raw_19, tip_minor, redeemed_minor.min(raw_0 + raw_7 + raw_19 + tip_minor))
            };
            let v_pfand = if sp_bps > 0 { 0 } else { redeemed_minor.saturating_sub(sp.v_0 + sp.v_7 + sp.v_19 + sp.v_tip).min(raw_pfand) };
            let pay_pfand = raw_pfand.saturating_sub(v_pfand);
            if let Some((vcode, expected_r, _)) = voucher_to_redeem {
                let v_non_pfand = sp.v_0 + sp.v_7 + sp.v_19 + sp.v_tip;
                if v_non_pfand.saturating_add(v_pfand) != expected_r || expected_r == 0 {
                    return Err(StoreError::Conflict(format!("Gift voucher '{vcode}' effective redemption mismatch")));
                }
                if v_non_pfand > 0 {
                    let vres = db.redeem_gift_voucher_detailed(company_id, current_period_id(), &vcode, sp.v_7, sp.v_19, sp.v_0, sp.v_tip, &table.venue_name)?;
                    if !matches!(vres.outcome, statera_core::hospitality::VoucherRedeemOutcome::Redeemed { .. }) {
                        return Err(StoreError::Conflict(format!("Gift voucher '{vcode}' could not be redeemed concurrently ({:?})", vres.outcome)));
                    }
                }
                if v_pfand > 0 {
                    db.redeem_voucher_for_pfand(company_id, current_period_id(), &vcode, v_pfand, &table.venue_name)?;
                }
            }
            if pay_pfand > 0 {
                let pf_key = format!("pos-split-{table_id}-{now_ms}-{nonce}-pfand");
                let (_sess, outcome) = db.record_pos_pfand_sale_verified(open_session_id, &pf_key, &PosReceiptInput { amount_minor: pay_pfand, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) }, verified_tok.as_ref())?;
                if outcome != PosOutcome::Recorded {
                    return Err(StoreError::Integrity(format!("Split POS Pfand rejected by register safety rule: {outcome:?}")));
                }
            }
            let primary_vat: u64 = if payable > 0 {
                let mut scaled = Vec::new();
                if sp.pay_0 > 0 { scaled.push((0, sp.pay_0)); }
                if sp.pay_7 > 0 { scaled.push((700, sp.pay_7)); }
                if sp.pay_19 > 0 { scaled.push((1900, sp.pay_19)); }
                let pv = scaled.iter().max_by_key(|(_, amt)| *amt).map_or(if sp.pay_tip > 0 { 0 } else { 1900 }, |(bps, _)| *bps);
                for (idx, (bps, bucket_minor)) in scaled.into_iter().enumerate() {
                    let key = format!("pos-split-{table_id}-{now_ms}-{nonce}-vat{bps}-{idx}");
                    let (_sess, outcome) = db.record_pos_sale_verified(
                        open_session_id, &key, bps,
                        &PosReceiptInput { amount_minor: bucket_minor, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) },
                        verified_tok.as_ref(),
                    )?;
                    if outcome != PosOutcome::Recorded {
                        return Err(StoreError::Integrity(format!("Split POS sale rejected by register safety rule: {outcome:?}")));
                    }
                }
                if sp.pay_tip > 0 {
                    let tip_key = format!("pos-split-{table_id}-{now_ms}-{nonce}-tip");
                    let (_sess, outcome) = db.record_pos_tip_sale_verified(
                        open_session_id, &tip_key,
                        &PosReceiptInput { amount_minor: sp.pay_tip, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) },
                        verified_tok.as_ref(),
                    )?;
                    if outcome != PosOutcome::Recorded {
                        return Err(StoreError::Integrity(format!("Split POS tip rejected by register safety rule: {outcome:?}")));
                    }
                }
                if redeemed_minor > 0 {
                    let vkey = format!("pos-split-{table_id}-{now_ms}-{nonce}-voucher");
                    db.record_pos_voucher_receipt_verified(open_session_id, &vkey, pv, redeemed_minor, &resolved_stamp, verified_tok.as_ref())?;
                }
                pv
            } else {
                let pv = [(1900_u64, raw_19), (700_u64, raw_7), (0_u64, raw_0)].into_iter().max_by_key(|(_, a)| *a).map_or(1900, |(b, _)| b);
                let vkey = format!("pos-split-{table_id}-{now_ms}-{nonce}-voucher");
                db.record_pos_voucher_receipt_verified(open_session_id, &vkey, pv, gross_before_voucher, &resolved_stamp, verified_tok.as_ref())?;
                pv
            };
            db.save_pos_table_check_for_checkout(company_id, table_id, next_guest_count, &table.check_note, &remaining)?;
            Ok((open_session_id, payable, primary_vat, is_german_fiscal, resolved_stamp))
        })?;
        let prefix = format!("pos-split-{table_id}-{now_ms}-{nonce}-%");
        let real_receipt_id: u64 = self.conn_ref()
            .query_row(
                "SELECT id FROM pos_receipts WHERE session_id = ?1 AND idempotency_key LIKE ?2 ORDER BY is_tip ASC, id DESC LIMIT 1",
                params![to_i64(open_session_id)?, prefix],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .and_then(|v| to_u64(v).ok())
            .unwrap_or(now_ms);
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
        if let Some(bk_id) = linked_booking_id {
            let owned: i64 = self.conn_ref().query_row(
                "SELECT EXISTS(SELECT 1 FROM banquet_bookings WHERE id = ?1 AND company_id = ?2)",
                params![to_i64(bk_id)?, to_i64(company_id)?],
                |r| r.get(0),
            )?;
            if owned == 0 {
                return Err(StoreError::NotFound(format!("banquet_booking {bk_id}")));
            }
        }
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

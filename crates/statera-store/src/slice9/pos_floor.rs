//! Restaurant POS floor-plan tables, open checks, and honest `FiscalMode` checkout (`D3`).

use std::collections::BTreeMap;

use chrono::{Datelike as _, Timelike as _, Utc};
use rusqlite::{OptionalExtension, params};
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
                    COALESCE(c.guest_count, 0), COALESCE(c.note, ''), COALESCE(c.items_json, '[]'), COALESCE(c.paid_minor, 0)
             FROM pos_tables t
             LEFT JOIN pos_table_checks c ON c.table_id = t.id
             WHERE t.company_id = ?1
             ORDER BY t.venue_name ASC, t.floor_name ASC, t.table_number ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?, r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?, r.get::<_, String>(9)?, r.get::<_, i64>(10)?, r.get::<_, String>(11)?,
                r.get::<_, String>(12)?, r.get::<_, i64>(13)?,
            ))
        })?;
        let (today, _) = berlin_today_and_hhmm();
        let active_res = self.list_pos_table_reservations(company_id, None).unwrap_or_default();
        let mut comb_by_res: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        if let Ok(mut cstmt) = self.conn_ref().prepare(
            "SELECT id, COALESCE(combined_table_ids_json, '[]') FROM pos_table_reservations WHERE company_id = ?1 AND status IN ('booked','seated')",
        ) && let Ok(crows) = cstmt.query_map(params![to_i64(company_id)?], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))) {
            for (rid_i, cj) in crows.flatten() {
                if let (Ok(rid), Ok(ids)) = (to_u64(rid_i), serde_json::from_str::<Vec<u64>>(&cj)) {
                    comb_by_res.insert(rid, ids);
                }
            }
        }
        let matches_tbl = |r: &super::PosTableReservationRow, tid: u64| -> bool {
            r.table_id == tid || comb_by_res.get(&r.id).is_some_and(|ids| ids.contains(&tid))
        };
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, floor_name, table_number, label, seats, x_pct, y_pct, shape, raw_status, guest_count, check_note, items_json, paid_minor_i) = item?;
            let tid = to_u64(id)?;
            let gc = to_u64(guest_count)?;
            let paid_minor = u64::try_from(paid_minor_i.max(0)).unwrap_or(0);
            let items: Vec<PosCheckItem> = serde_json::from_str(&items_json).unwrap_or_default();
            let check_total_minor: u64 = items
                .iter()
                .try_fold(0_u64, |acc, i| i.unit_minor.checked_mul(i.qty).and_then(|g| acc.checked_add(g)))
                .unwrap_or(u64::MAX);
            let res_for_tbl = active_res
                .iter()
                .find(|r| matches_tbl(r, tid) && r.status == "seated")
                .or_else(|| active_res.iter().find(|r| matches_tbl(r, tid) && r.res_date == today && r.status == "booked"))
                .or_else(|| active_res.iter().find(|r| matches_tbl(r, tid) && r.status == "booked"))
                .cloned();
            let status = if !items.is_empty() || gc > 0 || raw_status == "occupied" || res_for_tbl.as_ref().is_some_and(|r| r.status == "seated") {
                "occupied".to_owned()
            } else if res_for_tbl.as_ref().is_some_and(|r| r.status == "booked" && r.res_date == today) || raw_status == "reserved" {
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
                paid_minor,
                active_reservation: res_for_tbl,
            });
        }
        Ok(out)
    }

    pub fn save_pos_table_check(&mut self, company_id: CompanyId, table_id: u64, guest_count: u64, note: &str, items: &[PosCheckItem]) -> Result<(), StoreError> {
        self.save_pos_table_check_inner(company_id, table_id, guest_count, note, items, false)
    }

    pub(crate) fn save_pos_table_check_for_checkout(&mut self, company_id: CompanyId, table_id: u64, guest_count: u64, note: &str, items: &[PosCheckItem]) -> Result<(), StoreError> {
        self.save_pos_table_check_inner(company_id, table_id, guest_count, note, items, true)
    }

    fn save_pos_table_check_inner(&mut self, company_id: CompanyId, table_id: u64, guest_count: u64, note: &str, items: &[PosCheckItem], is_paid_checkout: bool) -> Result<(), StoreError> {
        let mut check_sum: u64 = 0;
        for it in items {
            crate::db::ledger::validate_de_vat_rate_bps(u64::from(it.vat_bps))?;
            let line = it.unit_minor.checked_mul(it.qty)
                .ok_or_else(|| StoreError::Integrity("line total overflow".to_owned()))?;
            check_sum = check_sum.checked_add(line)
                .ok_or_else(|| StoreError::Integrity("check total overflow".to_owned()))?;
            if check_sum > 50_000_000 {
                return Err(StoreError::Integrity("POS table check total exceeds maximum (€500,000)".to_owned()));
            }
        }
        let now = Utc::now().to_rfc3339();
        let items_json = serde_json::to_string(items)?;
        let status = if items.is_empty() && guest_count == 0 { "free" } else { "occupied" };
        let tx = self.conn_mut().savepoint()?;
        let table_venue: Option<String> = tx
            .query_row("SELECT venue_name FROM pos_tables WHERE id = ?1 AND company_id = ?2", params![to_i64(table_id)?, to_i64(company_id)?], |r| r.get(0))
            .optional()?;
        let Some(table_venue) = table_venue else { return Err(StoreError::NotFound(format!("pos table {table_id}"))); };
        let prev_json: String = tx
            .query_row("SELECT items_json FROM pos_table_checks WHERE table_id = ?1 AND company_id = ?2", params![to_i64(table_id)?, to_i64(company_id)?], |r| r.get(0))
            .optional()?.unwrap_or_else(|| "[]".to_owned());
        let prev_items: Vec<PosCheckItem> = serde_json::from_str(&prev_json).unwrap_or_default();
        let mut prev_sig: BTreeMap<(String, u64, u32), u64> = BTreeMap::new();
        for p in &prev_items {
            let e = prev_sig.entry((p.name.trim().to_ascii_lowercase(), p.unit_minor, p.vat_bps)).or_default();
            *e = e.checked_add(p.qty).ok_or_else(|| StoreError::Integrity("quantity overflow".to_owned()))?;
        }
        let mut new_sig: BTreeMap<(String, u64, u32), u64> = BTreeMap::new();
        for it in items {
            let e = new_sig.entry((it.name.trim().to_ascii_lowercase(), it.unit_minor, it.vat_bps)).or_default();
            *e = e.checked_add(it.qty).ok_or_else(|| StoreError::Integrity("quantity overflow".to_owned()))?;
        }
        let mut newly_86d: Vec<u64> = Vec::new();
        if !is_paid_checkout && !prev_sig.is_empty() {
            let has_kds: i64 = tx.query_row(
                "SELECT COUNT(*) FROM pos_kitchen_tickets WHERE company_id = ?1 AND table_id = ?2 AND status IN ('new','fired','cooking','preparing','ready','served')",
                params![to_i64(company_id)?, to_i64(table_id)?], |r| r.get(0),
            )?;
            if has_kds > 0 && prev_sig.iter().any(|(k, &oq)| new_sig.get(k).copied().unwrap_or(0) < oq) {
                return Err(StoreError::Forbidden("GoBD / KassenSichV: items fired to KDS must use Storno Void (/void-item)".to_owned()));
            }
        }
        if !is_paid_checkout && !items.is_empty() {
            type CatRow = (i64, String, i64, Option<i64>);
            let resolve_cat = |it: &PosCheckItem| -> Result<Option<CatRow>, StoreError> {
                // Always trust canonical menu_item_id first (cannot bypass Auto-86 by mutating item name),
                // and forbid referencing another venue's menu item from this table.
                if it.menu_item_id > 0
                    && let Some((id, name, sold_out, left, item_venue)) = tx.query_row(
                        "SELECT id, name, sold_out, portions_left, venue_name FROM hospitality_menu_items WHERE company_id = ?1 AND id = ?2 LIMIT 1",
                        params![to_i64(company_id)?, to_i64(it.menu_item_id)?],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, String>(4)?)),
                    ).optional()?
                {
                    let iv = item_venue.trim();
                    if !iv.is_empty() && !iv.eq_ignore_ascii_case("ALL") && !iv.eq_ignore_ascii_case(table_venue.trim()) {
                        return Err(StoreError::Forbidden(format!(
                            "Menu item '{name}' belongs to venue '{iv}', not table venue '{table_venue}'"
                        )));
                    }
                    return Ok(Some((id, name, sold_out, left)));
                }
                let nlc = it.name.trim().to_ascii_lowercase();
                Ok(tx.query_row(
                    "SELECT id, name, sold_out, portions_left FROM hospitality_menu_items
                     WHERE company_id = ?1 AND LOWER(TRIM(name)) = ?2
                       AND (LOWER(TRIM(venue_name)) = LOWER(TRIM(?3)) OR venue_name = '' OR venue_name = 'ALL')
                     ORDER BY CASE WHEN LOWER(TRIM(venue_name)) = LOWER(TRIM(?3)) THEN 0 ELSE 1 END LIMIT 1",
                    params![to_i64(company_id)?, nlc, table_venue],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?)),
                ).optional()?)
            };
            let mut prev_cat: BTreeMap<i64, u64> = BTreeMap::new();
            for p in &prev_items {
                if let Some((mid, _, _, _)) = resolve_cat(p)? {
                    let e = prev_cat.entry(mid).or_default();
                    *e = e.checked_add(p.qty).ok_or_else(|| StoreError::Integrity("quantity overflow".to_owned()))?;
                }
            }
            let mut new_cat: BTreeMap<i64, (String, i64, Option<i64>, u64)> = BTreeMap::new();
            for it in items {
                if let Some((mid, nm, so, pt)) = resolve_cat(it)? {
                    let e = new_cat.entry(mid).or_insert((nm, so, pt, 0));
                    e.3 = e.3.checked_add(it.qty).ok_or_else(|| StoreError::Integrity("quantity overflow".to_owned()))?;
                }
            }
            for (mid, (nm, sold_out, portions, cur_q)) in new_cat {
                let old_q = prev_cat.get(&mid).copied().unwrap_or(0);
                if cur_q <= old_q { continue; }
                let delta = cur_q - old_q;
                if sold_out != 0 { return Err(StoreError::Integrity(format!("Auto-86: '{nm}' is sold out"))); }
                if let Some(left) = portions {
                    let left_u = u64::try_from(left.max(0)).unwrap_or(0);
                    if left_u < delta { return Err(StoreError::Integrity(format!("Auto-86: only {left_u} left for '{nm}'"))); }
                    let rem = left_u - delta;
                    tx.execute("UPDATE hospitality_menu_items SET portions_left = ?1, sold_out = ?2 WHERE id = ?3 AND company_id = ?4",
                        params![to_i64(rem)?, i32::from(rem == 0), mid, to_i64(company_id)?])?;
                    if rem == 0 { newly_86d.push(to_u64(mid)?); }
                }
            }
        }
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, paid_minor, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)
             ON CONFLICT(table_id) DO UPDATE SET
               guest_count = excluded.guest_count, note = excluded.note, items_json = excluded.items_json,
               paid_minor = CASE WHEN excluded.items_json = '[]' THEN 0 ELSE pos_table_checks.paid_minor END,
               updated_at = excluded.updated_at
             WHERE pos_table_checks.company_id = excluded.company_id",
            params![to_i64(table_id)?, to_i64(company_id)?, to_i64(guest_count)?, note, items_json, now],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = ?1 WHERE company_id = ?2 AND id = ?3",
            params![status, to_i64(company_id)?, to_i64(table_id)?],
        )?;
        tx.commit()?;
        for mid in newly_86d {
            self.fanout_menu_item_86_to_delivery(company_id, mid, true)?;
        }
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
        if tip_minor > 100_000 { return Err(StoreError::Integrity("POS tip exceeds maximum (€1,000)".to_owned())); }
        let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
        let nonce = statera_pqc::random_token_hex(4)?;
        let vcode_opt = voucher_code.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        let (open_session_id, payable, primary_vat_bps, is_german_fiscal, resolved_stamp, table_venue_name) =
            self.run_atomic_tx("pos_checkout", |db| {
            let table = db.list_pos_tables(company_id)?.into_iter().find(|t| t.id == table_id)
                .ok_or_else(|| StoreError::NotFound(format!("pos table {table_id}")))?;
            if table.check_total_minor == 0 { return Err(StoreError::Integrity("Cannot checkout an empty table check".to_owned())); }
            if table.paid_minor > 0 {
                return Err(StoreError::Integrity(format!(
                    "Table check already has {} minor units settled via equal-split; use partial checkout for the remaining balance",
                    table.paid_minor
                )));
            }
            let gross_before_voucher = table.check_total_minor.checked_add(tip_minor)
                .ok_or_else(|| StoreError::Integrity("POS checkout total overflow".to_owned()))?;
            let pre_pfand: u64 = table.items.iter()
                .filter(|i| statera_core::hospitality::is_pfand_deposit_text(&i.name))
                .map(|i| i.unit_minor.saturating_mul(i.qty)).sum();
            let non_pfand_items_total = table.check_total_minor.saturating_sub(pre_pfand);
            let is_ku = db.check_kleinunternehmer_for_sale(company_id, non_pfand_items_total)?;
            let (mut raw_0, mut raw_7, mut raw_19, mut raw_pfand) = (0_u64, 0_u64, 0_u64, 0_u64);
            for item in &table.items {
                let g = item.unit_minor.saturating_mul(item.qty);
                if statera_core::hospitality::is_pfand_deposit_text(&item.name) { raw_pfand = raw_pfand.saturating_add(g); }
                else if is_ku { raw_0 = raw_0.saturating_add(g); }
                else { match item.vat_bps {
                    0 => raw_0 = raw_0.saturating_add(g),
                    700 => raw_7 = raw_7.saturating_add(g),
                    1900 => raw_19 = raw_19.saturating_add(g),
                    other => return Err(StoreError::Integrity(format!("unsupported German VAT rate {other} bps on POS item '{}'", item.name))),
                } }
            }
            let mut voucher_to_redeem: Option<(String, u64, u64)> = None;
            let mut payable = gross_before_voucher;
            if let Some(ref code) = vcode_opt {
                let v = db.list_gift_vouchers(company_id)?.into_iter()
                    .find(|v| v.code.eq_ignore_ascii_case(code) && v.balance_minor > 0)
                    .ok_or_else(|| StoreError::Integrity(format!("gift voucher '{code}' not found or has zero balance")))?;
                let (max_cover, sp_bps) = if v.voucher_kind == "single_purpose" && v.vat_rate_bps > 0 {
                    let bkt = match v.vat_rate_bps { 1900 => raw_19, 700 => raw_7, _ => 0 };
                    if bkt == 0 {
                        return Err(StoreError::Conflict(format!("Einzweckgutschein ({}% USt) requires matching {}% items on the check (blocked under 0% / § 19 UStG)", v.vat_rate_bps / 100, v.vat_rate_bps / 100)));
                    }
                    (bkt, v.vat_rate_bps)
                } else { (payable, 0) };
                let redeem = max_cover.min(v.balance_minor);
                if redeem == 0 {
                    return Err(StoreError::Conflict(format!("Gift voucher '{code}' has zero applicable redemption amount on this check")));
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
                    let Some(stamp) = certified_tse else { return Err(StoreError::Forbidden("German KassenSichV de_prod mode requires a certified BSI TSE stamp (Fiskaly Cloud v2 or Swissbit USB)".to_owned())); };
                    let tok = db.verify_and_consume_certified_tse_stamp(company_id, &stamp, gross_before_voucher, Some((exp_v19, exp_v7, exp_v0)), Some(&table.venue_name))?;
                    (true, stamp, Some(tok))
                }
                FiscalMode::DevSandbox => {
                    let stamp = certified_tse.unwrap_or_else(|| {
                        let serial = format!("SANDBOX-UNVERIFIED-{}", table.venue_name.chars().filter(char::is_ascii_alphanumeric).take(4).collect::<String>().to_ascii_uppercase());
                        TseStamp { provider: TseProviderKind::SandboxUnverified, tse_serial: serial.clone(), transaction_number: now_ms, signature_counter: now_ms, signature_value: sha3_256_hex(format!("sandbox|{table_id}|{now_ms}|{serial}").as_bytes()), certified_bsi: false }
                    });
                    (false, stamp, None)
                }
            };
            let open_session_id = match db.list_pos_sessions(company_id)?.into_iter().find(|s| s.state == SessionState::Opened) {
                Some(open) => open.id,
                None => db.open_pos_session(company_id, 20_000)?.id,
            };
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
                if v_pfand > 0 { db.redeem_voucher_for_pfand(company_id, current_period_id(), &vcode, v_pfand, &table.venue_name)?; }
            }
            if pay_pfand > 0 {
                let pf_key = format!("pos-table-{table_id}-{now_ms}-{nonce}-pfand");
                let (_sess, outcome) = db.record_pos_pfand_sale_verified(open_session_id, &pf_key, &PosReceiptInput { amount_minor: pay_pfand, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) }, verified_tok.as_ref())?;
                if outcome != statera_core::pos::PosOutcome::Recorded { return Err(StoreError::Integrity(format!("POS Pfand rejected by register safety rule: {outcome:?}"))); }
            }
            let primary_vat: u64 = if payable > 0 {
                let mut scaled: Vec<(u64, u64)> = Vec::new();
                if sp.pay_0 > 0 { scaled.push((0, sp.pay_0)); }
                if sp.pay_7 > 0 { scaled.push((700, sp.pay_7)); }
                if sp.pay_19 > 0 { scaled.push((1900, sp.pay_19)); }
                let pv = scaled.iter().max_by_key(|(_, amt)| *amt).map_or(if sp.pay_tip > 0 { 0 } else { 1900 }, |(bps, _)| *bps);
                for (idx, (bps, bucket_minor)) in scaled.into_iter().enumerate() {
                    let key = format!("pos-table-{table_id}-{now_ms}-{nonce}-vat{bps}-{idx}");
                    let (_sess, outcome) = db.record_pos_sale_verified(open_session_id, &key, bps, &PosReceiptInput { amount_minor: bucket_minor, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) }, verified_tok.as_ref())?;
                    if outcome != statera_core::pos::PosOutcome::Recorded { return Err(StoreError::Integrity(format!("POS sale rejected by register safety rule: {outcome:?}"))); }
                }
                if sp.pay_tip > 0 {
                    let tip_key = format!("pos-table-{table_id}-{now_ms}-{nonce}-tip");
                    let (_sess, outcome) = db.record_pos_tip_sale_verified(open_session_id, &tip_key, &PosReceiptInput { amount_minor: sp.pay_tip, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) }, verified_tok.as_ref())?;
                    if outcome != statera_core::pos::PosOutcome::Recorded { return Err(StoreError::Integrity(format!("POS tip rejected by register safety rule: {outcome:?}"))); }
                }
                if redeemed_minor > 0 {
                    let vkey = format!("pos-table-{table_id}-{now_ms}-{nonce}-voucher");
                    db.record_pos_voucher_receipt_verified(open_session_id, &vkey, pv, redeemed_minor, &resolved_stamp, verified_tok.as_ref())?;
                }
                pv
            } else {
                let pv = [(1900_u64, raw_19), (700_u64, raw_7), (0_u64, raw_0)].into_iter().max_by_key(|(_, a)| *a).map_or(1900, |(b, _)| b);
                let vkey = format!("pos-table-{table_id}-{now_ms}-{nonce}-voucher");
                db.record_pos_voucher_receipt_verified(open_session_id, &vkey, pv, gross_before_voucher, &resolved_stamp, verified_tok.as_ref())?;
                pv
            };
            let closed_at = Utc::now().to_rfc3339();
            db.conn_ref().execute(
                "UPDATE pos_kitchen_tickets SET status = 'closed', updated_at = ?1 WHERE company_id = ?2 AND table_id = ?3 AND status != 'closed'",
                params![closed_at, to_i64(company_id)?, to_i64(table_id)?],
            )?;
            db.save_pos_table_check_for_checkout(company_id, table_id, 0, "", &[])?;
            let (today_tx, now_hhmm_tx) = berlin_today_and_hhmm();
            let active_rows: Vec<(i64, i64, String)> = {
                let mut stmt = db.conn_ref().prepare(
                    "SELECT id, table_id, COALESCE(combined_table_ids_json, '[]') FROM pos_table_reservations
                     WHERE company_id = ?1 AND (status = 'seated' OR (status = 'booked' AND res_date = ?2 AND start_time <= ?3))",
                )?;
                stmt.query_map(params![to_i64(company_id)?, today_tx, now_hhmm_tx], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            let tid_i = to_i64(table_id)?;
            for (res_id, primary_tid, cj) in active_rows {
                let mut ids: Vec<u64> = serde_json::from_str(&cj).unwrap_or_default();
                if primary_tid != tid_i && !ids.contains(&table_id) { continue; }
                if let Ok(p) = to_u64(primary_tid) && !ids.contains(&p) { ids.push(p); }
                let mut any_partner_open = false;
                for partner_tid in ids.iter().copied().filter(|&id| id != table_id) {
                    let items_j: String = db.conn_ref().query_row(
                        "SELECT COALESCE(items_json, '[]') FROM pos_table_checks WHERE company_id = ?1 AND table_id = ?2",
                        params![to_i64(company_id)?, to_i64(partner_tid)?], |r| r.get(0),
                    ).optional()?.unwrap_or_else(|| "[]".to_owned());
                    let partner_items: Vec<serde_json::Value> = serde_json::from_str(&items_j).unwrap_or_default();
                    if partner_items.is_empty() { db.save_pos_table_check_for_checkout(company_id, partner_tid, 0, "", &[])?; } else { any_partner_open = true; }
                }
                if !any_partner_open {
                    db.conn_ref().execute("UPDATE pos_table_reservations SET status = 'completed', dining_stage = 'completed' WHERE id = ?1 AND company_id = ?2", params![res_id, to_i64(company_id)?])?;
                }
            }
            Ok((open_session_id, payable, primary_vat, is_german_fiscal, resolved_stamp, table.venue_name))
        })?;
        let _ = table_venue_name;
        let (today, _) = berlin_today_and_hhmm();
        let venue_for_wl: String = self.conn_ref().query_row("SELECT venue_name FROM pos_tables WHERE company_id = ?1 AND id = ?2", params![to_i64(company_id)?, to_i64(table_id)?], |r| r.get(0))?;
        if let Err(e) = self.auto_promote_next_waitlist_for_table(company_id, table_id, &today, &venue_for_wl) {
            eprintln!("[statera][pos] waitlist auto-promote after committed checkout failed (company={company_id}, table={table_id}): {e}");
        }
        let prefix = format!("pos-table-{table_id}-{now_ms}-{nonce}-%");
        let real_receipt_id: u64 = self.conn_ref().query_row("SELECT id FROM pos_receipts WHERE session_id = ?1 AND idempotency_key LIKE ?2 ORDER BY is_tip ASC, id DESC LIMIT 1", params![to_i64(open_session_id)?, prefix], |r| r.get::<_, i64>(0)).optional()?.and_then(|v| to_u64(v).ok()).unwrap_or(now_ms);
        if let Err(e) = self.fire_omarchy_workflows_for_event(company_id, "pos.checkout.completed", &serde_json::json!({ "table_id": table_id, "receipt_id": real_receipt_id, "amount_minor": payable, "venue_name": venue_for_wl })) {
            eprintln!("[statera][workflow] pos.checkout.completed dispatch failed (company={company_id}): {e}");
        }
        Ok(crate::slice34::PosReceiptRow {
            id: real_receipt_id, session_id: open_session_id, amount_minor: payable, method, vat_rate_bps: primary_vat_bps,
            tse_serial: if payable == 0 && !is_german_fiscal { "VOUCHER-SETTLED".to_owned() } else { resolved_stamp.tse_serial },
            tse_tx_number: resolved_stamp.transaction_number, tse_sig_counter: resolved_stamp.signature_counter,
            tse_sig_value: resolved_stamp.signature_value, certified_bsi: resolved_stamp.certified_bsi, created_at: Utc::now().to_rfc3339(),
        })
    }
}

/// Convert a UTC instant into exact EU Central European Time (`CET` UTC+1 / `CEST` UTC+2) wall-clock components.
pub(crate) fn utc_to_berlin(utc: chrono::DateTime<Utc>) -> chrono::DateTime<Utc> {
    let last_sun = |y: i32, m: u32| -> u32 { 31_u32.saturating_sub(chrono::NaiveDate::from_ymd_opt(y, m, 31).unwrap_or_else(|| utc.date_naive()).weekday().num_days_from_sunday()) };
    let (y, m, day, h) = (utc.year(), utc.month(), utc.day(), utc.hour());
    let cest = matches!(m, 4..=9) || (m == 3 && { let s = last_sun(y, 3); day > s || (day == s && h >= 1) }) || (m == 10 && { let s = last_sun(y, 10); day < s || (day == s && h < 1) });
    utc + chrono::Duration::hours(if cest { 2 } else { 1 })
}

/// Exact EU Central European Time (`CET` UTC+1 / `CEST` UTC+2) local date & `HH:MM`.
pub fn berlin_today_and_hhmm() -> (String, String) { let b = utc_to_berlin(Utc::now()); (b.format("%Y-%m-%d").to_string(), b.format("%H:%M").to_string()) }

pub(crate) use super::rfc3339_to_berlin_date;

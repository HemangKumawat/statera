//! POS Equal-Split / Partial Table Checkout (`÷2 / ÷3 / ÷4` or custom partial amount).
//!
//! Issues a KassenSichV-compliant TSE receipt for ONLY the partial payment amount (scaled
//! proportionally across the check's 19% / 7% / 0% / Pfand VAT buckets to the exact cent),
//! records cumulative `paid_minor` progress on `pos_table_checks`, and closes the table &
//! KDS tickets ONLY when cumulative `paid_minor >= check_total_minor`.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::pos::{PaymentMethod, PosReceiptInput, SessionState, TseProviderKind, TseStamp};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice34::PosReceiptRow;
use crate::slice9::{FiscalMode, PosCheckItem};

/// Result of a partial / equal-split POS table payment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartialCheckoutOutcome {
    pub receipt: PosReceiptRow,
    pub paid_minor: MinorUnits,
    pub remaining_minor: MinorUnits,
    pub check_total_minor: MinorUnits,
    pub table_closed: bool,
    pub split_label: String,
}

/// Proportionally scale `(vat19, vat7, vat0, pfand)` buckets so their sum equals `target_minor`
/// to the exact cent (assigning any ±1 cent rounding residual to the largest non-zero bucket).
#[must_use]
pub fn scale_vat_buckets_proportional(
    raw_19: u64,
    raw_7: u64,
    raw_0: u64,
    raw_pfand: u64,
    target_minor: u64,
) -> (u64, u64, u64, u64) {
    let total = raw_19
        .saturating_add(raw_7)
        .saturating_add(raw_0)
        .saturating_add(raw_pfand);
    if total == 0 || target_minor == 0 {
        return (0, 0, 0, 0);
    }
    if target_minor >= total {
        return (raw_19, raw_7, raw_0, raw_pfand);
    }
    let scale = |b: u64| -> u64 {
        u64::try_from((u128::from(b) * u128::from(target_minor) + u128::from(total) / 2) / u128::from(total))
            .unwrap_or(0)
    };
    let mut parts = [scale(raw_19), scale(raw_7), scale(raw_0), scale(raw_pfand)];
    let orig = [raw_19, raw_7, raw_0, raw_pfand];
    let sum: u64 = parts.iter().copied().sum();
    if let Some((idx, _)) = orig.iter().enumerate().max_by_key(|(_, v)| **v) {
        if sum < target_minor {
            parts[idx] = parts[idx].saturating_add(target_minor - sum);
        } else if sum > target_minor {
            parts[idx] = parts[idx].saturating_sub(sum - target_minor);
        }
    }
    (parts[0], parts[1], parts[2], parts[3])
}

/// Compute `(raw_19, raw_7, raw_0, raw_pfand)` buckets for a slice of POS check items.
pub fn compute_pos_item_vat_buckets(
    items: &[PosCheckItem],
    is_kleinunternehmer: bool,
) -> Result<(u64, u64, u64, u64), StoreError> {
    let (mut r19, mut r7, mut r0, mut rpf) = (0_u64, 0_u64, 0_u64, 0_u64);
    for item in items {
        let g = item.unit_minor.saturating_mul(item.qty);
        if statera_core::hospitality::is_pfand_deposit_text(&item.name) {
            rpf = rpf.saturating_add(g);
        } else if is_kleinunternehmer {
            r0 = r0.saturating_add(g);
        } else {
            match item.vat_bps {
                0 => r0 = r0.saturating_add(g),
                700 => r7 = r7.saturating_add(g),
                1900 => r19 = r19.saturating_add(g),
                other => {
                    return Err(StoreError::Integrity(format!(
                        "unsupported German VAT rate {other} bps on POS item '{}'",
                        item.name
                    )));
                }
            }
        }
    }
    Ok((r19, r7, r0, rpf))
}

impl StateraDb {
    /// Current cumulative partial payment amount (`paid_minor`) already recorded on a table check.
    pub fn get_pos_table_paid_minor(
        &self,
        company_id: CompanyId,
        table_id: u64,
    ) -> Result<MinorUnits, StoreError> {
        let raw: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT COALESCE(paid_minor, 0) FROM pos_table_checks WHERE company_id = ?1 AND table_id = ?2",
                params![to_i64(company_id)?, to_i64(table_id)?],
                |r| r.get(0),
            )
            .optional()?;
        Ok(u64::try_from(raw.unwrap_or(0).max(0)).unwrap_or(0))
    }

    /// Execute a partial / equal-split payment on an open POS table check.
    /// Issues a TSE-signed receipt strictly for `partial_amount_minor + tip_minor`, records
    /// `paid_minor` progress, and closes the table ONLY once `paid_minor >= check_total_minor`.
    #[expect(clippy::too_many_arguments, reason = "explicit partial split payment parameters and fiscal TSE stamp")]
    pub fn checkout_pos_table_partial(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        partial_amount_minor: MinorUnits,
        split_label: Option<&str>,
        method: PaymentMethod,
        tip_minor: MinorUnits,
        fiscal_mode: FiscalMode,
        certified_tse: Option<TseStamp>,
    ) -> Result<PartialCheckoutOutcome, StoreError> {
        if partial_amount_minor == 0 {
            return Err(StoreError::Integrity("partial_amount_minor must be > 0".to_owned()));
        }
        if tip_minor > 100_000 {
            return Err(StoreError::Integrity("POS tip exceeds maximum (€1,000)".to_owned()));
        }
        let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
        let nonce = statera_pqc::random_token_hex(4)?;
        let label = split_label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Teilzahlung")
            .chars()
            .take(64)
            .collect::<String>();

        let (open_session_id, payable, primary_vat_bps, resolved_stamp, new_paid, remaining_after, check_total, table_closed, venue_name) =
            self.run_atomic_tx("pos_partial_checkout", |db| {
                let table = db
                    .list_pos_tables(company_id)?
                    .into_iter()
                    .find(|t| t.id == table_id)
                    .ok_or_else(|| StoreError::NotFound(format!("pos table {table_id}")))?;
                if table.check_total_minor == 0 {
                    return Err(StoreError::Integrity("Cannot checkout an empty table check".to_owned()));
                }
                let already_paid = db.get_pos_table_paid_minor(company_id, table_id)?;
                let remaining_before = table.check_total_minor.saturating_sub(already_paid);
                if remaining_before == 0 {
                    return Err(StoreError::Conflict("Table check is already fully paid".to_owned()));
                }
                if partial_amount_minor > remaining_before {
                    return Err(StoreError::Conflict(format!(
                        "partial_amount_minor ({partial_amount_minor}) exceeds remaining table balance ({remaining_before})"
                    )));
                }
                let pre_pfand: u64 = table
                    .items
                    .iter()
                    .filter(|i| statera_core::hospitality::is_pfand_deposit_text(&i.name))
                    .map(|i| i.unit_minor.saturating_mul(i.qty))
                    .sum();
                let is_ku = db.check_kleinunternehmer_for_sale(
                    company_id,
                    table.check_total_minor.saturating_sub(pre_pfand),
                )?;
                let (raw_19, raw_7, raw_0, raw_pfand) = compute_pos_item_vat_buckets(&table.items, is_ku)?;
                let (p19, p7, p0, ppfand) =
                    scale_vat_buckets_proportional(raw_19, raw_7, raw_0, raw_pfand, partial_amount_minor);
                let payable = partial_amount_minor
                    .checked_add(tip_minor)
                    .ok_or_else(|| StoreError::Integrity("POS partial checkout total overflow".to_owned()))?;
                let exp_v0 = p0.saturating_add(ppfand).saturating_add(tip_minor);

                let eff_mode = if db.is_latched_de_prod()? { FiscalMode::DeProd } else { fiscal_mode };
                let (is_german_fiscal, resolved_stamp, verified_tok) = match eff_mode {
                    FiscalMode::DeProd => {
                        let Some(stamp) = certified_tse else {
                            return Err(StoreError::Forbidden(
                                "German KassenSichV de_prod mode requires a certified BSI TSE stamp".to_owned(),
                            ));
                        };
                        let tok = db.verify_and_consume_certified_tse_stamp(
                            company_id,
                            &stamp,
                            payable,
                            Some((p19, p7, exp_v0)),
                            Some(&table.venue_name),
                        )?;
                        (true, stamp, Some(tok))
                    }
                    FiscalMode::DevSandbox => {
                        let stamp = certified_tse.unwrap_or_else(|| {
                            let serial = format!(
                                "SANDBOX-UNVERIFIED-{}",
                                table.venue_name.chars().filter(char::is_ascii_alphanumeric).take(4).collect::<String>().to_ascii_uppercase()
                            );
                            TseStamp {
                                provider: TseProviderKind::SandboxUnverified,
                                tse_serial: serial.clone(),
                                transaction_number: now_ms,
                                signature_counter: now_ms,
                                signature_value: sha3_256_hex(format!("sandbox-split|{table_id}|{now_ms}|{serial}").as_bytes()),
                                certified_bsi: false,
                            }
                        });
                        (false, stamp, None)
                    }
                };
                let open_session_id = match db.list_pos_sessions(company_id)?.into_iter().find(|s| s.state == SessionState::Opened) {
                    Some(open) => open.id,
                    None => db.open_pos_session(company_id, 20_000)?.id,
                };
                if ppfand > 0 {
                    let pf_key = format!("pos-partial-{table_id}-{now_ms}-{nonce}-pfand");
                    let (_s, outcome) = db.record_pos_pfand_sale_verified(
                        open_session_id,
                        &pf_key,
                        &PosReceiptInput { amount_minor: ppfand, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) },
                        verified_tok.as_ref(),
                    )?;
                    if outcome != statera_core::pos::PosOutcome::Recorded {
                        return Err(StoreError::Integrity(format!("POS partial Pfand rejected: {outcome:?}")));
                    }
                }
                let mut buckets = Vec::new();
                if p0 > 0 { buckets.push((0_u64, p0)); }
                if p7 > 0 { buckets.push((700_u64, p7)); }
                if p19 > 0 { buckets.push((1900_u64, p19)); }
                let primary_vat = buckets.iter().max_by_key(|(_, a)| *a).map_or(1900, |(b, _)| *b);
                for (idx, (bps, amt)) in buckets.into_iter().enumerate() {
                    let key = format!("pos-partial-{table_id}-{now_ms}-{nonce}-vat{bps}-{idx}");
                    let (_s, outcome) = db.record_pos_sale_verified(
                        open_session_id,
                        &key,
                        bps,
                        &PosReceiptInput { amount_minor: amt, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) },
                        verified_tok.as_ref(),
                    )?;
                    if outcome != statera_core::pos::PosOutcome::Recorded {
                        return Err(StoreError::Integrity(format!("POS partial sale rejected: {outcome:?}")));
                    }
                }
                if tip_minor > 0 {
                    let tip_key = format!("pos-partial-{table_id}-{now_ms}-{nonce}-tip");
                    let (_s, outcome) = db.record_pos_tip_sale_verified(
                        open_session_id,
                        &tip_key,
                        &PosReceiptInput { amount_minor: tip_minor, method, is_german_fiscal, tse: Some(resolved_stamp.clone()) },
                        verified_tok.as_ref(),
                    )?;
                    if outcome != statera_core::pos::PosOutcome::Recorded {
                        return Err(StoreError::Integrity(format!("POS partial tip rejected: {outcome:?}")));
                    }
                }
                let new_paid = already_paid.saturating_add(partial_amount_minor);
                let remaining_after = table.check_total_minor.saturating_sub(new_paid);
                let table_closed = remaining_after == 0;
                let now_iso = Utc::now().to_rfc3339();
                if table_closed {
                    db.conn_ref().execute(
                        "UPDATE pos_kitchen_tickets SET status = 'closed', updated_at = ?1 WHERE company_id = ?2 AND table_id = ?3 AND status != 'closed'",
                        params![now_iso, to_i64(company_id)?, to_i64(table_id)?],
                    )?;
                    db.save_pos_table_check_for_checkout(company_id, table_id, 0, "", &[])?;
                    db.conn_ref().execute(
                        "UPDATE pos_table_checks SET paid_minor = 0 WHERE company_id = ?1 AND table_id = ?2",
                        params![to_i64(company_id)?, to_i64(table_id)?],
                    )?;
                    let (today_tx, now_hhmm_tx) = crate::slice9::berlin_today_and_hhmm();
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
                } else {
                    db.conn_ref().execute(
                        "UPDATE pos_table_checks SET paid_minor = ?1, updated_at = ?2 WHERE company_id = ?3 AND table_id = ?4",
                        params![to_i64(new_paid)?, now_iso, to_i64(company_id)?, to_i64(table_id)?],
                    )?;
                }
                Ok((
                    open_session_id, payable, primary_vat, resolved_stamp,
                    new_paid, remaining_after, table.check_total_minor, table_closed, table.venue_name,
                ))
            })?;

        let prefix = format!("pos-partial-{table_id}-{now_ms}-{nonce}-%");
        let real_receipt_id: u64 = self
            .conn_ref()
            .query_row(
                "SELECT id FROM pos_receipts WHERE session_id = ?1 AND idempotency_key LIKE ?2 ORDER BY is_tip ASC, id DESC LIMIT 1",
                params![to_i64(open_session_id)?, prefix],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .and_then(|v| to_u64(v).ok())
            .unwrap_or(now_ms);
        if table_closed {
            let (today, _) = crate::slice9::berlin_today_and_hhmm();
            let _ = self.auto_promote_next_waitlist_for_table(company_id, table_id, &today, &venue_name);
            let _ = self.fire_omarchy_workflows_for_event(
                company_id,
                "pos.checkout.completed",
                &serde_json::json!({ "table_id": table_id, "receipt_id": real_receipt_id, "amount_minor": payable, "venue_name": venue_name }),
            );
        }
        Ok(PartialCheckoutOutcome {
            receipt: PosReceiptRow {
                id: real_receipt_id,
                session_id: open_session_id,
                amount_minor: payable,
                method,
                vat_rate_bps: primary_vat_bps,
                tse_serial: resolved_stamp.tse_serial,
                tse_tx_number: resolved_stamp.transaction_number,
                tse_sig_counter: resolved_stamp.signature_counter,
                tse_sig_value: resolved_stamp.signature_value,
                certified_bsi: resolved_stamp.certified_bsi,
                created_at: Utc::now().to_rfc3339(),
            },
            paid_minor: new_paid,
            remaining_minor: remaining_after,
            check_total_minor: check_total,
            table_closed,
            split_label: label,
        })
    }
}

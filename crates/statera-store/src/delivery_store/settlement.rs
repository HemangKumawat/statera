//! Delivery Accept (KDS Injection + BSI TSE Fiscalization), Status Transitions & Payout Settlement Reconciliation.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use statera_core::delivery::{
    DeliveryPlatform, DeliveryStatus, build_native_order_callback, can_transition_delivery,
    check_payout_reconcile,
};
use statera_core::pos::{PaymentMethod, PosReceiptInput, SessionState, TseProviderKind, TseStamp};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::FiscalMode;

use super::{DeliveryOrderRow, DeliverySettlementRow};

#[derive(Debug, Clone, Deserialize)]
pub struct DeliveryReconcileReq {
    pub platform: String, pub period_from: String, pub period_to: String,
    #[serde(default)] pub adjustments_minor: u64, pub bank_payout_minor: u64,
}

impl StateraDb {
    /// Accept incoming delivery order: injects directly onto **Kitchen Display (KDS)**, signs real
    /// **BSI TSE** fiscal receipt split cleanly into 7% food / 19% drinks & fees (German
    /// `Saldierungsverbot` gross revenue), seals `ML-DSA-65` audit chain, and enqueues native
    /// platform accept callback!
    pub fn accept_delivery_order(
        &mut self,
        company_id: CompanyId,
        order_id: u64,
        prep_mins: u64,
        fiscal_mode: FiscalMode,
        certified_tse: Option<TseStamp>,
    ) -> Result<DeliveryOrderRow, StoreError> {
        let ord = self.get_delivery_order(company_id, order_id)?;
        let cur = DeliveryStatus::parse_str(&ord.status)
            .ok_or_else(|| StoreError::Integrity("invalid status".to_owned()))?;
        if !can_transition_delivery(cur, DeliveryStatus::Accepted) {
            return Err(StoreError::Conflict(format!(
                "Cannot accept delivery order in state '{}'",
                ord.status
            )));
        }
        let eff_mode = if self.is_latched_de_prod()? { FiscalMode::DeProd } else { fiscal_mode };
        let (is_german_fiscal, stamp) = match eff_mode {
            FiscalMode::DeProd => {
                let Some(s) = certified_tse else {
                    return Err(StoreError::Forbidden(
                        "German KassenSichV de_prod requires a certified BSI TSE stamp".to_owned(),
                    ));
                };
                (true, s)
            }
            FiscalMode::DevSandbox => {
                let ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
                let st = certified_tse.unwrap_or_else(|| TseStamp {
                    provider: TseProviderKind::SandboxUnverified,
                    tse_serial: format!("SANDBOX-DELIV-{}", ord.platform.to_ascii_uppercase()),
                    transaction_number: ms,
                    signature_counter: ms,
                    signature_value: sha3_256_hex(format!("deliv|{order_id}|{ms}").as_bytes()),
                    certified_bsi: false,
                });
                (false, st)
            }
        };

        // Single atomic transaction across incoming claim, TSE stamp consumption, POS VAT buckets,
        // KDS ticket creation, preparing transition, and ML-DSA-65 audit append — zero orphaned state on error.
        let (_kds_id, _tse_receipt_id) = self.run_atomic_tx("accept_delivery_order", |db| {
            let claimed = db.conn_ref().execute(
                "UPDATE delivery_orders SET status = 'accepting' WHERE company_id = ?1 AND id = ?2 AND status = 'incoming'",
                params![to_i64(company_id)?, to_i64(order_id)?],
            )?;
            if claimed == 0 {
                return Err(StoreError::Conflict(format!("Delivery order #{order_id} was already accepted or transitioned")));
            }
            let bucket_sum = ord.food_7pct_minor.saturating_add(ord.drinks_19pct_minor).saturating_add(ord.delivery_fee_minor);
            let gross_non_pfand_tip = ord.gross_total_minor.saturating_sub(ord.deposit_pfand_minor).saturating_sub(ord.tip_minor);
            let taxable_items = bucket_sum.max(gross_non_pfand_tip);
            let is_ku = db.check_kleinunternehmer_for_sale(company_id, taxable_items)?;
            let verified_tok = if is_german_fiscal {
                let expected_gross = ord.gross_total_minor.max(bucket_sum.saturating_add(ord.deposit_pfand_minor).saturating_add(ord.tip_minor));
                let exp_vat = if is_ku {
                    (0_u64, 0_u64, expected_gross)
                } else {
                    let v19 = ord.drinks_19pct_minor.saturating_add(ord.delivery_fee_minor);
                    (v19, ord.food_7pct_minor, expected_gross.saturating_sub(v19.saturating_add(ord.food_7pct_minor)))
                };
                Some(db.verify_and_consume_certified_tse_stamp(company_id, &stamp, expected_gross, Some(exp_vat), Some(&ord.venue_name))?)
            } else { None };
            let open_sess = {
                let sessions = db.list_pos_sessions(company_id)?;
                if let Some(s) = sessions.into_iter().find(|s| s.state == SessionState::Opened) { s.id } else { db.open_pos_session(company_id, 20_000)?.id }
            };
            let method = if ord.payment_status == "cash_on_delivery" { PaymentMethod::Cash } else { PaymentMethod::Card };
            let buckets: [(u64, u64); 3] = if is_ku {
                [(0_u64, taxable_items), (0_u64, 0), (0_u64, 0)]
            } else {
                let rev0_exempt = taxable_items.saturating_sub(bucket_sum);
                [(700_u64, ord.food_7pct_minor), (1900_u64, ord.drinks_19pct_minor.saturating_add(ord.delivery_fee_minor)), (0_u64, rev0_exempt)]
            };
            let mut recorded_any = false;
            for (idx, (bps, amt)) in buckets.into_iter().enumerate() {
                if amt == 0 { continue; }
                let key = format!("delivery-{}-{order_id}-vat{bps}-{idx}", ord.platform);
                let (_, outcome) = db.record_pos_sale_verified(open_sess, &key, bps, &PosReceiptInput { amount_minor: amt, method, is_german_fiscal, tse: Some(stamp.clone()) }, verified_tok.as_ref())?;
                if outcome != statera_core::pos::PosOutcome::Recorded {
                    return Err(StoreError::Integrity(format!("Delivery POS fiscalization rejected by register safety rule: {outcome:?}")));
                }
                recorded_any = true;
            }
            if ord.tip_minor > 0 {
                let tip_key = format!("delivery-{}-{order_id}-tip", ord.platform);
                let (_, outcome) = db.record_pos_tip_sale_verified(open_sess, &tip_key, &PosReceiptInput { amount_minor: ord.tip_minor, method, is_german_fiscal, tse: Some(stamp.clone()) }, verified_tok.as_ref())?;
                if outcome != statera_core::pos::PosOutcome::Recorded {
                    return Err(StoreError::Integrity(format!("Delivery POS tip rejected by register safety rule: {outcome:?}")));
                }
                recorded_any = true;
            }
            if ord.deposit_pfand_minor > 0 {
                use statera_core::ledger::{JournalLine, JournalMove, MoveState};
                let ca = db.chart_accounts(company_id)?;
                let debit_acc = if method == PaymentMethod::Cash { ca.cash } else { ca.bank };
                let pfand_key = format!("delivery-{}-{order_id}-pfand", ord.platform);
                db.post_journal_move(
                    &pfand_key,
                    &JournalMove {
                        id: 0,
                        company_id,
                        period_id: crate::slice2::current_period_id(),
                        state: MoveState::Draft,
                        reference: format!("PFAND-{}", ord.display_code),
                        lines: vec![
                            JournalLine { company_id, account_id: debit_acc, debit: ord.deposit_pfand_minor, credit: 0, label: format!("Delivery Pfand deposit {}", ord.display_code) },
                            JournalLine { company_id, account_id: ca.pfand_liability, debit: 0, credit: ord.deposit_pfand_minor, label: format!("Refundable Pfand liability {}", ord.display_code) },
                        ],
                    },
                )?;
            }
            if matches!(ord.payment_status.as_str(), "paid_online" | "prepaid_platform") && ord.gross_total_minor > 0 {
                db.post_direct_order_prepaid_clearing_tx(company_id, order_id, &ord.display_code, ord.gross_total_minor)?;
            }
            let tse_receipt_id: Option<u64> = if recorded_any {
                db.conn_ref()
                    .query_row(
                        "SELECT id FROM pos_receipts WHERE session_id = ?1 ORDER BY id DESC LIMIT 1",
                        params![to_i64(open_sess)?],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                    .and_then(|v| u64::try_from(v).ok())
            } else {
                None
            };
            let kds_items: Vec<serde_json::Value> = ord
                .items
                .iter()
                .map(|it| {
                    let mods = if it.modifiers.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", it.modifiers.join(", "))
                    };
                    serde_json::json!({
                        "menu_item_id": 0,
                        "name": format!("{}{mods}", it.name),
                        "qty": it.qty,
                        "unit_minor": it.unit_minor,
                        "vat_bps": it.vat_bps,
                        "course": "Delivery",
                        "seat_no": null
                    })
                })
                .collect();
            let now = Utc::now().to_rfc3339();
            let kds_label = format!("{} · {}", ord.platform.to_ascii_uppercase(), ord.display_code);
            let kds_note = format!(
                "{} | PIN {} | {}",
                ord.customer_name,
                ord.courier_pin,
                if ord.allergy_note.is_empty() { "No allergies noted" } else { &ord.allergy_note }
            );
            let signer = db.audit_signer()?;
            db.conn_ref().execute(
                "INSERT INTO pos_kitchen_tickets
                 (company_id, table_id, table_label, venue_name, course, items_json, notes, status, guest_count, fired_at, updated_at)
                 VALUES (?1, 0, ?2, ?3, ?4, ?5, ?6, 'cooking', 1, ?7, ?7)",
                params![
                    to_i64(company_id)?,
                    kds_label,
                    ord.venue_name,
                    format!("Delivery · {prep_mins}m"),
                    serde_json::to_string(&kds_items)?,
                    kds_note,
                    now
                ],
            )?;
            let kds_id = to_u64(db.conn_ref().last_insert_rowid())?;
            db.conn_ref().execute(
                "UPDATE delivery_orders SET status = 'preparing', prep_mins = ?1, kds_ticket_id = ?2,
                 tse_receipt_id = ?3, updated_at = ?4 WHERE company_id = ?5 AND id = ?6",
                params![
                    to_i64(prep_mins.clamp(5, 180))?,
                    to_i64(kds_id)?,
                    tse_receipt_id.map(to_i64).transpose()?,
                    now,
                    to_i64(company_id)?,
                    to_i64(order_id)?
                ],
            )?;
            let audit_msg = format!(
                "company={company_id}|platform={}|order={}|gross={}|comm={}|comm_vat={}|rc13b={}|net={}|kds={kds_id}",
                ord.platform, ord.external_order_id, ord.gross_total_minor, ord.commission_minor,
                ord.commission_vat_minor, ord.reverse_charge_13b, ord.net_payout_minor
            );
            signer.append_tx(db.conn_ref(), "delivery.accept_fiscalized", audit_msg.as_bytes())?;
            if let Ok(ch) = db.get_channel_secret_by_id(company_id, ord.channel_id)
                && let Some(plat) = DeliveryPlatform::parse_slug(&ch.row.platform)
                && plat != DeliveryPlatform::DirectWebshop
            {
                let (path, payload) = build_native_order_callback(
                    plat,
                    &ch.row.external_store_id,
                    &ord.external_order_id,
                    "accept",
                    prep_mins,
                    "",
                );
                let _ = db.enqueue_delivery_outbox(company_id, &ch.row, "accept_order", &path, &payload)?;
            }
            Ok((kds_id, tse_receipt_id))
        })?;
        self.get_delivery_order(company_id, order_id)
    }

    /// Exact `(gross, vat19, vat7, vat0)` buckets from persisted `pos_receipts` + `deposit_pfand_minor`
    /// for an accepted delivery order (matches original signed TSE VAT split without re-checking KU).
    pub fn delivery_order_cancel_vat_buckets(&self, company_id: CompanyId, order_id: u64) -> Result<(u64, u64, u64, u64), StoreError> {
        let ord = self.get_delivery_order(company_id, order_id)?;
        let key_pat = format!("delivery-{}-{}-%", ord.platform, ord.id);
        let mut stmt = self.conn_ref().prepare(
            "SELECT r.vat_rate_bps, r.is_tip, COALESCE(r.is_pfand, 0), r.amount_minor
             FROM pos_receipts r JOIN pos_sessions s ON s.id = r.session_id
             WHERE s.company_id = ?1 AND r.idempotency_key LIKE ?2",
        )?;
        let (mut v19, mut v7, mut v0) = (0_u64, 0_u64, ord.deposit_pfand_minor);
        let rows = stmt.query_map(params![to_i64(company_id)?, key_pat], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, i64>(2)? != 0, to_u64(r.get::<_, i64>(3)?).unwrap_or(0)))
        })?;
        for row in rows {
            let (bps, is_tip, is_pfand, amt) = row?;
            if is_tip || is_pfand || bps == 0 { v0 = v0.saturating_add(amt); }
            else if bps == 1900 { v19 = v19.saturating_add(amt); }
            else if bps == 700 { v7 = v7.saturating_add(amt); }
            else { v0 = v0.saturating_add(amt); }
        }
        let gross = v19.saturating_add(v7).saturating_add(v0);
        Ok((gross, v19, v7, v0))
    }

    pub fn advance_delivery_order_status(
        &mut self, company_id: CompanyId, order_id: u64, next_status_str: &str, reason: &str,
    ) -> Result<DeliveryOrderRow, StoreError> {
        self.advance_delivery_order_status_with_tse(company_id, order_id, next_status_str, reason, FiscalMode::DevSandbox, None)
    }

    pub fn advance_delivery_order_status_with_tse(
        &mut self, company_id: CompanyId, order_id: u64, next_status_str: &str, reason: &str,
        fiscal_mode: FiscalMode, storno_stamp: Option<&TseStamp>,
    ) -> Result<DeliveryOrderRow, StoreError> {
        let next = DeliveryStatus::parse_str(next_status_str)
            .ok_or_else(|| StoreError::Integrity(format!("Unknown status '{next_status_str}'")))?;
        let now = Utc::now().to_rfc3339();
        self.run_atomic_tx("advance_delivery_order_status", |db| {
            let ord = db.get_delivery_order(company_id, order_id)?;
            let cur = DeliveryStatus::parse_str(&ord.status)
                .ok_or_else(|| StoreError::Integrity("invalid current status".to_owned()))?;
            if !can_transition_delivery(cur, next) {
                return Err(StoreError::Conflict(format!("Invalid delivery transition '{}' -> '{}'", ord.status, next.as_str())));
            }
            if next == DeliveryStatus::Cancelled && cur != DeliveryStatus::Incoming
                && (fiscal_mode == FiscalMode::DeProd || db.is_latched_de_prod()?)
            {
                let (gross, v19, v7, v0) = db.delivery_order_cancel_vat_buckets(company_id, order_id)?;
                if gross > 0 {
                    let Some(stamp) = storno_stamp else {
                        return Err(StoreError::Forbidden("German KassenSichV de_prod requires a verified BSI TSE AVBelegstorno to cancel an accepted delivery order".to_owned()));
                    };
                    db.verify_server_certified_tse_storno_bound(company_id, stamp, gross, Some((v19, v7, v0)), Some(&ord.venue_name))?;
                    db.mark_tse_stamp_consumed(company_id, stamp)?;
                }
            }
            db.conn_ref().execute(
                "UPDATE delivery_orders SET status = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
                params![next.as_str(), now, to_i64(company_id)?, to_i64(order_id)?],
            )?;
            if next == DeliveryStatus::Cancelled && cur != DeliveryStatus::Incoming {
                db.post_delivery_cancel_storno_tx(company_id, &ord, reason)?;
            }
            if let Some(kds_id) = ord.kds_ticket_id {
                let kds_s = match next {
                    DeliveryStatus::ReadyForPickup => Some("ready"),
                    DeliveryStatus::PickedUp | DeliveryStatus::Delivered | DeliveryStatus::Cancelled => Some("served"),
                    _ => None,
                };
                if let Some(ks) = kds_s {
                    db.advance_kitchen_ticket(company_id, kds_id, ks)?;
                }
            }
            if let Ok(ch) = db.get_channel_secret_by_id(company_id, ord.channel_id)
                && let Some(plat) = DeliveryPlatform::parse_slug(&ch.row.platform)
                && plat != DeliveryPlatform::DirectWebshop
            {
                let cb_act = match next {
                    DeliveryStatus::ReadyForPickup => Some("ready"),
                    DeliveryStatus::Rejected => Some("reject"),
                    DeliveryStatus::Cancelled => Some("cancel"),
                    _ => None,
                };
                if let Some(act) = cb_act {
                    let (path, payload) = build_native_order_callback(
                        plat, &ch.row.external_store_id, &ord.external_order_id, act, ord.prep_mins, reason,
                    );
                    let _ = db.enqueue_delivery_outbox(company_id, &ch.row, &format!("order_{act}"), &path, &payload)?;
                }
            }
            Ok(())
        })?;
        self.get_delivery_order(company_id, order_id)
    }

    pub fn list_delivery_settlements(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<DeliverySettlementRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, platform, clearing_account_code, period_from, period_to,
                    order_count, gross_total_minor, commission_total_minor, commission_vat_minor,
                    adjustments_minor, expected_net_minor, bank_payout_minor, reconciled, created_at
             FROM delivery_settlements WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(DeliverySettlementRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                    platform: r.get(2)?,
                    clearing_account_code: r.get(3)?,
                    period_from: r.get(4)?,
                    period_to: r.get(5)?,
                    order_count: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
                    gross_total_minor: u64::try_from(r.get::<_, i64>(7)?).unwrap_or(0),
                    commission_total_minor: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(0),
                    commission_vat_minor: u64::try_from(r.get::<_, i64>(9)?).unwrap_or(0),
                    adjustments_minor: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(0),
                    expected_net_minor: u64::try_from(r.get::<_, i64>(11)?).unwrap_or(0),
                    bank_payout_minor: u64::try_from(r.get::<_, i64>(12)?).unwrap_or(0),
                    reconciled: r.get::<_, i64>(13)? != 0,
                    created_at: r.get(14)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Reconcile unreconciled `delivered` orders for a platform against the exact bank payout
    /// and post a balanced, idempotent GL settlement entry (bank payout, fees, Vorsteuer/§ 13b `UStG`).
    pub fn reconcile_delivery_settlement(
        &mut self,
        company_id: CompanyId,
        req: &DeliveryReconcileReq,
    ) -> Result<DeliverySettlementRow, StoreError> {
        let plat = DeliveryPlatform::parse_slug(&req.platform)
            .ok_or_else(|| StoreError::Integrity(format!("Unknown platform '{}'", req.platform)))?;
        let p_from = req.period_from.trim().to_owned();
        let p_to = req.period_to.trim().to_owned();
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        self.run_atomic_tx("reconcile_delivery_settlement", |db| {
            let order_rows: Vec<(i64, u64, u64, u64, u64, bool)> = {
                let mut stmt = db.conn_ref().prepare(
                    "SELECT id, gross_total_minor, commission_minor, commission_vat_minor, net_payout_minor, reverse_charge_13b, created_at
                     FROM delivery_orders
                     WHERE company_id = ?1 AND platform = ?2
                       AND status = 'delivered' AND settlement_batch_id IS NULL
                       AND payment_status IN ('paid_online', 'prepaid_platform')
                     ORDER BY id ASC",
                )?;
                let mut out = Vec::new();
                for row in stmt.query_map(params![to_i64(company_id)?, plat.as_str()], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        u64::try_from(r.get::<_, i64>(1)?.max(0)).unwrap_or(0),
                        u64::try_from(r.get::<_, i64>(2)?.max(0)).unwrap_or(0),
                        u64::try_from(r.get::<_, i64>(3)?.max(0)).unwrap_or(0),
                        u64::try_from(r.get::<_, i64>(4)?.max(0)).unwrap_or(0),
                        r.get::<_, i64>(5)? != 0,
                        r.get::<_, String>(6)?,
                    ))
                })? {
                    let (id, g, c, cv, n, rc, ca) = row?;
                    let bday = crate::slice9::rfc3339_to_berlin_date(&ca);
                    if (p_from.is_empty() || bday >= p_from) && (p_to.is_empty() || bday <= p_to) {
                        out.push((id, g, c, cv, n, rc));
                    }
                }
                out
            };
            if order_rows.is_empty() {
                return Err(StoreError::Conflict(format!(
                    "No unreconciled delivered online-paid orders for '{}'",
                    plat.as_str()
                )));
            }
            let gross: MinorUnits = order_rows.iter().try_fold(0_u64, |acc, r| acc.checked_add(r.1))
                .ok_or_else(|| StoreError::Integrity("settlement gross overflow".to_owned()))?;
            let comm: MinorUnits = order_rows.iter().try_fold(0_u64, |acc, r| acc.checked_add(r.2))
                .ok_or_else(|| StoreError::Integrity("settlement commission overflow".to_owned()))?;
            let comm_vat: MinorUnits = order_rows.iter().try_fold(0_u64, |acc, r| acc.checked_add(r.3))
                .ok_or_else(|| StoreError::Integrity("settlement commission VAT overflow".to_owned()))?;
            let expected_net: MinorUnits = order_rows.iter().try_fold(0_u64, |acc, r| acc.checked_add(r.4))
                .ok_or_else(|| StoreError::Integrity("settlement net overflow".to_owned()))?;
            let rc_comm: MinorUnits = order_rows.iter().filter(|r| r.5).try_fold(0_u64, |acc, r| acc.checked_add(r.2))
                .ok_or_else(|| StoreError::Integrity("settlement 13b commission overflow".to_owned()))?;
            if !check_payout_reconcile(expected_net, req.adjustments_minor, req.bank_payout_minor) {
                return Err(StoreError::Conflict(format!(
                    "Settlement cent mismatch: expected_net={expected_net} - adj={} != bank_payout={}",
                    req.adjustments_minor, req.bank_payout_minor
                )));
            }
            db.conn_ref().execute(
                "INSERT INTO delivery_settlements
                 (company_id, platform, clearing_account_code, period_from, period_to, order_count,
                  gross_total_minor, commission_total_minor, commission_vat_minor, adjustments_minor,
                  expected_net_minor, bank_payout_minor, reconciled, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,1,?13)",
                params![
                    to_i64(company_id)?, plat.as_str(), plat.default_clearing_account(),
                    p_from, p_to, to_i64(u64::try_from(order_rows.len()).unwrap_or(0))?,
                    to_i64(gross)?, to_i64(comm)?, to_i64(comm_vat)?,
                    to_i64(req.adjustments_minor)?, to_i64(expected_net)?, to_i64(req.bank_payout_minor)?, now
                ],
            )?;
            let batch_id = to_u64(db.conn_ref().last_insert_rowid())?;
            for &(oid, _, _, _, _, _) in &order_rows {
                let changed = db.conn_ref().execute(
                    "UPDATE delivery_orders SET settlement_batch_id = ?1 WHERE company_id = ?2 AND id = ?3 AND settlement_batch_id IS NULL",
                    params![to_i64(batch_id)?, to_i64(company_id)?, oid],
                )?;
                if changed != 1 {
                    return Err(StoreError::Conflict(format!("delivery order #{oid} was concurrently settled")));
                }
            }
            db.post_delivery_settlement_gl_tx(&super::sync::DeliverySettlementGl {
                company_id, batch_id, platform: plat, gross_minor: gross, comm_minor: comm, comm_vat_minor: comm_vat,
                rc_comm_minor: rc_comm, expected_net_minor: expected_net, adjustments_minor: req.adjustments_minor, bank_payout_minor: req.bank_payout_minor,
            })?;
            let audit_msg = format!(
                "company={company_id}|platform={}|batch={batch_id}|orders={}|gross={gross}|comm={comm}|bank={}",
                plat.as_str(), order_rows.len(), req.bank_payout_minor
            );
            signer.append_tx(db.conn_ref(), "delivery.settlement_reconciled", audit_msg.as_bytes())?;
            Ok(DeliverySettlementRow {
                id: batch_id, company_id, platform: plat.as_str().to_owned(), clearing_account_code: plat.default_clearing_account().to_owned(),
                period_from: p_from, period_to: p_to, order_count: u64::try_from(order_rows.len()).unwrap_or(0),
                gross_total_minor: gross, commission_total_minor: comm, commission_vat_minor: comm_vat,
                adjustments_minor: req.adjustments_minor, expected_net_minor: expected_net,
                bank_payout_minor: req.bank_payout_minor, reconciled: true, created_at: now,
            })
        })
    }
}

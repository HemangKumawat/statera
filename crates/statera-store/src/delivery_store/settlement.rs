//! Delivery Accept (KDS Injection + BSI TSE Fiscalization), Status Transitions & Payout Settlement Reconciliation.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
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
    pub platform: String,
    pub period_from: String,
    pub period_to: String,
    #[serde(default)]
    pub adjustments_minor: u64,
    pub bank_payout_minor: u64,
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
        let (is_german_fiscal, stamp) = match fiscal_mode {
            FiscalMode::DeProd => {
                let Some(s) = certified_tse else {
                    return Err(StoreError::Forbidden(
                        "German KassenSichV de_prod requires a certified BSI TSE stamp".to_owned(),
                    ));
                };
                if !s.certified_bsi || s.provider == TseProviderKind::SandboxUnverified {
                    return Err(StoreError::Forbidden("Uncertified TSE stamp rejected in de_prod".to_owned()));
                }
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

        let open_sess = {
            let sessions = self.list_pos_sessions(company_id)?;
            if let Some(s) = sessions.into_iter().find(|s| s.state == SessionState::Opened) {
                s.id
            } else {
                self.open_pos_session(company_id, 20_000)?.id
            }
        };
        let method = if ord.payment_status == "cash_on_delivery" {
            PaymentMethod::Cash
        } else {
            PaymentMethod::Card
        };
        let buckets = [
            (700_u64, ord.food_7pct_minor),
            (1900_u64, ord.drinks_19pct_minor.saturating_add(ord.delivery_fee_minor)),
            (0_u64, ord.deposit_pfand_minor.saturating_add(ord.tip_minor)),
        ];
        for (idx, (bps, amt)) in buckets.into_iter().enumerate() {
            if amt == 0 {
                continue;
            }
            let key = format!("delivery-{}-{order_id}-vat{bps}-{idx}", ord.platform);
            let _ = self.record_pos_sale(
                open_sess,
                &key,
                bps,
                &PosReceiptInput {
                    amount_minor: amt,
                    method,
                    is_german_fiscal,
                    tse: Some(stamp.clone()),
                },
            )?;
        }
        let tse_receipt_id: Option<u64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM pos_receipts WHERE session_id = ?1 ORDER BY id DESC LIMIT 1",
                params![to_i64(open_sess)?],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .and_then(|v| u64::try_from(v).ok());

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
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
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
        let kds_id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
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
        signer.append_tx(&tx, "delivery.accept_fiscalized", audit_msg.as_bytes())?;
        tx.commit()?;

        if let Ok(ch) = self.get_channel_secret_by_id(company_id, ord.channel_id)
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
            let _ = self.enqueue_delivery_outbox(company_id, &ch.row, "accept_order", &path, &payload)?;
        }
        self.get_delivery_order(company_id, order_id)
    }

    pub fn advance_delivery_order_status(
        &mut self,
        company_id: CompanyId,
        order_id: u64,
        next_status_str: &str,
        reason: &str,
    ) -> Result<DeliveryOrderRow, StoreError> {
        let ord = self.get_delivery_order(company_id, order_id)?;
        let cur = DeliveryStatus::parse_str(&ord.status)
            .ok_or_else(|| StoreError::Integrity("invalid current status".to_owned()))?;
        let next = DeliveryStatus::parse_str(next_status_str)
            .ok_or_else(|| StoreError::Integrity(format!("Unknown status '{next_status_str}'")))?;
        if !can_transition_delivery(cur, next) {
            return Err(StoreError::Conflict(format!(
                "Invalid delivery transition '{}' -> '{}'",
                ord.status,
                next.as_str()
            )));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE delivery_orders SET status = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
            params![next.as_str(), now, to_i64(company_id)?, to_i64(order_id)?],
        )?;
        if let Some(kds_id) = ord.kds_ticket_id {
            let kds_s = match next {
                DeliveryStatus::ReadyForPickup => Some("ready"),
                DeliveryStatus::PickedUp | DeliveryStatus::Delivered | DeliveryStatus::Cancelled => Some("served"),
                _ => None,
            };
            if let Some(ks) = kds_s {
                let _ = self.advance_kitchen_ticket(company_id, kds_id, ks);
            }
        }
        if let Ok(ch) = self.get_channel_secret_by_id(company_id, ord.channel_id)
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
                    plat,
                    &ch.row.external_store_id,
                    &ord.external_order_id,
                    act,
                    ord.prep_mins,
                    reason,
                );
                let _ = self.enqueue_delivery_outbox(company_id, &ch.row, &format!("order_{act}"), &path, &payload)?;
            }
        }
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

    /// Reconcile unreconciled `delivered` orders for a platform against the exact bank payout.
    pub fn reconcile_delivery_settlement(
        &mut self,
        company_id: CompanyId,
        req: &DeliveryReconcileReq,
    ) -> Result<DeliverySettlementRow, StoreError> {
        let plat = DeliveryPlatform::parse_slug(&req.platform)
            .ok_or_else(|| StoreError::Integrity(format!("Unknown platform '{}'", req.platform)))?;
        let orders: Vec<DeliveryOrderRow> = self
            .list_delivery_orders(company_id, Some(plat.as_str()), 500)?
            .into_iter()
            .filter(|o| o.status == "delivered" && o.settlement_batch_id.is_none())
            .collect();
        if orders.is_empty() {
            return Err(StoreError::Conflict(format!(
                "No unreconciled delivered orders for '{}'",
                plat.as_str()
            )));
        }
        let gross: MinorUnits = orders.iter().map(|o| o.gross_total_minor).sum();
        let comm: MinorUnits = orders.iter().map(|o| o.commission_minor).sum();
        let comm_vat: MinorUnits = orders.iter().map(|o| o.commission_vat_minor).sum();
        let expected_net: MinorUnits = orders.iter().map(|o| o.net_payout_minor).sum();
        if !check_payout_reconcile(expected_net, req.adjustments_minor, req.bank_payout_minor) {
            return Err(StoreError::Conflict(format!(
                "Settlement cent mismatch: expected_net={expected_net} - adj={} != bank_payout={}",
                req.adjustments_minor, req.bank_payout_minor
            )));
        }
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO delivery_settlements
             (company_id, platform, clearing_account_code, period_from, period_to, order_count,
              gross_total_minor, commission_total_minor, commission_vat_minor, adjustments_minor,
              expected_net_minor, bank_payout_minor, reconciled, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,1,?13)",
            params![
                to_i64(company_id)?,
                plat.as_str(),
                plat.default_clearing_account(),
                req.period_from.trim(),
                req.period_to.trim(),
                to_i64(u64::try_from(orders.len()).unwrap_or(0))?,
                to_i64(gross)?,
                to_i64(comm)?,
                to_i64(comm_vat)?,
                to_i64(req.adjustments_minor)?,
                to_i64(expected_net)?,
                to_i64(req.bank_payout_minor)?,
                now
            ],
        )?;
        let batch_id = to_u64(tx.last_insert_rowid())?;
        for o in &orders {
            tx.execute(
                "UPDATE delivery_orders SET settlement_batch_id = ?1 WHERE company_id = ?2 AND id = ?3",
                params![to_i64(batch_id)?, to_i64(company_id)?, to_i64(o.id)?],
            )?;
        }
        let audit_msg = format!(
            "company={company_id}|platform={}|batch={batch_id}|orders={}|gross={gross}|comm={comm}|bank={}",
            plat.as_str(), orders.len(), req.bank_payout_minor
        );
        signer.append_tx(&tx, "delivery.settlement_reconciled", audit_msg.as_bytes())?;
        tx.commit()?;
        Ok(DeliverySettlementRow {
            id: batch_id,
            company_id,
            platform: plat.as_str().to_owned(),
            clearing_account_code: plat.default_clearing_account().to_owned(),
            period_from: req.period_from.trim().to_owned(),
            period_to: req.period_to.trim().to_owned(),
            order_count: u64::try_from(orders.len()).unwrap_or(0),
            gross_total_minor: gross,
            commission_total_minor: comm,
            commission_vat_minor: comm_vat,
            adjustments_minor: req.adjustments_minor,
            expected_net_minor: expected_net,
            bank_payout_minor: req.bank_payout_minor,
            reconciled: true,
            created_at: now,
        })
    }
}

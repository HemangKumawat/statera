//! Delivery Order Ingestion (HMAC-SHA256 / API-Key verified + idempotent) & Direct €0 Webshop.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use statera_core::CompanyId;
use statera_core::delivery::{
    CommissionTaxRegime, DeliveryFulfillment, DeliveryPlatform, NormalizedDeliveryItem,
    WebhookOutcome, can_auto_accept_delivery, compute_delivery_settlement,
    evaluate_delivery_webhook, normalize_delivery_payload,
};
use statera_pqc::{constant_time_eq, verify_hmac_sha256_hex};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::FiscalMode;

use super::{DeliveryChannelSecret, DeliveryOrderRow, now_unix_u64};

#[derive(Debug, Clone, Deserialize)]
pub struct DirectOrderItemReq {
    pub menu_item_id: u64,
    pub qty: u64,
    #[serde(default)]
    pub kitchen_note: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DirectOrderReq {
    pub venue_name: String,
    #[serde(default = "default_pickup")]
    pub fulfillment: String,
    pub customer_name: String,
    #[serde(default)]
    pub customer_phone: String,
    #[serde(default)]
    pub delivery_address: String,
    #[serde(default)]
    pub allergy_note: String,
    #[serde(default)]
    pub cutlery_requested: bool,
    #[serde(default = "default_packaging")]
    pub packaging_mode: String,
    #[serde(default)]
    pub tip_minor: u64,
    pub items: Vec<DirectOrderItemReq>,
}

fn default_pickup() -> String {
    "pickup".to_owned()
}
fn default_packaging() -> String {
    "disposable".to_owned()
}

pub(crate) fn order_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DeliveryOrderRow> {
    let items_json: String = r.get(15)?;
    let items: Vec<NormalizedDeliveryItem> = serde_json::from_str(&items_json).unwrap_or_default();
    Ok(DeliveryOrderRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        channel_id: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
        platform: r.get(3)?,
        venue_name: r.get(4)?,
        external_order_id: r.get(5)?,
        display_code: r.get(6)?,
        fulfillment_type: r.get(7)?,
        status: r.get(8)?,
        customer_name: r.get(9)?,
        customer_phone: r.get(10)?,
        delivery_address: r.get(11)?,
        courier_pin: r.get(12)?,
        cutlery_requested: r.get::<_, i64>(13)? != 0,
        packaging_mode: r.get::<_, String>(34).unwrap_or_else(|_| "disposable".to_owned()),
        allergy_note: r.get(14)?,
        items,
        food_7pct_minor: u64::try_from(r.get::<_, i64>(16)?).unwrap_or(0),
        drinks_19pct_minor: u64::try_from(r.get::<_, i64>(17)?).unwrap_or(0),
        delivery_fee_minor: u64::try_from(r.get::<_, i64>(18)?).unwrap_or(0),
        tip_minor: u64::try_from(r.get::<_, i64>(19)?).unwrap_or(0),
        deposit_pfand_minor: u64::try_from(r.get::<_, i64>(20)?).unwrap_or(0),
        gross_total_minor: u64::try_from(r.get::<_, i64>(21)?).unwrap_or(0),
        commission_minor: u64::try_from(r.get::<_, i64>(22)?).unwrap_or(0),
        commission_vat_minor: u64::try_from(r.get::<_, i64>(23)?).unwrap_or(0),
        reverse_charge_13b: r.get::<_, i64>(24)? != 0,
        net_payout_minor: u64::try_from(r.get::<_, i64>(25)?).unwrap_or(0),
        payment_status: r.get(26)?,
        prep_mins: u64::try_from(r.get::<_, i64>(27)?).unwrap_or(25),
        promised_at: r.get(28)?,
        kds_ticket_id: r.get::<_, Option<i64>>(29)?.and_then(|v| u64::try_from(v).ok()),
        tse_receipt_id: r.get::<_, Option<i64>>(30)?.and_then(|v| u64::try_from(v).ok()),
        settlement_batch_id: r.get::<_, Option<i64>>(31)?.and_then(|v| u64::try_from(v).ok()),
        created_at: r.get(32)?,
        updated_at: r.get(33)?,
    })
}

pub(crate) const ORDER_SELECT: &str = "SELECT id, company_id, channel_id, platform, venue_name,
    external_order_id, display_code, fulfillment_type, status, customer_name, customer_phone,
    delivery_address, courier_pin, cutlery_requested, allergy_note, items_json,
    food_7pct_minor, drinks_19pct_minor, delivery_fee_minor, tip_minor, deposit_pfand_minor,
    gross_total_minor, commission_minor, commission_vat_minor, reverse_charge_13b,
    net_payout_minor, payment_status, prep_mins, promised_at, kds_ticket_id, tse_receipt_id,
    settlement_batch_id, created_at, updated_at, COALESCE(packaging_mode, 'disposable') FROM delivery_orders";

fn verify_channel_auth(
    ch: &DeliveryChannelSecret,
    raw_body: &[u8],
    sig_header: Option<&str>,
    api_key_header: Option<&str>,
) -> bool {
    let sec = ch.webhook_secret.as_bytes();
    if sec.is_empty() {
        return false;
    }
    if let Some(sig) = sig_header {
        let trimmed = sig.trim().trim_start_matches("sha256=");
        if verify_hmac_sha256_hex(sec, raw_body, trimmed) {
            return true;
        }
    }
    if matches!(ch.row.platform.as_str(), "lieferando" | "glovo" | "custom")
        && let Some(k) = api_key_header
    {
        let cleaned = k.trim().trim_start_matches("Bearer ").trim();
        if constant_time_eq(cleaned.as_bytes(), sec) {
            return true;
        }
    }
    false
}

impl StateraDb {
    pub fn list_delivery_orders(
        &self,
        company_id: CompanyId,
        platform_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<DeliveryOrderRow>, StoreError> {
        let mut stmt = if platform_filter.is_some() {
            self.conn_ref().prepare(&format!(
                "{ORDER_SELECT} WHERE company_id = ?1 AND platform = ?2 ORDER BY id DESC LIMIT ?3"
            ))?
        } else {
            self.conn_ref().prepare(&format!(
                "{ORDER_SELECT} WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2"
            ))?
        };
        let lim = u64::try_from(limit).unwrap_or(50);
        let rows = if let Some(p) = platform_filter {
            stmt.query_map(params![to_i64(company_id)?, p, to_i64(lim)?], order_from_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map(params![to_i64(company_id)?, to_i64(lim)?], order_from_row)?
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok(rows)
    }

    pub fn get_delivery_order(
        &self,
        company_id: CompanyId,
        order_id: u64,
    ) -> Result<DeliveryOrderRow, StoreError> {
        self.conn_ref()
            .query_row(
                &format!("{ORDER_SELECT} WHERE company_id = ?1 AND id = ?2"),
                params![to_i64(company_id)?, to_i64(order_id)?],
                order_from_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("delivery order {order_id}")))
    }

    /// Read-only pre-flight auth check (uniform `false` for unknown store, disabled module/channel, or bad signature).
    pub fn verify_delivery_webhook_auth(
        &self,
        platform: DeliveryPlatform,
        external_store_id: &str,
        raw_body: &[u8],
        sig_header: Option<&str>,
        api_key_header: Option<&str>,
    ) -> Result<bool, StoreError> {
        let Ok(ch) = self.get_channel_secret_by_store(platform, external_store_id) else {
            return Ok(false);
        };
        if !self.is_module_enabled(ch.row.company_id, "delivery-aggregators")? {
            return Ok(false);
        }
        Ok(ch.row.enabled && verify_channel_auth(&ch, raw_body, sig_header, api_key_header))
    }

    /// Ingest a real Lieferando / Wolt / Uber Eats / Glovo / Bolt Food / Deliveroo webhook.
    pub fn ingest_delivery_webhook(
        &mut self,
        platform: DeliveryPlatform,
        external_store_id: &str,
        raw_body: &[u8],
        sig_header: Option<&str>,
        api_key_header: Option<&str>,
        fiscal_mode: FiscalMode,
    ) -> Result<(DeliveryOrderRow, bool), StoreError> {
        self.ingest_delivery_webhook_inner(platform, external_store_id, raw_body, (sig_header, api_key_header), fiscal_mode, true)
    }

    pub(super) fn ingest_delivery_webhook_inner(
        &mut self,
        platform: DeliveryPlatform,
        external_store_id: &str,
        raw_body: &[u8],
        auth: (Option<&str>, Option<&str>),
        fiscal_mode: FiscalMode,
        enforce_module: bool,
    ) -> Result<(DeliveryOrderRow, bool), StoreError> {
        let (sig_header, api_key_header) = auth;
        let Ok(ch) = self.get_channel_secret_by_store(platform, external_store_id) else {
            return Err(StoreError::Forbidden("invalid delivery webhook signature".to_owned()));
        };
        if enforce_module && !self.is_module_enabled(ch.row.company_id, "delivery-aggregators")? {
            return Err(StoreError::Forbidden("Module 'delivery-aggregators' is disabled for this workspace.".to_owned()));
        }
        let sig_valid = verify_channel_auth(&ch, raw_body, sig_header, api_key_header);
        if !ch.row.enabled || !sig_valid {
            return Err(StoreError::Forbidden("invalid delivery webhook signature".to_owned()));
        }
        let raw_val: serde_json::Value = serde_json::from_slice(raw_body)
            .map_err(|e| StoreError::Integrity(format!("Invalid webhook JSON: {e}")))?;
        let norm = normalize_delivery_payload(platform, &raw_val).map_err(StoreError::Integrity)?;

        let existing: Option<DeliveryOrderRow> = self
            .conn_ref()
            .query_row(
                &format!("{ORDER_SELECT} WHERE company_id = ?1 AND platform = ?2 AND external_order_id = ?3"),
                params![to_i64(ch.row.company_id)?, platform.as_str(), norm.external_order_id],
                order_from_row,
            )
            .optional()?;
        match evaluate_delivery_webhook(ch.row.enabled, sig_valid, existing.is_some()) {
            WebhookOutcome::DuplicateNoop => {
                return Ok((existing.ok_or_else(|| StoreError::Integrity("dup missing".to_owned()))?, true));
            }
            WebhookOutcome::RejectedBadSignature => {
                return Err(StoreError::Forbidden("Bad webhook signature".to_owned()));
            }
            WebhookOutcome::RejectedChannelDisabled => {
                return Err(StoreError::Forbidden("Channel disabled".to_owned()));
            }
            WebhookOutcome::Accepted => {}
        }

        let regime = CommissionTaxRegime::parse_str(&ch.row.commission_tax_regime);
        let settle = compute_delivery_settlement(norm.gross_total_minor, ch.row.commission_bps, 0, regime);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO delivery_orders
             (company_id, channel_id, platform, venue_name, external_order_id, display_code,
              fulfillment_type, status, customer_name, customer_phone, delivery_address,
              courier_pin, cutlery_requested, allergy_note, items_json,
              food_7pct_minor, drinks_19pct_minor, delivery_fee_minor, tip_minor,
              deposit_pfand_minor, gross_total_minor, commission_minor, commission_vat_minor,
              reverse_charge_13b, net_payout_minor, payment_status, prep_mins, promised_at,
              raw_payload_json, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,'incoming',?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?29)",
            params![
                to_i64(ch.row.company_id)?,
                to_i64(ch.row.id)?,
                platform.as_str(),
                ch.row.venue_name,
                norm.external_order_id,
                norm.display_code,
                norm.fulfillment.as_str(),
                norm.customer_name,
                norm.customer_phone,
                norm.delivery_address,
                norm.courier_pin,
                i64::from(norm.cutlery_requested),
                norm.allergy_note,
                serde_json::to_string(&norm.items)?,
                to_i64(norm.food_7pct_minor)?,
                to_i64(norm.drinks_19pct_minor)?,
                to_i64(norm.delivery_fee_minor)?,
                to_i64(norm.tip_minor)?,
                to_i64(norm.deposit_pfand_minor)?,
                to_i64(settle.booked_gross_revenue)?,
                to_i64(settle.commission_minor)?,
                to_i64(settle.commission_vat_minor)?,
                i64::from(settle.reverse_charge_13b),
                to_i64(settle.net_payout_minor)?,
                norm.payment_status,
                to_i64(ch.row.default_prep_mins)?,
                norm.promised_at,
                String::from_utf8_lossy(raw_body).into_owned(),
                now
            ],
        )?;
        let order_id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.conn_ref().execute(
            "UPDATE delivery_channels SET last_webhook_at = ?1 WHERE id = ?2",
            params![now, to_i64(ch.row.id)?],
        )?;
        let ev_payload = serde_json::json!({
            "order_id": order_id,
            "platform": platform.as_str(),
            "display_code": norm.display_code,
            "customer_name": norm.customer_name,
            "gross_total_minor": settle.booked_gross_revenue,
            "venue_name": ch.row.venue_name,
        });
        if let Err(e) = self.fire_omarchy_workflows_for_event(
            ch.row.company_id,
            "delivery.order.received",
            &ev_payload,
        ) {
            eprintln!("[statera][workflow] delivery.order.received dispatch failed (company={}): {e}", ch.row.company_id);
        }

        if can_auto_accept_delivery(ch.row.enabled, ch.row.auto_accept, now_unix_u64(), ch.row.paused_until_unix)
            && fiscal_mode == FiscalMode::DevSandbox
            && !self.is_latched_de_prod()?
        {
            let accepted = self.accept_delivery_order(
                ch.row.company_id,
                order_id,
                ch.row.default_prep_mins,
                fiscal_mode,
                None,
            )?;
            return Ok((accepted, false));
        }
        Ok((self.get_delivery_order(ch.row.company_id, order_id)?, false))
    }

    /// Place a **€0-Commission Direct Takeaway / Delivery** order from `/order` (respects Auto-86!).
    pub fn place_direct_delivery_order(
        &mut self,
        company_id: CompanyId,
        req: &DirectOrderReq,
        fiscal_mode: FiscalMode,
    ) -> Result<DeliveryOrderRow, StoreError> {
        if req.customer_name.trim().is_empty() || req.items.is_empty() {
            return Err(StoreError::Integrity("Customer name and at least 1 dish required".to_owned()));
        }
        if req.items.len() > 200 {
            return Err(StoreError::Integrity("Direct order exceeds maximum 200 line items".to_owned()));
        }
        if req.tip_minor > 100_000 {
            return Err(StoreError::Integrity("tip_minor exceeds maximum allowed €1,000.00".to_owned()));
        }
        let req_venue = req.venue_name.trim();
        let all_direct: Vec<_> = self
            .list_delivery_channels(company_id)?
            .into_iter()
            .filter(|c| c.platform == "direct")
            .collect();
        let ch = if req_venue.is_empty() { all_direct.into_iter().next() } else { all_direct.into_iter().find(|c| c.venue_name.eq_ignore_ascii_case(req_venue)) }
            .ok_or_else(|| StoreError::NotFound("Direct webshop channel".to_owned()))?;
        if !ch.enabled || now_unix_u64() < ch.paused_until_unix {
            return Err(StoreError::Conflict("Online ordering is temporarily paused while the kitchen catches up".to_owned()));
        }
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let menu = self.list_menu_items(company_id)?;
        let mut norm_items = Vec::new();
        let (mut food_7, mut drinks_19, mut exempt_0, mut item_pfand, mut food_qty) = (0_u64, 0_u64, 0_u64, 0_u64, 0_u64);
        for line in &req.items {
            if line.qty == 0 { continue; }
            if line.qty > 1_000 { return Err(StoreError::Integrity("Order line quantity exceeds maximum 1,000".to_owned())); }
            let m = menu.iter().find(|x| x.id == line.menu_item_id).ok_or_else(|| StoreError::NotFound(format!("menu item {}", line.menu_item_id)))?;
            if !m.venue_name.trim().is_empty() && !m.venue_name.trim().eq_ignore_ascii_case(ch.venue_name.trim()) {
                return Err(StoreError::NotFound(format!("menu item {} not available for venue '{}'", line.menu_item_id, ch.venue_name)));
            }
            if m.sold_out { return Err(StoreError::Conflict(format!("'{}' is currently 86'd (sold out)", m.name))); }
            let sub = m.price_minor.saturating_mul(line.qty);
            let is_pfand_item = statera_core::hospitality::is_pfand_deposit_text(&m.name)
                || statera_core::hospitality::is_pfand_deposit_text(&m.category);
            if is_pfand_item {
                item_pfand = item_pfand.saturating_add(sub);
                norm_items.push(NormalizedDeliveryItem { external_sku: format!("MENU-{}", m.id), name: m.name.clone(), qty: line.qty, unit_minor: m.price_minor, vat_bps: 0, is_deposit: true, modifiers: Vec::new(), kitchen_note: line.kitchen_note.trim().to_owned() });
                continue;
            }
            let tax_kind = statera_core::hospitality::MenuItemTaxKind::parse_from_category(&format!("{} {}", m.category, m.name));
            let is_exempt = matches!(tax_kind, statera_core::hospitality::MenuItemTaxKind::TaxExempt) || m.vat_bps == 0;
            let eff_kind = if is_exempt { statera_core::hospitality::MenuItemTaxKind::TaxExempt } else { tax_kind };
            let vat_bps = statera_core::hospitality::hospitality_vat_bps_with_rulepack(&rp, &today, eff_kind, statera_core::hospitality::DiningMode::Takeaway);
            if matches!(eff_kind, statera_core::hospitality::MenuItemTaxKind::Food | statera_core::hospitality::MenuItemTaxKind::ComboBuffet) {
                food_qty = food_qty.saturating_add(line.qty);
            }
            match vat_bps { 0 => exempt_0 = exempt_0.saturating_add(sub), 700 => food_7 = food_7.saturating_add(sub), _ => drinks_19 = drinks_19.saturating_add(sub) }
            norm_items.push(NormalizedDeliveryItem { external_sku: format!("MENU-{}", m.id), name: m.name.clone(), qty: line.qty, unit_minor: m.price_minor, vat_bps, is_deposit: false, modifiers: Vec::new(), kitchen_note: line.kitchen_note.trim().to_owned() });
        }
        if norm_items.is_empty() { return Err(StoreError::Integrity("No valid order lines".to_owned())); }
        let fulfillment = DeliveryFulfillment::parse_str(&req.fulfillment);
        let delivery_fee = if fulfillment == DeliveryFulfillment::OwnDriver { 250 } else { 0 };
        let packaging_mode = match req.packaging_mode.trim() {
            "reusable_pfand" => "reusable_pfand",
            "own_container" => "own_container",
            _ => "disposable",
        };
        let pfand_minor = item_pfand.saturating_add(if packaging_mode == "reusable_pfand" { food_qty.saturating_mul(100) } else { 0 });
        let gross = food_7.saturating_add(drinks_19).saturating_add(exempt_0).saturating_add(delivery_fee).saturating_add(req.tip_minor).saturating_add(pfand_minor);
        if gross > 50_000_000 {
            return Err(StoreError::Integrity("direct order gross total exceeds €500,000 limit".to_owned()));
        }
        let settle = compute_delivery_settlement(gross, 0, 0, CommissionTaxRegime::DirectZero);
        let code = format!("DIR-{}", statera_pqc::random_token_hex(3)?.to_ascii_uppercase());
        let checkout_tok = format!("dir-tok-{}", statera_pqc::random_token_hex(16)?);
        let now = Utc::now().to_rfc3339();
        let venue = if req.venue_name.trim().is_empty() { ch.venue_name.clone() } else { req.venue_name.trim().to_owned() };
        self.conn_ref().execute(
            "INSERT INTO delivery_orders
             (company_id, channel_id, platform, venue_name, external_order_id, display_code,
              fulfillment_type, status, customer_name, customer_phone, delivery_address,
              courier_pin, cutlery_requested, allergy_note, items_json,
              food_7pct_minor, drinks_19pct_minor, delivery_fee_minor, tip_minor,
              deposit_pfand_minor, gross_total_minor, commission_minor, commission_vat_minor,
              reverse_charge_13b, net_payout_minor, payment_status, prep_mins, promised_at,
              packaging_mode, raw_payload_json, created_at, updated_at)
             VALUES (?1,?2,'direct',?3,?4,?5,?6,'incoming',?7,?8,?9,?5,?10,?11,?12,?13,?14,?15,?16,?17,?18,0,0,0,?18,'direct_online',?19,'',?20,'{}',?21,?21)",
            params![
                to_i64(company_id)?, to_i64(ch.id)?, venue, checkout_tok, code, fulfillment.as_str(),
                req.customer_name.trim(), req.customer_phone.trim(), req.delivery_address.trim(),
                i64::from(req.cutlery_requested), req.allergy_note.trim(), serde_json::to_string(&norm_items)?,
                to_i64(food_7)?, to_i64(drinks_19)?, to_i64(delivery_fee)?, to_i64(req.tip_minor)?,
                to_i64(pfand_minor)?, to_i64(settle.booked_gross_revenue)?, to_i64(ch.default_prep_mins)?,
                packaging_mode, now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        if ch.auto_accept && fiscal_mode == FiscalMode::DevSandbox && !self.is_latched_de_prod()? {
            return self.accept_delivery_order(company_id, id, ch.default_prep_mins, fiscal_mode, None);
        }
        self.get_delivery_order(company_id, id)
    }

    pub fn get_delivery_order_venue(&self, company_id: CompanyId, order_id: u64) -> Result<String, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT venue_name FROM delivery_orders WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(order_id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("delivery order #{order_id}")))
    }

    pub fn get_delivery_channel_venue(&self, company_id: CompanyId, channel_id: u64) -> Result<String, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT venue_name FROM delivery_channels WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(channel_id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("delivery channel #{channel_id}")))
    }
}

//! Delivery Outbox, Master Menu Push, Auto-86 Multi-Channel Fan-Out, Store Pause & Demo Seed.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::delivery::{
    DeliveryPlatform, MenuSyncItemInput, build_native_availability_payload,
    build_native_menu_push_payload, build_native_pause_payload, sample_native_webhook_payload,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::FiscalMode;

use super::{
    DeliveryChannelRow, DeliverySyncOutboxRow, DeliveryUpsertChannelReq, now_unix_u64,
};

impl StateraDb {
    pub(crate) fn enqueue_delivery_outbox(
        &self,
        company_id: CompanyId,
        channel: &DeliveryChannelRow,
        action: &str,
        rel_path: &str,
        payload: &serde_json::Value,
    ) -> Result<u64, StoreError> {
        let target = if channel.api_base_url.is_empty() {
            rel_path.to_owned()
        } else {
            format!("{}{rel_path}", channel.api_base_url.trim_end_matches('/'))
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO delivery_sync_outbox
             (company_id, channel_id, platform, action, target_url, payload_json, status, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'queued',?7)",
            params![
                to_i64(company_id)?,
                to_i64(channel.id)?,
                channel.platform,
                action,
                target,
                serde_json::to_string(payload)?,
                now
            ],
        )?;
        to_u64(self.conn_ref().last_insert_rowid())
    }

    /// Pause (Snooze) or Resume 1 channel (or ALL enabled channels when `channel_id` is `None`).
    pub fn pause_delivery_channels(
        &mut self,
        company_id: CompanyId,
        channel_id: Option<u64>,
        pause_mins: u64,
        reason: &str,
    ) -> Result<Vec<DeliveryChannelRow>, StoreError> {
        let now_u = now_unix_u64();
        let until_u = if pause_mins == 0 {
            0
        } else {
            now_u.saturating_add(pause_mins.saturating_mul(60))
        };
        let paused = pause_mins > 0;
        let now_iso = Utc::now().to_rfc3339();
        let channels: Vec<DeliveryChannelRow> = self
            .list_delivery_channels(company_id)?
            .into_iter()
            .filter(|c| c.enabled && channel_id.is_none_or(|id| c.id == id))
            .collect();
        for ch in &channels {
            self.conn_ref().execute(
                "UPDATE delivery_channels SET paused_until_unix = ?1, pause_reason = ?2, updated_at = ?3
                 WHERE company_id = ?4 AND id = ?5",
                params![to_i64(until_u)?, reason.trim(), now_iso, to_i64(company_id)?, to_i64(ch.id)?],
            )?;
            if let Some(plat) = DeliveryPlatform::parse_slug(&ch.platform)
                && plat != DeliveryPlatform::DirectWebshop
            {
                let (path, payload) =
                    build_native_pause_payload(plat, &ch.external_store_id, paused, until_u, reason);
                let act = if paused { "pause_store" } else { "resume_store" };
                let _ = self.enqueue_delivery_outbox(company_id, ch, act, &path, &payload)?;
            }
        }
        self.list_delivery_channels(company_id)
    }

    /// 1-click Master Menu Push: transforms Statera's menu with per-channel markup & 86 states
    /// into native Lieferando (JET) / Wolt / Uber Eats JSON and queues durable outbox sync.
    pub fn sync_master_menu_to_channel(
        &mut self,
        company_id: CompanyId,
        channel_id: u64,
    ) -> Result<(u64, usize), StoreError> {
        let ch = self.get_channel_secret_by_id(company_id, channel_id)?.row;
        let plat = DeliveryPlatform::parse_slug(&ch.platform)
            .ok_or_else(|| StoreError::Integrity("invalid platform".to_owned()))?;
        let menu = self.list_menu_items(company_id)?;
        let items: Vec<MenuSyncItemInput> = menu
            .into_iter()
            .filter(|m| m.venue_name.is_empty() || m.venue_name.eq_ignore_ascii_case("ALL") || m.venue_name.eq_ignore_ascii_case(&ch.venue_name))
            .map(|m| MenuSyncItemInput {
                id: m.id,
                sku: format!("MENU-{}", m.id),
                category: m.category,
                name: m.name,
                base_price_minor: m.price_minor,
                vat_bps: m.vat_bps,
                sold_out: m.sold_out,
                portions_left: m.portions_left,
                allergens: m.allergens,
            })
            .collect();
        let count = items.len();
        let (path, payload) = build_native_menu_push_payload(
            plat,
            &ch.external_store_id,
            &ch.venue_name,
            ch.menu_markup_bps,
            &items,
        );
        let outbox_id =
            self.enqueue_delivery_outbox(company_id, &ch, "push_full_menu", &path, &payload)?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE delivery_channels SET last_menu_sync_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, to_i64(channel_id)?],
        )?;
        Ok((outbox_id, count))
    }

    /// Automatically called by `set_menu_item_86`: fans out 1-click Auto-86 to ALL enabled
    /// third-party delivery channels (`Lieferando`, `Wolt`, `Uber Eats`, `Glovo`, etc.)!
    pub fn fanout_menu_item_86_to_delivery(
        &self,
        company_id: CompanyId,
        item_id: u64,
        sold_out: bool,
    ) -> Result<usize, StoreError> {
        let Some((venue_name, item_name)) = self
            .conn_ref()
            .query_row(
                "SELECT venue_name, name FROM hospitality_menu_items WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(item_id)?],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
        else {
            return Ok(0);
        };
        let resume_unix = now_unix_u64().saturating_add(43_200);
        let sku = format!("MENU-{item_id}");
        let mut pushed = 0_usize;
        for ch in self.list_delivery_channels(company_id)? {
            if !ch.enabled {
                continue;
            }
            if !venue_name.is_empty() && !venue_name.eq_ignore_ascii_case("ALL") && !ch.venue_name.eq_ignore_ascii_case(&venue_name) {
                continue;
            }
            let Some(plat) = DeliveryPlatform::parse_slug(&ch.platform) else {
                continue;
            };
            if plat == DeliveryPlatform::DirectWebshop {
                continue;
            }
            let (path, payload) = build_native_availability_payload(
                plat,
                &ch.external_store_id,
                &sku,
                &item_name,
                sold_out,
                resume_unix,
            );
            let _ = self.enqueue_delivery_outbox(company_id, &ch, "sync_item_86", &path, &payload)?;
            pushed += 1;
        }
        Ok(pushed)
    }

    pub fn list_delivery_outbox(
        &self,
        company_id: CompanyId,
        limit: usize,
    ) -> Result<Vec<DeliverySyncOutboxRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, channel_id, platform, action, target_url, payload_json,
                    status, attempts, last_error, created_at
             FROM delivery_sync_outbox WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let lim = u64::try_from(limit).unwrap_or(50);
        let rows = stmt
            .query_map(params![to_i64(company_id)?, to_i64(lim)?], |r| {
                Ok(DeliverySyncOutboxRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                    channel_id: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
                    platform: r.get(3)?,
                    action: r.get(4)?,
                    target_url: r.get(5)?,
                    payload_json: r.get(6)?,
                    status: r.get(7)?,
                    attempts: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(0),
                    last_error: r.get(9)?,
                    created_at: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Seed realistic Lieferando, Wolt, Uber Eats & Direct €0 channels + live sample orders.
    pub fn seed_delivery_aggregators_demo(&mut self, company_id: CompanyId) -> Result<(), StoreError> {
        if !self.list_delivery_channels(company_id)?.is_empty() {
            return Ok(());
        }
        let defaults = [
            ("lieferando", "Lieferando · Seeblick", "seeblick-jet-101", "whsec_demo_lieferando_2026", 1400, "de_vat_19", 1000, false),
            ("wolt", "Wolt · Seeblick", "seeblick-wolt-202", "whsec_demo_wolt_2026", 2800, "eu_reverse_charge_13b", 1500, false),
            ("ubereats", "Uber Eats · Seeblick", "seeblick-uber-303", "whsec_demo_ubereats_2026", 3000, "eu_reverse_charge_13b", 1500, false),
            ("direct", "Statera Direct €0 · Seeblick", "seeblick-direct", "whsec_direct_native", 0, "direct_zero", 0, true),
        ];
        for (plat, name, store_id, sec, comm, reg, markup, auto_acc) in defaults {
            let _ = self.upsert_delivery_channel(
                company_id,
                &DeliveryUpsertChannelReq {
                    platform: plat.to_owned(),
                    display_name: name.to_owned(),
                    venue_name: "Seeblick Pavillon".to_owned(),
                    external_store_id: store_id.to_owned(),
                    webhook_secret: sec.to_owned(),
                    api_base_url: String::new(),
                    enabled: true,
                    auto_accept: auto_acc,
                    default_prep_mins: 25,
                    commission_bps: Some(comm),
                    commission_tax_regime: Some(reg.to_owned()),
                    menu_markup_bps: Some(markup),
                },
            )?;
        }
        let lf_raw = serde_json::to_vec(&sample_native_webhook_payload(DeliveryPlatform::Lieferando, "JET-2026-8841"))?;
        let lf_sig = statera_pqc::compute_hmac_sha256_hex(b"whsec_demo_lieferando_2026", &lf_raw);
        let _ = self.ingest_delivery_webhook(
            DeliveryPlatform::Lieferando,
            "seeblick-jet-101",
            &lf_raw,
            Some(&lf_sig),
            None,
            FiscalMode::DevSandbox,
        )?;

        let wlt_raw = serde_json::to_vec(&sample_native_webhook_payload(DeliveryPlatform::Wolt, "WLT-2026-4412"))?;
        let wlt_sig = statera_pqc::compute_hmac_sha256_hex(b"whsec_demo_wolt_2026", &wlt_raw);
        let (wlt_ord, _) = self.ingest_delivery_webhook(
            DeliveryPlatform::Wolt,
            "seeblick-wolt-202",
            &wlt_raw,
            Some(&wlt_sig),
            None,
            FiscalMode::DevSandbox,
        )?;
        let _ = self.accept_delivery_order(company_id, wlt_ord.id, 20, FiscalMode::DevSandbox, None)?;

        let ue_raw = serde_json::to_vec(&sample_native_webhook_payload(DeliveryPlatform::UberEats, "UE-2026-7719"))?;
        let ue_sig = statera_pqc::compute_hmac_sha256_hex(b"whsec_demo_ubereats_2026", &ue_raw);
        let (ue_ord, _) = self.ingest_delivery_webhook(
            DeliveryPlatform::UberEats,
            "seeblick-uber-303",
            &ue_raw,
            Some(&ue_sig),
            None,
            FiscalMode::DevSandbox,
        )?;
        let _ = self.accept_delivery_order(company_id, ue_ord.id, 25, FiscalMode::DevSandbox, None)?;
        let _ = self.advance_delivery_order_status(company_id, ue_ord.id, "ready_for_pickup", "")?;
        let _ = self.advance_delivery_order_status(company_id, ue_ord.id, "delivered", "")?;
        Ok(())
    }
}

//! Persistent SQLite store for Native Delivery Aggregators (`Lieferando`, `Wolt`, `Uber Eats`,
//! `Glovo`, `Bolt Food`, `Deliveroo`, `DoorDash`, and `Direct €0 Webshop`).

mod orders;
mod settlement;
mod sync;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::delivery::{
    BUILTIN_DELIVERY_DRIVERS, CommissionTaxRegime, DeliveryPlatform, NormalizedDeliveryItem,
    validate_custom_delivery_endpoint,
};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64};

pub use orders::{DirectOrderItemReq, DirectOrderReq};
pub use settlement::DeliveryReconcileReq;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryChannelRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub platform: String,
    pub display_name: String,
    pub venue_name: String,
    pub external_store_id: String,
    pub webhook_secret_masked: String,
    pub api_base_url: String,
    pub enabled: bool,
    pub auto_accept: bool,
    pub default_prep_mins: u64,
    pub commission_bps: u64,
    pub commission_tax_regime: String,
    pub menu_markup_bps: u64,
    pub clearing_account_code: String,
    pub paused_until_unix: u64,
    pub pause_reason: String,
    pub last_menu_sync_at: String,
    pub last_webhook_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub(crate) struct DeliveryChannelSecret {
    pub row: DeliveryChannelRow,
    pub webhook_secret: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryOrderRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub channel_id: u64,
    pub platform: String,
    pub venue_name: String,
    pub external_order_id: String,
    pub display_code: String,
    pub fulfillment_type: String,
    pub status: String,
    pub customer_name: String,
    pub customer_phone: String,
    pub delivery_address: String,
    pub courier_pin: String,
    pub cutlery_requested: bool,
    pub packaging_mode: String,
    pub allergy_note: String,
    pub items: Vec<NormalizedDeliveryItem>,
    pub food_7pct_minor: MinorUnits,
    pub drinks_19pct_minor: MinorUnits,
    pub delivery_fee_minor: MinorUnits,
    pub tip_minor: MinorUnits,
    pub deposit_pfand_minor: MinorUnits,
    pub gross_total_minor: MinorUnits,
    pub commission_minor: MinorUnits,
    pub commission_vat_minor: MinorUnits,
    pub reverse_charge_13b: bool,
    pub net_payout_minor: MinorUnits,
    pub payment_status: String,
    pub prep_mins: u64,
    pub promised_at: String,
    pub kds_ticket_id: Option<u64>,
    pub tse_receipt_id: Option<u64>,
    pub settlement_batch_id: Option<u64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliverySyncOutboxRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub channel_id: u64,
    pub platform: String,
    pub action: String,
    pub target_url: String,
    pub payload_json: String,
    pub status: String,
    pub attempts: u64,
    pub last_error: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliverySettlementRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub platform: String,
    pub clearing_account_code: String,
    pub period_from: String,
    pub period_to: String,
    pub order_count: u64,
    pub gross_total_minor: MinorUnits,
    pub commission_total_minor: MinorUnits,
    pub commission_vat_minor: MinorUnits,
    pub adjustments_minor: MinorUnits,
    pub expected_net_minor: MinorUnits,
    pub bank_payout_minor: MinorUnits,
    pub reconciled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeliveryUpsertChannelReq {
    pub platform: String,
    #[serde(default)]
    pub display_name: String,
    pub venue_name: String,
    pub external_store_id: String,
    #[serde(default)]
    pub webhook_secret: String,
    #[serde(default)]
    pub api_base_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub auto_accept: bool,
    #[serde(default = "default_prep")]
    pub default_prep_mins: u64,
    #[serde(default)]
    pub commission_bps: Option<u64>,
    #[serde(default)]
    pub commission_tax_regime: Option<String>,
    #[serde(default)]
    pub menu_markup_bps: Option<u64>,
}

const fn default_true() -> bool {
    true
}
const fn default_prep() -> u64 {
    25
}

pub(crate) fn mask_secret(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 6 {
        "••••••".to_owned()
    } else {
        let head: String = chars[..3].iter().collect();
        let tail: String = chars[chars.len() - 3..].iter().collect();
        format!("{head}••••{tail}")
    }
}

pub(crate) fn now_unix_u64() -> u64 {
    u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0)
}

pub(crate) fn channel_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DeliveryChannelSecret> {
    let secret: String = r.get(6)?;
    let row = DeliveryChannelRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        platform: r.get(2)?,
        display_name: r.get(3)?,
        venue_name: r.get(4)?,
        external_store_id: r.get(5)?,
        webhook_secret_masked: mask_secret(&secret),
        api_base_url: r.get(7)?,
        enabled: r.get::<_, i64>(8)? != 0,
        auto_accept: r.get::<_, i64>(9)? != 0,
        default_prep_mins: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(25),
        commission_bps: u64::try_from(r.get::<_, i64>(11)?).unwrap_or(0),
        commission_tax_regime: r.get(12)?,
        menu_markup_bps: u64::try_from(r.get::<_, i64>(13)?).unwrap_or(0),
        clearing_account_code: r.get(14)?,
        paused_until_unix: u64::try_from(r.get::<_, i64>(15)?).unwrap_or(0),
        pause_reason: r.get(16)?,
        last_menu_sync_at: r.get(17)?,
        last_webhook_at: r.get(18)?,
        updated_at: r.get(19)?,
    };
    Ok(DeliveryChannelSecret { row, webhook_secret: secret })
}

impl StateraDb {
    pub fn upsert_delivery_channel(
        &mut self,
        company_id: CompanyId,
        req: &DeliveryUpsertChannelReq,
    ) -> Result<DeliveryChannelRow, StoreError> {
        let plat = DeliveryPlatform::parse_slug(&req.platform).ok_or_else(|| {
            StoreError::Integrity(format!("Unsupported delivery platform '{}'", req.platform))
        })?;
        let driver = BUILTIN_DELIVERY_DRIVERS
            .iter()
            .find(|d| d.slug == plat.as_str());
        let api_base = if req.api_base_url.trim().is_empty() {
            driver.map_or("", |d| d.default_api_base).to_owned()
        } else {
            validate_custom_delivery_endpoint(&req.api_base_url).map_err(StoreError::Integrity)?;
            req.api_base_url.trim().to_owned()
        };
        let comm_bps = if plat == DeliveryPlatform::DirectWebshop {
            0
        } else {
            req.commission_bps
                .unwrap_or_else(|| driver.map_or(2500, |d| d.default_commission_bps))
                .min(5000)
        };
        let regime = if plat == DeliveryPlatform::DirectWebshop {
            CommissionTaxRegime::DirectZero
        } else if let Some(raw_r) = req.commission_tax_regime.as_deref().filter(|s| !s.trim().is_empty()) {
            CommissionTaxRegime::parse_str_strict(raw_r).ok_or_else(|| {
                StoreError::Integrity(format!("Unknown commission_tax_regime '{raw_r}'"))
            })?
        } else {
            driver.map_or(CommissionTaxRegime::EuReverseCharge13b, |d| d.tax_regime)
        };
        let markup_bps = req
            .menu_markup_bps
            .unwrap_or_else(|| driver.map_or(0, |d| d.default_markup_bps))
            .min(5000);
        let disp = if req.display_name.trim().is_empty() {
            plat.display_name().to_owned()
        } else {
            req.display_name.trim().to_owned()
        };
        let venue = if req.venue_name.trim().is_empty() {
            "Lindenhof Gartenhaus".to_owned()
        } else {
            req.venue_name.trim().to_owned()
        };
        let venue_slug: String = venue
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .chars()
            .take(24)
            .collect();
        let store_id = if req.external_store_id.trim().is_empty() {
            format!("statera-{}-c{company_id}-{}", plat.as_str(), if venue_slug.is_empty() { "main" } else { &venue_slug })
        } else {
            req.external_store_id.trim().to_owned()
        };
        let conflict_owner: Option<(i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, venue_name FROM delivery_channels
                 WHERE platform = ?1 AND external_store_id = ?2 AND (company_id != ?3 OR venue_name != ?4) LIMIT 1",
                params![plat.as_str(), store_id, to_i64(company_id)?, venue],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((owner_cid, owner_venue)) = conflict_owner {
            if owner_cid != to_i64(company_id)? {
                return Err(StoreError::Conflict(format!(
                    "external_store_id '{store_id}' on '{}' is already registered to another tenant",
                    plat.as_str()
                )));
            }
            return Err(StoreError::Conflict(format!(
                "external_store_id '{store_id}' on '{}' is already registered to venue '{owner_venue}'",
                plat.as_str()
            )));
        }
        let existing_row: Option<(i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT id, webhook_secret FROM delivery_channels
                 WHERE company_id = ?1 AND platform = ?2 AND venue_name = ?3",
                params![to_i64(company_id)?, plat.as_str(), venue],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let existing_secret = match existing_row {
            Some((ex_id, ex_stored)) => {
                let resolved = self.resolve_delivery_channel_secret(company_id, u64::try_from(ex_id.max(0)).unwrap_or(0), &ex_stored)?;
                (!resolved.trim().is_empty()).then_some(resolved)
            }
            None => None,
        };
        let secret = if !req.webhook_secret.trim().is_empty() {
            req.webhook_secret.trim().to_owned()
        } else if let Some(ex) = existing_secret {
            ex
        } else {
            format!("whsec_{}", random_token_hex(16)?)
        };
        let vault_dir = self.default_vault_dir();
        let stored_secret = if vault_dir.is_some() { "[VAULT]" } else { secret.as_str() };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute_batch("SAVEPOINT upsert_delivery_channel")?;
        let write_res: Result<(), StoreError> = (|| {
            self.conn_ref().execute(
                "INSERT INTO delivery_channels
                 (company_id, platform, display_name, venue_name, external_store_id, webhook_secret,
                  api_base_url, enabled, auto_accept, default_prep_mins, commission_bps,
                  commission_tax_regime, menu_markup_bps, clearing_account_code, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
                 ON CONFLICT(company_id, platform, venue_name) DO UPDATE SET
                  display_name = excluded.display_name,
                  external_store_id = excluded.external_store_id,
                  webhook_secret = excluded.webhook_secret,
                  api_base_url = excluded.api_base_url,
                  enabled = excluded.enabled,
                  auto_accept = excluded.auto_accept,
                  default_prep_mins = excluded.default_prep_mins,
                  commission_bps = excluded.commission_bps,
                  commission_tax_regime = excluded.commission_tax_regime,
                  menu_markup_bps = excluded.menu_markup_bps,
                  updated_at = excluded.updated_at",
                params![
                    to_i64(company_id)?,
                    plat.as_str(),
                    disp,
                    venue,
                    store_id,
                    stored_secret,
                    api_base,
                    i64::from(req.enabled),
                    i64::from(req.auto_accept),
                    to_i64(req.default_prep_mins.clamp(5, 180))?,
                    to_i64(comm_bps)?,
                    regime.as_str(),
                    to_i64(markup_bps)?,
                    plat.default_clearing_account(),
                    now
                ],
            )?;
            if let Some(ref vdir) = vault_dir {
                let row_id: i64 = self.conn_ref().query_row(
                    "SELECT id FROM delivery_channels WHERE company_id = ?1 AND platform = ?2 AND venue_name = ?3",
                    params![to_i64(company_id)?, plat.as_str(), venue],
                    |r| r.get(0),
                )?;
                let ch_id = u64::try_from(row_id.max(0)).unwrap_or(0);
                crate::vault_pq::save_connector_secret_pq(vdir, company_id, &format!("delivery_channel:{ch_id}"), &secret)?;
            }
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = self.conn_ref().execute_batch("ROLLBACK TO SAVEPOINT upsert_delivery_channel; RELEASE SAVEPOINT upsert_delivery_channel");
            return Err(e);
        }
        self.conn_ref().execute_batch("RELEASE SAVEPOINT upsert_delivery_channel")?;
        self.list_delivery_channels(company_id)?
            .into_iter()
            .find(|c| c.platform == plat.as_str() && c.venue_name == venue)
            .ok_or_else(|| StoreError::NotFound("delivery channel".to_owned()))
    }

    pub(crate) fn resolve_delivery_channel_secret(
        &self,
        company_id: CompanyId,
        channel_id: u64,
        stored: &str,
    ) -> Result<String, StoreError> {
        if stored.trim() == "[VAULT]" {
            if let Some(vdir) = self.default_vault_dir() {
                return Ok(crate::vault_pq::try_read_connector_secret_pq(
                    &vdir,
                    company_id,
                    &format!("delivery_channel:{channel_id}"),
                )?
                .unwrap_or_default());
            }
            return Ok(String::new());
        }
        Ok(stored.to_owned())
    }

    pub fn list_delivery_channels(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<DeliveryChannelRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, platform, display_name, venue_name, external_store_id,
                    webhook_secret, api_base_url, enabled, auto_accept, default_prep_mins,
                    commission_bps, commission_tax_regime, menu_markup_bps, clearing_account_code,
                    paused_until_unix, pause_reason, last_menu_sync_at, last_webhook_at, updated_at
             FROM delivery_channels WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], channel_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows.into_iter().map(|c| c.row).collect())
    }

    pub(crate) fn get_channel_secret_by_id(
        &self,
        company_id: CompanyId,
        channel_id: u64,
    ) -> Result<DeliveryChannelSecret, StoreError> {
        let mut ch = self
            .conn_ref()
            .query_row(
                "SELECT id, company_id, platform, display_name, venue_name, external_store_id,
                        webhook_secret, api_base_url, enabled, auto_accept, default_prep_mins,
                        commission_bps, commission_tax_regime, menu_markup_bps, clearing_account_code,
                        paused_until_unix, pause_reason, last_menu_sync_at, last_webhook_at, updated_at
                 FROM delivery_channels WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(channel_id)?],
                channel_from_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("delivery channel {channel_id}")))?;
        ch.webhook_secret = self.resolve_delivery_channel_secret(ch.row.company_id, ch.row.id, &ch.webhook_secret)?;
        ch.row.webhook_secret_masked = mask_secret(&ch.webhook_secret);
        Ok(ch)
    }

    pub(crate) fn get_channel_secret_by_store(
        &self,
        platform: DeliveryPlatform,
        external_store_id: &str,
    ) -> Result<DeliveryChannelSecret, StoreError> {
        let mut ch = self
            .conn_ref()
            .query_row(
                "SELECT id, company_id, platform, display_name, venue_name, external_store_id,
                        webhook_secret, api_base_url, enabled, auto_accept, default_prep_mins,
                        commission_bps, commission_tax_regime, menu_markup_bps, clearing_account_code,
                        paused_until_unix, pause_reason, last_menu_sync_at, last_webhook_at, updated_at
                 FROM delivery_channels WHERE platform = ?1 AND external_store_id = ?2 LIMIT 1",
                params![platform.as_str(), external_store_id.trim()],
                channel_from_row,
            )
            .optional()?
            .ok_or_else(|| {
                StoreError::NotFound(format!("delivery channel {}/{external_store_id}", platform.as_str()))
            })?;
        ch.webhook_secret = self.resolve_delivery_channel_secret(ch.row.company_id, ch.row.id, &ch.webhook_secret)?;
        ch.row.webhook_secret_masked = mask_secret(&ch.webhook_secret);
        Ok(ch)
    }

    /// Expose raw webhook secret ONLY for sandbox testing helper (`dev_sandbox`).
    pub fn get_channel_raw_secret_for_sandbox(
        &self,
        company_id: CompanyId,
        platform: DeliveryPlatform,
    ) -> Result<(String, String), StoreError> {
        let (id_i, ext_id, stored): (i64, String, String) = self
            .conn_ref()
            .query_row(
                "SELECT id, external_store_id, webhook_secret FROM delivery_channels
                 WHERE company_id = ?1 AND platform = ?2 AND enabled = 1 ORDER BY id ASC LIMIT 1",
                params![to_i64(company_id)?, platform.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("enabled {} channel", platform.as_str())))?;
        let real = self.resolve_delivery_channel_secret(company_id, u64::try_from(id_i.max(0)).unwrap_or(0), &stored)?;
        Ok((ext_id, real))
    }
}

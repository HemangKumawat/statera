//! Multi-channel NGO event promo syndicator, owner pings, community group anti-spam relay, and banner freshness audit.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::ngo::{
    BannerFreshnessOutcome, GroupShareOutcome, SocialDispatchOutcome, eval_banner_freshness,
    eval_group_share_guard, eval_social_channel_dispatch,
};

use super::{col_bool, col_u64, default_de, default_true, list_rows, now_rfc3339, req_non_empty};
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct UpsertSocialChannelInput {
    pub platform: String,
    pub handle: String,
    pub owner_name: String,
    pub owner_contact: String,
    pub api_supported: bool,
    pub auto_approved: bool,
    #[serde(default = "default_true")]
    pub require_bilingual_de_en: bool,
    pub active_banner_label: String,
    pub banner_event_end_day: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoSocialChannelRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub platform: String,
    pub handle: String,
    pub owner_name: String,
    pub owner_contact: String,
    pub api_supported: bool,
    pub auto_approved: bool,
    pub require_bilingual_de_en: bool,
    pub active_banner_label: String,
    pub banner_event_end_day: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CreatePromoDropInput {
    pub event_title: String,
    pub event_date: String,
    pub visual_url: String,
    pub registration_url: String,
    pub copy_de: String,
    pub copy_en: String,
    pub created_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoPromoDropRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub event_title: String,
    pub event_date: String,
    pub visual_url: String,
    pub registration_url: String,
    pub copy_de: String,
    pub copy_en: String,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoSocialDispatchRow {
    pub id: u64,
    pub drop_id: u64,
    pub channel_id: u64,
    pub platform: String,
    pub handle: String,
    pub owner_name: String,
    pub owner_contact: String,
    pub outcome: SocialDispatchOutcome,
    pub action_message: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromoFanoutResult {
    pub drop_id: u64,
    pub dispatches: Vec<NgoSocialDispatchRow>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct UpsertTargetGroupInput {
    pub name: String,
    pub platform: String,
    pub city: String,
    #[serde(default = "default_de")]
    pub language: String,
    pub url: String,
    #[serde(default = "default_cooldown_days")]
    pub min_cooldown_days: u64,
    #[serde(default)]
    pub posting_permitted: bool,
    #[serde(default = "default_true")]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoTargetGroupRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub platform: String,
    pub city: String,
    pub language: String,
    pub url: String,
    pub min_cooldown_days: u64,
    pub posting_permitted: bool,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ShareToGroupInput {
    pub drop_id: u64,
    pub group_id: u64,
    pub days_since_last_share: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoGroupShareRow {
    pub id: u64,
    pub drop_id: u64,
    pub group_id: u64,
    pub group_name: String,
    pub platform: String,
    pub relay_mode: String,
    pub shared_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BannerAuditRow {
    pub channel_id: u64,
    pub platform: String,
    pub handle: String,
    pub owner_name: String,
    pub active_banner_label: String,
    pub banner_event_end_day: u64,
    pub freshness: BannerFreshnessOutcome,
}

const fn default_cooldown_days() -> u64 { 7 }

const fn dispatch_outcome_str(outcome: SocialDispatchOutcome) -> &'static str {
    match outcome {
        SocialDispatchOutcome::AutoPublishApi => "auto_publish_api",
        SocialDispatchOutcome::PingOwnerWithReadyKit => "ping_owner_with_ready_kit",
        SocialDispatchOutcome::PingOwnerForManualPost => "ping_owner_for_manual_post",
        SocialDispatchOutcome::DenyMissingAssetOrLink => "deny_missing_asset_or_link",
        SocialDispatchOutcome::DenyMissingBilingual => "deny_missing_bilingual",
    }
}

fn map_social_channel(r: &Row<'_>) -> rusqlite::Result<NgoSocialChannelRow> {
    Ok(NgoSocialChannelRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, platform: r.get(2)?, handle: r.get(3)?,
        owner_name: r.get(4)?, owner_contact: r.get(5)?, api_supported: col_bool(r, 6)?,
        auto_approved: col_bool(r, 7)?, require_bilingual_de_en: col_bool(r, 8)?,
        active_banner_label: r.get(9)?, banner_event_end_day: col_u64(r, 10)?, created_at: r.get(11)?,
    })
}

fn map_target_group(r: &Row<'_>) -> rusqlite::Result<NgoTargetGroupRow> {
    Ok(NgoTargetGroupRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, name: r.get(2)?, platform: r.get(3)?,
        city: r.get(4)?, language: r.get(5)?, url: r.get(6)?, min_cooldown_days: col_u64(r, 7)?,
        posting_permitted: col_bool(r, 8)?, active: col_bool(r, 9)?, created_at: r.get(10)?,
    })
}

impl StateraDb {
    pub fn ngo_upsert_social_channel(&mut self, cid: CompanyId, input: &UpsertSocialChannelInput) -> Result<NgoSocialChannelRow, StoreError> {
        let platform = req_non_empty(&input.platform, "social channel platform is required")?.to_ascii_lowercase();
        let handle = req_non_empty(&input.handle, "social channel handle is required")?;
        let company_i64 = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT INTO ngo_social_channels (company_id, platform, handle, owner_name, owner_contact, api_supported, auto_approved, require_bilingual_de_en, active_banner_label, banner_event_end_day, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(company_id, platform, handle) DO UPDATE SET
               owner_name = excluded.owner_name, owner_contact = excluded.owner_contact,
               api_supported = excluded.api_supported, auto_approved = excluded.auto_approved,
               require_bilingual_de_en = excluded.require_bilingual_de_en,
               active_banner_label = excluded.active_banner_label,
               banner_event_end_day = excluded.banner_event_end_day",
            params![company_i64, platform, handle, input.owner_name.trim(), input.owner_contact.trim(), i64::from(input.api_supported), i64::from(input.auto_approved), i64::from(input.require_bilingual_de_en), input.active_banner_label.trim(), to_i64(input.banner_event_end_day)?, now_rfc3339()],
        )?;
        self.conn_ref().query_row(
            "SELECT id, company_id, platform, handle, owner_name, owner_contact, api_supported, auto_approved, require_bilingual_de_en, active_banner_label, banner_event_end_day, created_at FROM ngo_social_channels WHERE company_id = ?1 AND platform = ?2 AND handle = ?3",
            params![company_i64, platform, handle], map_social_channel,
        ).map_err(StoreError::from)
    }

    pub fn ngo_list_social_channels(&self, cid: CompanyId) -> Result<Vec<NgoSocialChannelRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, platform, handle, owner_name, owner_contact, api_supported, auto_approved, require_bilingual_de_en, active_banner_label, banner_event_end_day, created_at FROM ngo_social_channels WHERE company_id = ?1 ORDER BY id ASC", cid, map_social_channel)
    }

    pub fn ngo_create_promo_drop(&mut self, cid: CompanyId, input: &CreatePromoDropInput) -> Result<NgoPromoDropRow, StoreError> {
        let title = req_non_empty(&input.event_title, "promo drop event_title must not be empty")?;
        let now = now_rfc3339();
        self.conn_mut().execute(
            "INSERT INTO ngo_promo_drops (company_id, event_title, event_date, visual_url, registration_url, copy_de, copy_en, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![to_i64(cid)?, title, input.event_date.trim(), input.visual_url.trim(), input.registration_url.trim(), input.copy_de.trim(), input.copy_en.trim(), input.created_by.trim(), now],
        )?;
        Ok(NgoPromoDropRow {
            id: to_u64(self.conn_ref().last_insert_rowid())?, company_id: cid, event_title: title.to_owned(),
            event_date: input.event_date.trim().to_owned(), visual_url: input.visual_url.trim().to_owned(),
            registration_url: input.registration_url.trim().to_owned(), copy_de: input.copy_de.trim().to_owned(),
            copy_en: input.copy_en.trim().to_owned(), created_by: input.created_by.trim().to_owned(), created_at: now,
        })
    }

    pub fn ngo_list_promo_drops(&self, cid: CompanyId) -> Result<Vec<NgoPromoDropRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, event_title, event_date, visual_url, registration_url, copy_de, copy_en, created_by, created_at FROM ngo_promo_drops WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoPromoDropRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, event_title: r.get(2)?, event_date: r.get(3)?,
                visual_url: r.get(4)?, registration_url: r.get(5)?, copy_de: r.get(6)?, copy_en: r.get(7)?,
                created_by: r.get(8)?, created_at: r.get(9)?,
            })
        })
    }

    /// Evaluate and persist multi-channel event promo broadcast dispatches and owner pings.
    pub fn ngo_fanout_promo_drop(&mut self, cid: CompanyId, drop_id: u64) -> Result<PromoFanoutResult, StoreError> {
        let (company_i64, drop_i64) = (to_i64(cid)?, to_i64(drop_id)?);
        let drop_meta: Option<(String, String, String, String, String, String)> = self.conn_ref().query_row(
            "SELECT event_title, event_date, visual_url, registration_url, copy_de, copy_en FROM ngo_promo_drops WHERE id = ?1 AND company_id = ?2",
            params![drop_i64, company_i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        ).optional()?;
        let Some((event_title, event_date, visual_url, registration_url, copy_de, copy_en)) = drop_meta else {
            return Err(StoreError::NotFound(format!("NGO promo drop #{drop_id}")));
        };
        let channels = self.ngo_list_social_channels(cid)?;
        let has_asset = !visual_url.trim().is_empty() && !registration_url.trim().is_empty();
        let bilingual = !copy_de.trim().is_empty() && !copy_en.trim().is_empty();
        let now = now_rfc3339();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut dispatches = Vec::with_capacity(channels.len());
        for ch in channels {
            let outcome = eval_social_channel_dispatch(ch.auto_approved, ch.require_bilingual_de_en, bilingual, has_asset, ch.api_supported);
            let action_message = match outcome {
                SocialDispatchOutcome::AutoPublishApi => format!("Prepared local share kit for '{event_title}' on {} ({}) — external bridge/relay required", ch.platform, ch.handle),
                SocialDispatchOutcome::PingOwnerWithReadyKit => format!("Ping {} ({}) with ready-to-post kit for '{event_title}' on {} ({}): {registration_url}", ch.owner_name, ch.owner_contact, ch.platform, ch.handle),
                SocialDispatchOutcome::PingOwnerForManualPost => format!("Ping {} ({}) for manual review and post of '{event_title}' on {} ({})", ch.owner_name, ch.owner_contact, ch.platform, ch.handle),
                SocialDispatchOutcome::DenyMissingAssetOrLink => format!("Blocked dispatch to {} ({}): missing visual_url or registration_url", ch.platform, ch.handle),
                SocialDispatchOutcome::DenyMissingBilingual => format!("Blocked dispatch to {} ({}): bilingual DE/EN copy required", ch.platform, ch.handle),
            };
            tx.execute(
                "INSERT INTO ngo_social_dispatches (company_id, drop_id, channel_id, platform, handle, owner_name, owner_contact, outcome, action_message, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![company_i64, drop_i64, to_i64(ch.id)?, ch.platform, ch.handle, ch.owner_name, ch.owner_contact, dispatch_outcome_str(outcome), action_message, now],
            )?;
            dispatches.push(NgoSocialDispatchRow {
                id: to_u64(tx.last_insert_rowid())?, drop_id, channel_id: ch.id, platform: ch.platform,
                handle: ch.handle, owner_name: ch.owner_name, owner_contact: ch.owner_contact,
                outcome, action_message, created_at: now.clone(),
            });
        }
        tx.commit()?;
        let manual_owner_count = dispatches.iter().filter(|d| matches!(d.outcome, SocialDispatchOutcome::PingOwnerWithReadyKit | SocialDispatchOutcome::PingOwnerForManualPost)).count();
        let today_ymd: u64 = Utc::now().format("%Y%m%d").to_string().parse().unwrap_or(20_261_220);
        let stale_banner_count = self.ngo_audit_social_banners(cid, today_ymd).map_or(0, |b| b.into_iter().filter(|r| r.freshness == BannerFreshnessOutcome::StaleNeedsSwap).count());
        let ev = serde_json::json!({
            "drop_id": drop_id, "event_title": event_title, "event_date": event_date,
            "bilingual_ready": if bilingual { "true" } else { "false" },
            "registration_url": registration_url, "manual_owner_count": manual_owner_count,
            "stale_banner_count": stale_banner_count, "channel_count": dispatches.len(), "dispatches": dispatches.len(),
        });
        let _ = self.fire_omarchy_workflows_for_event(cid, "ngo.social.drop_fanout", &ev);
        let _ = self.fire_omarchy_workflows_for_event(cid, "ngo.promo.created", &ev);
        Ok(PromoFanoutResult { drop_id, dispatches })
    }

    pub fn ngo_upsert_target_group(&mut self, cid: CompanyId, input: &UpsertTargetGroupInput) -> Result<NgoTargetGroupRow, StoreError> {
        let name = req_non_empty(&input.name, "target group name is required")?;
        let platform = req_non_empty(&input.platform, "target group platform is required")?.to_ascii_lowercase();
        let company_i64 = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT INTO ngo_target_groups (company_id, name, platform, city, language, url, min_cooldown_days, posting_permitted, active, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(company_id, platform, name) DO UPDATE SET
               city = excluded.city, language = excluded.language, url = excluded.url,
               min_cooldown_days = excluded.min_cooldown_days,
               posting_permitted = excluded.posting_permitted, active = excluded.active",
            params![company_i64, name, platform, input.city.trim(), input.language.trim(), input.url.trim(), to_i64(input.min_cooldown_days)?, i64::from(input.posting_permitted), i64::from(input.active), now_rfc3339()],
        )?;
        self.conn_ref().query_row(
            "SELECT id, company_id, name, platform, city, language, url, min_cooldown_days, posting_permitted, active, created_at FROM ngo_target_groups WHERE company_id = ?1 AND platform = ?2 AND name = ?3",
            params![company_i64, platform, name], map_target_group,
        ).map_err(StoreError::from)
    }

    pub fn ngo_list_target_groups(&self, cid: CompanyId) -> Result<Vec<NgoTargetGroupRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, name, platform, city, language, url, min_cooldown_days, posting_permitted, active, created_at FROM ngo_target_groups WHERE company_id = ?1 ORDER BY id ASC", cid, map_target_group)
    }

    /// Share an event promo drop to a curated community group enforcing anti-spam and cooldown guards.
    pub fn ngo_share_drop_to_group(&mut self, cid: CompanyId, input: &ShareToGroupInput) -> Result<NgoGroupShareRow, StoreError> {
        let (company_i64, drop_i64, group_i64) = (to_i64(cid)?, to_i64(input.drop_id)?, to_i64(input.group_id)?);
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let drop_exists: Option<i64> = tx.query_row("SELECT id FROM ngo_promo_drops WHERE id = ?1 AND company_id = ?2", params![drop_i64, company_i64], |r| r.get(0)).optional()?;
        if drop_exists.is_none() {
            return Err(StoreError::NotFound(format!("NGO promo drop #{}", input.drop_id)));
        }
        let group_meta: Option<(String, String, u64, bool, bool)> = tx.query_row(
            "SELECT name, platform, min_cooldown_days, posting_permitted, active FROM ngo_target_groups WHERE id = ?1 AND company_id = ?2",
            params![group_i64, company_i64], |r| Ok((r.get(0)?, r.get(1)?, col_u64(r, 2)?, col_bool(r, 3)?, col_bool(r, 4)?)),
        ).optional()?;
        let Some((group_name, platform, min_cooldown_days, permitted, active)) = group_meta else {
            return Err(StoreError::NotFound(format!("NGO target group #{}", input.group_id)));
        };
        let dup_count: i64 = tx.query_row("SELECT COUNT(*) FROM ngo_group_shares WHERE company_id = ?1 AND drop_id = ?2 AND group_id = ?3", params![company_i64, drop_i64, group_i64], |r| r.get(0))?;
        let last_shared_at: Option<String> = tx.query_row(
            "SELECT shared_at FROM ngo_group_shares WHERE company_id = ?1 AND group_id = ?2 ORDER BY id DESC LIMIT 1",
            params![company_i64, group_i64],
            |r| r.get(0),
        ).optional()?;
        let effective_days: u64 = match last_shared_at {
            Some(ts) => DateTime::parse_from_rfc3339(&ts)
                .map_or(0, |dt| u64::try_from((Utc::now() - dt.with_timezone(&Utc)).num_days().max(0)).unwrap_or(0)),
            None => u64::MAX,
        };
        match eval_group_share_guard(active, permitted, dup_count > 0, effective_days, min_cooldown_days) {
            GroupShareOutcome::AllowShare => {}
            GroupShareOutcome::DenyGroupInactive => return Err(StoreError::Integrity(format!("target group '{group_name}' is inactive"))),
            GroupShareOutcome::DenyNotPermitted => return Err(StoreError::Integrity(format!("posting is not permitted in target group '{group_name}'"))),
            GroupShareOutcome::DenyDuplicateEvent => return Err(StoreError::Integrity(format!("anti-spam block: promo drop #{} was already shared to '{group_name}'", input.drop_id))),
            GroupShareOutcome::DenyCooldownActive => return Err(StoreError::Integrity(format!("anti-spam cooldown active for '{group_name}': {effective_days}d < {min_cooldown_days}d minimum"))),
        }
        let relay_mode = "manual_kit_relay";
        let now = now_rfc3339();
        tx.execute("INSERT INTO ngo_group_shares (company_id, drop_id, group_id, group_name, platform, relay_mode, shared_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![company_i64, drop_i64, group_i64, group_name, platform, relay_mode, now])?;
        let id = to_u64(tx.last_insert_rowid())?;
        tx.commit()?;
        Ok(NgoGroupShareRow { id, drop_id: input.drop_id, group_id: input.group_id, group_name, platform, relay_mode: relay_mode.to_owned(), shared_at: now })
    }

    /// Audit social channel cover/title banners against `current_day` (`YYYYMMDD`).
    pub fn ngo_audit_social_banners(&self, cid: CompanyId, current_day: u64) -> Result<Vec<BannerAuditRow>, StoreError> {
        let channels = self.ngo_list_social_channels(cid)?;
        Ok(channels.into_iter().map(|ch| BannerAuditRow {
            channel_id: ch.id, platform: ch.platform, handle: ch.handle, owner_name: ch.owner_name,
            active_banner_label: ch.active_banner_label, banner_event_end_day: ch.banner_event_end_day,
            freshness: eval_banner_freshness(ch.banner_event_end_day, current_day),
        }).collect())
    }
}

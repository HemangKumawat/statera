//! Deep NGO Operating System persistence store (Phase 18, migration 15).
//!
//! Enforces every kernel-checked invariant from `statera_core::ngo` (`proof/NgoOperations.lean`)
//! at the `SQLite` WAL persistence boundary while preserving Ring-0 table isolation.

#![forbid(unsafe_code)]

mod funds_courses;
mod gl_wiring;
mod outreach_studio_watch;
mod social_syndicator;

pub use gl_wiring::NgoZppPacketDetail;

pub use funds_courses::{
    CreateCourseInput, CreateGrantInput, IssueZppPacketInput, NgoCourseRow, NgoDonationRow,
    NgoGrantRow, NgoGrantSpendRow, NgoMemberRow, NgoPartnerCheckinRow, NgoStipendRow,
    NgoZppPacketRow, PartnerCheckinInput, RecordDonationInput, RecordStipendInput,
    SpendGrantInput, UpsertMemberInput,
};
pub use social_syndicator::{
    BannerAuditRow, CreatePromoDropInput, NgoGroupShareRow, NgoPromoDropRow, NgoSocialChannelRow,
    NgoSocialDispatchRow, NgoTargetGroupRow, PromoFanoutResult, ShareToGroupInput,
    UpsertSocialChannelInput, UpsertTargetGroupInput,
};

use chrono::{Datelike, Utc};
use rusqlite::{Connection, Row, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::ngo::{
    AdGrantsPacing, AeoPublishOutcome, BannerFreshnessOutcome, FieldDeviceHealth,
    LineageReportOutcome, QuoteVerifyStatus, WatchAlertKind, WatchAlertOutcome,
    eval_banner_freshness,
};

use crate::db::{StateraDb, StoreError, to_i64};

/// Aggregate NGO Operating System KPI snapshot for a single company.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoOverview {
    pub donations_total_cents: u64,
    pub donations_count: u64,
    pub grants_budget_cents: u64,
    pub grants_spent_cents: u64,
    pub active_members: u64,
    pub courses_count: u64,
    pub zpp_packets_issued: u64,
    pub partner_checkins_count: u64,
    pub chapters_count: u64,
    pub outreach_orgs_count: u64,
    pub social_channels_count: u64,
    pub stale_banners_count: u64,
    pub promo_drops_count: u64,
    pub target_groups_count: u64,
    pub pending_media_approvals: u64,
    pub verified_quotes_count: u64,
    pub aeo_held_count: u64,
    pub watch_items_count: u64,
    pub legal_reviews_open: u64,
    pub field_devices_outage: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct UpsertChapterInput {
    pub name: String,
    pub city: String,
    #[serde(default = "default_chapter_kind")]
    pub chapter_kind: String,
    pub lead_name: String,
    pub lead_email: String,
    pub active_volunteers: u64,
    pub last_touched_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoChapterRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub city: String,
    pub chapter_kind: String,
    pub lead_name: String,
    pub lead_email: String,
    pub active_volunteers: u64,
    pub last_touched_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CreateOutreachOrgInput {
    pub name: String,
    pub category: String,
    pub city: String,
    pub contact_name: String,
    pub contact_email: String,
    pub dsgvo_opt_in: bool,
    #[serde(default = "default_stage")]
    pub stage: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoOutreachOrgRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub category: String,
    pub city: String,
    pub contact_name: String,
    pub contact_email: String,
    pub dsgvo_opt_in: bool,
    pub stage: String,
    pub notes: String,
    pub normalized_contact: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupeCheckResult {
    pub normalized_key: String,
    pub existing_matches: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct UpsertAdGrantCampaignInput {
    pub name: String,
    #[serde(default = "default_ad_tier")]
    pub tier: String,
    pub monthly_budget_cents: u64,
    pub spent_cents: u64,
    #[serde(default = "default_one")]
    pub day_of_month: u64,
    #[serde(default = "default_thirty")]
    pub days_in_month: u64,
    pub campaign_age_days: u64,
    #[serde(default)]
    pub dsgvo_consent_ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct NgoAdGrantRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub tier: String,
    pub monthly_budget_cents: u64,
    pub spent_cents: u64,
    pub day_of_month: u64,
    pub days_in_month: u64,
    pub campaign_age_days: u64,
    pub dsgvo_consent_ok: bool,
    pub pacing: AdGrantsPacing,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SubmitMediaApprovalInput {
    pub channel: String,
    pub title: String,
    pub payload_text: String,
    pub quoted_cost_cents: u64,
    pub budget_cap_cents: u64,
    #[serde(default = "default_de")]
    pub language: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApproveMediaInput {
    pub approved_by: String,
    pub expected_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoMediaApprovalRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub channel: String,
    pub title: String,
    pub payload_text: String,
    pub content_hash: String,
    pub approved_hash: String,
    pub human_approved: bool,
    pub approved_by: String,
    pub quoted_cost_cents: u64,
    pub budget_cap_cents: u64,
    pub language: String,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AddVerifiedQuoteInput {
    pub author: String,
    pub source_title: String,
    pub source_ref: String,
    pub quote_text: String,
    #[serde(default = "default_en")]
    pub language: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoVerifiedQuoteRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub author: String,
    pub source_title: String,
    pub source_ref: String,
    pub quote_text: String,
    pub language: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyQuoteResult {
    pub status: QuoteVerifyStatus,
    pub exit_code: u8,
    pub publish_allowed: bool,
    pub matched_sources: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CreateAeoArticleInput {
    pub slug: String,
    pub title: String,
    #[serde(default = "default_de")]
    pub language: String,
    pub body_markdown: String,
    pub human_reviewed: bool,
    pub has_helpline_box: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoAeoArticleRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub slug: String,
    pub title: String,
    pub language: String,
    pub body_markdown: String,
    pub touches_clinical: bool,
    pub human_reviewed: bool,
    pub has_helpline_box: bool,
    pub publish_outcome: AeoPublishOutcome,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct RecordWatchItemInput {
    pub source: String,
    pub title: String,
    pub url: String,
    pub sentiment_side: String,
    pub urgent_votes: u64,
    pub daily_briefs_sent_today: u64,
    pub elapsed_urgent_min: u64,
    pub alert_kind: WatchAlertKind,
}

impl Default for RecordWatchItemInput {
    fn default() -> Self {
        Self {
            source: String::new(), title: String::new(), url: String::new(),
            sentiment_side: "neutral".to_owned(), urgent_votes: 0,
            daily_briefs_sent_today: 0, elapsed_urgent_min: 0, alert_kind: WatchAlertKind::DailyBrief,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoWatchItemRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub source: String,
    pub title: String,
    pub url: String,
    pub sentiment_side: String,
    pub urgent_votes: u64,
    pub alert_outcome: WatchAlertOutcome,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CreateLegalReviewInput {
    pub title: String,
    #[serde(default = "default_jurisdiction")]
    pub jurisdiction: String,
    pub risk_findings: String,
    #[serde(default = "default_open")]
    pub compliance_status: String,
    pub specialist_notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoLegalReviewRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub title: String,
    pub jurisdiction: String,
    pub risk_findings: String,
    pub compliance_status: String,
    pub specialist_notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct HeartbeatFieldDeviceInput {
    pub device_name: String,
    #[serde(default = "default_device_kind")]
    pub device_kind: String,
    pub location: String,
    pub last_heartbeat_epoch_secs: u64,
    pub now_epoch_secs: u64,
    #[serde(default = "default_stale_threshold")]
    pub stale_threshold_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoFieldDeviceRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub device_name: String,
    pub device_kind: String,
    pub location: String,
    pub last_heartbeat_epoch_secs: u64,
    pub stale_threshold_secs: u64,
    pub health: FieldDeviceHealth,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineageMetric {
    pub key: String,
    pub label: String,
    pub value: u64,
    pub source_table: String,
    pub source_query: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BoardReportRequest {
    pub period_label: String,
    pub extra_ungrounded_metrics: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoBoardReport {
    pub period_label: String,
    pub outcome: LineageReportOutcome,
    pub total_metrics: u64,
    pub ungrounded_metrics: u64,
    pub metrics: Vec<LineageMetric>,
}

pub(super) const fn default_true() -> bool { true }
pub(super) fn default_de() -> String { "de".to_owned() }
fn default_en() -> String { "en".to_owned() }
fn default_chapter_kind() -> String { "local".to_owned() }
fn default_stage() -> String { "prospect".to_owned() }
fn default_ad_tier() -> String { "standard_10k".to_owned() }
const fn default_one() -> u64 { 1 }
const fn default_thirty() -> u64 { 30 }
fn default_jurisdiction() -> String { "DE".to_owned() }
fn default_open() -> String { "open".to_owned() }
fn default_device_kind() -> String { "sensor".to_owned() }
const fn default_stale_threshold() -> u64 { 900 }

pub(super) fn now_rfc3339() -> String { Utc::now().to_rfc3339() }

pub(super) fn req_non_empty<'a>(raw: &'a str, msg: &str) -> Result<&'a str, StoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { Err(StoreError::Integrity(msg.to_owned())) } else { Ok(trimmed) }
}

pub(super) fn today_yyyymmdd() -> u64 {
    let d = Utc::now().date_naive();
    u64::try_from(d.year()).unwrap_or(2026)
        .saturating_mul(10_000)
        .saturating_add(u64::from(d.month()).saturating_mul(100))
        .saturating_add(u64::from(d.day()))
}

pub(super) fn col_u64(row: &Row<'_>, idx: usize) -> rusqlite::Result<u64> {
    Ok(u64::try_from(row.get::<_, i64>(idx)?).unwrap_or(0))
}

pub(super) fn col_u32(row: &Row<'_>, idx: usize) -> rusqlite::Result<u32> {
    Ok(u32::try_from(row.get::<_, i64>(idx)?).unwrap_or(0))
}

pub(super) fn col_bool(row: &Row<'_>, idx: usize) -> rusqlite::Result<bool> {
    Ok(row.get::<_, i64>(idx)? != 0)
}

pub(super) fn query_u64(conn: &Connection, sql: &str, cid: i64) -> Result<u64, StoreError> {
    Ok(u64::try_from(conn.query_row(sql, params![cid], |r| r.get::<_, i64>(0))?).unwrap_or(0))
}

pub(super) fn list_rows<T, F>(conn: &Connection, sql: &str, cid: CompanyId, map: F) -> Result<Vec<T>, StoreError>
where
    F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
{
    let mut st = conn.prepare(sql)?;
    let rows = st.query_map(params![to_i64(cid)?], map)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
}

impl StateraDb {
    /// Compute the live single-company NGO Operating System KPI overview (strictly gated per NGO sub-module).
    pub fn ngo_overview(&self, cid: CompanyId) -> Result<NgoOverview, StoreError> {
        let company_i64 = to_i64(cid)?;
        let c = self.conn_ref();
        let has_funds = self.is_module_enabled(cid, "ngo-funds-grants").unwrap_or(false);
        let has_courses = self.is_module_enabled(cid, "ngo-courses-zpp").unwrap_or(false);
        let has_outreach = self.is_module_enabled(cid, "ngo-outreach-chapters").unwrap_or(false);
        let has_social = self.is_module_enabled(cid, "ngo-social-syndicator").unwrap_or(false);
        let has_ads = self.is_module_enabled(cid, "ngo-ads-studio").unwrap_or(false);
        let has_watch = self.is_module_enabled(cid, "ngo-watch-knowledge").unwrap_or(false);
        let today = today_yyyymmdd();
        let mut stale_banners_count: u64 = 0;
        if has_social {
            let mut st = c.prepare("SELECT active_banner_label, banner_event_end_day FROM ngo_social_channels WHERE company_id = ?1")?;
            for item in st.query_map(params![company_i64], |r| Ok((r.get::<_, String>(0)?, col_u64(r, 1)?)))? {
                let (label, end_day) = item?;
                if (end_day > 0 || !label.trim().is_empty())
                    && eval_banner_freshness(end_day, today) == BannerFreshnessOutcome::StaleNeedsSwap
                {
                    stale_banners_count = stale_banners_count.saturating_add(1);
                }
            }
        }
        Ok(NgoOverview {
            donations_total_cents: if has_funds { query_u64(c, "SELECT COALESCE(SUM(amount_cents), 0) FROM ngo_donations WHERE company_id = ?1", company_i64)? } else { 0 },
            donations_count: if has_funds { query_u64(c, "SELECT COUNT(*) FROM ngo_donations WHERE company_id = ?1", company_i64)? } else { 0 },
            grants_budget_cents: if has_funds { query_u64(c, "SELECT COALESCE(SUM(budget_cents), 0) FROM ngo_grants WHERE company_id = ?1", company_i64)? } else { 0 },
            grants_spent_cents: if has_funds { query_u64(c, "SELECT COALESCE(SUM(spent_cents), 0) FROM ngo_grants WHERE company_id = ?1", company_i64)? } else { 0 },
            active_members: if has_funds { query_u64(c, "SELECT COUNT(*) FROM ngo_members WHERE company_id = ?1 AND active != 0", company_i64)? } else { 0 },
            courses_count: if has_courses { query_u64(c, "SELECT COUNT(*) FROM ngo_courses WHERE company_id = ?1", company_i64)? } else { 0 },
            zpp_packets_issued: if has_courses { query_u64(c, "SELECT COUNT(*) FROM ngo_zpp_packets WHERE company_id = ?1", company_i64)? } else { 0 },
            partner_checkins_count: if has_courses { query_u64(c, "SELECT COUNT(*) FROM ngo_partner_checkins WHERE company_id = ?1", company_i64)? } else { 0 },
            chapters_count: if has_outreach { query_u64(c, "SELECT COUNT(*) FROM ngo_chapters WHERE company_id = ?1", company_i64)? } else { 0 },
            outreach_orgs_count: if has_outreach { query_u64(c, "SELECT COUNT(*) FROM ngo_outreach_orgs WHERE company_id = ?1", company_i64)? } else { 0 },
            social_channels_count: if has_social { query_u64(c, "SELECT COUNT(*) FROM ngo_social_channels WHERE company_id = ?1", company_i64)? } else { 0 },
            stale_banners_count,
            promo_drops_count: if has_social { query_u64(c, "SELECT COUNT(*) FROM ngo_promo_drops WHERE company_id = ?1", company_i64)? } else { 0 },
            target_groups_count: if has_social { query_u64(c, "SELECT COUNT(*) FROM ngo_target_groups WHERE company_id = ?1", company_i64)? } else { 0 },
            pending_media_approvals: if has_ads { query_u64(c, "SELECT COUNT(*) FROM ngo_media_approvals WHERE company_id = ?1 AND status = 'pending'", company_i64)? } else { 0 },
            verified_quotes_count: if has_watch { query_u64(c, "SELECT COUNT(*) FROM ngo_verified_quotes WHERE company_id = ?1", company_i64)? } else { 0 },
            aeo_held_count: if has_watch { query_u64(c, "SELECT COUNT(*) FROM ngo_aeo_articles WHERE company_id = ?1 AND publish_outcome != 'publish'", company_i64)? } else { 0 },
            watch_items_count: if has_watch { query_u64(c, "SELECT COUNT(*) FROM ngo_watch_items WHERE company_id = ?1", company_i64)? } else { 0 },
            legal_reviews_open: if has_watch { query_u64(c, "SELECT COUNT(*) FROM ngo_legal_reviews WHERE company_id = ?1 AND lower(compliance_status) NOT IN ('approved', 'closed', 'resolved')", company_i64)? } else { 0 },
            field_devices_outage: if has_watch {
                u64::try_from(self.ngo_list_field_devices(cid)?.into_iter().filter(|d| d.health == FieldDeviceHealth::OutageAlert).count()).unwrap_or(0)
            } else { 0 },
        })
    }
}

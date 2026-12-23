//! Opt-in `social-autopilot` persistence (writes & sync):
//! - Clean-room Rust multi-channel scheduler + optional REST bridge to optional self-hosted social publisher
//! - Deterministic `SHA3-256` content fingerprint approval lock (any edit resets approval to `draft`)
//! - Direct social comment → `sentiment_reviews` sync + 9-field guest complaint register
//! - Published post reach roll-up directly into `web_presence_listings` (`reputation-reach`)

mod overview;

pub use overview::{
    GuestComplaintRow, SocialAutopilotOverview, SocialChannelRow, SocialPostRow, ThemeCount,
};

use rusqlite::params;
use serde::Deserialize;
use serde_json::json;
use statera_pqc::sha3_256_hex;

use chrono::Utc;
use crate::db::{StateraDb, StoreError, to_i64};
use crate::reputation_store::{IngestReviewInput, UpsertListingInput};

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertChannelInput {
    #[serde(default)]
    pub venue_name: String,
    pub platform: String,
    pub handle: String,
    #[serde(default = "default_provider")]
    pub provider: String,
    #[serde(default)]
    pub external_integration_id: String,
    #[serde(default)]
    pub auto_publish_enabled: bool,
    #[serde(default = "default_connected")]
    pub status: String,
    #[serde(default)]
    pub missing_reason: String,
    #[serde(default)]
    pub followers_count: Option<i64>,
    #[serde(default)]
    pub last_posted_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertPostInput {
    #[serde(default)]
    pub id: Option<i64>,
    pub channel_id: i64,
    #[serde(default)]
    pub venue_name: String,
    pub platform: String,
    pub copy_text: String,
    #[serde(default)]
    pub media_ref: String,
    #[serde(default)]
    pub image_alt: String,
    #[serde(default)]
    pub first_comment: String,
    #[serde(default)]
    pub scheduled_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SyncSocialCommentInput {
    #[serde(default)]
    pub venue_name: String,
    pub platform: String,
    pub external_comment_id: String,
    #[serde(default = "default_guest")]
    pub author_name: String,
    pub comment_text: String,
    #[serde(default)]
    pub preset: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertComplaintInput {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub venue_name: String,
    pub channel: String,
    #[serde(default)]
    pub date_reported: String,
    pub subject: String,
    #[serde(default = "default_general")]
    pub theme_tag: String,
    #[serde(default)]
    pub first_answer_date: String,
    #[serde(default)]
    pub action_taken: String,
    #[serde(default)]
    pub gesture_offered: String,
    #[serde(default)]
    pub follow_up: String,
    #[serde(default = "default_pending")]
    pub guest_satisfied: String,
    #[serde(default)]
    pub linked_review_id: Option<i64>,
    #[serde(default = "default_sla_tier")]
    pub sla_tier: String,
}

fn default_provider() -> String { "native".to_owned() }
fn default_connected() -> String { "connected".to_owned() }
fn default_guest() -> String { "Social Commenter".to_owned() }
fn default_general() -> String { "general".to_owned() }
fn default_pending() -> String { "pending".to_owned() }
fn default_sla_tier() -> String { "negative_24h".to_owned() }

/// Compute deterministic `SHA3-256` fingerprint over the exact immutable publish payload.
#[must_use]
pub fn compute_post_fingerprint(
    venue: &str,
    platform: &str,
    copy_text: &str,
    media_ref: &str,
    image_alt: &str,
    first_comment: &str,
    scheduled_at: &str,
) -> String {
    let payload = format!(
        "statera.social.v2|{venue}|{platform}|{copy_text}|{media_ref}|{image_alt}|{first_comment}|{scheduled_at}"
    );
    sha3_256_hex(payload.as_bytes())
}

impl StateraDb {
    pub fn upsert_social_channel(
        &mut self,
        company_id: u64,
        inp: &UpsertChannelInput,
    ) -> Result<i64, StoreError> {
        let platform = inp.platform.trim().to_lowercase();
        let handle = inp.handle.trim();
        if platform.is_empty() || handle.is_empty() {
            return Err(StoreError::Integrity(
                "Social channel requires non-empty platform and handle".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO social_autopilot_channels
                (company_id, venue_name, platform, handle, provider, external_integration_id,
                 auto_publish_enabled, status, missing_reason, followers_count, last_posted_at,
                 last_synced_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)
             ON CONFLICT(company_id, platform, handle) DO UPDATE SET
                venue_name = excluded.venue_name,
                provider = excluded.provider,
                external_integration_id = excluded.external_integration_id,
                auto_publish_enabled = excluded.auto_publish_enabled,
                status = excluded.status,
                missing_reason = excluded.missing_reason,
                followers_count = COALESCE(excluded.followers_count, social_autopilot_channels.followers_count),
                last_posted_at = CASE WHEN excluded.last_posted_at != '' THEN excluded.last_posted_at ELSE social_autopilot_channels.last_posted_at END,
                last_synced_at = excluded.last_synced_at",
            params![
                to_i64(company_id)?, inp.venue_name.trim(), platform, handle, inp.provider.trim(),
                inp.external_integration_id.trim(), i32::from(inp.auto_publish_enabled),
                inp.status.trim(), inp.missing_reason.trim(), inp.followers_count,
                inp.last_posted_at.trim(), now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM social_autopilot_channels WHERE company_id = ?1 AND platform = ?2 AND handle = ?3",
            params![to_i64(company_id)?, platform, handle],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn upsert_social_post(
        &mut self,
        company_id: u64,
        inp: &UpsertPostInput,
    ) -> Result<(i64, String), StoreError> {
        let platform = inp.platform.trim().to_lowercase();
        let copy = inp.copy_text.trim();
        if copy.is_empty() {
            return Err(StoreError::Integrity("Social post copy_text cannot be empty".to_owned()));
        }
        let max_chars = if platform == "x" || platform == "twitter" { 280 } else { 2_200 };
        if copy.chars().count() > max_chars {
            return Err(StoreError::Integrity(format!(
                "Copy exceeds {max_chars}-char limit for platform '{platform}'"
            )));
        }
        if platform == "instagram" && (inp.media_ref.trim().is_empty() || inp.image_alt.trim().is_empty()) {
            return Err(StoreError::Integrity(
                "Instagram posts require both media_ref and accessible image_alt text".to_owned(),
            ));
        }
        let ch_exists: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM social_autopilot_channels WHERE id = ?1 AND company_id = ?2",
            params![inp.channel_id, to_i64(company_id)?],
            |r| r.get(0),
        )?;
        if ch_exists == 0 {
            return Err(StoreError::NotFound(format!("social channel #{}", inp.channel_id)));
        }
        let fp = compute_post_fingerprint(
            inp.venue_name.trim(),
            &platform,
            copy,
            inp.media_ref.trim(),
            inp.image_alt.trim(),
            inp.first_comment.trim(),
            inp.scheduled_at.trim(),
        );
        let now = Utc::now().to_rfc3339();
        if let Some(pid) = inp.id {
            let changed = self.conn.execute(
                "UPDATE social_autopilot_posts
                 SET channel_id = ?1, venue_name = ?2, platform = ?3, copy_text = ?4,
                     media_ref = ?5, image_alt = ?6, first_comment = ?7, scheduled_at = ?8,
                     content_fingerprint = ?9, version = version + 1, status = 'draft',
                     approved_by = '', approved_at = '', updated_at = ?10
                 WHERE id = ?11 AND company_id = ?12 AND status NOT IN ('publishing', 'published')",
                params![
                    inp.channel_id, inp.venue_name.trim(), platform, copy, inp.media_ref.trim(),
                    inp.image_alt.trim(), inp.first_comment.trim(), inp.scheduled_at.trim(),
                    fp, now, pid, to_i64(company_id)?,
                ],
            )?;
            if changed == 0 {
                return Err(StoreError::Conflict(format!("Social post #{pid} not found, currently publishing, or already published")));
            }
            return Ok((pid, fp));
        }
        self.conn.execute(
            "INSERT INTO social_autopilot_posts
                (company_id, channel_id, venue_name, platform, copy_text, media_ref, image_alt,
                 first_comment, scheduled_at, content_fingerprint, version, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, 'draft', ?11, ?11)",
            params![
                to_i64(company_id)?, inp.channel_id, inp.venue_name.trim(), platform, copy,
                inp.media_ref.trim(), inp.image_alt.trim(), inp.first_comment.trim(),
                inp.scheduled_at.trim(), fp, now,
            ],
        )?;
        Ok((self.conn.last_insert_rowid(), fp))
    }

    /// Approve a drafted post ONLY if the caller supplies the exact current `content_fingerprint`.
    pub fn approve_social_post(
        &mut self,
        company_id: u64,
        post_id: i64,
        expected_fingerprint: &str,
        approver: &str,
    ) -> Result<String, StoreError> {
        let (cur_fp, scheduled_at): (String, String) = self
            .conn
            .query_row(
                "SELECT content_fingerprint, scheduled_at FROM social_autopilot_posts WHERE id = ?1 AND company_id = ?2",
                params![post_id, to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| StoreError::Integrity(format!("Social post #{post_id} not found")))?;
        if cur_fp != expected_fingerprint.trim() {
            return Err(StoreError::Integrity(
                "Stale content_fingerprint: post was edited after review; re-verify before approving".to_owned(),
            ));
        }
        let next_status = if scheduled_at.trim().is_empty() { "approved" } else { "scheduled" };
        let now = Utc::now().to_rfc3339();
        let changed = self.conn.execute(
            "UPDATE social_autopilot_posts
             SET status = ?1, approved_by = ?2, approved_at = ?3, updated_at = ?3
             WHERE id = ?4 AND company_id = ?5 AND status IN ('draft', 'approved', 'scheduled')",
            params![next_status, approver.trim(), now, post_id, to_i64(company_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::Conflict(format!("Social post #{post_id} cannot be approved while publishing or already published")));
        }
        Ok(next_status.to_owned())
    }

    /// Mark an approved/scheduled post published and roll its reach into `web_presence_listings`.
    pub fn publish_autopilot_post(
        &mut self, company_id: u64, post_id: i64, external_post_url: &str,
        reach_count: Option<i64>, likes_count: Option<i64>, comments_count: Option<i64>,
    ) -> Result<(), StoreError> {
        let _ = self.publish_autopilot_post_scoped(company_id, post_id, external_post_url, reach_count, likes_count, comments_count, &[], false)?;
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "explicit publish metrics, venue allowlist, and claim state")]
    pub fn publish_autopilot_post_scoped(
        &mut self, company_id: u64, post_id: i64, external_post_url: &str,
        reach_count: Option<i64>, likes_count: Option<i64>, comments_count: Option<i64>,
        allowed_venues: &[String], from_claimed_publishing: bool,
    ) -> Result<(String, bool), StoreError> {
        let clean_url = external_post_url.trim();
        if !clean_url.is_empty() && !clean_url.starts_with("https://") && !clean_url.starts_with("http://") {
            return Err(StoreError::Integrity("external_post_url must start with https:// or http://".to_owned()));
        }
        let reach_count = reach_count.map(|v| v.max(0));
        let likes_count = likes_count.map(|v| v.max(0));
        let comments_count = comments_count.map(|v| v.max(0));
        let now = Utc::now().to_rfc3339();
        let missing_reason = if reach_count.is_some() { "" } else { "metrics_pending_sync" };
        let cid_i = to_i64(company_id)?;
        let res = self.run_atomic_tx("social_publish", |db| {
            let (status, channel_id, venue_name, platform, approved_by): (String, i64, String, String, String) = db.conn.query_row(
                "SELECT status, channel_id, venue_name, platform, approved_by FROM social_autopilot_posts WHERE id = ?1 AND company_id = ?2",
                params![post_id, cid_i], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            ).map_err(|_| StoreError::Integrity(format!("Social post #{post_id} not found")))?;
            if !allowed_venues.is_empty() && (venue_name.trim().is_empty() || !allowed_venues.iter().any(|v| v.trim().eq_ignore_ascii_case(venue_name.trim()))) {
                return Err(StoreError::Forbidden(format!("Staff account is not permitted to publish post #{post_id} for venue '{venue_name}'")));
            }
            if from_claimed_publishing {
                if status != "publishing" { return Err(StoreError::Conflict(format!("Social post #{post_id} is no longer in publishing state"))); }
            } else {
                if status == "publishing" { return Err(StoreError::Conflict(format!("Social post #{post_id} is currently being published by live bridge"))); }
                if status != "published" && ((status != "approved" && status != "scheduled") || approved_by.trim().is_empty()) {
                    return Err(StoreError::Integrity(format!("Cannot publish post #{post_id} in state '{status}'; human approval is required first")));
                }
            }
            let was_published = status == "published";
            let sql = if from_claimed_publishing {
                "UPDATE social_autopilot_posts SET status = 'published', external_post_url = ?1, reach_count = ?2, likes_count = ?3, comments_count = ?4, missing_metrics_reason = ?5, updated_at = ?6 WHERE id = ?7 AND company_id = ?8 AND status = 'publishing'"
            } else {
                "UPDATE social_autopilot_posts SET status = 'published', external_post_url = ?1, reach_count = ?2, likes_count = ?3, comments_count = ?4, missing_metrics_reason = ?5, updated_at = ?6 WHERE id = ?7 AND company_id = ?8 AND status IN ('approved', 'scheduled', 'published')"
            };
            let changed = db.conn.execute(sql, params![clean_url, reach_count, likes_count, comments_count, missing_reason, now, post_id, cid_i])?;
            if changed == 0 { return Err(StoreError::Conflict(format!("Social post #{post_id} state changed concurrently"))); }
            db.conn.execute("UPDATE social_autopilot_channels SET last_posted_at = ?1, last_synced_at = ?1 WHERE id = ?2 AND company_id = ?3", params![now, channel_id, cid_i])?;
            if let Some(reach) = reach_count && reach > 0 && !clean_url.is_empty() {
                db.upsert_web_presence_listing_scoped(
                    company_id,
                    &UpsertListingInput {
                        venue_name: venue_name.clone(), kind: "social_profile".to_owned(), platform: format!("social_{platform}"),
                        title: format!("{} Post ({})", platform.to_uppercase(), venue_name), url: clean_url.to_owned(),
                        status: "synced".to_owned(), reach_30d: u64::try_from(reach).unwrap_or(0), impressions_30d: u64::try_from(reach).unwrap_or(0),
                        clicks_30d: u64::try_from(likes_count.unwrap_or(0).max(0).saturating_add(comments_count.unwrap_or(0).max(0))).unwrap_or(0),
                        enquiries_30d: u64::try_from(comments_count.unwrap_or(0).max(0)).unwrap_or(0), rating_tenths: 0,
                        review_count: u64::try_from(comments_count.unwrap_or(0).max(0)).unwrap_or(0), followers_count: 0,
                        nap_hours_ok: true, drift_note: String::new(), scraped_by: "social-autopilot".to_owned(), meta: json!({ "post_id": post_id }),
                    },
                    allowed_venues,
                )?;
            }
            Ok((venue_name, was_published))
        })?;
        let _ = self.fire_omarchy_workflows_for_event(company_id, "social.post.published", &json!({ "post_id": post_id, "external_post_url": external_post_url }));
        Ok(res)
    }

    pub fn sync_social_comment_to_sentiment(
        &mut self,
        company_id: u64,
        inp: &SyncSocialCommentInput,
    ) -> Result<(i64, Option<i64>), StoreError> {
        self.sync_social_comment_to_sentiment_scoped(company_id, inp, &[])
    }

    /// Sync an inbound social comment directly into `sentiment_reviews` (enforcing `allowed_venues`
    /// anti-hijack ownership) AND auto-open a 9-field `guest_complaint_register` entry when urgent/negative.
    pub fn sync_social_comment_to_sentiment_scoped(
        &mut self,
        company_id: u64,
        inp: &SyncSocialCommentInput,
        allowed_venues: &[String],
    ) -> Result<(i64, Option<i64>), StoreError> {
        let now = Utc::now().to_rfc3339();
        let review_id = self.upsert_sentiment_review_scoped(
            company_id,
            &IngestReviewInput {
                venue_name: inp.venue_name.clone(),
                platform: format!("social_{}", inp.platform.trim().to_lowercase()),
                external_id: inp.external_comment_id.clone(),
                author_name: inp.author_name.clone(),
                rating_tenths: 0,
                review_text: inp.comment_text.clone(),
                language: "auto".to_owned(),
                preset: inp.preset.clone().unwrap_or_else(|| "general".to_owned()),
                aspects_override: None,
                source_url: String::new(),
                scraped_by: "social-autopilot".to_owned(),
                reviewed_at: now.clone(),
            },
            allowed_venues,
        )?;
        let (label, aspects_json, urgent_json): (String, String, String) = self.conn.query_row(
            "SELECT sentiment_label, aspects_json, urgent_flags_json FROM sentiment_reviews WHERE id = ?1",
            params![to_i64(review_id)?],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let is_urgent = urgent_json.trim() != "[]" && !urgent_json.trim().is_empty();
        let complaint_id = if label == "negative" || is_urgent {
            use rusqlite::OptionalExtension as _;
            if let Some(existing_cid) = self.conn.query_row(
                "SELECT id FROM guest_complaint_register WHERE company_id = ?1 AND linked_review_id = ?2 LIMIT 1",
                params![to_i64(company_id)?, to_i64(review_id)?],
                |r| r.get::<_, i64>(0),
            ).optional()? {
                Some(existing_cid)
            } else {
                let theme = if aspects_json.contains("service") {
                    "service_speed"
                } else if aspects_json.contains("food") {
                    "food_quality"
                } else if aspects_json.contains("hygiene") {
                    "hygiene_safety"
                } else if aspects_json.contains("price") {
                    "pricing_billing"
                } else {
                    "social_escalation"
                };
                let subj: String = inp.comment_text.trim().chars().take(120).collect();
                let cid = self.upsert_guest_complaint(company_id, &UpsertComplaintInput {
                    id: None, venue_name: inp.venue_name.clone(), channel: format!("social_{}", inp.platform.trim().to_lowercase()),
                    date_reported: now, subject: subj, theme_tag: theme.to_owned(), first_answer_date: String::new(),
                    action_taken: String::new(), gesture_offered: String::new(),
                    follow_up: "Move to private contact email/phone per <24h negative SLA".to_owned(),
                    guest_satisfied: "open".to_owned(), linked_review_id: Some(to_i64(review_id)?), sla_tier: "negative_24h".to_owned(),
                })?;
                Some(cid)
            }
        } else { None };
        Ok((to_i64(review_id)?, complaint_id))
    }

    pub fn upsert_guest_complaint(&mut self, company_id: u64, inp: &UpsertComplaintInput) -> Result<i64, StoreError> {
        let now = Utc::now().to_rfc3339();
        let reported = if inp.date_reported.trim().is_empty() { now.clone() } else { inp.date_reported.trim().to_owned() };
        if let Some(cid) = inp.id {
            let n = self.conn.execute(
                "UPDATE guest_complaint_register SET first_answer_date=?1, action_taken=?2, gesture_offered=?3, follow_up=?4, guest_satisfied=?5, theme_tag=?6 WHERE id=?7 AND company_id=?8",
                params![inp.first_answer_date.trim(), inp.action_taken.trim(), inp.gesture_offered.trim(), inp.follow_up.trim(), inp.guest_satisfied.trim(), inp.theme_tag.trim(), cid, to_i64(company_id)?],
            )?;
            if n == 0 { return Err(StoreError::NotFound(format!("guest complaint #{cid}"))); }
            return Ok(cid);
        }
        self.conn.execute(
            "INSERT INTO guest_complaint_register (company_id, venue_name, channel, date_reported, subject, theme_tag, first_answer_date, action_taken, gesture_offered, follow_up, guest_satisfied, linked_review_id, sla_tier, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![to_i64(company_id)?, inp.venue_name.trim(), inp.channel.trim(), reported, inp.subject.trim(), inp.theme_tag.trim(), inp.first_answer_date.trim(), inp.action_taken.trim(), inp.gesture_offered.trim(), inp.follow_up.trim(), inp.guest_satisfied.trim(), inp.linked_review_id, inp.sla_tier.trim(), now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn get_social_post_venue(&self, company_id: u64, post_id: i64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn.query_row("SELECT venue_name FROM social_autopilot_posts WHERE id = ?1 AND company_id = ?2", params![post_id, to_i64(company_id)?], |r| r.get::<_, String>(0))
            .optional()?.ok_or_else(|| StoreError::NotFound(format!("social post #{post_id}")))
    }

    pub fn get_guest_complaint_venue(&self, company_id: u64, id: i64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn.query_row("SELECT venue_name FROM guest_complaint_register WHERE id = ?1 AND company_id = ?2", params![id, to_i64(company_id)?], |r| r.get::<_, String>(0))
            .optional()?.ok_or_else(|| StoreError::NotFound(format!("guest complaint #{id}")))
    }

    pub fn get_social_channel_venue(&self, company_id: u64, channel_id: i64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn.query_row("SELECT venue_name FROM social_autopilot_channels WHERE id = ?1 AND company_id = ?2", params![channel_id, to_i64(company_id)?], |r| r.get::<_, String>(0))
            .optional()?.ok_or_else(|| StoreError::NotFound(format!("social channel #{channel_id}")))
    }

    pub fn find_social_channel_venue_by_handle(&self, company_id: u64, platform: &str, handle: &str) -> Result<Option<String>, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn.query_row(
            "SELECT venue_name FROM social_autopilot_channels WHERE company_id = ?1 AND platform = ?2 AND handle = ?3",
            params![to_i64(company_id)?, platform.trim().to_lowercase(), handle.trim()], |r| r.get::<_, String>(0),
        ).optional().map_err(StoreError::from)
    }
}

//! Read-side overview, 48-hour staleness detector, and repeat complaint theme aggregator
//! for the opt-in `postiz-social-autopilot` module.

use std::collections::BTreeMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use chrono::Utc;
use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialChannelRow {
    pub id: i64,
    pub company_id: u64,
    pub venue_name: String,
    pub platform: String,
    pub handle: String,
    pub provider: String,
    pub external_integration_id: String,
    pub auto_publish_enabled: bool,
    pub status: String,
    pub missing_reason: String,
    pub followers_count: Option<i64>,
    pub last_posted_at: String,
    pub last_synced_at: String,
    pub stale_48h: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialPostRow {
    pub id: i64,
    pub company_id: u64,
    pub channel_id: i64,
    pub venue_name: String,
    pub platform: String,
    pub copy_text: String,
    pub media_ref: String,
    pub image_alt: String,
    pub first_comment: String,
    pub scheduled_at: String,
    pub content_fingerprint: String,
    pub version: i64,
    pub status: String,
    pub approved_by: String,
    pub approved_at: String,
    pub external_post_url: String,
    pub reach_count: Option<i64>,
    pub likes_count: Option<i64>,
    pub comments_count: Option<i64>,
    pub missing_metrics_reason: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestComplaintRow {
    pub id: i64,
    pub company_id: u64,
    pub venue_name: String,
    pub channel: String,
    pub date_reported: String,
    pub subject: String,
    pub theme_tag: String,
    pub first_answer_date: String,
    pub action_taken: String,
    pub gesture_offered: String,
    pub follow_up: String,
    pub guest_satisfied: String,
    pub linked_review_id: Option<i64>,
    pub sla_tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeCount {
    pub theme_tag: String,
    pub count: usize,
    pub open_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialAutopilotOverview {
    pub channels: Vec<SocialChannelRow>,
    pub posts: Vec<SocialPostRow>,
    pub complaints: Vec<GuestComplaintRow>,
    pub stale_channels_48h: Vec<String>,
    pub repeat_complaint_themes: Vec<ThemeCount>,
    pub awaiting_approval_count: usize,
    pub scheduled_count: usize,
    pub published_count: usize,
    pub total_post_reach: i64,
}

fn is_stale_48h(last_posted_at: &str, now_iso: &str) -> bool {
    if last_posted_at.trim().is_empty() {
        return true;
    }
    let parse_ymd = |s: &str| -> Option<(i32, i32, i32)> {
        let d = s.get(0..10)?;
        let mut parts = d.split('-');
        let y = parts.next()?.parse::<i32>().ok()?;
        let m = parts.next()?.parse::<i32>().ok()?;
        let day = parts.next()?.parse::<i32>().ok()?;
        Some((y, m, day))
    };
    let (Some((y1, m1, d1)), Some((y2, m2, d2))) = (parse_ymd(last_posted_at), parse_ymd(now_iso))
    else {
        return false;
    };
    (y2 - y1) * 365 + (m2 - m1) * 30 + (d2 - d1) >= 2
}

impl StateraDb {
    pub fn social_autopilot_overview(
        &self,
        company_id: u64,
        venue_filter: Option<&str>,
    ) -> Result<SocialAutopilotOverview, StoreError> {
        let now = Utc::now().to_rfc3339();
        let vf = venue_filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"));
        let mut cstmt = self.conn.prepare(
            "SELECT id, company_id, venue_name, platform, handle, provider, external_integration_id,
                    auto_publish_enabled, status, missing_reason, followers_count, last_posted_at, last_synced_at
             FROM social_autopilot_channels WHERE company_id = ?1 ORDER BY platform ASC, handle ASC",
        )?;
        let channels: Vec<SocialChannelRow> = cstmt
            .query_map(params![to_i64(company_id)?], |r| {
                let last_posted: String = r.get(11)?;
                Ok(SocialChannelRow {
                    id: r.get(0)?, company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1), venue_name: r.get(2)?,
                    platform: r.get(3)?, handle: r.get(4)?, provider: r.get(5)?,
                    external_integration_id: r.get(6)?,
                    auto_publish_enabled: r.get::<_, i32>(7)? != 0,
                    status: r.get(8)?, missing_reason: r.get(9)?, followers_count: r.get(10)?,
                    stale_48h: is_stale_48h(&last_posted, &now),
                    last_posted_at: last_posted, last_synced_at: r.get(12)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|c| vf.is_none_or(|v| c.venue_name == v))
            .collect();

        let mut pstmt = self.conn.prepare(
            "SELECT id, company_id, channel_id, venue_name, platform, copy_text, media_ref, image_alt,
                    first_comment, scheduled_at, content_fingerprint, version, status, approved_by,
                    approved_at, external_post_url, reach_count, likes_count, comments_count,
                    missing_metrics_reason, updated_at
             FROM social_autopilot_posts WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let posts: Vec<SocialPostRow> = pstmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(SocialPostRow {
                    id: r.get(0)?, company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1), channel_id: r.get(2)?,
                    venue_name: r.get(3)?, platform: r.get(4)?, copy_text: r.get(5)?,
                    media_ref: r.get(6)?, image_alt: r.get(7)?, first_comment: r.get(8)?,
                    scheduled_at: r.get(9)?, content_fingerprint: r.get(10)?, version: r.get(11)?,
                    status: r.get(12)?, approved_by: r.get(13)?, approved_at: r.get(14)?,
                    external_post_url: r.get(15)?, reach_count: r.get(16)?, likes_count: r.get(17)?,
                    comments_count: r.get(18)?, missing_metrics_reason: r.get(19)?, updated_at: r.get(20)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|p| vf.is_none_or(|v| p.venue_name == v))
            .collect();

        let mut kstmt = self.conn.prepare(
            "SELECT id, company_id, venue_name, channel, date_reported, subject, theme_tag,
                    first_answer_date, action_taken, gesture_offered, follow_up, guest_satisfied,
                    linked_review_id, sla_tier
             FROM guest_complaint_register WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let complaints: Vec<GuestComplaintRow> = kstmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(GuestComplaintRow {
                    id: r.get(0)?, company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1), venue_name: r.get(2)?,
                    channel: r.get(3)?, date_reported: r.get(4)?, subject: r.get(5)?,
                    theme_tag: r.get(6)?, first_answer_date: r.get(7)?, action_taken: r.get(8)?,
                    gesture_offered: r.get(9)?, follow_up: r.get(10)?, guest_satisfied: r.get(11)?,
                    linked_review_id: r.get(12)?, sla_tier: r.get(13)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|k| vf.is_none_or(|v| k.venue_name == v))
            .collect();

        let stale_channels_48h: Vec<String> = channels
            .iter()
            .filter(|c| c.stale_48h)
            .map(|c| format!("{} ({})", c.handle, c.platform))
            .collect();
        let mut theme_map: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for c in &complaints {
            let e = theme_map.entry(c.theme_tag.clone()).or_insert((0, 0));
            e.0 += 1;
            if c.guest_satisfied != "yes" && c.guest_satisfied != "resolved" {
                e.1 += 1;
            }
        }
        let repeat_complaint_themes: Vec<ThemeCount> = theme_map
            .into_iter()
            .map(|(theme_tag, (count, open_count))| ThemeCount { theme_tag, count, open_count })
            .collect();

        let awaiting_approval_count = posts.iter().filter(|p| p.status == "draft" || p.status == "in_review").count();
        let scheduled_count = posts.iter().filter(|p| p.status == "scheduled" || p.status == "approved").count();
        let published_count = posts.iter().filter(|p| p.status == "published").count();
        let total_post_reach = posts.iter().filter_map(|p| p.reach_count).fold(0_i64, i64::saturating_add);

        Ok(SocialAutopilotOverview {
            channels,
            posts,
            complaints,
            stale_channels_48h,
            repeat_complaint_themes,
            awaiting_approval_count,
            scheduled_count,
            published_count,
            total_post_reach,
        })
    }
}

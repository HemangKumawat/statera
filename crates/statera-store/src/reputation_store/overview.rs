//! Read & rollup aggregations for Aspect Sentiment Heatmap and Consolidated Web Reach Card.

use std::collections::BTreeMap;

use rusqlite::params;
use statera_core::CompanyId;

use super::{
    AspectSummary, ReachOverviewCard, ReputationReachOverview, SentimentReviewRow, WebPresenceRow,
};
use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Default)]
struct AspectAcc {
    label: String,
    sum: i64,
    cnt: usize,
    pos: usize,
    neg: usize,
    praise: String,
    complaint: String,
}

impl StateraDb {
    pub fn reputation_and_reach_overview(
        &self,
        company_id: CompanyId,
        venue_filter: Option<&str>,
    ) -> Result<ReputationReachOverview, StoreError> {
        self.reputation_and_reach_overview_scoped(company_id, venue_filter, &[])
    }

    pub fn reputation_and_reach_overview_scoped(
        &self,
        company_id: CompanyId,
        venue_filter: Option<&str>,
        allowed_venues: &[String],
    ) -> Result<ReputationReachOverview, StoreError> {
        let preset = self
            .get_company(company_id)
            .map_or_else(|_| "hospitality".to_owned(), |c| c.preset);
        let vf = venue_filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"));

        let mut r_stmt = self.conn.prepare(
            "SELECT id, company_id, venue_name, platform, external_id, author_name, rating_tenths,
                    review_text, language, overall_score, sentiment_label, aspects_json,
                    urgent_flags_json, reply_draft, reply_status, source_url, scraped_by, reviewed_at
             FROM sentiment_reviews
             WHERE company_id = ?1
             ORDER BY reviewed_at DESC, id DESC
             LIMIT 200",
        )?;
        let mut reviews: Vec<SentimentReviewRow> = r_stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let id_i: i64 = r.get(0)?;
                let cid_i: i64 = r.get(1)?;
                let rt: i64 = r.get(6)?;
                let sc: i64 = r.get(9)?;
                let aj: String = r.get(11)?;
                let fj: String = r.get(12)?;
                Ok(SentimentReviewRow {
                    id: u64::try_from(id_i).unwrap_or(0),
                    company_id: u64::try_from(cid_i).unwrap_or(0),
                    venue_name: r.get(2)?,
                    platform: r.get(3)?,
                    external_id: r.get(4)?,
                    author_name: r.get(5)?,
                    rating_tenths: u16::try_from(rt).unwrap_or(50),
                    review_text: r.get(7)?,
                    language: r.get(8)?,
                    overall_score: i32::try_from(sc).unwrap_or(0),
                    sentiment_label: r.get(10)?,
                    aspects: serde_json::from_str(&aj).unwrap_or_default(),
                    urgent_flags: serde_json::from_str(&fj).unwrap_or_default(),
                    reply_draft: r.get(13)?,
                    reply_status: r.get(14)?,
                    source_url: r.get(15)?,
                    scraped_by: r.get(16)?,
                    reviewed_at: r.get(17)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if !allowed_venues.is_empty() {
            reviews.retain(|r| !r.venue_name.trim().is_empty() && allowed_venues.iter().any(|a| a.trim().eq_ignore_ascii_case(r.venue_name.trim())));
        }
        if let Some(v) = vf {
            reviews.retain(|r| (allowed_venues.is_empty() && r.venue_name.is_empty()) || r.venue_name.eq_ignore_ascii_case(v));
        }

        let mut l_stmt = self.conn.prepare(
            "SELECT id, company_id, venue_name, kind, platform, title, url, status,
                    reach_30d, impressions_30d, clicks_30d, enquiries_30d,
                    rating_tenths, review_count, followers_count,
                    nap_hours_ok, drift_note, last_scraped_at, scraped_by
             FROM web_presence_listings
             WHERE company_id = ?1
             ORDER BY reach_30d DESC, id DESC
             LIMIT 200",
        )?;
        let mut listings: Vec<WebPresenceRow> = l_stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let id_i: i64 = r.get(0)?;
                let cid_i: i64 = r.get(1)?;
                let reach: i64 = r.get(8)?;
                let impr: i64 = r.get(9)?;
                let clicks: i64 = r.get(10)?;
                let enq: i64 = r.get(11)?;
                let rt: i64 = r.get(12)?;
                let rc: i64 = r.get(13)?;
                let fol: i64 = r.get(14)?;
                let nap: i64 = r.get(15)?;
                Ok(WebPresenceRow {
                    id: u64::try_from(id_i).unwrap_or(0),
                    company_id: u64::try_from(cid_i).unwrap_or(0),
                    venue_name: r.get(2)?,
                    kind: r.get(3)?,
                    platform: r.get(4)?,
                    title: r.get(5)?,
                    url: r.get(6)?,
                    status: r.get(7)?,
                    reach_30d: u64::try_from(reach).unwrap_or(0),
                    impressions_30d: u64::try_from(impr).unwrap_or(0),
                    clicks_30d: u64::try_from(clicks).unwrap_or(0),
                    enquiries_30d: u64::try_from(enq).unwrap_or(0),
                    rating_tenths: u16::try_from(rt).unwrap_or(0),
                    review_count: u64::try_from(rc).unwrap_or(0),
                    followers_count: u64::try_from(fol).unwrap_or(0),
                    nap_hours_ok: nap != 0,
                    drift_note: r.get(16)?,
                    last_scraped_at: r.get(17)?,
                    scraped_by: r.get(18)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        if !allowed_venues.is_empty() {
            listings.retain(|l| !l.venue_name.trim().is_empty() && allowed_venues.iter().any(|a| a.trim().eq_ignore_ascii_case(l.venue_name.trim())));
        }
        if let Some(v) = vf {
            listings.retain(|l| (allowed_venues.is_empty() && l.venue_name.is_empty()) || l.venue_name.eq_ignore_ascii_case(v));
        }

        let mut aspect_acc: BTreeMap<String, AspectAcc> = BTreeMap::new();
        for rev in &reviews {
            for hit in &rev.aspects {
                let e = aspect_acc
                    .entry(hit.aspect.clone())
                    .or_insert_with(|| AspectAcc { label: hit.label.clone(), ..AspectAcc::default() });
                e.sum = e.sum.saturating_add(i64::from(hit.score));
                e.cnt += 1;
                if hit.score >= 20 {
                    e.pos += 1;
                    if e.praise.is_empty() {
                        e.praise.clone_from(&hit.excerpt);
                    }
                } else if hit.score <= -15 {
                    e.neg += 1;
                    if e.complaint.is_empty() {
                        e.complaint.clone_from(&hit.excerpt);
                    }
                }
            }
        }
        let mut aspects: Vec<AspectSummary> = aspect_acc
            .into_iter()
            .map(|(aspect, acc)| AspectSummary {
                aspect,
                label: acc.label,
                avg_score: i32::try_from(acc.sum / i64::try_from(acc.cnt.max(1)).unwrap_or(1)).unwrap_or(0),
                mentions: acc.cnt,
                positive_count: acc.pos,
                negative_count: acc.neg,
                sample_praise: acc.praise,
                sample_complaint: acc.complaint,
            })
            .collect();
        aspects.sort_by(|a, b| b.mentions.cmp(&a.mentions).then_with(|| a.aspect.cmp(&b.aspect)));

        let review_count = reviews.len();
        let rated_ratings: Vec<u64> = reviews
            .iter()
            .filter(|r| r.rating_tenths > 0)
            .map(|r| u64::from(r.rating_tenths))
            .collect();
        let avg_rating_tenths = if rated_ratings.is_empty() {
            0
        } else {
            let s: u64 = rated_ratings.iter().copied().fold(0_u64, u64::saturating_add);
            u16::try_from(s / u64::try_from(rated_ratings.len()).unwrap_or(1)).unwrap_or(0)
        };
        let overall_sentiment_score = if review_count == 0 {
            0
        } else {
            let s: i64 = reviews.iter().map(|r| i64::from(r.overall_score)).fold(0_i64, i64::saturating_add);
            i32::try_from(s / i64::try_from(review_count).unwrap_or(1)).unwrap_or(0)
        };
        let positive_count = reviews.iter().filter(|r| r.sentiment_label == "positive").count();
        let mixed_count = reviews.iter().filter(|r| r.sentiment_label == "mixed").count();
        let negative_count = reviews.iter().filter(|r| r.sentiment_label == "negative").count();
        let urgent_review_count = reviews.iter().filter(|r| !r.urgent_flags.is_empty()).count();

        let mut weighted_rating_num: u64 = 0;
        let mut weighted_rating_den: u64 = 0;
        for l in &listings {
            if l.rating_tenths > 0 && l.review_count > 0 {
                weighted_rating_num = weighted_rating_num
                    .saturating_add(u64::from(l.rating_tenths).saturating_mul(l.review_count));
                weighted_rating_den = weighted_rating_den.saturating_add(l.review_count);
            }
        }
        let weighted_rating_tenths = weighted_rating_num
            .checked_div(weighted_rating_den)
            .and_then(|q| u16::try_from(q).ok())
            .unwrap_or(avg_rating_tenths);
        let reach_card = ReachOverviewCard {
            total_places: listings.len(),
            event_pages_count: listings
                .iter()
                .filter(|l| l.kind == "event_portal" || l.kind == "event_posting")
                .count(),
            synced_count: listings.iter().filter(|l| l.status == "synced").count(),
            drift_alerts_count: listings
                .iter()
                .filter(|l| !l.nap_hours_ok || l.status == "drift_detected" || l.status == "stale")
                .count(),
            total_reach_30d: listings.iter().map(|l| l.reach_30d).fold(0_u64, u64::saturating_add),
            total_impressions_30d: listings.iter().map(|l| l.impressions_30d).fold(0_u64, u64::saturating_add),
            total_clicks_30d: listings.iter().map(|l| l.clicks_30d).fold(0_u64, u64::saturating_add),
            total_enquiries_30d: listings.iter().map(|l| l.enquiries_30d).fold(0_u64, u64::saturating_add),
            total_followers: listings.iter().map(|l| l.followers_count).fold(0_u64, u64::saturating_add),
            weighted_rating_tenths,
            total_platform_reviews: listings.iter().map(|l| l.review_count).fold(0_u64, u64::saturating_add),
        };

        Ok(ReputationReachOverview {
            company_id,
            preset,
            review_count,
            avg_rating_tenths,
            overall_sentiment_score,
            positive_count,
            mixed_count,
            negative_count,
            urgent_review_count,
            aspects,
            reach_card,
            reviews,
            listings,
        })
    }
}

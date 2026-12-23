//! Persistent multi-platform Sentiment Tracking & Consolidated Web Presence / Reach store.

mod overview;

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use statera_core::CompanyId;
use statera_core::sentiment::{AspectHit, analyze_review_sentiment};

use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentimentReviewRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub platform: String,
    pub external_id: String,
    pub author_name: String,
    pub rating_tenths: u16,
    pub review_text: String,
    pub language: String,
    pub overall_score: i32,
    pub sentiment_label: String,
    pub aspects: Vec<AspectHit>,
    pub urgent_flags: Vec<String>,
    pub reply_draft: String,
    pub reply_status: String,
    pub source_url: String,
    pub scraped_by: String,
    pub reviewed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebPresenceRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub kind: String,
    pub platform: String,
    pub title: String,
    pub url: String,
    pub status: String,
    pub reach_30d: u64,
    pub impressions_30d: u64,
    pub clicks_30d: u64,
    pub enquiries_30d: u64,
    pub rating_tenths: u16,
    pub review_count: u64,
    pub followers_count: u64,
    pub nap_hours_ok: bool,
    pub drift_note: String,
    pub last_scraped_at: String,
    pub scraped_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AspectSummary {
    pub aspect: String,
    pub label: String,
    pub avg_score: i32,
    pub mentions: usize,
    pub positive_count: usize,
    pub negative_count: usize,
    pub sample_praise: String,
    pub sample_complaint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReachOverviewCard {
    pub total_places: usize,
    pub event_pages_count: usize,
    pub synced_count: usize,
    pub drift_alerts_count: usize,
    pub total_reach_30d: u64,
    pub total_impressions_30d: u64,
    pub total_clicks_30d: u64,
    pub total_enquiries_30d: u64,
    pub total_followers: u64,
    pub weighted_rating_tenths: u16,
    pub total_platform_reviews: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReputationReachOverview {
    pub company_id: CompanyId,
    pub preset: String,
    pub review_count: usize,
    pub avg_rating_tenths: u16,
    pub overall_sentiment_score: i32,
    pub positive_count: usize,
    pub mixed_count: usize,
    pub negative_count: usize,
    pub urgent_review_count: usize,
    pub aspects: Vec<AspectSummary>,
    pub reach_card: ReachOverviewCard,
    pub reviews: Vec<SentimentReviewRow>,
    pub listings: Vec<WebPresenceRow>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IngestReviewInput {
    #[serde(default)]
    pub venue_name: String,
    pub platform: String,
    #[serde(default)]
    pub external_id: String,
    pub author_name: String,
    #[serde(default = "default_rating_tenths")]
    pub rating_tenths: u16,
    #[serde(default)]
    pub review_text: String,
    #[serde(default = "default_lang")]
    pub language: String,
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub aspects_override: Option<Vec<AspectHit>>,
    #[serde(default)]
    pub source_url: String,
    #[serde(default = "default_scraped_by")]
    pub scraped_by: String,
    #[serde(default)]
    pub reviewed_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertListingInput {
    #[serde(default)]
    pub venue_name: String,
    #[serde(default = "default_listing_kind")]
    pub kind: String,
    pub platform: String,
    pub title: String,
    pub url: String,
    #[serde(default = "default_listing_status")]
    pub status: String,
    #[serde(default)]
    pub reach_30d: u64,
    #[serde(default)]
    pub impressions_30d: u64,
    #[serde(default)]
    pub clicks_30d: u64,
    #[serde(default)]
    pub enquiries_30d: u64,
    #[serde(default)]
    pub rating_tenths: u16,
    #[serde(default)]
    pub review_count: u64,
    #[serde(default)]
    pub followers_count: u64,
    #[serde(default = "default_true")]
    pub nap_hours_ok: bool,
    #[serde(default)]
    pub drift_note: String,
    #[serde(default = "default_scraped_by")]
    pub scraped_by: String,
    #[serde(default)]
    pub meta: Value,
}

fn default_rating_tenths() -> u16 { 50 }
fn default_lang() -> String { "de".to_owned() }
fn default_scraped_by() -> String { "agent".to_owned() }
fn default_listing_kind() -> String { "maps_profile".to_owned() }
fn default_listing_status() -> String { "synced".to_owned() }
fn default_true() -> bool { true }

fn clean_platform(raw: &str) -> String {
    let s = raw.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    if s.is_empty() { "google_maps".to_owned() } else { s }
}

fn clean_kind(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "event_portal" => "event_portal",
        "event_posting" => "event_posting",
        "social_profile" => "social_profile",
        "delivery_storefront" => "delivery_storefront",
        "own_website" => "own_website",
        "review_portal" => "review_portal",
        _ => "maps_profile",
    }
}

fn clean_status(raw: &str, nap_ok: bool) -> &'static str {
    if !nap_ok {
        return "drift_detected";
    }
    match raw.trim().to_ascii_lowercase().as_str() {
        "stale" => "stale",
        "drift_detected" => "drift_detected",
        "missing" => "missing",
        "draft" => "draft",
        _ => "synced",
    }
}

impl StateraDb {
    /// Compute the canonical `external_id` used for `sentiment_reviews` conflict deduplication.
    pub fn canonical_review_ext_id(platform: &str, author: &str, external_id: &str, reviewed_at: &str) -> String {
        let p = clean_platform(platform);
        if external_id.trim().is_empty() {
            format!("{p}:{}:{}", author.trim(), reviewed_at.trim())
        } else {
            external_id.trim().to_owned()
        }
    }

    /// Idempotently ingest a review enforcing optional `allowed_venues` anti-hijack ownership check.
    pub fn upsert_sentiment_review_scoped(
        &mut self,
        company_id: CompanyId,
        input: &IngestReviewInput,
        allowed_venues: &[String],
    ) -> Result<u64, StoreError> {
        let author = input.author_name.trim();
        if author.is_empty() {
            return Err(StoreError::Integrity("review author_name required".to_owned()));
        }
        let platform = clean_platform(&input.platform);
        let now = Utc::now().to_rfc3339();
        let reviewed_at = if input.reviewed_at.trim().is_empty() { now.clone() } else { input.reviewed_at.trim().to_owned() };
        let ext_id = Self::canonical_review_ext_id(&platform, author, &input.external_id, &reviewed_at);
        if !allowed_venues.is_empty()
            && let Some(prev_vn) = self.find_sentiment_review_venue_by_ext(company_id, &platform, &ext_id)?
            && !allowed_venues.iter().any(|a| a.trim().eq_ignore_ascii_case(prev_vn.trim()))
        {
            return Err(StoreError::Forbidden(format!(
                "Review belongs to venue '{prev_vn}' outside your allowed venue scope"
            )));
        }
        self.upsert_sentiment_review_inner(company_id, input, &platform, author, &now, &reviewed_at, &ext_id)
    }

    /// Idempotently ingest a review from Google Maps, `TripAdvisor`, Booking Portals, Lieferando, Wolt,
    /// Uber Eats, `EventInc`, etc. Automatically scores domain aspects unless agent supplied them.
    pub fn upsert_sentiment_review(
        &mut self,
        company_id: CompanyId,
        input: &IngestReviewInput,
    ) -> Result<u64, StoreError> {
        self.upsert_sentiment_review_scoped(company_id, input, &[])
    }

    #[expect(clippy::too_many_arguments, reason = "internal normalized review fields")]
    fn upsert_sentiment_review_inner(
        &mut self,
        company_id: CompanyId,
        input: &IngestReviewInput,
        platform: &str,
        author: &str,
        now: &str,
        reviewed_at: &str,
        ext_id: &str,
    ) -> Result<u64, StoreError> {
        let preset = if input.preset.trim().is_empty() {
            self.get_company(company_id)
                .map_or_else(|_| "hospitality".to_owned(), |c| c.preset)
        } else {
            input.preset.clone()
        };
        let clean_source_url = input.source_url.trim();
        if !clean_source_url.is_empty()
            && !clean_source_url.starts_with("https://")
            && !clean_source_url.starts_with("http://")
        {
            return Err(StoreError::Integrity(
                "source_url must start with https:// or http://".to_owned(),
            ));
        }
        let rating = if input.rating_tenths == 0 { 0 } else { input.rating_tenths.clamp(10, 50) };
        let mut analysis = analyze_review_sentiment(&input.review_text, rating, &preset);
        if let Some(ref custom) = input.aspects_override
            && !custom.is_empty()
        {
            analysis.aspects = custom
                .iter()
                .cloned()
                .map(|mut a| {
                    a.score = a.score.clamp(-100, 100);
                    a
                })
                .collect();
            let avg = analysis.aspects.iter().fold(0_i32, |acc, a| acc.saturating_add(a.score))
                / i32::try_from(analysis.aspects.len()).unwrap_or(1);
            analysis.overall_score = avg.clamp(-100, 100);
            let next_lbl = if analysis.overall_score >= 25 {
                "positive"
            } else if analysis.overall_score <= -20 {
                "negative"
            } else {
                "mixed"
            };
            next_lbl.clone_into(&mut analysis.sentiment_label);
        }
        let aspects_json = serde_json::to_string(&analysis.aspects)?;
        let flags_json = serde_json::to_string(&analysis.urgent_flags)?;
        self.conn.execute(
            "INSERT INTO sentiment_reviews (
                company_id, venue_name, platform, external_id, author_name, rating_tenths,
                review_text, language, overall_score, sentiment_label, aspects_json,
                urgent_flags_json, reply_draft, reply_status, source_url, scraped_by,
                reviewed_at, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, '', 'pending', ?13, ?14, ?15, ?16, ?16)
             ON CONFLICT(company_id, platform, external_id) DO UPDATE SET
                venue_name = excluded.venue_name,
                rating_tenths = excluded.rating_tenths,
                review_text = excluded.review_text,
                overall_score = excluded.overall_score,
                sentiment_label = excluded.sentiment_label,
                aspects_json = excluded.aspects_json,
                urgent_flags_json = excluded.urgent_flags_json,
                source_url = excluded.source_url,
                scraped_by = excluded.scraped_by,
                updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                input.venue_name.trim(),
                platform,
                ext_id,
                author,
                i64::from(rating),
                input.review_text.trim(),
                input.language.trim(),
                i64::from(analysis.overall_score),
                analysis.sentiment_label,
                aspects_json,
                flags_json,
                input.source_url.trim(),
                input.scraped_by.trim(),
                reviewed_at,
                now,
            ],
        )?;
        let id = u64::try_from(self.conn.query_row("SELECT id FROM sentiment_reviews WHERE company_id = ?1 AND platform = ?2 AND external_id = ?3", params![to_i64(company_id)?, platform, ext_id], |r| r.get::<_, i64>(0))?).unwrap_or(0);
        let _ = self.fire_omarchy_workflows_for_event(company_id, "review.received", &serde_json::json!({ "review_id": id, "platform": platform, "venue": input.venue_name.trim(), "rating_tenths": rating, "sentiment": analysis.sentiment_label }));
        Ok(id)
    }

    pub fn save_review_reply_draft(
        &self,
        company_id: CompanyId,
        review_id: u64,
        reply_draft: &str,
        reply_status: &str,
    ) -> Result<bool, StoreError> {
        let status = match reply_status.trim().to_ascii_lowercase().as_str() {
            "approved" => "approved",
            "posted" => "posted",
            _ => "pending",
        };
        let now = Utc::now().to_rfc3339();
        let n = self.conn.execute(
            "UPDATE sentiment_reviews SET reply_draft = ?1, reply_status = ?2, updated_at = ?3
             WHERE company_id = ?4 AND id = ?5",
            params![reply_draft.trim(), status, now, to_i64(company_id)?, to_i64(review_id)?],
        )?;
        Ok(n > 0)
    }

    /// Idempotently upsert any external web listing enforcing optional `allowed_venues` anti-hijack check.
    pub fn upsert_web_presence_listing_scoped(
        &self,
        company_id: CompanyId,
        input: &UpsertListingInput,
        allowed_venues: &[String],
    ) -> Result<u64, StoreError> {
        let url = input.url.trim();
        let title = input.title.trim();
        if url.is_empty() || title.is_empty() {
            return Err(StoreError::Integrity("listing title and url required".to_owned()));
        }
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(StoreError::Integrity("listing url must start with https:// or http://".to_owned()));
        }
        let platform = clean_platform(&input.platform);
        if !allowed_venues.is_empty()
            && let Some(prev_vn) = self.find_web_presence_venue_by_url(company_id, &platform, url)?
            && !allowed_venues.iter().any(|a| a.trim().eq_ignore_ascii_case(prev_vn.trim()))
        {
            return Err(StoreError::Forbidden(format!(
                "Listing URL belongs to venue '{prev_vn}' outside your allowed venue scope"
            )));
        }
        self.upsert_web_presence_listing_inner(company_id, input, &platform, title, url)
    }

    pub fn upsert_web_presence_listing(
        &self,
        company_id: CompanyId,
        input: &UpsertListingInput,
    ) -> Result<u64, StoreError> {
        self.upsert_web_presence_listing_scoped(company_id, input, &[])
    }

    fn upsert_web_presence_listing_inner(
        &self,
        company_id: CompanyId,
        input: &UpsertListingInput,
        platform: &str,
        title: &str,
        url: &str,
    ) -> Result<u64, StoreError> {
        let kind = clean_kind(&input.kind);
        let status = clean_status(&input.status, input.nap_hours_ok);
        let now = Utc::now().to_rfc3339();
        let meta_json = if input.meta.is_object() {
            serde_json::to_string(&input.meta)?
        } else {
            "{}".to_owned()
        };
        self.conn.execute(
            "INSERT INTO web_presence_listings (
                company_id, venue_name, kind, platform, title, url, status,
                reach_30d, impressions_30d, clicks_30d, enquiries_30d,
                rating_tenths, review_count, followers_count,
                nap_hours_ok, drift_note, last_scraped_at, scraped_by, meta_json, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?17)
             ON CONFLICT(company_id, platform, url) DO UPDATE SET
                venue_name = excluded.venue_name,
                kind = excluded.kind,
                title = excluded.title,
                status = excluded.status,
                reach_30d = excluded.reach_30d,
                impressions_30d = excluded.impressions_30d,
                clicks_30d = excluded.clicks_30d,
                enquiries_30d = excluded.enquiries_30d,
                rating_tenths = excluded.rating_tenths,
                review_count = excluded.review_count,
                followers_count = excluded.followers_count,
                nap_hours_ok = excluded.nap_hours_ok,
                drift_note = excluded.drift_note,
                last_scraped_at = excluded.last_scraped_at,
                scraped_by = excluded.scraped_by,
                meta_json = excluded.meta_json,
                updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                input.venue_name.trim(),
                kind,
                platform,
                title,
                url,
                status,
                to_i64(input.reach_30d)?,
                to_i64(input.impressions_30d)?,
                to_i64(input.clicks_30d)?,
                to_i64(input.enquiries_30d)?,
                i64::from(input.rating_tenths.min(50)),
                to_i64(input.review_count)?,
                to_i64(input.followers_count)?,
                i64::from(input.nap_hours_ok),
                input.drift_note.trim(),
                now,
                input.scraped_by.trim(),
                meta_json,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM web_presence_listings WHERE company_id = ?1 AND platform = ?2 AND url = ?3",
            params![to_i64(company_id)?, platform, url],
            |r| r.get(0),
        )?;
        Ok(u64::try_from(id).unwrap_or(0))
    }

    pub fn get_sentiment_review_venue(&self, company_id: CompanyId, review_id: u64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn.query_row(
            "SELECT venue_name FROM sentiment_reviews WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(review_id)?],
            |r| r.get::<_, String>(0),
        ).optional()?.ok_or_else(|| StoreError::NotFound(format!("sentiment review #{review_id}")))
    }

    pub fn find_sentiment_review_venue_by_ext(&self, company_id: CompanyId, platform: &str, external_id: &str) -> Result<Option<String>, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn.query_row(
            "SELECT venue_name FROM sentiment_reviews WHERE company_id = ?1 AND platform = ?2 AND external_id = ?3",
            params![to_i64(company_id)?, clean_platform(platform), external_id.trim()],
            |r| r.get::<_, String>(0),
        ).optional().map_err(StoreError::from)
    }

    pub fn find_web_presence_venue_by_url(&self, company_id: CompanyId, platform: &str, url: &str) -> Result<Option<String>, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn.query_row(
            "SELECT venue_name FROM web_presence_listings WHERE company_id = ?1 AND platform = ?2 AND url = ?3",
            params![to_i64(company_id)?, clean_platform(platform), url.trim()],
            |r| r.get::<_, String>(0),
        ).optional().map_err(StoreError::from)
    }
}

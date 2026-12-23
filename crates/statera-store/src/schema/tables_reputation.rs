//! Canonical schema for the opt-in `reputation-reach` module:
//! - `sentiment_reviews`: multi-platform reviews (Google Maps, `TripAdvisor`, Booking Portals, Lieferando,
//!   Wolt, Uber Eats, `EventInc`, Trustpilot) with aspect-level sentiment scores & draft replies.
//! - `web_presence_listings`: consolidated external web listings, event pages, social profiles,
//!   and delivery storefronts scraped by agents with 30-day reach/click/enquiry & NAP drift tracking.

pub(crate) const REPUTATION_AND_PRESENCE_SCHEMA_SQL: &str = r"
CREATE TABLE IF NOT EXISTS sentiment_reviews (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    venue_name TEXT NOT NULL DEFAULT '',
    platform TEXT NOT NULL,
    external_id TEXT NOT NULL,
    author_name TEXT NOT NULL,
    rating_tenths INTEGER NOT NULL DEFAULT 50,
    review_text TEXT NOT NULL DEFAULT '',
    language TEXT NOT NULL DEFAULT 'de',
    overall_score INTEGER NOT NULL DEFAULT 0,
    sentiment_label TEXT NOT NULL DEFAULT 'mixed',
    aspects_json TEXT NOT NULL DEFAULT '[]',
    urgent_flags_json TEXT NOT NULL DEFAULT '[]',
    reply_draft TEXT NOT NULL DEFAULT '',
    reply_status TEXT NOT NULL DEFAULT 'pending',
    source_url TEXT NOT NULL DEFAULT '',
    scraped_by TEXT NOT NULL DEFAULT 'manual',
    reviewed_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, platform, external_id)
);

CREATE INDEX IF NOT EXISTS idx_sentiment_reviews_company
    ON sentiment_reviews(company_id, reviewed_at DESC);

CREATE TABLE IF NOT EXISTS web_presence_listings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    venue_name TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL DEFAULT 'maps_profile',
    platform TEXT NOT NULL,
    title TEXT NOT NULL,
    url TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'synced',
    reach_30d INTEGER NOT NULL DEFAULT 0,
    impressions_30d INTEGER NOT NULL DEFAULT 0,
    clicks_30d INTEGER NOT NULL DEFAULT 0,
    enquiries_30d INTEGER NOT NULL DEFAULT 0,
    rating_tenths INTEGER NOT NULL DEFAULT 0,
    review_count INTEGER NOT NULL DEFAULT 0,
    followers_count INTEGER NOT NULL DEFAULT 0,
    nap_hours_ok INTEGER NOT NULL DEFAULT 1,
    drift_note TEXT NOT NULL DEFAULT '',
    last_scraped_at TEXT NOT NULL,
    scraped_by TEXT NOT NULL DEFAULT 'agent',
    meta_json TEXT NOT NULL DEFAULT '{}',
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, platform, url)
);

CREATE INDEX IF NOT EXISTS idx_web_presence_company
    ON web_presence_listings(company_id, kind, reach_30d DESC);
";

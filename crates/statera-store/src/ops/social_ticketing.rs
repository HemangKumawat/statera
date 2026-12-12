//! Wave 2.2 Native Rust Social Planner + Content-Addressed Media/Photo Vault (manual
//! `published_approved = false` gate) + 0%-Fee Event Ticketing (`/events/:slug`, balanced GL + QR).

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaAssetRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub filename: String,
    pub mime_type: String,
    pub sha3_hex: String,
    pub byte_len: u64,
    pub venue_name: String,
    pub tags_json: String,
    pub published_approved: bool,
    pub approved_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocialPostRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub channel: String,
    pub venue_name: String,
    pub caption: String,
    pub media_asset_id: Option<u64>,
    pub scheduled_at: String,
    pub status: String,
    pub approved_by: String,
    pub published_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub slug: String,
    pub venue_name: String,
    pub title: String,
    pub description: String,
    pub starts_at: String,
    pub ends_at: String,
    pub capacity: u64,
    pub sold_count: u64,
    pub price_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub currency: String,
    pub published: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewPublicEvent {
    pub slug: String,
    #[serde(default)]
    pub venue_name: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub starts_at: String,
    pub ends_at: String,
    #[serde(default = "default_cap")]
    pub capacity: u64,
    pub price_minor: MinorUnits,
    #[serde(default = "default_vat")]
    pub vat_rate_bps: u64,
}

const fn default_cap() -> u64 {
    100
}
const fn default_vat() -> u64 {
    1900
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventTicketRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub event_id: u64,
    pub ticket_code: String,
    pub buyer_name: String,
    pub buyer_email: String,
    pub qty: u64,
    pub gross_minor: MinorUnits,
    pub payment_method: String,
    pub payment_ref: String,
    pub status: String,
    pub gl_move_id: Option<u64>,
    pub checked_in_at: Option<String>,
    pub created_at: String,
}

impl StateraDb {
    /// Idempotent SHA3-256 Media/Photo Vault import strictly defaulting `published_approved = false`.
    pub fn ingest_media_asset(
        &mut self,
        company_id: CompanyId,
        filename: &str,
        mime_type: &str,
        raw_bytes: &[u8],
        venue_name: &str,
        tags_json: &str,
    ) -> Result<(MediaAssetRow, bool), StoreError> {
        let sha3 = sha3_256_hex(raw_bytes);
        if let Some(existing) = self.get_media_asset_by_hash(company_id, &sha3)? {
            return Ok((existing, false));
        }
        let now = Utc::now().to_rfc3339();
        let blen = u64::try_from(raw_bytes.len()).unwrap_or(0);
        self.conn_ref().execute(
            "INSERT INTO media_assets
             (company_id, filename, mime_type, sha3_hex, byte_len, venue_name, tags_json, published_approved, approved_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, '', ?8)",
            params![to_i64(company_id)?, filename.trim(), mime_type.trim(), sha3, to_i64(blen)?, venue_name.trim(), tags_json, now],
        )?;
        let row = self
            .get_media_asset_by_hash(company_id, &sha3)?
            .ok_or_else(|| StoreError::NotFound(format!("media {sha3}")))?;
        Ok((row, true))
    }

    pub fn get_media_asset_by_hash(
        &self,
        company_id: CompanyId,
        sha3_hex: &str,
    ) -> Result<Option<MediaAssetRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, filename, mime_type, sha3_hex, byte_len, venue_name, tags_json, published_approved, approved_by, created_at
                 FROM media_assets WHERE company_id = ?1 AND sha3_hex = ?2",
                params![to_i64(company_id)?, sha3_hex],
                |r| {
                    Ok(MediaAssetRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id,
                        filename: r.get(1)?,
                        mime_type: r.get(2)?,
                        sha3_hex: r.get(3)?,
                        byte_len: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
                        venue_name: r.get(5)?,
                        tags_json: r.get(6)?,
                        published_approved: r.get::<_, i64>(7)? != 0,
                        approved_by: r.get(8)?,
                        created_at: r.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn approve_media_asset(
        &mut self,
        company_id: CompanyId,
        asset_id: u64,
        approver: &str,
    ) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "UPDATE media_assets SET published_approved = 1, approved_by = ?1 WHERE company_id = ?2 AND id = ?3",
            params![approver.trim(), to_i64(company_id)?, to_i64(asset_id)?],
        )?;
        Ok(())
    }

    pub fn create_social_post(
        &mut self,
        company_id: CompanyId,
        channel: &str,
        venue_name: &str,
        caption: &str,
        media_asset_id: Option<u64>,
        scheduled_at: &str,
    ) -> Result<SocialPostRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO social_posts
             (company_id, channel, venue_name, caption, media_asset_id, scheduled_at, status, approved_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'draft', '', ?7)",
            params![
                to_i64(company_id)?,
                channel.trim(),
                venue_name.trim(),
                caption.trim(),
                media_asset_id.map(to_i64).transpose()?,
                scheduled_at.trim(),
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(SocialPostRow {
            id,
            company_id,
            channel: channel.trim().to_owned(),
            venue_name: venue_name.trim().to_owned(),
            caption: caption.trim().to_owned(),
            media_asset_id,
            scheduled_at: scheduled_at.trim().to_owned(),
            status: "draft".to_owned(),
            approved_by: String::new(),
            published_at: None,
            created_at: now,
        })
    }

    /// Manual publication gate: refuses to publish a social post if its media asset is not yet approved!
    pub fn publish_social_post(
        &mut self,
        company_id: CompanyId,
        post_id: u64,
        approver: &str,
    ) -> Result<SocialPostRow, StoreError> {
        let row: Option<(String, String, String, Option<i64>, String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT channel, venue_name, caption, media_asset_id, scheduled_at, created_at
                 FROM social_posts WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(post_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((channel, venue_name, caption, media_i, scheduled_at, created_at)) = row else {
            return Err(StoreError::NotFound(format!("social post #{post_id}")));
        };
        let media_id = media_i.and_then(|v| u64::try_from(v).ok());
        if let Some(mid) = media_id {
            let is_approved: i64 = self.conn_ref().query_row(
                "SELECT published_approved FROM media_assets WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(mid)?],
                |r| r.get(0),
            )?;
            if is_approved == 0 {
                return Err(StoreError::Forbidden(
                    "Attached media asset has published_approved = false; approve media first".to_owned(),
                ));
            }
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE social_posts SET status = 'published', approved_by = ?1, published_at = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![approver.trim(), now, to_i64(company_id)?, to_i64(post_id)?],
        )?;
        Ok(SocialPostRow {
            id: post_id,
            company_id,
            channel,
            venue_name,
            caption,
            media_asset_id: media_id,
            scheduled_at,
            status: "published".to_owned(),
            approved_by: approver.trim().to_owned(),
            published_at: Some(now),
            created_at,
        })
    }

    pub fn upsert_public_event(
        &mut self,
        company_id: CompanyId,
        spec: &NewPublicEvent,
    ) -> Result<EventRow, StoreError> {
        let slug = spec.slug.trim().to_ascii_lowercase();
        if slug.is_empty()
            || slug.len() > 80
            || !slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(StoreError::Integrity("Event slug must match [a-z0-9_-] (1..=80 chars)".to_owned()));
        }
        if let Some(existing) = self.get_event_by_slug(&slug)?
            && existing.company_id != company_id
        {
            return Err(StoreError::Conflict(format!("Event slug '{slug}' is already owned by another entity")));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO events
             (company_id, slug, venue_name, title, description, starts_at, ends_at, capacity, price_minor, vat_rate_bps, currency, published, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'EUR', 1, ?11)
             ON CONFLICT(slug) DO UPDATE SET
               venue_name = excluded.venue_name, title = excluded.title, description = excluded.description,
               starts_at = excluded.starts_at, ends_at = excluded.ends_at, capacity = excluded.capacity,
               price_minor = excluded.price_minor, vat_rate_bps = excluded.vat_rate_bps",
            params![
                to_i64(company_id)?, slug, spec.venue_name.trim(), spec.title.trim(), spec.description.trim(),
                spec.starts_at.trim(), spec.ends_at.trim(), to_i64(spec.capacity.max(1))?,
                to_i64(spec.price_minor)?, to_i64(spec.vat_rate_bps)?, now
            ],
        )?;
        self.get_event_by_slug(&slug)?
            .ok_or_else(|| StoreError::NotFound(format!("event {slug}")))
    }

    pub fn get_event_by_slug(&self, slug: &str) -> Result<Option<EventRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, slug, venue_name, title, description, starts_at, ends_at,
                        capacity, sold_count, price_minor, vat_rate_bps, currency, published, created_at
                 FROM events WHERE slug = ?1",
                params![slug.trim().to_ascii_lowercase()],
                |r| {
                    Ok(EventRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
                        slug: r.get(2)?,
                        venue_name: r.get(3)?,
                        title: r.get(4)?,
                        description: r.get(5)?,
                        starts_at: r.get(6)?,
                        ends_at: r.get(7)?,
                        capacity: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(0),
                        sold_count: u64::try_from(r.get::<_, i64>(9)?).unwrap_or(0),
                        price_minor: u64::try_from(r.get::<_, i64>(10)?).unwrap_or(0),
                        vat_rate_bps: u64::try_from(r.get::<_, i64>(11)?).unwrap_or(1900),
                        currency: r.get(12)?,
                        published: r.get::<_, i64>(13)? != 0,
                        created_at: r.get(14)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// 0%-Fee Event Ticket Checkout: reserves capacity, settles via Stripe/Mollie/GiroCode payment
    /// reference, posts a guaranteed-balanced `SKR03` GL move, and emits a unique QR ticket code.
    pub fn checkout_event_ticket(
        &mut self,
        slug: &str,
        buyer_name: &str,
        buyer_email: &str,
        qty: u64,
        payment_method: &str,
        payment_ref: &str,
    ) -> Result<EventTicketRow, StoreError> {
        let Some(ev) = self.get_event_by_slug(slug)? else {
            return Err(StoreError::NotFound(format!("event {slug}")));
        };
        let q = qty.max(1);
        if ev.sold_count.saturating_add(q) > ev.capacity {
            return Err(StoreError::Integrity("event capacity exhausted".to_owned()));
        }
        let line_net_total = ev.price_minor.saturating_mul(q);
        let summary = summarize_de_invoice(&[InvoiceLine {
            description: format!("Ticket {} x{q}", ev.title),
            net_minor: line_net_total,
            rate_bps: ev.vat_rate_bps,
        }]);
        let gross_minor = summary.gross_total;
        let now = Utc::now().to_rfc3339();
        let code_hash = sha3_256_hex(
            format!("tkt|{}|{}|{}|{now}", ev.slug, buyer_email.trim(), payment_ref).as_bytes(),
        );
        let ticket_code = format!("TKT-{}-{}", ev.id, code_hash[..12].to_ascii_uppercase());
        let cash_acct = if payment_method.eq_ignore_ascii_case("girocode") { 1200 } else { 1360 };
        let mut lines = vec![JournalLine {
            company_id: ev.company_id,
            account_id: cash_acct,
            debit: gross_minor,
            credit: 0,
            label: format!("Event Ticket {ticket_code} ({})", ev.title),
        }];
        if summary.net_19 > 0 {
            lines.push(JournalLine { company_id: ev.company_id, account_id: 8400, debit: 0, credit: summary.net_19, label: "Ticket Revenue 19%".to_owned() });
        }
        if summary.vat_19 > 0 {
            lines.push(JournalLine { company_id: ev.company_id, account_id: 1776, debit: 0, credit: summary.vat_19, label: "USt 19%".to_owned() });
        }
        if summary.net_7 > 0 {
            lines.push(JournalLine { company_id: ev.company_id, account_id: 8300, debit: 0, credit: summary.net_7, label: "Ticket Revenue 7%".to_owned() });
        }
        if summary.vat_7 > 0 {
            lines.push(JournalLine { company_id: ev.company_id, account_id: 1771, debit: 0, credit: summary.vat_7, label: "USt 7%".to_owned() });
        }
        if summary.net_0 > 0 {
            lines.push(JournalLine { company_id: ev.company_id, account_id: 8100, debit: 0, credit: summary.net_0, label: "Ticket Revenue 0%".to_owned() });
        }
        let posted = self.post_journal_move(
            &format!("tkt:{ticket_code}"),
            &JournalMove {
                id: 0,
                company_id: ev.company_id,
                period_id: current_period_id(),
                state: MoveState::Draft,
                reference: ticket_code.clone(),
                lines,
            },
        )?;
        self.conn_ref().execute(
            "INSERT INTO event_tickets
             (company_id, event_id, ticket_code, buyer_name, buyer_email, qty, gross_minor, payment_method, payment_ref, status, gl_move_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'paid', ?10, ?11)",
            params![
                to_i64(ev.company_id)?, to_i64(ev.id)?, ticket_code, buyer_name.trim(), buyer_email.trim(),
                to_i64(q)?, to_i64(gross_minor)?, payment_method, payment_ref,
                posted.move_id.map(to_i64).transpose()?, now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.conn_ref().execute(
            "UPDATE events SET sold_count = sold_count + ?1 WHERE id = ?2",
            params![to_i64(q)?, to_i64(ev.id)?],
        )?;
        Ok(EventTicketRow {
            id,
            company_id: ev.company_id,
            event_id: ev.id,
            ticket_code,
            buyer_name: buyer_name.trim().to_owned(),
            buyer_email: buyer_email.trim().to_owned(),
            qty: q,
            gross_minor,
            payment_method: payment_method.to_owned(),
            payment_ref: payment_ref.to_owned(),
            status: "paid".to_owned(),
            gl_move_id: posted.move_id,
            checked_in_at: None,
            created_at: now,
        })
    }
}

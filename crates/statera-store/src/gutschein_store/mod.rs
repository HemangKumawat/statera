//! Persistence layer for Online Gutschein Shop, Branded Printable PDF Vouchers,
//! Hospitality No-Show Card Guarantees, and Automatic Reservation Lifecycle Messages.
//!
//! Mirrors `proof/GutscheinAndGuarantee.lean` (12 kernel-checked Lean 4 theorems).


mod fulfill_pdf;
mod guarantee_lifecycle;
pub use fulfill_pdf::{VoucherCaptureMeta, VoucherRefundReq};
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::gutschein_revenue::{VoucherProductKind, bgb_three_year_expiry_iso};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoucherProductRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub venue_name: String,
    pub kind: String,
    pub price_minor: MinorUnits,
    pub min_custom_minor: MinorUnits,
    pub max_custom_minor: MinorUnits,
    pub allow_custom_amount: bool,
    pub featured: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertVoucherProductInput {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub venue_name: String,
    #[serde(default)]
    pub kind: String,
    pub price_minor: u64,
    #[serde(default = "def_min_v")]
    pub min_custom_minor: u64,
    #[serde(default = "def_max_v")]
    pub max_custom_minor: u64,
    #[serde(default)]
    pub allow_custom_amount: bool,
    #[serde(default)]
    pub featured: bool,
    #[serde(default = "def_true")]
    pub active: bool,
}

const fn def_min_v() -> u64 { 1_500 }
const fn def_max_v() -> u64 { 50_000 }
const fn def_true() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoucherOrderRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub order_ref: String,
    pub product_id: Option<u64>,
    pub product_title: String,
    pub voucher_kind: String,
    pub amount_minor: MinorUnits,
    pub buyer_name: String,
    pub buyer_email: String,
    pub recipient_name: String,
    pub recipient_email: String,
    pub greeting_message: String,
    pub send_at_date: String,
    pub provider: String,
    pub provider_session_id: String,
    pub checkout_url: String,
    pub payment_status: String,
    pub voucher_code: String,
    pub expires_on: String,
    pub gl_move_id: Option<u64>,
    pub receipt_outbox_id: Option<u64>,
    pub created_at: String,
    pub fulfilled_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewVoucherOrderInput<'a> {
    pub product_id: Option<u64>,
    pub product_title: &'a str,
    pub voucher_kind: VoucherProductKind,
    pub amount_minor: MinorUnits,
    pub buyer_name: &'a str,
    pub buyer_email: &'a str,
    pub recipient_name: &'a str,
    pub recipient_email: &'a str,
    pub greeting_message: &'a str,
    pub send_at_date: &'a str,
    pub provider: &'a str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicVoucherBalanceView {
    pub code: String,
    pub title: String,
    pub initial_minor: MinorUnits,
    pub balance_minor: MinorUnits,
    pub expires_on: String,
    pub active: bool,
    pub pdf_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReservationGuaranteeRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub reservation_id: u64,
    pub provider: String,
    pub setup_session_id: String,
    pub payment_method_ref: String,
    pub checkout_url: String,
    pub authorized_minor: MinorUnits,
    pub free_cancel_hours: u64,
    pub status: String,
    pub captured_minor: MinorUnits,
    pub gl_move_id: Option<u64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LifecycleSweepSummary {
    pub reminders_24h_queued: usize,
    pub post_meal_reviews_queued: usize,
    pub waitlist_pings_queued: usize,
}

fn map_voucher_order_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<VoucherOrderRow> {
    Ok(VoucherOrderRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
        order_ref: r.get(2)?,
        product_id: r.get::<_, Option<i64>>(3)?.and_then(|v| u64::try_from(v).ok()),
        product_title: r.get(4)?,
        voucher_kind: r.get(5)?,
        amount_minor: u64::try_from(r.get::<_, i64>(6)?.max(0)).unwrap_or(0),
        buyer_name: r.get(7)?,
        buyer_email: r.get(8)?,
        recipient_name: r.get(9)?,
        recipient_email: r.get(10)?,
        greeting_message: r.get(11)?,
        send_at_date: r.get(12)?,
        provider: r.get(13)?,
        provider_session_id: r.get(14)?,
        checkout_url: r.get(15)?,
        payment_status: r.get(16)?,
        voucher_code: r.get(17)?,
        expires_on: r.get(18)?,
        gl_move_id: r.get::<_, Option<i64>>(19)?.and_then(|v| u64::try_from(v).ok()),
        receipt_outbox_id: r.get::<_, Option<i64>>(20)?.and_then(|v| u64::try_from(v).ok()),
        created_at: r.get(21)?,
        fulfilled_at: r.get(22)?,
    })
}

const ORDER_COLS: &str = "id, company_id, order_ref, product_id, product_title, voucher_kind, \
    amount_minor, buyer_name, buyer_email, recipient_name, recipient_email, greeting_message, \
    send_at_date, provider, provider_session_id, checkout_url, payment_status, voucher_code, \
    expires_on, gl_move_id, receipt_outbox_id, created_at, fulfilled_at";

impl StateraDb {
    /// Ensure a tasteful default German hospitality Gutschein catalog exists for `company_id`.
    pub fn ensure_default_voucher_products(&mut self, company_id: CompanyId) -> Result<(), StoreError> {
        let count: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM voucher_products WHERE company_id = ?1",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        if count > 0 {
            return Ok(());
        }
        let defaults = [
            ("wertgutschein", "Wertgutschein nach Wahl", "Frei einlösbar auf Speisen & Getränke (Mehrzweckgutschein § 3 Abs. 15 UStG, 3 Jahre gültig).", "value_mehrzweck", 5_000_u64, true, true),
            ("candlelight-dinner-2", "Candlelight-Dinner für 2", "4-Gang-Menü mit Aperitif am Fensterplatz inkl. persönlicher Grußkarte.", "experience_menu", 12_900, false, true),
            ("sonntags-brunch-2", "Sonntags-Brunch für 2", "Ausgedehnter Sonntags-Brunch inkl. Kaffeespezialitäten & Hauslimonade.", "experience_menu", 6_800, false, false),
            ("chef-tasting-wine", "4-Gang Tasting & Weinbegleitung", "Saisonales Chef-Menü mit passender Weinbegleitung für zwei Personen.", "experience_menu", 16_900, false, false),
        ];
        for (slug, title, desc, kind, price, custom, feat) in defaults {
            self.upsert_voucher_product(
                company_id,
                &UpsertVoucherProductInput {
                    slug: slug.to_owned(),
                    title: title.to_owned(),
                    description: desc.to_owned(),
                    venue_name: String::new(),
                    kind: kind.to_owned(),
                    price_minor: price,
                    min_custom_minor: 1_500,
                    max_custom_minor: 50_000,
                    allow_custom_amount: custom,
                    featured: feat,
                    active: true,
                },
            )?;
        }
        Ok(())
    }

    pub fn upsert_voucher_product(
        &mut self,
        company_id: CompanyId,
        inp: &UpsertVoucherProductInput,
    ) -> Result<VoucherProductRow, StoreError> {
        let slug = inp.slug.trim().to_ascii_lowercase().replace(' ', "-");
        let title = inp.title.trim();
        if slug.is_empty() || title.is_empty() || inp.price_minor < 500 || inp.price_minor > 5_000_000 {
            return Err(StoreError::Integrity(
                "valid slug, title, and price (€5.00–€50,000) are required".to_owned(),
            ));
        }
        let kind = VoucherProductKind::parse(&inp.kind).as_str();
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO voucher_products
                (company_id, slug, title, description, venue_name, kind, price_minor,
                 min_custom_minor, max_custom_minor, allow_custom_amount, featured, active, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
             ON CONFLICT(company_id, slug) DO UPDATE SET
                title = excluded.title,
                description = excluded.description,
                venue_name = excluded.venue_name,
                kind = excluded.kind,
                price_minor = excluded.price_minor,
                min_custom_minor = excluded.min_custom_minor,
                max_custom_minor = excluded.max_custom_minor,
                allow_custom_amount = excluded.allow_custom_amount,
                featured = excluded.featured,
                active = excluded.active",
            params![
                to_i64(company_id)?,
                slug,
                title,
                inp.description.trim(),
                inp.venue_name.trim(),
                kind,
                to_i64(inp.price_minor)?,
                to_i64(inp.min_custom_minor.max(500))?,
                to_i64(inp.max_custom_minor.max(inp.min_custom_minor))?,
                i64::from(inp.allow_custom_amount),
                i64::from(inp.featured),
                i64::from(inp.active),
                now
            ],
        )?;
        self.list_voucher_products(company_id, false)?
            .into_iter()
            .find(|p| p.slug == slug)
            .ok_or_else(|| StoreError::NotFound("voucher product".to_owned()))
    }

    pub fn list_voucher_products(
        &self,
        company_id: CompanyId,
        active_only: bool,
    ) -> Result<Vec<VoucherProductRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, slug, title, description, venue_name, kind, price_minor,
                    min_custom_minor, max_custom_minor, allow_custom_amount, featured, active
             FROM voucher_products
             WHERE company_id = ?1 AND (?2 = 0 OR active = 1)
             ORDER BY featured DESC, id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?, i64::from(active_only)], |r| {
                Ok(VoucherProductRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    slug: r.get(1)?,
                    title: r.get(2)?,
                    description: r.get(3)?,
                    venue_name: r.get(4)?,
                    kind: r.get(5)?,
                    price_minor: u64::try_from(r.get::<_, i64>(6)?.max(0)).unwrap_or(0),
                    min_custom_minor: u64::try_from(r.get::<_, i64>(7)?.max(0)).unwrap_or(1_500),
                    max_custom_minor: u64::try_from(r.get::<_, i64>(8)?.max(0)).unwrap_or(50_000),
                    allow_custom_amount: r.get::<_, i64>(9)? != 0,
                    featured: r.get::<_, i64>(10)? != 0,
                    active: r.get::<_, i64>(11)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn create_voucher_order(
        &mut self,
        company_id: CompanyId,
        inp: &NewVoucherOrderInput<'_>,
    ) -> Result<VoucherOrderRow, StoreError> {
        if inp.amount_minor < 500 || inp.amount_minor > 500_000 {
            return Err(StoreError::Integrity(
                "Voucher amount must be between €5.00 and €5,000.00".to_owned(),
            ));
        }
        if inp.buyer_name.trim().is_empty() || !inp.buyer_email.contains('@') || inp.recipient_name.trim().is_empty() {
            return Err(StoreError::Integrity(
                "buyer_name, valid buyer_email, and recipient_name are required".to_owned(),
            ));
        }
        let now = Utc::now();
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let expires_on = bgb_three_year_expiry_iso(&today);
        let order_ref = format!("GUT-{}", random_token_hex(12)?.to_ascii_uppercase());
        let now_str = now.to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO voucher_orders
                (company_id, order_ref, product_id, product_title, voucher_kind, amount_minor,
                 buyer_name, buyer_email, recipient_name, recipient_email, greeting_message,
                 send_at_date, provider, payment_status, expires_on, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,'pending_payment',?14,?15)",
            params![
                to_i64(company_id)?,
                order_ref,
                inp.product_id.map(to_i64).transpose()?,
                inp.product_title.trim(),
                inp.voucher_kind.as_str(),
                to_i64(inp.amount_minor)?,
                inp.buyer_name.trim(),
                inp.buyer_email.trim().to_ascii_lowercase(),
                inp.recipient_name.trim(),
                inp.recipient_email.trim().to_ascii_lowercase(),
                inp.greeting_message.trim().chars().take(400).collect::<String>(),
                inp.send_at_date.trim(),
                inp.provider.trim(),
                expires_on,
                now_str
            ],
        )?;
        self.get_voucher_order_by_ref(&order_ref)?
            .ok_or_else(|| StoreError::NotFound("voucher order".to_owned()))
    }

    pub fn attach_voucher_checkout_session(
        &mut self,
        order_ref: &str,
        provider: &str,
        session_id: &str,
        checkout_url: &str,
    ) -> Result<VoucherOrderRow, StoreError> {
        self.conn_ref().execute(
            "UPDATE voucher_orders SET provider = ?1, provider_session_id = ?2, checkout_url = ?3
             WHERE order_ref = ?4",
            params![provider.trim(), session_id.trim(), checkout_url.trim(), order_ref.trim()],
        )?;
        self.get_voucher_order_by_ref(order_ref)?
            .ok_or_else(|| StoreError::NotFound(format!("voucher order {order_ref}")))
    }

    pub fn get_voucher_order_by_ref(&self, order_ref: &str) -> Result<Option<VoucherOrderRow>, StoreError> {
        self.conn_ref()
            .query_row(
                &format!("SELECT {ORDER_COLS} FROM voucher_orders WHERE order_ref = ?1"),
                params![order_ref.trim()],
                map_voucher_order_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn find_voucher_order_ref_by_stripe_ids(
        &self,
        company_id: CompanyId,
        pi_ref: Option<&str>,
        ch_ref: Option<&str>,
        ref_hint: Option<&str>,
    ) -> Result<Option<String>, StoreError> {
        let cid_i = to_i64(company_id)?;
        for cand in [pi_ref, ch_ref, ref_hint].into_iter().flatten() {
            let t = cand.trim();
            if t.is_empty() { continue; }
            let hit: Option<String> = self.conn_ref().query_row(
                "SELECT order_ref FROM voucher_orders
                 WHERE company_id = ?1
                   AND (stripe_payment_intent_id = ?2 OR stripe_charge_id = ?2 OR provider_session_id = ?2 OR order_ref = ?2)
                 ORDER BY id DESC LIMIT 1",
                params![cid_i, t], |r| r.get(0),
            ).optional()?;
            if hit.is_some() { return Ok(hit); }
        }
        Ok(None)
    }

    pub fn list_voucher_orders(&self, company_id: CompanyId) -> Result<Vec<VoucherOrderRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(&format!(
            "SELECT {ORDER_COLS} FROM voucher_orders WHERE company_id = ?1 ORDER BY id DESC LIMIT 100"
        ))?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], map_voucher_order_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

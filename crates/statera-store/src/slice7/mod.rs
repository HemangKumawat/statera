//! Slice S7 Persistence: First-Party 18-Field Attribution Vault, Trigger Links,
//! 6-Channel Unified Omnichannel Inbox (`Email`, `SMS`, `Call`, `WhatsApp`, `FB`, `GMB`),
//! Meta Lead Ads Instant Form & `GBP` Review Webhooks, Post-Quantum (`ML-DSA-65`) Signed
//! DSGVO-Gated Server-Side Conversions Outbox (`Meta CAPI` / Google Offline / `GA4`),
//! and Real Posted-Cash ROAS.

mod attribution;
mod capi_roas;
mod inbox;

use rusqlite::{OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use statera_core::attribution::{AdDestination, AttributionTouch, CapiDecision, SixChannel};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttributionRecordRow {
    pub contact_id: u64,
    pub company_id: CompanyId,
    pub first_touch: AttributionTouch,
    pub last_touch: AttributionTouch,
    pub touch_count: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerLinkRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub slug: String,
    pub name: String,
    pub target_url: String,
    pub click_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxMessageRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub channel: SixChannel,
    pub direction: String,
    pub message_type: String,
    pub body: String,
    pub external_ref: String,
    pub created_at: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body_html: String,
    #[serde(default)]
    pub has_html: bool,
    #[serde(default)]
    pub cc_addresses: String,
    #[serde(default)]
    pub in_reply_to: String,
    #[serde(default)]
    pub thread_key: String,
    #[serde(default)]
    pub imap_folder: String,
    #[serde(default)]
    pub inline_cids: Vec<String>,
}

/// Optional rich email metadata persisted alongside an inbound message (`Phase 29`).
#[derive(Debug, Clone, Default)]
pub struct InboundEmailMeta {
    pub subject: String,
    pub body_html: String,
    pub cc_addresses: String,
    pub in_reply_to: String,
    pub imap_folder: String,
    pub spam_headers_flagged: bool,
    pub own_mailbox_email: String,
}

/// Optional rich email headers for outbound `Reply` / `Reply All` / `Forward`.
#[derive(Debug, Clone, Default)]
pub struct OutboundReplyMeta {
    pub subject: String,
    pub cc_addresses: String,
    pub in_reply_to: String,
    pub thread_key: String,
    pub is_forward: bool,
    pub is_safe_draft: bool,
    pub forward_to_override: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxReplyResult {
    pub sent: bool,
    pub reason: String,
    pub message_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapiDispatchRequest {
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub destination: AdDestination,
    pub event_name: String,
    pub event_id: String,
    pub source_doc: String,
    pub requires_posted_revenue: bool,
    pub source_posted: bool,
    pub revenue_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapiOutboxRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub destination: AdDestination,
    pub event_name: String,
    pub event_id: String,
    pub source_doc: String,
    pub revenue_minor: MinorUnits,
    pub email_sha256: String,
    pub phone_sha256: String,
    pub click_id: String,
    pub decision: CapiDecision,
    pub ml_dsa_sig_prefix: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaLeadFormPayload {
    pub lead_id: String,
    pub full_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub campaign_name: String,
    #[serde(default)]
    pub campaign_id: String,
    #[serde(default)]
    pub fbclid: String,
    #[serde(default)]
    pub estimated_value_minor: MinorUnits,
    #[serde(default)]
    pub tracking_consent_granted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetaLeadIngestResult {
    pub contact_id: u64,
    pub opportunity_id: u64,
    pub inbox_message_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashRoasSummary {
    pub posted_orders_revenue_minor: u64,
    pub posted_pos_revenue_minor: u64,
    pub total_posted_revenue_minor: u64,
    pub total_ad_spend_minor: u64,
    pub cash_roas_bps: u64,
    pub capi_admitted_count: u64,
    pub capi_blocked_count: u64,
}

impl StateraDb {
    /// Unified schema is applied once on `StateraDb::open`; retained as a compatibility no-op.
    pub const fn ensure_slice7_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

impl StateraDb {
    /// Indexed O(1) lookup for a single inbox message WITH full `body_html` and `inline_cids`.
    pub fn get_inbox_message(
        &self,
        company_id: CompanyId,
        message_id: u64,
    ) -> Result<Option<InboxMessageRow>, StoreError> {
        let (cid, mid) = (to_i64(company_id)?, to_i64(message_id)?);
        let row = self
            .conn_ref()
            .query_row(
                "SELECT id, contact_id, channel, direction, message_type, body, external_ref, created_at,
                        COALESCE(subject, ''), COALESCE(body_html, ''), COALESCE(cc_addresses, ''),
                        COALESCE(in_reply_to, ''), COALESCE(thread_key, ''), COALESCE(imap_folder, 'INBOX')
                 FROM crm_inbox_messages WHERE company_id = ?1 AND id = ?2",
                params![cid, mid],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?, r.get::<_, String>(10)?, r.get::<_, String>(11)?,
                        r.get::<_, String>(12)?, r.get::<_, String>(13)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, ct, ch, dir, mtype, body, eref, created_at, subject, body_html, cc_addresses, in_reply_to, thread_key, imap_folder)) = row else {
            return Ok(None);
        };
        let mut mstmt = self.conn_ref().prepare(
            "SELECT content_id FROM crm_inbox_inline_media WHERE company_id = ?1 AND message_id = ?2",
        )?;
        let inline_cids: Vec<String> = mstmt
            .query_map(params![cid, id], |r| r.get::<_, String>(0))?
            .flatten()
            .collect();
        Ok(Some(InboxMessageRow {
            id: to_u64(id)?, company_id, contact_id: to_u64(ct)?, channel: SixChannel::parse(&ch),
            direction: dir, message_type: mtype, body, external_ref: eref, created_at,
            has_html: !body_html.trim().is_empty(), subject, body_html, cc_addresses,
            in_reply_to, thread_key, imap_folder, inline_cids,
        }))
    }

    /// Backfills `body_html` / `subject` / `cc` / `in_reply_to` onto an existing legacy inbox row
    /// when IMAP re-syncs a message ingested before `v0.11.0`, returning its `message_id` if updated.
    pub fn backfill_inbox_email_html(
        &mut self,
        company_id: CompanyId,
        external_ref: &str,
        subject: &str,
        body_html: &str,
        cc_addresses: &str,
        in_reply_to: &str,
    ) -> Result<Option<u64>, StoreError> {
        let eref = external_ref.trim();
        if eref.is_empty() || body_html.trim().is_empty() { return Ok(None); }
        let cid = to_i64(company_id)?;
        let hit: Option<(i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT id, COALESCE(body_html, '') FROM crm_inbox_messages
                 WHERE company_id = ?1 AND external_ref = ?2 LIMIT 1",
                params![cid, eref],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((id, existing_html)) = hit else { return Ok(None) };
        if !existing_html.trim().is_empty() { return Ok(None); }
        self.conn_ref().execute(
            "UPDATE crm_inbox_messages
             SET body_html = ?3,
                 subject = CASE WHEN subject = '' THEN ?4 ELSE subject END,
                 cc_addresses = CASE WHEN cc_addresses = '' THEN ?5 ELSE cc_addresses END,
                 in_reply_to = CASE WHEN in_reply_to = '' THEN ?6 ELSE in_reply_to END
             WHERE company_id = ?1 AND id = ?2",
            params![cid, id, body_html, subject.trim(), cc_addresses.trim(), in_reply_to.trim()],
        )?;
        Ok(Some(to_u64(id)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::growth::{Channel, ConsentBasis, DndStatus};

    #[test]
    fn slice7_attribution_capi_pqc_inbox_trigger_links_and_cash_roas() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Stark Pilot GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        let ing = db
            .ingest_meta_lead_form(
                1,
                &MetaLeadFormPayload {
                    lead_id: "meta_lead_001".to_owned(),
                    full_name: "Elena Muster".to_owned(),
                    email: "elena.muster@example.de".to_owned(),
                    phone: "+49 151 9999 0001".to_owned(),
                    campaign_name: "Summer Weddings Berlin".to_owned(),
                    campaign_id: "cmp_9981".to_owned(),
                    fbclid: "IwAR_test_fbclid_123".to_owned(),
                    estimated_value_minor: 900_000,
                    tracking_consent_granted: false,
                },
            )
            .expect("meta lead ingest");

        let rec2 = db
            .record_attribution_touch(
                1,
                ing.contact_id,
                &AttributionTouch {
                    utm_source: "google".to_owned(),
                    gclid: "Cj0KCQ_test_gclid".to_owned(),
                    ..AttributionTouch::default()
                },
            )
            .expect("second touch");
        assert_eq!(rec2.first_touch.utm_source, "facebook");
        assert_eq!(rec2.first_touch.fbclid, "IwAR_test_fbclid_123");
        assert_eq!(rec2.last_touch.utm_source, "google");
        assert_eq!(rec2.touch_count, 2);

        let denied = db
            .queue_capi_conversion(&CapiDispatchRequest {
                company_id: 1,
                contact_id: ing.contact_id,
                destination: AdDestination::MetaCapi,
                event_name: "Purchase".to_owned(),
                event_id: "evt_inv_100".to_owned(),
                source_doc: "INV-2026-100".to_owned(),
                requires_posted_revenue: true,
                source_posted: true,
                revenue_minor: 900_000,
            })
            .expect("capi deny");
        assert_eq!(denied.decision, CapiDecision::DenyNoConsent);
        assert_eq!(denied.email_sha256.len(), 64);
        assert_eq!(denied.phone_sha256.len(), 64);

        db.record_crm_consent(
            ing.contact_id,
            Channel::Email,
            ConsentBasis::Consent,
            true,
            "cookie_banner_accept",
        )
        .expect("grant consent");
        let admitted = db
            .queue_capi_conversion(&CapiDispatchRequest {
                company_id: 1,
                contact_id: ing.contact_id,
                destination: AdDestination::MetaCapi,
                event_name: "Purchase".to_owned(),
                event_id: "evt_inv_100".to_owned(),
                source_doc: "INV-2026-100".to_owned(),
                requires_posted_revenue: true,
                source_posted: true,
                revenue_minor: 900_000,
            })
            .expect("capi admit");
        assert_eq!(admitted.decision, CapiDecision::Admitted);
        assert_eq!(admitted.ml_dsa_sig_prefix.len(), 24);
        assert_eq!(admitted.click_id, "IwAR_test_fbclid_123");

        let dup = db
            .queue_capi_conversion(&CapiDispatchRequest {
                company_id: 1,
                contact_id: ing.contact_id,
                destination: AdDestination::MetaCapi,
                event_name: "Purchase".to_owned(),
                event_id: "evt_inv_100".to_owned(),
                source_doc: "INV-2026-100".to_owned(),
                requires_posted_revenue: true,
                source_posted: true,
                revenue_minor: 900_000,
            })
            .expect("capi dup");
        assert_eq!(dup.decision, CapiDecision::DuplicateNoop);

        let rev_msg = db
            .ingest_gbp_review(1, "Max Gast", 5, "Best lakefront dinner in Berlin!", "gbp_rev_77")
            .expect("gbp review");
        let rep_ok = db
            .send_inbox_reply(1, rev_msg.contact_id, SixChannel::Gmb, "review_reply", "Vielen Dank!")
            .expect("reply ok");
        assert!(rep_ok.sent);
        db.set_extended_channel_dnd(rev_msg.contact_id, DndStatus::Inactive, DndStatus::Active)
            .expect("set gmb dnd");
        let rep_blocked = db
            .send_inbox_reply(1, rev_msg.contact_id, SixChannel::Gmb, "review_reply", "Second msg")
            .expect("reply blocked");
        assert!(!rep_blocked.sent);

        let tl = db
            .create_trigger_link(1, "brochure", "Wedding Brochure", "https://example.de/brochure")
            .expect("link");
        assert_eq!(tl.click_count, 0);
        let tl2 = db
            .record_trigger_link_click(
                1,
                "brochure",
                Some(ing.contact_id),
                &AttributionTouch {
                    utm_source: "newsletter".to_owned(),
                    ..AttributionTouch::default()
                },
            )
            .expect("click");
        assert_eq!(tl2.click_count, 1);

        let _ = db
            .record_ad_spend(1, "meta", "Summer Weddings Berlin", 100_000, "2026-12")
            .expect("ad spend");
        let roas = db.compute_cash_roas_summary(1).expect("roas");
        assert_eq!(roas.total_ad_spend_minor, 100_000);
        assert_eq!(roas.capi_admitted_count, 1);
        assert_eq!(roas.capi_blocked_count, 2);

        let verify = db.verify_all().expect("verify");
        assert!(verify.ok, "issues: {:?}", verify.issues);
    }
}

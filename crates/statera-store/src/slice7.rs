//! Slice S7 Persistence: First-Party 18-Field Attribution Vault, Trigger Links,
//! 6-Channel Unified Omnichannel Inbox (`Email`, `SMS`, `Call`, `WhatsApp`, `FB`, `GMB`),
//! Meta Lead Ads Instant Form & `GBP` Review Webhooks, Post-Quantum (`ML-DSA-65`) Signed
//! DSGVO-Gated Server-Side Conversions Outbox (`Meta CAPI` / Google Offline / `GA4`),
//! and Real Posted-Cash ROAS.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::attribution::{
    AdDestination, AttributionTouch, CapiDecision, CapiInput, SixChannel, apply_touch,
    can_send_inbox_reply, compute_roas_bps, evaluate_capi_dispatch,
};
use statera_core::growth::{ConsentBasis, DndStatus};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::{hash_pii_email_sha256, hash_pii_phone_e164_sha256, sign_detached};

use crate::db::{StateraDb, StoreError};
use crate::slice6::NewOpportunity;

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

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
    pub fn ensure_slice7_tables(&self) -> Result<(), StoreError> {
        self.ensure_slice6_tables()?;
        self.conn_ref().execute_batch(
            "CREATE TABLE IF NOT EXISTS crm_attribution (
                contact_id INTEGER PRIMARY KEY REFERENCES crm_contacts(id),
                company_id INTEGER NOT NULL,
                first_touch_json TEXT NOT NULL,
                last_touch_json TEXT NOT NULL,
                touch_count INTEGER NOT NULL DEFAULT 1,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_channel_dnd_ext (
                contact_id INTEGER PRIMARY KEY REFERENCES crm_contacts(id),
                fb_dnd TEXT NOT NULL DEFAULT 'inactive',
                gmb_dnd TEXT NOT NULL DEFAULT 'inactive'
            );
            CREATE TABLE IF NOT EXISTS crm_trigger_links (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                slug TEXT NOT NULL,
                name TEXT NOT NULL,
                target_url TEXT NOT NULL,
                click_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                UNIQUE(company_id, slug)
            );
            CREATE TABLE IF NOT EXISTS crm_link_clicks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                link_id INTEGER NOT NULL REFERENCES crm_trigger_links(id),
                contact_id INTEGER,
                attribution_json TEXT NOT NULL,
                clicked_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_inbox_messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                contact_id INTEGER NOT NULL REFERENCES crm_contacts(id),
                channel TEXT NOT NULL,
                direction TEXT NOT NULL CHECK (direction IN ('inbound', 'outbound')),
                message_type TEXT NOT NULL,
                body TEXT NOT NULL,
                external_ref TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_capi_outbox (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                contact_id INTEGER NOT NULL REFERENCES crm_contacts(id),
                destination TEXT NOT NULL,
                event_name TEXT NOT NULL,
                event_id TEXT NOT NULL,
                source_doc TEXT NOT NULL,
                revenue_minor INTEGER NOT NULL CHECK (revenue_minor >= 0),
                email_sha256 TEXT NOT NULL DEFAULT '',
                phone_sha256 TEXT NOT NULL DEFAULT '',
                click_id TEXT NOT NULL DEFAULT '',
                decision TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                ml_dsa_sig_hex TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS crm_ad_spend (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                platform TEXT NOT NULL,
                campaign TEXT NOT NULL,
                spend_minor INTEGER NOT NULL CHECK (spend_minor >= 0),
                period_ym TEXT NOT NULL,
                recorded_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    /// Record a first-party attribution touch (`first_touch` is write-once immutable; `last_touch` always updates).
    pub fn record_attribution_touch(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        touch: &AttributionTouch,
    ) -> Result<AttributionRecordRow, StoreError> {
        self.ensure_slice7_tables()?;
        let _ = self.get_crm_contact(contact_id)?;
        let existing: Option<(String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT first_touch_json, touch_count FROM crm_attribution WHERE contact_id = ?1",
                params![to_i64(contact_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        let existing_first = existing
            .as_ref()
            .and_then(|(raw, _)| serde_json::from_str::<AttributionTouch>(raw).ok());
        let (first_touch, last_touch) = apply_touch(existing_first, touch.clone());
        let next_count = existing
            .map_or(1_u64, |(_, cnt)| to_u64(cnt).unwrap_or(0).saturating_add(1));

        let first_json = serde_json::to_string(&first_touch)?;
        let last_json = serde_json::to_string(&last_touch)?;
        let now = Utc::now().to_rfc3339();

        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_attribution (contact_id, company_id, first_touch_json, last_touch_json, touch_count, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(contact_id) DO UPDATE SET
               last_touch_json = excluded.last_touch_json,
               touch_count = excluded.touch_count,
               updated_at = excluded.updated_at",
            params![
                to_i64(contact_id)?,
                to_i64(company_id)?,
                first_json,
                last_json,
                to_i64(next_count)?,
                now
            ],
        )?;
        let audit = format!(
            "crm.attribution.touch|contact={contact_id}|touches={next_count}|utm={}",
            last_touch.utm_source
        );
        Self::append_audit_event_tx(&tx, "crm.attribution.touch", audit.as_bytes())?;
        tx.commit()?;

        Ok(AttributionRecordRow {
            contact_id,
            company_id,
            first_touch,
            last_touch,
            touch_count: next_count,
            updated_at: now,
        })
    }

    pub fn get_attribution(&self, contact_id: u64) -> Result<Option<AttributionRecordRow>, StoreError> {
        self.ensure_slice7_tables()?;
        let row: Option<(i64, String, String, i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, first_touch_json, last_touch_json, touch_count, updated_at
                 FROM crm_attribution WHERE contact_id = ?1",
                params![to_i64(contact_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        match row {
            None => Ok(None),
            Some((cid, ft_raw, lt_raw, cnt, upd)) => Ok(Some(AttributionRecordRow {
                contact_id,
                company_id: to_u64(cid)?,
                first_touch: serde_json::from_str(&ft_raw)?,
                last_touch: serde_json::from_str(&lt_raw)?,
                touch_count: to_u64(cnt)?,
                updated_at: upd,
            })),
        }
    }

    /// Set extended `FB` (Facebook/Instagram) and `GMB` (Google Business Profile) DND channels.
    pub fn set_extended_channel_dnd(
        &mut self,
        contact_id: u64,
        fb_dnd: DndStatus,
        gmb_dnd: DndStatus,
    ) -> Result<(), StoreError> {
        self.ensure_slice7_tables()?;
        let _ = self.get_crm_contact(contact_id)?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_channel_dnd_ext (contact_id, fb_dnd, gmb_dnd)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(contact_id) DO UPDATE SET fb_dnd = excluded.fb_dnd, gmb_dnd = excluded.gmb_dnd",
            params![to_i64(contact_id)?, fb_dnd.as_str(), gmb_dnd.as_str()],
        )?;
        let audit = format!(
            "crm.dnd.ext|contact={contact_id}|fb={}|gmb={}",
            fb_dnd.as_str(),
            gmb_dnd.as_str()
        );
        Self::append_audit_event_tx(&tx, "crm.dnd.ext", audit.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_six_channel_dnd(
        &self,
        contact_id: u64,
        channel: SixChannel,
    ) -> Result<(bool, DndStatus), StoreError> {
        self.ensure_slice7_tables()?;
        let contact = self.get_crm_contact(contact_id)?;
        let ch_dnd = match channel {
            SixChannel::Email => contact.email_dnd,
            SixChannel::Sms | SixChannel::Call => contact.sms_dnd,
            SixChannel::Whatsapp => contact.whatsapp_dnd,
            SixChannel::Fb | SixChannel::Gmb => {
                let ext: Option<(String, String)> = self
                    .conn_ref()
                    .query_row(
                        "SELECT fb_dnd, gmb_dnd FROM crm_channel_dnd_ext WHERE contact_id = ?1",
                        params![to_i64(contact_id)?],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                match (channel, ext) {
                    (SixChannel::Fb, Some((fb, _))) => DndStatus::parse(&fb),
                    (SixChannel::Gmb, Some((_, gmb))) => DndStatus::parse(&gmb),
                    _ => DndStatus::Inactive,
                }
            }
        };
        Ok((contact.global_dnd, ch_dnd))
    }

    /// Create or update a tracked Trigger Link (`/r/{slug}`).
    pub fn create_trigger_link(
        &mut self,
        company_id: CompanyId,
        slug: &str,
        name: &str,
        target_url: &str,
    ) -> Result<TriggerLinkRow, StoreError> {
        self.ensure_slice7_tables()?;
        let clean_slug = slug.trim().to_ascii_lowercase();
        let clean_url = target_url.trim();
        if clean_slug.is_empty()
            || (!clean_url.starts_with("https://")
                && !clean_url.starts_with("http://")
                && !clean_url.starts_with('/'))
        {
            return Err(StoreError::Integrity(
                "trigger link needs non-empty slug and http(s):// or relative target_url".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_trigger_links (company_id, slug, name, target_url, click_count, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5)
             ON CONFLICT(company_id, slug) DO UPDATE SET name = excluded.name, target_url = excluded.target_url",
            params![to_i64(company_id)?, clean_slug, name.trim(), clean_url, now],
        )?;
        let audit = format!("crm.trigger_link.upsert|slug={clean_slug}");
        Self::append_audit_event_tx(&tx, "crm.trigger_link.upsert", audit.as_bytes())?;
        tx.commit()?;

        self.get_trigger_link_by_slug(company_id, &clean_slug)?
            .ok_or_else(|| StoreError::NotFound(format!("trigger link {clean_slug}")))
    }

    pub fn get_trigger_link_by_slug(
        &self,
        company_id: CompanyId,
        slug: &str,
    ) -> Result<Option<TriggerLinkRow>, StoreError> {
        self.ensure_slice7_tables()?;
        let row: Option<(i64, String, String, String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT id, slug, name, target_url, click_count
                 FROM crm_trigger_links WHERE company_id = ?1 AND slug = ?2",
                params![to_i64(company_id)?, slug.trim().to_ascii_lowercase()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        match row {
            None => Ok(None),
            Some((id, sl, name, url, clicks)) => Ok(Some(TriggerLinkRow {
                id: to_u64(id)?,
                company_id,
                slug: sl,
                name,
                target_url: url,
                click_count: to_u64(clicks)?,
            })),
        }
    }

    pub fn record_trigger_link_click(
        &mut self,
        company_id: CompanyId,
        slug: &str,
        contact_id: Option<u64>,
        touch: &AttributionTouch,
    ) -> Result<TriggerLinkRow, StoreError> {
        self.ensure_slice7_tables()?;
        let link = self
            .get_trigger_link_by_slug(company_id, slug)?
            .ok_or_else(|| StoreError::NotFound(format!("trigger link {slug}")))?;
        let now = Utc::now().to_rfc3339();
        let attr_json = serde_json::to_string(touch)?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE crm_trigger_links SET click_count = click_count + 1 WHERE id = ?1",
            params![to_i64(link.id)?],
        )?;
        tx.execute(
            "INSERT INTO crm_link_clicks (company_id, link_id, contact_id, attribution_json, clicked_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                to_i64(company_id)?,
                to_i64(link.id)?,
                contact_id.map(to_i64).transpose()?,
                attr_json,
                now
            ],
        )?;
        tx.commit()?;
        if let Some(cid) = contact_id {
            let _ = self.record_attribution_touch(company_id, cid, touch)?;
        }
        self.get_trigger_link_by_slug(company_id, slug)?
            .ok_or_else(|| StoreError::NotFound(format!("trigger link {slug}")))
    }

    pub fn list_trigger_links(&self, company_id: CompanyId) -> Result<Vec<TriggerLinkRow>, StoreError> {
        self.ensure_slice7_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, slug, name, target_url, click_count
             FROM crm_trigger_links WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, slug, name, target_url, clicks) = item?;
            out.push(TriggerLinkRow {
                id: to_u64(id)?,
                company_id,
                slug,
                name,
                target_url,
                click_count: to_u64(clicks)?,
            });
        }
        Ok(out)
    }

    /// Ingest an inbound omnichannel message (`Email`, `SMS`, `Call`, `WhatsApp`, `FB`/`IG`, `GMB`/`Review`).
    pub fn ingest_inbox_message(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
        external_ref: &str,
    ) -> Result<InboxMessageRow, StoreError> {
        self.ensure_slice7_tables()?;
        let _ = self.get_crm_contact(contact_id)?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_inbox_messages (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at)
             VALUES (?1, ?2, ?3, 'inbound', ?4, ?5, ?6, ?7)",
            params![
                to_i64(company_id)?,
                to_i64(contact_id)?,
                channel.as_str(),
                message_type.trim(),
                body.trim(),
                external_ref.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "crm.inbox.inbound|id={id}|contact={contact_id}|ch={}|type={}",
            channel.as_str(),
            message_type.trim()
        );
        Self::append_audit_event_tx(&tx, "crm.inbox.inbound", audit.as_bytes())?;
        tx.commit()?;
        Ok(InboxMessageRow {
            id,
            company_id,
            contact_id,
            channel,
            direction: "inbound".to_owned(),
            message_type: message_type.trim().to_owned(),
            body: body.trim().to_owned(),
            external_ref: external_ref.trim().to_owned(),
            created_at: now,
        })
    }

    /// Send an outbound omnichannel reply, strictly enforced by `AttributionAndCapi.lean` 6-channel DND.
    pub fn send_inbox_reply(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        channel: SixChannel,
        message_type: &str,
        body: &str,
    ) -> Result<InboxReplyResult, StoreError> {
        self.ensure_slice7_tables()?;
        let (global_dnd, ch_dnd) = self.get_six_channel_dnd(contact_id, channel)?;
        if !can_send_inbox_reply(global_dnd, ch_dnd) {
            return Ok(InboxReplyResult {
                sent: false,
                reason: format!("blocked_by_dnd(global={global_dnd},ch={})", ch_dnd.as_str()),
                message_id: None,
            });
        }
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_inbox_messages (company_id, contact_id, channel, direction, message_type, body, external_ref, created_at)
             VALUES (?1, ?2, ?3, 'outbound', ?4, ?5, '', ?6)",
            params![
                to_i64(company_id)?,
                to_i64(contact_id)?,
                channel.as_str(),
                message_type.trim(),
                body.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "crm.inbox.outbound|id={id}|contact={contact_id}|ch={}",
            channel.as_str()
        );
        Self::append_audit_event_tx(&tx, "crm.inbox.outbound", audit.as_bytes())?;
        tx.commit()?;
        Ok(InboxReplyResult {
            sent: true,
            reason: "sent".to_owned(),
            message_id: Some(id),
        })
    }

    pub fn list_inbox_messages(
        &self,
        company_id: CompanyId,
        limit: u64,
    ) -> Result<Vec<InboxMessageRow>, StoreError> {
        self.ensure_slice7_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, contact_id, channel, direction, message_type, body, external_ref, created_at
             FROM crm_inbox_messages WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(limit.max(1))?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, cid, ch, dir, mtype, body, eref, created_at) = item?;
            out.push(InboxMessageRow {
                id: to_u64(id)?,
                company_id,
                contact_id: to_u64(cid)?,
                channel: SixChannel::parse(&ch),
                direction: dir,
                message_type: mtype,
                body,
                external_ref: eref,
                created_at,
            });
        }
        Ok(out)
    }

    /// Zero-Zapier Meta Lead Ads Instant Form webhook ingestion -> Contact + First-Touch + Deal + Inbox.
    pub fn ingest_meta_lead_form(
        &mut self,
        company_id: CompanyId,
        lead: &MetaLeadFormPayload,
    ) -> Result<MetaLeadIngestResult, StoreError> {
        self.ensure_slice7_tables()?;
        let contact = self.upsert_crm_contact(
            company_id,
            &lead.full_name,
            &lead.email,
            &lead.phone,
            "meta_lead_ad",
            (!lead.lead_id.is_empty()).then_some(lead.lead_id.as_str()),
        )?;
        if lead.tracking_consent_granted {
            self.record_crm_consent(
                contact.id,
                statera_core::growth::Channel::Email,
                ConsentBasis::Consent,
                true,
                "meta_lead_form_opt_in",
            )?;
        }
        let touch = AttributionTouch {
            campaign: lead.campaign_name.clone(),
            utm_source: "facebook".to_owned(),
            utm_medium: "lead_ad".to_owned(),
            campaign_id: lead.campaign_id.clone(),
            fbclid: lead.fbclid.clone(),
            ..AttributionTouch::default()
        };
        let _ = self.record_attribution_touch(company_id, contact.id, &touch)?;
        let opp_title = if lead.campaign_name.trim().is_empty() {
            format!("Meta Lead: {}", lead.full_name)
        } else {
            format!("{} — {}", lead.campaign_name.trim(), lead.full_name)
        };
        let opp = self.create_crm_opportunity(&NewOpportunity {
            company_id,
            contact_id: contact.id,
            pipeline_name: "Marketing Pipeline",
            stage_name: "New Lead",
            title: &opp_title,
            monetary_value_minor: lead.estimated_value_minor,
            vendor_id: (!lead.lead_id.is_empty()).then_some(lead.lead_id.as_str()),
        })?;
        let msg = self.ingest_inbox_message(
            company_id,
            contact.id,
            SixChannel::Fb,
            "meta_lead_form",
            &format!("Submitted Meta Lead Ad ({})", lead.campaign_name),
            &lead.lead_id,
        )?;
        Ok(MetaLeadIngestResult {
            contact_id: contact.id,
            opportunity_id: opp.id,
            inbox_message_id: msg.id,
        })
    }

    /// Ingest a Google Business Profile (`GBP`) review directly into the unified inbox.
    pub fn ingest_gbp_review(
        &mut self,
        company_id: CompanyId,
        reviewer_name: &str,
        rating: u8,
        review_text: &str,
        external_ref: &str,
    ) -> Result<InboxMessageRow, StoreError> {
        self.ensure_slice7_tables()?;
        let synthetic_email = format!(
            "gbp.{}@reviews.local",
            external_ref
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(24)
                .collect::<String>()
        );
        let contact = self.upsert_crm_contact(
            company_id,
            reviewer_name,
            &synthetic_email,
            "",
            "google_business_profile",
            (!external_ref.is_empty()).then_some(external_ref),
        )?;
        let body = format!("[{}/5 ★] {}", rating.min(5), review_text.trim());
        self.ingest_inbox_message(
            company_id,
            contact.id,
            SixChannel::Gmb,
            "gbp_review",
            &body,
            external_ref,
        )
    }

    /// Evaluate and enqueue a Post-Quantum (`ML-DSA-65`) signed, DSGVO-gated server-side
    /// conversion (`Meta CAPI` / Google Offline Conversions / `GA4`).
    pub fn queue_capi_conversion(
        &mut self,
        req: &CapiDispatchRequest,
    ) -> Result<CapiOutboxRow, StoreError> {
        self.ensure_slice7_tables()?;
        let contact = self.get_crm_contact(req.contact_id)?;

        // Check explicit DSGVO ConsentBasis::Consent (granted == 1) on the contact.
        let consent_count: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_consent
             WHERE contact_id = ?1 AND basis = 'consent' AND granted = 1",
            params![to_i64(req.contact_id)?],
            |r| r.get(0),
        )?;
        let has_tracking_consent = consent_count > 0;

        // Check event_id deduplication per (company_id, destination, event_id).
        let seen_count: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_capi_outbox
             WHERE company_id = ?1 AND destination = ?2 AND event_id = ?3 AND decision = 'admitted'",
            params![
                to_i64(req.company_id)?,
                req.destination.as_str(),
                req.event_id.trim()
            ],
            |r| r.get(0),
        )?;
        let event_id_seen = seen_count > 0;

        // Compute FIPS SHA-256 PII hashes (raw email/phone NEVER enters payload_json!).
        let email_sha256 = hash_pii_email_sha256(&contact.email_lower);
        let phone_sha256 = hash_pii_phone_e164_sha256(&contact.phone_e164);
        let pii_hashed = !email_sha256.is_empty() || !phone_sha256.is_empty();

        // Pull best click ID from first/last touch attribution vault.
        let click_id = self
            .get_attribution(req.contact_id)?
            .map(|a| {
                let first_cid = a.first_touch.primary_click_id();
                if first_cid.is_empty() {
                    a.last_touch.primary_click_id()
                } else {
                    first_cid
                }
            })
            .unwrap_or_default();

        // Construct strictly hashed outbound conversion payload & sign with ML-DSA-65!
        let payload_obj = serde_json::json!({
            "destination": req.destination.as_str(),
            "event_name": req.event_name,
            "event_id": req.event_id,
            "source_doc": req.source_doc,
            "value_minor": req.revenue_minor,
            "currency": "EUR",
            "user_data": {
                "em": email_sha256,
                "ph": phone_sha256,
                "click_id": click_id
            }
        });
        let payload_json = serde_json::to_string(&payload_obj)?;
        let kp = self.active_audit_keypair()?;
        let sig_hex = sign_detached(&kp, payload_json.as_bytes())?;
        let pqc_signed = !sig_hex.is_empty();

        let decision = evaluate_capi_dispatch(CapiInput {
            has_tracking_consent,
            global_dnd: contact.global_dnd,
            pii_hashed,
            event_id_seen,
            requires_posted_revenue: req.requires_posted_revenue,
            source_posted: req.source_posted,
            revenue_minor: req.revenue_minor,
            pqc_signed,
        });

        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_capi_outbox (
                company_id, contact_id, destination, event_name, event_id, source_doc,
                revenue_minor, email_sha256, phone_sha256, click_id, decision,
                payload_json, ml_dsa_sig_hex, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                to_i64(req.company_id)?,
                to_i64(req.contact_id)?,
                req.destination.as_str(),
                req.event_name.trim(),
                req.event_id.trim(),
                req.source_doc.trim(),
                to_i64(req.revenue_minor)?,
                email_sha256,
                phone_sha256,
                click_id,
                decision.as_str(),
                payload_json,
                sig_hex,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "crm.capi.outbox|id={id}|dest={}|event_id={}|decision={}",
            req.destination.as_str(),
            req.event_id.trim(),
            decision.as_str()
        );
        Self::append_audit_event_tx(&tx, "crm.capi.outbox", audit.as_bytes())?;
        tx.commit()?;

        Ok(CapiOutboxRow {
            id,
            company_id: req.company_id,
            contact_id: req.contact_id,
            destination: req.destination,
            event_name: req.event_name.trim().to_owned(),
            event_id: req.event_id.trim().to_owned(),
            source_doc: req.source_doc.trim().to_owned(),
            revenue_minor: req.revenue_minor,
            email_sha256,
            phone_sha256,
            click_id,
            decision,
            ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(),
            created_at: now,
        })
    }

    pub fn list_capi_outbox(
        &self,
        company_id: CompanyId,
        limit: u64,
    ) -> Result<Vec<CapiOutboxRow>, StoreError> {
        self.ensure_slice7_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, contact_id, destination, event_name, event_id, source_doc,
                    revenue_minor, email_sha256, phone_sha256, click_id, decision,
                    ml_dsa_sig_hex, created_at
             FROM crm_capi_outbox WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(limit.max(1))?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                cid,
                dest,
                ev_name,
                ev_id,
                src_doc,
                rev,
                em_h,
                ph_h,
                click_token,
                dec_s,
                sig,
                created_at,
            ) = item?;
            let decision = match dec_s.as_str() {
                "admitted" => CapiDecision::Admitted,
                "deny_global_dnd" => CapiDecision::DenyGlobalDnd,
                "deny_unhashed_pii" => CapiDecision::DenyUnHashedPii,
                "deny_unverified_revenue" => CapiDecision::DenyUnverifiedRevenue,
                "deny_unsigned_pqc" => CapiDecision::DenyUnsignedPqc,
                "duplicate_noop" => CapiDecision::DuplicateNoop,
                _ => CapiDecision::DenyNoConsent,
            };
            out.push(CapiOutboxRow {
                id: to_u64(id)?,
                company_id,
                contact_id: to_u64(cid)?,
                destination: AdDestination::parse(&dest),
                event_name: ev_name,
                event_id: ev_id,
                source_doc: src_doc,
                revenue_minor: to_u64(rev)?,
                email_sha256: em_h,
                phone_sha256: ph_h,
                click_id: click_token,
                decision,
                ml_dsa_sig_prefix: sig.chars().take(24).collect(),
                created_at,
            });
        }
        Ok(out)
    }

    pub fn record_ad_spend(
        &mut self,
        company_id: CompanyId,
        platform: &str,
        campaign: &str,
        spend_minor: MinorUnits,
        period_ym: &str,
    ) -> Result<u64, StoreError> {
        self.ensure_slice7_tables()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_ad_spend (company_id, platform, campaign, spend_minor, period_ym, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                platform.trim(),
                campaign.trim(),
                to_i64(spend_minor)?,
                period_ym.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("crm.ad_spend|id={id}|platform={}|minor={spend_minor}", platform.trim());
        Self::append_audit_event_tx(&tx, "crm.ad_spend", audit.as_bytes())?;
        tx.commit()?;
        Ok(id)
    }

    /// Compute true Posted-Cash ROAS by joining real invoiced Sales Orders + POS/TSE register sales against Ad Spend.
    pub fn compute_cash_roas_summary(
        &self,
        company_id: CompanyId,
    ) -> Result<CashRoasSummary, StoreError> {
        self.ensure_slice7_tables()?;
        let orders = self.list_sales_orders(company_id).unwrap_or_default();
        let posted_orders_revenue_minor: u64 = orders
            .iter()
            .filter(|o| o.invoiced)
            .map(|o| o.gross_total_minor)
            .fold(0_u64, u64::saturating_add);
        let pos_sessions = self.list_pos_sessions(company_id).unwrap_or_default();
        let posted_pos_revenue_minor: u64 = pos_sessions
            .iter()
            .map(|p| p.cash_sales_minor.saturating_add(p.card_sales_minor))
            .fold(0_u64, u64::saturating_add);
        let total_posted_revenue_minor =
            posted_orders_revenue_minor.saturating_add(posted_pos_revenue_minor);

        let total_ad_spend_i64: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(spend_minor), 0) FROM crm_ad_spend WHERE company_id = ?1",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let total_ad_spend_minor = to_u64(total_ad_spend_i64)?;
        let cash_roas_bps = compute_roas_bps(total_posted_revenue_minor, total_ad_spend_minor);

        let capi_admitted_i64: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_capi_outbox WHERE company_id = ?1 AND decision = 'admitted'",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let capi_blocked_i64: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_capi_outbox WHERE company_id = ?1 AND decision != 'admitted'",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;

        Ok(CashRoasSummary {
            posted_orders_revenue_minor,
            posted_pos_revenue_minor,
            total_posted_revenue_minor,
            total_ad_spend_minor,
            cash_roas_bps,
            capi_admitted_count: to_u64(capi_admitted_i64)?,
            capi_blocked_count: to_u64(capi_blocked_i64)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::growth::Channel;

    #[test]
    fn slice7_attribution_capi_pqc_inbox_trigger_links_and_cash_roas() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Stark Pilot GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        // 1. Meta Lead Form webhook ingestion (zero Zapier) -> Contact + immutable First-Touch + Deal + Inbox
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

        // 2. Subsequent touch updates ONLY last_touch; first_touch stays immutable!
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

        // 3. CAPI MUST deny without explicit DSGVO consent!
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

        // 4. Grant explicit DSGVO Consent -> CAPI admitted with ML-DSA-65 sig, and retry is DuplicateNoop!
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

        // 5. 6-Channel Inbox + GBP Review + FB/GMB DND enforcement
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

        // 6. Trigger Links + Click Tracking + Cash ROAS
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

        // 7. Full ML-DSA-65 cryptographic audit chain proof MUST hold!
        let verify = db.verify_all().expect("verify");
        assert!(verify.ok, "issues: {:?}", verify.issues);
    }
}

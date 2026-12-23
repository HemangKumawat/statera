//! Attribution touch vault, 6-channel DND lookup, and tracked trigger links.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::attribution::{AttributionTouch, SixChannel, apply_touch};
use statera_core::growth::DndStatus;
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice7::{AttributionRecordRow, TriggerLinkRow};

impl StateraDb {
    /// Record a first-party attribution touch (`first_touch` is write-once immutable; `last_touch` always updates).
    pub fn record_attribution_touch(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        touch: &AttributionTouch,
    ) -> Result<AttributionRecordRow, StoreError> {
        let contact = self.get_crm_contact(contact_id)?;
        if contact.company_id != company_id {
            return Err(StoreError::NotFound(format!("contact {contact_id}")));
        }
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
        let signer = self.audit_signer()?;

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
        signer.append_tx_company(&tx, company_id, "crm.attribution.touch", audit.as_bytes())?;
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
        let c = self.get_crm_contact(contact_id)?;
        let signer = self.audit_signer()?;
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
        signer.append_tx_company(&tx, c.company_id, "crm.dnd.ext", audit.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_six_channel_dnd(
        &self,
        contact_id: u64,
        channel: SixChannel,
    ) -> Result<(bool, DndStatus), StoreError> {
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
        let clean_slug = slug.trim().to_ascii_lowercase();
        let clean_url = target_url.trim();
        if clean_slug.is_empty()
            || clean_url.starts_with("//")
            || (!clean_url.starts_with("https://")
                && !clean_url.starts_with("http://")
                && !clean_url.starts_with('/'))
        {
            return Err(StoreError::Integrity(
                "trigger link needs non-empty slug and http(s):// or relative target_url".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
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
        signer.append_tx_company(&tx, company_id, "crm.trigger_link.upsert", audit.as_bytes())?;
        tx.commit()?;

        self.get_trigger_link_by_slug(company_id, &clean_slug)?
            .ok_or_else(|| StoreError::NotFound(format!("trigger link {clean_slug}")))
    }

    pub fn get_trigger_link_by_slug(
        &self,
        company_id: CompanyId,
        slug: &str,
    ) -> Result<Option<TriggerLinkRow>, StoreError> {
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
}

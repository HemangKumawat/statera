//! CRM Contacts, EU DSGVO Consent ledger (`crm_consent`), per-channel DND, and lossless merge.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::growth::{Channel, ConsentBasis, DndStatus, merge_dnd};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::CrmContactRow;

impl StateraDb {
    pub fn upsert_crm_contact(
        &mut self,
        company_id: CompanyId,
        name: &str,
        email: &str,
        phone_e164: &str,
        source_utm: &str,
        vendor_id: Option<&str>,
    ) -> Result<CrmContactRow, StoreError> {
        let email_lower = email.trim().to_ascii_lowercase();
        let phone = phone_e164.trim();

        let existing_id: Option<i64> = if !email_lower.is_empty() {
            self.conn_ref()
                .query_row(
                    "SELECT id FROM crm_contacts WHERE company_id = ?1 AND email_lower = ?2 LIMIT 1",
                    params![to_i64(company_id)?, email_lower],
                    |r| r.get(0),
                )
                .optional()?
        } else if !phone.is_empty() {
            self.conn_ref()
                .query_row(
                    "SELECT id FROM crm_contacts WHERE company_id = ?1 AND phone_e164 = ?2 LIMIT 1",
                    params![to_i64(company_id)?, phone],
                    |r| r.get(0),
                )
                .optional()?
        } else {
            None
        };

        if let Some(eid) = existing_id {
            self.conn_ref().execute(
                "UPDATE crm_contacts SET name = ?1, source_utm = CASE WHEN source_utm = '' THEN ?2 ELSE source_utm END WHERE id = ?3",
                params![name, source_utm, eid],
            )?;
            return self.get_crm_contact(to_u64(eid)?);
        }

        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_contacts (company_id, name, email_lower, phone_e164, source_utm, vendor_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(company_id)?,
                name,
                email_lower,
                phone,
                source_utm,
                vendor_id,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("crm.contact.create|id={id}|company={company_id}");
        signer.append_tx(&tx, "crm.contact.create", payload.as_bytes())?;
        tx.commit()?;
        self.get_crm_contact(id)
    }

    pub fn get_crm_contact(&self, contact_id: u64) -> Result<CrmContactRow, StoreError> {
        struct RawContact {
            cid: i64,
            name: String,
            email: String,
            phone: String,
            gdnd: i64,
            ednd: String,
            sdnd: String,
            wdnd: String,
            tags: String,
            utm: String,
            vid: Option<String>,
        }
        let row: Option<RawContact> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, name, email_lower, phone_e164, global_dnd, email_dnd, sms_dnd, whatsapp_dnd, tags_json, source_utm, vendor_id
                 FROM crm_contacts WHERE id = ?1",
                params![to_i64(contact_id)?],
                |r| {
                    Ok(RawContact {
                        cid: r.get(0)?,
                        name: r.get(1)?,
                        email: r.get(2)?,
                        phone: r.get(3)?,
                        gdnd: r.get(4)?,
                        ednd: r.get(5)?,
                        sdnd: r.get(6)?,
                        wdnd: r.get(7)?,
                        tags: r.get(8)?,
                        utm: r.get(9)?,
                        vid: r.get(10)?,
                    })
                },
            )
            .optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("crm contact #{contact_id}")))?;
        let tags: Vec<String> = serde_json::from_str(&raw.tags).unwrap_or_default();
        Ok(CrmContactRow {
            id: contact_id,
            company_id: to_u64(raw.cid)?,
            name: raw.name,
            email_lower: raw.email,
            phone_e164: raw.phone,
            global_dnd: raw.gdnd != 0,
            email_dnd: DndStatus::parse(&raw.ednd),
            sms_dnd: DndStatus::parse(&raw.sdnd),
            whatsapp_dnd: DndStatus::parse(&raw.wdnd),
            tags,
            source_utm: raw.utm,
            vendor_id: raw.vid,
        })
    }

    pub fn list_crm_contacts(&self, company_id: CompanyId) -> Result<Vec<CrmContactRow>, StoreError> {
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM crm_contacts WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_crm_contact(id)).collect()
    }

    pub fn record_crm_consent(
        &mut self,
        contact_id: u64,
        channel: Channel,
        basis: ConsentBasis,
        granted: bool,
        evidence: &str,
    ) -> Result<(), StoreError> {
        let c = self.get_crm_contact(contact_id)?;
        let ch_str = format!("{channel:?}").to_ascii_lowercase();
        let basis_str = format!("{basis:?}").to_ascii_lowercase();
        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO crm_consent (company_id, contact_id, channel, basis, granted, evidence, recorded_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(c.company_id)?,
                to_i64(contact_id)?,
                ch_str,
                basis_str,
                i64::from(granted),
                evidence,
                now
            ],
        )?;
        let payload =
            format!("crm.consent|contact={contact_id}|ch={ch_str}|basis={basis_str}|granted={granted}");
        signer.append_tx(&tx, "crm.consent", payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_contact_dnd(
        &mut self,
        contact_id: u64,
        global_dnd: bool,
        email_dnd: DndStatus,
        sms_dnd: DndStatus,
        whatsapp_dnd: DndStatus,
    ) -> Result<CrmContactRow, StoreError> {
        let _ = self.get_crm_contact(contact_id)?;
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE crm_contacts SET global_dnd = ?1, email_dnd = ?2, sms_dnd = ?3, whatsapp_dnd = ?4 WHERE id = ?5",
            params![
                i64::from(global_dnd),
                email_dnd.as_str(),
                sms_dnd.as_str(),
                whatsapp_dnd.as_str(),
                to_i64(contact_id)?
            ],
        )?;
        let payload = format!("crm.dnd|contact={contact_id}|global={global_dnd}");
        signer.append_tx(&tx, "crm.dnd", payload.as_bytes())?;
        tx.commit()?;
        self.get_crm_contact(contact_id)
    }

    /// Merge losing contact into survivor, enforcing `merge_keeps_stricter_dnd` & keeping ALL consent rows.
    pub fn merge_crm_contacts(
        &mut self,
        survivor_id: u64,
        loser_id: u64,
    ) -> Result<CrmContactRow, StoreError> {
        let surv = self.get_crm_contact(survivor_id)?;
        let lose = self.get_crm_contact(loser_id)?;
        let g = surv.global_dnd || lose.global_dnd;
        let e = merge_dnd(surv.email_dnd, lose.email_dnd);
        let s = merge_dnd(surv.sms_dnd, lose.sms_dnd);
        let w = merge_dnd(surv.whatsapp_dnd, lose.whatsapp_dnd);
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE crm_contacts SET global_dnd = ?1, email_dnd = ?2, sms_dnd = ?3, whatsapp_dnd = ?4 WHERE id = ?5",
            params![
                i64::from(g),
                e.as_str(),
                s.as_str(),
                w.as_str(),
                to_i64(survivor_id)?
            ],
        )?;
        tx.execute(
            "UPDATE crm_consent SET contact_id = ?1 WHERE contact_id = ?2",
            params![to_i64(survivor_id)?, to_i64(loser_id)?],
        )?;
        tx.execute(
            "UPDATE crm_opportunities SET contact_id = ?1 WHERE contact_id = ?2",
            params![to_i64(survivor_id)?, to_i64(loser_id)?],
        )?;
        let payload = format!("crm.merge|survivor={survivor_id}|loser={loser_id}");
        signer.append_tx(&tx, "crm.merge", payload.as_bytes())?;
        tx.commit()?;
        self.get_crm_contact(survivor_id)
    }

    /// Query real `crm_consent` table for explicit § 7 UWG / DSGVO opt-in consent (`D9` fix).
    pub fn has_explicit_consent(&self, contact_id: u64, channel: Channel) -> Result<bool, StoreError> {
        let ch_str = format!("{channel:?}").to_ascii_lowercase();
        let row: Option<(String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT basis, granted FROM crm_consent WHERE contact_id = ?1 AND channel = ?2 ORDER BY id DESC LIMIT 1",
                params![to_i64(contact_id)?, ch_str],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(matches!(row, Some((b, 1)) if b == "consent"))
    }
}

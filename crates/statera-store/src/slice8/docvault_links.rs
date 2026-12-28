//! Direct `doc_vault` attachment linking to Banquet Bookings & CRM Contacts (`v0.17.0`).

use rusqlite::params;
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64};
use crate::slice8::DocVaultRow;

impl StateraDb {
    /// Attach or detach a vaulted document (`doc_vault`) to a banquet booking and/or CRM contact.
    /// Does NOT alter the GoBD-locked original file or fiscal metadata; logs the relational link in `audit_chain`.
    pub fn link_doc_vault_relations(
        &mut self,
        company_id: CompanyId,
        doc_id: u64,
        linked_booking_id: Option<u64>,
        linked_contact_id: Option<u64>,
    ) -> Result<DocVaultRow, StoreError> {
        let cid = to_i64(company_id)?;
        if let Some(bid) = linked_booking_id {
            let exists: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM banquet_bookings WHERE company_id = ?1 AND id = ?2",
                params![cid, to_i64(bid)?],
                |r| r.get(0),
            )?;
            if exists == 0 {
                return Err(StoreError::NotFound(format!("booking #{bid} in company #{company_id}")));
            }
        }
        if let Some(ct_id) = linked_contact_id {
            let exists: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM crm_contacts WHERE company_id = ?1 AND id = ?2",
                params![cid, to_i64(ct_id)?],
                |r| r.get(0),
            )?;
            if exists == 0 {
                return Err(StoreError::NotFound(format!("contact #{ct_id} in company #{company_id}")));
            }
        }
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        let n = tx.execute(
            "UPDATE doc_vault SET linked_booking_id = COALESCE(?1, linked_booking_id),
                                  linked_contact_id = COALESCE(?2, linked_contact_id)
             WHERE company_id = ?3 AND id = ?4",
            params![
                linked_booking_id.map(to_i64).transpose()?,
                linked_contact_id.map(to_i64).transpose()?,
                cid,
                to_i64(doc_id)?
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("document #{doc_id}")));
        }
        let audit = format!("doc.link|id={doc_id}|booking={linked_booking_id:?}|contact={linked_contact_id:?}");
        signer.append_tx_company(&tx, company_id, "doc.vault.link", audit.as_bytes())?;
        tx.commit()?;
        self.get_doc_vault_row(company_id, doc_id)?
            .ok_or_else(|| StoreError::NotFound(format!("document #{doc_id}")))
    }

    pub fn list_docs_for_booking(&self, company_id: CompanyId, booking_id: u64) -> Result<Vec<DocVaultRow>, StoreError> {
        let mut rows = self.list_doc_vault(company_id)?;
        rows.retain(|d| d.linked_booking_id == Some(booking_id));
        Ok(rows)
    }

    pub fn list_docs_for_contact(&self, company_id: CompanyId, contact_id: u64) -> Result<Vec<DocVaultRow>, StoreError> {
        let mut rows = self.list_doc_vault(company_id)?;
        rows.retain(|d| d.linked_contact_id == Some(contact_id));
        Ok(rows)
    }
}

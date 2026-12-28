//! Vendor bills (SKR03 3400/1576/1571/1600) and inline record edits (`D2`, `D6`).

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::slice10::{
    NewVendorBill, UpdateBookingFields, UpdateDealFields, UpdateDocMeta, VendorBillRow,
};

impl StateraDb {
    pub fn create_vendor_bill(
        &mut self,
        company_id: CompanyId,
        spec: &NewVendorBill,
    ) -> Result<VendorBillRow, StoreError> {
        if !matches!(spec.vat_rate_bps, 0 | 700 | 1900) {
            return Err(StoreError::Integrity(format!(
                "Unsupported German VAT rate {} bps on vendor bill (allowed: 0, 700, 1900)",
                spec.vat_rate_bps
            )));
        }
        if let Some(dv_id) = spec.doc_vault_id {
            let owned: i64 = self.conn_ref().query_row(
                "SELECT EXISTS(SELECT 1 FROM doc_vault WHERE id = ?1 AND company_id = ?2)",
                params![to_i64(dv_id)?, to_i64(company_id)?],
                |r| r.get(0),
            )?;
            if owned == 0 {
                return Err(StoreError::NotFound(format!("doc_vault {dv_id}")));
            }
        }
        let summary = summarize_de_invoice(&[InvoiceLine {
            description: spec.reference.clone(),
            net_minor: spec.net_minor,
            rate_bps: spec.vat_rate_bps,
        }]);
        let gross = summary.gross_total;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO vendor_bills
             (company_id, reference, supplier_name, venue_name, bill_date, due_date, net_minor, vat_rate_bps, gross_minor, state, doc_vault_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'draft', ?10, ?11)",
            params![
                to_i64(company_id)?,
                spec.reference.trim(),
                spec.supplier_name.trim(),
                spec.venue_name.trim(),
                spec.bill_date.trim(),
                spec.due_date.trim(),
                to_i64(spec.net_minor)?,
                to_i64(spec.vat_rate_bps)?,
                to_i64(gross)?,
                spec.doc_vault_id.map(to_i64).transpose()?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(VendorBillRow {
            id,
            company_id,
            reference: spec.reference.clone(),
            supplier_name: spec.supplier_name.clone(),
            venue_name: spec.venue_name.clone(),
            bill_date: spec.bill_date.clone(),
            due_date: spec.due_date.clone(),
            net_minor: spec.net_minor,
            vat_rate_bps: spec.vat_rate_bps,
            gross_minor: gross,
            state: "draft".to_owned(),
            doc_vault_id: spec.doc_vault_id,
            move_id: None,
            supplier_iban: String::new(),
            einvoice_format: String::new(),
            created_at: now,
        })
    }

    pub fn post_vendor_bill(
        &mut self,
        company_id: CompanyId,
        bill_id: u64,
    ) -> Result<VendorBillRow, StoreError> {
        self.run_atomic_tx("post_vendor_bill", |db| {
            let bill = db
                .list_vendor_bills(company_id)?
                .into_iter()
                .find(|b| b.id == bill_id)
                .ok_or_else(|| StoreError::NotFound(format!("vendor bill {bill_id}")))?;
            if matches!(bill.state.as_str(), "posted" | "partially_paid" | "paid") {
                return Ok(bill);
            }
            if bill.state == "cancelled" {
                return Err(StoreError::Conflict(format!("vendor bill #{bill_id} is cancelled and cannot be posted")));
            }
            let (split_v19, split_v7): (u64, u64) = db.conn_ref().query_row(
                "SELECT COALESCE(vat19_minor, 0), COALESCE(vat7_minor, 0) FROM vendor_bills WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(bill_id)?],
                |r| Ok((to_u64(r.get::<_, i64>(0)?).unwrap_or(0), to_u64(r.get::<_, i64>(1)?).unwrap_or(0))),
            ).unwrap_or((0, 0));
            let vat = bill.gross_minor.saturating_sub(bill.net_minor);
            let ca = db.chart_accounts(company_id)?;
            let is_ku = db.get_company_legal_profile(company_id)?.kleinunternehmer_active;
            let mut lines = if is_ku {
                // § 19 Abs. 1 S. 4 UStG: Kleinunternehmer may not deduct Vorsteuer — expense full gross.
                vec![
                    JournalLine { company_id, account_id: ca.cogs, debit: bill.gross_minor, credit: 0, label: format!("Wareneingang § 19 UStG brutto {} ({})", bill.supplier_name, bill.reference) },
                    JournalLine { company_id, account_id: ca.ap, debit: 0, credit: bill.gross_minor, label: format!("Verbindlichkeit {}", bill.supplier_name) },
                ]
            } else if split_v19.saturating_add(split_v7) > 0 && split_v19.saturating_add(split_v7) <= bill.gross_minor {
                let exact_net = bill.gross_minor.saturating_sub(split_v19).saturating_sub(split_v7);
                let mut ls = vec![
                    JournalLine { company_id, account_id: ca.cogs, debit: exact_net, credit: 0, label: format!("Wareneingang {} ({})", bill.supplier_name, bill.reference) },
                    JournalLine { company_id, account_id: ca.ap, debit: 0, credit: bill.gross_minor, label: format!("Verbindlichkeit {}", bill.supplier_name) },
                ];
                if split_v19 > 0 { ls.push(JournalLine { company_id, account_id: ca.input_vat19, debit: split_v19, credit: 0, label: format!("Vorsteuer 19% {}", bill.reference) }); }
                if split_v7 > 0 { ls.push(JournalLine { company_id, account_id: ca.input_vat7, debit: split_v7, credit: 0, label: format!("Vorsteuer 7% {}", bill.reference) }); }
                ls
            } else {
                let input_vat_acct = if bill.vat_rate_bps == 700 { ca.input_vat7 } else { ca.input_vat19 };
                let exact_net = bill.gross_minor.saturating_sub(vat);
                let mut ls = vec![
                    JournalLine { company_id, account_id: ca.cogs, debit: exact_net, credit: 0, label: format!("Wareneingang {} ({})", bill.supplier_name, bill.reference) },
                    JournalLine { company_id, account_id: ca.ap, debit: 0, credit: bill.gross_minor, label: format!("Verbindlichkeit {}", bill.supplier_name) },
                ];
                if vat > 0 {
                    ls.push(JournalLine { company_id, account_id: input_vat_acct, debit: vat, credit: 0, label: format!("Vorsteuer {}", bill.reference) });
                }
                ls
            };
            let _ = &mut lines;
            let bill_period = {
                let d: String = bill.bill_date.trim().chars().filter(char::is_ascii_digit).take(8).collect();
                d.parse::<u64>().ok().filter(|&v| d.len() == 8 && (2000_0101..=2100_1231).contains(&v)).unwrap_or_else(current_period_id)
            };
            let jm = JournalMove {
                id: 0, company_id, period_id: bill_period, state: MoveState::Draft,
                reference: format!("BILL-{}", bill.reference), lines,
            };
            let post = db.post_journal_move(&format!("vendor-bill:{company_id}:{bill_id}"), &jm)?;
            let mid = post.move_id.unwrap_or(0);
            db.conn_ref().execute(
                "UPDATE vendor_bills SET state = 'posted', move_id = ?1 WHERE company_id = ?2 AND id = ?3",
                params![to_i64(mid)?, to_i64(company_id)?, to_i64(bill_id)?],
            )?;
            db.list_vendor_bills(company_id)?
                .into_iter()
                .find(|b| b.id == bill_id)
                .ok_or_else(|| StoreError::NotFound(format!("vendor bill {bill_id}")))
        })
    }

    pub fn list_vendor_bills(&self, company_id: CompanyId) -> Result<Vec<VendorBillRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, reference, supplier_name, venue_name, bill_date, due_date, net_minor,
                    vat_rate_bps, gross_minor, state, doc_vault_id, move_id,
                    COALESCE(supplier_iban, ''), COALESCE(einvoice_format, ''), created_at
             FROM vendor_bills WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, Option<i64>>(10)?,
                r.get::<_, Option<i64>>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?,
                r.get::<_, String>(14)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, reference, supplier_name, venue_name, bill_date, due_date, net, vat, gross, state, doc_id, move_id, supplier_iban, einvoice_format, created_at) = item?;
            out.push(VendorBillRow {
                id: to_u64(id)?,
                company_id,
                reference,
                supplier_name,
                venue_name,
                bill_date,
                due_date,
                net_minor: to_u64(net)?,
                vat_rate_bps: to_u64(vat)?,
                gross_minor: to_u64(gross)?,
                state,
                doc_vault_id: doc_id.map(to_u64).transpose()?,
                move_id: move_id.map(to_u64).transpose()?,
                supplier_iban,
                einvoice_format,
                created_at,
            });
        }
        Ok(out)
    }

    /// Update opportunity directly on unified `crm_opportunities` (`D6`).
    pub fn update_crm_opportunity_full(
        &mut self,
        company_id: CompanyId,
        opp_id: u64,
        upd: &UpdateDealFields,
    ) -> Result<crate::slice6::CrmOpportunityRow, StoreError> {
        let status = upd.status.as_deref().unwrap_or_else(|| {
            if upd.stage_name.eq_ignore_ascii_case("gewonnen")
                || upd.stage_name.eq_ignore_ascii_case("won")
            {
                "won"
            } else if upd.stage_name.eq_ignore_ascii_case("verloren")
                || upd.stage_name.eq_ignore_ascii_case("lost")
            {
                "lost"
            } else {
                "open"
            }
        });
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let n = tx.execute(
            "UPDATE crm_opportunities
             SET title = ?1, stage_name = ?2, monetary_value_minor = ?3, status = ?4,
                 lost_reason = ?5, expected_close = ?6
             WHERE company_id = ?7 AND id = ?8",
            params![
                upd.title.trim(),
                upd.stage_name.trim(),
                to_i64(upd.monetary_value_minor)?,
                status,
                upd.lost_reason.trim(),
                upd.expected_close.trim(),
                to_i64(company_id)?,
                to_i64(opp_id)?
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("opportunity {opp_id}")));
        }
        let audit = format!(
            "crm.opp.edit|id={opp_id}|title={}|stage={}|val={}",
            upd.title, upd.stage_name, upd.monetary_value_minor
        );
        signer.append_tx_company(&tx, company_id, "crm.opp.edit", audit.as_bytes())?;
        tx.commit()?;
        self.get_crm_opportunity(opp_id)
    }

    pub fn update_crm_contact_full(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        name: &str,
        email: &str,
        phone: &str,
        source_utm: &str,
    ) -> Result<crate::slice6::CrmContactRow, StoreError> {
        let email_lower = email.trim().to_ascii_lowercase();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        let n = tx.execute(
            "UPDATE crm_contacts SET name = ?1, email_lower = ?2, phone_e164 = ?3, source_utm = ?4
             WHERE company_id = ?5 AND id = ?6",
            params![
                name.trim(),
                email_lower,
                phone.trim(),
                source_utm.trim(),
                to_i64(company_id)?,
                to_i64(contact_id)?
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("contact {contact_id}")));
        }
        signer.append_tx_company(&tx, company_id, "crm.contact.edit", format!("id={contact_id}|name={name}").as_bytes())?;
        tx.commit()?;
        self.get_crm_contact(contact_id)
    }

    /// Update banquet booking enforcing cross-entity shared-room overlap guard (`D2`).
    pub fn update_banquet_booking(
        &mut self,
        company_id: CompanyId,
        booking_id: u64,
        upd: &UpdateBookingFields,
    ) -> Result<crate::slice9::BanquetBookingRow, StoreError> {
        let norm_state = match upd.state.trim().to_ascii_lowercase().as_str() {
            "anfrage" | "enquiry" | "inquiry" => "anfrage",
            "option" => "option",
            "bestaetigt" | "bestätigt" | "confirmed" => "bestaetigt",
            "abgeschlossen" | "completed" | "done" | "archived" => "abgeschlossen",
            "storniert" | "cancelled" | "canceled" => "storniert",
            other => {
                return Err(StoreError::Integrity(format!("unknown banquet state '{other}'")));
            }
        };
        let occ_from = crate::slice9::chatter_banquet::canonicalize_banquet_ts(&upd.occ_from)?;
        let occ_until = crate::slice9::chatter_banquet::canonicalize_banquet_ts(&upd.occ_until)?;
        if occ_until <= occ_from {
            return Err(StoreError::Integrity("End time must be after start time".to_owned()));
        }
        let evt_start = if upd.event_start.trim().is_empty() { occ_from.clone() } else { crate::slice9::chatter_banquet::canonicalize_banquet_ts(&upd.event_start)? };
        let evt_end = if upd.event_end.trim().is_empty() { occ_until.clone() } else { crate::slice9::chatter_banquet::canonicalize_banquet_ts(&upd.event_end)? };
        if evt_end <= evt_start || evt_start < occ_from || evt_end > occ_until {
            return Err(StoreError::Integrity("Guest event window must satisfy occ_from <= event_start < event_end <= occ_until".to_owned()));
        }
        let blocking = matches!(norm_state, "option" | "bestaetigt");
        let space_key = format!(
            "{}::{}",
            upd.venue_name.trim().to_ascii_lowercase(),
            upd.room_name.trim().to_ascii_lowercase()
        );
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if blocking
            && let Some((owner_co, ct, cf, cu, _)) = crate::slice9::chatter_banquet::find_banquet_room_conflict(
                &tx,
                Some(to_i64(booking_id)?),
                &upd.venue_name,
                &upd.room_name,
                &occ_from,
                &occ_until,
            )?
        {
            return Err(StoreError::Conflict(format!(
                "Shared room conflict in {} / {} (company #{owner_co}): overlaps '{ct}' ({cf} - {cu})",
                upd.venue_name, upd.room_name
            )));
        }
        let n = tx.execute(
            "UPDATE banquet_bookings
             SET shared_space_key=?1, venue_name=?2, room_name=?3, title=?4, contact_name=?5,
                 event_type=?6, guests=?7, occ_from=?8, occ_until=?9, event_start=?10,
                 event_end=?11, state=?12, option_expires_at=?13, notes=?14
             WHERE company_id=?15 AND id=?16",
            params![
                space_key,
                upd.venue_name,
                upd.room_name,
                upd.title,
                upd.contact_name,
                upd.event_type,
                to_i64(upd.guests)?,
                occ_from,
                occ_until,
                evt_start,
                evt_end,
                norm_state,
                upd.option_expires_at.trim(),
                upd.notes,
                to_i64(company_id)?,
                to_i64(booking_id)?
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("booking {booking_id}")));
        }
        signer.append_tx_company(&tx, company_id, "banquet.edit", format!("id={booking_id}|room={}", upd.room_name).as_bytes())?;
        tx.commit()?;
        self.list_banquet_bookings(company_id)?
            .into_iter()
            .find(|b| b.id == booking_id)
            .ok_or_else(|| StoreError::NotFound(format!("booking {booking_id}")))
    }

    pub fn update_doc_metadata(
        &mut self,
        company_id: CompanyId,
        doc_id: u64,
        upd: &UpdateDocMeta,
    ) -> Result<(), StoreError> {
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let lock_row: Option<(i64, String)> = tx
            .query_row(
                "SELECT gobd_locked, COALESCE(ml_dsa_sig_hex, '') FROM doc_vault WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(doc_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((locked_i, sig_hex)) = lock_row else {
            return Err(StoreError::NotFound(format!("doc {doc_id}")));
        };
        if statera_core::docvault::evaluate_doc_mutation(
            locked_i != 0,
            !sig_hex.trim().is_empty(),
            statera_core::docvault::DocMutation::Overwrite,
        ) != statera_core::docvault::DocMutationOutcome::Allowed
        {
            return Err(StoreError::Forbidden(
                "GoBD immutability: locked or signed fiscal document metadata cannot be altered in-place".to_owned(),
            ));
        }
        let n = tx.execute(
            "UPDATE doc_vault
             SET folder=?1, venue=?2, counterparty=?3, doc_date=?4, doc_ref=?5, amount_minor=?6, summary=?7
             WHERE company_id=?8 AND id=?9",
            params![
                upd.folder.trim(),
                upd.venue.trim(),
                upd.counterparty.trim(),
                upd.doc_date.trim(),
                upd.doc_ref.trim(),
                to_i64(upd.amount_minor)?,
                upd.summary.trim(),
                to_i64(company_id)?,
                to_i64(doc_id)?
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("doc {doc_id}")));
        }
        let audit = format!("doc.meta.update|id={doc_id}|folder={}|cp={}", upd.folder, upd.counterparty);
        signer.append_tx_company(&tx, company_id, "doc.meta.update", audit.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_staff_shift(&mut self, company_id: CompanyId, shift_id: u64) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "DELETE FROM staff_shifts WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(shift_id)?],
        )?;
        Ok(())
    }

    pub fn claim_open_shift(
        &mut self,
        company_id: CompanyId,
        shift_id: u64,
        employee_id: u64,
    ) -> Result<(), StoreError> {
        let _ = self.get_staff_employee_venue(company_id, employee_id)?;
        let n = self.conn_ref().execute(
            "UPDATE staff_shifts SET employee_id = ?1 WHERE company_id = ?2 AND id = ?3",
            params![to_i64(employee_id)?, to_i64(company_id)?, to_i64(shift_id)?],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("staff shift #{shift_id}")));
        }
        Ok(())
    }
}

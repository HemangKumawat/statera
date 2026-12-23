//! POS Kitchen Display System (KDS), table transfer, e-sign canvas/countersign, and opportunity extras.

use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{OptionalExtension as _, params};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice10::{KitchenTicketRow, SignExtraRow};

impl StateraDb {
    pub fn fire_kitchen_ticket(
        &mut self,
        company_id: CompanyId,
        table_id: u64,
        course: &str,
        notes: &str,
    ) -> Result<KitchenTicketRow, StoreError> {
        let table = self
            .list_pos_tables(company_id)?
            .into_iter()
            .find(|t| t.id == table_id)
            .ok_or_else(|| StoreError::NotFound(format!("pos table {table_id}")))?;
        if table.items.is_empty() {
            return Err(StoreError::Integrity("No items on table to fire to kitchen".to_owned()));
        }
        let items_json = serde_json::to_string(&table.items)?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO pos_kitchen_tickets
             (company_id, table_id, table_label, venue_name, course, items_json, notes, status, guest_count, fired_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'new', ?8, ?9, ?9)",
            params![
                to_i64(company_id)?,
                to_i64(table_id)?,
                table.label,
                table.venue_name,
                course.trim(),
                items_json,
                notes.trim(),
                to_i64(table.guest_count)?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(KitchenTicketRow {
            id,
            company_id,
            table_id,
            table_label: table.label,
            venue_name: table.venue_name,
            course: course.to_owned(),
            items_json,
            notes: notes.to_owned(),
            status: "new".to_owned(),
            guest_count: table.guest_count,
            fired_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn advance_kitchen_ticket(
        &mut self,
        company_id: CompanyId,
        ticket_id: u64,
        next_status: &str,
    ) -> Result<(), StoreError> {
        let rank = |s: &str| -> Option<u8> {
            match s {
                "held" => Some(0),
                "new" => Some(1),
                "fired" => Some(2),
                "cooking" | "preparing" => Some(3),
                "ready" => Some(4),
                "served" => Some(5),
                _ => None,
            }
        };
        let clean = next_status.trim().to_ascii_lowercase();
        let Some(next_rank) = rank(&clean) else {
            return Err(StoreError::Integrity(format!(
                "Invalid KDS ticket status '{next_status}' (allowed: held, new, fired, cooking, preparing, ready, served)"
            )));
        };
        let tx = self.conn_mut().savepoint()?;
        let cur: Option<String> = tx
            .query_row(
                "SELECT status FROM pos_kitchen_tickets WHERE company_id = ?1 AND id = ?2 AND status != 'closed'",
                params![to_i64(company_id)?, to_i64(ticket_id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(cur_status) = cur else {
            return Err(StoreError::NotFound(format!("active kitchen ticket #{ticket_id}")));
        };
        let cur_rank = rank(&cur_status.to_ascii_lowercase()).unwrap_or(1);
        if next_rank < cur_rank {
            return Err(StoreError::Forbidden(format!(
                "KDS ticket #{ticket_id} cannot revert from '{cur_status}' to '{clean}' (use Storno Void for fired items)"
            )));
        }
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "UPDATE pos_kitchen_tickets SET status = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
            params![clean, now, to_i64(company_id)?, to_i64(ticket_id)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_kitchen_ticket_venue(&self, company_id: CompanyId, ticket_id: u64) -> Result<Option<String>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT venue_name FROM pos_kitchen_tickets WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(ticket_id)?],
                |r| r.get(0),
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_kitchen_tickets(&self, company_id: CompanyId) -> Result<Vec<KitchenTicketRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, table_id, table_label, venue_name, course, items_json, notes, status, guest_count, fired_at, updated_at
             FROM pos_kitchen_tickets WHERE company_id = ?1 ORDER BY id DESC LIMIT 60",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, tid, lbl, v, c, ij, n, st, gc, fa, ua) = item?;
            out.push(KitchenTicketRow {
                id: to_u64(id)?,
                company_id,
                table_id: to_u64(tid)?,
                table_label: lbl,
                venue_name: v,
                course: c,
                items_json: ij,
                notes: n,
                status: st,
                guest_count: to_u64(gc)?,
                fired_at: fa,
                updated_at: ua,
            });
        }
        Ok(out)
    }

    pub fn transfer_pos_table(
        &mut self,
        company_id: CompanyId,
        from_table_id: u64,
        to_table_id: u64,
    ) -> Result<(), StoreError> {
        if from_table_id == to_table_id {
            return Err(StoreError::Conflict(
                "cannot transfer a table onto itself".to_owned(),
            ));
        }
        let tables = self.list_pos_tables(company_id)?;
        let src = tables
            .iter()
            .find(|t| t.id == from_table_id)
            .ok_or_else(|| StoreError::NotFound(format!("table {from_table_id}")))?;
        let dst = tables
            .iter()
            .find(|t| t.id == to_table_id)
            .ok_or_else(|| StoreError::NotFound(format!("table {to_table_id}")))?;
        let mut merged = dst.items.clone();
        merged.extend(src.items.clone());
        let guests = dst.guest_count.saturating_add(src.guest_count).max(1);
        // Preserve BOTH allergy/table notes when merging two tables!
        let merged_note = match (dst.check_note.trim(), src.check_note.trim()) {
            ("", b) => b.to_owned(),
            (a, "") => a.to_owned(),
            (a, b) if a == b => a.to_owned(),
            (a, b) => format!("{a} | {b}"),
        };
        let signer = self.audit_signer()?;
        let items_json = serde_json::to_string(&merged)?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(table_id) DO UPDATE SET
               guest_count = excluded.guest_count,
               note = excluded.note,
               items_json = excluded.items_json,
               updated_at = excluded.updated_at",
            params![
                to_i64(to_table_id)?,
                to_i64(company_id)?,
                to_i64(guests)?,
                merged_note,
                items_json,
                now
            ],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = 'occupied' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(to_table_id)?],
        )?;
        tx.execute(
            "INSERT INTO pos_table_checks (table_id, company_id, guest_count, note, items_json, updated_at)
             VALUES (?1, ?2, 0, '', '[]', ?3)
             ON CONFLICT(table_id) DO UPDATE SET
               guest_count = 0, note = '', items_json = '[]', updated_at = excluded.updated_at",
            params![to_i64(from_table_id)?, to_i64(company_id)?, now],
        )?;
        tx.execute(
            "UPDATE pos_tables SET status = 'free' WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(from_table_id)?],
        )?;
        // Update table_id & combined_table_ids_json on ALL seated reservations referencing from_table_id (primary or combined).
        let seated_rows: Vec<(i64, i64, String)> = {
            let mut st = tx.prepare(
                "SELECT id, table_id, COALESCE(combined_table_ids_json, '[]') FROM pos_table_reservations
                 WHERE company_id = ?1 AND status = 'seated'",
            )?;
            let rows = st.query_map(params![to_i64(company_id)?], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let from_i64 = to_i64(from_table_id)?;
        for (res_id, primary_tid, cj) in seated_rows {
            let mut ids: Vec<u64> = serde_json::from_str(&cj).unwrap_or_default();
            if primary_tid != from_i64 && !ids.contains(&from_table_id) {
                continue;
            }
            let new_primary = if primary_tid == from_i64 { to_table_id } else { to_u64(primary_tid)? };
            ids.retain(|&id| id != from_table_id && id != to_table_id);
            if primary_tid == from_i64 {
                ids.insert(0, to_table_id);
            } else {
                if !ids.contains(&new_primary) { ids.insert(0, new_primary); }
                ids.push(to_table_id);
            }
            let new_cj = serde_json::to_string(&ids).unwrap_or_else(|_| format!("[{new_primary}]"));
            tx.execute(
                "UPDATE pos_table_reservations SET table_id = ?1, combined_table_ids_json = ?2 WHERE id = ?3",
                params![to_i64(new_primary)?, new_cj, res_id],
            )?;
        }
        tx.execute(
            "UPDATE pos_kitchen_tickets SET table_id = ?1, table_label = ?2, updated_at = ?3
             WHERE company_id = ?4 AND table_id = ?5 AND status != 'closed'",
            params![to_i64(to_table_id)?, dst.label, now, to_i64(company_id)?, to_i64(from_table_id)?],
        )?;
        let audit_msg = serde_json::json!({
            "company_id": company_id,
            "from_table_id": from_table_id,
            "to_table_id": to_table_id,
            "merged_items": merged.len(),
            "guests": guests,
        })
        .to_string();
        signer.append_tx_company(&tx, company_id, "pos.table_transferred", audit_msg.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Company-scoped canvas/countersign update (prevents cross-tenant IDOR on bare `request_id`).
    pub fn store_sign_canvas_and_countersign_for_company(
        &mut self,
        company_id: CompanyId,
        request_id: u64,
        canvas_b64: &str,
        countersigner: Option<&str>,
    ) -> Result<(), StoreError> {
        let exists: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM sign_requests WHERE id = ?1 AND company_id = ?2",
                params![to_i64(request_id)?, to_i64(company_id)?],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(StoreError::NotFound(format!("sign request #{request_id}")));
        }
        self.store_sign_canvas_and_countersign(request_id, canvas_b64, countersigner)
    }

    pub fn get_sign_countersign_image(&self, request_id: u64) -> Result<String, StoreError> {
        Ok(self.conn_ref().query_row(
            "SELECT signature_image_b64 FROM sign_countersign WHERE request_id = ?1",
            params![to_i64(request_id)?], |r| r.get::<_, String>(0),
        ).optional()?.unwrap_or_default())
    }

    pub fn store_sign_canvas_and_countersign(
        &mut self,
        request_id: u64,
        canvas_b64: &str,
        countersigner: Option<&str>,
    ) -> Result<(), StoreError> {
        let (req_company_id, req_status): (i64, String) = self
            .conn_ref()
            .query_row("SELECT company_id, status FROM sign_requests WHERE id = ?1", params![to_i64(request_id)?], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("sign request #{request_id}")))?;
        let existing_cs: Option<(String, Option<String>)> = self
            .conn_ref()
            .query_row(
                "SELECT signature_image_b64, countersigned_at FROM sign_countersign WHERE request_id = ?1",
                params![to_i64(request_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some(cs_name) = countersigner {
            if !req_status.eq_ignore_ascii_case("signed") {
                return Err(StoreError::Conflict(format!("Cannot countersign request #{request_id} in state '{req_status}' (must be signed by guest first)")));
            }
            if cs_name.trim().is_empty() {
                return Err(StoreError::Integrity("countersigner name required".to_owned()));
            }
            if existing_cs.as_ref().and_then(|(_, ts)| ts.as_deref()).is_some_and(|s| !s.is_empty()) {
                return Err(StoreError::Conflict(format!("Sign request #{request_id} is already countersigned and immutable")));
            }
        } else if existing_cs.as_ref().is_some_and(|(img, _)| !img.is_empty()) && !canvas_b64.is_empty() {
            return Err(StoreError::Conflict(format!("Sign request #{request_id} signature canvas is already sealed")));
        }
        let now = countersigner.map(|_| Utc::now().to_rfc3339());
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        tx.execute(
            "INSERT INTO sign_countersign (request_id, signature_image_b64, countersigner_name, countersigned_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(request_id) DO UPDATE SET
               signature_image_b64 = CASE WHEN sign_countersign.signature_image_b64 = '' AND excluded.signature_image_b64 != '' THEN excluded.signature_image_b64 ELSE sign_countersign.signature_image_b64 END,
               countersigner_name = CASE WHEN sign_countersign.countersigned_at IS NULL AND excluded.countersigner_name != '' THEN excluded.countersigner_name ELSE sign_countersign.countersigner_name END,
               countersigned_at = COALESCE(sign_countersign.countersigned_at, excluded.countersigned_at)",
            params![to_i64(request_id)?, canvas_b64, countersigner.map_or("", str::trim), now],
        )?;
        if let Some(cs_name) = countersigner {
            let msg = format!("esign.countersigned|request={request_id}|by={}|at={}", cs_name.trim(), now.as_deref().unwrap_or(""));
            signer.append_tx_company(&tx, to_u64(req_company_id)?, "esign.countersigned", msg.as_bytes())?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Re-seal the countersigned agreement into the `GoBD` vault with a fresh `ML-DSA-65` signature
    /// covering both the original signer and countersigner, updating `sign_requests.vault_doc_id`.
    pub fn reseal_countersigned_sign_pdf(
        &mut self,
        company_id: CompanyId,
        request_id: u64,
        countersigner_name: &str,
        vault_root: Option<&std::path::Path>,
    ) -> Result<(), StoreError> {
        let Some(req) = self.list_sign_requests(company_id)?.into_iter().find(|r| r.id == request_id) else {
            return Err(StoreError::NotFound(format!("sign request #{request_id}")));
        };
        let Some((_, tmpl)) = self.get_sign_request_by_token(&req.token)? else {
            return Err(StoreError::NotFound(format!("sign template for request #{request_id}")));
        };
        let company_label = self.company_name(company_id).unwrap_or_else(|_| format!("Company-{company_id}"));
        let signed_at = req.signed_at.clone().unwrap_or_else(|| Utc::now().to_rfc3339());
        let signed_doc_text = format!(
            "VERTRAG / COUNTERSIGNED AGREEMENT\nTitle: {}\nTemplate: {}\nSigner: {} <{}>\nSigned At (UTC): {}\nElectronic Signature: {}\nCountersigner: {}\n\n---\n{}\n",
            req.title, tmpl.title, req.signer_name, req.signer_email, signed_at, req.signature_text, countersigner_name.trim(), tmpl.body_markdown
        );
        let audit_hash = statera_pqc::sha3_256_hex(signed_doc_text.as_bytes());
        let real_mldsa_sig = self.sign_export_mldsa65(signed_doc_text.as_bytes())?;
        let pdf = crate::german::render_pades_signed_pdf(&crate::german::PadesSignSpec {
            title: req.title.clone(),
            company_name: company_label.clone(),
            body_markdown: tmpl.body_markdown,
            signer_name: req.signer_name.clone(),
            signer_email: req.signer_email.clone(),
            signed_at_utc: signed_at.clone(),
            signature_text: req.signature_text.clone(),
            countersigner_name: Some(countersigner_name.trim().to_owned()),
            document_sha3_hex: audit_hash.clone(),
            ml_dsa_65_sig_hex: real_mldsa_sig,
            tsa_timestamp_utc: None,
        });
        let prev_doc_id = req.vault_doc_id;
        let mut written_disk_path: Option<String> = None;
        let res = self.run_atomic_tx("reseal_countersigned_sign_pdf", |db| {
            let doc_res = db.ingest_and_autosort_document(
                company_id,
                vault_root,
                &crate::slice8::DocIngestRequest {
                    original_filename: format!("countersigned_{}_{}.pdf", req.id, req.token),
                    raw_bytes: pdf,
                    text_override: Some(signed_doc_text),
                    hint: Some(statera_core::docvault::ClassifierHint {
                        category: Some("contract_lease".to_owned()),
                        venue: Some(company_label),
                        counterparty: Some(req.signer_name.clone()),
                        doc_date: Some(crate::slice9::rfc3339_to_berlin_date(&signed_at)),
                        doc_ref: Some(format!("SIGN-{}-CS", req.id)),
                        summary: Some(format!("Countersigned contract: {} ({} / {})", req.title, req.signer_name, countersigner_name.trim())),
                    }),
                    classifier_source: "esign-ml-dsa-65-countersigned".to_owned(),
                },
            )?;
            written_disk_path = doc_res.written_disk_path;
            db.conn_ref().execute(
                "UPDATE sign_requests SET vault_doc_id = ?1, audit_hash_hex = ?2 WHERE id = ?3 AND company_id = ?4",
                params![to_i64(doc_res.document.id)?, audit_hash, to_i64(request_id)?, to_i64(company_id)?],
            )?;
            if let Some(old_id) = prev_doc_id
                && old_id != doc_res.document.id
            {
                let out = db.mutate_doc_vault(
                    company_id,
                    old_id,
                    statera_core::docvault::DocMutation::Supersede,
                    Some(doc_res.document.id),
                )?;
                if out != statera_core::docvault::DocMutationOutcome::Allowed {
                    return Err(StoreError::Integrity(format!("GoBD supersede denied for doc #{old_id}: {out:?}")));
                }
            }
            Ok(())
        });
        if res.is_err() && let Some(path) = written_disk_path {
            let _ = std::fs::remove_file(path);
        }
        res
    }

    pub fn list_sign_extras(&self) -> Result<HashMap<u64, SignExtraRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT request_id, signature_image_b64, countersigner_name, countersigned_at FROM sign_countersign",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut map = HashMap::new();
        for item in rows {
            let (rid, img, cs_name, cs_at) = item?;
            map.insert(
                to_u64(rid)?,
                SignExtraRow {
                    signature_image_b64: img,
                    countersigner_name: cs_name,
                    countersigned_at: cs_at,
                },
            );
        }
        Ok(map)
    }

    /// Reads `expected_close` and `lost_reason` directly from unified `crm_opportunities` (`D6`).
    pub fn list_opp_extras(&self) -> Result<HashMap<u64, (String, String)>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, expected_close, lost_reason FROM crm_opportunities",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut map = HashMap::new();
        for item in rows {
            let (oid, close, reason) = item?;
            map.insert(to_u64(oid)?, (close, reason));
        }
        Ok(map)
    }
}

//! Auto-sorting & auto-renaming `GoBD` Document Vault (`SQLite FTS5` + `ML-DSA-65`).

use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::docvault::{
    DocCategory, DocIngestOutcome, DocMutation, DocMutationOutcome, classify_and_plan_document,
    evaluate_doc_ingest, evaluate_doc_mutation, is_canonical_rel_path_safe,
};
use statera_core::CompanyId;
use statera_pqc::{sha3_256_hex, sign_detached};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice8::{DocIngestRequest, DocIngestResult, DocVaultRow};

/// Extract searchable text from uploaded/dropped document bytes (`pdftotext`, pure-Rust PDF
/// `FlateDecode`, `tesseract` OCR for images, or UTF-8 text).
pub fn extract_text_from_bytes(filename: &str, raw_bytes: &[u8]) -> String {
    crate::slice8::pdf_ocr::extract_text_smart(filename, raw_bytes)
}

fn sanitize_fts_query(q: &str) -> String {
    let tokens: Vec<String> = q
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
        .filter(|t| t.len() >= 2)
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect();
    tokens.join(" OR ")
}

impl StateraDb {
    fn known_venue_names(&self, company_id: CompanyId) -> Result<(Vec<String>, String), StoreError> {
        let company = self.company_name(company_id)?;
        let mut venues = Vec::new();
        let mut stmt = self.conn_ref().prepare(
            "SELECT DISTINCT venue_name FROM hospitality_venues WHERE company_id = ?1 ORDER BY venue_name ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| r.get::<_, String>(0))?;
        for r in rows {
            venues.push(r?);
        }
        Ok((venues, company))
    }

    fn row_to_doc(
        company_id: CompanyId,
        r: &rusqlite::Row<'_>,
    ) -> rusqlite::Result<DocVaultRow> {
        let id_i: i64 = r.get(0)?;
        let sha3_256: String = r.get(1)?;
        let original_name: String = r.get(2)?;
        let canonical_filename: String = r.get(3)?;
        let canonical_rel_path: String = r.get(4)?;
        let cat_s: String = r.get(5)?;
        let folder: String = r.get(6)?;
        let venue: String = r.get(7)?;
        let counterparty: String = r.get(8)?;
        let doc_date: String = r.get(9)?;
        let doc_ref: String = r.get(10)?;
        let amount_i: i64 = r.get(11)?;
        let retention_i: i64 = r.get(12)?;
        let locked_i: i64 = r.get(13)?;
        let sup_i: Option<i64> = r.get(14)?;
        let summary: String = r.get(15)?;
        let classifier_source: String = r.get(16)?;
        let sig_hex: String = r.get(17)?;
        let created_at: String = r.get(18)?;
        let linked_booking_id: Option<u64> = r.get::<_, Option<i64>>(19).ok().flatten().and_then(|v| u64::try_from(v).ok());
        let linked_contact_id: Option<u64> = r.get::<_, Option<i64>>(20).ok().flatten().and_then(|v| u64::try_from(v).ok());
        Ok(DocVaultRow {
            id: u64::try_from(id_i).unwrap_or(0), company_id, sha3_256, original_name,
            canonical_filename, canonical_rel_path, category: DocCategory::parse(&cat_s),
            folder, venue, counterparty, doc_date, doc_ref,
            amount_minor: u64::try_from(amount_i).unwrap_or(0),
            retention_years: u32::try_from(retention_i).unwrap_or(10),
            gobd_locked: locked_i != 0, superseded_by_id: sup_i.and_then(|v| u64::try_from(v).ok()),
            summary, classifier_source, ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(),
            created_at, linked_booking_id, linked_contact_id,
        })
    }

    /// Ingest a raw document, auto-classify its content, auto-rename it into the canonical
    /// `GoBD` folder hierarchy, sign it with `ML-DSA-65`, index it in `SQLite FTS5`, and
    /// optionally write the physical sorted copy under `vault_root`.
    pub fn ingest_and_autosort_document(
        &mut self,
        company_id: CompanyId,
        vault_root: Option<&Path>,
        req: &DocIngestRequest,
    ) -> Result<DocIngestResult, StoreError> {
        let sha3_hex = sha3_256_hex(&req.raw_bytes);
        let extracted = req
            .text_override
            .clone()
            .unwrap_or_else(|| extract_text_from_bytes(&req.original_filename, &req.raw_bytes));

        let (venues, company_name) = self.known_venue_names(company_id)?;
        let today = crate::slice9::berlin_today_and_hhmm().0;
        let plan = classify_and_plan_document(
            &req.original_filename,
            &extracted,
            &sha3_hex,
            &venues,
            &company_name,
            &today,
            req.hint.as_ref(),
        );

        let existing: Option<DocVaultRow> = self
            .conn_ref()
            .query_row(
                "SELECT id, sha3_256, original_name, canonical_filename, canonical_rel_path,
                        category, folder, venue, counterparty, doc_date, doc_ref, amount_minor,
                        retention_years, gobd_locked, superseded_by_id, summary,
                        classifier_source, ml_dsa_sig_hex, created_at
                 FROM doc_vault WHERE company_id = ?1 AND sha3_256 = ?2",
                params![to_i64(company_id)?, sha3_hex],
                |r| Self::row_to_doc(company_id, r),
            )
            .optional()?;

        let path_safe = plan.path_safe && is_canonical_rel_path_safe(&plan.canonical_rel_path);
        if let Some(doc) = existing {
            let outcome = evaluate_doc_ingest(true, path_safe, true);
            if outcome == DocIngestOutcome::DuplicateExisting {
                // Heal missing physical file for a pre-existing committed GoBD record without
                // returning `written_disk_path` so caller rollbacks NEVER delete a committed artifact.
                if let Some(root) = vault_root && is_canonical_rel_path_safe(&doc.canonical_rel_path) && doc.sha3_256 == sha3_hex {
                    let target = root.join(&doc.canonical_rel_path);
                    if !target.is_file() {
                        if let Some(parent) = target.parent() { std::fs::create_dir_all(parent).map_err(|e| StoreError::Io(format!("heal vault dir: {e}")))?; }
                        std::fs::write(&target, &req.raw_bytes).map_err(|e| StoreError::Io(format!("heal vault file: {e}")))?;
                    }
                }
                return Ok(DocIngestResult { outcome, document: doc, written_disk_path: None });
            }
        }
        let signer = self.audit_signer()?;
        let sig_preimage = format!(
            "doc.vault.v1|{company_id}|{sha3_hex}|{}|{}|{}",
            plan.canonical_rel_path,
            plan.category.as_str(),
            plan.retention_years
        );
        let sig_hex = sign_detached(&signer.keypair, sig_preimage.as_bytes())?;
        let outcome = evaluate_doc_ingest(false, path_safe, !sig_hex.is_empty());
        if outcome != DocIngestOutcome::Stored {
            return Err(StoreError::Integrity(format!(
                "document ingestion rejected by vault safety rule: {outcome:?}"
            )));
        }

        let now = Utc::now().to_rfc3339();
        let source = if req.classifier_source.trim().is_empty() {
            "builtin"
        } else {
            req.classifier_source.trim()
        };
        let tx = self.conn_mut().savepoint()?;
        tx.execute(
            "INSERT INTO doc_vault (
                company_id, sha3_256, original_name, canonical_filename, canonical_rel_path,
                category, folder, venue, counterparty, doc_date, doc_ref, amount_minor,
                retention_years, gobd_locked, superseded_by_id, summary, extracted_text,
                classifier_source, ml_dsa_sig_hex, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1, NULL, ?14, ?15, ?16, ?17, ?18)",
            params![
                to_i64(company_id)?,
                sha3_hex,
                req.original_filename.trim(),
                plan.canonical_filename,
                plan.canonical_rel_path,
                plan.category.as_str(),
                plan.folder,
                plan.venue_slug,
                plan.counterparty_slug,
                plan.doc_date,
                plan.doc_ref,
                to_i64(plan.amount_minor)?,
                i64::from(plan.retention_years),
                plan.summary,
                extracted,
                source,
                sig_hex,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
            "INSERT INTO doc_vault_fts
             (doc_id, company_id, original_name, canonical_rel_path, category, venue, counterparty, doc_ref, summary, extracted_text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                to_i64(id)?,
                to_i64(company_id)?,
                req.original_filename.trim(),
                plan.canonical_rel_path,
                plan.category.as_str(),
                plan.venue_slug,
                plan.counterparty_slug,
                plan.doc_ref,
                plan.summary,
                extracted
            ],
        )?;
        let audit = format!(
            "doc.vault.ingest|id={id}|sha3={}|from={}|to={}|cat={}|ret={}y",
            &sha3_hex[..16],
            req.original_filename.trim(),
            plan.canonical_rel_path,
            plan.category.as_str(),
            plan.retention_years
        );
        signer.append_tx_company(&tx, company_id, "doc.vault.ingest", audit.as_bytes())?;
        // Write vault file only after all DB constraints & audit appends succeed; remove if commit fails.
        let (written_disk_path, cleanup_dest) = if let Some(root) = vault_root {
            let dest = root.join(&plan.canonical_rel_path);
            let existed_before = dest.exists();
            if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent).map_err(|e| StoreError::Io(format!("vault mkdir failed: {e}")))?; }
            std::fs::write(&dest, &req.raw_bytes).map_err(|e| StoreError::Io(format!("vault write failed: {e}")))?;
            let tracked = (!existed_before).then_some(dest);
            (tracked.as_ref().map(|p| p.display().to_string()), tracked)
        } else { (None, None) };
        if let Err(e) = tx.commit() {
            if let Some(dest) = cleanup_dest { let _ = std::fs::remove_file(dest); }
            return Err(e.into());
        }
        if let Some(dest) = cleanup_dest { self.track_pending_vault_file(dest); }

        Ok(DocIngestResult {
            outcome,
            document: DocVaultRow {
                id, company_id, sha3_256: sha3_hex, original_name: req.original_filename.trim().to_owned(),
                canonical_filename: plan.canonical_filename, canonical_rel_path: plan.canonical_rel_path,
                category: plan.category, folder: plan.folder, venue: plan.venue_slug,
                counterparty: plan.counterparty_slug, doc_date: plan.doc_date, doc_ref: plan.doc_ref,
                amount_minor: plan.amount_minor, retention_years: plan.retention_years, gobd_locked: true,
                superseded_by_id: None, summary: plan.summary, classifier_source: source.to_owned(),
                ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(), created_at: now,
                linked_booking_id: None, linked_contact_id: None,
            },
            written_disk_path,
        })
    }

    pub fn get_doc_vault_row(&self, company_id: CompanyId, doc_id: u64) -> Result<Option<DocVaultRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, sha3_256, original_name, canonical_filename, canonical_rel_path,
                        category, folder, venue, counterparty, doc_date, doc_ref, amount_minor,
                        retention_years, gobd_locked, superseded_by_id, summary,
                        classifier_source, ml_dsa_sig_hex, created_at, linked_booking_id, linked_contact_id
                 FROM doc_vault WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(doc_id)?],
                |r| Self::row_to_doc(company_id, r),
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_doc_vault(&self, company_id: CompanyId) -> Result<Vec<DocVaultRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, sha3_256, original_name, canonical_filename, canonical_rel_path,
                    category, folder, venue, counterparty, doc_date, doc_ref, amount_minor,
                    retention_years, gobd_locked, superseded_by_id, summary,
                    classifier_source, ml_dsa_sig_hex, created_at, linked_booking_id, linked_contact_id
             FROM doc_vault WHERE company_id = ?1 ORDER BY canonical_rel_path ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Self::row_to_doc(company_id, r)
        })?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item?);
        }
        Ok(out)
    }

    /// Full-text search across the auto-sorted Document Vault (`SQLite FTS5` with `LIKE` fallback).
    pub fn search_doc_vault(
        &self,
        company_id: CompanyId,
        query: &str,
    ) -> Result<Vec<DocVaultRow>, StoreError> {
        self.search_doc_vault_filtered(company_id, query, false)
    }

    pub fn search_doc_vault_filtered(
        &self,
        company_id: CompanyId,
        query: &str,
        exclude_non_fiscal_pii: bool,
    ) -> Result<Vec<DocVaultRow>, StoreError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            let mut rows = self.list_doc_vault(company_id)?;
            if exclude_non_fiscal_pii {
                rows.retain(|d| !statera_core::docvault::is_non_fiscal_restricted_doc_category(d.category.as_str()));
            }
            return Ok(rows);
        }
        let cat_guard = if exclude_non_fiscal_pii {
            " AND d.category NOT IN ('payroll_hr','contract_lease','event_banquet','general')"
        } else { "" };
        let fts_q = sanitize_fts_query(trimmed);
        let mut out = Vec::new();
        let fts_sql = format!(
            "SELECT d.id, d.sha3_256, d.original_name, d.canonical_filename, d.canonical_rel_path,
                    d.category, d.folder, d.venue, d.counterparty, d.doc_date, d.doc_ref, d.amount_minor,
                    d.retention_years, d.gobd_locked, d.superseded_by_id, d.summary,
                    d.classifier_source, d.ml_dsa_sig_hex, d.created_at, d.linked_booking_id, d.linked_contact_id
             FROM doc_vault d INNER JOIN doc_vault_fts f ON f.doc_id = d.id
             WHERE d.company_id = ?1{cat_guard} AND doc_vault_fts MATCH ?2 ORDER BY rank ASC LIMIT 50"
        );
        if !fts_q.is_empty()
            && let Ok(mut stmt) = self.conn_ref().prepare(&fts_sql)
            && let Ok(rows) = stmt.query_map(params![to_i64(company_id)?, fts_q], |r| Self::row_to_doc(company_id, r))
        {
            for item in rows { out.push(item?); }
        }
        if !out.is_empty() { return Ok(out); }
        let like = format!("%{trimmed}%");
        let like_sql = format!(
            "SELECT d.id, d.sha3_256, d.original_name, d.canonical_filename, d.canonical_rel_path,
                    d.category, d.folder, d.venue, d.counterparty, d.doc_date, d.doc_ref, d.amount_minor,
                    d.retention_years, d.gobd_locked, d.superseded_by_id, d.summary,
                    d.classifier_source, d.ml_dsa_sig_hex, d.created_at, d.linked_booking_id, d.linked_contact_id
             FROM doc_vault d
             WHERE d.company_id = ?1{cat_guard} AND (
                 d.original_name LIKE ?2 OR d.canonical_rel_path LIKE ?2 OR d.venue LIKE ?2
                 OR d.counterparty LIKE ?2 OR d.doc_ref LIKE ?2 OR d.summary LIKE ?2 OR d.extracted_text LIKE ?2
             ) ORDER BY d.id DESC LIMIT 50"
        );
        let mut stmt = self.conn_ref().prepare(&like_sql)?;
        let rows = stmt.query_map(params![to_i64(company_id)?, like], |r| Self::row_to_doc(company_id, r))?;
        for item in rows { out.push(item?); }
        Ok(out)
    }

    /// Enforce Lean-proved `GoBD` immutability on a vaulted document (`delete`/`overwrite`
    /// denied while locked; `supersede` allowed only with `ML-DSA-65` audit signature).
    pub fn mutate_doc_vault(
        &mut self,
        company_id: CompanyId,
        doc_id: u64,
        op: DocMutation,
        superseded_by_id: Option<u64>,
    ) -> Result<DocMutationOutcome, StoreError> {
        let locked_i: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT gobd_locked FROM doc_vault WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(doc_id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(lk) = locked_i else {
            return Err(StoreError::NotFound(format!("doc_vault id {doc_id}")));
        };
        let signer = self.audit_signer()?;
        let sig = sign_detached(&signer.keypair, format!("doc.mut|{doc_id}|{op:?}").as_bytes())?;
        let outcome = evaluate_doc_mutation(lk != 0, !sig.is_empty(), op);
        if outcome == DocMutationOutcome::Allowed && op == DocMutation::Supersede {
            let tx = self.conn_mut().savepoint()?;
            tx.execute(
                "UPDATE doc_vault SET superseded_by_id = ?1 WHERE company_id = ?2 AND id = ?3",
                params![
                    superseded_by_id.map(to_i64).transpose()?,
                    to_i64(company_id)?,
                    to_i64(doc_id)?
                ],
            )?;
            let audit = format!("doc.vault.supersede|id={doc_id}|by={superseded_by_id:?}");
            signer.append_tx_company(&tx, company_id, "doc.vault.supersede", audit.as_bytes())?;
            tx.commit()?;
        }
        Ok(outcome)
    }

    /// Re-run the upgraded German `GoBD` classifier over existing `general` (`09_Sonstiges`)
    /// documents' metadata (`category`, `folder`, `retention_years`) without mutating any
    /// immutable `SHA3-256` original file, re-signing `ml_dsa_sig_hex`, syncing `doc_vault_fts`,
    /// preserving custom summaries, and recording an `ML-DSA-65` audit chain entry.
    pub fn reclassify_general_documents(&mut self, company_id: CompanyId) -> Result<(u64, u64), StoreError> {
        struct ReclassifyDocRow {
            id: i64, orig: String, text: String, sha3: String, doc_date: String,
            rel_path: String, venue: String, counterparty: String, doc_ref: String, summary: String,
        }
        let cid = to_i64(company_id)?;
        let (known_venues, default_venue) = self.known_venue_names(company_id)?;
        let rows: Vec<ReclassifyDocRow> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT id, original_name, extracted_text, sha3_256, doc_date,
                        canonical_rel_path, venue, counterparty, doc_ref, summary
                 FROM doc_vault
                 WHERE company_id = ?1 AND category = 'general' AND gobd_locked = 0",
            )?;
            stmt.query_map(params![cid], |r| {
                Ok(ReclassifyDocRow {
                    id: r.get(0)?, orig: r.get(1)?, text: r.get(2)?, sha3: r.get(3)?, doc_date: r.get(4)?,
                    rel_path: r.get(5)?, venue: r.get(6)?, counterparty: r.get(7)?, doc_ref: r.get(8)?, summary: r.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
        };
        let inspected = u64::try_from(rows.len()).unwrap_or(0);
        if rows.is_empty() {
            return Ok((0, 0));
        }
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        let mut updated = 0_u64;
        for row in rows {
            let (id, orig, text, sha3, doc_date, rel_path, venue, counterparty, doc_ref, cur_summary) = (
                row.id, row.orig, row.text, row.sha3, row.doc_date,
                row.rel_path, row.venue, row.counterparty, row.doc_ref, row.summary,
            );
            let plan = classify_and_plan_document(
                &orig, &text, &sha3, &known_venues, &default_venue, &doc_date, None,
            );
            if plan.category != DocCategory::General {
                let keep_custom = !cur_summary.trim().is_empty()
                    && !cur_summary.starts_with("general ")
                    && !cur_summary.starts_with("General ")
                    && !cur_summary.starts_with("Dokument (")
                    && !cur_summary.starts_with("Auto-classified");
                let new_summary = if keep_custom { cur_summary } else { plan.summary };
                let sig_preimage = format!(
                    "doc.vault.v1|{company_id}|{sha3}|{rel_path}|{}|{}",
                    plan.category.as_str(),
                    plan.retention_years
                );
                let new_sig = sign_detached(&signer.keypair, sig_preimage.as_bytes())?;
                tx.execute(
                    "UPDATE doc_vault
                     SET category = ?2, folder = ?3, retention_years = ?4,
                         summary = ?5, ml_dsa_sig_hex = ?6
                     WHERE id = ?1 AND company_id = ?7",
                    params![
                        id,
                        plan.category.as_str(),
                        plan.folder,
                        i64::from(plan.retention_years),
                        new_summary,
                        new_sig,
                        cid,
                    ],
                )?;
                tx.execute(
                    "DELETE FROM doc_vault_fts WHERE doc_id = ?1 AND company_id = ?2",
                    params![id, cid],
                )?;
                tx.execute(
                    "INSERT INTO doc_vault_fts
                     (doc_id, company_id, original_name, canonical_rel_path, category, venue, counterparty, doc_ref, summary, extracted_text)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        id, cid, orig, rel_path, plan.category.as_str(),
                        venue, counterparty, doc_ref, new_summary, text,
                    ],
                )?;
                updated += 1;
            }
        }
        if updated > 0 {
            let audit = format!("doc.vault.reclassify|company={company_id}|inspected={inspected}|updated={updated}");
            signer.append_tx_company(&tx, company_id, "doc.vault.reclassify", audit.as_bytes())?;
        }
        tx.commit()?;
        Ok((inspected, updated))
    }
}

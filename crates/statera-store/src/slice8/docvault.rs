//! Auto-sorting & auto-renaming `GoBD` Document Vault (`SQLite FTS5` + `ML-DSA-65`).

use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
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
        Ok(DocVaultRow {
            id: u64::try_from(id_i).unwrap_or(0),
            company_id,
            sha3_256,
            original_name,
            canonical_filename,
            canonical_rel_path,
            category: DocCategory::parse(&cat_s),
            folder,
            venue,
            counterparty,
            doc_date,
            doc_ref,
            amount_minor: u64::try_from(amount_i).unwrap_or(0),
            retention_years: u32::try_from(retention_i).unwrap_or(10),
            gobd_locked: locked_i != 0,
            superseded_by_id: sup_i.and_then(|v| u64::try_from(v).ok()),
            summary,
            classifier_source,
            ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(),
            created_at,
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
        let today = Utc::now().format("%Y-%m-%d").to_string();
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

        let signer = self.audit_signer()?;
        let sig_preimage = format!(
            "doc.vault.v1|{company_id}|{sha3_hex}|{}|{}|{}",
            plan.canonical_rel_path,
            plan.category.as_str(),
            plan.retention_years
        );
        let sig_hex = sign_detached(&signer.keypair, sig_preimage.as_bytes())?;
        let path_safe = plan.path_safe && is_canonical_rel_path_safe(&plan.canonical_rel_path);
        let outcome = evaluate_doc_ingest(existing.is_some(), path_safe, !sig_hex.is_empty());

        if outcome == DocIngestOutcome::DuplicateExisting
            && let Some(doc) = existing
        {
            return Ok(DocIngestResult {
                outcome,
                document: doc,
                written_disk_path: None,
            });
        }
        if outcome != DocIngestOutcome::Stored {
            return Err(StoreError::Integrity(format!(
                "document ingestion rejected by Lean invariant: {outcome:?}"
            )));
        }

        let written_disk_path = if let Some(root) = vault_root {
            let dest = root.join(&plan.canonical_rel_path);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| StoreError::Integrity(format!("vault mkdir failed: {e}")))?;
            }
            std::fs::write(&dest, &req.raw_bytes)
                .map_err(|e| StoreError::Integrity(format!("vault write failed: {e}")))?;
            Some(dest.display().to_string())
        } else {
            None
        };

        let now = Utc::now().to_rfc3339();
        let source = if req.classifier_source.trim().is_empty() {
            "builtin"
        } else {
            req.classifier_source.trim()
        };
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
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
        signer.append_tx(&tx, "doc.vault.ingest", audit.as_bytes())?;
        tx.commit()?;

        Ok(DocIngestResult {
            outcome,
            document: DocVaultRow {
                id,
                company_id,
                sha3_256: sha3_hex,
                original_name: req.original_filename.trim().to_owned(),
                canonical_filename: plan.canonical_filename,
                canonical_rel_path: plan.canonical_rel_path,
                category: plan.category,
                folder: plan.folder,
                venue: plan.venue_slug,
                counterparty: plan.counterparty_slug,
                doc_date: plan.doc_date,
                doc_ref: plan.doc_ref,
                amount_minor: plan.amount_minor,
                retention_years: plan.retention_years,
                gobd_locked: true,
                superseded_by_id: None,
                summary: plan.summary,
                classifier_source: source.to_owned(),
                ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(),
                created_at: now,
            },
            written_disk_path,
        })
    }

    pub fn list_doc_vault(&self, company_id: CompanyId) -> Result<Vec<DocVaultRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, sha3_256, original_name, canonical_filename, canonical_rel_path,
                    category, folder, venue, counterparty, doc_date, doc_ref, amount_minor,
                    retention_years, gobd_locked, superseded_by_id, summary,
                    classifier_source, ml_dsa_sig_hex, created_at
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
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.list_doc_vault(company_id);
        }
        let fts_q = sanitize_fts_query(trimmed);
        let mut out = Vec::new();
        if !fts_q.is_empty()
            && let Ok(mut stmt) = self.conn_ref().prepare(
                "SELECT d.id, d.sha3_256, d.original_name, d.canonical_filename, d.canonical_rel_path,
                        d.category, d.folder, d.venue, d.counterparty, d.doc_date, d.doc_ref, d.amount_minor,
                        d.retention_years, d.gobd_locked, d.superseded_by_id, d.summary,
                        d.classifier_source, d.ml_dsa_sig_hex, d.created_at
                 FROM doc_vault d
                 INNER JOIN doc_vault_fts f ON f.doc_id = d.id
                 WHERE d.company_id = ?1 AND doc_vault_fts MATCH ?2
                 ORDER BY rank ASC LIMIT 50",
            )
            && let Ok(rows) = stmt.query_map(params![to_i64(company_id)?, fts_q], |r| {
                Self::row_to_doc(company_id, r)
            })
        {
            for item in rows {
                out.push(item?);
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
        let like = format!("%{trimmed}%");
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, sha3_256, original_name, canonical_filename, canonical_rel_path,
                    category, folder, venue, counterparty, doc_date, doc_ref, amount_minor,
                    retention_years, gobd_locked, superseded_by_id, summary,
                    classifier_source, ml_dsa_sig_hex, created_at
             FROM doc_vault
             WHERE company_id = ?1 AND (
                 original_name LIKE ?2 OR canonical_rel_path LIKE ?2 OR venue LIKE ?2
                 OR counterparty LIKE ?2 OR doc_ref LIKE ?2 OR summary LIKE ?2
                 OR extracted_text LIKE ?2
             )
             ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, like], |r| {
            Self::row_to_doc(company_id, r)
        })?;
        for item in rows {
            out.push(item?);
        }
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
            let tx = self
                .conn_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "UPDATE doc_vault SET superseded_by_id = ?1 WHERE company_id = ?2 AND id = ?3",
                params![
                    superseded_by_id.map(to_i64).transpose()?,
                    to_i64(company_id)?,
                    to_i64(doc_id)?
                ],
            )?;
            let audit = format!("doc.vault.supersede|id={doc_id}|by={superseded_by_id:?}");
            signer.append_tx(&tx, "doc.vault.supersede", audit.as_bytes())?;
            tx.commit()?;
        }
        Ok(outcome)
    }

    /// Re-run the upgraded German `GoBD` classifier over existing `general` (`09_Sonstiges`)
    /// documents' metadata (`category`, `folder`, `retention_years`) without touching or
    /// mutating any immutable `SHA3-256` original file, recording an `ML-DSA-65` audit entry.
    pub fn reclassify_general_documents(&mut self, company_id: CompanyId) -> Result<(u64, u64), StoreError> {
        let cid = to_i64(company_id)?;
        let (known_venues, default_venue) = self.known_venue_names(company_id)?;
        let rows: Vec<(i64, String, String, String, String)> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT id, original_name, extracted_text, sha3_256, doc_date
                 FROM doc_vault
                 WHERE company_id = ?1 AND category = 'general'",
            )?;
            stmt.query_map(params![cid], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<Result<Vec<_>, _>>()?
        };
        let inspected = u64::try_from(rows.len()).unwrap_or(0);
        if rows.is_empty() {
            return Ok((0, 0));
        }
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut updated = 0_u64;
        for (id, orig, text, sha3, doc_date) in rows {
            let plan = classify_and_plan_document(
                &orig,
                &text,
                &sha3,
                &known_venues,
                &default_venue,
                &doc_date,
                None,
            );
            if plan.category != DocCategory::General {
                tx.execute(
                    "UPDATE doc_vault
                     SET category = ?2, folder = ?3, retention_years = ?4, summary = ?5
                     WHERE id = ?1",
                    params![
                        id,
                        plan.category.as_str(),
                        plan.folder,
                        i64::from(plan.retention_years),
                        plan.summary
                    ],
                )?;
                updated += 1;
            }
        }
        if updated > 0 {
            let audit = format!("doc.vault.reclassify|company={company_id}|inspected={inspected}|updated={updated}");
            signer.append_tx(&tx, "doc.vault.reclassify", audit.as_bytes())?;
        }
        tx.commit()?;
        Ok((inspected, updated))
    }
}

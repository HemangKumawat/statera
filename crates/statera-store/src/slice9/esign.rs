//! E-Signature templates, multi-company `/sign/:token` lookup, completion, and `GoBD` auto-archiving.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::docvault::ClassifierHint;
use statera_core::CompanyId;
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice8::DocIngestRequest;
use crate::slice9::{SignRequestRow, SignTemplateRow};

impl StateraDb {
    pub fn upsert_sign_template(
        &mut self,
        company_id: CompanyId,
        title: &str,
        category: &str,
        body_markdown: &str,
        fields_json: &str,
    ) -> Result<SignTemplateRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO sign_templates (company_id, title, category, body_markdown, fields_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, title) DO UPDATE SET
               category = excluded.category, body_markdown = excluded.body_markdown, fields_json = excluded.fields_json",
            params![to_i64(company_id)?, title, category, body_markdown, fields_json, now],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM sign_templates WHERE company_id = ?1 AND title = ?2",
            params![to_i64(company_id)?, title],
            |r| r.get(0),
        )?;
        Ok(SignTemplateRow {
            id: to_u64(id)?,
            company_id,
            title: title.to_owned(),
            category: category.to_owned(),
            body_markdown: body_markdown.to_owned(),
            fields_json: fields_json.to_owned(),
            created_at: now,
        })
    }

    pub fn list_sign_templates(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<SignTemplateRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, title, category, body_markdown, fields_json, created_at
             FROM sign_templates WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, title, category, body_markdown, fields_json, created_at) = item?;
            out.push(SignTemplateRow {
                id: to_u64(id)?,
                company_id,
                title,
                category,
                body_markdown,
                fields_json,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn create_sign_request(
        &mut self,
        company_id: CompanyId,
        template_id: u64,
        title: &str,
        signer_name: &str,
        signer_email: &str,
        opportunity_id: Option<u64>,
    ) -> Result<SignRequestRow, StoreError> {
        let tmpl_body: Option<String> = self.conn_ref().query_row(
            "SELECT body_markdown FROM sign_templates WHERE id = ?1 AND company_id = ?2",
            params![to_i64(template_id)?, to_i64(company_id)?],
            |r| r.get(0),
        ).optional()?;
        let Some(frozen_body) = tmpl_body else {
            return Err(StoreError::NotFound(format!("sign template #{template_id}")));
        };
        let now = Utc::now().to_rfc3339();
        let token = statera_pqc::random_token_hex(16)?;
        let signer = self.audit_signer()?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO sign_requests
             (company_id, template_id, title, signer_name, signer_email, opportunity_id, token, status, signed_body_markdown, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'sent', ?8, ?9)",
            params![
                to_i64(company_id)?,
                to_i64(template_id)?,
                title,
                signer_name,
                signer_email,
                opportunity_id.map(to_i64).transpose()?,
                token,
                frozen_body,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("sign.request.create|id={id}|signer={signer_email}|title={title}");
        signer.append_tx_company(&tx, company_id, "sign.request.create", audit.as_bytes())?;
        tx.commit()?;
        Ok(SignRequestRow {
            id,
            company_id,
            template_id,
            title: title.to_owned(),
            signer_name: signer_name.to_owned(),
            signer_email: signer_email.to_owned(),
            opportunity_id,
            token,
            status: "sent".to_owned(),
            signature_text: String::new(),
            signed_at: None,
            audit_hash_hex: String::new(),
            vault_doc_id: None,
            created_at: now,
        })
    }

    pub fn list_sign_requests(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<SignRequestRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, template_id, title, signer_name, signer_email, opportunity_id, token,
                    status, signature_text, signed_at, audit_hash_hex, vault_doc_id, created_at
             FROM sign_requests WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, Option<i64>>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, template_id, title, signer_name, signer_email, opportunity_id, token, status, signature_text, signed_at, audit_hash_hex, vault_doc_id, created_at) = item?;
            out.push(SignRequestRow {
                id: to_u64(id)?,
                company_id,
                template_id: to_u64(template_id)?,
                title,
                signer_name,
                signer_email,
                opportunity_id: opportunity_id.map(to_u64).transpose()?,
                token,
                status,
                signature_text,
                signed_at,
                audit_hash_hex,
                vault_doc_id: vault_doc_id.map(to_u64).transpose()?,
                created_at,
            });
        }
        Ok(out)
    }

    /// Multi-company lookup by public signing token (no hardcoded company 1).
    pub fn get_sign_request_by_token(
        &self,
        token: &str,
    ) -> Result<Option<(SignRequestRow, SignTemplateRow)>, StoreError> {
        let req_row: Option<(SignRequestRow, String)> = self
            .conn_ref()
            .query_row(
                "SELECT id, company_id, template_id, title, signer_name, signer_email, opportunity_id,
                        token, status, signature_text, signed_at, audit_hash_hex, vault_doc_id, created_at,
                        COALESCE(signed_body_markdown, '')
                 FROM sign_requests WHERE token = ?1",
                params![token],
                |r| {
                    let id: i64 = r.get(0)?;
                    let cid: i64 = r.get(1)?;
                    let tid: i64 = r.get(2)?;
                    let opp: Option<i64> = r.get(6)?;
                    let vdoc: Option<i64> = r.get(12)?;
                    Ok((SignRequestRow {
                        id: u64::try_from(id).unwrap_or(0),
                        company_id: u64::try_from(cid).unwrap_or(1),
                        template_id: u64::try_from(tid).unwrap_or(0),
                        title: r.get(3)?,
                        signer_name: r.get(4)?,
                        signer_email: r.get(5)?,
                        opportunity_id: opp.and_then(|v| u64::try_from(v).ok()),
                        token: r.get(7)?,
                        status: r.get(8)?,
                        signature_text: r.get(9)?,
                        signed_at: r.get(10)?,
                        audit_hash_hex: r.get(11)?,
                        vault_doc_id: vdoc.and_then(|v| u64::try_from(v).ok()),
                        created_at: r.get(13)?,
                    }, r.get::<_, String>(14)?))
                },
            )
            .optional()?;
        let Some((req, snap_body)) = req_row else {
            return Ok(None);
        };
        let tmpls = self.list_sign_templates(req.company_id)?;
        let Some(mut tmpl) = tmpls.into_iter().find(|t| t.id == req.template_id) else {
            return Ok(None);
        };
        if !snap_body.is_empty() {
            tmpl.body_markdown = snap_body;
        }
        Ok(Some((req, tmpl)))
    }

    pub fn complete_sign_request(
        &mut self,
        token: &str,
        signer_name: &str,
        signature_text: &str,
        vault_root: Option<&std::path::Path>,
    ) -> Result<SignRequestRow, StoreError> {
        if signer_name.trim().is_empty() || signature_text.trim().is_empty() {
            return Err(StoreError::Integrity(
                "signer_name and signature_text must not be empty".to_owned(),
            ));
        }
        let Some((req, tmpl)) = self.get_sign_request_by_token(token)? else {
            return Err(StoreError::NotFound(format!("sign token {token}")));
        };
        if req.status == "signed" {
            return Ok(req);
        }
        let now = Utc::now().to_rfc3339();
        let company_label = self
            .company_name(req.company_id)
            .unwrap_or_else(|_| format!("Company-{}", req.company_id));
        let signed_doc_text = format!(
            "VERTRAG / SIGNED AGREEMENT\nTitle: {}\nTemplate: {}\nSigner: {} <{}>\nSigned At (UTC): {}\nElectronic Signature: {}\n\n---\n{}\n",
            req.title, tmpl.title, signer_name, req.signer_email, now, signature_text, tmpl.body_markdown
        );
        let audit_hash = sha3_256_hex(signed_doc_text.as_bytes());
        let real_mldsa_sig = self.sign_export_mldsa65(signed_doc_text.as_bytes())?;
        let body_snapshot = tmpl.body_markdown.clone();
        let pades_pdf = crate::german::render_pades_signed_pdf(&crate::german::PadesSignSpec {
            title: req.title.clone(),
            company_name: company_label.clone(),
            body_markdown: tmpl.body_markdown,
            signer_name: signer_name.to_owned(),
            signer_email: req.signer_email.clone(),
            signed_at_utc: now.clone(),
            signature_text: signature_text.to_owned(),
            countersigner_name: None,
            document_sha3_hex: audit_hash.clone(),
            ml_dsa_65_sig_hex: real_mldsa_sig,
            tsa_timestamp_utc: None,
        });
        let mut written_disk_path: Option<String> = None;
        let res = self.run_atomic_tx("complete_sign_request", |db| {
            let doc_res = db.ingest_and_autosort_document(
                req.company_id,
                vault_root,
                &DocIngestRequest {
                    original_filename: format!("signed_{}_{}.pdf", req.id, req.token),
                    raw_bytes: pades_pdf,
                    text_override: Some(signed_doc_text),
                    hint: Some(ClassifierHint {
                        category: Some("contract_lease".to_owned()),
                        venue: Some(company_label),
                        counterparty: Some(signer_name.to_owned()),
                        doc_date: Some(crate::slice9::rfc3339_to_berlin_date(&now)),
                        doc_ref: Some(format!("SIGN-{}", req.id)),
                        summary: Some(format!("Signed contract: {} ({})", req.title, signer_name)),
                    }),
                    classifier_source: "esign-ml-dsa-65".to_owned(),
                },
            )?;
            written_disk_path = doc_res.written_disk_path;
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            let updated_rows = tx.execute(
                "UPDATE sign_requests
                 SET status = 'signed', signer_name = ?1, signature_text = ?2, signed_at = ?3,
                     audit_hash_hex = ?4, vault_doc_id = ?5,
                     signed_body_markdown = CASE WHEN signed_body_markdown = '' THEN ?7 ELSE signed_body_markdown END
                 WHERE token = ?6 AND status != 'signed'",
                params![
                    signer_name,
                    signature_text,
                    now,
                    audit_hash,
                    to_i64(doc_res.document.id)?,
                    token,
                    body_snapshot
                ],
            )?;
            if updated_rows == 0 {
                return Err(StoreError::Conflict(format!("sign request #{} was already signed", req.id)));
            }
            let audit = format!(
                "sign.completed|id={}|signer={signer_name}|sha3={}|vault_doc={}",
                req.id,
                &audit_hash[..16],
                doc_res.document.id
            );
            signer.append_tx_company(&tx, req.company_id, "sign.completed", audit.as_bytes())?;
            tx.commit()?;
            let updated = db
                .list_sign_requests(req.company_id)?
                .into_iter()
                .find(|r| r.id == req.id)
                .ok_or_else(|| StoreError::NotFound(format!("sign request {}", req.id)))?;
            Ok(updated)
        });
        if res.is_err() && let Some(path) = written_disk_path {
            let _ = std::fs::remove_file(path);
        }
        res
    }
}

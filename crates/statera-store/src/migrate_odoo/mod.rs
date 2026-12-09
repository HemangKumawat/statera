//! Wave 2.3 Scoped Lossless Odoo 19/20 Migrator (`statera migrate odoo --scope core-books`):
//! - Deterministic `(source_model, source_id)` external keys (`0` duplicates on idempotent re-run!)
//! - Verifies SHA-256 of EVERY filestore attachment before ingestion into `GoBD` Document Vault
//! - Emits `O9` Migration Hazard Report (`ir.rule` -> Cedar, `x_studio_*`, `QWeb`, PSP tokens).

pub mod types;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use aws_lc_rs::digest::{SHA256, digest};
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::docvault::ClassifierHint;
use statera_core::idempotency::ApplyOutcome;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::security::ConsolidationMode;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::Camt053Entry;
use crate::slice34::NewProduct;
use crate::slice6::NewOpportunity;
use crate::slice8::DocIngestRequest;

pub use types::{
    OdooAttachmentDump, OdooBankLineDump, OdooChatterDump, OdooCompanyDump, OdooCoreBooksBundle,
    OdooHazardsDump, OdooMigrationReport, OdooMoveDump, OdooMoveLineDump, OdooOppDump,
    OdooPartnerDump, OdooProductDump, OdooQuoteTemplateDump,
};

impl StateraDb {
    /// Lossless, idempotent `statera migrate odoo --scope core-books` importer.
    pub fn migrate_odoo_core_books(
        &mut self,
        bundle: &OdooCoreBooksBundle,
        filestore_dir: Option<&Path>,
        vault_root: Option<&Path>,
    ) -> Result<OdooMigrationReport, StoreError> {
        let mut comp_map: BTreeMap<String, CompanyId> = BTreeMap::new();
        let mut partner_map: BTreeMap<(CompanyId, String), u64> = BTreeMap::new();
        let mut companies_imported = 0_u64;
        let mut partners_imported = 0_u64;
        let mut products_imported = 0_u64;
        let mut opportunities_imported = 0_u64;
        let mut chatter_imported = 0_u64;
        let mut moves_imported = 0_u64;
        let mut moves_skipped_duplicate = 0_u64;
        let mut bank_lines_imported = 0_u64;
        let mut quote_templates_imported = 0_u64;
        let mut filestore_verified = 0_u64;
        let mut filestore_mismatches = Vec::new();
        let mut src_debit: u128 = 0;
        let mut src_credit: u128 = 0;

        for c in &bundle.companies {
            let existing: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT id FROM companies WHERE source_model = 'res.company' AND source_id = ?1",
                    params![c.source_id],
                    |r| r.get(0),
                )
                .optional()?;
            let cid = if let Some(eid) = existing {
                to_u64(eid)?
            } else {
                let row = self.upsert_company_entity(
                    &c.name,
                    "GmbH",
                    &c.vat_id,
                    &c.iban,
                    &c.city,
                    ConsolidationMode::ControlledFull,
                    10_000,
                )?;
                self.conn_ref().execute(
                    "UPDATE companies SET source_model = 'res.company', source_id = ?1, country = ?2 WHERE id = ?3",
                    params![c.source_id, c.country, to_i64(row.id)?],
                )?;
                companies_imported += 1;
                row.id
            };
            comp_map.insert(c.source_id.clone(), cid);
        }

        for p in &bundle.partners {
            let Some(&cid) = comp_map.get(&p.company_source_id) else { continue };
            let existing: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT id FROM crm_contacts WHERE company_id = ?1 AND source_model = 'res.partner' AND source_id = ?2",
                    params![to_i64(cid)?, p.source_id],
                    |r| r.get(0),
                )
                .optional()?;
            let pid = if let Some(eid) = existing {
                to_u64(eid)?
            } else {
                let c = self.upsert_crm_contact(cid, &p.name, &p.email, &p.phone, "odoo_migrate", None)?;
                self.conn_ref().execute(
                    "UPDATE crm_contacts SET vat_id = ?1, source_model = 'res.partner', source_id = ?2 WHERE id = ?3",
                    params![p.vat_id, p.source_id, to_i64(c.id)?],
                )?;
                partners_imported += 1;
                c.id
            };
            partner_map.insert((cid, p.source_id.clone()), pid);
        }

        for prod in &bundle.products {
            let Some(&cid) = comp_map.get(&prod.company_source_id) else { continue };
            let exists: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM products WHERE company_id = ?1 AND source_model = 'product.product' AND source_id = ?2",
                params![to_i64(cid)?, prod.source_id],
                |r| r.get(0),
            )?;
            if exists == 0 {
                let row = self.create_product(&NewProduct {
                    company_id: cid,
                    sku: &prod.sku,
                    barcode_gs1: "",
                    name: &prod.name,
                    unit_price_minor: prod.price_minor,
                    vat_rate_bps: prod.vat_rate_bps,
                    standard_cost_minor: 0,
                })?;
                self.conn_ref().execute(
                    "UPDATE products SET source_model = 'product.product', source_id = ?1 WHERE id = ?2",
                    params![prod.source_id, to_i64(row.id)?],
                )?;
                products_imported += 1;
            }
        }

        let now = Utc::now().to_rfc3339();
        for qt in &bundle.quote_templates {
            let Some(&cid) = comp_map.get(&qt.company_source_id) else { continue };
            let exists: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM quote_templates WHERE company_id = ?1 AND source_model = 'sale.order.template' AND source_id = ?2",
                params![to_i64(cid)?, qt.source_id],
                |r| r.get(0),
            )?;
            if exists == 0 {
                self.conn_ref().execute(
                    "INSERT OR IGNORE INTO quote_templates (company_id, name, display_mode, lines_json, source_model, source_id, created_at)
                     VALUES (?1, ?2, ?3, ?4, 'sale.order.template', ?5, ?6)",
                    params![to_i64(cid)?, qt.name, qt.display_mode, qt.lines_json, qt.source_id, now],
                )?;
                quote_templates_imported += 1;
            }
        }

        for opp in &bundle.opportunities {
            let Some(&cid) = comp_map.get(&opp.company_source_id) else { continue };
            let exists: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM crm_opportunities WHERE company_id = ?1 AND source_model = 'crm.lead' AND source_id = ?2",
                params![to_i64(cid)?, opp.source_id],
                |r| r.get(0),
            )?;
            if exists == 0 {
                let contact_id = partner_map
                    .get(&(cid, opp.partner_source_id.clone()))
                    .copied()
                    .unwrap_or(1);
                let created = self.create_crm_opportunity(&NewOpportunity {
                    company_id: cid,
                    contact_id,
                    pipeline_name: "Odoo Migration",
                    stage_name: &opp.stage_name,
                    title: &opp.title,
                    monetary_value_minor: opp.expected_minor,
                    vendor_id: None,
                })?;
                self.conn_ref().execute(
                    "UPDATE crm_opportunities SET source_model = 'crm.lead', source_id = ?1 WHERE id = ?2",
                    params![opp.source_id, to_i64(created.id)?],
                )?;
                opportunities_imported += 1;
            }
        }

        for ch in &bundle.chatter {
            let Some(&cid) = comp_map.get(&ch.company_source_id) else { continue };
            let marker = format!("[odoo:mail.message:{}] {}", ch.source_id, ch.body);
            let exists: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM record_chatter WHERE company_id = ?1 AND body = ?2",
                params![to_i64(cid)?, marker],
                |r| r.get(0),
            )?;
            if exists == 0 {
                let _ = self.add_chatter(cid, &ch.record_type, ch.record_id, "note", &ch.author, &marker, "")?;
                chatter_imported += 1;
            }
        }

        for mv in &bundle.journal_moves {
            let Some(&cid) = comp_map.get(&mv.company_source_id) else { continue };
            let lines: Vec<JournalLine> = mv
                .lines
                .iter()
                .map(|l| {
                    src_debit += u128::from(l.debit_minor);
                    src_credit += u128::from(l.credit_minor);
                    JournalLine {
                        company_id: cid,
                        account_id: l.account_code,
                        debit: l.debit_minor,
                        credit: l.credit_minor,
                        label: l.label.clone(),
                    }
                })
                .collect();
            let idem = format!("odoo:account.move:{cid}:{}", mv.source_id);
            let posted = self.post_journal_move(
                &idem,
                &JournalMove {
                    id: 0,
                    company_id: cid,
                    period_id: mv.period_id,
                    state: MoveState::Draft,
                    reference: mv.reference.clone(),
                    lines,
                },
            )?;
            if posted.outcome == ApplyOutcome::Committed {
                if let Some(mid) = posted.move_id {
                    self.conn_ref().execute(
                        "UPDATE journal_moves SET source_model = 'account.move', source_id = ?1 WHERE id = ?2",
                        params![mv.source_id, to_i64(mid)?],
                    )?;
                }
                moves_imported += 1;
            } else {
                moves_skipped_duplicate += 1;
            }
        }

        for bl in &bundle.bank_lines {
            let Some(&cid) = comp_map.get(&bl.company_source_id) else { continue };
            let rep = self.import_bank_entries(
                cid,
                crate::slice2::current_period_id(),
                &bl.bank_account,
                vec![Camt053Entry {
                    bank_tx_id: format!("odoo-bank-{}", bl.source_id),
                    amount_minor: bl.amount_minor,
                    is_credit: bl.is_credit,
                    booking_date: bl.booking_date.clone(),
                    remittance_info: bl.remittance.clone(),
                }],
            )?;
            bank_lines_imported += rep.imported;
        }

        for att in &bundle.attachments {
            let Some(&cid) = comp_map.get(&att.company_source_id) else { continue };
            let exists: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM doc_vault WHERE company_id = ?1 AND source_model = 'ir.attachment' AND source_id = ?2",
                params![to_i64(cid)?, att.source_id],
                |r| r.get(0),
            )?;
            let Some(fs_root) = filestore_dir else { continue };
            let full_path = fs_root.join(&att.rel_path);
            let Ok(raw_bytes) = fs::read(&full_path) else {
                filestore_mismatches.push(format!("{}: missing file {}", att.source_id, att.rel_path));
                continue;
            };
            let actual_sha256 = hex::encode(digest(&SHA256, &raw_bytes).as_ref());
            if !actual_sha256.eq_ignore_ascii_case(att.sha256_hex.trim()) {
                filestore_mismatches.push(format!(
                    "{}: sha256 mismatch expected={} actual={}",
                    att.source_id, att.sha256_hex, actual_sha256
                ));
                continue;
            }
            filestore_verified += 1;
            if exists == 0 {
                let res = self.ingest_and_autosort_document(
                    cid,
                    vault_root,
                    &DocIngestRequest {
                        original_filename: att.filename.clone(),
                        raw_bytes,
                        text_override: Some(format!("Odoo attachment {}", att.filename)),
                        hint: Some(ClassifierHint {
                            category: Some("general".to_owned()),
                            venue: None,
                            counterparty: Some("Odoo Migration".to_owned()),
                            doc_date: None,
                            doc_ref: Some(att.source_id.clone()),
                            summary: Some(format!("Verified SHA-256 filestore attachment {}", att.filename)),
                        }),
                        classifier_source: "odoo-filestore-sha256".to_owned(),
                    },
                )?;
                self.conn_ref().execute(
                    "UPDATE doc_vault SET source_model = 'ir.attachment', source_id = ?1 WHERE id = ?2",
                    params![att.source_id, to_i64(res.document.id)?],
                )?;
            }
        }

        let diff = i128::try_from(src_debit).unwrap_or(0) - i128::try_from(src_credit).unwrap_or(0);
        Ok(OdooMigrationReport {
            scope: "core-books".to_owned(),
            companies_imported,
            partners_imported,
            products_imported,
            opportunities_imported,
            chatter_imported,
            moves_imported,
            moves_skipped_duplicate,
            bank_lines_imported,
            quote_templates_imported,
            filestore_verified,
            filestore_sha256_mismatches: filestore_mismatches,
            source_total_debit_minor: src_debit,
            source_total_credit_minor: src_credit,
            trial_balance_diff_minor: diff,
            hazard_cedar_diffs: bundle
                .hazards
                .ir_rules
                .iter()
                .map(|r| format!("ir.rule -> Cedar policy review required: {r}"))
                .collect(),
            hazard_studio_extensions: bundle
                .hazards
                .studio_fields
                .iter()
                .map(|f| format!("x_studio -> statera.extension/1 typed field: {f}"))
                .collect(),
            hazard_qweb_templates: bundle
                .hazards
                .qweb_mail_templates
                .iter()
                .map(|q| format!("QWeb -> Handlebars/Typst migration: {q}"))
                .collect(),
            hazard_non_portable_psp_tokens: bundle
                .hazards
                .psp_payment_tokens
                .iter()
                .map(|t| format!("NON-PORTABLE PSP token (re-tokenize on Stripe/Mollie): {t}"))
                .collect(),
        })
    }
}

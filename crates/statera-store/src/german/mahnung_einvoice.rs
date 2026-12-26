//! Inbound `E-Rechnung` (`XRechnung 3.0` / `ZUGFeRD 2.x` `PDF/A-3`) Zero-Touch Vendor Bill
//! Auto-Drafting AND 3-Stage German `Mahnung` (`§ 286` / `§ 288 BGB`) DIN 5008 Dunning Engine.

use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::commerce::OrderState;
use statera_core::docvault::ClassifierHint;
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::einvoice_parse::{ParsedEinvoice, parse_inbound_einvoice_bytes};
use crate::german::format_eur;
use crate::german::pdf_mahnung::{MahnungPdfSpec, render_din5008_mahnung_pdf, stage_labels};
use crate::german::sepa_vop::validate_sepa_iban;
use crate::slice8::DocIngestRequest;
use crate::slice10::VendorBillRow;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoDraftEinvoiceResult {
    pub parsed: ParsedEinvoice,
    pub bill: VendorBillRow,
    pub created_new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MahnungRow {
    pub id: u64, pub company_id: CompanyId, pub order_id: u64, pub stage: u8,
    pub principal_minor: MinorUnits, pub fee_minor: MinorUnits, pub interest_minor: MinorUnits,
    pub total_due_minor: MinorUnits, pub due_date: String,
    pub doc_vault_id: Option<u64>, pub outbox_id: Option<u64>, pub actor_email: String, pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IssueMahnungSpec {
    pub stage: u8,
    #[serde(default)] pub fee_minor: Option<u64>,
    #[serde(default)] pub interest_bps: Option<u64>,
    #[serde(default)] pub overdue_days: Option<u64>,
    #[serde(default)] pub due_days: Option<u64>,
    #[serde(default)] pub is_b2b: Option<bool>,
    #[serde(default)] pub buyer_email: String,
    #[serde(default)] pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IssueMahnungOutcome {
    pub mahnung: MahnungRow, pub pdf_bytes_len: usize, pub doc_filename: String, pub outbox_recipient: String,
}

/// Compute exact `(dominant_vat_bps, net_minor, vat19_minor, vat7_minor)` ensuring
/// `net_minor + vat19_minor + vat7_minor == gross_total_minor` to the exact cent.
fn compute_einvoice_vat_split(parsed: &ParsedEinvoice) -> (u64, u64, u64, u64) {
    let (mut net19, mut net7): (i128, i128) = (0, 0);
    for l in &parsed.lines {
        match l.vat_rate_bps {
            1900 => net19 += i128::from(l.net_minor),
            700 => net7 += i128::from(l.net_minor),
            _ => {}
        }
    }
    for &(is_chg, amt, bps) in &parsed.doc_allowances_charges {
        let delta = if is_chg { i128::from(amt) } else { -i128::from(amt) };
        match bps {
            1900 => net19 += delta,
            700 => net7 += delta,
            _ => {}
        }
    }
    let b19 = u128::try_from(net19.max(0)).unwrap_or(0);
    let b7 = u128::try_from(net7.max(0)).unwrap_or(0);
    let total_vat = parsed.gross_total_minor.saturating_sub(parsed.net_total_minor);
    let mut v19 = u64::try_from((b19 * 1900 + 5_000) / 10_000).unwrap_or(0);
    let mut v7 = u64::try_from((b7 * 700 + 5_000) / 10_000).unwrap_or(0);
    let sum_v = v19.saturating_add(v7);
    if sum_v != total_vat {
        if v19 >= v7 && (b19 > 0 || b7 == 0) {
            v19 = total_vat.saturating_sub(v7);
        } else {
            v7 = total_vat.saturating_sub(v19);
        }
    }
    let exact_net = parsed.gross_total_minor.saturating_sub(v19).saturating_sub(v7);
    let dominant = if v19 > 0 && v7 == 0 {
        1900
    } else if v7 > 0 && v19 == 0 {
        700
    } else if v19 > 0 && v7 > 0 {
        if b19 >= b7 { 1900 } else { 700 }
    } else if b19 > 0 {
        1900
    } else if b7 > 0 {
        700
    } else {
        0
    };
    (dominant, exact_net, v19, v7)
}

impl StateraDb {
    /// True only when the sender is explicitly approved in Calm Mail (`allow_imbox` or `allow_paper_trail`),
    /// preventing unauthenticated spam/BEC attackers from auto-drafting payable vendor bills.
    pub fn is_approved_einvoice_sender(&self, company_id: CompanyId, sender_email: &str) -> Result<bool, StoreError> {
        let key = sender_email.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Ok(false);
        }
        let rule: Option<String> = self
            .conn_ref()
            .query_row(
                "SELECT rule FROM calm_mail_sender_rules WHERE company_id = ?1 AND LOWER(TRIM(sender_key)) = ?2 LIMIT 1",
                params![to_i64(company_id)?, key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(matches!(rule.as_deref(), Some("allow_imbox" | "allow_paper_trail")))
    }

    /// Persist a pre-parsed valid German `§ 14 UStG` `E-Rechnung` invoice (`TypeCode 380` only)
    /// into a deduplicated draft `vendor_bills` row with exact 7%/19% Vorsteuer buckets & validated IBAN.
    pub fn try_autocreate_einvoice_vendor_bill_parsed(
        &mut self,
        company_id: CompanyId,
        doc_vault_id: Option<u64>,
        parsed: &ParsedEinvoice,
        default_venue: &str,
    ) -> Result<Option<AutoDraftEinvoiceResult>, StoreError> {
        // Never turn Credit Notes (381), zero-total docs, or negative-VAT docs into payable AP bills.
        if parsed.invoice_type_code != 380
            || parsed.gross_total_minor == 0
            || parsed.gross_total_minor < parsed.net_total_minor
        {
            return Ok(None);
        }
        let reference: String = if parsed.invoice_number.trim().is_empty() {
            format!("ER-DOC-{}", doc_vault_id.unwrap_or(0))
        } else {
            parsed.invoice_number.trim().chars().take(80).collect()
        };
        let supplier_name: String = if parsed.seller_name.trim().is_empty() {
            "Unbekannter Lieferant".to_owned()
        } else {
            parsed.seller_name.trim().chars().take(160).collect()
        };
        let existing_id: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM vendor_bills
                 WHERE company_id = ?1 AND LOWER(TRIM(reference)) = LOWER(?2)
                   AND LOWER(TRIM(supplier_name)) = LOWER(?3)
                 ORDER BY id DESC LIMIT 1",
                params![to_i64(company_id)?, reference, supplier_name],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(eid) = existing_id {
            let uid = to_u64(eid)?;
            if let Some(bill) = self.list_vendor_bills(company_id)?.into_iter().find(|b| b.id == uid) {
                return Ok(Some(AutoDraftEinvoiceResult { parsed: parsed.clone(), bill, created_new: false }));
            }
        }
        let today = crate::slice9::berlin_today_and_hhmm().0;
        let bill_date = if parsed.issue_date.trim().is_empty() { today } else { parsed.issue_date.clone() };
        let due_date = if parsed.due_date.trim().is_empty() {
            crate::slice9::berlin_today_plus_days(14)
        } else {
            parsed.due_date.clone()
        };
        let (vat_rate_bps, exact_net, vat19_minor, vat7_minor) = compute_einvoice_vat_split(parsed);
        let venue = if default_venue.trim().is_empty() { "Main Venue" } else { default_venue.trim() };
        let now = Utc::now().to_rfc3339();
        let iban = validate_sepa_iban(&parsed.seller_iban, "seller_iban").unwrap_or_default();
        let fmt: String = parsed.format.chars().take(48).collect();
        let bill = self.run_atomic_tx("autocreate_einvoice_vendor_bill", |db| {
            db.conn_ref().execute(
                "INSERT INTO vendor_bills
                 (company_id, reference, supplier_name, venue_name, bill_date, due_date, net_minor,
                  vat_rate_bps, gross_minor, state, doc_vault_id, supplier_iban, einvoice_format,
                  vat19_minor, vat7_minor, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'draft', ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    to_i64(company_id)?, reference, supplier_name, venue, bill_date, due_date,
                    to_i64(exact_net)?, to_i64(vat_rate_bps)?, to_i64(parsed.gross_total_minor)?,
                    doc_vault_id.map(to_i64).transpose()?, iban, fmt,
                    to_i64(vat19_minor)?, to_i64(vat7_minor)?, now
                ],
            )?;
            let bid = to_u64(db.conn_ref().last_insert_rowid())?;
            let audit = format!(
                "einvoice.auto_draft|cid={company_id}|bill={bid}|ref={reference}|fmt={fmt}|gross={}|v19={vat19_minor}|v7={vat7_minor}",
                parsed.gross_total_minor
            );
            let _ = db.record_audit_event("einvoice.auto_draft_vendor_bill", &audit)?;
            Ok(VendorBillRow {
                id: bid, company_id, reference, supplier_name, venue_name: venue.to_owned(),
                bill_date, due_date, net_minor: exact_net, vat_rate_bps,
                gross_minor: parsed.gross_total_minor, state: "draft".to_owned(),
                doc_vault_id, move_id: None, supplier_iban: iban, einvoice_format: fmt, created_at: now,
            })
        })?;
        Ok(Some(AutoDraftEinvoiceResult { parsed: parsed.clone(), bill, created_new: true }))
    }

    /// Convenience wrapper that parses raw bytes before auto-drafting.
    pub fn try_autocreate_einvoice_vendor_bill(
        &mut self,
        company_id: CompanyId,
        doc_vault_id: Option<u64>,
        raw_bytes: &[u8],
        default_venue: &str,
    ) -> Result<Option<AutoDraftEinvoiceResult>, StoreError> {
        let Ok(parsed) = parse_inbound_einvoice_bytes(raw_bytes) else {
            return Ok(None);
        };
        self.try_autocreate_einvoice_vendor_bill_parsed(company_id, doc_vault_id, &parsed, default_venue)
    }

    /// Issue a 3-stage German `Mahnung` (1 = Zahlungserinnerung, 2 = 1. Mahnung, 3 = Letzte Mahnung):
    /// subtracts prior partial settlements, renders DIN 5008 PDF with SEPA `GiroCode`, archives in
    /// `02_Ausgangsrechnungen` (`outgoing_invoice`, 8-year `GoBD`), stages a visible safe draft in `outbox_jobs`,
    /// logs into immutable `mahnung_log`, and seals an `ML-DSA-65` audit entry.
    pub fn issue_german_mahnung(
        &mut self,
        company_id: CompanyId,
        order_id: u64,
        vault_root: Option<&Path>,
        spec: &IssueMahnungSpec,
        actor_email: &str,
    ) -> Result<IssueMahnungOutcome, StoreError> {
        if !(1..=3).contains(&spec.stage) {
            return Err(StoreError::Integrity("Mahnung stage must be 1, 2, or 3".to_owned()));
        }
        let order = self.get_sales_order(order_id)?;
        if order.company_id != company_id {
            return Err(StoreError::Forbidden(format!("sales order #{order_id} does not belong to company #{company_id}")));
        }
        if !order.invoiced {
            return Err(StoreError::Conflict(format!("sales order {} is not invoiced yet", order.reference)));
        }
        if order.state == OrderState::Cancelled {
            return Err(StoreError::Conflict(format!("sales order {} is cancelled/credited and cannot be dunned", order.reference)));
        }
        let raw_state_and_email: (String, String) = self.conn_ref().query_row(
            "SELECT state, COALESCE(buyer_email, '') FROM sales_orders WHERE id = ?1 AND company_id = ?2",
            params![to_i64(order_id)?, to_i64(company_id)?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if raw_state_and_email.0 == "paid" {
            return Err(StoreError::Conflict(format!("sales order {} is already marked paid", order.reference)));
        }
        let already_paid = self.prior_settled_for_order(company_id, &order.reference, None)?;
        let principal = order.gross_total_minor.saturating_sub(already_paid);
        if principal == 0 {
            return Err(StoreError::Conflict(format!("sales order {} has no remaining unpaid balance", order.reference)));
        }
        let prev_stage_i: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(MAX(stage), 0) FROM mahnung_log WHERE company_id = ?1 AND order_id = ?2",
            params![to_i64(company_id)?, to_i64(order_id)?],
            |r| r.get(0),
        )?;
        let prev_stage = u8::try_from(prev_stage_i.clamp(0, 3)).unwrap_or(0);
        if spec.stage != prev_stage.saturating_add(1) {
            return Err(StoreError::Conflict(format!(
                "Mahnung stages must advance monotonically (order {} is at stage {prev_stage}; next allowed stage is {})",
                order.reference, prev_stage.saturating_add(1)
            )));
        }
        let comp = self.get_company(company_id)?;
        let branding = self.get_company_branding(company_id)?;
        let default_fee = match spec.stage { 1 => 0_u64, 2 => 500_u64, _ => 1000_u64 };
        let fee_minor = spec.fee_minor.unwrap_or(default_fee).min(50_000);
        let overdue_days = spec.overdue_days.unwrap_or(0).min(3650);
        // § 288 BGB default interest: Basiszinssatz (1.27% = 127 bps) + 9% B2B (1027 bps) or + 5% B2C (627 bps).
        let basiszinssatz_bps: u64 = 127;
        let is_b2b = spec.is_b2b.unwrap_or_else(|| !order.buyer_vat.trim().is_empty());
        let default_interest_bps = if spec.stage >= 2 && overdue_days > 0 {
            basiszinssatz_bps + if is_b2b { 900 } else { 500 }
        } else {
            0
        };
        let interest_bps = spec.interest_bps.unwrap_or(default_interest_bps).min(2500);
        let interest_minor = if overdue_days > 0 && interest_bps > 0 {
            u64::try_from((u128::from(principal) * u128::from(interest_bps) * u128::from(overdue_days)) / 3_650_000).unwrap_or(0)
        } else { 0 };
        let total_due_minor = principal.saturating_add(fee_minor).saturating_add(interest_minor);
        let issue_date = crate::slice9::berlin_today_and_hhmm().0;
        let due_days_clamped = i64::try_from(spec.due_days.unwrap_or(if spec.stage == 1 { 10 } else { 7 }).clamp(1, 90)).unwrap_or(7);
        let due_date = crate::slice9::berlin_today_plus_days(due_days_clamped);
        let footer = [comp.hrb_ref.as_str(), comp.registry_court.as_str(), comp.managing_director.as_str()]
            .into_iter().filter(|v| !v.trim().is_empty()).collect::<Vec<_>>().join(" · ");

        let pdf_bytes = render_din5008_mahnung_pdf(&MahnungPdfSpec {
            seller_name: comp.name.clone(), seller_street: comp.street, seller_postal_code: comp.postal_code,
            seller_city: comp.city, seller_vat_id: comp.vat_id, seller_iban: comp.iban,
            seller_legal_footer: footer, brand_color: branding.brand_color, buyer_name: order.buyer_name.clone(),
            invoice_ref: order.reference.clone(), issue_date: issue_date.clone(), due_date: due_date.clone(),
            stage: spec.stage, principal_minor: principal, fee_minor, interest_minor, total_due_minor,
            note: spec.note.clone(),
        });
        let (title_de, _) = stage_labels(spec.stage);
        let doc_filename = format!("Mahnung_S{}_{}_{}.pdf", spec.stage, order.reference.replace('/', "-"), issue_date);
        let ingest_req = DocIngestRequest {
            original_filename: doc_filename,
            raw_bytes: pdf_bytes.clone(),
            text_override: Some(format!("{title_de} Rechnung {} {} EUR {}", order.reference, order.buyer_name, format_eur(total_due_minor))),
            hint: Some(ClassifierHint {
                category: Some("outgoing_invoice".to_owned()),
                venue: None,
                counterparty: Some(order.buyer_name.clone()),
                doc_date: Some(issue_date),
                doc_ref: Some(format!("MAHN-S{}-{}", spec.stage, order.reference)),
                summary: Some(format!("{title_de} über {} € (Fällig {due_date})", format_eur(total_due_minor))),
            }),
            classifier_source: "mahnung_engine".to_owned(),
        };
        let recipient: String = (if spec.buyer_email.trim().is_empty() {
            raw_state_and_email.1
        } else {
            spec.buyer_email.trim().to_ascii_lowercase()
        }).chars().filter(|c| !matches!(c, '\r' | '\n' | '\0')).take(254).collect();
        let now = Utc::now().to_rfc3339();
        let actor_clean = actor_email.trim().to_owned();
        let (mahnung, canonical_name) = self.run_atomic_tx("issue_german_mahnung", |db| {
            let archived = db.ingest_and_autosort_document(company_id, vault_root, &ingest_req)?;
            let doc_id = archived.document.id;
            let subject = format!("{title_de} - Rechnung {} ({})", order.reference, comp.name);
            let body = format!(
                "Sehr geehrte Damen und Herren,\n\nfür Ihre Rechnung {} bitten wir um Ausgleich des Gesamtbetrags von {} € bis zum {}.\n\nPDF-Archiv: {}\n\nMit freundlichen Grüßen\n{}",
                order.reference, format_eur(total_due_minor), due_date, archived.document.canonical_filename, comp.name
            );
            let payload_json = serde_json::json!({
                "body": body,
                "doc_vault_id": doc_id,
                "attachment_doc_id": doc_id,
                "order_id": order_id,
                "stage": spec.stage
            }).to_string();
            let idem_key = format!("mahnung:{order_id}:stage:{}", spec.stage);
            db.conn_ref().execute(
                "INSERT INTO outbox_jobs (company_id, channel, destination, subject, payload_json, idempotency_key, status, next_attempt_at, created_at)
                 VALUES (?1, 'email', ?2, ?3, ?4, ?5, 'draft', ?6, ?6)",
                params![to_i64(company_id)?, recipient, subject, payload_json, idem_key, now],
            )?;
            let outbox_id = to_u64(db.conn_ref().last_insert_rowid())?;
            let dunning_total = fee_minor.saturating_add(interest_minor);
            if spec.stage >= 2 && dunning_total > 0 {
                let ca = db.chart_accounts(company_id)?;
                db.conn_ref().execute(
                    "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind)
                     VALUES (?1, ?2, 'Dunning Fees & Default Interest', 'Mahngebuehren und Verzugszinsen', 'income')",
                    params![to_i64(company_id)?, to_i64(ca.dunning_income)?],
                )?;
                let mut gl_lines = vec![statera_core::ledger::JournalLine {
                    company_id, account_id: ca.ar, debit: dunning_total, credit: 0,
                    label: format!("Mahnung S{} {} (Mahngebuehr + Verzugszinsen)", spec.stage, order.reference),
                }];
                if fee_minor > 0 {
                    gl_lines.push(statera_core::ledger::JournalLine {
                        company_id, account_id: ca.dunning_income, debit: 0, credit: fee_minor,
                        label: format!("Mahngebuehr S{} {}", spec.stage, order.reference),
                    });
                }
                if interest_minor > 0 {
                    gl_lines.push(statera_core::ledger::JournalLine {
                        company_id, account_id: ca.dunning_income, debit: 0, credit: interest_minor,
                        label: format!("Verzugszinsen § 288 BGB S{} {}", spec.stage, order.reference),
                    });
                }
                let mv = statera_core::ledger::JournalMove {
                    id: 0, company_id, period_id: crate::slice2::current_period_id(),
                    state: statera_core::ledger::MoveState::Draft,
                    reference: format!("MAHN-S{}-{}", spec.stage, order.reference),
                    lines: gl_lines,
                };
                let _ = db.post_journal_move(&format!("mahnung:gl:{company_id}:{order_id}:stage:{}", spec.stage), &mv)?;
            }
            db.conn_ref().execute(
                "INSERT INTO mahnung_log (company_id, order_id, stage, principal_minor, fee_minor, interest_minor, total_due_minor, due_date, doc_vault_id, outbox_id, actor_email, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    to_i64(company_id)?, to_i64(order_id)?, i64::from(spec.stage),
                    to_i64(principal)?, to_i64(fee_minor)?, to_i64(interest_minor)?, to_i64(total_due_minor)?,
                    due_date, to_i64(doc_id)?, to_i64(outbox_id)?, actor_clean, now
                ],
            )?;
            let mid = to_u64(db.conn_ref().last_insert_rowid())?;
            let audit = format!("accounting.mahnung|cid={company_id}|order={order_id}|stage={}|total={total_due_minor}|doc={doc_id}|actor={actor_clean}", spec.stage);
            let _ = db.record_audit_event("accounting.mahnung_issued", &audit)?;
            Ok((MahnungRow {
                id: mid, company_id, order_id, stage: spec.stage, principal_minor: principal,
                fee_minor, interest_minor, total_due_minor, due_date,
                doc_vault_id: Some(doc_id), outbox_id: Some(outbox_id), actor_email: actor_clean, created_at: now,
            }, archived.document.canonical_filename))
        })?;
        Ok(IssueMahnungOutcome { mahnung, pdf_bytes_len: pdf_bytes.len(), doc_filename: canonical_name, outbox_recipient: recipient })
    }

    pub fn list_mahnungen_for_order(&self, company_id: CompanyId, order_id: u64) -> Result<Vec<MahnungRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, order_id, stage, principal_minor, fee_minor, interest_minor, total_due_minor,
                    due_date, doc_vault_id, outbox_id, actor_email, created_at
             FROM mahnung_log WHERE company_id = ?1 AND order_id = ?2 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(order_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?, r.get::<_, String>(7)?,
                r.get::<_, Option<i64>>(8)?, r.get::<_, Option<i64>>(9)?, r.get::<_, String>(10)?, r.get::<_, String>(11)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, oid, stg, pr, fee, intr, tot, dd, doc, ob, act, ca) = item?;
            out.push(MahnungRow {
                id: to_u64(id)?, company_id, order_id: to_u64(oid)?,
                stage: u8::try_from(stg.clamp(1, 3)).unwrap_or(1),
                principal_minor: to_u64(pr)?, fee_minor: to_u64(fee)?, interest_minor: to_u64(intr)?,
                total_due_minor: to_u64(tot)?, due_date: dd,
                doc_vault_id: doc.map(to_u64).transpose()?, outbox_id: ob.map(to_u64).transpose()?,
                actor_email: act, created_at: ca,
            });
        }
        Ok(out)
    }
}

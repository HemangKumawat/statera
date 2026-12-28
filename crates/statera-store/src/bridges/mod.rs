//! Wave 2.3 Hospitality Consolidation Bridges (`Section 4.3` — Bridged First / Honored Under Contract):
//! - Cloud POS daily GL importer (`Lightspeed K-Series`)
//! - Legacy hardware POS Z-report bridge (`Bluepos` / `Schultes` with `Trinkgeld` & `Wechselgeld` split)
//! - Legacy PMS (`hogatex`) archive importer -> Banquet bookings + `GoBD` Vault
//! - Table-booking & delivery-portal payout reconcilers (table-booking & delivery portals,
//!   `Lieferando`/`Wolt`/`FoodMato`, `Event-Inc` lead parser + `L12` guard)
//! - Batch legacy scan OCR ingestor enforcing 100% `SHA3-256` parity before any source delete!

mod archive_util;
pub mod file_parsers;
pub mod pms_banquet_import;
mod pms_banquet_parsers;
mod portal_parsers;

pub use file_parsers::{
    ParsedPortalReservation, parse_bluepos_xlsx_bytes, parse_dsfinvk_bytes,
    parse_lightspeed_daily_csv, parse_portal_payout_csv, parse_reservation_portal_email,
};
pub use pms_banquet_import::{
    BanquetMigrationRecord, BanquetMigrationReport, parse_banquet_schedule_xlsx,
    parse_pms_banquet_csv, parse_pms_banquet_json,
};

use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::docvault::ClassifierHint;
use statera_core::idempotency::{InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::slice8::DocIngestRequest;

#[derive(Debug, Clone, Deserialize)]
pub struct LightspeedDailySummary {
    pub business_date: String,
    pub venue_name: String,
    pub net_19_minor: MinorUnits,
    pub net_7_minor: MinorUnits,
    #[serde(default)]
    pub cash_minor: MinorUnits,
    #[serde(default)]
    pub card_minor: MinorUnits,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BlueposZReport {
    pub z_bon_number: String,
    pub business_date: String,
    pub venue_name: String,
    pub net_19_minor: MinorUnits,
    pub net_7_minor: MinorUnits,
    #[serde(default)]
    pub tax_free_tip_minor: MinorUnits,
    #[serde(default)]
    pub cash_float_change_minor: MinorUnits,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PortalPayoutSpec {
    pub portal_name: String, // "lieferando" | "wolt" | "foodmato" | "quandoo" | "thefork" | "dish" | "event_inc"
    pub payout_ref: String,
    pub gross_minor: MinorUnits,
    pub commission_minor: MinorUnits,
    pub net_payout_minor: MinorUnits,
    /// Optional explicit VAT regime for commission: `"de_19"` (domestic gross incl. 19% Vorsteuer),
    /// `"eu_13b"` (EU reverse-charge § 13b `UStG`), or `"exempt"`. Defaults from portal jurisdiction.
    #[serde(default)]
    pub commission_vat_regime: String,
}

fn period_from_iso_date(date_str: &str) -> u64 {
    let digits: String = date_str.trim().chars().filter(char::is_ascii_digit).take(8).collect();
    if digits.len() == 8 && let Ok(v) = digits.parse::<u64>() {
        let (y, m, d) = (v / 10_000, (v / 100) % 100, v % 100);
        if (2000..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
            return v;
        }
    }
    current_period_id()
}

#[derive(Debug, Clone, Deserialize)]
pub struct LegacyPmsBooking {
    pub legacy_id: String,
    pub venue_name: String,
    pub room_name: String,
    pub title: String,
    pub contact_name: String,
    pub guests: u64,
    pub occ_from: String,
    pub occ_until: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub contact_email: String,
    #[serde(default)]
    pub contact_phone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrBatchFileResult {
    pub filename: String,
    pub source_sha3_hex: String,
    pub vault_sha3_hex: String,
    pub vault_doc_id: u64,
    pub parity_ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrBatchReport {
    pub batch_id: u64,
    pub batch_name: String,
    pub files_total: u64,
    pub files_verified: u64,
    pub parity_verified: bool,
    pub source_safe_to_delete: bool,
    pub files: Vec<OcrBatchFileResult>,
}

impl StateraDb {
    /// Post a balanced, idempotent daily GL move from a `Lightspeed K-Series` cloud POS summary.
    pub fn import_lightspeed_daily_gl(
        &mut self,
        company_id: CompanyId,
        summary: &LightspeedDailySummary,
    ) -> Result<crate::db::PostResult, StoreError> {
        let raw_net = summary.net_19_minor.saturating_add(summary.net_7_minor);
        let yr = summary.business_date.trim().get(0..4).and_then(|s| s.parse::<i32>().ok());
        let is_ku = self.check_kleinunternehmer_for_sale_in_year(company_id, yr, raw_net)?;
        let tax = if is_ku {
            summarize_de_invoice(&[InvoiceLine { description: "Lightspeed § 19 UStG".to_owned(), net_minor: raw_net, rate_bps: 0 }])
        } else {
            summarize_de_invoice(&[
                InvoiceLine { description: "Lightspeed 19%".to_owned(), net_minor: summary.net_19_minor, rate_bps: 1900 },
                InvoiceLine { description: "Lightspeed 7%".to_owned(), net_minor: summary.net_7_minor, rate_bps: 700 },
            ])
        };
        let gross = tax.gross_total;
        if gross == 0 {
            return Err(StoreError::Integrity("Lightspeed daily summary gross total must be > 0".to_owned()));
        }
        let cash = summary.cash_minor;
        let card = summary.card_minor;
        let tendered = cash.checked_add(card).ok_or_else(|| StoreError::Integrity("Lightspeed tender overflow".to_owned()))?;
        let ca = self.chart_accounts(company_id)?;
        let mut lines = Vec::new();
        if cash > 0 {
            lines.push(JournalLine { company_id, account_id: ca.cash, debit: cash, credit: 0, label: format!("Lightspeed Cash {}", summary.business_date) });
        }
        if card > 0 {
            lines.push(JournalLine { company_id, account_id: ca.bank_clearing, debit: card, credit: 0, label: format!("Lightspeed Card {}", summary.business_date) });
        }
        if tendered != gross {
            if tendered == 0 {
                return Err(StoreError::Integrity(format!(
                    "Lightspeed daily summary requires explicit cash_minor + card_minor matching gross={gross}"
                )));
            }
            self.conn_ref().execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Cash Over/Short (Kassendifferenz)', 'Kassendifferenz', 'expense')",
                params![to_i64(company_id)?, to_i64(ca.cash_diff)?],
            )?;
            if tendered < gross {
                lines.push(JournalLine { company_id, account_id: ca.cash_diff, debit: gross - tendered, credit: 0, label: format!("Lightspeed Kassendifferenz Fehlbetrag {}", summary.business_date) });
            } else {
                lines.push(JournalLine { company_id, account_id: ca.cash_diff, debit: 0, credit: tendered - gross, label: format!("Lightspeed Kassendifferenz Ueberschuss {}", summary.business_date) });
            }
        }
        if is_ku {
            if raw_net > 0 {
                lines.push(JournalLine { company_id, account_id: ca.rev0, debit: 0, credit: raw_net, label: "Lightspeed Revenue § 19 UStG".to_owned() });
            }
        } else {
            if tax.net_19 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.rev19, debit: 0, credit: tax.net_19, label: "Lightspeed Revenue 19%".to_owned() });
            }
            if tax.vat_19 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.output_vat19, debit: 0, credit: tax.vat_19, label: "USt 19%".to_owned() });
            }
            if tax.net_7 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.rev7, debit: 0, credit: tax.net_7, label: "Lightspeed Revenue 7%".to_owned() });
            }
            if tax.vat_7 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.output_vat7, debit: 0, credit: tax.vat_7, label: "USt 7%".to_owned() });
            }
        }
        let key = format!("bridge:lightspeed:{company_id}:{}:{}", summary.venue_name, summary.business_date);
        self.post_journal_move(
            &key,
            &JournalMove {
                id: 0,
                company_id,
                period_id: period_from_iso_date(&summary.business_date),
                state: MoveState::Draft,
                reference: format!("LS-{}-{}", summary.venue_name, summary.business_date),
                lines,
            },
        )
    }

    /// Post a balanced `Bluepos` / `Schultes` legacy hardware POS Z-report with `§ 3 Nr. 51 EStG`
    /// tax-free `Trinkgeld` & `Wechselgeld` transit separation (`L14`).
    pub fn import_bluepos_z_report(
        &mut self,
        company_id: CompanyId,
        z: &BlueposZReport,
    ) -> Result<crate::db::PostResult, StoreError> {
        let raw_net = z.net_19_minor.saturating_add(z.net_7_minor);
        let yr = z.business_date.trim().get(0..4).and_then(|s| s.parse::<i32>().ok());
        let is_ku = self.check_kleinunternehmer_for_sale_in_year(company_id, yr, raw_net)?;
        let tax = if is_ku {
            summarize_de_invoice(&[InvoiceLine { description: "Z-Bon § 19 UStG".to_owned(), net_minor: raw_net, rate_bps: 0 }])
        } else {
            summarize_de_invoice(&[
                InvoiceLine { description: "Z-Bon 19%".to_owned(), net_minor: z.net_19_minor, rate_bps: 1900 },
                InvoiceLine { description: "Z-Bon 7%".to_owned(), net_minor: z.net_7_minor, rate_bps: 700 },
            ])
        };
        let ca = self.chart_accounts(company_id)?;
        let cash_debit = tax.gross_total
            .saturating_add(z.tax_free_tip_minor)
            .saturating_add(z.cash_float_change_minor);
        let mut lines = vec![JournalLine {
            company_id,
            account_id: ca.cash,
            debit: cash_debit,
            credit: 0,
            label: format!("Bluepos Z-Bon {} ({})", z.z_bon_number, z.venue_name),
        }];
        if is_ku {
            if raw_net > 0 {
                lines.push(JournalLine { company_id, account_id: ca.rev0, debit: 0, credit: raw_net, label: "Z-Bon Erloese § 19 UStG".to_owned() });
            }
        } else {
            if tax.net_19 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.rev19, debit: 0, credit: tax.net_19, label: "Z-Bon Erloese 19%".to_owned() });
            }
            if tax.vat_19 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.output_vat19, debit: 0, credit: tax.vat_19, label: "USt 19%".to_owned() });
            }
            if tax.net_7 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.rev7, debit: 0, credit: tax.net_7, label: "Z-Bon Erloese 7%".to_owned() });
            }
            if tax.vat_7 > 0 {
                lines.push(JournalLine { company_id, account_id: ca.output_vat7, debit: 0, credit: tax.vat_7, label: "USt 7%".to_owned() });
            }
        }
        if z.tax_free_tip_minor > 0 {
            self.conn_ref().execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Employee Tips Clearing (§ 3 Nr. 51 EStG)', 'Trinkgeld durchlaufend § 3 Nr. 51 EStG', 'liability')",
                params![to_i64(company_id)?, to_i64(ca.tip_clearing)?],
            )?;
            lines.push(JournalLine {
                company_id,
                account_id: ca.tip_clearing,
                debit: 0,
                credit: z.tax_free_tip_minor,
                label: "Trinkgeld § 3 Nr. 51 EStG (Durchlaufender Posten)".to_owned(),
            });
        }
        if z.cash_float_change_minor > 0 {
            lines.push(JournalLine {
                company_id,
                account_id: ca.transit,
                debit: 0,
                credit: z.cash_float_change_minor,
                label: format!("Wechselgeld Einlage Z-Bon {}", z.z_bon_number),
            });
        }
        let key = format!("bridge:bluepos:{company_id}:{}:{}", z.venue_name, z.z_bon_number);
        self.post_journal_move(
            &key,
            &JournalMove {
                id: 0,
                company_id,
                period_id: period_from_iso_date(&z.business_date),
                state: MoveState::Draft,
                reference: format!("ZBON-{}", z.z_bon_number),
                lines,
            },
        )
    }

    /// Reconcile delivery/table-booking portal payouts (`Lieferando`, `Wolt`, `FoodMato`, booking portals,
    /// `Quandoo`, `TheFork`, `DISH`) posting exact balanced `Bank + Commission + Vorsteuer/§ 13b = Gross AR` moves.
    pub fn reconcile_portal_payout(
        &mut self,
        company_id: CompanyId,
        p: &PortalPayoutSpec,
    ) -> Result<crate::db::PostResult, StoreError> {
        if p.net_payout_minor.saturating_add(p.commission_minor) != p.gross_minor || p.gross_minor == 0 {
            return Err(StoreError::Integrity(
                "portal payout mismatch: net_payout_minor + commission_minor must equal gross_minor > 0".to_owned(),
            ));
        }
        let ca = self.chart_accounts(company_id)?;
        let is_ku = self.get_company_legal_profile(company_id)?.kleinunternehmer_active;
        let regime = match p.commission_vat_regime.trim().to_ascii_lowercase().as_str() {
            "de_19" => "de_19",
            "eu_13b" => "eu_13b",
            "exempt" => "exempt",
            "" => {
                let pl = p.portal_name.trim().to_ascii_lowercase();
                if pl.contains("wolt") || pl.contains("uber") { "eu_13b" } else { "de_19" }
            }
            other => return Err(StoreError::Integrity(format!("unsupported commission_vat_regime '{other}'"))),
        };
        let mut lines = vec![JournalLine {
            company_id,
            account_id: ca.bank,
            debit: p.net_payout_minor,
            credit: 0,
            label: format!("Portal Payout {} {}", p.portal_name, p.payout_ref),
        }];
        if p.commission_minor > 0 {
            match regime {
                "de_19" if !is_ku => {
                    let comm_net = u64::try_from((u128::from(p.commission_minor) * 10_000 + 5_950) / 11_900).map_err(|_| StoreError::IntConv)?;
                    let comm_vat = p.commission_minor.saturating_sub(comm_net);
                    if comm_net > 0 {
                        lines.push(JournalLine { company_id, account_id: ca.fees, debit: comm_net, credit: 0, label: format!("Portal Commission Net {}", p.portal_name) });
                    }
                    if comm_vat > 0 {
                        lines.push(JournalLine { company_id, account_id: ca.input_vat19, debit: comm_vat, credit: 0, label: format!("Vorsteuer 19% Portal Commission {}", p.portal_name) });
                    }
                }
                "eu_13b" => {
                    lines.push(JournalLine { company_id, account_id: ca.fees, debit: p.commission_minor, credit: 0, label: format!("EU Portal Commission § 13b {}", p.portal_name) });
                    let rc_vat = u64::try_from((u128::from(p.commission_minor) * 1900 + 5_000) / 10_000).map_err(|_| StoreError::IntConv)?;
                    if rc_vat > 0 {
                        let deb_acc = if is_ku { ca.fees } else { ca.input_vat_13b };
                        lines.push(JournalLine { company_id, account_id: deb_acc, debit: rc_vat, credit: 0, label: format!("§ 13b UStG Vorsteuer/Aufwand {}", p.portal_name) });
                        lines.push(JournalLine { company_id, account_id: ca.output_vat_13b, debit: 0, credit: rc_vat, label: format!("§ 13b UStG Umsatzsteuer 19% {}", p.portal_name) });
                    }
                }
                _ => {
                    lines.push(JournalLine { company_id, account_id: ca.fees, debit: p.commission_minor, credit: 0, label: format!("Portal Commission {}", p.portal_name) });
                }
            }
        }
        lines.push(JournalLine {
            company_id,
            account_id: ca.ar,
            debit: 0,
            credit: p.gross_minor,
            label: format!("Clear Portal AR {} {}", p.portal_name, p.payout_ref),
        });
        let key = format!("bridge:portal:{company_id}:{}:{}", p.portal_name, p.payout_ref);
        self.post_journal_move(
            &key,
            &JournalMove {
                id: 0,
                company_id,
                period_id: current_period_id(),
                state: MoveState::Draft,
                reference: format!("PORTAL-{}-{}", p.portal_name.to_ascii_uppercase(), p.payout_ref),
                lines,
            },
        )
    }

    /// Import legacy PMS archive bookings idempotently into Banquet Calendar,
    /// linking CRM contacts and preserving optional historical/cancelled state.
    pub fn import_legacy_pms_archive(
        &mut self,
        company_id: CompanyId,
        bookings: &[LegacyPmsBooking],
    ) -> Result<u64, StoreError> {
        let records: Vec<BanquetMigrationRecord> = bookings
            .iter()
            .map(|b| BanquetMigrationRecord {
                va_number: b.legacy_id.clone(),
                venue_name: b.venue_name.clone(),
                room_name: b.room_name.clone(),
                title: format!("[PMS:{}] {}", b.legacy_id, b.title),
                contact_name: b.contact_name.clone(),
                contact_email: b.contact_email.clone(),
                contact_phone: b.contact_phone.clone(),
                event_type: "pms_archive".to_owned(),
                guests: b.guests,
                occ_from: b.occ_from.clone(),
                occ_until: b.occ_until.clone(),
                event_start: b.occ_from.clone(),
                event_end: b.occ_until.clone(),
                state: if b.state.trim().is_empty() { "bestaetigt".to_owned() } else { b.state.clone() },
                notes: format!("Imported from legacy PMS {}", b.legacy_id),
                ..BanquetMigrationRecord::default()
            })
            .collect();
        let report = self.migrate_banquet_events_batch(company_id, "legacy_pms", &records)?;
        Ok(report.created.saturating_add(report.updated))
    }

    /// Batch legacy scan OCR ingestor enforcing strict `100%` `SHA3-256` byte-parity verification
    /// between source scans and archived `GoBD` Vault files (`source_safe_to_delete` is `true`
    /// ONLY when `parity_verified && offsite_backup_verified`).
    pub fn ingest_ocr_scan_batch(
        &mut self,
        company_id: CompanyId,
        batch_name: &str,
        files: &[(String, Vec<u8>, String)], // (filename, raw_bytes, ocr_text)
        vault_root: &Path,
        offsite_backup_verified: bool,
    ) -> Result<OcrBatchReport, StoreError> {
        let mut results = Vec::with_capacity(files.len());
        let mut verified = 0_u64;
        for (fname, raw, ocr_text) in files {
            let src_sha3 = sha3_256_hex(raw);
            let res = self.ingest_and_autosort_document(
                company_id,
                Some(vault_root),
                &DocIngestRequest {
                    original_filename: fname.clone(),
                    raw_bytes: raw.clone(),
                    text_override: Some(ocr_text.clone()),
                    hint: Some(ClassifierHint {
                        category: None,
                        venue: None,
                        counterparty: None,
                        doc_date: None,
                        doc_ref: Some(batch_name.to_owned()),
                        summary: Some(format!("OCR batch '{batch_name}': {fname}")),
                    }),
                    classifier_source: "ocr-batch-sha3".to_owned(),
                },
            )?;
            let stored_path = vault_root.join(&res.document.canonical_rel_path);
            let stored_bytes = fs::read(&stored_path).unwrap_or_default();
            let vault_sha3 = sha3_256_hex(&stored_bytes);
            let parity_ok = src_sha3 == vault_sha3 && res.document.sha3_256 == src_sha3;
            if parity_ok {
                verified += 1;
            }
            results.push(OcrBatchFileResult {
                filename: fname.clone(),
                source_sha3_hex: src_sha3,
                vault_sha3_hex: vault_sha3,
                vault_doc_id: res.document.id,
                parity_ok,
            });
        }
        let total = u64::try_from(files.len()).unwrap_or(0);
        let parity_verified = total > 0 && verified == total;
        let report_json = serde_json::to_string(&results)?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO ocr_import_batches
             (company_id, batch_name, files_total, files_verified, parity_verified, offsite_backup_verified, report_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                to_i64(company_id)?, batch_name.trim(), to_i64(total)?, to_i64(verified)?,
                i64::from(parity_verified), i64::from(offsite_backup_verified), report_json, now
            ],
        )?;
        let batch_id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(OcrBatchReport {
            batch_id,
            batch_name: batch_name.trim().to_owned(),
            files_total: total,
            files_verified: verified,
            parity_verified,
            source_safe_to_delete: parity_verified && offsite_backup_verified,
            files: results,
        })
    }
}

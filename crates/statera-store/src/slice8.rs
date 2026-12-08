//! Slice S8 Persistence: Open Banking (`camt.053`, `pain.001` dual-control, `DATEV EXTF`,
//! `SEPA GiroCode`), Cedar-Compatible Role Policy + `WebAuthn` Passkeys, Hospitality
//! Multi-Venue Rooms/Menus/Gift Vouchers/Loyalty (`SKR03 1718`), and the Server-Native
//! Auto-Sorting / Auto-Renaming `GoBD` Document Vault (`SQLite FTS5` + `ML-DSA-65`).

use std::path::Path;
use std::process::Command;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::banking::{
    Action, BankImportOutcome, PolicyDecision, Role, SepaBatchOutcome, check_passkey_sign_count,
    eval_role_policy, evaluate_sepa_batch, import_bank_tx,
};
use statera_core::docvault::{
    ClassifierHint, DocCategory, DocIngestOutcome, DocMutation, DocMutationOutcome,
    classify_and_plan_document, evaluate_doc_ingest, evaluate_doc_mutation,
    is_canonical_rel_path_safe,
};
use statera_core::hospitality::{
    DiningMode, VoucherRedeemOutcome, add_loyalty_points, can_issue_voucher, hospitality_vat_bps,
    redeem_voucher,
};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits, PeriodId};
use statera_pqc::{sha3_256_hex, sign_detached};

use crate::db::{StateraDb, StoreError};
use crate::german::{
    SepaCreditTransfer, parse_camt053_entries, render_datev_extf_csv, render_sepa_pain001_xml,
};

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankTxRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub bank_account: String,
    pub bank_tx_id: String,
    pub tx_hash_sha3: String,
    pub booking_date: String,
    pub amount_minor: MinorUnits,
    pub is_credit: bool,
    pub remittance_info: String,
    pub matched_ref: String,
    pub move_id: Option<u64>,
    pub imported_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankImportReport {
    pub imported: u64,
    pub duplicates: u64,
    pub matched_invoices: u64,
    pub entries: Vec<BankTxRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaBatchRequest {
    pub msg_id: String,
    pub execution_date: String,
    pub debtor_name: String,
    pub debtor_iban: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub amount_minor: MinorUnits,
    pub threshold_minor: MinorUnits,
    pub remittance_info: String,
    pub passkey_cosigned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaBatchRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub msg_id: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub amount_minor: MinorUnits,
    pub outcome: SepaBatchOutcome,
    pub passkey_cosigned: bool,
    pub pain001_xml: String,
    pub ml_dsa_sig_prefix: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeyRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub credential_id: String,
    pub label: String,
    pub role: Role,
    pub sign_count: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyCheckResult {
    pub role: Role,
    pub action: Action,
    pub passkey_verified: bool,
    pub decision: PolicyDecision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VenueSpaceRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub room_name: String,
    pub capacity_seated: u64,
    pub capacity_standing: u64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMenuItem {
    pub venue_name: String,
    pub category: String,
    pub name: String,
    pub price_minor: MinorUnits,
    pub dining_mode: DiningMode,
    pub allergens: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItemRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub category: String,
    pub name: String,
    pub price_minor: MinorUnits,
    pub dining_mode: DiningMode,
    pub vat_bps: u32,
    pub allergens: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GiftVoucherRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub code: String,
    pub recipient_name: String,
    pub initial_minor: MinorUnits,
    pub balance_minor: MinorUnits,
    pub issue_move_id: Option<u64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoucherRedeemResult {
    pub code: String,
    pub outcome: VoucherRedeemOutcome,
    pub remaining_minor: MinorUnits,
    pub move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoyaltyAccountRow {
    pub contact_id: u64,
    pub company_id: CompanyId,
    pub stamps: u64,
    pub points: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocIngestRequest {
    pub original_filename: String,
    pub raw_bytes: Vec<u8>,
    pub text_override: Option<String>,
    pub hint: Option<ClassifierHint>,
    pub classifier_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocVaultRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub sha3_256: String,
    pub original_name: String,
    pub canonical_filename: String,
    pub canonical_rel_path: String,
    pub category: DocCategory,
    pub folder: String,
    pub venue: String,
    pub counterparty: String,
    pub doc_date: String,
    pub doc_ref: String,
    pub amount_minor: MinorUnits,
    pub retention_years: u32,
    pub gobd_locked: bool,
    pub superseded_by_id: Option<u64>,
    pub summary: String,
    pub classifier_source: String,
    pub ml_dsa_sig_prefix: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocIngestResult {
    pub outcome: DocIngestOutcome,
    pub document: DocVaultRow,
    pub written_disk_path: Option<String>,
}

/// Extract searchable text from uploaded/dropped document bytes.
/// Handles UTF-8 (`TXT`, `MD`, `XML`, `XRechnung`, `CAMT.053`, `CSV`, `JSON`) natively
/// and falls back to `pdftotext` for `.pdf` when installed on the host.
pub fn extract_text_from_bytes(filename: &str, raw_bytes: &[u8]) -> String {
    if filename.to_ascii_lowercase().ends_with(".pdf")
        && raw_bytes.starts_with(b"%PDF")
        && let Ok(mut child) = Command::new("/usr/bin/pdftotext")
            .arg("-")
            .arg("-")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write as _;
            let _ = stdin.write_all(raw_bytes);
        }
        if let Ok(output) = child.wait_with_output()
            && output.status.success()
        {
            let s = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if !s.is_empty() {
                return s;
            }
        }
    }
    if let Ok(utf8) = std::str::from_utf8(raw_bytes) {
        return utf8.to_owned();
    }
    // Printable ASCII fallback for binary blobs or scans
    raw_bytes
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' || b == b'\n' || b == b'\t' {
                char::from(b)
            } else {
                ' '
            }
        })
        .collect()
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
    pub fn ensure_slice8_tables(&self) -> Result<(), StoreError> {
        self.ensure_slice7_tables()?;
        self.conn_ref().execute_batch(
            "CREATE TABLE IF NOT EXISTS bank_transactions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                bank_account TEXT NOT NULL,
                bank_tx_id TEXT NOT NULL,
                tx_hash_sha3 TEXT NOT NULL,
                booking_date TEXT NOT NULL,
                amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
                is_credit INTEGER NOT NULL,
                remittance_info TEXT NOT NULL DEFAULT '',
                matched_ref TEXT NOT NULL DEFAULT '',
                move_id INTEGER,
                imported_at TEXT NOT NULL,
                UNIQUE(company_id, bank_account, tx_hash_sha3)
            );
            CREATE TABLE IF NOT EXISTS sepa_batches (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                msg_id TEXT NOT NULL,
                creditor_name TEXT NOT NULL,
                creditor_iban TEXT NOT NULL,
                amount_minor INTEGER NOT NULL,
                outcome TEXT NOT NULL,
                passkey_cosigned INTEGER NOT NULL,
                pain001_xml TEXT NOT NULL,
                ml_dsa_sig_hex TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS passkey_credentials (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                credential_id TEXT NOT NULL,
                label TEXT NOT NULL,
                role TEXT NOT NULL,
                public_key_hex TEXT NOT NULL,
                sign_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                UNIQUE(company_id, credential_id)
            );
            CREATE TABLE IF NOT EXISTS policy_audit_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                role TEXT NOT NULL,
                action TEXT NOT NULL,
                passkey_verified INTEGER NOT NULL,
                decision TEXT NOT NULL,
                evaluated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS hospitality_venues (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                venue_name TEXT NOT NULL,
                room_name TEXT NOT NULL,
                capacity_seated INTEGER NOT NULL DEFAULT 0,
                capacity_standing INTEGER NOT NULL DEFAULT 0,
                notes TEXT NOT NULL DEFAULT '',
                UNIQUE(company_id, venue_name, room_name)
            );
            CREATE TABLE IF NOT EXISTS hospitality_menu_items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                venue_name TEXT NOT NULL,
                category TEXT NOT NULL,
                name TEXT NOT NULL,
                price_minor INTEGER NOT NULL CHECK (price_minor >= 0),
                dining_mode TEXT NOT NULL,
                vat_bps INTEGER NOT NULL,
                allergens TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS gift_vouchers (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                code TEXT NOT NULL,
                recipient_name TEXT NOT NULL,
                initial_minor INTEGER NOT NULL CHECK (initial_minor > 0),
                balance_minor INTEGER NOT NULL CHECK (balance_minor >= 0),
                issue_move_id INTEGER,
                created_at TEXT NOT NULL,
                UNIQUE(company_id, code)
            );
            CREATE TABLE IF NOT EXISTS loyalty_accounts (
                contact_id INTEGER PRIMARY KEY REFERENCES crm_contacts(id),
                company_id INTEGER NOT NULL,
                stamps INTEGER NOT NULL DEFAULT 0,
                points INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS doc_vault (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                sha3_256 TEXT NOT NULL,
                original_name TEXT NOT NULL,
                canonical_filename TEXT NOT NULL,
                canonical_rel_path TEXT NOT NULL,
                category TEXT NOT NULL,
                folder TEXT NOT NULL,
                venue TEXT NOT NULL,
                counterparty TEXT NOT NULL,
                doc_date TEXT NOT NULL,
                doc_ref TEXT NOT NULL DEFAULT '',
                amount_minor INTEGER NOT NULL DEFAULT 0,
                retention_years INTEGER NOT NULL,
                gobd_locked INTEGER NOT NULL DEFAULT 1,
                superseded_by_id INTEGER,
                summary TEXT NOT NULL,
                extracted_text TEXT NOT NULL,
                classifier_source TEXT NOT NULL DEFAULT 'builtin',
                ml_dsa_sig_hex TEXT NOT NULL,
                created_at TEXT NOT NULL,
                UNIQUE(company_id, sha3_256)
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS doc_vault_fts USING fts5(
                doc_id UNINDEXED,
                company_id UNINDEXED,
                original_name,
                canonical_rel_path,
                category,
                venue,
                counterparty,
                doc_ref,
                summary,
                extracted_text
            );",
        )?;
        // Ensure SKR03 1718 exists for already-initialized companies.
        let _ = self.conn_ref().execute(
            "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
             SELECT id, 1718, 1710, 'Gift Vouchers & Deposits', 'Erhaltene Anzahlungen und Gutscheine', 'liability_current'
             FROM companies",
            [],
        );
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Open Banking: CAMT.053, SEPA pain.001 Dual-Control, DATEV EXTF
    // ------------------------------------------------------------------------

    /// Idempotent ISO 20022 `camt.053` bank statement import with automatic invoice/order
    /// reference matching and balanced double-entry posting (`1200 Bank` / `1400 AR` / `1600 AP`).
    pub fn import_camt053_bank_statement(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        bank_account: &str,
        xml: &str,
    ) -> Result<BankImportReport, StoreError> {
        self.ensure_slice8_tables()?;
        let parsed = parse_camt053_entries(xml);
        let acct = if bank_account.trim().is_empty() {
            "DE-MAIN-BANK"
        } else {
            bank_account.trim()
        };

        let mut imported = 0_u64;
        let mut duplicates = 0_u64;
        let mut matched_invoices = 0_u64;

        for entry in parsed {
            let hash_preimage = format!(
                "{company_id}|{acct}|{}|{}|{}|{}",
                entry.bank_tx_id, entry.booking_date, entry.amount_minor, entry.is_credit
            );
            let tx_hash_sha3 = sha3_256_hex(hash_preimage.as_bytes());
            let seen: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM bank_transactions
                 WHERE company_id = ?1 AND bank_account = ?2 AND tx_hash_sha3 = ?3",
                params![to_i64(company_id)?, acct, tx_hash_sha3],
                |r| r.get(0),
            )?;
            match import_bank_tx(seen > 0, entry.amount_minor) {
                BankImportOutcome::RejectedZero => continue,
                BankImportOutcome::DuplicateNoop => {
                    duplicates += 1;
                    continue;
                }
                BankImportOutcome::Imported => {}
            }

            // Try to auto-match a posted invoice or sales order reference mentioned in remittance
            let matched_ref: String = {
                let mut found = String::new();
                let mut stmt = self.conn_ref().prepare(
                    "SELECT reference FROM journal_moves
                     WHERE company_id = ?1 AND state = 'posted' AND length(reference) >= 4
                     ORDER BY id DESC LIMIT 100",
                )?;
                let refs = stmt.query_map(params![to_i64(company_id)?], |r| r.get::<_, String>(0))?;
                let rem_up = entry.remittance_info.to_ascii_uppercase();
                for r in refs {
                    let candidate = r?;
                    let cand_up = candidate.to_ascii_uppercase();
                    let stripped = cand_up.strip_prefix("INV-").unwrap_or(&cand_up);
                    if rem_up.contains(&cand_up) || (stripped.len() >= 4 && rem_up.contains(stripped)) {
                        found = candidate;
                        break;
                    }
                }
                found
            };
            if !matched_ref.is_empty() {
                matched_invoices += 1;
            }

            // Post balanced double-entry move via canonical ledger path
            let idem_key = format!("camt053:{company_id}:{acct}:{tx_hash_sha3}");
            let lines = if entry.is_credit {
                vec![
                    JournalLine {
                        company_id,
                        account_id: 1200,
                        debit: entry.amount_minor,
                        credit: 0,
                        label: format!("CAMT.053 CRDT {}", entry.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: 1400,
                        debit: 0,
                        credit: entry.amount_minor,
                        label: format!(
                            "Clear AR {}",
                            if matched_ref.is_empty() {
                                &entry.remittance_info
                            } else {
                                &matched_ref
                            }
                        ),
                    },
                ]
            } else {
                vec![
                    JournalLine {
                        company_id,
                        account_id: 1600,
                        debit: entry.amount_minor,
                        credit: 0,
                        label: format!("Clear AP {}", entry.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: 1200,
                        debit: 0,
                        credit: entry.amount_minor,
                        label: format!("CAMT.053 DBIT {}", entry.remittance_info),
                    },
                ]
            };
            let draft = JournalMove {
                id: 0,
                company_id,
                period_id,
                state: MoveState::Draft,
                reference: entry.bank_tx_id.clone(),
                lines,
            };
            let post_res = self.post_journal_move(&idem_key, &draft)?;

            let now = Utc::now().to_rfc3339();
            let tx = self
                .conn_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT INTO bank_transactions
                 (company_id, bank_account, bank_tx_id, tx_hash_sha3, booking_date, amount_minor,
                  is_credit, remittance_info, matched_ref, move_id, imported_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    to_i64(company_id)?,
                    acct,
                    entry.bank_tx_id,
                    tx_hash_sha3,
                    entry.booking_date,
                    to_i64(entry.amount_minor)?,
                    i64::from(entry.is_credit),
                    entry.remittance_info,
                    matched_ref,
                    post_res.move_id.map(to_i64).transpose()?,
                    now
                ],
            )?;
            let audit = format!(
                "bank.camt053.import|acct={acct}|tx={}|amt={}|matched={matched_ref}",
                entry.bank_tx_id, entry.amount_minor
            );
            Self::append_audit_event_tx(&tx, "bank.camt053.import", audit.as_bytes())?;
            tx.commit()?;
            imported += 1;
        }

        let entries = self.list_bank_transactions(company_id)?;
        Ok(BankImportReport {
            imported,
            duplicates,
            matched_invoices,
            entries,
        })
    }

    pub fn list_bank_transactions(&self, company_id: CompanyId) -> Result<Vec<BankTxRow>, StoreError> {
        self.ensure_slice8_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, bank_account, bank_tx_id, tx_hash_sha3, booking_date, amount_minor,
                    is_credit, remittance_info, matched_ref, move_id, imported_at
             FROM bank_transactions WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, Option<i64>>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, bank_account, bank_tx_id, tx_hash_sha3, booking_date, amount_minor, is_credit, remittance_info, matched_ref, move_id, imported_at) = item?;
            out.push(BankTxRow {
                id: to_u64(id)?,
                company_id,
                bank_account,
                bank_tx_id,
                tx_hash_sha3,
                booking_date,
                amount_minor: to_u64(amount_minor)?,
                is_credit: is_credit != 0,
                remittance_info,
                matched_ref,
                move_id: move_id.map(to_u64).transpose()?,
                imported_at,
            });
        }
        Ok(out)
    }

    /// Create an outbound SEPA `pain.001.001.09` credit transfer batch, strictly enforced
    /// by Lean-proved `evaluate_sepa_batch` (period lock + Passkey dual-control + `ML-DSA-65`).
    pub fn create_sepa_pain001_batch(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        req: &SepaBatchRequest,
    ) -> Result<SepaBatchRow, StoreError> {
        self.ensure_slice8_tables()?;
        let locked: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM locked_periods WHERE company_id = ?1 AND period_id = ?2",
            params![to_i64(company_id)?, to_i64(period_id)?],
            |r| r.get(0),
        )?;
        let xml = render_sepa_pain001_xml(&SepaCreditTransfer {
            msg_id: req.msg_id.clone(),
            execution_date: req.execution_date.clone(),
            debtor_name: req.debtor_name.clone(),
            debtor_iban: req.debtor_iban.clone(),
            creditor_name: req.creditor_name.clone(),
            creditor_iban: req.creditor_iban.clone(),
            amount_minor: req.amount_minor,
            remittance_info: req.remittance_info.clone(),
        });
        let kp = self.active_audit_keypair()?;
        let sig_hex = sign_detached(&kp, xml.as_bytes())?;
        let outcome = evaluate_sepa_batch(
            req.amount_minor,
            req.threshold_minor,
            locked > 0,
            req.passkey_cosigned,
            !sig_hex.is_empty(),
        );
        let outcome_str = serde_json::to_string(&outcome)?
            .trim_matches('"')
            .to_owned();
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO sepa_batches
             (company_id, msg_id, creditor_name, creditor_iban, amount_minor, outcome,
              passkey_cosigned, pain001_xml, ml_dsa_sig_hex, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                to_i64(company_id)?,
                req.msg_id,
                req.creditor_name,
                req.creditor_iban,
                to_i64(req.amount_minor)?,
                outcome_str,
                i64::from(req.passkey_cosigned),
                xml,
                sig_hex,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "bank.sepa.pain001|id={id}|msg={}|amt={}|outcome={outcome_str}",
            req.msg_id, req.amount_minor
        );
        Self::append_audit_event_tx(&tx, "bank.sepa.pain001", audit.as_bytes())?;
        tx.commit()?;
        Ok(SepaBatchRow {
            id,
            company_id,
            msg_id: req.msg_id.clone(),
            creditor_name: req.creditor_name.clone(),
            creditor_iban: req.creditor_iban.clone(),
            amount_minor: req.amount_minor,
            outcome,
            passkey_cosigned: req.passkey_cosigned,
            pain001_xml: xml,
            ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(),
            created_at: now,
        })
    }

    pub fn list_sepa_batches(&self, company_id: CompanyId) -> Result<Vec<SepaBatchRow>, StoreError> {
        self.ensure_slice8_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, msg_id, creditor_name, creditor_iban, amount_minor, outcome,
                    passkey_cosigned, pain001_xml, ml_dsa_sig_hex, created_at
             FROM sepa_batches WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, msg_id, creditor_name, creditor_iban, amount_minor, outcome_str, pk, pain001_xml, sig, created_at) = item?;
            let outcome: SepaBatchOutcome =
                serde_json::from_str(&format!("\"{outcome_str}\"")).unwrap_or(SepaBatchOutcome::RejectedZero);
            out.push(SepaBatchRow {
                id: to_u64(id)?,
                company_id,
                msg_id,
                creditor_name,
                creditor_iban,
                amount_minor: to_u64(amount_minor)?,
                outcome,
                passkey_cosigned: pk != 0,
                pain001_xml,
                ml_dsa_sig_prefix: sig.chars().take(24).collect(),
                created_at,
            });
        }
        Ok(out)
    }

    /// Export full `DATEV EXTF` Buchungsstapel CSV for the company's posted journal moves.
    pub fn export_datev_extf_csv(&self, company_id: CompanyId) -> Result<String, StoreError> {
        let name = self.company_name(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id FROM journal_moves WHERE company_id = ?1 AND state = 'posted' ORDER BY id ASC",
        )?;
        let ids = stmt.query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?;
        let mut moves = Vec::new();
        for id in ids {
            let mv = self.get_journal_move(to_u64(id?)?)?;
            moves.push(mv);
        }
        Ok(render_datev_extf_csv(&name, &moves))
    }

    // ------------------------------------------------------------------------
    // Open Security: Passkey Store (Monotonic Sign-Count) & Cedar Role Policy
    // ------------------------------------------------------------------------

    pub fn register_security_passkey(
        &mut self,
        company_id: CompanyId,
        credential_id: &str,
        label: &str,
        role: Role,
        public_key_hex: &str,
    ) -> Result<PasskeyRow, StoreError> {
        self.ensure_slice8_tables()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO passkey_credentials
             (company_id, credential_id, label, role, public_key_hex, sign_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                to_i64(company_id)?,
                credential_id.trim(),
                label.trim(),
                role.as_str(),
                public_key_hex.trim(),
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!(
            "security.passkey.register|id={id}|cred={}|role={}",
            credential_id.trim(),
            role.as_str()
        );
        Self::append_audit_event_tx(&tx, "security.passkey.register", audit.as_bytes())?;
        tx.commit()?;
        Ok(PasskeyRow {
            id,
            company_id,
            credential_id: credential_id.trim().to_owned(),
            label: label.trim().to_owned(),
            role,
            sign_count: 0,
            created_at: now,
        })
    }

    /// Verify a `WebAuthn` hardware Passkey assertion using Lean-proved strictly monotonic
    /// `check_passkey_sign_count` (rejects cloned/replayed tokens).
    pub fn verify_passkey_assertion(
        &mut self,
        company_id: CompanyId,
        credential_id: &str,
        new_sign_count: u64,
    ) -> Result<bool, StoreError> {
        self.ensure_slice8_tables()?;
        let stored: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT sign_count FROM passkey_credentials WHERE company_id = ?1 AND credential_id = ?2",
                params![to_i64(company_id)?, credential_id.trim()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(stored_i) = stored else {
            return Ok(false);
        };
        let stored_u = to_u64(stored_i)?;
        if !check_passkey_sign_count(stored_u, new_sign_count) {
            return Ok(false);
        }
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE passkey_credentials SET sign_count = ?1 WHERE company_id = ?2 AND credential_id = ?3",
            params![to_i64(new_sign_count)?, to_i64(company_id)?, credential_id.trim()],
        )?;
        let audit = format!(
            "security.passkey.verify|cred={}|old={stored_u}|new={new_sign_count}",
            credential_id.trim()
        );
        Self::append_audit_event_tx(&tx, "security.passkey.verify", audit.as_bytes())?;
        tx.commit()?;
        Ok(true)
    }

    pub fn evaluate_and_log_policy(
        &mut self,
        company_id: CompanyId,
        role: Role,
        action: Action,
        passkey_verified: bool,
    ) -> Result<PolicyCheckResult, StoreError> {
        self.ensure_slice8_tables()?;
        let decision = eval_role_policy(role, action, passkey_verified);
        let dec_str = match decision {
            PolicyDecision::Allow => "allow",
            PolicyDecision::Deny => "deny",
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO policy_audit_log (company_id, role, action, passkey_verified, decision, evaluated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                role.as_str(),
                action.as_str(),
                i64::from(passkey_verified),
                dec_str,
                now
            ],
        )?;
        Ok(PolicyCheckResult {
            role,
            action,
            passkey_verified,
            decision,
        })
    }

    // ------------------------------------------------------------------------
    // Hospitality Multi-Venue Spaces, Menu Catalog, Gift Vouchers & Loyalty
    // ------------------------------------------------------------------------

    pub fn add_venue_space(
        &mut self,
        company_id: CompanyId,
        venue_name: &str,
        room_name: &str,
        capacity_seated: u64,
        capacity_standing: u64,
        notes: &str,
    ) -> Result<VenueSpaceRow, StoreError> {
        self.ensure_slice8_tables()?;
        self.conn_ref().execute(
            "INSERT INTO hospitality_venues
             (company_id, venue_name, room_name, capacity_seated, capacity_standing, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, venue_name, room_name) DO UPDATE SET
               capacity_seated = excluded.capacity_seated,
               capacity_standing = excluded.capacity_standing,
               notes = excluded.notes",
            params![
                to_i64(company_id)?,
                venue_name.trim(),
                room_name.trim(),
                to_i64(capacity_seated)?,
                to_i64(capacity_standing)?,
                notes.trim()
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM hospitality_venues WHERE company_id = ?1 AND venue_name = ?2 AND room_name = ?3",
            params![to_i64(company_id)?, venue_name.trim(), room_name.trim()],
            |r| r.get(0),
        )?;
        Ok(VenueSpaceRow {
            id: to_u64(id)?,
            company_id,
            venue_name: venue_name.trim().to_owned(),
            room_name: room_name.trim().to_owned(),
            capacity_seated,
            capacity_standing,
            notes: notes.trim().to_owned(),
        })
    }

    pub fn list_venue_spaces(&self, company_id: CompanyId) -> Result<Vec<VenueSpaceRow>, StoreError> {
        self.ensure_slice8_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, room_name, capacity_seated, capacity_standing, notes
             FROM hospitality_venues WHERE company_id = ?1 ORDER BY venue_name ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, room_name, seated, standing, notes) = item?;
            out.push(VenueSpaceRow {
                id: to_u64(id)?,
                company_id,
                venue_name,
                room_name,
                capacity_seated: to_u64(seated)?,
                capacity_standing: to_u64(standing)?,
                notes,
            });
        }
        Ok(out)
    }

    pub fn add_menu_item(
        &mut self,
        company_id: CompanyId,
        item: &NewMenuItem,
    ) -> Result<MenuItemRow, StoreError> {
        self.ensure_slice8_tables()?;
        let vat_bps = hospitality_vat_bps(item.dining_mode);
        self.conn_ref().execute(
            "INSERT INTO hospitality_menu_items
             (company_id, venue_name, category, name, price_minor, dining_mode, vat_bps, allergens)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                to_i64(company_id)?,
                item.venue_name.trim(),
                item.category.trim(),
                item.name.trim(),
                to_i64(item.price_minor)?,
                item.dining_mode.as_str(),
                i64::from(vat_bps),
                item.allergens.trim()
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(MenuItemRow {
            id,
            company_id,
            venue_name: item.venue_name.trim().to_owned(),
            category: item.category.trim().to_owned(),
            name: item.name.trim().to_owned(),
            price_minor: item.price_minor,
            dining_mode: item.dining_mode,
            vat_bps,
            allergens: item.allergens.trim().to_owned(),
        })
    }

    pub fn list_menu_items(&self, company_id: CompanyId) -> Result<Vec<MenuItemRow>, StoreError> {
        self.ensure_slice8_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, category, name, price_minor, dining_mode, vat_bps, allergens
             FROM hospitality_menu_items WHERE company_id = ?1 ORDER BY venue_name ASC, category ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, category, name, price_minor, mode_s, vat_i, allergens) = item?;
            out.push(MenuItemRow {
                id: to_u64(id)?,
                company_id,
                venue_name,
                category,
                name,
                price_minor: to_u64(price_minor)?,
                dining_mode: DiningMode::parse(&mode_s),
                vat_bps: u32::try_from(vat_i).unwrap_or(1900),
                allergens,
            });
        }
        Ok(out)
    }

    /// Issue a hospitality Gift Voucher backed by balanced double-entry deferred liability
    /// (`Dr 1000 Cash / Cr 1718 Gift Vouchers & Deposits`).
    pub fn issue_gift_voucher(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        code: &str,
        recipient_name: &str,
        amount_minor: MinorUnits,
    ) -> Result<GiftVoucherRow, StoreError> {
        self.ensure_slice8_tables()?;
        if !can_issue_voucher(amount_minor) {
            return Err(StoreError::Integrity("voucher amount must be > 0".to_owned()));
        }
        let clean_code = code.trim().to_ascii_uppercase();
        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("VOUCHER-{clean_code}"),
            lines: vec![
                JournalLine {
                    company_id,
                    account_id: 1000,
                    debit: amount_minor,
                    credit: 0,
                    label: format!("Gift Voucher Issued {clean_code} ({})", recipient_name.trim()),
                },
                JournalLine {
                    company_id,
                    account_id: 1718,
                    debit: 0,
                    credit: amount_minor,
                    label: format!("Deferred Voucher Liability {clean_code}"),
                },
            ],
        };
        let post = self.post_journal_move(&format!("voucher.issue:{company_id}:{clean_code}"), &draft)?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO gift_vouchers (company_id, code, recipient_name, initial_minor, balance_minor, issue_move_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
            params![
                to_i64(company_id)?,
                clean_code,
                recipient_name.trim(),
                to_i64(amount_minor)?,
                post.move_id.map(to_i64).transpose()?,
                now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("voucher.issue|id={id}|code={clean_code}|amt={amount_minor}");
        Self::append_audit_event_tx(&tx, "voucher.issue", audit.as_bytes())?;
        tx.commit()?;
        Ok(GiftVoucherRow {
            id,
            company_id,
            code: clean_code,
            recipient_name: recipient_name.trim().to_owned(),
            initial_minor: amount_minor,
            balance_minor: amount_minor,
            issue_move_id: post.move_id,
            created_at: now,
        })
    }

    /// Redeem a Gift Voucher against `SKR03 1718`, strictly enforcing Lean-proved
    /// non-overdraw & conservation (`new_balance + redeem_minor == old_balance`).
    pub fn redeem_gift_voucher(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        code: &str,
        redeem_minor: MinorUnits,
        venue_name: &str,
    ) -> Result<VoucherRedeemResult, StoreError> {
        self.ensure_slice8_tables()?;
        let clean_code = code.trim().to_ascii_uppercase();
        let row: Option<(i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT id, balance_minor FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                params![to_i64(company_id)?, clean_code],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((voucher_id_i, bal_i)) = row else {
            return Err(StoreError::NotFound(format!("gift voucher {clean_code}")));
        };
        let bal = to_u64(bal_i)?;
        let outcome = redeem_voucher(bal, redeem_minor);
        let VoucherRedeemOutcome::Redeemed { new_balance } = outcome else {
            return Ok(VoucherRedeemResult {
                code: clean_code,
                outcome,
                remaining_minor: bal,
                move_id: None,
            });
        };

        // Exact 19% hospitality dine-in split (net + vat == redeem_minor)
        let net_minor = (redeem_minor * 10_000) / 11_900;
        let vat_minor = redeem_minor - net_minor;
        let mut lines = vec![
            JournalLine {
                company_id,
                account_id: 1718,
                debit: redeem_minor,
                credit: 0,
                label: format!("Redeem Voucher {clean_code} ({})", venue_name.trim()),
            },
            JournalLine {
                company_id,
                account_id: 8400,
                debit: 0,
                credit: net_minor,
                label: format!("Voucher Revenue 19% ({})", venue_name.trim()),
            },
        ];
        if vat_minor > 0 {
            lines.push(JournalLine {
                company_id,
                account_id: 1776,
                debit: 0,
                credit: vat_minor,
                label: format!("USt 19% Voucher {clean_code}"),
            });
        }
        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("REDEEM-{clean_code}-{new_balance}"),
            lines,
        };
        let post = self.post_journal_move(
            &format!("voucher.redeem:{company_id}:{clean_code}:{bal}->{new_balance}"),
            &draft,
        )?;
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "UPDATE gift_vouchers SET balance_minor = ?1 WHERE id = ?2",
            params![to_i64(new_balance)?, voucher_id_i],
        )?;
        let audit = format!(
            "voucher.redeem|code={clean_code}|amt={redeem_minor}|rem={new_balance}|venue={}",
            venue_name.trim()
        );
        Self::append_audit_event_tx(&tx, "voucher.redeem", audit.as_bytes())?;
        tx.commit()?;
        Ok(VoucherRedeemResult {
            code: clean_code,
            outcome,
            remaining_minor: new_balance,
            move_id: post.move_id,
        })
    }

    pub fn list_gift_vouchers(&self, company_id: CompanyId) -> Result<Vec<GiftVoucherRow>, StoreError> {
        self.ensure_slice8_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, code, recipient_name, initial_minor, balance_minor, issue_move_id, created_at
             FROM gift_vouchers WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, code, recipient_name, initial_minor, balance_minor, issue_move_id, created_at) = item?;
            out.push(GiftVoucherRow {
                id: to_u64(id)?,
                company_id,
                code,
                recipient_name,
                initial_minor: to_u64(initial_minor)?,
                balance_minor: to_u64(balance_minor)?,
                issue_move_id: issue_move_id.map(to_u64).transpose()?,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn award_loyalty_points(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        stamps_earned: u64,
        points_earned: u64,
    ) -> Result<LoyaltyAccountRow, StoreError> {
        self.ensure_slice8_tables()?;
        let _ = self.get_crm_contact(contact_id)?;
        let cur: Option<(i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT stamps, points FROM loyalty_accounts WHERE contact_id = ?1",
                params![to_i64(contact_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (cur_stamps, cur_points) = match cur {
            Some((s, p)) => (to_u64(s)?, to_u64(p)?),
            None => (0, 0),
        };
        let next_stamps = add_loyalty_points(cur_stamps, stamps_earned);
        let next_points = add_loyalty_points(cur_points, points_earned);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO loyalty_accounts (contact_id, company_id, stamps, points, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(contact_id) DO UPDATE SET
               stamps = excluded.stamps,
               points = excluded.points,
               updated_at = excluded.updated_at",
            params![
                to_i64(contact_id)?,
                to_i64(company_id)?,
                to_i64(next_stamps)?,
                to_i64(next_points)?,
                now
            ],
        )?;
        Ok(LoyaltyAccountRow {
            contact_id,
            company_id,
            stamps: next_stamps,
            points: next_points,
            updated_at: now,
        })
    }

    // ------------------------------------------------------------------------
    // Auto-Sorting & Auto-Renaming GoBD Document Vault (SQLite FTS5 + ML-DSA-65)
    // ------------------------------------------------------------------------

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
        self.ensure_slice8_tables()?;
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

        // Check SHA3-256 deduplication first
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

        let kp = self.active_audit_keypair()?;
        let sig_preimage = format!(
            "doc.vault.v1|{company_id}|{sha3_hex}|{}|{}|{}",
            plan.canonical_rel_path,
            plan.category.as_str(),
            plan.retention_years
        );
        let sig_hex = sign_detached(&kp, sig_preimage.as_bytes())?;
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

        // Write physical auto-sorted, auto-renamed file under vault_root when provided.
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
        Self::append_audit_event_tx(&tx, "doc.vault.ingest", audit.as_bytes())?;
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
        self.ensure_slice8_tables()?;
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
        self.ensure_slice8_tables()?;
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
        self.ensure_slice8_tables()?;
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
        let kp = self.active_audit_keypair()?;
        let sig = sign_detached(&kp, format!("doc.mut|{doc_id}|{op:?}").as_bytes())?;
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
            Self::append_audit_event_tx(&tx, "doc.vault.supersede", audit.as_bytes())?;
            tx.commit()?;
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice8_open_banking_policy_hospitality_and_autosort_vault_end_to_end() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Alpine Gastro Group GmbH", "DE", "hospitality", "DE299112233")
            .expect("init");
        db.ensure_slice8_tables().expect("s8 tables");

        // 1. Multi-venue spaces & 19%/7% hospitality menu
        db.add_venue_space(1, "Seeblick Pavillon", "Seesaal", 220, 350, "Lakeside ballroom")
            .expect("venue 1");
        db.add_venue_space(1, "Kaminhaus Bistro", "Kaminzimmer", 65, 90, "Fine dining")
            .expect("venue 2");
        db.add_venue_space(1, "Ecklokal Nord", "Hauptraum", 45, 70, "Neighborhood bistro")
            .expect("venue 3");
        let item_in = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "Seeblick Pavillon".to_owned(),
                    category: "Bankett".to_owned(),
                    name: "Hochzeitsbuffet Deluxe".to_owned(),
                    price_minor: 8900,
                    dining_mode: DiningMode::DineIn,
                    allergens: "A,G".to_owned(),
                },
            )
            .expect("menu 19");
        assert_eq!(item_in.vat_bps, 1900);
        let item_to_go = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "Ecklokal Nord".to_owned(),
                    category: "Takeaway".to_owned(),
                    name: "Currywurst To-Go".to_owned(),
                    price_minor: 950,
                    dining_mode: DiningMode::Takeaway,
                    allergens: "A,J".to_owned(),
                },
            )
            .expect("menu 7");
        assert_eq!(item_to_go.vat_bps, 700);

        // 2. Gift Voucher issuance & redemption conservation (SKR03 1718)
        let v = db
            .issue_gift_voucher(1, 202_612, "GASTRO-XMAS-100", "Familie Lindner", 10_000)
            .expect("issue voucher");
        assert_eq!(v.balance_minor, 10_000);
        let over = db
            .redeem_gift_voucher(1, 202_612, "GASTRO-XMAS-100", 15_000, "Kaminhaus Bistro")
            .expect("overdraw check");
        assert_eq!(over.outcome, VoucherRedeemOutcome::RejectedInsufficient);
        let ok_red = db
            .redeem_gift_voucher(1, 202_612, "GASTRO-XMAS-100", 4000, "Kaminhaus Bistro")
            .expect("redeem");
        assert_eq!(ok_red.remaining_minor, 6000);

        // 3. Open Banking: CAMT.053 idempotent import + SEPA pain.001 dual-control + DATEV EXTF
        let camt = "<BkToCstmrStmt><Stmt><Ntry><Amt Ccy=\"EUR\">1485.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-08</Dt></BookgDt><AcctSvcrRef>SPK-2026-991</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>VOUCHER-GASTRO-XMAS-100</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry></Stmt></BkToCstmrStmt>";
        let imp1 = db
            .import_camt053_bank_statement(1, 202_612, "DE89370400440532013000", camt)
            .expect("camt 1");
        assert_eq!(imp1.imported, 1);
        assert_eq!(imp1.matched_invoices, 1);
        let imp2 = db
            .import_camt053_bank_statement(1, 202_612, "DE89370400440532013000", camt)
            .expect("camt 2 replay");
        assert_eq!(imp2.imported, 0);
        assert_eq!(imp2.duplicates, 1);

        let sepa_blocked = db
            .create_sepa_pain001_batch(
                1,
                202_612,
                &SepaBatchRequest {
                    msg_id: "SEPA-2026-01".to_owned(),
                    execution_date: "2026-12-09".to_owned(),
                    debtor_name: "Alpine Gastro Group GmbH".to_owned(),
                    debtor_iban: "DE89370400440532013000".to_owned(),
                    creditor_name: "Metro Cash & Carry GmbH".to_owned(),
                    creditor_iban: "DE12500105170648489890".to_owned(),
                    amount_minor: 250_000,
                    threshold_minor: 100_000,
                    remittance_info: "RE-2026-8812".to_owned(),
                    passkey_cosigned: false,
                },
            )
            .expect("sepa blocked");
        assert_eq!(sepa_blocked.outcome, SepaBatchOutcome::RejectedNeedsDualControl);

        let datev = db.export_datev_extf_csv(1).expect("datev");
        assert!(datev.starts_with("\"EXTF\";700;21;\"Buchungsstapel\""));

        // 4. Passkey monotonic sign-count + Cedar Policy
        db.register_security_passkey(1, "yubikey-owner-1", "Owner Hardware Key", Role::Owner, "abcd1234")
            .expect("reg pk");
        assert!(db.verify_passkey_assertion(1, "yubikey-owner-1", 1).expect("pk 1"));
        assert!(!db.verify_passkey_assertion(1, "yubikey-owner-1", 1).expect("pk replay"));
        let pol_waiter = db
            .evaluate_and_log_policy(1, Role::WaiterPos, Action::ExportPii, true)
            .expect("pol");
        assert_eq!(pol_waiter.decision, PolicyDecision::Deny);

        // 5. Auto-Sorting & Auto-Renaming Document Vault + SQLite FTS5 + GoBD Lock
        let doc_res = db
            .ingest_and_autosort_document(
                1,
                None,
                &DocIngestRequest {
                    original_filename: "IMG_9912.txt".to_owned(),
                    raw_bytes: b"Metro Cash & Carry GmbH\nRechnung RE-2026-8812\nDatum: 14.11.2026\nObjekt: Seeblick Pavillon\nGesamtbetrag Brutto: 1.482,50 EUR".to_vec(),
                    text_override: None,
                    hint: None,
                    classifier_source: "builtin".to_owned(),
                },
            )
            .expect("doc ingest");
        assert_eq!(doc_res.outcome, DocIngestOutcome::Stored);
        assert!(doc_res.document.canonical_rel_path.starts_with("2026/01_Eingangsrechnungen/2026-11-14_Seeblick-Pavillon_"));
        assert_eq!(doc_res.document.retention_years, 10);

        // Duplicate SHA3-256 is idempotent
        let dup_res = db
            .ingest_and_autosort_document(
                1,
                None,
                &DocIngestRequest {
                    original_filename: "copy_again.txt".to_owned(),
                    raw_bytes: b"Metro Cash & Carry GmbH\nRechnung RE-2026-8812\nDatum: 14.11.2026\nObjekt: Seeblick Pavillon\nGesamtbetrag Brutto: 1.482,50 EUR".to_vec(),
                    text_override: None,
                    hint: None,
                    classifier_source: "builtin".to_owned(),
                },
            )
            .expect("doc dup");
        assert_eq!(dup_res.outcome, DocIngestOutcome::DuplicateExisting);

        // FTS5 search finds it by content, venue, or ref!
        let hits = db.search_doc_vault(1, "Seeblick").expect("fts search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_ref, "RE-2026-8812");

        // GoBD lock blocks delete!
        let del = db
            .mutate_doc_vault(1, doc_res.document.id, DocMutation::Delete, None)
            .expect("gobd del");
        assert_eq!(del, DocMutationOutcome::DenyGobdImmutable);

        // Full ML-DSA-65 chain & double-entry ledger balance check passes!
        let rep = db.verify_all().expect("verify_all");
        assert!(rep.ok, "issues: {:?}", rep.issues);
        assert_eq!(rep.total_debit_minor, rep.total_credit_minor);
    }
}

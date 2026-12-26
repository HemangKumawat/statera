//! Open Banking (`camt.053`, `pain.001` dual-control, `DATEV EXTF`) and Passkey / Cedar policy store.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::banking::{
    Action, BankImportOutcome, PolicyDecision, Role, SepaBatchOutcome, check_passkey_sign_count,
    eval_role_policy, evaluate_sepa_batch, import_bank_tx,
};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, PeriodId};
use statera_pqc::{sha3_256_hex, sign_detached};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::{Camt053Entry, parse_camt053_entries};
use crate::slice8::{
    BankImportReport, BankTxRow, PasskeyRow, PolicyCheckResult, SepaBatchRequest, SepaBatchRow,
};

impl StateraDb {
    /// Idempotent ISO 20022 `camt.053` bank statement import with automatic invoice/order
    /// reference matching and balanced double-entry posting (`1200 Bank` / `1400 AR` / `1600 AP`).
    pub fn import_camt053_bank_statement(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        bank_account: &str,
        xml: &str,
    ) -> Result<BankImportReport, StoreError> {
        let entries = parse_camt053_entries(xml).map_err(StoreError::Integrity)?;
        self.import_bank_entries(company_id, period_id, bank_account, entries)
    }

    /// Idempotent multi-rail bank statement entry importer (`CAMT.053`, `MT940`, `FinTS`, `EBICS`, `PSD2`)
    /// with automatic invoice reference matching and balanced `SKR03` GL posting.
    pub fn import_bank_entries(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        bank_account: &str,
        parsed: Vec<Camt053Entry>,
    ) -> Result<BankImportReport, StoreError> {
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

            let matched_ref: String = {
                let mut found = String::new();
                let rem_up = entry.remittance_info.to_ascii_uppercase();
                let has_token = |hay: &str, needle: &str| -> bool {
                    if needle.len() < 4 { return false; }
                    let hb = hay.as_bytes();
                    hay.match_indices(needle).any(|(pos, _)| {
                        let before_ok = pos == 0 || !hb[pos - 1].is_ascii_alphanumeric();
                        let end = pos + needle.len();
                        let after_ok = end >= hb.len() || !hb[end].is_ascii_alphanumeric();
                        before_ok && after_ok
                    })
                };
                let candidates: Vec<String> = if entry.is_credit {
                    let mut s = self.conn_ref().prepare(
                        "SELECT reference FROM sales_orders WHERE company_id = ?1 AND invoiced = 1 AND state NOT IN ('paid', 'credited') ORDER BY id DESC LIMIT 200",
                    )?;
                    let mut v: Vec<String> = s.query_map(params![to_i64(company_id)?], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                    let mut jm = self.conn_ref().prepare(
                        "SELECT reference FROM journal_moves WHERE company_id = ?1 AND state = 'posted' AND (reference LIKE 'INV-%' OR reference LIKE 'RE-%' OR reference LIKE 'VOUCHER-%') ORDER BY id DESC LIMIT 200",
                    )?;
                    for r in jm.query_map(params![to_i64(company_id)?], |r| r.get::<_, String>(0))? {
                        let c = r?;
                        if !v.contains(&c) { v.push(c); }
                    }
                    v
                } else {
                    let mut s = self.conn_ref().prepare(
                        "SELECT reference FROM vendor_bills WHERE company_id = ?1 AND state IN ('posted', 'partially_paid') ORDER BY id DESC LIMIT 200",
                    )?;
                    s.query_map(params![to_i64(company_id)?], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?
                };
                for candidate in candidates {
                    let cand_up = candidate.to_ascii_uppercase();
                    let stripped = cand_up.strip_prefix("INV-").or_else(|| cand_up.strip_prefix("BILL-")).unwrap_or(&cand_up);
                    if has_token(&rem_up, &cand_up) || has_token(&rem_up, stripped) {
                        found = candidate;
                        break;
                    }
                }
                found
            };
            if !matched_ref.is_empty() {
                matched_invoices += 1;
            }

            let ca = self.chart_accounts(company_id)?;
            let (bank_code, receivable_code, payable_code) = (ca.bank, ca.ar, ca.ap);
            let vendor_adv_acc: u64 = if bank_code == 1200 { 1518 } else { 1180 };
            let idem_key = format!("camt053:{company_id}:{acct}:{tx_hash_sha3}");
            let mut matched_ref_eff = matched_ref;
            let mut settle_order_ref: Option<(String, u64, u64)> = None;
            let mut settle_bill_ref: Option<(String, u64, u64)> = None;
            let lines = if entry.is_credit {
                let mut ls = vec![JournalLine {
                    company_id, account_id: bank_code, debit: entry.amount_minor, credit: 0,
                    label: format!("CAMT.053 CRDT {}", entry.remittance_info),
                }];
                let stripped_ref = matched_ref_eff.strip_prefix("INV-").unwrap_or(&matched_ref_eff).to_owned();
                let order_info: Option<(i64, String)> = if stripped_ref.is_empty() {
                    None
                } else {
                    self.conn_ref().query_row(
                        "SELECT gross_total_minor, state FROM sales_orders WHERE company_id = ?1 AND reference = ?2 AND invoiced = 1",
                        params![to_i64(company_id)?, stripped_ref], |r| Ok((r.get(0)?, r.get(1)?)),
                    ).optional()?
                };
                let (ar_credit, overpay) = if let Some((og, st)) = order_info {
                    if st == "credited" {
                        matched_ref_eff.clear();
                        (0, entry.amount_minor)
                    } else {
                        let og_u = to_u64(og.max(0))?;
                        let prior = self.prior_settled_for_order(company_id, &stripped_ref, None)?;
                        let rem = og_u.saturating_sub(prior);
                        let ar_c = entry.amount_minor.min(rem);
                        if ar_c > 0 { settle_order_ref = Some((stripped_ref, prior.saturating_add(ar_c), og_u)); }
                        (ar_c, entry.amount_minor.saturating_sub(ar_c))
                    }
                } else {
                    (entry.amount_minor, 0)
                };
                if ar_credit > 0 {
                    ls.push(JournalLine { company_id, account_id: receivable_code, debit: 0, credit: ar_credit, label: format!("Clear AR {}", if matched_ref_eff.is_empty() { &entry.remittance_info } else { &matched_ref_eff }) });
                }
                if overpay > 0 {
                    self.conn_ref().execute(
                        "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Customer Advances / Overpayments', 'Erhaltene Anzahlungen / Kundenueberzahlungen', 'liability')",
                        params![to_i64(company_id)?, to_i64(ca.customer_advance_liability)?],
                    )?;
                    ls.push(JournalLine { company_id, account_id: ca.customer_advance_liability, debit: 0, credit: overpay, label: format!("Customer advance / overpayment {}", entry.remittance_info) });
                }
                ls
            } else {
                let stripped_bill = matched_ref_eff.strip_prefix("BILL-").unwrap_or(&matched_ref_eff).to_owned();
                let bill_info: Option<(i64, String)> = if stripped_bill.is_empty() {
                    None
                } else {
                    self.conn_ref().query_row(
                        "SELECT gross_minor, state FROM vendor_bills WHERE company_id = ?1 AND reference = ?2",
                        params![to_i64(company_id)?, stripped_bill], |r| Ok((r.get(0)?, r.get(1)?)),
                    ).optional()?
                };
                let (ap_debit, overpay) = if let Some((bg, st)) = bill_info {
                    if matches!(st.as_str(), "posted" | "partially_paid" | "paid") {
                        let bg_u = to_u64(bg.max(0))?;
                        let bill_prefixed = format!("BILL-{stripped_bill}");
                        let prior_i: i64 = self.conn_ref().query_row(
                            "SELECT COALESCE(SUM(amount_minor), 0) FROM bank_transactions
                             WHERE company_id = ?1 AND (TRIM(matched_ref) = ?2 OR TRIM(matched_ref) = ?3) AND is_credit = 0 AND move_id IS NOT NULL",
                            params![to_i64(company_id)?, stripped_bill, bill_prefixed], |r| r.get(0),
                        )?;
                        let prior = to_u64(prior_i.max(0))?;
                        let rem = bg_u.saturating_sub(prior);
                        let ap_d = entry.amount_minor.min(rem);
                        if ap_d > 0 { settle_bill_ref = Some((stripped_bill, prior.saturating_add(ap_d), bg_u)); }
                        (ap_d, entry.amount_minor.saturating_sub(ap_d))
                    } else {
                        matched_ref_eff.clear();
                        (0, entry.amount_minor)
                    }
                } else {
                    (entry.amount_minor, 0)
                };
                let mut ls = Vec::new();
                if ap_debit > 0 {
                    ls.push(JournalLine { company_id, account_id: payable_code, debit: ap_debit, credit: 0, label: format!("Clear AP {}", entry.remittance_info) });
                }
                if overpay > 0 {
                    self.conn_ref().execute(
                        "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Vendor Advances / Overpayments', 'Geleistete Anzahlungen / Lieferantenueberzahlungen', 'asset')",
                        params![to_i64(company_id)?, to_i64(vendor_adv_acc)?],
                    )?;
                    ls.push(JournalLine { company_id, account_id: vendor_adv_acc, debit: overpay, credit: 0, label: format!("Vendor advance / overpayment {}", entry.remittance_info) });
                }
                ls.push(JournalLine { company_id, account_id: bank_code, debit: 0, credit: entry.amount_minor, label: format!("CAMT.053 DBIT {}", entry.remittance_info) });
                ls
            };
            let bdate_trim = entry.booking_date.trim();
            let entry_period_id = if bdate_trim.is_empty() {
                period_id
            } else {
                let parsed_d = chrono::NaiveDate::parse_from_str(bdate_trim.get(..10).unwrap_or(bdate_trim), "%Y-%m-%d")
                    .map_err(|_| StoreError::Integrity(format!("invalid bank booking_date '{}': expected YYYY-MM-DD", entry.booking_date)))?;
                let y = u64::try_from(chrono::Datelike::year(&parsed_d)).map_err(|_| StoreError::IntConv)?;
                let m = u64::from(chrono::Datelike::month(&parsed_d));
                let d = u64::from(chrono::Datelike::day(&parsed_d));
                let p = y * 10_000 + m * 100 + d;
                if !(19_900_101..=21_001_231).contains(&p) {
                    return Err(StoreError::Integrity(format!("out-of-range bank booking_date '{}'", entry.booking_date)));
                }
                p
            };
            let matched_ref = matched_ref_eff;
            let draft = JournalMove {
                id: 0,
                company_id,
                period_id: entry_period_id,
                state: MoveState::Draft,
                reference: entry.bank_tx_id.clone(),
                lines,
            };
            self.run_atomic_tx("import_bank_entry", |db| {
                let post_res = db.post_journal_move(&idem_key, &draft)?;
                let now = Utc::now().to_rfc3339();
                let signer = db.audit_signer()?;
                let tx = db.conn_mut().savepoint()?;
                tx.execute(
                    "INSERT INTO bank_transactions
                     (company_id, bank_account, bank_tx_id, tx_hash_sha3, booking_date, amount_minor,
                      is_credit, remittance_info, matched_ref, move_id, imported_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        to_i64(company_id)?, acct, entry.bank_tx_id, tx_hash_sha3, entry.booking_date,
                        to_i64(entry.amount_minor)?, i64::from(entry.is_credit), entry.remittance_info,
                        matched_ref, post_res.move_id.map(to_i64).transpose()?, now
                    ],
                )?;
                if let Some((ref oref, tot_paid, og)) = settle_order_ref {
                    let st_new = if tot_paid >= og { "paid" } else { "partially_paid" };
                    tx.execute("UPDATE sales_orders SET state = ?1 WHERE company_id = ?2 AND reference = ?3 AND state != 'credited'", params![st_new, to_i64(company_id)?, oref])?;
                }
                if let Some((ref bref, tot_paid, bg)) = settle_bill_ref {
                    let st_new = if tot_paid >= bg { "paid" } else { "partially_paid" };
                    tx.execute("UPDATE vendor_bills SET state = ?1 WHERE company_id = ?2 AND reference = ?3 AND state IN ('posted', 'partially_paid', 'paid')", params![st_new, to_i64(company_id)?, bref])?;
                }
                let audit = format!(
                    "bank.camt053.import|acct={acct}|tx={}|amt={}|matched={matched_ref}",
                    entry.bank_tx_id, entry.amount_minor
                );
                signer.append_tx_company(&tx, company_id, "bank.camt053.import", audit.as_bytes())?;
                tx.commit()?;
                Ok(())
            })?;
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
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, bank_account, bank_tx_id, tx_hash_sha3, booking_date, amount_minor, is_credit, remittance_info, matched_ref, move_id, imported_at
             FROM bank_transactions WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?, r.get::<_, i64>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?, r.get::<_, Option<i64>>(9)?, r.get::<_, String>(10)?))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, bank_account, bank_tx_id, tx_hash_sha3, booking_date, amount_minor, is_credit, remittance_info, matched_ref, move_id, imported_at) = item?;
            out.push(BankTxRow {
                id: to_u64(id)?, company_id, bank_account, bank_tx_id, tx_hash_sha3, booking_date,
                amount_minor: to_u64(amount_minor)?, is_credit: is_credit != 0, remittance_info, matched_ref,
                move_id: move_id.map(to_u64).transpose()?, imported_at,
            });
        }
        Ok(out)
    }

    #[expect(clippy::too_many_arguments, reason = "explicit debtor/creditor structured addresses and EU 2024/886 VoP status")]
    pub fn create_sepa_pain001_batch_structured(
        &mut self, company_id: CompanyId, period_id: PeriodId, req: &SepaBatchRequest,
        debtor_address: &crate::german::SepaPostalAddress, creditor_address: &crate::german::SepaPostalAddress,
        vop_status: crate::german::VopStatus, allow_close_match_override: bool,
    ) -> Result<SepaBatchRow, StoreError> {
        let tx = crate::german::SepaStructuredTransfer {
            msg_id: req.msg_id.clone(), creditor_name: req.creditor_name.clone(), creditor_iban: req.creditor_iban.clone(),
            creditor_address: creditor_address.clone(), amount_minor: req.amount_minor,
            remittance_info: req.remittance_info.clone(), vop_status,
        };
        let xml = crate::german::render_sepa_pain001_v09_structured_xml_checked(
            &req.msg_id, &req.execution_date, &req.debtor_name, &req.debtor_iban,
            debtor_address, std::slice::from_ref(&tx), allow_close_match_override,
        )?;
        self.persist_sepa_batch_xml(company_id, period_id, req, &xml, "bank.sepa.pain001")
    }

    pub fn create_sepa_pain001_batch(&mut self, company_id: CompanyId, period_id: PeriodId, req: &SepaBatchRequest) -> Result<SepaBatchRow, StoreError> {
        if self.is_latched_de_prod()? {
            return Err(StoreError::Forbidden("create_sepa_pain001_batch without explicit EU 2024/886 VoP and structured creditor address is forbidden in German de_prod; use create_sepa_pain001_batch_structured".to_owned()));
        }
        let comp = self.get_company(company_id).ok();
        let dbtr_city = comp.as_ref().map(|c| c.city.trim()).filter(|s| !s.is_empty()).unwrap_or("Berlin").to_owned();
        let dbtr_ctry = comp.as_ref().map(|c| c.country.trim()).filter(|s| s.len() == 2).unwrap_or("DE").to_ascii_uppercase();
        let dbtr_addr = crate::german::SepaPostalAddress { street_name: comp.as_ref().map_or_else(String::new, |c| c.street.clone()), building_no: String::new(), postal_code: comp.as_ref().map_or_else(String::new, |c| c.postal_code.clone()), town_name: dbtr_city, country: dbtr_ctry.clone() };
        let cred_addr = crate::german::SepaPostalAddress { street_name: String::new(), building_no: String::new(), postal_code: String::new(), town_name: "Berlin".to_owned(), country: dbtr_ctry };
        self.create_sepa_pain001_batch_structured(company_id, period_id, req, &dbtr_addr, &cred_addr, crate::german::VopStatus::Match, false)
    }

    pub fn persist_sepa_batch_xml(&mut self, company_id: CompanyId, period_id: PeriodId, req: &SepaBatchRequest, xml: &str, audit_kind: &str) -> Result<SepaBatchRow, StoreError> {
        let period_locked = self.is_period_locked(company_id, period_id)?;
        let signer = self.audit_signer()?;
        let sig_hex = sign_detached(&signer.keypair, xml.as_bytes())?;
        let outcome = evaluate_sepa_batch(
            req.amount_minor, req.threshold_minor, period_locked, req.passkey_cosigned, !sig_hex.is_empty(),
        );
        let outcome_str = serde_json::to_string(&outcome)?.trim_matches('"').to_owned();
        let now = Utc::now().to_rfc3339();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO sepa_batches
             (company_id, msg_id, creditor_name, creditor_iban, amount_minor, outcome,
              passkey_cosigned, pain001_xml, ml_dsa_sig_hex, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                to_i64(company_id)?, req.msg_id, req.creditor_name, req.creditor_iban,
                to_i64(req.amount_minor)?, outcome_str, i64::from(req.passkey_cosigned), xml, sig_hex, now
            ],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("{audit_kind}|id={id}|msg={}|amt={}|outcome={outcome_str}", req.msg_id, req.amount_minor);
        signer.append_tx_company(&tx, company_id, audit_kind, audit.as_bytes())?;
        tx.commit()?;
        Ok(SepaBatchRow {
            id, company_id, msg_id: req.msg_id.clone(), creditor_name: req.creditor_name.clone(),
            creditor_iban: req.creditor_iban.clone(), amount_minor: req.amount_minor, outcome,
            passkey_cosigned: req.passkey_cosigned, pain001_xml: xml.to_owned(),
            ml_dsa_sig_prefix: sig_hex.chars().take(24).collect(),
            created_at: now,
        })
    }

    pub fn list_sepa_batches(&self, company_id: CompanyId) -> Result<Vec<SepaBatchRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, msg_id, creditor_name, creditor_iban, amount_minor, outcome, passkey_cosigned, pain001_xml, ml_dsa_sig_hex, created_at
             FROM sepa_batches WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?, r.get::<_, String>(9)?))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, msg_id, creditor_name, creditor_iban, amount_minor, outcome_str, pk, pain001_xml, sig, created_at) = item?;
            let outcome: SepaBatchOutcome = serde_json::from_str(&format!("\"{outcome_str}\""))
                .map_err(|_| StoreError::Integrity(format!("corrupt sepa_batches.outcome '{outcome_str}'")))?;
            out.push(SepaBatchRow {
                id: to_u64(id)?, company_id, msg_id, creditor_name, creditor_iban, amount_minor: to_u64(amount_minor)?,
                outcome, passkey_cosigned: pk != 0, pain001_xml, ml_dsa_sig_prefix: sig.chars().take(24).collect(), created_at,
            });
        }
        Ok(out)
    }

    /// Export `DATEV EXTF` Buchungsstapel CSV for posted journal moves (optionally filtered by `fiscal_year`).
    pub fn export_datev_extf_csv(&self, company_id: CompanyId) -> Result<String, StoreError> {
        self.export_datev_extf_csv_for_year(company_id, None)
    }

    pub fn export_datev_extf_csv_for_year(
        &self,
        company_id: CompanyId,
        fiscal_year: Option<u32>,
    ) -> Result<String, StoreError> {
        let name = self.company_name(company_id)?;
        let eff_year = match fiscal_year {
            Some(y) => Some(y),
            None => self.latest_posted_fiscal_year(company_id)?,
        };
        let (m_lo, m_hi, d_lo, d_hi) = if let Some(y) = eff_year {
            let y64 = i64::from(y);
            (y64 * 100 + 1, y64 * 100 + 12, y64 * 10_000 + 101, y64 * 10_000 + 1231)
        } else {
            (0, i64::MAX, 0, i64::MAX)
        };
        let mut stmt = self.conn_ref().prepare(
            "SELECT id FROM journal_moves
             WHERE company_id = ?1 AND state = 'posted'
               AND COALESCE(source_model, '') != 'hgb_consolidation'
               AND ((period_id BETWEEN ?2 AND ?3) OR (period_id BETWEEN ?4 AND ?5))
             ORDER BY id ASC",
        )?;
        let ids = stmt.query_map(params![to_i64(company_id)?, m_lo, m_hi, d_lo, d_hi], |r| r.get::<_, i64>(0))?;
        let mut moves = Vec::new();
        for id in ids {
            moves.push(self.get_journal_move(to_u64(id?)?)?);
        }
        let comp = match self.get_company(company_id) {
            Ok(c) => Some(c),
            Err(StoreError::NotFound(_)) => None,
            Err(e) => return Err(e),
        };
        let preset_lc = comp.as_ref().map(|c| c.preset.to_ascii_lowercase()).unwrap_or_default();
        let skr = if Self::is_skr42_preset(&preset_lc) { "42" } else if Self::is_skr04_preset(&preset_lc) { "04" } else { "03" };
        let berater = comp.as_ref().map_or("", |c| c.beraternummer.as_str()).trim();
        let mandant = comp.as_ref().map_or("", |c| c.mandantennummer.as_str()).trim();
        if self.is_latched_de_prod()?
            && (berater.is_empty() || !berater.chars().all(|c| c.is_ascii_digit())
                || mandant.is_empty() || !mandant.chars().all(|c| c.is_ascii_digit()))
        {
            return Err(StoreError::Conflict(
                "Production DATEV EXTF export requires numeric Beraternummer & Mandantennummer in Company Settings".to_owned(),
            ));
        }
        let dates = self.journal_move_booking_dates(company_id)?;
        let duo_meta = self.journal_move_duo_meta(company_id)?;
        Ok(crate::german::datev_duo::render_datev_extf_csv_with_duo(&name, berater, mandant, &moves, skr, &dates, &duo_meta, eff_year))
    }

    pub fn register_security_passkey(
        &mut self, company_id: CompanyId, credential_id: &str, label: &str, role: Role, public_key_hex: &str,
    ) -> Result<PasskeyRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO passkey_credentials (company_id, credential_id, label, role, public_key_hex, sign_count, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![to_i64(company_id)?, credential_id.trim(), label.trim(), role.as_str(), public_key_hex.trim(), now],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let audit = format!("security.passkey.register|id={id}|cred={}|role={}", credential_id.trim(), role.as_str());
        signer.append_tx_company(&tx, company_id, "security.passkey.register", audit.as_bytes())?;
        tx.commit()?;
        Ok(PasskeyRow { id, company_id, credential_id: credential_id.trim().to_owned(), label: label.trim().to_owned(), role, sign_count: 0, created_at: now })
    }

    /// Verify a `WebAuthn` hardware Passkey sign-count strictly monotonically.
    pub fn verify_passkey_assertion(&mut self, company_id: CompanyId, credential_id: &str, new_sign_count: u64) -> Result<bool, StoreError> {
        let stored: Option<i64> = self.conn_ref().query_row(
            "SELECT sign_count FROM passkey_credentials WHERE company_id = ?1 AND credential_id = ?2 AND revoked = 0",
            params![to_i64(company_id)?, credential_id.trim()], |r| r.get(0),
        ).optional()?;
        let Some(stored_i) = stored else { return Ok(false); };
        let stored_u = to_u64(stored_i)?;
        if !check_passkey_sign_count(stored_u, new_sign_count) { return Ok(false); }
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("UPDATE passkey_credentials SET sign_count = ?1 WHERE company_id = ?2 AND credential_id = ?3",
            params![to_i64(new_sign_count)?, to_i64(company_id)?, credential_id.trim()])?;
        let audit = format!("security.passkey.verify|cred={}|old={stored_u}|new={new_sign_count}", credential_id.trim());
        signer.append_tx_company(&tx, company_id, "security.passkey.verify", audit.as_bytes())?;
        tx.commit()?;
        Ok(true)
    }

    pub fn evaluate_and_log_policy(
        &mut self, company_id: CompanyId, role: Role, action: Action, passkey_verified: bool,
    ) -> Result<PolicyCheckResult, StoreError> {
        let decision = eval_role_policy(role, action, passkey_verified);
        let dec_str = match decision { PolicyDecision::Allow => "allow", PolicyDecision::Deny => "deny" };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO policy_audit_log (company_id, role, action, passkey_verified, decision, evaluated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![to_i64(company_id)?, role.as_str(), action.as_str(), i64::from(passkey_verified), dec_str, now],
        )?;
        Ok(PolicyCheckResult { role, action, passkey_verified, decision })
    }
}

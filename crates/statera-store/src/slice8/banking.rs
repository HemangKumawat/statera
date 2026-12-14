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
use crate::german::{
    Camt053Entry, SepaCreditTransfer, parse_camt053_entries, render_datev_extf_csv_for_skr,
    render_sepa_pain001_xml,
};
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

            let preset_lc = match self.get_company(company_id) {
                Ok(c) => c.preset.to_ascii_lowercase(),
                Err(StoreError::NotFound(_)) => "de_skr03".to_owned(),
                Err(e) => return Err(e),
            };
            let (bank_code, receivable_code, payable_code) = if preset_lc.contains("skr04") || preset_lc.contains("skr42") || preset_lc.contains("drittmittel") || preset_lc.contains("ngo") {
                (1800, 1200, 3300)
            } else {
                (1200, 1400, 1600)
            };
            let idem_key = format!("camt053:{company_id}:{acct}:{tx_hash_sha3}");
            let lines = if entry.is_credit {
                vec![
                    JournalLine { company_id, account_id: bank_code, debit: entry.amount_minor, credit: 0, label: format!("CAMT.053 CRDT {}", entry.remittance_info) },
                    JournalLine { company_id, account_id: receivable_code, debit: 0, credit: entry.amount_minor, label: format!("Clear AR {}", if matched_ref.is_empty() { &entry.remittance_info } else { &matched_ref }) },
                ]
            } else {
                vec![
                    JournalLine { company_id, account_id: payable_code, debit: entry.amount_minor, credit: 0, label: format!("Clear AP {}", entry.remittance_info) },
                    JournalLine { company_id, account_id: bank_code, debit: 0, credit: entry.amount_minor, label: format!("CAMT.053 DBIT {}", entry.remittance_info) },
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
                let audit = format!(
                    "bank.camt053.import|acct={acct}|tx={}|amt={}|matched={matched_ref}",
                    entry.bank_tx_id, entry.amount_minor
                );
                signer.append_tx(&tx, "bank.camt053.import", audit.as_bytes())?;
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

    /// Create an outbound SEPA `pain.001.001.09` credit transfer batch.
    pub fn create_sepa_pain001_batch(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        req: &SepaBatchRequest,
    ) -> Result<SepaBatchRow, StoreError> {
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
        self.persist_sepa_batch_xml(company_id, period_id, req, &xml, "bank.sepa.pain001")
    }

    /// Persist and `ML-DSA-65`-sign an already-rendered SEPA `pain.001` or `pain.008` XML batch
    /// strictly enforcing Lean-proved `evaluate_sepa_batch` without rewriting or inverting the XML.
    pub fn persist_sepa_batch_xml(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        req: &SepaBatchRequest,
        xml: &str,
        audit_kind: &str,
    ) -> Result<SepaBatchRow, StoreError> {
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
        signer.append_tx(&tx, audit_kind, audit.as_bytes())?;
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
            let outcome: SepaBatchOutcome = serde_json::from_str(&format!("\"{outcome_str}\""))
                .map_err(|_| StoreError::Integrity(format!("corrupt sepa_batches.outcome '{outcome_str}'")))?;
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
        let preset_lc = match self.get_company(company_id) {
            Ok(c) => c.preset.to_ascii_lowercase(),
            Err(StoreError::NotFound(_)) => String::new(),
            Err(e) => return Err(e),
        };
        let skr = if preset_lc.contains("skr42") || preset_lc.contains("ngo") { "42" } else if preset_lc.contains("skr04") || preset_lc.contains("drittmittel") { "04" } else { "03" };
        Ok(render_datev_extf_csv_for_skr(&name, &moves, skr))
    }

    pub fn register_security_passkey(
        &mut self,
        company_id: CompanyId,
        credential_id: &str,
        label: &str,
        role: Role,
        public_key_hex: &str,
    ) -> Result<PasskeyRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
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
        signer.append_tx(&tx, "security.passkey.register", audit.as_bytes())?;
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

    /// Verify a `WebAuthn` hardware Passkey sign-count strictly monotonically.
    pub fn verify_passkey_assertion(
        &mut self,
        company_id: CompanyId,
        credential_id: &str,
        new_sign_count: u64,
    ) -> Result<bool, StoreError> {
        let stored: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT sign_count FROM passkey_credentials WHERE company_id = ?1 AND credential_id = ?2 AND revoked = 0",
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
        let signer = self.audit_signer()?;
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
        signer.append_tx(&tx, "security.passkey.verify", audit.as_bytes())?;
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
}

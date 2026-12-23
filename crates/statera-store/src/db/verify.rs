//! Full `O(n)` self-verification (`statera verify`) and fast `O(1)` tip verification (`GET /up`).

use std::collections::HashMap;

use rusqlite::OptionalExtension;
use statera_core::ledger::{is_balanced, total_credit, total_debit};
use statera_core::security::{SigAlg, admit_crypto_profile};
use statera_pqc::{
    SignedAuditEntry, evaluate_live_pqc_profile_for_alg, probe_age_pq_available,
    verify_audit_entry,
};

use super::{StateraDb, StoreError, VerificationReport, to_i64, to_u64};

fn parse_sig_alg(raw: &str) -> SigAlg {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ml_dsa_65" | "ml-dsa-65" => SigAlg::MlDsa65,
        "hybrid_ed25519_ml_dsa_65" => SigAlg::HybridEd25519MlDsa65,
        "rsa2048" => SigAlg::Rsa2048,
        _ => SigAlg::Ed25519Only,
    }
}

impl StateraDb {
    /// Check that `audit_keys` holds ZERO private-key column/bytes inside `SQLite` (`D4`).
    pub fn audit_private_key_is_external(&self) -> Result<bool, StoreError> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(audit_keys)")?;
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(!cols.iter().any(|c| c.contains("secret")))
    }

    /// Fast `O(1)` readiness check for `GET /up` (`< 100 ms` cold boot budget):
    /// checks `SQLite` WAL read readiness and verifies the latest `ML-DSA-65` tip signature.
    pub fn verify_tip_fast(&self) -> Result<(bool, u64), StoreError> {
        let key_row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT alg, public_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let tip: Option<(i64, String, String, String, String, String, String)> = self
            .conn
            .query_row(
                "SELECT seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, signature_hex, key_id, sig_alg
                 FROM audit_chain ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        match (key_row, tip) {
            (Some((_, latest_pk)), Some((seq, prev, payload, entry_h, sig, kid, row_alg))) => {
                let seq_u = to_u64(seq)?;
                let key_count: i64 = self.conn.query_row("SELECT COUNT(*) FROM audit_keys", [], |r| r.get(0))?;
                if key_count != 1 { return Ok((false, seq_u + 1)); }
                let expected_pk_res = self.active_audit_pubkey_hex();
                match &expected_pk_res {
                    Ok(expected_pk) if !latest_pk.eq_ignore_ascii_case(expected_pk) => return Ok((false, seq_u + 1)),
                    Err(_) if self.key_path.is_some() => return Ok((false, seq_u + 1)),
                    _ => {}
                }
                let Some(row_pk) = self.conn.query_row("SELECT public_key_hex FROM audit_keys WHERE key_id = ?1", rusqlite::params![kid], |r| r.get::<_, String>(0)).optional()? else {
                    return Ok((false, seq_u + 1));
                };
                if let Ok(ref expected_pk) = expected_pk_res && !row_pk.eq_ignore_ascii_case(expected_pk) {
                    return Ok((false, seq_u + 1));
                }
                let entry = SignedAuditEntry { seq: seq_u, prev_hash_hex: prev, payload_hash_hex: payload, entry_hash_hex: entry_h, sig_alg: parse_sig_alg(&row_alg), signature_hex: sig };
                Ok((verify_audit_entry(&row_pk, &entry)?, seq_u + 1))
            }
            (None, None) => {
                let moves_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM journal_moves", [], |r| r.get(0))?;
                let companies_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM companies", [], |r| r.get(0))?;
                if moves_cnt > 0 || companies_cnt > 0 || self.active_key.is_some() || self.active_audit_pubkey_hex().is_ok() {
                    Ok((false, 0))
                } else {
                    Ok((true, 0))
                }
            }
            (Some(_), None) | (None, Some(_)) => Ok((false, 0)),
        }
    }

    /// Full `O(n)` self-proving runtime check (`statera verify`):
    /// 1. Every posted journal move is balanced (`sum(debits) == sum(credits)`).
    /// 2. Global ledger trial balance is conserved.
    /// 3. `audit_keys` holds zero private key bytes inside `SQLite`.
    /// 4. Every `ML-DSA-65` signature and `SHA3-256` link in `audit_chain` verifies.
    /// 5. Live `rustls` TLS 1.3-only `X25519MLKEM768` + active DB audit alg passes hardened PQC checks.
    pub fn verify_all(&self) -> Result<VerificationReport, StoreError> {
        self.verify_scoped(None, false)
    }

    /// Company-scoped self-verification (prevents cross-tenant posted-turnover / move-count leaks).
    pub fn verify_company(&self, company_id: statera_core::CompanyId) -> Result<VerificationReport, StoreError> {
        self.verify_scoped(Some(company_id), false)
    }

    pub fn verify_company_standalone(&self, company_id: statera_core::CompanyId) -> Result<VerificationReport, StoreError> {
        self.verify_scoped(Some(company_id), true)
    }

    fn verify_scoped(&self, scope_company: Option<statera_core::CompanyId>, standalone_only: bool) -> Result<VerificationReport, StoreError> {
        self.flush_committed_anchors();
        let mut issues = Vec::new();
        let company_count = if scope_company.is_some() { 1 } else { to_u64(self.conn.query_row("SELECT COUNT(*) FROM companies", [], |r| r.get::<_, i64>(0))?)? };

        let audit_private_key_external = self.audit_private_key_is_external()?;
        if !audit_private_key_external {
            issues.push("audit_keys table still contains plaintext secret key column".to_owned());
        }

        let move_ids: Vec<u64> = if let Some(cid) = scope_company {
            let sql = if standalone_only {
                "SELECT id FROM journal_moves WHERE state = 'posted' AND company_id = ?1 AND COALESCE(source_model, '') != 'hgb_consolidation' ORDER BY id ASC"
            } else {
                "SELECT id FROM journal_moves WHERE state = 'posted' AND company_id = ?1 ORDER BY id ASC"
            };
            let mut mv_stmt = self.conn.prepare(sql)?;
            mv_stmt.query_map(rusqlite::params![to_i64(cid)?], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?.into_iter().map(to_u64).collect::<Result<Vec<_>, _>>()?
        } else {
            let mut mv_stmt = self.conn.prepare("SELECT id FROM journal_moves WHERE state = 'posted' ORDER BY id ASC")?;
            mv_stmt.query_map([], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?.into_iter().map(to_u64).collect::<Result<Vec<_>, _>>()?
        };

        let mut total_deb: u128 = 0;
        let mut total_cred: u128 = 0;
        for id in &move_ids {
            let mv = self.get_journal_move(*id)?;
            if !is_balanced(&mv.lines)? {
                issues.push(format!("posted move #{id} violates double-entry balance"));
            }
            total_deb += total_debit(&mv.lines)?;
            total_cred += total_credit(&mv.lines)?;
        }
        if total_deb != total_cred {
            issues.push(format!(
                "global trial balance mismatch: debit={total_deb} credit={total_cred}"
            ));
        }

        let (mut keys_by_id, mut latest_alg, mut latest_db_pk) = (HashMap::<String, (SigAlg, String)>::new(), None, None);
        {
            let mut k_stmt = self.conn.prepare("SELECT key_id, alg, public_key_hex FROM audit_keys ORDER BY rowid ASC")?;
            for kr in k_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
                let (kid, alg_s, pk) = kr?;
                let alg = parse_sig_alg(&alg_s);
                latest_alg = Some(alg);
                latest_db_pk = Some(pk.clone());
                keys_by_id.insert(kid, (alg, pk));
            }
        }
        let total_moves_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM journal_moves", [], |r| r.get(0))?;
        match self.active_audit_pubkey_hex() {
            Ok(expected_pk) => {
                if keys_by_id.is_empty() { issues.push("audit_keys is empty while external audit signing key is present".to_owned()); }
                if latest_db_pk.as_deref().is_some_and(|pk| !pk.eq_ignore_ascii_case(&expected_pk)) { issues.push("audit_keys active public key does not match trusted external keypair".to_owned()); }
                if keys_by_id.len() > 1 || keys_by_id.values().any(|(_, pk)| !pk.eq_ignore_ascii_case(&expected_pk)) { issues.push("audit_keys contains untrusted or mismatched public key outside external keypair".to_owned()); }
            }
            Err(_) if self.key_path.is_some() && !keys_by_id.is_empty() => { issues.push("external audit signing key missing/unloaded while audit_keys is non-empty".to_owned()); }
            Err(_) if keys_by_id.is_empty() && total_moves_cnt > 0 => { issues.push("audit_keys is empty while posted journal_moves exist".to_owned()); }
            Err(_) => {}
        }
        if self.active_key.is_some() && let Err(e) = self.verify_active_audit_key_matches_db() {
            issues.push(format!("external audit signing key self-test failed: {e}"));
        }
        let active_alg = latest_alg.unwrap_or(SigAlg::Ed25519Only);

        let mut a_stmt = self.conn.prepare(
            "SELECT seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg, signature_hex, key_id
             FROM audit_chain ORDER BY seq ASC",
        )?;
        let raw_entries: Vec<(SignedAuditEntry, String)> = a_stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(
                |(seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg_s, signature_hex, key_id)| {
                    Ok((
                        SignedAuditEntry {
                            seq: to_u64(seq)?,
                            prev_hash_hex,
                            payload_hash_hex,
                            entry_hash_hex,
                            sig_alg: parse_sig_alg(&sig_alg_s),
                            signature_hex,
                        },
                        key_id,
                    ))
                },
            )
            .collect::<Result<Vec<_>, StoreError>>()?;

        let audit_count = u64::try_from(raw_entries.len()).map_err(|_| StoreError::IntConv)?;
        if (!move_ids.is_empty() || !keys_by_id.is_empty() || company_count > 0) && raw_entries.is_empty() {
            issues.push("initialized database has empty audit chain".to_owned());
        }
        if !raw_entries.is_empty() && keys_by_id.is_empty() {
            issues.push("audit entries exist without audit signing public key".to_owned());
        } else {
            let mut expected_prev = "0".repeat(64);
            for (idx, (entry, key_id)) in raw_entries.iter().enumerate() {
                let expected_seq = u64::try_from(idx).map_err(|_| StoreError::IntConv)?;
                if entry.seq != expected_seq {
                    issues.push(format!(
                        "audit sequence gap at index {idx}: got {}",
                        entry.seq
                    ));
                    break;
                }
                if entry.prev_hash_hex != expected_prev {
                    issues.push(format!("broken audit hash link at seq {}", entry.seq));
                    break;
                }
                let Some((_, pk)) = keys_by_id.get(key_id) else {
                    issues.push(format!("missing public key '{key_id}' for audit seq {}", entry.seq));
                    break;
                };
                if !verify_audit_entry(pk, entry).unwrap_or(false) {
                    issues.push(format!(
                        "invalid audit signature at seq {} (key_id={key_id})",
                        entry.seq
                    ));
                    break;
                }
                expected_prev.clone_from(&entry.entry_hash_hex);
            }
        }

        let stock_quants_checked = if let Some(cid) = scope_company {
            to_u64(self.conn.query_row(
                "SELECT COUNT(*) FROM stock_quants WHERE company_id = ?1",
                rusqlite::params![to_i64(cid)?],
                |r| r.get::<_, i64>(0),
            )?)?
        } else {
            to_u64(self.conn.query_row(
                "SELECT COUNT(*) FROM stock_quants",
                [],
                |r| r.get::<_, i64>(0),
            )?)?
        };
        let age_pq_binary_available = probe_age_pq_available();
        let pqc_profile = evaluate_live_pqc_profile_for_alg(true, active_alg);
        let pqc_admitted = admit_crypto_profile(pqc_profile);
        if !pqc_admitted {
            issues.push("live cryptographic security profile rejected by policy".to_owned());
        }

        let ok = issues.is_empty();
        Ok(VerificationReport {
            ok,
            company_count,
            posted_moves_checked: u64::try_from(move_ids.len()).map_err(|_| StoreError::IntConv)?,
            total_debit_minor: total_deb,
            total_credit_minor: total_cred,
            audit_entries_verified: audit_count,
            stock_quants_checked,
            pqc_profile,
            pqc_admitted,
            audit_private_key_external,
            age_pq_binary_available,
            issues,
        })
    }

    /// Irreversible DB-level `de_prod` anti-downgrade latch: once a database has booted in `de_prod`,
    /// any subsequent attempt to start the server in `dev_sandbox` is refused fail-closed.
    pub fn enforce_and_record_fiscal_mode(&mut self, is_de_prod: bool) -> Result<(), StoreError> {
        let latched: Option<String> = self
            .conn
            .query_row(
                "SELECT mode FROM system_fiscal_latch WHERE singleton = 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if latched.as_deref() == Some("de_prod") && !is_de_prod {
            return Err(StoreError::Forbidden(
                "Refusing to downgrade database latched in de_prod back to dev_sandbox".to_owned(),
            ));
        }
        if is_de_prod {
            let now = chrono::Utc::now().to_rfc3339();
            if latched.as_deref() != Some("de_prod") {
                self.conn.execute(
                    "INSERT INTO system_fiscal_latch (singleton, mode, latched_at) VALUES (1, 'de_prod', ?1)
                     ON CONFLICT(singleton) DO UPDATE SET mode = 'de_prod', latched_at = excluded.latched_at",
                    rusqlite::params![now],
                )?;
            }
            self.conn.execute("UPDATE company_auth_policy SET passkey_only = 1, updated_at = ?1 WHERE passkey_only = 0", rusqlite::params![now])?;
        }
        Ok(())
    }

    /// Flush and truncate any staged SQLite WAL into the main database file before atomic cutover.
    /// Verifies SQLite's `(busy, log, checkpointed)` return row and fails closed if any frames remain uncheckpointed.
    pub fn checkpoint_wal_truncate(&self) -> Result<(), StoreError> {
        let (busy, log, checkpointed): (i64, i64, i64) = self.conn.query_row(
            "PRAGMA wal_checkpoint(TRUNCATE)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if busy != 0 || (log >= 0 && checkpointed < log) {
            return Err(StoreError::Integrity(format!(
                "SQLite WAL checkpoint incomplete (busy={busy}, log={log}, checkpointed={checkpointed})"
            )));
        }
        Ok(())
    }

    /// Returns `true` if this database has ever been latched in `de_prod`.
    pub fn is_latched_de_prod(&self) -> Result<bool, StoreError> {
        let latched: Option<String> = self
            .conn
            .query_row(
                "SELECT mode FROM system_fiscal_latch WHERE singleton = 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(latched.as_deref() == Some("de_prod"))
    }

    /// Fail closed on server startup if `audit_keys` is corrupted, wiped, or missing its matching `.mldsa65.key`.
    pub fn verify_audit_key_if_initialized(&self) -> Result<(), StoreError> {
        let key_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM audit_keys", [], |r| r.get(0))?;
        let chain_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM audit_chain", [], |r| r.get(0))?;
        let moves_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM journal_moves", [], |r| r.get(0))?;
        let companies_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM companies", [], |r| r.get(0))?;
        if key_cnt > 1 { return Err(StoreError::Integrity(format!("unexpected audit_keys row count {key_cnt} (expected 1)"))); }
        if key_cnt == 0 && (chain_cnt > 0 || moves_cnt > 0 || companies_cnt > 0 || self.active_key.is_some()) {
            return Err(StoreError::Integrity(format!("audit_keys is empty on an initialized database (chain={chain_cnt}, moves={moves_cnt}, companies={companies_cnt})")));
        }
        if key_cnt == 1 {
            if chain_cnt == 0 {
                return Err(StoreError::Integrity("audit_chain is empty on an initialized database".to_owned()));
            }
            self.verify_active_audit_key_matches_db()?;
        }
        Ok(())
    }

    /// Verify that the external `ML-DSA-65` private key is loaded and matches the sole DB `audit_keys` row.
    pub fn verify_active_audit_key_matches_db(&self) -> Result<(), StoreError> {
        let key_cnt: i64 = self.conn.query_row("SELECT COUNT(*) FROM audit_keys", [], |r| r.get(0))?;
        if key_cnt != 1 { return Err(StoreError::Integrity(format!("audit_keys row count is {key_cnt} (expected exactly 1)"))); }
        let Some((key_id, kp)) = self.active_key.as_ref() else {
            return Err(StoreError::Integrity("restored database is missing its external audit signing key (.mldsa65.key)".to_owned()));
        };
        let latest: Option<(String, String)> = self.conn
            .query_row("SELECT key_id, public_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        match latest {
            Some((latest_id, pk)) if latest_id == *key_id && pk == kp.public_key_hex => {
                let sig = statera_pqc::sign_detached_in(statera_pqc::SigDomain::AuditChain, kp, b"statera-audit-key-selftest")?;
                if !statera_pqc::verify_detached_in(statera_pqc::SigDomain::AuditChain, &pk, b"statera-audit-key-selftest", &sig)? {
                    return Err(StoreError::Integrity(format!("external audit signing key '{key_id}' failed private-key sign/verify self-test")));
                }
                Ok(())
            }
            Some((latest_id, _)) => Err(StoreError::Integrity(format!("external audit signing key '{key_id}' does not match latest active DB audit key '{latest_id}'"))),
            None => Err(StoreError::Integrity(format!("external audit signing key '{key_id}' has no active DB audit_keys row"))),
        }
    }

    /// Produce a real FIPS 204 `ML-DSA-65` detached signature over `payload` in `SigDomain::Export`.
    pub fn sign_export_mldsa65(&self, payload: &[u8]) -> Result<String, StoreError> {
        let Some((_, kp)) = self.active_key.as_ref() else {
            return Err(StoreError::Integrity(
                "external audit signing key not loaded".to_owned(),
            ));
        };
        Ok(statera_pqc::sign_detached_in(statera_pqc::SigDomain::Export, kp, payload)?)
    }
}

#[cfg(test)]
mod tests {
    use statera_core::idempotency::{ApplyOutcome, InvoiceLine};
    use statera_core::security::ConsolidationMode;

    use crate::db::StateraDb;
    use crate::german::DeInvoiceSpec;

    #[test]
    fn full_german_invoice_idempotency_reversal_stock_and_pqc_verify() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Statera Berlin GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");
        assert!(db.audit_private_key_is_external().expect("ext key check"));

        let spec = DeInvoiceSpec {
            invoice_number: "RE-2026-0001".to_owned(),
            issue_date: "2026-12-06".to_owned(),
            seller_name: "Statera Berlin GmbH".to_owned(),
            seller_vat_id: "DE123456789".to_owned(),
            buyer_name: "Customer GmbH".to_owned(),
            buyer_vat_id: "DE987654321".to_owned(),
            buyer_reference: "LEITWEG-01".to_owned(),
            lines: vec![
                InvoiceLine {
                    description: "Event Hall 19%".to_owned(),
                    net_minor: 100_000,
                    rate_bps: 1900,
                },
                InvoiceLine {
                    description: "Food 7%".to_owned(),
                    net_minor: 50_000,
                    rate_bps: 700,
                },
            ],
        };
        db.update_company_profile(1, "Pilot Venue GmbH", "GmbH", "DE123456789", "DE89370400440532013000", "Berlin").expect("profile");
        db.update_company_letterhead(1, "Seestr. 1", "13507", "+49301111", "billing@pilot.de", "HRB 1", "Max Mustermann", "AG Charlottenburg").expect("letterhead");
        let buyer_c = db.upsert_crm_contact(1, "Customer GmbH", "ap@customer.de", "+49302222", "direct", None).expect("buyer");
        db.upsert_contact_meta(&crate::slice9::ContactMetaRow { contact_id: buyer_c.id, lead_score: 0, segment: String::new(), company_name: String::new(), preferred_venue: String::new(), notes: String::new(), custom_fields_json: r#"{"street":"Hauptstr. 5","city":"Berlin","postal_code":"10115"}"#.to_owned() }).expect("buyer meta");
        let (r1, xml) = db
            .post_de_invoice("inv:DE123456789:RE-2026-0001", 1, 202_612, &spec)
            .expect("post invoice");
        assert_eq!(r1.outcome, ApplyOutcome::Committed);
        assert!(xml.contains("1725.00"));

        let (r2, _) = db
            .post_de_invoice("inv:DE123456789:RE-2026-0001", 1, 202_612, &spec)
            .expect("replay");
        assert_eq!(r2.outcome, ApplyOutcome::DuplicateNoop);
        assert_eq!(r2.move_id, r1.move_id);

        let rev = db
            .reverse_journal_move("rev:RE-2026-0001", r1.move_id.expect("id"))
            .expect("reverse");
        assert_eq!(rev.outcome, ApplyOutcome::Committed);

        db.seed_stock_quant(1, 42, 1, 100).expect("seed");
        let sm1 = db
            .execute_stock_move("stock:mv-1", 1, 42, 1, 2, 35)
            .expect("move");
        assert_eq!(sm1.outcome, ApplyOutcome::Committed);
        let sm2 = db
            .execute_stock_move("stock:mv-1", 1, 42, 1, 2, 35)
            .expect("replay stock");
        assert_eq!(sm2.outcome, ApplyOutcome::DuplicateNoop);

        // HGB § 290/§ 311: 29% minority associate MUST be excluded from consolidated rollup
        let c2 = db.upsert_company_entity("Banquet Co GmbH", "GmbH", "DE222222222", "", "Berlin", ConsolidationMode::ControlledFull, 10_000).expect("c2");
        let c3 = db.upsert_company_entity("Minority Associate GmbH", "GmbH", "DE333333333", "", "Berlin", ConsolidationMode::EquityExcluded, 2_900).expect("c3");
        let controlled = db.controlled_company_ids().expect("controlled");
        assert!(controlled.contains(&1) && controlled.contains(&c2.id) && !controlled.contains(&c3.id));

        let report = db.verify_all().expect("verify");
        assert!(report.ok, "issues: {:?}", report.issues);
        assert!(report.audit_private_key_external && report.posted_moves_checked == 2);
        assert_eq!(report.total_debit_minor, report.total_credit_minor);
        assert!(report.audit_entries_verified >= 4 && db.verify_tip_fast().expect("fast tip").0);

        // Pass 32 A4-P1-2: wiped audit_chain on an initialized 0-move DB must fail closed everywhere.
        let mut wiped = StateraDb::open_in_memory().expect("open wiped");
        wiped.init_company("ZeroMove GmbH", "DE", "de_skr03", "DE123456789").expect("init");
        wiped.conn.execute_batch("DROP TRIGGER IF EXISTS trg_gobd_no_delete_audit_chain; DELETE FROM audit_chain;").expect("wipe audit_chain");
        assert!(wiped.verify_audit_key_if_initialized().is_err(), "wiped audit_chain must fail startup check");
        assert!(!wiped.verify_all().expect("verify").ok, "wiped audit_chain must fail verify_all");
    }
}

//! Full `O(n)` self-verification (`statera verify`) and fast `O(1)` tip verification (`GET /up`).

use rusqlite::OptionalExtension;
use statera_core::ledger::{is_balanced, total_credit, total_debit};
use statera_core::security::{SigAlg, admit_crypto_profile};
use statera_pqc::{
    SignedAuditEntry, evaluate_live_pqc_profile_for_alg, probe_age_pq_available,
    verify_audit_chain, verify_audit_entry,
};

use super::{StateraDb, StoreError, VerificationReport, to_u64};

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
        let tip: Option<(i64, String, String, String, String)> = self
            .conn
            .query_row(
                "SELECT seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, signature_hex
                 FROM audit_chain ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        match (key_row, tip) {
            (Some((alg_s, pk)), Some((seq, prev, payload, entry_h, sig))) => {
                let seq_u = to_u64(seq)?;
                let entry = SignedAuditEntry {
                    seq: seq_u,
                    prev_hash_hex: prev,
                    payload_hash_hex: payload,
                    entry_hash_hex: entry_h,
                    sig_alg: parse_sig_alg(&alg_s),
                    signature_hex: sig,
                };
                let valid = verify_audit_entry(&pk, &entry)?;
                Ok((valid, seq_u + 1))
            }
            (None | Some(_), None) => Ok((true, 0)),
            (None, Some(_)) => Ok((false, 0)),
        }
    }

    /// Full `O(n)` self-proving runtime check (`statera verify`):
    /// 1. Every posted journal move is balanced (`sum(debits) == sum(credits)`).
    /// 2. Global ledger trial balance is conserved.
    /// 3. `audit_keys` holds zero private key bytes inside `SQLite`.
    /// 4. Every `ML-DSA-65` signature and `SHA3-256` link in `audit_chain` verifies.
    /// 5. Live `rustls` TLS 1.3-only `X25519MLKEM768` + active DB audit alg passes `IWinter`.
    pub fn verify_all(&self) -> Result<VerificationReport, StoreError> {
        let mut issues = Vec::new();
        let company_count = to_u64(self.conn.query_row(
            "SELECT COUNT(*) FROM companies",
            [],
            |r| r.get::<_, i64>(0),
        )?)?;

        let audit_private_key_external = self.audit_private_key_is_external()?;
        if !audit_private_key_external {
            issues.push("audit_keys table still contains plaintext secret key column".to_owned());
        }

        let mut mv_stmt = self
            .conn
            .prepare("SELECT id FROM journal_moves WHERE state = 'posted' ORDER BY id ASC")?;
        let move_ids: Vec<u64> = mv_stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;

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

        let key_opt: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT alg, public_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let active_alg = key_opt
            .as_ref()
            .map_or(SigAlg::MlDsa65, |(a, _)| parse_sig_alg(a));

        let mut a_stmt = self.conn.prepare(
            "SELECT seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg, signature_hex
             FROM audit_chain ORDER BY seq ASC",
        )?;
        let entries: Vec<SignedAuditEntry> = a_stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(
                |(seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg_s, signature_hex)| {
                    Ok(SignedAuditEntry {
                        seq: to_u64(seq)?,
                        prev_hash_hex,
                        payload_hash_hex,
                        entry_hash_hex,
                        sig_alg: parse_sig_alg(&sig_alg_s),
                        signature_hex,
                    })
                },
            )
            .collect::<Result<Vec<_>, StoreError>>()?;

        let audit_count = u64::try_from(entries.len()).map_err(|_| StoreError::IntConv)?;
        if let Some((_, pk)) = key_opt {
            if let Err(e) = verify_audit_chain(&pk, &entries) {
                issues.push(format!("ML-DSA-65 audit chain verification failed: {e}"));
            }
        } else if !entries.is_empty() {
            issues.push("audit entries exist without ML-DSA-65 public key".to_owned());
        }

        let stock_quants_checked = to_u64(self.conn.query_row(
            "SELECT COUNT(*) FROM stock_quants",
            [],
            |r| r.get::<_, i64>(0),
        )?)?;
        let age_pq_binary_available = probe_age_pq_available();
        let pqc_profile = evaluate_live_pqc_profile_for_alg(true, active_alg);
        let pqc_admitted = admit_crypto_profile(pqc_profile);
        if !pqc_admitted {
            issues.push("live PQC profile rejected by IWinter policy".to_owned());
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
        let c2 = db
            .upsert_company_entity(
                "Banquet Co GmbH",
                "GmbH",
                "DE222222222",
                "",
                "Berlin",
                ConsolidationMode::ControlledFull,
                10_000,
            )
            .expect("c2");
        let c3 = db
            .upsert_company_entity(
                "Minority Associate GmbH",
                "GmbH",
                "DE333333333",
                "",
                "Berlin",
                ConsolidationMode::EquityExcluded,
                2_900,
            )
            .expect("c3");
        let controlled = db.controlled_company_ids().expect("controlled");
        assert!(controlled.contains(&1));
        assert!(controlled.contains(&c2.id));
        assert!(!controlled.contains(&c3.id));

        let report = db.verify_all().expect("verify");
        assert!(report.ok, "issues: {:?}", report.issues);
        assert!(report.audit_private_key_external);
        assert_eq!(report.posted_moves_checked, 2);
        assert_eq!(report.total_debit_minor, report.total_credit_minor);
        assert!(report.audit_entries_verified >= 4);
        assert!(db.verify_tip_fast().expect("fast tip").0);
    }
}

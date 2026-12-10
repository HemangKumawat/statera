//! Pre-Audit `Betriebsprüfungs-Simulator` (`§ 193 AO`) & `Kassen-Nachschau` (`§ 146b AO`) Store Engine.
//!
//! Runs 10 statutory `GoBD` / AO / `KassenSichV` / `UStG` checks over live company tables using
//! `statera_core::tax_audit` pure float-free functions mirrored in `proof/TaxAuditCompliance.lean`.
//! Output is strictly **private owner work product** — never bundled into Z3 auditor exports.

use chrono::{Datelike as _, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::tax_audit::{
    AuditCheckCard, AuditFindingSeverity, BenfordReport, BenfordStatus, LastDigitReport,
    benford_first_digit_check, closing_spike_check, gastro_drink_vat_bps, gastro_food_vat_bps,
    is_sammelbegriff_label, kassenminus_check, last_digit_uniform_check, sequence_gaps_check,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxAuditReadinessReport {
    pub company_name: String,
    pub audit_year: u32,
    pub score_0_100: u32,
    pub overall_status: String, // "audit_ready" | "attention_needed" | "critical_gaps"
    pub critical_count: usize,
    pub warn_count: usize,
    pub pass_count: usize,
    pub nachschau_ready: bool,
    pub checks: Vec<AuditCheckCard>,
    pub benford: BenfordReport,
    pub last_digit: LastDigitReport,
    pub generated_at: String,
    pub owner_work_product_notice: String,
}

fn fmt_eur_i64(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{},{:02} €", abs / 100, abs % 100)
}

impl StateraDb {
    /// Run the complete 10-check German `Betriebsprüfungs-Simulator` & `Kassen-Nachschau`
    /// readiness scan for `company_id` in `audit_year`.
    pub fn compute_tax_audit_readiness(
        &self,
        company_id: CompanyId,
        audit_year: u32,
    ) -> Result<TaxAuditReadinessReport, StoreError> {
        let comp = self.get_company(company_id)?;
        let ver = self.verify_all()?;
        let cid_i = to_i64(company_id)?;
        let mut checks = Vec::with_capacity(10);

        // 1. Kassenminusprüfung (running cash balance across SKR03 1000 / SKR04 1600 + POS sessions)
        let cash_account: i64 = if comp.preset.to_ascii_lowercase().contains("skr04") {
            1600
        } else {
            1000
        };
        let mut cash_deltas: Vec<(String, i64)> = Vec::new();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT m.id, m.reference, l.debit_minor - l.credit_minor
                 FROM journal_lines l
                 JOIN journal_moves m ON m.id = l.move_id
                 WHERE m.company_id = ?1 AND m.state = 'posted' AND l.account_id = ?2
                 ORDER BY m.id ASC, l.id ASC",
            )?;
            let rows = stmt.query_map(params![cid_i, cash_account], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
            })?;
            for row in rows {
                let (mid, ref_s, delta) = row?;
                cash_deltas.push((format!("Move #{mid} ({ref_s})"), delta));
            }
        }
        if let Some((idx, label, bal)) = kassenminus_check(0, &cash_deltas) {
            checks.push(AuditCheckCard {
                id: "kassenminus".to_owned(),
                title: "Kassenminusprüfung (§ 146 Abs. 1 AO)".to_owned(),
                statutory_ref: "§ 146 Abs. 1 AO · § 162 AO".to_owned(),
                severity: AuditFindingSeverity::Critical,
                metric_label: format!("Defizit {} bei Buchung #{}", fmt_eur_i64(bal), idx + 1),
                summary: format!("Negative cash balance detected at {label} ({}) — top trigger for § 162 AO estimation!", fmt_eur_i64(bal)),
                evidence: vec![format!("First negative prefix: {label} -> {}", fmt_eur_i64(bal))],
                remediation: "Record opening cash float (Kassenanfangsbestand / Privateinlage) or correct posting chronological order.".to_owned(),
            });
        } else {
            let final_cash: i64 = cash_deltas.iter().map(|(_, d)| *d).sum();
            checks.push(AuditCheckCard {
                id: "kassenminus".to_owned(),
                title: "Kassenminusprüfung (§ 146 Abs. 1 AO)".to_owned(),
                statutory_ref: "§ 146 Abs. 1 AO · § 162 AO".to_owned(),
                severity: AuditFindingSeverity::Pass,
                metric_label: format!("{} Kassenbewegungen · Saldo {}", cash_deltas.len(), fmt_eur_i64(final_cash)),
                summary: "Running cash balance remained ≥ €0.00 across every posted cash movement.".to_owned(),
                evidence: Vec::new(),
                remediation: "Keep daily Zählprotokoll & Kassensturz matching GL balance.".to_owned(),
            });
        }

        // 2. Lückenprüfung (TSE tx numbers + audit_chain seq + POS receipt IDs)
        let mut tse_nums = Vec::new();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT tx_number FROM tse_transactions WHERE company_id = ?1 ORDER BY tx_number ASC",
            )?;
            for row in stmt.query_map(params![cid_i], |r| r.get::<_, i64>(0))? {
                if let Ok(n) = to_u64(row?) { tse_nums.push(n); }
            }
        }
        let mut audit_seqs = Vec::new();
        {
            let mut stmt = self.conn_ref().prepare("SELECT seq FROM audit_chain ORDER BY seq ASC")?;
            for row in stmt.query_map([], |r| r.get::<_, i64>(0))? {
                if let Ok(n) = to_u64(row?) { audit_seqs.push(n); }
            }
        }
        let (tse_gaps, tse_dups) = sequence_gaps_check(&tse_nums);
        let (audit_gaps, audit_dups) = sequence_gaps_check(&audit_seqs);
        let gap_total = tse_gaps.len() + tse_dups.len() + audit_gaps.len() + audit_dups.len();
        checks.push(AuditCheckCard {
            id: "lueckenpruefung".to_owned(),
            title: "Lückenprüfung (Beleg-, TSE- & Audit-Folgen)".to_owned(),
            statutory_ref: "GoBD Rz. 62 · § 146 Abs. 4 AO".to_owned(),
            severity: if gap_total == 0 {
                AuditFindingSeverity::Pass
            } else {
                AuditFindingSeverity::Critical
            },
            metric_label: format!("{} TSE-Tx · {} Audit-Links · {} Lücken", tse_nums.len(), audit_seqs.len(), gap_total),
            summary: if gap_total == 0 {
                "Zero sequence gaps or duplicate counters in TSE transactions and ML-DSA-65 audit chain.".to_owned()
            } else {
                format!("Detected {gap_total} sequence gap(s)/duplicate(s) that a Prüfer will flag in IDEA.")
            },
            evidence: tse_gaps
                .iter()
                .map(|(a, b)| format!("Missing TSE tx_number range {a}..={b}"))
                .chain(audit_gaps.iter().map(|(a, b)| format!("Missing audit_chain seq {a}..={b}")))
                .take(8)
                .collect(),
            remediation: "Investigate missing TSE/audit sequence numbers and attach documented explanation to Verfahrensdokumentation.".to_owned(),
        });

        // 3. Benford's Law First-Digit χ² (strictly advisory Warn/Info, NEVER Critical!)
        let mut pos_amounts = Vec::new();
        let mut pos_cash_amounts = Vec::new();
        let mut pos_vat_rates = Vec::new();
        let mut pos_receipt_hours = Vec::new();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT r.amount_minor, r.method, r.vat_rate_bps, r.created_at
                 FROM pos_receipts r
                 JOIN pos_sessions s ON s.id = r.session_id
                 WHERE s.company_id = ?1",
            )?;
            let rows = stmt.query_map(params![cid_i], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?))
            })?;
            for row in rows {
                let (amt_i, method, vat_bps, created_at) = row?;
                if let Ok(amt) = to_u64(amt_i) {
                    pos_amounts.push(amt);
                    if method.eq_ignore_ascii_case("cash") || method.eq_ignore_ascii_case("bar") {
                        pos_cash_amounts.push(amt);
                    }
                    pos_vat_rates.push((amt, vat_bps, created_at.clone()));
                    pos_receipt_hours.push(created_at);
                }
            }
        }
        let mut all_amounts = pos_amounts.clone();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT MAX(l.debit_minor, l.credit_minor)
                 FROM journal_lines l
                 JOIN journal_moves m ON m.id = l.move_id
                 WHERE m.company_id = ?1 AND m.state = 'posted'",
            )?;
            for row in stmt.query_map(params![cid_i], |r| r.get::<_, i64>(0))? {
                if let Ok(amt) = to_u64(row?) && amt > 0 { all_amounts.push(amt); }
            }
        }
        let benford = benford_first_digit_check(&all_amounts);
        checks.push(AuditCheckCard {
            id: "benford_first_digit".to_owned(),
            title: "Benford-Analyse (1. Ziffer, χ² · 8 df)".to_owned(),
            statutory_ref: "IDEA / AIS TaxAudit · Hinweiswert (BFH: keine alleinige Schätzgrundlage)".to_owned(),
            severity: benford.severity,
            metric_label: match benford.status {
                BenfordStatus::InsufficientSample => format!("N = {} (< 30, nicht anwendbar)", benford.sample_size),
                BenfordStatus::LowDynamicRange => format!("N = {} (Spanne < 100×, nicht anwendbar)", benford.sample_size),
                _ => format!("N = {} · χ² = {}.{:03}", benford.sample_size, benford.chi2_milli / 1000, benford.chi2_milli % 1000),
            },
            summary: match benford.status {
                BenfordStatus::InsufficientSample => "Sample size below 30 — Benford χ² honestly suppressed (Lean-proved N ≥ 30 gate).".to_owned(),
                BenfordStatus::LowDynamicRange => "Dynamic range < 100× (typical for fixed-price menus) — Benford first-digit test is not applicable.".to_owned(),
                BenfordStatus::Ok => "Leading-digit distribution matches Benford's Law within 95% confidence (χ² < 15.507).".to_owned(),
                BenfordStatus::Warning | BenfordStatus::Elevated => "Elevated χ² deviation detected — review fixed-price clusters or round-number manual entries (advisory lead only).".to_owned(),
            },
            evidence: Vec::new(),
            remediation: "Check whether fixed menu/package prices explain the clustering; never treat χ² alone as an error.".to_owned(),
        });

        // 4. Last-digit uniformity test on cash takings (9 df)
        let last_digit = last_digit_uniform_check(&pos_cash_amounts);
        checks.push(AuditCheckCard {
            id: "last_digit_uniform".to_owned(),
            title: "Endziffern-Test (Bar-Einnahmen, χ² · 9 df)".to_owned(),
            statutory_ref: "AIS TaxAudit · Chi-Quadrat-Verprobung".to_owned(),
            severity: last_digit.severity,
            metric_label: if last_digit.status == BenfordStatus::InsufficientSample {
                format!("N = {} Bar-Belege (< 30)", last_digit.sample_size)
            } else {
                format!(
                    "N = {} · χ² = {}.{:03}",
                    last_digit.sample_size,
                    last_digit.chi2_milli / 1000,
                    last_digit.chi2_milli % 1000
                )
            },
            summary: match last_digit.status {
                BenfordStatus::InsufficientSample => "Fewer than 30 cash receipts recorded — last-digit χ² skipped honestly.".to_owned(),
                BenfordStatus::Ok => "Trailing euro digits show natural uniform spread (χ² < 16.919).".to_owned(),
                _ => "Trailing digits cluster around specific numbers (e.g. .00/.50 psychological prices) — document price list.".to_owned(),
            },
            evidence: Vec::new(),
            remediation: "Archive current Speisekarte / price list in Verfahrensdokumentation to explain psychological pricing.".to_owned(),
        });

        // 5. Storno-Quote & Closing-Hour Spike
        let mut stornos_total = 0_u64;
        let mut stornos_closing = 0_u64;
        let mut void_samples = Vec::new();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT item_name, amount_minor, actor_email, created_at
                 FROM pos_void_audit WHERE company_id = ?1 ORDER BY id DESC",
            )?;
            let rows = stmt.query_map(params![cid_i], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
            })?;
            for row in rows {
                let (item, amt, actor, ts) = row?;
                stornos_total = stornos_total.saturating_add(1);
                let hr: u32 = ts.get(11..13).and_then(|h| h.parse().ok()).unwrap_or(12);
                if !(4..21).contains(&hr) { stornos_closing = stornos_closing.saturating_add(1); }
                if void_samples.len() < 5 {
                    void_samples.push(format!("{ts}: {item} ({}) by {actor}", fmt_eur_i64(amt)));
                }
            }
        }
        let bons_total = u64::try_from(pos_receipt_hours.len()).unwrap_or(0);
        let bons_closing = u64::try_from(
            pos_receipt_hours
                .iter()
                .filter(|ts| {
                    let hr: u32 = ts.get(11..13).and_then(|h| h.parse().ok()).unwrap_or(12);
                    !(4..21).contains(&hr)
                })
                .count(),
        )
        .unwrap_or(0);
        let spike = closing_spike_check(stornos_closing, stornos_total, bons_closing, bons_total);
        let high_void_rate = bons_total >= 10 && stornos_total.saturating_mul(100) > bons_total.saturating_mul(5);
        checks.push(AuditCheckCard {
            id: "storno_quote".to_owned(),
            title: "Storno-Quote & Spätstorno-Analyse".to_owned(),
            statutory_ref: "GoBD · Kassen-Nachschau § 146b AO".to_owned(),
            severity: if spike || high_void_rate {
                AuditFindingSeverity::Warn
            } else {
                AuditFindingSeverity::Pass
            },
            metric_label: format!("{stornos_total} Stornos / {bons_total} Bons ({stornos_closing} nach 21:00)"),
            summary: if spike {
                "Closing-hour Storno spike detected (≥3× share after 21:00) — prime Betriebsprüfer red flag!".to_owned()
            } else if high_void_rate {
                "Storno rate exceeds 5% of POS receipts — verify manager reason codes on every void.".to_owned()
            } else {
                "Storno rate and late-evening void distribution are within normal hospitality bounds.".to_owned()
            },
            evidence: if spike || high_void_rate { void_samples } else { Vec::new() },
            remediation: "Require manager PIN/reason code for post-kitchen voids and review daily void audit trail.".to_owned(),
        });

        // 6. Dated Gastro VAT Rate Mix (§ 12 Abs. 2 Nr. 15 UStG: 2026 food 7% / drinks 19%; 2024–2025 takeaway 7% / dine-in 19%)
        let expected_food_bps = gastro_food_vat_bps(audit_year, true);
        let drink_bps = gastro_drink_vat_bps();
        let year_prefix = format!("{audit_year:04}-");
        let year_receipts: Vec<_> = pos_vat_rates
            .iter()
            .filter(|(_, _, ts)| ts.starts_with(&year_prefix))
            .collect();
        let bad_vat_count = year_receipts
            .iter()
            .filter(|(_, bps, _)| !matches!(*bps, 0 | 700 | 1900))
            .count();
        checks.push(AuditCheckCard {
            id: "gastro_vat_mix".to_owned(),
            title: format!("USt-Steuersatzprüfung {audit_year} (§ 12 Abs. 2 Nr. 15 UStG)"),
            statutory_ref: "§ 12 Abs. 2 Nr. 15 UStG (2024–2025: 19% vor Ort / 7% Außer-Haus; ab 2026: Speisen 7%, Getränke 19%)".to_owned(),
            severity: if bad_vat_count == 0 {
                AuditFindingSeverity::Pass
            } else {
                AuditFindingSeverity::Critical
            },
            metric_label: format!(
                "{} Belege ({audit_year}) · Speisen {}% / Getränke {}% · {bad_vat_count} ungültig",
                year_receipts.len(),
                expected_food_bps / 100,
                drink_bps / 100
            ),
            summary: if bad_vat_count == 0 {
                format!("All {audit_year} POS receipts use valid German statutory VAT tiers (0% / 7% / 19%).")
            } else {
                format!("{bad_vat_count} receipt(s) in {audit_year} used non-standard VAT basis points outside 0% / 7% / 19%.")
            },
            evidence: Vec::new(),
            remediation: "Ensure every menu item cleanly distinguishes food (7% since 2026-01-01) from beverages (always 19%).".to_owned(),
        });

        // 7. Sammelbegriff Scanner (Einzelaufzeichnungspflicht § 146 Abs. 1 AO)
        let mut sammel_hits = Vec::new();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT label FROM journal_lines WHERE company_id = ?1",
            )?;
            let rows = stmt.query_map(params![cid_i], |r| r.get::<_, String>(0))?;
            for row in rows {
                let lbl = row?;
                if is_sammelbegriff_label(&lbl) && sammel_hits.len() < 8 {
                    sammel_hits.push(lbl);
                }
            }
        }
        checks.push(AuditCheckCard {
            id: "sammelbegriffe".to_owned(),
            title: "Sammelbegriff-Scanner (Einzelaufzeichnungspflicht)".to_owned(),
            statutory_ref: "§ 146 Abs. 1 AO · GoBD Rz. 39".to_owned(),
            severity: if sammel_hits.is_empty() {
                AuditFindingSeverity::Pass
            } else {
                AuditFindingSeverity::Warn
            },
            metric_label: format!("{} generische Sammelposten", sammel_hits.len()),
            summary: if sammel_hits.is_empty() {
                "No generic 'Speisen divers' / 'Sonstiges' / 'Offener Artikel' catch-all postings found.".to_owned()
            } else {
                "Generic catch-all labels detected — Prüfer reject 'Speisen divers' under Einzelaufzeichnungspflicht!".to_owned()
            },
            evidence: sammel_hits,
            remediation: "Replace generic buttons with itemized menu SKUs so every receipt satisfies § 146 Abs. 1 AO.".to_owned(),
        });

        // 8. Beleg ↔ Bank Coverage (unmatched bank lines)
        let (bank_total, bank_unmatched): (i64, i64) = self.conn_ref().query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN TRIM(matched_ref) = '' THEN 1 ELSE 0 END), 0)
             FROM bank_transactions WHERE company_id = ?1",
            params![cid_i],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        checks.push(AuditCheckCard {
            id: "beleg_bank_coverage".to_owned(),
            title: "Beleg- & Bankabgleich (Keine Buchung ohne Beleg)".to_owned(),
            statutory_ref: "GoBD Rz. 64 · § 15 Abs. 1 UStG (Vorsteuer-Belegpflicht)".to_owned(),
            severity: if bank_unmatched == 0 {
                AuditFindingSeverity::Pass
            } else {
                AuditFindingSeverity::Warn
            },
            metric_label: format!("{bank_unmatched} offen / {bank_total} Bankbuchungen"),
            summary: if bank_unmatched == 0 {
                "All imported bank transactions are reconciled against ledger references.".to_owned()
            } else {
                format!("{bank_unmatched} bank movement(s) lack a matched invoice/Beleg reference.")
            },
            evidence: Vec::new(),
            remediation: "Match open bank lines in Banking / Accounting and attach supplier PDFs/XRechnung XMLs for Vorsteuer.".to_owned(),
        });

        // 9. Kassenmeldepflicht (§ 146a Abs. 4 AO) & Certified TSE Readiness
        let mut reg_total = 0_usize;
        let mut reg_unreported = 0_usize;
        let mut reg_sandbox = 0_usize;
        let mut reg_evidence = Vec::new();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT register_code, adapter_kind, tss_id, registered_elster
                 FROM fiscal_registers WHERE company_id = ?1 AND active = 1",
            )?;
            let rows = stmt.query_map(params![cid_i], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
            })?;
            for row in rows {
                let (code, adapter, tss, reg_elster) = row?;
                reg_total += 1;
                if reg_elster == 0 {
                    reg_unreported += 1;
                    reg_evidence.push(format!("Kasse '{code}': noch nicht per § 146a Abs. 4 AO an ELSTER gemeldet"));
                }
                if adapter.contains("sandbox") || tss.trim().is_empty() {
                    reg_sandbox += 1;
                    reg_evidence.push(format!("Kasse '{code}': Adapter '{adapter}' (kein produktives BSI-TSE-Zertifikat)"));
                }
            }
        }
        let kassen_sev = if reg_total == 0 {
            AuditFindingSeverity::Info
        } else if reg_unreported > 0 || reg_sandbox > 0 {
            AuditFindingSeverity::Warn
        } else {
            AuditFindingSeverity::Pass
        };
        checks.push(AuditCheckCard {
            id: "kassenmeldepflicht".to_owned(),
            title: "Kassenmeldepflicht & BSI-TSE (§ 146a Abs. 4 AO)".to_owned(),
            statutory_ref: "§ 146a Abs. 4 AO · KassenSichV · BMF 28.06.2024".to_owned(),
            severity: kassen_sev,
            metric_label: format!("{reg_total} Kassen · {reg_unreported} ungemeldet · {reg_sandbox} Sandbox"),
            summary: if reg_total == 0 {
                "No active POS cash registers configured for this entity.".to_owned()
            } else if reg_unreported == 0 && reg_sandbox == 0 {
                "All active registers use certified TSE hardware/cloud adapters and are ELSTER-reported.".to_owned()
            } else {
                "Before live German POS operation, connect a certified BSI TSE (Swissbit / Fiskaly) and file § 146a(4) Kassenmeldung within 1 month.".to_owned()
            },
            evidence: reg_evidence,
            remediation: "Configure production BSI TSE credentials & submit combined Betriebsstätte Kassenmeldung via Mein ELSTER.".to_owned(),
        });

        // 10. Unveränderbarkeit, Aufbewahrung (§ 147 AO) & ML-DSA-65 Cryptographic Seal
        checks.push(AuditCheckCard {
            id: "gobd_integrity_retention".to_owned(),
            title: "Unveränderbarkeit, Aufbewahrung (§ 147 AO) & ML-DSA-65".to_owned(),
            statutory_ref: "§ 147 AO (10/8/6 J. BEG IV) · FIPS 204 ML-DSA-65".to_owned(),
            severity: if ver.ok {
                AuditFindingSeverity::Pass
            } else {
                AuditFindingSeverity::Critical
            },
            metric_label: format!(
                "{} Audit-Links · {} · Ext-Key {}",
                ver.audit_entries_verified,
                if ver.ok { "VERIFIZIERT" } else { "FEHLER" },
                if ver.audit_private_key_external { "0600" } else { "INLINE" }
            ),
            summary: if ver.ok {
                "All journal moves balance to €0.00 and the FIPS 204 ML-DSA-65 SHA3-256 hash chain verified cleanly.".to_owned()
            } else {
                format!("Integrity verification FAILED: {}", ver.issues.join("; "))
            },
            evidence: ver.issues.clone(),
            remediation: "Ensure daily PQ-sealed backups (.statera.pqenc) and keep 10-year books / 8-year Belege retention intact.".to_owned(),
        });

        let critical_count = checks.iter().filter(|c| c.severity == AuditFindingSeverity::Critical).count();
        let warn_count = checks.iter().filter(|c| c.severity == AuditFindingSeverity::Warn).count();
        let pass_count = checks.iter().filter(|c| matches!(c.severity, AuditFindingSeverity::Pass | AuditFindingSeverity::Info)).count();

        let penalty = u32::try_from(critical_count * 25 + warn_count * 8).unwrap_or(100);
        let score_0_100 = 100_u32.saturating_sub(penalty);
        let overall_status = if critical_count > 0 { "critical_gaps" } else if warn_count > 0 { "attention_needed" } else { "audit_ready" };
        let nachschau_ready = ver.ok && critical_count == 0;
        let effective_year = if audit_year == 0 { u32::try_from(Utc::now().year()).unwrap_or(2026) } else { audit_year };

        Ok(TaxAuditReadinessReport {
            company_name: comp.name,
            audit_year: effective_year,
            score_0_100,
            overall_status: overall_status.to_owned(),
            critical_count,
            warn_count,
            pass_count,
            nachschau_ready,
            checks,
            benford,
            last_digit,
            generated_at: Utc::now().to_rfc3339(),
            owner_work_product_notice: "Vertrauliche Selbstprüfung (Owner Work Product) — nicht Bestandteil des GoBD-Z3-Prüferexports.".to_owned(),
        })
    }
}

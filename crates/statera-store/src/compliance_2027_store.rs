//! Persistence layer for Germany & EU 2026–2027 Compliance Pack:
//! - Signed OTA Statutory Rulepack override storage (verified by `ML-DSA-65` + anti-rollback)
//! - Company legal profile (`§ 5 DDG` Impressum, DSGVO Datenschutz, `BFSG` Barrierefreiheit,
//!   prior-year turnover for `€800k` 2027 E-Rechnung gate, `§ 19 UStG` Kleinunternehmer)
//! - Mandatory 2-step electronic `Widerrufsbutton` (`§ 356a BGB` / June 19, 2026) with instant
//!   durable confirmation email outbox queueing + `ML-DSA-65` audit entry.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::statutory_rules::{
    EinvoiceMandateDecision, KleinunternehmerCliffDecision, RulepackSyncDecision,
    StatutoryRulepack, WithdrawalDecision, embedded_de_rulepack, eval_einvoice_mandate,
    eval_electronic_withdrawal, eval_kleinunternehmer_cliff, eval_rulepack_sync,
    parse_statutory_rulepack_toml, resolve_gastro_food_vat, resolve_mindestlohn,
};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::{PINNED_RELEASE_PUBKEY_HEX, SigDomain, verify_detached_in};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::transports::NewOutboxJob;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyLegalProfileRow {
    pub company_id: CompanyId,
    pub impressum_url: String,
    pub datenschutz_url: String,
    pub bfsg_statement_url: String,
    pub legal_entity_line: String,
    pub prior_year_turnover_minor: MinorUnits,
    pub kleinunternehmer_active: bool,
    pub rulepack_override_seq: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertLegalProfileInput {
    #[serde(default)]
    pub impressum_url: String,
    #[serde(default)]
    pub datenschutz_url: String,
    #[serde(default)]
    pub bfsg_statement_url: String,
    #[serde(default)]
    pub legal_entity_line: String,
    #[serde(default)]
    pub prior_year_turnover_minor: u64,
    #[serde(default)]
    pub kleinunternehmer_active: bool,
}

#[derive(Debug, Clone)]
pub struct RecordWithdrawalInput<'a> {
    pub order_ref: &'a str,
    pub contract_kind: &'a str,
    pub consumer_name: &'a str,
    pub consumer_email: &'a str,
    pub reason: &'a str,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElectronicWithdrawalRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub order_ref: String,
    pub contract_kind: String,
    pub consumer_name: String,
    pub consumer_email: String,
    pub reason: String,
    pub receipt_outbox_id: Option<u64>,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Compliance2027Overview {
    pub as_of_date: String,
    pub rulepack_id: String,
    pub rulepack_seq: u64,
    pub rulepack_expires_utc: String,
    pub rulepack_source: String, // "embedded" | "ota_signed_override"
    pub active_mindestlohn_minor: u64,
    pub active_minijob_cap_minor: u64,
    pub active_gastro_food_vat_bps: u64,
    pub active_gastro_drink_vat_bps: u64,
    pub beg4_buchungsbelege_years: u32,
    pub einvoice_b2b_decision_sample_500eur: EinvoiceMandateDecision,
    pub kleinunternehmer_cliff_decision: KleinunternehmerCliffDecision,
    pub current_ytd_revenue_minor: u64,
    pub kassenmeldung_overdue_count: usize,
    pub kassenmeldung_pending_count: usize,
    pub legal_profile: CompanyLegalProfileRow,
    pub recent_withdrawals: Vec<ElectronicWithdrawalRow>,
}

fn validate_optional_http_url(raw: &str, field: &str) -> Result<String, StoreError> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.starts_with('/') || t.starts_with("https://") || t.starts_with("http://") {
        Ok(t.to_owned())
    } else {
        Err(StoreError::Integrity(format!(
            "{field} must start with https://, http://, or /"
        )))
    }
}

impl StateraDb {
    /// Return the active [`StatutoryRulepack`] for `company_id`: returns an OTA-synced signed
    /// override if stored & higher sequence than the embedded rulepack, else the embedded pack.
    pub fn active_statutory_rulepack(
        &self,
        company_id: CompanyId,
    ) -> Result<(StatutoryRulepack, String), StoreError> {
        let embedded = embedded_de_rulepack();
        let row: Option<(i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT rulepack_override_seq, rulepack_override_toml
                 FROM company_legal_profiles WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((seq_i, toml_raw)) = row
            && to_u64(seq_i).unwrap_or(0) > embedded.rulepack_seq
            && !toml_raw.trim().is_empty()
            && let Ok(parsed) = parse_statutory_rulepack_toml(&toml_raw)
        {
            return Ok((parsed, "ota_signed_override".to_owned()));
        }
        Ok((embedded, "embedded".to_owned()))
    }

    /// Verify and apply a signed OTA statutory rulepack (`ML-DSA-65` pinned key + anti-rollback + expiry).
    pub fn apply_signed_statutory_rulepack(
        &mut self,
        company_id: CompanyId,
        toml_raw: &str,
        sig_hex: &str,
        pubkey_override: Option<&str>,
    ) -> Result<RulepackSyncDecision, StoreError> {
        let parsed = parse_statutory_rulepack_toml(toml_raw).map_err(StoreError::Integrity)?;
        let pk = pubkey_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| PINNED_RELEASE_PUBKEY_HEX.trim());
        let sig_ok = verify_detached_in(
            SigDomain::StatutoryRulepack,
            pk,
            toml_raw.as_bytes(),
            sig_hex.trim(),
        )
        .unwrap_or(false);
        let (current, _) = self.active_statutory_rulepack(company_id)?;
        let now_u = u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
        let exp_u = chrono::DateTime::parse_from_rfc3339(parsed.expires_utc.trim())
            .map_or(0, |dt| u64::try_from(dt.timestamp().max(0)).unwrap_or(0));
        let dec = eval_rulepack_sync(sig_ok, current.rulepack_seq, parsed.rulepack_seq, now_u, exp_u);
        if dec != RulepackSyncDecision::AcceptNewRulepack {
            return Ok(dec);
        }
        let now_str = Utc::now().to_rfc3339();
        self.run_atomic_tx("apply_signed_statutory_rulepack", |db| {
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "INSERT INTO company_legal_profiles
                    (company_id, rulepack_override_seq, rulepack_override_toml, rulepack_override_sig_hex, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(company_id) DO UPDATE SET
                    rulepack_override_seq = excluded.rulepack_override_seq,
                    rulepack_override_toml = excluded.rulepack_override_toml,
                    rulepack_override_sig_hex = excluded.rulepack_override_sig_hex,
                    updated_at = excluded.updated_at",
                params![
                    to_i64(company_id)?,
                    to_i64(parsed.rulepack_seq)?,
                    toml_raw,
                    sig_hex.trim(),
                    now_str
                ],
            )?;
            let audit = format!(
                "rulepack.sync|id={}|seq={}|cid={company_id}",
                parsed.rulepack_id, parsed.rulepack_seq
            );
            signer.append_tx(&tx, "rulepack.sync", audit.as_bytes())?;
            tx.commit()?;
            Ok(RulepackSyncDecision::AcceptNewRulepack)
        })
    }

    pub fn get_company_legal_profile(
        &self,
        company_id: CompanyId,
    ) -> Result<CompanyLegalProfileRow, StoreError> {
        let row: Option<CompanyLegalProfileRow> = self
            .conn_ref()
            .query_row(
                "SELECT impressum_url, datenschutz_url, bfsg_statement_url, legal_entity_line,
                        prior_year_turnover_minor, kleinunternehmer_active, rulepack_override_seq, updated_at
                 FROM company_legal_profiles WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| {
                    Ok(CompanyLegalProfileRow {
                        company_id,
                        impressum_url: r.get(0)?,
                        datenschutz_url: r.get(1)?,
                        bfsg_statement_url: r.get(2)?,
                        legal_entity_line: r.get(3)?,
                        prior_year_turnover_minor: u64::try_from(r.get::<_, i64>(4)?.max(0)).unwrap_or(0),
                        kleinunternehmer_active: r.get::<_, i64>(5)? != 0,
                        rulepack_override_seq: u64::try_from(r.get::<_, i64>(6)?.max(0)).unwrap_or(0),
                        updated_at: r.get(7)?,
                    })
                },
            )
            .optional()?;
        if let Some(lp) = row {
            return Ok(lp);
        }
        let cname: String = self
            .conn_ref()
            .query_row(
                "SELECT name FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "Statera GmbH".to_owned());
        Ok(CompanyLegalProfileRow {
            company_id,
            impressum_url: String::new(),
            datenschutz_url: String::new(),
            bfsg_statement_url: String::new(),
            legal_entity_line: cname,
            prior_year_turnover_minor: 0,
            kleinunternehmer_active: false,
            rulepack_override_seq: 0,
            updated_at: Utc::now().to_rfc3339(),
        })
    }

    pub fn upsert_company_legal_profile(
        &mut self,
        company_id: CompanyId,
        inp: &UpsertLegalProfileInput,
    ) -> Result<CompanyLegalProfileRow, StoreError> {
        let imp = validate_optional_http_url(&inp.impressum_url, "impressum_url")?;
        let ds = validate_optional_http_url(&inp.datenschutz_url, "datenschutz_url")?;
        let bfsg = validate_optional_http_url(&inp.bfsg_statement_url, "bfsg_statement_url")?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO company_legal_profiles
                (company_id, impressum_url, datenschutz_url, bfsg_statement_url, legal_entity_line,
                 prior_year_turnover_minor, kleinunternehmer_active, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(company_id) DO UPDATE SET
                impressum_url = excluded.impressum_url,
                datenschutz_url = excluded.datenschutz_url,
                bfsg_statement_url = excluded.bfsg_statement_url,
                legal_entity_line = excluded.legal_entity_line,
                prior_year_turnover_minor = excluded.prior_year_turnover_minor,
                kleinunternehmer_active = excluded.kleinunternehmer_active,
                updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                imp,
                ds,
                bfsg,
                inp.legal_entity_line.trim(),
                to_i64(inp.prior_year_turnover_minor)?,
                i64::from(inp.kleinunternehmer_active),
                now
            ],
        )?;
        self.get_company_legal_profile(company_id)
    }

    /// Record a mandatory 2-step electronic `Widerrufsbutton` submission (June 19, 2026) and queue
    /// an immediate durable confirmation receipt email.
    pub fn record_electronic_withdrawal(
        &mut self,
        company_id: CompanyId,
        inp: &RecordWithdrawalInput<'_>,
    ) -> Result<ElectronicWithdrawalRow, StoreError> {
        if inp.order_ref.trim().is_empty() || inp.consumer_name.trim().is_empty() || !inp.consumer_email.contains('@') {
            return Err(StoreError::Integrity(
                "order_ref, consumer_name, and valid consumer_email are required".to_owned(),
            ));
        }
        let dec = eval_electronic_withdrawal(inp.confirmed, true);
        if dec != WithdrawalDecision::WithdrawalRecorded {
            return Err(StoreError::Integrity(
                "2-step electronic withdrawal confirmation (confirmed=true) is required".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let clean_ref = inp.order_ref.trim().to_owned();
        let clean_kind = match inp.contract_kind.trim() {
            "gutschein" | "subscription" | "online_order" | "banquet" => inp.contract_kind.trim().to_owned(),
            _ => "online_order".to_owned(),
        };
        let clean_name = inp.consumer_name.trim().to_owned();
        let clean_email = inp.consumer_email.trim().to_ascii_lowercase();
        let clean_reason = inp.reason.trim().chars().take(500).collect::<String>();

        let receipt_body = serde_json::json!({
            "body": format!(
                "Eingangsbestätigung Ihres elektronischen Widerrufs (§ 356a BGB)\n\n\
                 Referenz / Bestellnummer: {clean_ref}\n\
                 Vertragsart: {clean_kind}\n\
                 Verbraucher: {clean_name} ({clean_email})\n\
                 Eingangszeitpunkt (UTC): {now}\n\n\
                 Ihr Widerruf ist bei uns eingegangen und unveränderbar protokolliert."
            )
        })
        .to_string();
        let idem_key = format!("withdrawal:{company_id}:{clean_ref}:{now}");
        let subject = format!("Eingangsbestätigung Widerruf: {clean_ref}");
        let thread_key = format!("withdrawal:{clean_ref}");
        let outbox_job = self.enqueue_outbox_job(&NewOutboxJob {
            company_id,
            channel: "email",
            contact_id: None,
            thread_key: &thread_key,
            destination: &clean_email,
            subject: &subject,
            payload_json: &receipt_body,
            idempotency_key: &idem_key,
            max_attempts: 5,
        })?;
        let outbox_id = outbox_job.id;

        self.run_atomic_tx("record_electronic_withdrawal", |db| {
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "INSERT INTO electronic_withdrawals
                    (company_id, order_ref, contract_kind, consumer_name, consumer_email, reason, confirmed, receipt_outbox_id, status, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, 'recorded', ?8)",
                params![
                    to_i64(company_id)?,
                    clean_ref,
                    clean_kind,
                    clean_name,
                    clean_email,
                    clean_reason,
                    to_i64(outbox_id)?,
                    now
                ],
            )?;
            let id = to_u64(tx.last_insert_rowid())?;
            let audit = format!("widerruf.electronic|id={id}|ref={clean_ref}|kind={clean_kind}");
            signer.append_tx(&tx, "widerruf.electronic", audit.as_bytes())?;
            tx.commit()?;
            Ok(ElectronicWithdrawalRow {
                id,
                company_id,
                order_ref: clean_ref,
                contract_kind: clean_kind,
                consumer_name: clean_name,
                consumer_email: clean_email,
                reason: clean_reason,
                receipt_outbox_id: Some(outbox_id),
                status: "recorded".to_owned(),
                created_at: now,
            })
        })
    }

    pub fn list_electronic_withdrawals(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<ElectronicWithdrawalRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, order_ref, contract_kind, consumer_name, consumer_email, reason, receipt_outbox_id, status, created_at
             FROM electronic_withdrawals WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<i64>>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, order_ref, contract_kind, consumer_name, consumer_email, reason, rx, status, created_at) = item?;
            out.push(ElectronicWithdrawalRow {
                id: to_u64(id)?,
                company_id,
                order_ref,
                contract_kind,
                consumer_name,
                consumer_email,
                reason,
                receipt_outbox_id: rx.map(to_u64).transpose()?,
                status,
                created_at,
            });
        }
        Ok(out)
    }

    /// Build the live Germany & EU 2026–2027 compliance posture summary for a company.
    pub fn build_compliance_2027_overview(
        &self,
        company_id: CompanyId,
        as_of_date_opt: Option<&str>,
    ) -> Result<Compliance2027Overview, StoreError> {
        let today = as_of_date_opt
            .map(str::trim)
            .filter(|s| s.len() >= 10)
            .map_or_else(|| Utc::now().format("%Y-%m-%d").to_string(), |s| s[..10].to_owned());
        let (rp, src) = self.active_statutory_rulepack(company_id)?;
        let wage = resolve_mindestlohn(&rp, &today);
        let food = resolve_gastro_food_vat(&rp, &today);
        let lp = self.get_company_legal_profile(company_id)?;
        let ytd_rev: i64 = self
            .conn_ref()
            .query_row(
                "SELECT COALESCE(SUM(l.credit_minor - l.debit_minor), 0)
                 FROM journal_lines l
                 JOIN journal_moves m ON m.id = l.move_id
                 JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
                 WHERE l.company_id = ?1 AND m.state = 'posted' AND a.kind IN ('income', 'revenue')",
                params![to_i64(company_id)?],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let ytd_u = u64::try_from(ytd_rev.max(0)).unwrap_or(0);
        let einv = eval_einvoice_mandate(&rp, &today, true, 50_000, lp.prior_year_turnover_minor);
        let ku = eval_kleinunternehmer_cliff(&rp, lp.prior_year_turnover_minor, ytd_u, 0);
        let km = self.build_kassenmeldung_report(company_id)?;
        let withdrawals = self.list_electronic_withdrawals(company_id)?;
        Ok(Compliance2027Overview {
            as_of_date: today,
            rulepack_id: rp.rulepack_id,
            rulepack_seq: rp.rulepack_seq,
            rulepack_expires_utc: rp.expires_utc,
            rulepack_source: src,
            active_mindestlohn_minor: wage.hourly_minor,
            active_minijob_cap_minor: wage.minijob_cap_minor,
            active_gastro_food_vat_bps: food.dine_in_bps,
            active_gastro_drink_vat_bps: rp.gastro_drink_vat_bps,
            beg4_buchungsbelege_years: rp.buchungsbelege_years,
            einvoice_b2b_decision_sample_500eur: einv,
            kleinunternehmer_cliff_decision: ku,
            current_ytd_revenue_minor: ytd_u,
            kassenmeldung_overdue_count: km.overdue_count,
            kassenmeldung_pending_count: km.pending_count,
            legal_profile: lp,
            recent_withdrawals: withdrawals,
        })
    }
}

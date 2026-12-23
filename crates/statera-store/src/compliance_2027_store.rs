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
    StatutoryRulepack, WithdrawalDecision, embedded_de_rulepack,
    eval_electronic_withdrawal, eval_kleinunternehmer_cliff, eval_rulepack_sync,
    parse_statutory_rulepack_toml, resolve_gastro_food_vat, resolve_mindestlohn,
};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::{PINNED_RELEASE_PUBKEY_HEX, SigDomain, sha3_256_hex, sign_detached_in, verify_detached_in};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::DeInvoiceSpec;
use crate::transports::NewOutboxJob;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyLegalProfileRow {
    pub company_id: CompanyId, pub impressum_url: String, pub datenschutz_url: String,
    pub bfsg_statement_url: String, pub legal_entity_line: String,
    pub prior_year_turnover_minor: MinorUnits, pub kleinunternehmer_active: bool,
    pub rulepack_override_seq: u64, pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertLegalProfileInput {
    #[serde(default)] pub impressum_url: String, #[serde(default)] pub datenschutz_url: String,
    #[serde(default)] pub bfsg_statement_url: String, #[serde(default)] pub legal_entity_line: String,
    #[serde(default)] pub prior_year_turnover_minor: u64, #[serde(default)] pub kleinunternehmer_active: bool,
}

#[derive(Debug, Clone)]
pub struct RecordWithdrawalInput<'a> {
    pub order_ref: &'a str, pub contract_kind: &'a str, pub consumer_name: &'a str,
    pub consumer_email: &'a str, pub reason: &'a str, pub confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElectronicWithdrawalRow {
    pub id: u64, pub company_id: CompanyId, pub order_ref: String, pub contract_kind: String,
    pub consumer_name: String, pub consumer_email: String, pub reason: String,
    pub receipt_outbox_id: Option<u64>, pub status: String, pub created_at: String,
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
    if t.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>'))
        || t.starts_with("//")
        || t.contains('\\')
    {
        return Err(StoreError::Integrity(format!(
            "{field} must not be protocol-relative (//) or contain whitespace, quotes, angle brackets, backslashes, or control characters"
        )));
    }
    if t.starts_with('/') {
        return Ok(t.to_owned());
    }
    if let Some(rest) = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")) {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.contains('@') || authority.is_empty() {
            return Err(StoreError::Integrity(format!("{field} must include a valid non-empty host without credentials")));
        }
        let (host, port_opt) = if let Some(b) = authority.strip_prefix('[') {
            match b.split_once(']') {
                Some((h, tail)) => (h, tail.strip_prefix(':')),
                None => return Err(StoreError::Integrity(format!("{field} has invalid IPv6 host"))),
            }
        } else {
            match authority.split_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            }
        };
        let host_ok = !host.is_empty() && host.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b':'));
        let port_ok = port_opt.is_none_or(|p| !p.is_empty() && p.parse::<u16>().is_ok());
        if host_ok && port_ok && !t.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>')) {
            return Ok(t.to_owned());
        }
        return Err(StoreError::Integrity(format!("{field} must include a valid non-empty host")));
    }
    Err(StoreError::Integrity(format!(
        "{field} must start with https://, http://, or single /"
    )))
}

impl StateraDb {
    /// Return the active [`StatutoryRulepack`] for `company_id`: returns an OTA-synced signed
    /// override if stored & higher sequence than the embedded rulepack, else the embedded pack.
    fn verify_stored_rulepack_sig(&self, company_id: CompanyId, seq: u64, toml_raw: &str, sig_stored: &str) -> Result<bool, StoreError> {
        let s = sig_stored.trim();
        if s.is_empty() { return Ok(false); }
        if let Some(rest) = s.strip_prefix("dev_pk:") {
            if self.is_latched_de_prod()? || crate::slice9::FiscalMode::env_explicit_de_prod() { return Ok(false); }
            let parts: Vec<&str> = rest.split(':').collect();
            if parts.len() != 3 { return Ok(false); }
            let (dev_pk, dev_sig, attest_sig) = (parts[0], parts[1], parts[2]);
            let pk = self.active_audit_pubkey_hex()?;
            let attest_msg = format!("dev_attest|{company_id}|{seq}|{}", sha3_256_hex(toml_raw.as_bytes()));
            return Ok(verify_detached_in(SigDomain::StatutoryRulepack, dev_pk, toml_raw.as_bytes(), dev_sig).unwrap_or(false)
                && verify_detached_in(SigDomain::StatutoryRulepack, &pk, attest_msg.as_bytes(), attest_sig).unwrap_or(false));
        }
        Ok(verify_detached_in(SigDomain::StatutoryRulepack, PINNED_RELEASE_PUBKEY_HEX.trim(), toml_raw.as_bytes(), s).unwrap_or(false))
    }

    pub fn active_statutory_rulepack(&self, company_id: CompanyId) -> Result<(StatutoryRulepack, String), StoreError> {
        let embedded = embedded_de_rulepack();
        let row: Option<(i64, String, String)> = self.conn_ref().query_row(
            "SELECT rulepack_override_seq, rulepack_override_toml, rulepack_override_sig_hex FROM company_legal_profiles WHERE company_id = ?1",
            params![to_i64(company_id)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        if let Some((seq_i, toml_raw, sig_hex)) = row {
            if seq_i < 0 { return Err(StoreError::Integrity(format!("corrupt negative OTA statutory rulepack seq ({seq_i})"))); }
            let seq_u = to_u64(seq_i)?;
            if seq_u > embedded.rulepack_seq {
                if toml_raw.trim().is_empty() || sig_hex.trim().is_empty() {
                    return Err(StoreError::Integrity(format!("corrupt stored OTA statutory rulepack override (seq {seq_i}): empty TOML or signature")));
                }
                let parsed = parse_statutory_rulepack_toml(&toml_raw).map_err(|e| StoreError::Integrity(format!("corrupt stored OTA statutory rulepack override (seq {seq_i}): {e}")))?;
                if parsed.rulepack_seq != seq_u {
                    return Err(StoreError::Integrity(format!("stored OTA statutory rulepack seq mismatch: row={seq_i} vs toml={}", parsed.rulepack_seq)));
                }
                if !self.verify_stored_rulepack_sig(company_id, seq_u, &toml_raw, &sig_hex)? {
                    return Err(StoreError::Integrity(format!("stored OTA statutory rulepack (seq {seq_i}) failed release signature verification")));
                }
                let now_u = u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
                let exp_u = chrono::DateTime::parse_from_rfc3339(parsed.expires_utc.trim()).map_or(0, |dt| u64::try_from(dt.timestamp().max(0)).unwrap_or(0));
                if exp_u == 0 || now_u >= exp_u {
                    return Err(StoreError::Integrity(format!("stored OTA statutory rulepack override (seq {seq_i}) is expired or has invalid expires_utc")));
                }
                return Ok((parsed, "ota_signed_override".to_owned()));
            }
        }
        Ok((embedded, "embedded".to_owned()))
    }

    /// Verify and apply a signed OTA statutory rulepack (`ML-DSA-65` pinned key + anti-rollback + expiry).
    pub fn apply_signed_statutory_rulepack(
        &mut self, company_id: CompanyId, toml_raw: &str, sig_hex: &str, pubkey_override: Option<&str>,
    ) -> Result<RulepackSyncDecision, StoreError> {
        let parsed = parse_statutory_rulepack_toml(toml_raw).map_err(StoreError::Integrity)?;
        let pinned = PINNED_RELEASE_PUBKEY_HEX.trim();
        let custom_pk = pubkey_override.map(str::trim).filter(|s| !s.is_empty() && *s != pinned);
        if custom_pk.is_some() && (self.is_latched_de_prod()? || crate::slice9::FiscalMode::env_explicit_de_prod()) {
            return Err(StoreError::Forbidden("Custom statutory rulepack pubkey override is forbidden in de_prod".to_owned()));
        }
        let pk = custom_pk.unwrap_or(pinned);
        let sig_ok = verify_detached_in(SigDomain::StatutoryRulepack, pk, toml_raw.as_bytes(), sig_hex.trim()).unwrap_or(false);
        let stored_row: Option<(i64, String, String)> = self.conn_ref().query_row(
            "SELECT rulepack_override_seq, rulepack_override_toml, rulepack_override_sig_hex FROM company_legal_profiles WHERE company_id = ?1",
            params![to_i64(company_id)?], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        // Enforce monotonic anti-rollback ONLY for cryptographically verified intact rows; forged/corrupt rows degrade to seq 0 so a validly signed pack heals them.
        let stored_seq = match stored_row {
            Some((s, toml_s, sig_s)) if s > 0 && !toml_s.trim().is_empty() && !sig_s.trim().is_empty() => {
                let su = to_u64(s)?;
                match parse_statutory_rulepack_toml(&toml_s) {
                    Ok(old_p) if old_p.rulepack_seq == su && self.verify_stored_rulepack_sig(company_id, su, &toml_s, &sig_s)? => su,
                    _ => 0,
                }
            }
            _ => 0,
        };
        let current_seq = embedded_de_rulepack().rulepack_seq.max(stored_seq);
        let now_u = u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
        let exp_u = chrono::DateTime::parse_from_rfc3339(parsed.expires_utc.trim()).map_or(0, |dt| u64::try_from(dt.timestamp().max(0)).unwrap_or(0));
        let dec = eval_rulepack_sync(sig_ok, current_seq, parsed.rulepack_seq, now_u, exp_u);
        if dec != RulepackSyncDecision::AcceptNewRulepack { return Ok(dec); }
        let now_str = Utc::now().to_rfc3339();
        self.run_atomic_tx("apply_signed_statutory_rulepack", |db| {
            let signer = db.audit_signer()?;
            let stored_sig = if let Some(dpk) = custom_pk {
                let attest_msg = format!("dev_attest|{company_id}|{}|{}", parsed.rulepack_seq, sha3_256_hex(toml_raw.as_bytes()));
                let attest_sig = sign_detached_in(SigDomain::StatutoryRulepack, &signer.keypair, attest_msg.as_bytes())?;
                format!("dev_pk:{dpk}:{}:{attest_sig}", sig_hex.trim())
            } else {
                sig_hex.trim().to_owned()
            };
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "INSERT INTO company_legal_profiles (company_id, rulepack_override_seq, rulepack_override_toml, rulepack_override_sig_hex, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(company_id) DO UPDATE SET rulepack_override_seq = excluded.rulepack_override_seq, rulepack_override_toml = excluded.rulepack_override_toml, rulepack_override_sig_hex = excluded.rulepack_override_sig_hex, updated_at = excluded.updated_at",
                params![to_i64(company_id)?, to_i64(parsed.rulepack_seq)?, toml_raw, stored_sig, now_str],
            )?;
            let audit = format!("rulepack.sync|id={}|seq={}|cid={company_id}", parsed.rulepack_id, parsed.rulepack_seq);
            signer.append_tx_company(&tx, company_id, "rulepack.sync", audit.as_bytes())?;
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
        if let Some(lp) = row { return Ok(lp); }
        let cname: String = self.conn_ref().query_row("SELECT name FROM companies WHERE id = ?1", params![to_i64(company_id)?], |r| r.get(0)).optional()?.unwrap_or_default();
        Ok(CompanyLegalProfileRow {
            company_id, impressum_url: String::new(), datenschutz_url: String::new(), bfsg_statement_url: String::new(),
            legal_entity_line: cname, prior_year_turnover_minor: 0, kleinunternehmer_active: false, rulepack_override_seq: 0, updated_at: Utc::now().to_rfc3339(),
        })
    }

    pub fn upsert_company_legal_profile(&mut self, company_id: CompanyId, inp: &UpsertLegalProfileInput) -> Result<CompanyLegalProfileRow, StoreError> {
        let imp = validate_optional_http_url(&inp.impressum_url, "impressum_url")?;
        let ds = validate_optional_http_url(&inp.datenschutz_url, "datenschutz_url")?;
        let bfsg = validate_optional_http_url(&inp.bfsg_statement_url, "bfsg_statement_url")?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO company_legal_profiles (company_id, impressum_url, datenschutz_url, bfsg_statement_url, legal_entity_line, prior_year_turnover_minor, kleinunternehmer_active, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(company_id) DO UPDATE SET impressum_url = excluded.impressum_url, datenschutz_url = excluded.datenschutz_url, bfsg_statement_url = excluded.bfsg_statement_url, legal_entity_line = excluded.legal_entity_line, prior_year_turnover_minor = excluded.prior_year_turnover_minor, kleinunternehmer_active = excluded.kleinunternehmer_active, updated_at = excluded.updated_at",
            params![to_i64(company_id)?, imp, ds, bfsg, inp.legal_entity_line.trim(), to_i64(inp.prior_year_turnover_minor)?, i64::from(inp.kleinunternehmer_active), now],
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

        let kind_label_de = match clean_kind.as_str() {
            "gutschein" => "Gutschein",
            "subscription" => "Abonnement",
            "banquet" => "Veranstaltung / Bankett",
            _ => "Online-Bestellung",
        };
        let receipt_body = serde_json::json!({
            "body": format!(
                "Eingangsbestätigung Ihres elektronischen Widerrufs (§ 356a BGB)\n\n\
                 Referenz / Bestellnummer: {clean_ref}\n\
                 Vertragsart: {kind_label_de}\n\
                 Verbraucher: {clean_name} ({clean_email})\n\
                 Eingangszeitpunkt (UTC): {now}\n\n\
                 Ihr Widerruf ist bei uns eingegangen und unveränderbar protokolliert."
            )
        })
        .to_string();
        let idem_key = format!("withdrawal:{company_id}:{clean_ref}:{}", clean_email.to_ascii_lowercase());
        let subject = format!("Eingangsbestätigung Widerruf: {clean_ref}");
        let thread_key = format!("withdrawal:{clean_ref}");

        self.run_atomic_tx("record_electronic_withdrawal", |db| {
            let outbox_job = db.enqueue_outbox_job(&NewOutboxJob {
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
            signer.append_tx_company(&tx, company_id, "widerruf.electronic", audit.as_bytes())?;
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

    pub fn list_electronic_withdrawals(&self, company_id: CompanyId) -> Result<Vec<ElectronicWithdrawalRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, order_ref, contract_kind, consumer_name, consumer_email, reason, receipt_outbox_id, status, created_at
             FROM electronic_withdrawals WHERE company_id = ?1 ORDER BY id DESC LIMIT 50",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, Option<i64>>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, order_ref, contract_kind, consumer_name, consumer_email, reason, rx, status, created_at) = item?;
            out.push(ElectronicWithdrawalRow { id: to_u64(id)?, company_id, order_ref, contract_kind, consumer_name, consumer_email, reason, receipt_outbox_id: rx.map(to_u64).transpose()?, status, created_at });
        }
        Ok(out)
    }

    /// Build the live Germany & EU 2026–2027 compliance posture summary for a company.
    pub fn build_compliance_2027_overview(&self, company_id: CompanyId, as_of_date_opt: Option<&str>) -> Result<Compliance2027Overview, StoreError> {
        let today = match as_of_date_opt.map(str::trim).filter(|s| !s.is_empty()) {
            None => crate::slice9::pos_floor::berlin_today_and_hhmm().0,
            Some(s) => chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| StoreError::Integrity(format!("invalid as_of date '{s}' (expected strict YYYY-MM-DD)")))?
                .format("%Y-%m-%d").to_string(),
        };
        let (rp, src) = self.active_statutory_rulepack(company_id)?;
        let wage = resolve_mindestlohn(&rp, &today);
        let food = resolve_gastro_food_vat(&rp, &today);
        let lp = self.get_company_legal_profile(company_id)?;
        let ytd_year = today.get(..4).unwrap_or("2026");
        let ytd_dash = format!("{ytd_year}-");
        let ytd_rev = self.posted_revenue_berlin_ytd(company_id, &ytd_dash, Some(&today))?;
        let open_pos_rev = self.open_pos_revenue_berlin_ytd(company_id, &ytd_dash, Some(&today))?;
        let ytd_u = ytd_rev.saturating_add(open_pos_rev);
        let einv = statera_core::statutory_rules::eval_einvoice_mandate_for_entity(&rp, &today, true, 50_000, lp.prior_year_turnover_minor, lp.kleinunternehmer_active);
        let ku = eval_kleinunternehmer_cliff(&rp, lp.prior_year_turnover_minor, ytd_u, 0);
        let km = self.build_kassenmeldung_report(company_id)?;
        let withdrawals = self.list_electronic_withdrawals(company_id)?;
        Ok(Compliance2027Overview {
            as_of_date: today, rulepack_id: rp.rulepack_id, rulepack_seq: rp.rulepack_seq,
            rulepack_expires_utc: rp.expires_utc, rulepack_source: src,
            active_mindestlohn_minor: wage.hourly_minor, active_minijob_cap_minor: wage.minijob_cap_minor,
            active_gastro_food_vat_bps: food.dine_in_bps, active_gastro_drink_vat_bps: rp.gastro_drink_vat_bps,
            beg4_buchungsbelege_years: rp.buchungsbelege_years, einvoice_b2b_decision_sample_500eur: einv,
            kleinunternehmer_cliff_decision: ku, current_ytd_revenue_minor: ytd_u,
            kassenmeldung_overdue_count: km.overdue_count, kassenmeldung_pending_count: km.pending_count,
            legal_profile: lp, recent_withdrawals: withdrawals,
        })
    }

    /// Enforce German § 19 `UStG` Kleinunternehmer status and €100,000 hard cliff on outgoing sales/invoices.
    pub fn check_kleinunternehmer_for_sale(&self, company_id: CompanyId, sale_minor: u64) -> Result<bool, StoreError> {
        self.check_kleinunternehmer_for_sale_in_year(company_id, None, sale_minor)
    }

    /// Year-aware § 19 `UStG` Kleinunternehmer check (sums posted revenue AND unclosed POS receipts for `target_year`).
    pub fn check_kleinunternehmer_for_sale_in_year(
        &self, company_id: CompanyId, target_year: Option<i32>, sale_minor: u64,
    ) -> Result<bool, StoreError> {
        let lp = self.get_company_legal_profile(company_id)?;
        if !lp.kleinunternehmer_active { return Ok(false); }
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let y = target_year.unwrap_or_else(|| crate::slice9::berlin_today_ymd().0);
        let ytd_dash = format!("{y}-");
        let ytd_rev = self.posted_revenue_berlin_ytd(company_id, &ytd_dash, None)?;
        let open_pos_rev = self.open_pos_revenue_berlin_ytd(company_id, &ytd_dash, None)?;
        let ytd_total = ytd_rev.saturating_add(open_pos_rev);
        let dec = eval_kleinunternehmer_cliff(&rp, lp.prior_year_turnover_minor, ytd_total, sale_minor);
        if matches!(dec, KleinunternehmerCliffDecision::MustChargeVatImmediately) {
            let msg = if lp.prior_year_turnover_minor > rp.kleinunternehmer_prior_max_minor {
                format!("§ 19 UStG Kleinunternehmer prior-year €{} threshold exceeded — disable Kleinunternehmer status and charge statutory VAT", rp.kleinunternehmer_prior_max_minor / 100)
            } else {
                format!("§ 19 UStG Kleinunternehmer current-year €{} hard cliff exceeded — disable Kleinunternehmer status and charge statutory VAT", rp.kleinunternehmer_current_cliff_minor / 100)
            };
            return Err(StoreError::Conflict(msg));
        }
        Ok(true)
    }

    pub(crate) fn posted_revenue_berlin_ytd(&self, company_id: CompanyId, year_dash: &str, max_berlin_date: Option<&str>) -> Result<u64, StoreError> {
        let is_skr04 = self.company_is_skr04(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT l.credit_minor - l.debit_minor, m.booking_date, m.created_at FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
             WHERE l.company_id = ?1 AND m.state = 'posted' AND COALESCE(m.source_model, '') != 'hgb_consolidation'
               AND (a.kind IN ('income', 'revenue') OR (a.code IS NULL AND ((?2 = 1 AND l.account_id BETWEEN 4000 AND 4999) OR (?2 = 0 AND l.account_id BETWEEN 8000 AND 8999))))",
        )?;
        let mut total: i64 = 0;
        for row in stmt.query_map(params![to_i64(company_id)?, i64::from(is_skr04)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))? {
            let (delta, bd, ca) = row?;
            let bday = if bd.trim().is_empty() { crate::slice9::rfc3339_to_berlin_date(&ca) } else { bd };
            if bday.starts_with(year_dash) && max_berlin_date.is_none_or(|m| bday.as_str() <= m) {
                total = total.saturating_add(delta);
            }
        }
        Ok(u64::try_from(total.max(0)).unwrap_or(0))
    }

    pub(crate) fn open_pos_revenue_berlin_ytd(&self, company_id: CompanyId, year_dash: &str, max_berlin_date: Option<&str>) -> Result<u64, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT r.amount_minor, r.vat_rate_bps, r.created_at FROM pos_receipts r JOIN pos_sessions s ON s.id = r.session_id
             WHERE s.company_id = ?1 AND s.state = 'opened' AND r.method != 'voucher' AND r.is_tip = 0 AND COALESCE(r.is_pfand, 0) = 0
               AND NOT EXISTS (SELECT 1 FROM pos_receipt_cancellations c WHERE c.orig_receipt_id = r.id)",
        )?;
        let mut total = 0_u64;
        for row in stmt.query_map(params![to_i64(company_id)?], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)))? {
            let (amt_i, bps_i, created_at) = row?;
            let bday = crate::slice9::pos_floor::rfc3339_to_berlin_date(&created_at);
            if bday.starts_with(year_dash) && max_berlin_date.is_none_or(|m| bday.as_str() <= m) {
                let (amt, bps) = (u64::try_from(amt_i.max(0)).unwrap_or(0), u64::try_from(bps_i.max(0)).unwrap_or(0));
                let net = if bps > 0 { u64::try_from((u128::from(amt) * 10_000 + u128::from(10_000 + bps) / 2) / u128::from(10_000 + bps)).unwrap_or(amt) } else { amt };
                total = total.saturating_add(net);
            }
        }
        Ok(total)
    }

    pub fn enforce_kleinunternehmer_invoice(&self, company_id: CompanyId, spec: &DeInvoiceSpec) -> Result<(DeInvoiceSpec, bool), StoreError> {
        self.enforce_kleinunternehmer_invoice_for_period(company_id, 0, spec)
    }

    pub fn enforce_kleinunternehmer_invoice_for_period(&self, company_id: CompanyId, period_id: u64, spec: &DeInvoiceSpec) -> Result<(DeInvoiceSpec, bool), StoreError> {
        let inv_net: u64 = spec.lines.iter().fold(0_u64, |acc, l| acc.saturating_add(l.net_minor));
        let py = if period_id >= 10_000_000 { period_id / 10_000 } else { period_id / 100 };
        let target_year = i32::try_from(py).ok().filter(|&y| (1970..=2200).contains(&y))
            .or_else(|| spec.issue_date.trim().get(0..4).and_then(|s| s.parse::<i32>().ok()));
        if !self.check_kleinunternehmer_for_sale_in_year(company_id, target_year, inv_net)? { return Ok((spec.clone(), false)); }
        let mut adjusted = spec.clone();
        for l in &mut adjusted.lines { l.rate_bps = 0; }
        Ok((adjusted, true))
    }
}

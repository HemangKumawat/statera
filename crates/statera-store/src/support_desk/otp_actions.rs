//! CSPRNG 6-digit Email/`WhatsApp` OTP challenge & constant-time verify, plus OTP-gated
//! live dining reservation lookup/reschedule and sales order lookup.

use chrono::Utc;
use rusqlite::{OptionalExtension as _, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::support_desk::{
    DEFAULT_MAX_OTP_ATTEMPTS, DEFAULT_OTP_TTL_SECS, OtpDecision, OtpGateContext, SensitiveAction,
    evaluate_otp_gate,
};
use statera_pqc::{constant_time_eq, random_token_hex, sha3_256_hex};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::PosTableReservationRow;
use crate::transports::NewOutboxJob;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtpChallengeResult {
    pub challenge_id: u64,
    pub email_lower: String,
    pub channel: String,
    pub expires_at_secs: i64,
    /// Populated only for `dev_sandbox` test echo; production delivers strictly via Email/WhatsApp outbox.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dev_code_echo: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtpVerifyOutcome {
    pub verified: bool,
    pub decision: OtpDecision,
    pub verified_email: String,
    pub attempts_remaining: u32,
}

struct ExistingRes {
    tid: i64,
    vn: String,
    tl: String,
    gn: String,
    ge: String,
    gp: String,
    old_ps: i64,
    notes: String,
    ca: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisitorOrderSummary {
    pub id: u64,
    pub reference: String,
    pub buyer_name: String,
    pub gross_total_minor: u64,
    pub state: String,
    pub invoiced: bool,
}

fn generate_6_digit_otp() -> Result<String, StoreError> {
    let hex_bytes = random_token_hex(4)?;
    let val = u32::from_str_radix(&hex_bytes[..8], 16).unwrap_or(123_456);
    Ok(format!("{:06}", val % 1_000_000))
}

fn hash_otp(company_id: CompanyId, session_id: u64, email_lower: &str, code: &str) -> String {
    sha3_256_hex(format!("statera.otp/1|{company_id}|{session_id}|{email_lower}|{code}").as_bytes())
}

fn otp_fail(decision: OtpDecision, attempts_remaining: u32) -> OtpVerifyOutcome {
    OtpVerifyOutcome { verified: false, decision, verified_email: String::new(), attempts_remaining }
}

impl StateraDb {
    /// Issue a CSPRNG 6-digit OTP challenge bound strictly to `(company_id, session_id, email_lower)`,
    /// storing only its SHA3-256 hash and enqueueing delivery via Email or `WhatsApp` outbox.
    pub fn issue_support_otp(
        &mut self,
        company_id: CompanyId,
        session_id: u64,
        email: &str,
        channel: &str,
        include_dev_echo: bool,
    ) -> Result<OtpChallengeResult, StoreError> {
        let email_norm = email.trim().to_ascii_lowercase();
        if !email_norm.contains('@') || email_norm.len() < 5 {
            return Err(StoreError::Integrity(
                "Valid email address required for 6-digit OTP".to_owned(),
            ));
        }
        let _ = self
            .get_support_session(company_id, session_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support session #{session_id}")))?;
        // Per-session & per-email OTP rate limit (max 3 challenges per 15 min) prevents attempt reset brute-force.
        let now_secs = Utc::now().timestamp();
        let cutoff = (Utc::now() - chrono::Duration::minutes(15)).to_rfc3339();
        let recent_cnt: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM support_otp_challenges WHERE company_id = ?1 AND (session_id = ?2 OR email_lower = ?3) AND created_at >= ?4",
            params![to_i64(company_id)?, to_i64(session_id)?, email_norm, cutoff],
            |r| r.get(0),
        )?;
        if recent_cnt >= 3 {
            return Err(StoreError::Forbidden(
                "OTP rate limit reached (max 3 codes per 15 minutes); please wait before requesting another code".to_owned(),
            ));
        }
        let code = generate_6_digit_otp()?;
        let hash = hash_otp(company_id, session_id, &email_norm, &code);
        let expires = now_secs + DEFAULT_OTP_TTL_SECS;
        let ch = if channel.eq_ignore_ascii_case("whatsapp") {
            "whatsapp"
        } else {
            "email"
        };
        self.conn.execute(
            "INSERT INTO support_otp_challenges
             (company_id, session_id, email_lower, channel, code_hash_hex, attempts, max_attempts, expires_at_secs, verified, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, 0, ?8)",
            params![
                to_i64(company_id)?,
                to_i64(session_id)?,
                email_norm,
                ch,
                hash,
                i64::from(DEFAULT_MAX_OTP_ATTEMPTS),
                expires,
                Utc::now().to_rfc3339(),
            ],
        )?;
        let challenge_id = to_u64(self.conn.last_insert_rowid())?;
        self.conn.execute(
            "UPDATE support_sessions SET visitor_email = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
            params![
                email_norm,
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(session_id)?,
            ],
        )?;
        let payload = serde_json::json!({
            "body": format!("Ihr Statera 6-stelliger Bestätigungscode lautet: {code} (10 Minuten gültig).")
        })
        .to_string();
        self.enqueue_outbox_job(&NewOutboxJob {
            company_id,
            idempotency_key: &format!("support-otp:{company_id}:{session_id}:{challenge_id}"),
            channel: ch,
            contact_id: None,
            thread_key: &format!("support_session:{session_id}"),
            destination: &email_norm,
            subject: "Ihr 6-stelliger Bestätigungscode (Statera Support)",
            payload_json: &payload,
            max_attempts: 2,
        })?;
        Ok(OtpChallengeResult {
            challenge_id,
            email_lower: email_norm,
            channel: ch.to_owned(),
            expires_at_secs: expires,
            dev_code_echo: include_dev_echo.then_some(code),
        })
    }

    /// Verify a 6-digit OTP using constant-time hash comparison and strict Lean-proved bounds.
    pub fn verify_support_otp(
        &mut self,
        company_id: CompanyId,
        session_id: u64,
        code: &str,
    ) -> Result<OtpVerifyOutcome, StoreError> {
        let digits: String = code.chars().filter(char::is_ascii_digit).collect();
        if digits.len() != 6 {
            return Ok(otp_fail(OtpDecision::DenyNeedsOtp, 0));
        }
        let now_secs = Utc::now().timestamp();
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(i64, String, String, i64, i64, i64)> = tx
            .query_row(
                "SELECT id, email_lower, code_hash_hex, attempts, max_attempts, expires_at_secs
                 FROM support_otp_challenges
                 WHERE company_id = ?1 AND session_id = ?2 AND verified = 0
                 ORDER BY id DESC LIMIT 1",
                params![to_i64(company_id)?, to_i64(session_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((chal_id, email_lower, expected_hash, attempts_i, max_att_i, exp_secs)) = row else {
            return Ok(otp_fail(OtpDecision::DenyNeedsOtp, 0));
        };
        let attempts = u32::try_from(attempts_i.max(0)).unwrap_or(DEFAULT_MAX_OTP_ATTEMPTS);
        let max_attempts = u32::try_from(max_att_i.max(1)).unwrap_or(DEFAULT_MAX_OTP_ATTEMPTS);
        if attempts >= max_attempts {
            return Ok(otp_fail(OtpDecision::DenyAttemptsExhausted, 0));
        }
        if now_secs > exp_secs {
            return Ok(otp_fail(OtpDecision::DenyExpired, 0));
        }
        let candidate_hash = hash_otp(company_id, session_id, &email_lower, &digits);
        let matched = constant_time_eq(expected_hash.as_bytes(), candidate_hash.as_bytes());
        let changed = tx.execute(
            "UPDATE support_otp_challenges
             SET attempts = attempts + 1, verified = CASE WHEN ?1 = 1 THEN 1 ELSE verified END
             WHERE id = ?2 AND verified = 0 AND attempts < max_attempts",
            params![i64::from(matched), chal_id],
        )?;
        if changed == 0 {
            return Ok(otp_fail(OtpDecision::DenyAttemptsExhausted, 0));
        }
        let next_attempts = attempts.saturating_add(1);
        let rem = max_attempts.saturating_sub(next_attempts);
        if matched {
            tx.execute(
                "UPDATE support_sessions
                 SET otp_verified_email = ?1, otp_verified_until = ?2, visitor_email = ?1, updated_at = ?3
                 WHERE company_id = ?4 AND id = ?5",
                params![email_lower, now_secs + 3600, Utc::now().to_rfc3339(), to_i64(company_id)?, to_i64(session_id)?],
            )?;
            signer.append_tx(&tx, "support.otp.verified", format!("company={company_id}|session={session_id}|email={email_lower}").as_bytes())?;
            tx.commit()?;
            return Ok(OtpVerifyOutcome { verified: true, decision: OtpDecision::Allow, verified_email: email_lower, attempts_remaining: rem });
        }
        tx.commit()?;
        let dec = if next_attempts >= max_attempts { OtpDecision::DenyAttemptsExhausted } else { OtpDecision::DenyNeedsOtp };
        Ok(otp_fail(dec, rem))
    }

    /// Check Lean-proved `evaluate_otp_gate` for a sensitive visitor operation on `session_id`.
    pub fn check_session_otp_gate(
        &self,
        company_id: CompanyId,
        session_id: u64,
        action: SensitiveAction,
    ) -> Result<(OtpDecision, String), StoreError> {
        let Some(sess) = self.get_support_session(company_id, session_id)? else {
            return Ok((OtpDecision::DenyBindingMismatch, String::new()));
        };
        let now_secs = Utc::now().timestamp();
        let verified = !sess.otp_verified_email.is_empty() && now_secs <= sess.otp_verified_until;
        let dec = evaluate_otp_gate(
            action,
            OtpGateContext {
                req_company_id: company_id,
                req_session_id: session_id,
                otp_company_id: sess.company_id,
                otp_session_id: sess.id,
                verified,
                attempts: 0,
                max_attempts: DEFAULT_MAX_OTP_ATTEMPTS,
                now_secs,
                expires_secs: if sess.otp_verified_until > 0 {
                    sess.otp_verified_until
                } else {
                    now_secs
                },
            },
        );
        Ok((dec, sess.otp_verified_email))
    }

    /// OTP-gated lookup of a verified guest's active dining reservations (`pos_table_reservations`).
    pub fn list_verified_guest_reservations(
        &self,
        company_id: CompanyId,
        session_id: u64,
    ) -> Result<Vec<PosTableReservationRow>, StoreError> {
        let (dec, email) =
            self.check_session_otp_gate(company_id, session_id, SensitiveAction::ModifyBooking)?;
        if dec != OtpDecision::Allow {
            return Err(StoreError::Forbidden(format!(
                "OTP verification required ({dec:?})"
            )));
        }
        let all = self.list_pos_table_reservations(company_id, None)?;
        Ok(all
            .into_iter()
            .filter(|r| r.guest_email.eq_ignore_ascii_case(&email))
            .collect())
    }

    /// OTP-gated live reschedule of a dining table reservation (enforces table seat capacity + overlap lock).
    #[expect(clippy::too_many_arguments, reason = "reschedule parameters")]
    pub fn reschedule_pos_table_reservation_otp(
        &mut self,
        company_id: CompanyId,
        session_id: u64,
        reservation_id: u64,
        new_date: &str,
        new_start_time: &str,
        new_end_time: &str,
        new_party_size: Option<u64>,
    ) -> Result<PosTableReservationRow, StoreError> {
        let (dec, verified_email) =
            self.check_session_otp_gate(company_id, session_id, SensitiveAction::ModifyBooking)?;
        if dec != OtpDecision::Allow {
            return Err(StoreError::Forbidden(format!(
                "OTP verification required ({dec:?})"
            )));
        }
        let d_clean = new_date.trim();
        let s_clean = new_start_time.trim();
        let e_clean = new_end_time.trim();
        let valid_hhmm = |t: &str| -> Option<u32> {
            let b = t.as_bytes();
            if b.len() != 5 || b[2] != b':' || !b[0].is_ascii_digit() || !b[1].is_ascii_digit() || !b[3].is_ascii_digit() || !b[4].is_ascii_digit() {
                return None;
            }
            let h = u32::from((b[0] - b'0') * 10 + (b[1] - b'0'));
            let m = u32::from((b[3] - b'0') * 10 + (b[4] - b'0'));
            (h < 24 && m < 60).then_some(h * 60 + m)
        };
        let valid_date = |d: &str| -> bool {
            let b = d.as_bytes();
            b.len() == 10 && b[4] == b'-' && b[7] == b'-'
                && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
                && chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()
        };
        let (Some(sm), Some(em)) = (valid_hhmm(s_clean), valid_hhmm(e_clean)) else {
            return Err(StoreError::Integrity("start_time and end_time must be zero-padded HH:MM".to_owned()));
        };
        if !valid_date(d_clean) || em <= sm {
            return Err(StoreError::Integrity(
                "Valid canonical YYYY-MM-DD new_date and start_time < end_time required".to_owned(),
            ));
        }
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(ExistingRes, String)> = tx
            .query_row(
                "SELECT table_id, venue_name, table_label, guest_name, guest_email, guest_phone, party_size, notes, created_at, COALESCE(combined_table_ids_json, '[]')
                 FROM pos_table_reservations
                 WHERE company_id = ?1 AND id = ?2 AND status = 'booked'",
                params![to_i64(company_id)?, to_i64(reservation_id)?],
                |r| {
                    Ok((
                        ExistingRes {
                            tid: r.get(0)?,
                            vn: r.get(1)?,
                            tl: r.get(2)?,
                            gn: r.get(3)?,
                            ge: r.get(4)?,
                            gp: r.get(5)?,
                            old_ps: r.get(6)?,
                            notes: r.get(7)?,
                            ca: r.get(8)?,
                        },
                        r.get::<_, String>(9)?,
                    ))
                },
            )
            .optional()?;
        let Some((ExistingRes { tid, vn, tl, gn, ge, gp, old_ps, notes, ca }, own_comb_json)) = existing else {
            return Err(StoreError::NotFound(format!(
                "active reservation #{reservation_id}"
            )));
        };
        if !ge.eq_ignore_ascii_case(&verified_email) {
            return Err(StoreError::Forbidden(
                "Reservation does not belong to OTP-verified email".to_owned(),
            ));
        }
        let tid_u64 = to_u64(tid)?;
        let mut own_tids: Vec<u64> = serde_json::from_str(&own_comb_json).unwrap_or_default();
        if !own_tids.contains(&tid_u64) {
            own_tids.push(tid_u64);
        }
        let party = new_party_size.unwrap_or(to_u64(old_ps)?).max(1);
        let mut total_seats = 0_u64;
        for &ot in &own_tids {
            let s: i64 = tx.query_row(
                "SELECT seats FROM pos_tables WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(ot)?],
                |r| r.get(0),
            )?;
            total_seats = total_seats.saturating_add(to_u64(s)?);
        }
        if party > total_seats {
            return Err(StoreError::Conflict(format!(
                "Party size {party} exceeds table '{tl}' capacity ({total_seats} seats)"
            )));
        }
        let mut ov_stmt = tx.prepare(
            "SELECT table_id, COALESCE(combined_table_ids_json, '[]') FROM pos_table_reservations
             WHERE company_id = ?1 AND res_date = ?2 AND id != ?3
               AND status IN ('booked','seated')
               AND start_time < ?5 AND end_time > ?4",
        )?;
        let overlap_rows = ov_stmt
            .query_map(
                params![
                    to_i64(company_id)?,
                    new_date.trim(),
                    to_i64(reservation_id)?,
                    new_start_time.trim(),
                    new_end_time.trim(),
                ],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )?
            .collect::<Result<Vec<_>, _>>()?;
        drop(ov_stmt);
        let has_conflict = overlap_rows.iter().any(|(other_tid, comb_json)| {
            let other_u = u64::try_from(*other_tid).unwrap_or(0);
            let other_comb: Vec<u64> = serde_json::from_str(comb_json).unwrap_or_default();
            own_tids.iter().any(|t| *t == other_u || other_comb.contains(t))
        });
        if has_conflict {
            return Err(StoreError::Conflict(format!(
                "Table '{tl}' already has a booking overlapping {}-{} on {}",
                new_start_time.trim(),
                new_end_time.trim(),
                new_date.trim()
            )));
        }
        tx.execute(
            "UPDATE pos_table_reservations
             SET res_date = ?1, start_time = ?2, end_time = ?3, party_size = ?4
             WHERE company_id = ?5 AND id = ?6",
            params![
                new_date.trim(),
                new_start_time.trim(),
                new_end_time.trim(),
                to_i64(party)?,
                to_i64(company_id)?,
                to_i64(reservation_id)?,
            ],
        )?;
        tx.commit()?;
        Ok(PosTableReservationRow {
            id: reservation_id,
            company_id,
            table_id: to_u64(tid)?,
            venue_name: vn,
            table_label: tl,
            guest_name: gn,
            guest_email: ge,
            guest_phone: gp,
            party_size: party,
            res_date: new_date.trim().to_owned(),
            start_time: new_start_time.trim().to_owned(),
            end_time: new_end_time.trim().to_owned(),
            status: "booked".to_owned(),
            notes,
            dietary_tags: String::new(),
            created_at: ca,
        })
    }

    /// OTP-gated lookup of recent orders/invoices strictly bound to the verified email (`sales_orders.buyer_email`).
    /// Never matches by caller-controlled `visitor_name` or CRM display names (prevents cross-customer PII exfiltration).
    pub fn list_verified_visitor_orders(
        &self,
        company_id: CompanyId,
        session_id: u64,
    ) -> Result<Vec<VisitorOrderSummary>, StoreError> {
        let (dec, email) =
            self.check_session_otp_gate(company_id, session_id, SensitiveAction::LookupOrder)?;
        if dec != OtpDecision::Allow {
            return Err(StoreError::Forbidden(format!(
                "OTP verification required ({dec:?})"
            )));
        }
        let verified = email.trim().to_ascii_lowercase();
        if verified.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, reference, buyer_name, gross_total_minor, state, invoiced
             FROM sales_orders
             WHERE company_id = ?1 AND LOWER(TRIM(buyer_email)) = ?2
             ORDER BY id DESC LIMIT 5",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, verified], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, reference, buyer_name, gross, state, inv) = item?;
            out.push(VisitorOrderSummary {
                id: to_u64(id)?,
                reference,
                buyer_name,
                gross_total_minor: to_u64(gross)?,
                state: state.to_ascii_lowercase(),
                invoiced: inv != 0,
            });
        }
        Ok(out)
    }
}

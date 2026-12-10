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
    let pre = format!("statera.otp/1|{company_id}|{session_id}|{email_lower}|{code}");
    sha3_256_hex(pre.as_bytes())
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
        let code = generate_6_digit_otp()?;
        let hash = hash_otp(company_id, session_id, &email_norm, &code);
        let now_secs = Utc::now().timestamp();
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
        let _ = self.enqueue_outbox_job(&NewOutboxJob {
            company_id,
            idempotency_key: &format!("support-otp:{company_id}:{session_id}:{challenge_id}"),
            channel: ch,
            contact_id: None,
            thread_key: &format!("support_session:{session_id}"),
            destination: &email_norm,
            subject: "Ihr 6-stelliger Bestätigungscode (Statera Support)",
            payload_json: &payload,
            max_attempts: 2,
        });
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
            return Ok(OtpVerifyOutcome {
                verified: false,
                decision: OtpDecision::DenyNeedsOtp,
                verified_email: String::new(),
                attempts_remaining: 0,
            });
        }
        let row: Option<(i64, String, String, i64, i64, i64)> = self
            .conn
            .query_row(
                "SELECT id, email_lower, code_hash_hex, attempts, max_attempts, expires_at_secs
                 FROM support_otp_challenges
                 WHERE company_id = ?1 AND session_id = ?2
                 ORDER BY id DESC LIMIT 1",
                params![to_i64(company_id)?, to_i64(session_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((chal_id, email_lower, expected_hash, attempts_i, max_att_i, exp_secs)) = row else {
            return Ok(OtpVerifyOutcome {
                verified: false,
                decision: OtpDecision::DenyNeedsOtp,
                verified_email: String::new(),
                attempts_remaining: 0,
            });
        };
        let now_secs = Utc::now().timestamp();
        let attempts = u32::try_from(attempts_i.max(0)).unwrap_or(DEFAULT_MAX_OTP_ATTEMPTS);
        let max_attempts = u32::try_from(max_att_i.max(1)).unwrap_or(DEFAULT_MAX_OTP_ATTEMPTS);
        if attempts >= max_attempts {
            return Ok(OtpVerifyOutcome {
                verified: false,
                decision: OtpDecision::DenyAttemptsExhausted,
                verified_email: String::new(),
                attempts_remaining: 0,
            });
        }
        if now_secs > exp_secs {
            return Ok(OtpVerifyOutcome {
                verified: false,
                decision: OtpDecision::DenyExpired,
                verified_email: String::new(),
                attempts_remaining: 0,
            });
        }
        let candidate_hash = hash_otp(company_id, session_id, &email_lower, &digits);
        let matched = constant_time_eq(expected_hash.as_bytes(), candidate_hash.as_bytes());
        let next_attempts = attempts.saturating_add(1);
        self.conn.execute(
            "UPDATE support_otp_challenges
             SET attempts = ?1, verified = CASE WHEN ?2 = 1 THEN 1 ELSE verified END
             WHERE id = ?3",
            params![i64::from(next_attempts), i64::from(matched), chal_id],
        )?;
        if matched {
            let valid_until = now_secs + 3600;
            let signer = self.audit_signer()?;
            let tx = self
                .conn_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "UPDATE support_sessions
                 SET otp_verified_email = ?1, otp_verified_until = ?2, visitor_email = ?1, updated_at = ?3
                 WHERE company_id = ?4 AND id = ?5",
                params![
                    email_lower,
                    valid_until,
                    Utc::now().to_rfc3339(),
                    to_i64(company_id)?,
                    to_i64(session_id)?,
                ],
            )?;
            signer.append_tx(
                &tx,
                "support.otp.verified",
                format!("company={company_id}|session={session_id}|email={email_lower}").as_bytes(),
            )?;
            tx.commit()?;
            return Ok(OtpVerifyOutcome {
                verified: true,
                decision: OtpDecision::Allow,
                verified_email: email_lower,
                attempts_remaining: max_attempts.saturating_sub(next_attempts),
            });
        }
        Ok(OtpVerifyOutcome {
            verified: false,
            decision: if next_attempts >= max_attempts {
                OtpDecision::DenyAttemptsExhausted
            } else {
                OtpDecision::DenyNeedsOtp
            },
            verified_email: String::new(),
            attempts_remaining: max_attempts.saturating_sub(next_attempts),
        })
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
        if new_date.trim().is_empty() || new_end_time.trim() <= new_start_time.trim() {
            return Err(StoreError::Integrity(
                "Valid new_date and start_time < end_time required".to_owned(),
            ));
        }
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<ExistingRes> = tx
            .query_row(
                "SELECT table_id, venue_name, table_label, guest_name, guest_email, guest_phone, party_size, notes, created_at
                 FROM pos_table_reservations
                 WHERE company_id = ?1 AND id = ?2 AND status IN ('booked','seated')",
                params![to_i64(company_id)?, to_i64(reservation_id)?],
                |r| {
                    Ok(ExistingRes {
                        tid: r.get(0)?,
                        vn: r.get(1)?,
                        tl: r.get(2)?,
                        gn: r.get(3)?,
                        ge: r.get(4)?,
                        gp: r.get(5)?,
                        old_ps: r.get(6)?,
                        notes: r.get(7)?,
                        ca: r.get(8)?,
                    })
                },
            )
            .optional()?;
        let Some(ExistingRes { tid, vn, tl, gn, ge, gp, old_ps, notes, ca }) = existing else {
            return Err(StoreError::NotFound(format!(
                "active reservation #{reservation_id}"
            )));
        };
        if !ge.eq_ignore_ascii_case(&verified_email) {
            return Err(StoreError::Forbidden(
                "Reservation does not belong to OTP-verified email".to_owned(),
            ));
        }
        let party = new_party_size.unwrap_or(to_u64(old_ps)?).max(1);
        let seats: i64 = tx.query_row(
            "SELECT seats FROM pos_tables WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, tid],
            |r| r.get(0),
        )?;
        if party > to_u64(seats)? {
            return Err(StoreError::Conflict(format!(
                "Party size {party} exceeds table '{tl}' capacity ({seats} seats)"
            )));
        }
        let conflict: Option<i64> = tx
            .query_row(
                "SELECT id FROM pos_table_reservations
                 WHERE company_id = ?1 AND table_id = ?2 AND res_date = ?3 AND id != ?4
                   AND status IN ('booked','seated')
                   AND start_time < ?6 AND end_time > ?5
                 LIMIT 1",
                params![
                    to_i64(company_id)?,
                    tid,
                    new_date.trim(),
                    to_i64(reservation_id)?,
                    new_start_time.trim(),
                    new_end_time.trim(),
                ],
                |r| r.get(0),
            )
            .optional()?;
        if conflict.is_some() {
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
            created_at: ca,
        })
    }

    /// OTP-gated lookup of recent orders/invoices for the verified visitor.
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
        let contact_name: Option<String> = self
            .conn
            .query_row(
                "SELECT name FROM crm_contacts WHERE company_id = ?1 AND email_lower = ?2 LIMIT 1",
                params![to_i64(company_id)?, email],
                |r| r.get(0),
            )
            .optional()?;
        let orders = self.list_sales_orders(company_id)?;
        let needle =
            contact_name.unwrap_or_else(|| email.split('@').next().unwrap_or("").to_owned());
        Ok(orders
            .into_iter()
            .filter(|o| {
                !needle.is_empty()
                    && o.buyer_name
                        .to_ascii_lowercase()
                        .contains(&needle.to_ascii_lowercase())
            })
            .take(5)
            .map(|o| VisitorOrderSummary {
                id: o.id,
                reference: o.reference,
                buyer_name: o.buyer_name,
                gross_total_minor: o.gross_total_minor,
                state: format!("{:?}", o.state).to_ascii_lowercase(),
                invoiced: o.invoiced,
            })
            .collect())
    }
}

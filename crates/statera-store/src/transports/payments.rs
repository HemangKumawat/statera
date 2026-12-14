//! Signed Stripe & Mollie Payment Webhooks with idempotent `€0.00`-variance GL posting (`Wave 1.1`).
//!
//! Mirrors `proof/TransportsAndPayments.lean` (`applyPaymentWebhook`, `capture_move_balanced`,
//! `refund_move_balanced`, `dispute_move_balanced`).

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::transports::{
    PaymentEventKind, PaymentProvider, PaymentWebhookDecision, evaluate_payment_webhook,
};
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::{constant_time_eq, sha3_256_hex, verify_hmac_sha256_hex};

use crate::db::{ChartAccounts, StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentWebhookRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub provider: String,
    pub external_event_id: String,
    pub event_kind: String,
    pub order_id: Option<u64>,
    pub reference: String,
    pub gross_minor: MinorUnits,
    pub fee_minor: MinorUnits,
    pub currency: String,
    pub gl_move_id: Option<u64>,
    pub raw_sha3_hex: String,
    pub processed_at: String,
}

#[derive(Debug, Clone)]
pub struct PaymentWebhookRequest<'a> {
    pub company_id: CompanyId,
    pub provider: PaymentProvider,
    pub external_event_id: &'a str,
    pub event_kind: PaymentEventKind,
    pub order_id: Option<u64>,
    pub reference: &'a str,
    pub gross_minor: MinorUnits,
    pub fee_minor: MinorUnits,
    pub currency: &'a str,
    pub raw_payload: &'a [u8],
    pub signature_valid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentWebhookOutcome {
    pub decision: PaymentWebhookDecision,
    pub gl_move_id: Option<u64>,
    pub event_id: String,
}

/// Verify real Stripe `Stripe-Signature` header (`t=<unix>,v1=<hex_hmac_sha256>`) over `"{t}.{raw}"`.
pub fn verify_stripe_signature(
    secret: &[u8],
    header_val: &str,
    raw_body: &[u8],
    now_unix: i64,
    tolerance_secs: i64,
) -> bool {
    if secret.is_empty() || header_val.trim().is_empty() {
        return false;
    }
    let mut timestamp: Option<i64> = None;
    let mut v1_sigs: Vec<&str> = Vec::new();
    for part in header_val.split(',') {
        let Some((k, v)) = part.trim().split_once('=') else {
            continue;
        };
        match k.trim() {
            "t" => timestamp = v.trim().parse::<i64>().ok(),
            "v1" => v1_sigs.push(v.trim()),
            _ => {}
        }
    }
    let Some(ts) = timestamp else {
        return false;
    };
    if tolerance_secs > 0 && now_unix.abs_diff(ts) > u64::try_from(tolerance_secs).unwrap_or(0) {
        return false;
    }
    let mut signed = format!("{ts}.").into_bytes();
    signed.extend_from_slice(raw_body);
    v1_sigs
        .iter()
        .any(|sig| verify_hmac_sha256_hex(secret, &signed, sig))
}

/// Verify signed Mollie webhook signature (`X-Mollie-Signature` HMAC-SHA256 hex or shared token).
pub fn verify_mollie_signature(secret: &[u8], sig_header: &str, raw_body: &[u8]) -> bool {
    if secret.is_empty() || sig_header.trim().is_empty() {
        return false;
    }
    let trimmed = sig_header.trim();
    verify_hmac_sha256_hex(secret, raw_body, trimmed)
        || constant_time_eq(trimmed.as_bytes(), secret)
}

impl StateraDb {
    fn ensure_payment_accounts(&self, company_id: CompanyId, ca: &ChartAccounts) -> Result<(), StoreError> {
        let cid = to_i64(company_id)?;
        let defaults: &[(u64, &str, &str, &str)] = &[
            (ca.bank_clearing, "Payment Clearing (PSP)", "Geldtransit / Zahlungsdienstleister", "asset"),
            (ca.ar, "Accounts Receivable", "Forderungen aus Lieferungen", "asset"),
            (ca.chargeback, "Dispute / Chargeback Clearing", "Zweifelhafte Forderungen / Chargebacks", "asset"),
            (ca.fees, "Payment Processing Fees", "Nebenkosten des Geldverkehrs", "expense"),
            (ca.rev19, "Revenue 19% VAT", "Erlöse 19% USt", "revenue"),
        ];
        for &(code, en, de, kind) in defaults {
            self.conn_ref().execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
                 VALUES (?1, ?2, NULL, ?3, ?4, ?5)",
                params![cid, to_i64(code)?, en, de, kind],
            )?;
        }
        Ok(())
    }

    /// Process a Stripe/Mollie payment webhook idempotently and post a balanced GL journal move.
    pub fn ingest_payment_webhook(
        &mut self,
        req: &PaymentWebhookRequest<'_>,
    ) -> Result<PaymentWebhookOutcome, StoreError> {
        let raw_ev_id = req.external_event_id.trim();
        if raw_ev_id.is_empty() {
            return Err(StoreError::Integrity("payment webhook external_event_id must not be empty".to_owned()));
        }
        if !req.currency.trim().eq_ignore_ascii_case("EUR") {
            return Err(StoreError::Integrity(format!(
                "non-EUR payment webhook currency '{}' rejected (EUR ledger requires explicit FX conversion)",
                req.currency.trim()
            )));
        }
        let cid_i = to_i64(req.company_id)?;
        let oid_i = req.order_id.map(to_i64).transpose()?;
        let gross_i = to_i64(req.gross_minor)?;
        let fee_i = to_i64(req.fee_minor)?;
        let ev_key = format!("c{}:{}:{raw_ev_id}", req.company_id, req.provider.as_str());
        self.run_atomic_tx("payment_webhook", |db| {
            let existing_move: Option<Option<i64>> = db
                .conn_ref()
                .query_row(
                    "SELECT gl_move_id FROM payment_webhook_events WHERE company_id = ?1 AND external_event_id = ?2",
                    params![cid_i, ev_key],
                    |r| r.get(0),
                )
                .optional()?;
            let already_seen = existing_move.is_some();
            let decision = evaluate_payment_webhook(
                req.signature_valid, already_seen, req.event_kind, req.gross_minor, req.fee_minor,
            );
            match decision {
                PaymentWebhookDecision::RejectedSignature
                | PaymentWebhookDecision::RejectedInvalidAmount => Ok(PaymentWebhookOutcome {
                    decision, gl_move_id: None, event_id: ev_key,
                }),
                PaymentWebhookDecision::DuplicateNoop => Ok(PaymentWebhookOutcome {
                    decision,
                    gl_move_id: existing_move.flatten().and_then(|v| u64::try_from(v).ok()),
                    event_id: ev_key,
                }),
                PaymentWebhookDecision::Posted => {
                    let ca = db.chart_accounts(req.company_id)?;
                    db.ensure_payment_accounts(req.company_id, &ca)?;
                    let period_id = current_period_id();
                    let credit_target = if req.order_id.is_some() { ca.ar } else { ca.rev19 };
                    let lines = match req.event_kind {
                        PaymentEventKind::Capture => {
                            let net_payout = req.gross_minor.saturating_sub(req.fee_minor);
                            let mut ls = Vec::new();
                            if net_payout > 0 {
                                ls.push(JournalLine { company_id: req.company_id, account_id: ca.bank_clearing, debit: net_payout, credit: 0, label: format!("{} capture net {}", req.provider.as_str(), req.reference) });
                            }
                            if req.fee_minor > 0 {
                                ls.push(JournalLine { company_id: req.company_id, account_id: ca.fees, debit: req.fee_minor, credit: 0, label: format!("{} fee {}", req.provider.as_str(), req.reference) });
                            }
                            ls.push(JournalLine { company_id: req.company_id, account_id: credit_target, debit: 0, credit: req.gross_minor, label: format!("{} gross {}", req.provider.as_str(), req.reference) });
                            ls
                        }
                        PaymentEventKind::Refund => vec![
                            JournalLine { company_id: req.company_id, account_id: credit_target, debit: req.gross_minor, credit: 0, label: format!("{} refund {}", req.provider.as_str(), req.reference) },
                            JournalLine { company_id: req.company_id, account_id: ca.bank_clearing, debit: 0, credit: req.gross_minor, label: format!("{} refund payout {}", req.provider.as_str(), req.reference) },
                        ],
                        PaymentEventKind::Dispute => {
                            let total_hold = req.gross_minor.saturating_add(req.fee_minor);
                            let mut ls = vec![JournalLine { company_id: req.company_id, account_id: ca.chargeback, debit: req.gross_minor, credit: 0, label: format!("{} dispute hold {}", req.provider.as_str(), req.reference) }];
                            if req.fee_minor > 0 {
                                ls.push(JournalLine { company_id: req.company_id, account_id: ca.fees, debit: req.fee_minor, credit: 0, label: format!("{} dispute fee {}", req.provider.as_str(), req.reference) });
                            }
                            ls.push(JournalLine { company_id: req.company_id, account_id: ca.bank_clearing, debit: 0, credit: total_hold, label: format!("{} dispute clearing {}", req.provider.as_str(), req.reference) });
                            ls
                        }
                    };
                    let draft = JournalMove {
                        id: 0, company_id: req.company_id, period_id, state: MoveState::Draft,
                        reference: format!("{}-{}-{}", req.provider.as_str().to_ascii_uppercase(), req.event_kind.as_str().to_ascii_uppercase(), req.reference),
                        lines,
                    };
                    let post_res = db.post_journal_move(&format!("paywh:{ev_key}"), &draft)?;
                    let gl_move_id = post_res.move_id;
                    let now = Utc::now().to_rfc3339();
                    let raw_sha3 = sha3_256_hex(req.raw_payload);
                    db.conn_ref().execute(
                        "INSERT INTO payment_webhook_events
                         (company_id, provider, external_event_id, event_kind, order_id, reference,
                          gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                        params![
                            cid_i, req.provider.as_str(), ev_key, req.event_kind.as_str(), oid_i,
                            req.reference, gross_i, fee_i, req.currency,
                            gl_move_id.map(to_i64).transpose()?, raw_sha3, now
                        ],
                    )?;
                    Ok(PaymentWebhookOutcome { decision: PaymentWebhookDecision::Posted, gl_move_id, event_id: ev_key })
                }
            }
        })
    }

    pub fn stripe_booked_refund_sum_for_charge(
        &self,
        company_id: CompanyId,
        charge_id: &str,
    ) -> Result<u64, StoreError> {
        let like_pat = format!("c{company_id}:stripe:stripe:ref:{charge_id}:%");
        let total: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
             WHERE company_id = ?1 AND provider = 'stripe' AND event_kind = 'refund'
               AND (reference = ?2 OR external_event_id LIKE ?3)",
            params![to_i64(company_id)?, charge_id.trim(), like_pat],
            |r| r.get(0),
        )?;
        to_u64(total.max(0))
    }

    /// Reconcile a single Stripe `re_*` refund item against any already-booked bare `charge.refunded`
    /// rows for `charge_id` inside the caller's atomic write transaction (prevents `charge.refunded` ->
    /// `refund.updated` double-posting AND preserves exact `€0.00` GL sum on partial overlaps).
    pub fn ingest_stripe_re_refund(
        &mut self,
        req: &PaymentWebhookRequest<'_>,
        charge_id: Option<&str>,
    ) -> Result<PaymentWebhookOutcome, StoreError> {
        let ev_key = format!("c{}:stripe:{}", req.company_id, req.external_event_id.trim());
        if !req.signature_valid {
            return Ok(PaymentWebhookOutcome {
                decision: PaymentWebhookDecision::RejectedSignature,
                gl_move_id: None,
                event_id: ev_key,
            });
        }
        if !req.currency.trim().eq_ignore_ascii_case("EUR") {
            return Err(StoreError::Integrity(format!(
                "non-EUR payment webhook currency '{}' rejected (EUR ledger requires explicit FX conversion)",
                req.currency.trim()
            )));
        }
        if req.gross_minor == 0 {
            return Ok(PaymentWebhookOutcome {
                decision: PaymentWebhookDecision::RejectedInvalidAmount,
                gl_move_id: None,
                event_id: ev_key,
            });
        }
        self.run_atomic_tx("stripe_re_refund", |db| {
            let seen: Option<Option<i64>> = db.conn_ref().query_row(
                "SELECT gl_move_id FROM payment_webhook_events WHERE company_id = ?1 AND external_event_id = ?2",
                params![to_i64(req.company_id)?, ev_key],
                |r| r.get(0),
            ).optional()?;
            if let Some(m) = seen {
                return Ok(PaymentWebhookOutcome {
                    decision: PaymentWebhookDecision::DuplicateNoop,
                    gl_move_id: m.and_then(|v| u64::try_from(v).ok()),
                    event_id: ev_key,
                });
            }
            let cid_i = to_i64(req.company_id)?;
            let Some(ch) = charge_id.map(str::trim).filter(|s| !s.is_empty()) else {
                return db.ingest_payment_webhook(req);
            };
            let like_bare = format!("c{}:stripe:stripe:ref:{ch}:%", req.company_id);
            let bare_sum: i64 = db.conn_ref().query_row(
                "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
                 WHERE company_id = ?1 AND provider = 'stripe' AND event_kind = 'refund' AND external_event_id LIKE ?2",
                params![cid_i, like_bare],
                |r| r.get(0),
            )?;
            let covered_sum: i64 = db.conn_ref().query_row(
                "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
                 WHERE company_id = ?1 AND provider = 'stripe' AND event_kind = 'refund_covered' AND reference = ?2",
                params![cid_i, ch],
                |r| r.get(0),
            )?;
            let rem_bare = to_u64(bare_sum.max(0))?.saturating_sub(to_u64(covered_sum.max(0))?);
            let covered = rem_bare.min(req.gross_minor);
            let net_to_post = req.gross_minor.saturating_sub(covered);
            let now = Utc::now().to_rfc3339();
            let raw_sha3 = sha3_256_hex(req.raw_payload);
            if net_to_post == 0 {
                db.conn_ref().execute(
                    "INSERT INTO payment_webhook_events
                     (company_id, provider, external_event_id, event_kind, order_id, reference,
                      gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                     VALUES (?1, 'stripe', ?2, 'refund_covered', ?3, ?4, ?5, 0, ?6, NULL, ?7, ?8)",
                    params![cid_i, ev_key, req.order_id.map(to_i64).transpose()?, ch, to_i64(covered)?, req.currency, raw_sha3, now],
                )?;
                return Ok(PaymentWebhookOutcome {
                    decision: PaymentWebhookDecision::DuplicateNoop,
                    gl_move_id: None,
                    event_id: ev_key,
                });
            }
            if covered > 0 {
                db.conn_ref().execute(
                    "INSERT OR IGNORE INTO payment_webhook_events
                     (company_id, provider, external_event_id, event_kind, order_id, reference,
                      gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                     VALUES (?1, 'stripe', ?2, 'refund_covered', ?3, ?4, ?5, 0, ?6, NULL, ?7, ?8)",
                    params![cid_i, format!("{ev_key}:covered"), req.order_id.map(to_i64).transpose()?, ch, to_i64(covered)?, req.currency, raw_sha3, now],
                )?;
            }
            let mut adj = req.clone();
            adj.gross_minor = net_to_post;
            db.ingest_payment_webhook(&adj)
        })
    }

    pub fn list_payment_webhook_events(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<PaymentWebhookRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, provider, external_event_id, event_kind, order_id, reference,
                    gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at
             FROM payment_webhook_events WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let oid: Option<i64> = r.get(5)?;
                let mid: Option<i64> = r.get(10)?;
                Ok(PaymentWebhookRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
                    provider: r.get(2)?,
                    external_event_id: r.get(3)?,
                    event_kind: r.get(4)?,
                    order_id: oid.and_then(|v| u64::try_from(v).ok()),
                    reference: r.get(6)?,
                    gross_minor: to_u64(r.get::<_, i64>(7)?).unwrap_or(0),
                    fee_minor: to_u64(r.get::<_, i64>(8)?).unwrap_or(0),
                    currency: r.get(9)?,
                    gl_move_id: mid.and_then(|v| u64::try_from(v).ok()),
                    raw_sha3_hex: r.get(11)?,
                    processed_at: r.get(12)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

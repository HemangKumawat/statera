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

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

/// Standard SKR03 clearing/fee/chargeback accounts guaranteed for payment webhooks.
const ACC_BANK_CLEARING: u64 = 1360;
const ACC_AR_DEBTOR: u64 = 1400;
const ACC_CHARGEBACK_REC: u64 = 1460;
const ACC_PAYMENT_FEES: u64 = 4970;
const ACC_SALES_REVENUE: u64 = 8400;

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
    if tolerance_secs > 0 && (now_unix - ts).abs() > tolerance_secs {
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
    fn ensure_payment_accounts(&self, company_id: CompanyId) -> Result<(), StoreError> {
        let cid = to_i64(company_id)?;
        let defaults: &[(i64, &str, &str, &str)] = &[
            (1360, "Payment Clearing (PSP)", "Geldtransit / Zahlungsdienstleister", "asset"),
            (1400, "Accounts Receivable", "Forderungen aus Lieferungen", "asset"),
            (1460, "Dispute / Chargeback Clearing", "Zweifelhafte Forderungen / Chargebacks", "asset"),
            (4970, "Payment Processing Fees", "Nebenkosten des Geldverkehrs", "expense"),
            (8400, "Revenue 19% VAT", "Erlöse 19% USt", "revenue"),
        ];
        for (code, en, de, kind) in defaults {
            self.conn_ref().execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
                 VALUES (?1, ?2, NULL, ?3, ?4, ?5)",
                params![cid, code, en, de, kind],
            )?;
        }
        Ok(())
    }

    /// Process a Stripe/Mollie payment webhook idempotently and post a balanced GL journal move.
    pub fn ingest_payment_webhook(
        &mut self,
        req: &PaymentWebhookRequest<'_>,
    ) -> Result<PaymentWebhookOutcome, StoreError> {
        let ev_key = format!("{}:{}", req.provider.as_str(), req.external_event_id.trim());
        let existing_move: Option<Option<i64>> = self
            .conn_ref()
            .query_row(
                "SELECT gl_move_id FROM payment_webhook_events WHERE external_event_id = ?1",
                params![ev_key],
                |r| r.get(0),
            )
            .optional()?;
        let already_seen = existing_move.is_some();
        let decision = evaluate_payment_webhook(
            req.signature_valid,
            already_seen,
            req.event_kind,
            req.gross_minor,
            req.fee_minor,
        );

        match decision {
            PaymentWebhookDecision::RejectedSignature
            | PaymentWebhookDecision::RejectedInvalidAmount => Ok(PaymentWebhookOutcome {
                decision,
                gl_move_id: None,
                event_id: ev_key,
            }),
            PaymentWebhookDecision::DuplicateNoop => Ok(PaymentWebhookOutcome {
                decision,
                gl_move_id: existing_move
                    .flatten()
                    .and_then(|v| u64::try_from(v).ok()),
                event_id: ev_key,
            }),
            PaymentWebhookDecision::Posted => {
                self.ensure_payment_accounts(req.company_id)?;
                let period_id = current_period_id();
                let credit_target = if req.order_id.is_some() {
                    ACC_AR_DEBTOR
                } else {
                    ACC_SALES_REVENUE
                };
                let lines = match req.event_kind {
                    PaymentEventKind::Capture => {
                        let net_payout = req.gross_minor.saturating_sub(req.fee_minor);
                        let mut ls = Vec::new();
                        if net_payout > 0 {
                            ls.push(JournalLine {
                                company_id: req.company_id,
                                account_id: ACC_BANK_CLEARING,
                                debit: net_payout,
                                credit: 0,
                                label: format!("{} capture net {}", req.provider.as_str(), req.reference),
                            });
                        }
                        if req.fee_minor > 0 {
                            ls.push(JournalLine {
                                company_id: req.company_id,
                                account_id: ACC_PAYMENT_FEES,
                                debit: req.fee_minor,
                                credit: 0,
                                label: format!("{} fee {}", req.provider.as_str(), req.reference),
                            });
                        }
                        ls.push(JournalLine {
                            company_id: req.company_id,
                            account_id: credit_target,
                            debit: 0,
                            credit: req.gross_minor,
                            label: format!("{} gross {}", req.provider.as_str(), req.reference),
                        });
                        ls
                    }
                    PaymentEventKind::Refund => vec![
                        JournalLine {
                            company_id: req.company_id,
                            account_id: credit_target,
                            debit: req.gross_minor,
                            credit: 0,
                            label: format!("{} refund {}", req.provider.as_str(), req.reference),
                        },
                        JournalLine {
                            company_id: req.company_id,
                            account_id: ACC_BANK_CLEARING,
                            debit: 0,
                            credit: req.gross_minor,
                            label: format!("{} refund payout {}", req.provider.as_str(), req.reference),
                        },
                    ],
                    PaymentEventKind::Dispute => {
                        let total_hold = req.gross_minor.saturating_add(req.fee_minor);
                        let mut ls = vec![JournalLine {
                            company_id: req.company_id,
                            account_id: ACC_CHARGEBACK_REC,
                            debit: req.gross_minor,
                            credit: 0,
                            label: format!("{} dispute hold {}", req.provider.as_str(), req.reference),
                        }];
                        if req.fee_minor > 0 {
                            ls.push(JournalLine {
                                company_id: req.company_id,
                                account_id: ACC_PAYMENT_FEES,
                                debit: req.fee_minor,
                                credit: 0,
                                label: format!("{} dispute fee {}", req.provider.as_str(), req.reference),
                            });
                        }
                        ls.push(JournalLine {
                            company_id: req.company_id,
                            account_id: ACC_BANK_CLEARING,
                            debit: 0,
                            credit: total_hold,
                            label: format!("{} dispute clearing {}", req.provider.as_str(), req.reference),
                        });
                        ls
                    }
                };
                let draft = JournalMove {
                    id: 0,
                    company_id: req.company_id,
                    period_id,
                    state: MoveState::Draft,
                    reference: format!(
                        "{}-{}-{}",
                        req.provider.as_str().to_ascii_uppercase(),
                        req.event_kind.as_str().to_ascii_uppercase(),
                        req.reference
                    ),
                    lines,
                };
                let post_res = self.post_journal_move(&format!("paywh:{ev_key}"), &draft)?;
                let gl_move_id = post_res.move_id;
                let now = Utc::now().to_rfc3339();
                let raw_sha3 = sha3_256_hex(req.raw_payload);
                self.conn_ref().execute(
                    "INSERT INTO payment_webhook_events
                     (company_id, provider, external_event_id, event_kind, order_id, reference,
                      gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        to_i64(req.company_id)?,
                        req.provider.as_str(),
                        ev_key,
                        req.event_kind.as_str(),
                        req.order_id.map(to_i64).transpose()?,
                        req.reference,
                        to_i64(req.gross_minor)?,
                        to_i64(req.fee_minor)?,
                        req.currency,
                        gl_move_id.map(to_i64).transpose()?,
                        raw_sha3,
                        now
                    ],
                )?;
                Ok(PaymentWebhookOutcome {
                    decision: PaymentWebhookDecision::Posted,
                    gl_move_id,
                    event_id: ev_key,
                })
            }
        }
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

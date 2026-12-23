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

use crate::db::{ChartAccounts, StateraDb, StoreError, to_i64};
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
            (ca.output_vat19, "Output VAT 19%", "Umsatzsteuer 19%", "liability"),
            (ca.rev0, "Revenue 0% VAT / Damages", "Erlöse 0% USt / Schadensersatz", "revenue"),
            (ca.voucher_liability, "Gift Vouchers (Multi-Purpose)", "Verbindlichkeiten aus Gutscheinen", "liability"),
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
                    let meta_kind = serde_json::from_slice::<serde_json::Value>(req.raw_payload)
                        .ok()
                        .and_then(|v| {
                            v.pointer("/data/object/metadata/kind")
                                .or_else(|| v.pointer("/metadata/kind"))
                                .and_then(|k| k.as_str().map(str::to_owned))
                        })
                        .unwrap_or_default();
                    let mut is_no_show = req.reference.starts_with("NOSHOW-") || meta_kind == "no_show_guarantee";
                    let mut is_direct_order = meta_kind == "direct_order" || req.reference.starts_with("DIR-");
                    let mut orig_was_vat19 = false;
                    if req.event_kind == PaymentEventKind::Refund
                        && req.order_id.is_none()
                        && !is_no_show
                        && !is_direct_order
                    {
                        match db.lookup_original_capture_kind(req.company_id, raw_ev_id, req.reference, &ca)? {
                            Some(super::payments_reconcile::CaptureAccountKind::Rev0) => is_no_show = true,
                            // Fail-safe: AR capture or uncaptured refund never invents a 19% VAT reduction.
                            Some(super::payments_reconcile::CaptureAccountKind::Ar) | None => is_direct_order = true,
                            Some(super::payments_reconcile::CaptureAccountKind::Vat19) => orig_was_vat19 = true,
                        }
                    }
                    let is_ku = if req.event_kind == PaymentEventKind::Capture && req.order_id.is_none() && !is_no_show && !is_direct_order {
                        db.check_kleinunternehmer_for_sale(req.company_id, req.gross_minor)?
                    } else if orig_was_vat19 {
                        false
                    } else {
                        db.get_company_legal_profile(req.company_id)?.kleinunternehmer_active
                    };
                    let split_vat19 = req.order_id.is_none() && !is_no_show && !is_direct_order && !is_ku;
                    let (net19, vat19) = if split_vat19 {
                        let n = u64::try_from((u128::from(req.gross_minor) * 10_000 + 5_950) / 11_900)
                            .map_err(|_| StoreError::IntConv)?;
                        (n, req.gross_minor.saturating_sub(n))
                    } else {
                        (req.gross_minor, 0)
                    };
                    let credit_target = if req.order_id.is_some() || is_direct_order {
                        ca.ar
                    } else if is_no_show || is_ku {
                        ca.rev0
                    } else {
                        ca.rev19
                    };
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
                            if split_vat19 {
                                if net19 > 0 { ls.push(JournalLine { company_id: req.company_id, account_id: ca.rev19, debit: 0, credit: net19, label: format!("{} net 19% {}", req.provider.as_str(), req.reference) }); }
                                if vat19 > 0 { ls.push(JournalLine { company_id: req.company_id, account_id: ca.output_vat19, debit: 0, credit: vat19, label: format!("{} USt 19% {}", req.provider.as_str(), req.reference) }); }
                            } else {
                                ls.push(JournalLine { company_id: req.company_id, account_id: credit_target, debit: 0, credit: req.gross_minor, label: format!("{} gross {}", req.provider.as_str(), req.reference) });
                            }
                            ls
                        }
                        PaymentEventKind::Refund => {
                            let mut ls = Vec::new();
                            if split_vat19 {
                                if net19 > 0 { ls.push(JournalLine { company_id: req.company_id, account_id: ca.rev19, debit: net19, credit: 0, label: format!("{} refund net 19% {}", req.provider.as_str(), req.reference) }); }
                                if vat19 > 0 { ls.push(JournalLine { company_id: req.company_id, account_id: ca.output_vat19, debit: vat19, credit: 0, label: format!("{} refund USt 19% {}", req.provider.as_str(), req.reference) }); }
                            } else {
                                ls.push(JournalLine { company_id: req.company_id, account_id: credit_target, debit: req.gross_minor, credit: 0, label: format!("{} refund {}", req.provider.as_str(), req.reference) });
                            }
                            ls.push(JournalLine { company_id: req.company_id, account_id: ca.bank_clearing, debit: 0, credit: req.gross_minor, label: format!("{} refund payout {}", req.provider.as_str(), req.reference) });
                            ls
                        }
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
                    if is_direct_order && req.event_kind == PaymentEventKind::Capture {
                        db.mark_direct_order_paid_online_tx(req.company_id, req.reference, req.gross_minor)?;
                    }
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
}

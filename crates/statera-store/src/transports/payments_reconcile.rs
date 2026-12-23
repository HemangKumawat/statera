//! Payment webhook reconciliation: Stripe/Mollie refund deduplication, capture-account lookup
//! for VAT-exact refunds, confirmed-capture verification for no-show guarantees, and event listings.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::transports::PaymentWebhookDecision;
use statera_pqc::sha3_256_hex;

use crate::db::{ChartAccounts, StateraDb, StoreError, to_i64, to_u64};

use super::payments::{PaymentWebhookOutcome, PaymentWebhookRequest, PaymentWebhookRow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CaptureAccountKind {
    Ar,
    Rev0,
    Vat19,
}

fn extract_psp_core_id(ext_id: &str) -> Option<&str> {
    let rest = ext_id.strip_prefix('c')?;
    let (_, after_cid) = rest.split_once(':')?;
    if let Some(s) = after_cid.strip_prefix("stripe:stripe:cap:") {
        return (!s.is_empty()).then_some(s);
    }
    if let Some(s) = after_cid.strip_prefix("stripe:") {
        return (!s.is_empty()).then_some(s);
    }
    if let Some(s) = after_cid.strip_prefix("mollie:") {
        let base = s.strip_suffix(":capture").unwrap_or(s);
        return (!base.is_empty()).then_some(base);
    }
    None
}

impl StateraDb {
    /// Inspect a prior confirmed `capture` row matching any token of `reference` or `raw_ev_id`
    /// so refunds without metadata mirror the exact original GL/VAT accounts (`ar`, `rev0`, or `rev19+vat19`).
    pub(super) fn lookup_original_capture_kind(
        &self,
        company_id: CompanyId,
        raw_ev_id: &str,
        reference: &str,
        ca: &ChartAccounts,
    ) -> Result<Option<CaptureAccountKind>, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mut tokens: Vec<&str> = reference
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if let Some((base, _)) = raw_ev_id.split_once(":refund") {
            let b = base.trim();
            if !b.is_empty() && !tokens.contains(&b) {
                tokens.push(b);
            }
        }
        for tok in tokens {
            let k1 = format!("c{company_id}:stripe:stripe:cap:{tok}");
            let k2 = format!("c{company_id}:stripe:{tok}");
            let k3 = format!("c{company_id}:mollie:{tok}:capture");
            let k4 = format!("c{company_id}:mollie:{tok}");
            let cap: Option<(Option<i64>, String)> = self
                .conn_ref()
                .query_row(
                    "SELECT gl_move_id, reference FROM payment_webhook_events
                     WHERE company_id = ?1 AND event_kind = 'capture'
                       AND (external_event_id IN (?2, ?3, ?4, ?5) OR reference = ?6)
                     ORDER BY id DESC LIMIT 1",
                    params![cid_i, k1, k2, k3, k4, tok],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((move_i, cap_ref)) = cap else {
                continue;
            };
            if cap_ref.starts_with("NOSHOW-") {
                return Ok(Some(CaptureAccountKind::Rev0));
            }
            // If this PSP capture was reclassified as a tax-free § 280 BGB no-show compensation, refund must reverse rev0 (not 19% VAT).
            let reclassified_noshow: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM reservation_guarantees
                 WHERE company_id = ?1 AND status = 'captured' AND gl_move_id IS NOT NULL
                   AND (gl_move_id = ?2 OR payment_method_ref IN (?3, ?4))",
                params![cid_i, move_i.unwrap_or(-1), tok, cap_ref],
                |r| r.get(0),
            )?;
            if reclassified_noshow > 0 {
                return Ok(Some(CaptureAccountKind::Rev0));
            }
            if cap_ref.starts_with("DIR-") {
                return Ok(Some(CaptureAccountKind::Ar));
            }
            if let Some(mid) = move_i {
                let mut stmt = self.conn_ref().prepare(
                    "SELECT account_id FROM journal_lines WHERE move_id = ?1 AND credit_minor > 0",
                )?;
                let accts: Vec<u64> = stmt
                    .query_map(params![mid], |r| r.get::<_, i64>(0))?
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .filter_map(|v| u64::try_from(v).ok())
                    .collect();
                if accts.contains(&ca.output_vat19) {
                    return Ok(Some(CaptureAccountKind::Vat19));
                }
                if accts.contains(&ca.ar) {
                    return Ok(Some(CaptureAccountKind::Ar));
                }
                if accts.contains(&ca.rev0) {
                    return Ok(Some(CaptureAccountKind::Rev0));
                }
            }
        }
        Ok(None)
    }

    pub fn stripe_booked_refund_sum_for_charge(
        &self,
        company_id: CompanyId,
        charge_id: &str,
    ) -> Result<u64, StoreError> {
        let ch = charge_id.trim();
        let ref_pipe = format!("{ch}|%");
        let like_pat = format!("c{company_id}:stripe:stripe:ref:{ch}:%");
        let like_vref = format!("c{company_id}:stripe:stripe:vref:{ch}:%");
        let total: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
             WHERE company_id = ?1 AND provider = 'stripe' AND event_kind = 'refund'
               AND (reference = ?2 OR reference LIKE ?3 OR external_event_id LIKE ?4 OR external_event_id LIKE ?5)",
            params![to_i64(company_id)?, ch, ref_pipe, like_pat, like_vref],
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
            let seen: Option<Option<i64>> = db
                .conn_ref()
                .query_row(
                    "SELECT gl_move_id FROM payment_webhook_events WHERE company_id = ?1 AND external_event_id = ?2",
                    params![to_i64(req.company_id)?, ev_key],
                    |r| r.get(0),
                )
                .optional()?;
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

    pub fn mollie_booked_refund_sum(
        &self,
        company_id: CompanyId,
        payment_id: &str,
    ) -> Result<u64, StoreError> {
        let trimmed = payment_id.trim();
        let like_pat = format!("c{company_id}:mollie:{trimmed}:refund%");
        let total: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
             WHERE company_id = ?1 AND provider = 'mollie' AND event_kind = 'refund'
               AND external_event_id LIKE ?2",
            params![to_i64(company_id)?, like_pat],
            |r| r.get(0),
        )?;
        to_u64(total.max(0))
    }

    /// Reconcile a Mollie JSON webhook that carries an explicit `refund_id` against any prior
    /// bare cumulative form-webhook refunds (`{payment_id}:refund:bare:{cum}`) so mixing form + JSON
    /// webhooks never double-posts. Returns `Ok(0)` when already covered (recording `refund_covered`).
    pub fn mollie_reconcile_sub_refund_tx(
        &mut self,
        company_id: CompanyId,
        payment_id: &str,
        sub_ev_id: &str,
        gross_minor: u64,
        currency: &str,
        raw_payload: &[u8],
    ) -> Result<u64, StoreError> {
        let cid_i = to_i64(company_id)?;
        let ev_key = format!("c{company_id}:mollie:{sub_ev_id}");
        let seen: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM payment_webhook_events WHERE company_id = ?1 AND external_event_id = ?2",
                params![cid_i, ev_key],
                |r| r.get(0),
            )
            .optional()?;
        if seen.is_some() {
            return Ok(0);
        }
        let like_bare = format!("c{company_id}:mollie:{payment_id}:refund:bare:%");
        let bare_sum: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
             WHERE company_id = ?1 AND provider = 'mollie' AND event_kind = 'refund'
               AND external_event_id LIKE ?2",
            params![cid_i, like_bare],
            |r| r.get(0),
        )?;
        let covered_sum: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
             WHERE company_id = ?1 AND provider = 'mollie' AND event_kind = 'refund_covered'
               AND reference = ?2",
            params![cid_i, payment_id],
            |r| r.get(0),
        )?;
        let rem_bare = to_u64(bare_sum.max(0))?.saturating_sub(to_u64(covered_sum.max(0))?);
        let covered = rem_bare.min(gross_minor);
        let net = gross_minor.saturating_sub(covered);
        let now = Utc::now().to_rfc3339();
        let raw_sha3 = sha3_256_hex(raw_payload);
        if net == 0 {
            self.conn_ref().execute(
                "INSERT INTO payment_webhook_events
                 (company_id, provider, external_event_id, event_kind, order_id, reference,
                  gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                 VALUES (?1, 'mollie', ?2, 'refund_covered', NULL, ?3, ?4, 0, ?5, NULL, ?6, ?7)",
                params![cid_i, ev_key, payment_id, to_i64(covered)?, currency, raw_sha3, now],
            )?;
            return Ok(0);
        }
        if covered > 0 {
            self.conn_ref().execute(
                "INSERT OR IGNORE INTO payment_webhook_events
                 (company_id, provider, external_event_id, event_kind, order_id, reference,
                  gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                 VALUES (?1, 'mollie', ?2, 'refund_covered', NULL, ?3, ?4, 0, ?5, NULL, ?6, ?7)",
                params![cid_i, format!("{ev_key}:covered"), payment_id, to_i64(covered)?, currency, raw_sha3, now],
            )?;
        }
        Ok(net)
    }

    /// Verify an exact, unused, non-refunded, non-disputed, webhook-confirmed PSP `capture` event
    /// covering `min_gross_minor` (and never a `direct_order` / AR capture).
    /// Must be called inside the atomic write transaction that consumes the capture to eliminate TOCTOU races.
    pub fn verify_confirmed_psp_capture(
        &self,
        company_id: CompanyId,
        psp_ref: &str,
        min_gross_minor: u64,
        reservation_id: Option<u64>,
    ) -> Result<Option<(String, Option<u64>)>, StoreError> {
        let trimmed = psp_ref.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let cid_i = to_i64(company_id)?;
        let min_i = to_i64(min_gross_minor)?;
        let k_stripe = format!("c{company_id}:stripe:{trimmed}");
        let k_stripe_cap = format!("c{company_id}:stripe:stripe:cap:{trimmed}");
        let k_mollie = format!("c{company_id}:mollie:{trimmed}");
        let k_mollie_cap = format!("c{company_id}:mollie:{trimmed}:capture");
        let row: Option<(String, Option<i64>, String)> = self
            .conn_ref()
            .query_row(
                "SELECT external_event_id, gl_move_id, reference
                 FROM payment_webhook_events
                 WHERE company_id = ?1 AND event_kind = 'capture' AND order_id IS NULL AND gross_minor >= ?2
                   AND reference NOT LIKE 'DIR-%' AND reference NOT LIKE 'GUT-%'
                   AND (external_event_id IN (?3, ?4, ?5, ?6, ?7) OR reference = ?3)
                 ORDER BY id DESC LIMIT 1",
                params![cid_i, min_i, trimmed, k_stripe, k_stripe_cap, k_mollie, k_mollie_cap],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((ext_id, move_i, ref_val)) = row else {
            return Ok(None);
        };
        if let Some(res_id) = reservation_id
            && ref_val.starts_with("NOSHOW-RES-")
            && ref_val != format!("NOSHOW-RES-{res_id}")
        {
            return Ok(None);
        }
        // Reject direct_order / AR settlement or gift voucher liability captures — they are not no-show guarantees.
        if let Some(mid) = move_i {
            let ca = self.chart_accounts(company_id)?;
            let non_noshow_credits: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM journal_lines WHERE move_id = ?1 AND account_id IN (?2, ?3) AND credit_minor > 0",
                params![mid, to_i64(ca.ar)?, to_i64(ca.voucher_liability)?],
                |r| r.get(0),
            )?;
            if non_noshow_credits > 0 {
                return Ok(None);
            }
        }
        // Reject captures that were subsequently refunded or disputed across ALL linked identifiers
        // (caller `psp_ref`, capture `reference`, AND underlying Stripe `pi_*`/Mollie `tr_*` in `ext_id`).
        let mut check_tokens: Vec<&str> = vec![trimmed];
        if !ref_val.is_empty() && !check_tokens.contains(&ref_val.as_str()) {
            check_tokens.push(ref_val.as_str());
        }
        if let Some(core_id) = extract_psp_core_id(&ext_id)
            && !check_tokens.contains(&core_id)
        {
            check_tokens.push(core_id);
        }
        for tok in check_tokens {
            let reversed: i64 = self.conn_ref().query_row(
                "SELECT COUNT(*) FROM payment_webhook_events
                 WHERE company_id = ?1 AND event_kind IN ('refund', 'dispute')
                   AND (reference = ?2 OR reference LIKE ?3 OR reference LIKE ?4
                        OR external_event_id LIKE ?5 OR external_event_id LIKE ?6)",
                params![
                    cid_i,
                    tok,
                    format!("%|{tok}"),
                    format!("{tok}|%"),
                    format!("%:{tok}:%"),
                    format!("%:{tok}"),
                ],
                |r| r.get(0),
            )?;
            if reversed > 0 {
                return Ok(None);
            }
        }
        let move_u = move_i.and_then(|v| u64::try_from(v).ok());
        let already_claimed: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM reservation_guarantees
             WHERE company_id = ?1 AND status = 'captured'
               AND ((?2 IS NOT NULL AND gl_move_id = ?2) OR payment_method_ref = ?3)",
            params![cid_i, move_i, ext_id],
            |r| r.get(0),
        )?;
        if already_claimed > 0 {
            return Ok(None);
        }
        Ok(Some((ext_id, move_u)))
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

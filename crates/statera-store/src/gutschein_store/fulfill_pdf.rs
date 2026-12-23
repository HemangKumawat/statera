//! Idempotent online Gutschein fulfillment, public balance lookup, and branded QR PDF rendering.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::gutschein_revenue::{
    CheckoutFulfillDecision, bgb_three_year_expiry_iso, eval_checkout_fulfill,
};
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::{BrandedGutscheinPdfSpec, render_branded_gutschein_pdf};
use crate::slice2::current_period_id;
use crate::transports::NewOutboxJob;

use super::{PublicVoucherBalanceView, VoucherOrderRow};

/// Optional PSP webhook capture metadata persisted alongside voucher fulfillment.
#[derive(Debug, Clone, Copy)]
pub struct VoucherCaptureMeta<'a> {
    pub provider: statera_core::transports::PaymentProvider,
    pub external_event_id: &'a str,
    pub stripe_payment_intent_id: Option<&'a str>,
    pub stripe_charge_id: Option<&'a str>,
    pub fee_minor: u64,
    pub raw_payload: &'a [u8],
}

impl StateraDb {
    pub fn fulfill_voucher_order_paid(
        &mut self, company_id: CompanyId, order_ref: &str, payment_confirmed: bool,
    ) -> Result<(VoucherOrderRow, CheckoutFulfillDecision), StoreError> {
        self.fulfill_voucher_order_paid_inner(company_id, order_ref, payment_confirmed, None, "EUR", false, None)
    }

    pub fn fulfill_voucher_order_paid_checked(
        &mut self, company_id: CompanyId, order_ref: &str, payment_confirmed: bool,
        paid_minor_opt: Option<u64>, currency: &str,
    ) -> Result<(VoucherOrderRow, CheckoutFulfillDecision), StoreError> {
        self.fulfill_voucher_order_paid_inner(company_id, order_ref, payment_confirmed, paid_minor_opt, currency, true, None)
    }

    pub fn fulfill_voucher_order_paid_webhook(
        &mut self, company_id: CompanyId, order_ref: &str,
        paid_minor_opt: Option<u64>, currency: &str, meta: VoucherCaptureMeta<'_>,
    ) -> Result<(VoucherOrderRow, CheckoutFulfillDecision), StoreError> {
        self.fulfill_voucher_order_paid_inner(company_id, order_ref, true, paid_minor_opt, currency, true, Some(meta))
    }

    #[expect(clippy::too_many_arguments, reason = "internal fulfillment path with optional PSP webhook capture metadata")]
    fn fulfill_voucher_order_paid_inner(
        &mut self, company_id: CompanyId, order_ref: &str, payment_confirmed: bool,
        paid_minor_opt: Option<u64>, currency: &str, require_paid_amount: bool, meta: Option<VoucherCaptureMeta<'_>>,
    ) -> Result<(VoucherOrderRow, CheckoutFulfillDecision), StoreError> {
        if !currency.trim().eq_ignore_ascii_case("EUR") {
            return Err(StoreError::Integrity(format!("voucher payment currency '{}' rejected (EUR required)", currency.trim())));
        }
        self.run_atomic_tx("fulfill_voucher_order_paid", |db| {
            let existing = db.get_voucher_order_by_ref(order_ref)?
                .ok_or_else(|| StoreError::NotFound(format!("voucher order {order_ref}")))?;
            if existing.company_id != company_id {
                return Err(StoreError::Forbidden(format!("cross-tenant voucher fulfillment denied for order {order_ref}")));
            }
            if require_paid_amount {
                let paid = paid_minor_opt.ok_or_else(|| StoreError::Integrity(format!("voucher payment webhook missing verified amount for order {order_ref}")))?;
                if paid < existing.amount_minor {
                    return Err(StoreError::Conflict(format!("voucher payment {paid} minor is below order amount {}", existing.amount_minor)));
                }
            } else if let Some(paid) = paid_minor_opt && paid < existing.amount_minor {
                return Err(StoreError::Conflict(format!("voucher payment {paid} minor is below order amount {}", existing.amount_minor)));
            }
            if let Some(m) = meta {
                let pi = m.stripe_payment_intent_id.map_or("", str::trim);
                let ch = m.stripe_charge_id.map_or("", str::trim);
                if !pi.is_empty() || !ch.is_empty() {
                    db.conn_ref().execute(
                        "UPDATE voucher_orders
                         SET stripe_payment_intent_id = COALESCE(NULLIF(?1, ''), stripe_payment_intent_id),
                             stripe_charge_id = COALESCE(NULLIF(?2, ''), stripe_charge_id)
                         WHERE order_ref = ?3 AND company_id = ?4",
                        params![pi, ch, existing.order_ref, to_i64(company_id)?],
                    )?;
                }
            }
            let already = existing.payment_status == "paid" && !existing.voucher_code.is_empty();
            let dec = eval_checkout_fulfill(payment_confirmed, already, existing.amount_minor);
            if dec != CheckoutFulfillDecision::FulfillAndIssue {
                return Ok((existing, dec));
            }
            // Under § 3 Abs. 14/15 UStG, mixed 7% food + 19% drink experience menus are Mehrzweckgutscheine
            // (taxed at actual redemption mix); only explicit single-rate vouchers are Einzweckgutscheine.
            let (v_kind, v_vat) = if existing.voucher_kind.eq_ignore_ascii_case("single_purpose_7") {
                ("single_purpose", 700_u64)
            } else if existing.voucher_kind.eq_ignore_ascii_case("single_purpose") || existing.voucher_kind.eq_ignore_ascii_case("single_purpose_19") {
                ("single_purpose", 1900_u64)
            } else {
                ("multi_purpose", 0_u64)
            };
            let fee_minor = meta.map_or(0, |m| m.fee_minor);
            let code = format!("GUT-{}", random_token_hex(16)?.to_ascii_uppercase());
            let period_id = current_period_id();
            let issued = db.issue_gift_voucher_typed(
                existing.company_id, period_id, &code, &existing.recipient_name,
                existing.amount_minor, true, fee_minor, v_kind, v_vat,
            )?;
            let is_sp = issued.voucher_kind == "single_purpose";
            let target_email = if existing.recipient_email.contains('@') { existing.recipient_email.clone() } else { existing.buyer_email.clone() };
            let pdf_path = format!("/api/v3/public/gutschein/{}/voucher.pdf", issued.code);
            let comp_name = db.company_name(existing.company_id).unwrap_or_else(|_| "Statera".to_owned());
            let issued_date = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
            let pdf_bytes = render_branded_gutschein_pdf(&BrandedGutscheinPdfSpec {
                company_name: &comp_name, venue_name: "", code: &issued.code, title: &existing.product_title,
                amount_minor: existing.amount_minor, remaining_minor: existing.amount_minor,
                recipient_name: &existing.recipient_name, buyer_name: &existing.buyer_name,
                greeting_message: &existing.greeting_message, issued_date: &issued_date,
                expires_on: &existing.expires_on, verify_url: &format!("/gutschein?code={}", issued.code),
                is_single_purpose: is_sp,
            });
            let pdf_b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &pdf_bytes);
            let subj = format!("Ihr Gutschein: {} ({})", existing.product_title, issued.code);
            let body_json = serde_json::json!({
                "body": format!(
                    "Herzlichen Glückwunsch, {}!\n\nGutschein: {}\nCode: {}\nWert: EUR {:.2}\nGültig bis: {} (§ 195/199 BGB)\nPDF zum Ausdrucken & QR-Code: {}\nGrußnachricht: {}\nWiderruf (§ 356a BGB): /widerruf",
                    existing.recipient_name, existing.product_title, issued.code,
                    f64::from(u32::try_from(existing.amount_minor).unwrap_or(0)) / 100.0,
                    existing.expires_on, pdf_path, existing.greeting_message,
                ),
                "send_at_date": existing.send_at_date,
                "attachments": [{ "filename": format!("gutschein-{}.pdf", issued.code), "content_type": "application/pdf", "base64": pdf_b64 }],
            }).to_string();
            let idem = format!("gutschein-fulfill:{}", existing.order_ref);
            let gut_thread = format!("gutschein:{}", existing.order_ref);
            let outbox = db.enqueue_outbox_job(&NewOutboxJob {
                company_id: existing.company_id, channel: "email", contact_id: None, thread_key: &gut_thread,
                destination: &target_email, subject: &subj, payload_json: &body_json, idempotency_key: &idem, max_attempts: 5,
            })?;
            let now = Utc::now().to_rfc3339();
            db.conn_ref().execute(
                "UPDATE voucher_orders SET payment_status = 'paid', voucher_code = ?1, gl_move_id = ?2, receipt_outbox_id = ?3, fulfilled_at = ?4 WHERE order_ref = ?5 AND company_id = ?6",
                params![issued.code, issued.issue_move_id.map(to_i64).transpose()?, to_i64(outbox.id)?, now, existing.order_ref, to_i64(company_id)?],
            )?;
            if let Some(m) = meta {
                let ev_key = format!("c{company_id}:{}:{}", m.provider.as_str(), m.external_event_id.trim());
                let raw_sha3 = statera_pqc::sha3_256_hex(m.raw_payload);
                db.conn_ref().execute(
                    "INSERT OR IGNORE INTO payment_webhook_events
                     (company_id, provider, external_event_id, event_kind, order_id, reference, gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                     VALUES (?1, ?2, ?3, 'capture', NULL, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        to_i64(company_id)?, m.provider.as_str(), ev_key, existing.order_ref,
                        to_i64(existing.amount_minor)?, to_i64(fee_minor)?, currency.to_ascii_uppercase(),
                        issued.issue_move_id.map(to_i64).transpose()?, raw_sha3, now
                    ],
                )?;
            }
            let updated = db.get_voucher_order_by_ref(&existing.order_ref)?
                .ok_or_else(|| StoreError::NotFound("fulfilled voucher order".to_owned()))?;
            Ok((updated, CheckoutFulfillDecision::FulfillAndIssue))
        })
    }

    /// Public safe voucher balance check (zero buyer/recipient PII leaked).
    pub fn lookup_public_voucher_balance(
        &self,
        company_id: CompanyId,
        code: &str,
    ) -> Result<Option<PublicVoucherBalanceView>, StoreError> {
        let clean = code.trim().to_ascii_uppercase();
        let row: Option<(i64, i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT initial_minor, balance_minor, created_at
                 FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                params![to_i64(company_id)?, clean],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((init_i, bal_i, created_at)) = row else {
            return Ok(None);
        };
        let meta: Option<(String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT product_title, expires_on FROM voucher_orders WHERE company_id = ?1 AND voucher_code = ?2 LIMIT 1",
                params![to_i64(company_id)?, clean],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let berlin_created = crate::slice9::pos_floor::rfc3339_to_berlin_date(&created_at);
        let (title, expires_on) = meta.unwrap_or_else(|| {
            ("Wertgutschein".to_owned(), bgb_three_year_expiry_iso(&berlin_created))
        });
        let bal = to_u64(bal_i)?;
        Ok(Some(PublicVoucherBalanceView {
            code: clean.clone(),
            title,
            initial_minor: to_u64(init_i)?,
            balance_minor: bal,
            expires_on,
            active: bal > 0,
            pdf_url: format!("/api/v3/public/gutschein/{clean}/voucher.pdf"),
        }))
    }

    /// Render a branded vector-QR printable PDF for any issued voucher code.
    pub fn render_voucher_pdf_by_code(
        &self,
        company_id: CompanyId,
        code: &str,
        base_url: &str,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let clean = code.trim().to_ascii_uppercase();
        let row: Option<(String, i64, i64, String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT recipient_name, initial_minor, balance_minor, created_at, COALESCE(voucher_kind, 'multi_purpose')
                 FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                params![to_i64(company_id)?, clean],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((recipient, init_i, bal_i, created_at, v_kind)) = row else {
            return Ok(None);
        };
        let comp = self.company_name(company_id).unwrap_or_else(|_| "Statera".to_owned());
        let ord: Option<(String, String, String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT product_title, buyer_name, greeting_message, expires_on
                 FROM voucher_orders WHERE company_id = ?1 AND voucher_code = ?2 LIMIT 1",
                params![to_i64(company_id)?, clean],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let berlin_created = crate::slice9::pos_floor::rfc3339_to_berlin_date(&created_at);
        let (title, buyer, greeting, expires_on) = ord.unwrap_or_else(|| {
            ("Wertgutschein".to_owned(), String::new(), String::new(), bgb_three_year_expiry_iso(&berlin_created))
        });
        let issued_date = if berlin_created.len() >= 10 { berlin_created.as_str() } else { "2026-12-18" };
        let verify_url = format!("{}/gutschein?code={clean}", base_url.trim_end_matches('/'));
        Ok(Some(render_branded_gutschein_pdf(&BrandedGutscheinPdfSpec {
            company_name: &comp, venue_name: "", code: &clean, title: &title,
            amount_minor: to_u64(init_i)?, remaining_minor: to_u64(bal_i)?,
            recipient_name: &recipient, buyer_name: &buyer, greeting_message: &greeting,
            issued_date, expires_on: &expires_on, verify_url: &verify_url,
            is_single_purpose: v_kind == "single_purpose",
        })))
    }
}

/// Typed request for [`StateraDb::refund_voucher_order_atomic`].
#[derive(Debug, Clone, Copy)]
pub struct VoucherRefundReq<'a> {
    pub company_id: CompanyId,
    pub provider: statera_core::transports::PaymentProvider,
    pub external_event_id: &'a str,
    pub order_ref: &'a str,
    pub refund_minor: u64,
    pub currency: &'a str,
    pub raw_payload: &'a [u8],
    pub stripe_re_cover: bool,
}

impl StateraDb {
    /// Atomically book a Stripe/Mollie refund for a 0%-VAT Mehrzweckgutschein voucher order:
    /// deduplicates via `payment_webhook_events` (including bare `charge.refunded` -> `re_*` overlap
    /// coverage), verifies `payment_status == 'paid'` and `refund_minor <= unredeemed balance`,
    /// debits `ca.voucher_liability` (`1718`/`3272`), credits `ca.bank_clearing`, reduces
    /// `gift_vouchers.balance_minor`, and marks `voucher_orders.payment_status = 'refunded'` at 0.
    pub fn refund_voucher_order_atomic(
        &mut self,
        req: &VoucherRefundReq<'_>,
    ) -> Result<crate::transports::PaymentWebhookOutcome, StoreError> {
        use statera_core::ledger::{JournalLine, JournalMove, MoveState};
        use statera_core::transports::{PaymentProvider, PaymentWebhookDecision};
        let VoucherRefundReq {
            company_id,
            provider,
            external_event_id,
            order_ref,
            refund_minor,
            currency,
            raw_payload,
            stripe_re_cover,
        } = *req;
        if !currency.trim().eq_ignore_ascii_case("EUR") {
            return Err(StoreError::Integrity(format!(
                "non-EUR voucher refund currency '{}' rejected",
                currency.trim()
            )));
        }
        let ev_key = format!("c{company_id}:{}:{}", provider.as_str(), external_event_id.trim());
        if refund_minor == 0 {
            return Ok(crate::transports::PaymentWebhookOutcome {
                decision: PaymentWebhookDecision::RejectedInvalidAmount,
                gl_move_id: None,
                event_id: ev_key,
            });
        }
        self.run_atomic_tx("refund_voucher_order", |db| {
            let cid_i = to_i64(company_id)?;
            let existing_move: Option<Option<i64>> = db
                .conn_ref()
                .query_row(
                    "SELECT gl_move_id FROM payment_webhook_events WHERE company_id = ?1 AND external_event_id = ?2",
                    params![cid_i, ev_key],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(mid) = existing_move {
                return Ok(crate::transports::PaymentWebhookOutcome {
                    decision: PaymentWebhookDecision::DuplicateNoop,
                    gl_move_id: mid.and_then(|v| u64::try_from(v).ok()),
                    event_id: ev_key,
                });
            }
            let now = Utc::now().to_rfc3339();
            let raw_sha3 = statera_pqc::sha3_256_hex(raw_payload);
            let mut eff_refund = refund_minor;
            if stripe_re_cover && provider == PaymentProvider::Stripe {
                let like_bare = format!("c{company_id}:stripe:stripe:vref:%");
                let bare_sum: i64 = db.conn_ref().query_row(
                    "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
                     WHERE company_id = ?1 AND provider = 'stripe' AND event_kind = 'refund'
                       AND reference = ?2 AND external_event_id LIKE ?3",
                    params![cid_i, order_ref, like_bare],
                    |r| r.get(0),
                )?;
                let covered_sum: i64 = db.conn_ref().query_row(
                    "SELECT COALESCE(SUM(gross_minor), 0) FROM payment_webhook_events
                     WHERE company_id = ?1 AND provider = 'stripe' AND event_kind = 'refund_covered'
                       AND reference = ?2",
                    params![cid_i, order_ref],
                    |r| r.get(0),
                )?;
                let rem_bare = to_u64(bare_sum.max(0))?.saturating_sub(to_u64(covered_sum.max(0))?);
                let covered = rem_bare.min(refund_minor);
                eff_refund = refund_minor.saturating_sub(covered);
                if eff_refund == 0 {
                    db.conn_ref().execute(
                        "INSERT INTO payment_webhook_events
                         (company_id, provider, external_event_id, event_kind, order_id, reference,
                          gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                         VALUES (?1, 'stripe', ?2, 'refund_covered', NULL, ?3, ?4, 0, ?5, NULL, ?6, ?7)",
                        params![cid_i, ev_key, order_ref, to_i64(covered)?, currency.to_ascii_uppercase(), raw_sha3, now],
                    )?;
                    return Ok(crate::transports::PaymentWebhookOutcome {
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
                         VALUES (?1, 'stripe', ?2, 'refund_covered', NULL, ?3, ?4, 0, ?5, NULL, ?6, ?7)",
                        params![cid_i, format!("{ev_key}:covered"), order_ref, to_i64(covered)?, currency.to_ascii_uppercase(), raw_sha3, now],
                    )?;
                }
            }
            let ord = db
                .get_voucher_order_by_ref(order_ref)?
                .ok_or_else(|| StoreError::NotFound(format!("voucher order {order_ref}")))?;
            if ord.company_id != company_id {
                return Err(StoreError::Forbidden(format!(
                    "cross-tenant voucher refund denied for order {order_ref}"
                )));
            }
            if ord.payment_status != "paid" || ord.voucher_code.is_empty() {
                return Err(StoreError::Conflict(format!(
                    "voucher order {order_ref} is in state '{}' and cannot be refunded",
                    ord.payment_status
                )));
            }
            let (cur_bal, v_kind, v_vat_i): (i64, String, i64) = db
                .conn_ref()
                .query_row(
                    "SELECT balance_minor, COALESCE(voucher_kind, 'multi_purpose'), COALESCE(vat_rate_bps, 0) FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                    params![cid_i, ord.voucher_code],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or_else(|| StoreError::NotFound(format!("voucher {}", ord.voucher_code)))?;
            let cur_bal_u = u64::try_from(cur_bal.max(0)).unwrap_or(0);
            if eff_refund > cur_bal_u {
                return Err(StoreError::Conflict(format!(
                    "voucher refund {eff_refund} exceeds unredeemed balance {cur_bal_u} — redeemed POS revenue/VAT must be reversed separately"
                )));
            }
            let ca = db.chart_accounts(company_id)?;
            let period_id = current_period_id();
            let v_bps = u64::try_from(v_vat_i.max(0)).unwrap_or(0);
            let new_bal = cur_bal_u.saturating_sub(eff_refund);
            let mut lines = Vec::new();
            if v_kind == "single_purpose" && v_bps > 0 {
                // Telescoping net_of(cur_bal) - net_of(new_bal) guarantees zero cent drift across partial refunds.
                let div = 10_000_u128 + u128::from(v_bps);
                let net_of = |g: u64| -> Result<u64, StoreError> {
                    u64::try_from((u128::from(g) * 10_000 + div / 2) / div).map_err(|_| StoreError::IntConv)
                };
                let net = net_of(cur_bal_u)?.saturating_sub(net_of(new_bal)?);
                let vat = eff_refund.saturating_sub(net);
                lines.push(JournalLine { company_id, account_id: ca.voucher_liability, debit: net, credit: 0, label: format!("Einzweckgutschein refund net {order_ref} (§ 17 UStG)") });
                if vat > 0 {
                    let v_acc = if v_bps == 700 { ca.output_vat7 } else { ca.output_vat19 };
                    lines.push(JournalLine { company_id, account_id: v_acc, debit: vat, credit: 0, label: format!("Einzweckgutschein VAT refund {order_ref} (§ 17 UStG)") });
                }
            } else {
                lines.push(JournalLine { company_id, account_id: ca.voucher_liability, debit: eff_refund, credit: 0, label: format!("Mehrzweckgutschein refund {order_ref} (0% USt)") });
            }
            lines.push(JournalLine { company_id, account_id: ca.bank_clearing, debit: 0, credit: eff_refund, label: format!("{} voucher refund payout {order_ref}", provider.as_str()) });
            let draft = JournalMove { id: 0, company_id, period_id, state: MoveState::Draft, reference: format!("VOUCHER-REFUND-{order_ref}"), lines };
            let post_res = db.post_journal_move(&format!("voucher-refund:{ev_key}"), &draft)?;
            db.conn_ref().execute(
                "UPDATE gift_vouchers SET balance_minor = ?1 WHERE company_id = ?2 AND code = ?3",
                params![to_i64(new_bal)?, cid_i, ord.voucher_code],
            )?;
            if new_bal == 0 {
                db.conn_ref().execute(
                    "UPDATE voucher_orders SET payment_status = 'refunded' WHERE company_id = ?1 AND order_ref = ?2",
                    params![cid_i, order_ref],
                )?;
            }
            db.conn_ref().execute(
                "INSERT INTO payment_webhook_events
                 (company_id, provider, external_event_id, event_kind, order_id, reference,
                  gross_minor, fee_minor, currency, gl_move_id, raw_sha3_hex, processed_at)
                 VALUES (?1, ?2, ?3, 'refund', NULL, ?4, ?5, 0, ?6, ?7, ?8, ?9)",
                params![
                    cid_i, provider.as_str(), ev_key, order_ref, to_i64(eff_refund)?,
                    currency.to_ascii_uppercase(), post_res.move_id.map(to_i64).transpose()?, raw_sha3, now
                ],
            )?;
            Ok(crate::transports::PaymentWebhookOutcome {
                decision: PaymentWebhookDecision::Posted,
                gl_move_id: post_res.move_id,
                event_id: ev_key,
            })
        })
    }
}

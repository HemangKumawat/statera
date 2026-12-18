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

impl StateraDb {
    pub fn fulfill_voucher_order_paid(
        &mut self,
        order_ref: &str,
        payment_confirmed: bool,
    ) -> Result<(VoucherOrderRow, CheckoutFulfillDecision), StoreError> {
        let existing = self
            .get_voucher_order_by_ref(order_ref)?
            .ok_or_else(|| StoreError::NotFound(format!("voucher order {order_ref}")))?;
        let already = existing.payment_status == "paid" && !existing.voucher_code.is_empty();
        let dec = eval_checkout_fulfill(payment_confirmed, already, existing.amount_minor);
        if dec != CheckoutFulfillDecision::FulfillAndIssue {
            return Ok((existing, dec));
        }
        let code = format!("GUT-{}", random_token_hex(4)?.to_ascii_uppercase());
        let period_id = current_period_id();
        let issued = self.issue_gift_voucher(
            existing.company_id,
            period_id,
            &code,
            &existing.recipient_name,
            existing.amount_minor,
        )?;
        let target_email = if existing.recipient_email.contains('@') {
            existing.recipient_email.clone()
        } else {
            existing.buyer_email.clone()
        };
        let pdf_path = format!("/api/v3/public/gutschein/{}/voucher.pdf", issued.code);
        let subj = format!("Ihr Gutschein: {} ({})", existing.product_title, issued.code);
        let body_json = serde_json::json!({
            "body": format!(
                "Herzlichen Glückwunsch, {}!\n\n\
                 Gutschein: {}\n\
                 Code: {}\n\
                 Wert: EUR {:.2}\n\
                 Gültig bis: {} (§ 195/199 BGB)\n\
                 PDF zum Ausdrucken & QR-Code: {}\n\
                 Grußnachricht: {}\n\
                 Widerruf (§ 356a BGB): /widerruf",
                existing.recipient_name,
                existing.product_title,
                issued.code,
                f64::from(u32::try_from(existing.amount_minor).unwrap_or(0)) / 100.0,
                existing.expires_on,
                pdf_path,
                existing.greeting_message,
            ),
            "send_at_date": existing.send_at_date,
        })
        .to_string();
        let idem = format!("gutschein-fulfill:{}", existing.order_ref);
        let outbox = self.enqueue_outbox_job(&NewOutboxJob {
            company_id: existing.company_id,
            channel: "email",
            contact_id: None,
            thread_key: &existing.order_ref,
            destination: &target_email,
            subject: &subj,
            payload_json: &body_json,
            idempotency_key: &idem,
            max_attempts: 5,
        })?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE voucher_orders
             SET payment_status = 'paid', voucher_code = ?1, gl_move_id = ?2,
                 receipt_outbox_id = ?3, fulfilled_at = ?4
             WHERE order_ref = ?5",
            params![
                issued.code,
                issued.issue_move_id.map(to_i64).transpose()?,
                to_i64(outbox.id)?,
                now,
                existing.order_ref
            ],
        )?;
        let updated = self
            .get_voucher_order_by_ref(&existing.order_ref)?
            .ok_or_else(|| StoreError::NotFound("fulfilled voucher order".to_owned()))?;
        Ok((updated, CheckoutFulfillDecision::FulfillAndIssue))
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
        let (title, expires_on) = meta.unwrap_or_else(|| {
            ("Wertgutschein".to_owned(), bgb_three_year_expiry_iso(&created_at))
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
        let row: Option<(String, i64, i64, String)> = self
            .conn_ref()
            .query_row(
                "SELECT recipient_name, initial_minor, balance_minor, created_at
                 FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                params![to_i64(company_id)?, clean],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((recipient, init_i, bal_i, created_at)) = row else {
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
        let (title, buyer, greeting, expires_on) = ord.unwrap_or_else(|| {
            (
                "Wertgutschein".to_owned(),
                String::new(),
                String::new(),
                bgb_three_year_expiry_iso(&created_at),
            )
        });
        let issued_date = created_at.get(..10).unwrap_or("2026-12-18");
        let verify_url = format!("{}/gutschein?code={clean}", base_url.trim_end_matches('/'));
        Ok(Some(render_branded_gutschein_pdf(&BrandedGutscheinPdfSpec {
            company_name: &comp,
            venue_name: "",
            code: &clean,
            title: &title,
            amount_minor: to_u64(init_i)?,
            remaining_minor: to_u64(bal_i)?,
            recipient_name: &recipient,
            buyer_name: &buyer,
            greeting_message: &greeting,
            issued_date,
            expires_on: &expires_on,
            verify_url: &verify_url,
        })))
    }
}

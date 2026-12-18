//! Outbound Stripe & Mollie Checkout Session / `SetupIntent` Client (`TLS 1.3 + X25519MLKEM768`).
//!
//! Completes Statera's payment loop alongside existing inbound webhooks (`POST /webhooks/stripe`
//! and `POST /webhooks/mollie`):
//! - Stripe Checkout Session (`mode=payment` for Online Gutschein & Prepaid `/order`,
//!   `mode=setup` for Zenchef No-Show Card Guarantee `SetupIntent`)
//! - Mollie Payments API (`sequenceType=oneoff` or `first` for card/SEPA mandate)
//! - Zero-friction `DevSandbox` fallback when no live PSP API key is configured.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_pqc::random_token_hex;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use crate::egress::{EgressPolicy, pqc_client_for_url};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutMode {
    OneOffPayment,
    CardGuaranteeSetup,
}

#[derive(Debug, Clone)]
pub struct OutboundCheckoutRequest<'a> {
    pub company_id: u64,
    pub reference: &'a str,
    pub metadata_kind: &'a str, // "voucher_order" | "reservation_guarantee" | "direct_order"
    pub title: &'a str,
    pub amount_minor: u64,
    pub customer_email: &'a str,
    pub success_url: &'a str,
    pub cancel_url: &'a str,
    pub webhook_url: &'a str,
    pub mode: CheckoutMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboundCheckoutResult {
    pub provider: String, // "stripe" | "mollie" | "sandbox"
    pub session_id: String,
    pub checkout_url: String,
    pub live_psp: bool,
}

fn resolve_psp_api_key(
    db: &StateraDb,
    company_id: u64,
    provider: &str,
) -> Option<String> {
    let cfg = db.get_transport_config(company_id, provider).ok().flatten()?;
    if !cfg.active || !cfg.mode.eq_ignore_ascii_case("live") {
        return None;
    }
    let extra: Value = serde_json::from_str(&cfg.extra_json).unwrap_or_else(|_| json!({}));
    extra
        .get("api_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            (!cfg.username.trim().is_empty()
                && (cfg.username.starts_with("sk_")
                    || cfg.username.starts_with("rk_")
                    || cfg.username.starts_with("live_")
                    || cfg.username.starts_with("test_")))
            .then(|| cfg.username.trim().to_owned())
        })
}

/// Resolve active live Stripe/Mollie credentials synchronously from `StateraDb` so no DB handle
/// crosses an `.await` boundary.
pub fn select_psp_credentials(
    db: &StateraDb,
    company_id: u64,
    preferred_provider: Option<&str>,
) -> Option<(String, String)> {
    let pref = preferred_provider.unwrap_or("").trim().to_ascii_lowercase();
    let order: &[&str] = match pref.as_str() {
        "mollie" => &["mollie", "stripe"],
        _ => &["stripe", "mollie"],
    };
    for &prov in order {
        if let Some(api_key) = resolve_psp_api_key(db, company_id, prov) {
            return Some((prov.to_owned(), api_key));
        }
    }
    None
}

/// Create a live Stripe Checkout Session or Mollie Payment over PQC TLS 1.3 (`EgressPolicy::PublicHttps`),
/// or return a deterministic local `DevSandbox` checkout session when in sandbox mode without live keys.
pub async fn create_outbound_checkout(
    creds: Option<(&str, &str)>,
    fiscal_mode: FiscalMode,
    req: &OutboundCheckoutRequest<'_>,
) -> Result<OutboundCheckoutResult, String> {
    if let Some((prov, api_key)) = creds {
        match prov {
            "stripe" => return create_stripe_session(api_key, req).await,
            "mollie" => return create_mollie_payment(api_key, req).await,
            _ => {}
        }
    }

    if fiscal_mode == FiscalMode::DevSandbox {
        let tok = random_token_hex(6).unwrap_or_else(|_| "sandbox".to_owned());
        let session_id = format!("sbx_cs_{tok}");
        let url = match req.metadata_kind {
            "voucher_order" => format!("/gutschein?sandbox_pay={}", req.reference),
            "reservation_guarantee" => format!("/book?sandbox_guarantee={}", req.reference),
            _ => format!("/order?sandbox_pay={}", req.reference),
        };
        return Ok(OutboundCheckoutResult {
            provider: "sandbox".to_owned(),
            session_id,
            checkout_url: url,
            live_psp: false,
        });
    }

    Err(
        "No live Stripe or Mollie API key configured in Settings -> Transports (configure stripe/mollie live api_key)"
            .to_owned(),
    )
}

async fn create_stripe_session(
    api_key: &str,
    req: &OutboundCheckoutRequest<'_>,
) -> Result<OutboundCheckoutResult, String> {
    let url = "https://api.stripe.com/v1/checkout/sessions";
    let (client, parsed) =
        pqc_client_for_url(url, EgressPolicy::PublicHttps, Duration::from_secs(20)).await?;
    let mut form: Vec<(&str, String)> = vec![
        ("success_url", req.success_url.to_owned()),
        ("cancel_url", req.cancel_url.to_owned()),
        ("metadata[company_id]", req.company_id.to_string()),
        ("metadata[reference]", req.reference.to_owned()),
        ("metadata[kind]", req.metadata_kind.to_owned()),
    ];
    if req.customer_email.contains('@') {
        form.push(("customer_email", req.customer_email.to_owned()));
    }
    match req.mode {
        CheckoutMode::OneOffPayment => {
            form.push(("mode", "payment".to_owned()));
            form.push(("line_items[0][price_data][currency]", "eur".to_owned()));
            form.push(("line_items[0][price_data][unit_amount]", req.amount_minor.to_string()));
            form.push(("line_items[0][price_data][product_data][name]", req.title.to_owned()));
            form.push(("line_items[0][quantity]", "1".to_owned()));
        }
        CheckoutMode::CardGuaranteeSetup => {
            form.push(("mode", "setup".to_owned()));
            form.push(("currency", "eur".to_owned()));
            form.push(("payment_method_types[0]", "card".to_owned()));
            form.push(("metadata[authorized_minor]", req.amount_minor.to_string()));
        }
    }
    let resp = client
        .post(parsed)
        .bearer_auth(api_key)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Stripe API request failed: {e}"))?;
    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Stripe API response JSON error: {e}"))?;
    if !status.is_success() {
        let msg = body
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("Stripe checkout session error");
        return Err(format!("Stripe error ({status}): {msg}"));
    }
    let session_id = body
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "Stripe response missing id".to_owned())?
        .to_owned();
    let checkout_url = body
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| "Stripe response missing checkout url".to_owned())?
        .to_owned();
    Ok(OutboundCheckoutResult {
        provider: "stripe".to_owned(),
        session_id,
        checkout_url,
        live_psp: true,
    })
}

async fn create_mollie_payment(
    api_key: &str,
    req: &OutboundCheckoutRequest<'_>,
) -> Result<OutboundCheckoutResult, String> {
    let url = "https://api.mollie.com/v2/payments";
    let (client, parsed) =
        pqc_client_for_url(url, EgressPolicy::PublicHttps, Duration::from_secs(20)).await?;
    let amt_val = if req.mode == CheckoutMode::CardGuaranteeSetup {
        "0.01".to_owned()
    } else {
        format!("{}.{:02}", req.amount_minor / 100, req.amount_minor % 100)
    };
    let seq_type = if req.mode == CheckoutMode::CardGuaranteeSetup {
        "first"
    } else {
        "oneoff"
    };
    let mut payload = json!({
        "amount": { "currency": "EUR", "value": amt_val },
        "description": format!("{} ({})", req.title, req.reference),
        "redirectUrl": req.success_url,
        "cancelUrl": req.cancel_url,
        "sequenceType": seq_type,
        "metadata": {
            "company_id": req.company_id,
            "reference": req.reference,
            "kind": req.metadata_kind,
            "authorized_minor": req.amount_minor,
        }
    });
    if !req.webhook_url.trim().is_empty() && req.webhook_url.starts_with("https://") {
        payload["webhookUrl"] = Value::String(req.webhook_url.to_owned());
    }
    let resp = client
        .post(parsed)
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Mollie API request failed: {e}"))?;
    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Mollie API response JSON error: {e}"))?;
    if !status.is_success() {
        let msg = body
            .get("detail")
            .and_then(Value::as_str)
            .unwrap_or("Mollie payment creation error");
        return Err(format!("Mollie error ({status}): {msg}"));
    }
    let session_id = body
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "Mollie response missing id".to_owned())?
        .to_owned();
    let checkout_url = body
        .pointer("/_links/checkout/href")
        .and_then(Value::as_str)
        .ok_or_else(|| "Mollie response missing checkout href".to_owned())?
        .to_owned();
    Ok(OutboundCheckoutResult {
        provider: "mollie".to_owned(),
        session_id,
        checkout_url,
        live_psp: true,
    })
}

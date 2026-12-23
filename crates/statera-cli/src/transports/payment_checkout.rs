//! Outbound Stripe & Mollie Checkout Session / `SetupIntent` Client (`TLS 1.3 + X25519MLKEM768`).
//!
//! Completes Statera's payment loop alongside existing inbound webhooks (`POST /webhooks/stripe`
//! and `POST /webhooks/mollie`):
//! - Stripe Checkout Session (`mode=payment` for Online Gutschein & Prepaid `/order`,
//!   `mode=setup` for Hospitality No-Show Card Guarantee `SetupIntent`)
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

pub(crate) fn is_known_psp_api_key(provider: &str, s: &str) -> bool {
    match provider.trim().to_ascii_lowercase().as_str() {
        "stripe" => s.starts_with("sk_") || s.starts_with("rk_"),
        "mollie" => s.starts_with("live_") || s.starts_with("test_"),
        _ => false,
    }
}

pub(crate) fn resolve_psp_api_key(
    db: &StateraDb,
    company_id: u64,
    provider: &str,
) -> Result<Option<String>, statera_store::db::StoreError> {
    let is_webhook_secret = |s: &str| s.starts_with("whsec_");
    if let Some(cfg) = db.get_transport_config(company_id, provider)? {
        if !cfg.active || !cfg.mode.eq_ignore_ascii_case("live") {
            return Ok(None);
        }
        let rehydrated_extra = match db.default_vault_dir() {
            Some(vdir) => statera_store::vault_pq::rehydrate_config_json_secrets_from_vault(
                &vdir, company_id, &format!("transport:{}", provider.to_ascii_lowercase()), &cfg.extra_json,
            )?,
            None => cfg.extra_json.clone(),
        };
        let extra: Value = serde_json::from_str(&rehydrated_extra).unwrap_or_else(|_| json!({}));
        let from_extra = extra
            .get("api_key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !is_webhook_secret(s) && !statera_store::vault_pq::is_redacted_sentinel(s))
            .map(ToOwned::to_owned);
        if from_extra.is_some() {
            return Ok(from_extra);
        }
        let from_user = (!cfg.username.trim().is_empty() && is_known_psp_api_key(provider, cfg.username.trim()))
            .then(|| cfg.username.trim().to_owned());
        if from_user.is_some() {
            return Ok(from_user);
        }
        // Fallback to secret_ref ONLY when it is a recognized PSP API key (never a Stripe whsec_* or Mollie HMAC webhook secret).
        let from_sec_ref = if !cfg.secret_ref.trim().is_empty()
            && !statera_store::vault_pq::is_redacted_sentinel(&cfg.secret_ref)
        {
            let resolved = if cfg.secret_ref.trim().starts_with(super::mail_sync_svc::VAULT_REF_PREFIX) {
                let Some(vdir) = db.default_vault_dir() else {
                    return Err(statera_store::db::StoreError::Integrity(format!("vault directory unavailable for configured PSP '{provider}'")));
                };
                super::try_resolve_transport_secret(&vdir, company_id, provider, &cfg.secret_ref)?
                    .trim()
                    .to_owned()
            } else {
                cfg.secret_ref.trim().to_owned()
            };
            (!resolved.is_empty() && !is_webhook_secret(&resolved) && is_known_psp_api_key(provider, &resolved)).then_some(resolved)
        } else {
            None
        };
        // Explicit transport row exists: never silently fall through to a separate connector vault slot.
        return Ok(from_sec_ref);
    }
    // Unconfigured connector vault fallback requires explicit STATERA_LIVE_PAYMENTS=1|true opt-in (matching SMTP/OpenWA).
    let live_pay_opt_in = std::env::var("STATERA_LIVE_PAYMENTS")
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if !live_pay_opt_in {
        return Ok(None);
    }
    let slug = match provider {
        "stripe" => "pay-stripe",
        "mollie" => "pay-mollie",
        _ => return Ok(None),
    };
    let installed = db.list_service_connectors_status(company_id)?.into_iter()
        .any(|s| s.installed && s.has_secret && s.manifest.slug == slug);
    if !installed {
        return Ok(None);
    }
    let Some(vdir) = db.default_vault_dir() else {
        return Err(statera_store::db::StoreError::Integrity(format!("vault directory unavailable for configured PSP '{slug}'")));
    };
    let sec = statera_store::connectors_store::try_read_connector_secret_0600(&vdir, company_id, slug)?
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !is_webhook_secret(s) && is_known_psp_api_key(provider, s));
    if sec.is_none() {
        return Err(statera_store::db::StoreError::Integrity(format!("valid PSP API key missing for configured connector '{slug}'")));
    }
    Ok(sec)
}

/// Resolve active live Stripe/Mollie credentials synchronously from `StateraDb` so no DB handle
/// crosses an `.await` boundary.
pub fn select_psp_credentials(
    db: &StateraDb,
    company_id: u64,
    preferred_provider: Option<&str>,
) -> Result<Option<(String, String)>, statera_store::db::StoreError> {
    let pref = preferred_provider.unwrap_or("").trim().to_ascii_lowercase();
    if matches!(pref.as_str(), "stripe" | "mollie")
        && let Some(cfg) = db.get_transport_config(company_id, &pref)?
        && (!cfg.active || !cfg.mode.eq_ignore_ascii_case("live"))
    {
        // Preferred provider is explicitly disabled/non-live: fail closed instead of silently failing over.
        return Ok(None);
    }
    let order: &[&str] = match pref.as_str() {
        "mollie" => &["mollie", "stripe"],
        _ => &["stripe", "mollie"],
    };
    for &prov in order {
        if let Some(api_key) = resolve_psp_api_key(db, company_id, prov)? {
            return Ok(Some((prov.to_owned(), api_key)));
        }
    }
    Ok(None)
}

/// Create a live Stripe Checkout Session or Mollie Payment over PQC TLS 1.3 (`EgressPolicy::PublicHttps`),
/// or return a deterministic local `DevSandbox` checkout session when in sandbox mode.
pub async fn create_outbound_checkout(
    creds: Option<(&str, &str)>,
    fiscal_mode: FiscalMode,
    req: &OutboundCheckoutRequest<'_>,
) -> Result<OutboundCheckoutResult, String> {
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

    if let Some((prov, api_key)) = creds {
        match prov {
            "stripe" => return create_stripe_session(api_key, req).await,
            "mollie" => return create_mollie_payment(api_key, req).await,
            _ => {}
        }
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
            // Propagate metadata onto the underlying PaymentIntent so `payment_intent.succeeded`
            // knows this belongs to a voucher_order and never double-posts generic revenue.
            form.push(("payment_intent_data[metadata][company_id]", req.company_id.to_string()));
            form.push(("payment_intent_data[metadata][reference]", req.reference.to_owned()));
            form.push(("payment_intent_data[metadata][kind]", req.metadata_kind.to_owned()));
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
    let body: Value = crate::egress::read_response_json_capped(resp, 512 * 1024, "Stripe checkout").await?;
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
    let mut payload = json!({
        "amount": { "currency": "EUR", "value": amt_val },
        "description": format!("{} ({})", req.title, req.reference),
        "redirectUrl": req.success_url,
        "cancelUrl": req.cancel_url,
        "sequenceType": "oneoff",
        "metadata": {
            "company_id": req.company_id,
            "reference": req.reference,
            "kind": req.metadata_kind,
            "authorized_minor": req.amount_minor,
        }
    });
    if req.mode == CheckoutMode::CardGuaranteeSetup {
        // Mollie API v2 requires a `customerId` whenever `sequenceType = "first"`.
        let cust_url = "https://api.mollie.com/v2/customers";
        let (c_client, c_parsed) =
            pqc_client_for_url(cust_url, EgressPolicy::PublicHttps, Duration::from_secs(15)).await?;
        let cust_resp = c_client
            .post(c_parsed)
            .bearer_auth(api_key)
            .json(&json!({
                "name": format!("Reservation {}", req.reference),
                "email": req.customer_email,
                "metadata": { "company_id": req.company_id, "reference": req.reference }
            }))
            .send()
            .await
            .map_err(|e| format!("Mollie customer creation failed: {e}"))?;
        if !cust_resp.status().is_success() {
            return Err(format!("Mollie customer creation error ({})", cust_resp.status()));
        }
        let cust_body: Value = crate::egress::read_response_json_capped(cust_resp, 256 * 1024, "Mollie customer").await?;
        let cust_id = cust_body
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Mollie customer response missing id".to_owned())?;
        payload["customerId"] = Value::String(cust_id.to_owned());
        payload["sequenceType"] = Value::String("first".to_owned());
    }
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
    let body: Value = crate::egress::read_response_json_capped(resp, 512 * 1024, "Mollie payment").await?;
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

/// Fetch authoritative Mollie payment details (`GET /v2/payments/{id}`) to verify real
/// `application/x-www-form-urlencoded` (`id=tr_...`) Mollie webhooks.
pub async fn fetch_mollie_payment_by_id(
    api_key: &str,
    payment_id: &str,
) -> Result<Value, String> {
    let clean_id = payment_id.trim();
    if clean_id.is_empty()
        || !clean_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("invalid Mollie payment id".to_owned());
    }
    let url = format!("https://api.mollie.com/v2/payments/{clean_id}");
    let (client, parsed) =
        pqc_client_for_url(&url, EgressPolicy::PublicHttps, Duration::from_secs(15)).await?;
    let resp = client
        .get(parsed)
        .bearer_auth(api_key.trim())
        .send()
        .await
        .map_err(|e| format!("Mollie GET payment failed: {e}"))?;
    let status = resp.status();
    let body: Value = crate::egress::read_response_json_capped(resp, 512 * 1024, "Mollie GET payment").await?;
    if !status.is_success() {
        return Err(format!("Mollie GET payment HTTP {status}"));
    }
    Ok(body)
}

/// Parse Mollie decimal EUR string (e.g. `"19.95"`) into exact integer minor units (`1995`).
pub fn parse_decimal_minor(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() || s.starts_with('-') {
        return None;
    }
    let (whole, frac) = s.split_once('.').unwrap_or((s, "00"));
    let w: u64 = whole.parse().ok()?;
    let mut f_chars: String = frac.chars().take(2).collect();
    while f_chars.len() < 2 {
        f_chars.push('0');
    }
    let f: u64 = f_chars.parse().ok()?;
    w.checked_mul(100)?.checked_add(f)
}

/// Extract `id=tr_...` from a real Mollie `application/x-www-form-urlencoded` webhook body.
pub fn parse_mollie_form_payment_id(raw: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(raw).ok()?.trim();
    for pair in s.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k.trim() == "id"
        {
            let clean = v.trim();
            if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                return Some(clean.to_owned());
            }
        }
    }
    None
}

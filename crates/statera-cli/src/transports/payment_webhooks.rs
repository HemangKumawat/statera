//! Signed Stripe & Mollie payment webhooks (captures, cumulative refunds, disputes,
//! 0%-VAT Mehrzweckgutschein voucher fulfillment/refunds, direct-order settlement, and no-show guarantees).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::transports::{PaymentEventKind, PaymentProvider, PaymentWebhookDecision};
use statera_store::gutschein_store::{VoucherCaptureMeta, VoucherRefundReq};
use statera_store::transports::{
    PaymentWebhookRequest, verify_mollie_signature, verify_stripe_signature,
};

use super::payment_checkout;
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

pub(super) fn resolve_payment_secret(
    st: &AppState,
    company_id: u64,
    channel: &str,
) -> Result<Vec<u8>, statera_store::db::StoreError> {
    if let Some(cfg) = st.pool.read(|db| db.get_transport_config(company_id, channel))? {
        if !cfg.active {
            return Ok(Vec::new());
        }
        let vd = crate::v2_api::vault_dir_for_db(&st.db_path);
        let rehydrated_extra = statera_store::vault_pq::rehydrate_config_json_secrets_from_vault(
            &vd, company_id, &format!("transport:{}", channel.to_ascii_lowercase()), &cfg.extra_json,
        )?;
        let extra: Value = serde_json::from_str(&rehydrated_extra).unwrap_or_else(|_| json!({}));
        if let Some(ws) = extra.get("webhook_secret").and_then(Value::as_str).map(str::trim)
            .filter(|s| !s.is_empty() && !statera_store::vault_pq::is_redacted_sentinel(s))
        {
            if payment_checkout::is_known_psp_api_key(channel, ws) {
                return Err(statera_store::db::StoreError::Integrity(format!(
                    "refusing to use live {channel} API key as inbound webhook signing secret"
                )));
            }
            return Ok(ws.as_bytes().to_vec());
        }
        if !cfg.secret_ref.is_empty() {
            let resolved = super::try_resolve_transport_secret(&vd, company_id, channel, &cfg.secret_ref)?;
            if resolved.is_empty() {
                return Err(statera_store::db::StoreError::Integrity(format!(
                    "configured {channel} webhook signing secret could not be resolved from vault (fail closed)"
                )));
            }
            if payment_checkout::is_known_psp_api_key(channel, resolved.trim()) {
                return Err(statera_store::db::StoreError::Integrity(format!(
                    "refusing to use live {channel} API key in secret_ref as inbound webhook signing secret; configure extra_json.webhook_secret"
                )));
            }
            return Ok(resolved.into_bytes());
        }
    }
    if company_id == 1 {
        return Ok((*st.webhook_secret).clone().into_bytes());
    }
    Ok(Vec::new())
}

fn combine_charge_pi_ref(ch_ref: Option<&str>, pi_ref: Option<&str>, fallback: &str) -> String {
    match (ch_ref.map(str::trim).filter(|s| !s.is_empty()), pi_ref.map(str::trim).filter(|s| !s.is_empty())) {
        (Some(ch), Some(pi)) if ch != pi => format!("{ch}|{pi}"),
        (Some(ch), _) => ch.to_owned(),
        (None, Some(pi)) => pi.to_owned(),
        (None, None) => fallback.to_owned(),
    }
}

/// `POST /webhooks/stripe` — verifies `Stripe-Signature` (`t=...,v1=...`) and posts idempotent GL.
pub async fn webhook_stripe(
    State(st): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> impl IntoResponse {
    let Ok(v) = serde_json::from_slice::<Value>(&raw) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid Stripe webhook JSON");
    };
    let company_id = v
        .pointer("/data/object/metadata/company_id")
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(1);
    let sig_hdr = headers.get("stripe-signature").and_then(|h| h.to_str().ok()).unwrap_or("");
    let secret = match resolve_payment_secret(&st, company_id, "stripe") {
        Ok(s) => s,
        Err(e) => return store_err_response(&e),
    };
    if !verify_stripe_signature(&secret, sig_hdr, &raw, Utc::now().timestamp(), 300) {
        return json_err(StatusCode::UNAUTHORIZED, "invalid Stripe webhook signature");
    }

    let Some(event_id) = v.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
        return json_err(StatusCode::BAD_REQUEST, "Stripe webhook missing non-empty event id");
    };
    let event_type = v.get("type").and_then(Value::as_str).unwrap_or("").trim();
    let obj = v.pointer("/data/object").unwrap_or(&Value::Null);
    let obj_status = obj.get("status").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let pay_status = obj.get("payment_status").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let meta_kind = obj.pointer("/metadata/kind").and_then(Value::as_str).unwrap_or("").trim();
    let currency_opt = obj
        .get("currency")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase);

    if event_type == "checkout.session.completed"
        && meta_kind == "reservation_guarantee"
        && let Some(res_id) = obj.pointer("/metadata/reference").and_then(Value::as_str).and_then(|s| s.parse::<u64>().ok())
    {
        let pm = obj.get("setup_intent").or_else(|| obj.get("id")).and_then(Value::as_str).unwrap_or(event_id);
        return match st.pool.write(|db| db.authorize_reservation_guarantee(company_id, res_id, pm)) {
            Ok(_) => (StatusCode::OK, Json(json!({ "ok": true, "guarantee_authorized": res_id }))).into_response(),
            Err(e) => store_err_response(&e),
        };
    }
    let fee_minor = obj.get("fee_minor").or_else(|| obj.pointer("/metadata/fee_minor")).and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
    if meta_kind == "voucher_order"
        && ((event_type == "checkout.session.completed" && pay_status == "paid")
            || (event_type == "payment_intent.succeeded" && (obj_status.is_empty() || obj_status == "succeeded")))
        && let Some(oref) = obj.pointer("/metadata/reference").and_then(Value::as_str)
    {
        let Some(currency) = currency_opt.as_deref() else {
            return json_err(StatusCode::BAD_REQUEST, "Stripe voucher webhook missing explicit currency");
        };
        let paid_opt = obj.get("amount_received").or_else(|| obj.get("amount_total")).or_else(|| obj.get("amount")).and_then(Value::as_u64);
        let cap_pi = obj.get("payment_intent").and_then(Value::as_str).or_else(|| (event_type == "payment_intent.succeeded").then(|| obj.get("id").and_then(Value::as_str)).flatten());
        let cap_ch = obj.get("latest_charge").or_else(|| obj.get("charge")).and_then(Value::as_str);
        let cap_oid = cap_pi.or_else(|| obj.get("id").and_then(Value::as_str)).unwrap_or(event_id);
        let cap_key = format!("stripe:cap:{cap_oid}");
        return match st.pool.write(|db| {
            db.fulfill_voucher_order_paid_webhook(company_id, oref, paid_opt, currency, VoucherCaptureMeta {
                provider: PaymentProvider::Stripe, external_event_id: &cap_key,
                stripe_payment_intent_id: cap_pi, stripe_charge_id: cap_ch, fee_minor, raw_payload: &raw,
            })
        }) {
            Ok((ord, dec)) => (StatusCode::OK, Json(json!({ "ok": true, "voucher_decision": dec, "voucher_code": ord.voucher_code }))).into_response(),
            Err(e) => store_err_response(&e),
        };
    }
    let kind_opt = match event_type {
        "payment_intent.succeeded" if obj_status.is_empty() || obj_status == "succeeded" => Some(PaymentEventKind::Capture),
        "checkout.session.completed" if pay_status == "paid" => Some(PaymentEventKind::Capture),
        "invoice.payment_succeeded" if obj_status.is_empty() || obj_status == "paid" => Some(PaymentEventKind::Capture),
        "charge.refunded" if obj_status.is_empty() || obj_status == "succeeded" => Some(PaymentEventKind::Refund),
        "refund.updated" if obj_status == "succeeded" => Some(PaymentEventKind::Refund),
        "charge.dispute.funds_withdrawn" => Some(PaymentEventKind::Dispute),
        "charge.dispute.closed" if obj_status == "lost" => Some(PaymentEventKind::Dispute),
        _ => None,
    };
    let Some(kind) = kind_opt else {
        return (StatusCode::OK, Json(json!({ "ok": true, "ignored": true, "event_type": event_type }))).into_response();
    };
    let Some(currency) = currency_opt else {
        return json_err(StatusCode::BAD_REQUEST, "Stripe payment webhook missing explicit currency");
    };
    let order_id = obj.pointer("/metadata/order_id").and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())));
    let default_ref = obj.pointer("/metadata/reference").and_then(Value::as_str).or_else(|| obj.get("id").and_then(Value::as_str)).unwrap_or(event_id);
    let pi_ref = obj.get("payment_intent").and_then(Value::as_str);

    // Atomic single-transaction Stripe ingestion: handles voucher_order refunds (including metadata-free
    // refund.updated lookups via payment_intent/charge), eliminates TOCTOU refund-sum races, and links ch_*|pi_*.
    let res = st.pool.write(|db| {
        db.run_atomic_tx("stripe_webhook", |db| {
            if kind == PaymentEventKind::Refund {
                let ref_ch = if event_type == "refund.updated" { obj.get("charge").and_then(Value::as_str) } else { obj.get("id").and_then(Value::as_str) };
                let voucher_oref: Option<String> = if meta_kind == "voucher_order" {
                    obj.pointer("/metadata/reference").and_then(Value::as_str).map(ToOwned::to_owned)
                } else {
                    db.find_voucher_order_ref_by_stripe_ids(company_id, pi_ref, ref_ch, Some(default_ref))?
                };
                if let Some(oref_s) = voucher_oref {
                    let oref = oref_s.as_str();
                    if event_type == "refund.updated" {
                        let re_id = obj.get("id").and_then(Value::as_str).unwrap_or(event_id);
                        let amt = obj.get("amount").and_then(Value::as_u64).unwrap_or(0);
                        let key = format!("stripe:ref:{re_id}");
                        return db.refund_voucher_order_atomic(&VoucherRefundReq { company_id, provider: PaymentProvider::Stripe, external_event_id: &key, order_ref: oref, refund_minor: amt, currency: &currency, raw_payload: &raw, stripe_re_cover: true }).map(Some);
                    }
                    let ch_id = obj.get("id").and_then(Value::as_str).unwrap_or(event_id);
                    if let Some(arr) = obj.pointer("/refunds/data").and_then(Value::as_array)
                        && !arr.is_empty()
                    {
                        let succeeded_refs: Vec<(&str, u64)> = arr
                            .iter()
                            .filter(|r| r.get("status").and_then(Value::as_str).is_none_or(|s| s == "succeeded"))
                            .filter_map(|r| Some((r.get("id")?.as_str()?, r.get("amount").and_then(Value::as_u64).unwrap_or(0))))
                            .collect();
                        if succeeded_refs.is_empty() {
                            return Ok(None);
                        }
                        let mut last_out = None;
                        for (re_id, amt) in succeeded_refs {
                            let key = format!("stripe:ref:{re_id}");
                            last_out = Some(db.refund_voucher_order_atomic(&VoucherRefundReq { company_id, provider: PaymentProvider::Stripe, external_event_id: &key, order_ref: oref, refund_minor: amt, currency: &currency, raw_payload: &raw, stripe_re_cover: true })?);
                        }
                        return Ok(last_out);
                    }
                    let cum = obj.get("amount_refunded").or_else(|| obj.get("amount")).and_then(Value::as_u64).unwrap_or(0);
                    let prev = db.stripe_booked_refund_sum_for_charge(company_id, oref)?;
                    let delta = cum.saturating_sub(prev);
                    if delta == 0 { return Ok(None); }
                    let key = format!("stripe:vref:{ch_id}:{cum}");
                    return db.refund_voucher_order_atomic(&VoucherRefundReq { company_id, provider: PaymentProvider::Stripe, external_event_id: &key, order_ref: oref, refund_minor: delta, currency: &currency, raw_payload: &raw, stripe_re_cover: false }).map(Some);
                }

                if event_type == "refund.updated" {
                    let re_id = obj.get("id").and_then(Value::as_str).unwrap_or(event_id);
                    let amt = obj.get("amount").and_then(Value::as_u64).unwrap_or(0);
                    let ch_ref = obj.get("charge").and_then(Value::as_str);
                    let ref_s = combine_charge_pi_ref(ch_ref, pi_ref, default_ref);
                    let key = format!("stripe:ref:{re_id}");
                    let out = db.ingest_stripe_re_refund(&PaymentWebhookRequest {
                        company_id, provider: PaymentProvider::Stripe, external_event_id: &key, event_kind: kind,
                        order_id, reference: &ref_s, gross_minor: amt, fee_minor: 0, currency: &currency, raw_payload: &raw, signature_valid: true,
                    }, ch_ref)?;
                    return Ok(Some(out));
                }
                let ch_id = obj.get("id").and_then(Value::as_str).unwrap_or(event_id);
                let ref_s = combine_charge_pi_ref(Some(ch_id), pi_ref, ch_id);
                if let Some(arr) = obj.pointer("/refunds/data").and_then(Value::as_array)
                    && !arr.is_empty()
                {
                    let succeeded_refs: Vec<(&str, u64)> = arr
                        .iter()
                        .filter(|r| r.get("status").and_then(Value::as_str).is_none_or(|s| s == "succeeded"))
                        .filter_map(|r| Some((r.get("id")?.as_str()?, r.get("amount").and_then(Value::as_u64).unwrap_or(0))))
                        .collect();
                    if succeeded_refs.is_empty() {
                        return Ok(None);
                    }
                    let mut last_out = None;
                    for (re_id, amt) in succeeded_refs {
                        let key = format!("stripe:ref:{re_id}");
                        let out = db.ingest_stripe_re_refund(&PaymentWebhookRequest {
                            company_id, provider: PaymentProvider::Stripe, external_event_id: &key, event_kind: kind,
                            order_id, reference: &ref_s, gross_minor: amt, fee_minor: 0, currency: &currency, raw_payload: &raw, signature_valid: true,
                        }, Some(ch_id))?;
                        last_out = Some(out);
                    }
                    return Ok(last_out);
                }
                let cum = obj.get("amount_refunded").or_else(|| obj.get("amount")).and_then(Value::as_u64).unwrap_or(0);
                let prev = db.stripe_booked_refund_sum_for_charge(company_id, ch_id)?;
                let delta = cum.saturating_sub(prev);
                if delta == 0 { return Ok(None); }
                let key = format!("stripe:ref:{ch_id}:{cum}");
                let out = db.ingest_payment_webhook(&PaymentWebhookRequest {
                    company_id, provider: PaymentProvider::Stripe, external_event_id: &key, event_kind: kind,
                    order_id, reference: &ref_s, gross_minor: delta, fee_minor: 0, currency: &currency, raw_payload: &raw, signature_valid: true,
                })?;
                return Ok(Some(out));
            }
            let amt = obj.get("amount_received").or_else(|| obj.get("amount_total")).or_else(|| obj.get("amount_paid")).or_else(|| obj.get("amount")).and_then(Value::as_u64).unwrap_or(0);
            let oid = obj.get("payment_intent").filter(|_| kind == PaymentEventKind::Capture).and_then(Value::as_str)
                .or_else(|| obj.get("id").and_then(Value::as_str)).unwrap_or(event_id);
            let key = if kind == PaymentEventKind::Capture { format!("stripe:cap:{oid}") } else { format!("stripe:disp:{oid}") };
            let ref_s = if kind == PaymentEventKind::Dispute {
                combine_charge_pi_ref(obj.get("charge").and_then(Value::as_str), pi_ref, default_ref)
            } else {
                default_ref.to_owned()
            };
            let out = db.ingest_payment_webhook(&PaymentWebhookRequest {
                company_id, provider: PaymentProvider::Stripe, external_event_id: &key, event_kind: kind,
                order_id, reference: &ref_s, gross_minor: amt, fee_minor, currency: &currency, raw_payload: &raw, signature_valid: true,
            })?;
            Ok(Some(out))
        })
    });
    match res {
        Ok(None) => (StatusCode::OK, Json(json!({ "ok": true, "ignored": true, "reason": "refund_already_booked" }))).into_response(),
        Ok(Some(out)) => match out.decision {
            PaymentWebhookDecision::RejectedSignature => (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false, "outcome": out }))).into_response(),
            PaymentWebhookDecision::RejectedInvalidAmount => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "outcome": out }))).into_response(),
            PaymentWebhookDecision::Posted | PaymentWebhookDecision::DuplicateNoop => {
                st.emit_for(company_id, "accounting", &format!("Stripe {} {:?}", event_id, out.decision));
                (StatusCode::OK, Json(json!({ "ok": true, "outcome": out }))).into_response()
            }
        },
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize, Default)]
pub struct MollieWebhookQuery {
    #[serde(default)]
    company_id: Option<u64>,
}

/// `POST /webhooks/mollie` — supports real Mollie `id=tr_...` form webhooks (verified via
/// `GET /v2/payments/{id}` across tenant keys) AND signed JSON (`X-Mollie-Signature`).
pub async fn webhook_mollie(
    State(st): State<AppState>,
    Query(q): Query<MollieWebhookQuery>,
    headers: HeaderMap,
    raw: Bytes,
) -> impl IntoResponse {
    let (v, sig_valid, verified_key_cid) = if let Ok(jv) = serde_json::from_slice::<Value>(&raw) {
        let cid0 = jv.pointer("/metadata/company_id").and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))).or(q.company_id).unwrap_or(1);
        let sig_hdr = headers.get("x-mollie-signature").or_else(|| headers.get("x-statera-signature")).and_then(|h| h.to_str().ok()).unwrap_or("");
        let secret = match resolve_payment_secret(&st, cid0, "mollie") {
            Ok(s) => s,
            Err(e) => return store_err_response(&e),
        };
        if !verify_mollie_signature(&secret, sig_hdr, &raw) {
            return json_err(StatusCode::UNAUTHORIZED, "invalid Mollie webhook signature");
        }
        (jv, true, Some(cid0))
    } else if let Some(pid) = payment_checkout::parse_mollie_form_payment_id(&raw) {
        if st.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox {
            return json_err(StatusCode::FORBIDDEN, "Live Mollie API webhook lookup is disabled in dev_sandbox mode");
        }
        let keys: Vec<(u64, String)> = match st.pool.read(|db| {
            let mut out: Vec<(u64, String)> = Vec::new();
            let mut ids = Vec::new();
            if let Some(c) = q.company_id { ids.push(c); }
            for c in db.list_companies()? { if !ids.contains(&c.id) { ids.push(c.id); } }
            if ids.is_empty() { ids.push(1); }
            for cid in ids {
                if let Some(k) = payment_checkout::resolve_psp_api_key(db, cid, "mollie")? && !out.iter().any(|(_, ek)| ek == &k) {
                    out.push((cid, k));
                }
            }
            Ok(out)
        }) {
            Ok(k) => k,
            Err(e) => return store_err_response(&e),
        };
        if keys.is_empty() {
            return json_err(StatusCode::FAILED_DEPENDENCY, "Mollie API key not configured for webhook verification");
        }
        let mut fetched = Err("Mollie lookup failed".to_owned());
        for (kcid, key) in &keys {
            match payment_checkout::fetch_mollie_payment_by_id(key, &pid).await {
                Ok(jv) => { fetched = Ok((jv, *kcid)); break; }
                Err(e) => { fetched = Err(e); }
            }
        }
        match fetched {
            Ok((jv, kcid)) => (jv, true, Some(kcid)),
            Err(e) => return json_err(StatusCode::BAD_GATEWAY, e),
        }
    } else {
        return json_err(StatusCode::BAD_REQUEST, "invalid Mollie webhook body (expected id=tr_... form or signed JSON)");
    };

    let meta_cid = v.pointer("/metadata/company_id").and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())));
    if let (Some(mc), Some(kc)) = (meta_cid, verified_key_cid) && mc != kc {
        return json_err(StatusCode::FORBIDDEN, "Mollie payment metadata company_id does not match authenticated tenant key");
    }
    let company_id = verified_key_cid.or(meta_cid).or(q.company_id).unwrap_or(1);
    let Some(event_id) = v.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
        return json_err(StatusCode::BAD_REQUEST, "Mollie webhook missing non-empty payment id");
    };
    let status_s = v.get("status").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let meta_kind = v.pointer("/metadata/kind").and_then(Value::as_str).unwrap_or("").trim();
    let currency_opt = v
        .get("currency")
        .or_else(|| v.pointer("/amount/currency"))
        .or_else(|| v.pointer("/amountRefunded/currency"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let refunded_minor = v.pointer("/amountRefunded/value").and_then(Value::as_str).and_then(payment_checkout::parse_decimal_minor).unwrap_or(0);
    let paid_amount_minor = v.get("amount_minor").and_then(Value::as_u64)
        .or_else(|| v.pointer("/amount/value").and_then(Value::as_str).and_then(payment_checkout::parse_decimal_minor))
        .unwrap_or(0);

    if status_s == "paid" && refunded_minor == 0 && meta_kind == "reservation_guarantee"
        && let Some(res_id) = v.pointer("/metadata/reference").and_then(Value::as_str).and_then(|s| s.parse::<u64>().ok())
    {
        return match st.pool.write(|db| db.authorize_reservation_guarantee(company_id, res_id, event_id)) {
            Ok(_) => (StatusCode::OK, Json(json!({ "ok": true, "guarantee_authorized": res_id }))).into_response(),
            Err(e) => store_err_response(&e),
        };
    }
    let (kind, kind_tag) = if refunded_minor > 0 && status_s == "paid" {
        (PaymentEventKind::Refund, "refund")
    } else {
        match status_s.as_str() {
            "paid" => (PaymentEventKind::Capture, "capture"),
            "refunded" => (PaymentEventKind::Refund, "refund"),
            "chargeback" | "disputed" => (PaymentEventKind::Dispute, "dispute"),
            _ => return (StatusCode::OK, Json(json!({ "ok": true, "ignored": true, "status": status_s }))).into_response(),
        }
    };
    let Some(currency) = currency_opt else {
        return json_err(StatusCode::BAD_REQUEST, "Mollie payment webhook missing explicit currency");
    };
    let fee_minor_early = v.get("fee_minor").and_then(Value::as_u64).unwrap_or(0);
    if status_s == "paid" && refunded_minor == 0 && meta_kind == "voucher_order"
        && let Some(oref) = v.pointer("/metadata/reference").and_then(Value::as_str)
    {
        let cap_key = format!("{event_id}:capture");
        return match st.pool.write(|db| {
            db.fulfill_voucher_order_paid_webhook(company_id, oref, Some(paid_amount_minor), currency, VoucherCaptureMeta {
                provider: PaymentProvider::Mollie, external_event_id: &cap_key,
                stripe_payment_intent_id: Some(event_id), stripe_charge_id: None, fee_minor: fee_minor_early, raw_payload: &raw,
            })
        }) {
            Ok((ord, dec)) => (StatusCode::OK, Json(json!({ "ok": true, "voucher_decision": dec, "voucher_code": ord.voucher_code }))).into_response(),
            Err(e) => store_err_response(&e),
        };
    }
    let raw_gross = if kind == PaymentEventKind::Refund && refunded_minor > 0 { refunded_minor } else { paid_amount_minor };
    let sub_id = v.get("refund_id").or_else(|| v.pointer("/refund/id")).or_else(|| v.get("chargeback_id"))
        .and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let fee_minor = v.get("fee_minor").and_then(Value::as_u64).unwrap_or(0);
    let order_id = v.pointer("/metadata/order_id").and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())));
    let reference = v.pointer("/metadata/reference").and_then(Value::as_str).unwrap_or(event_id);

    let res = st.pool.write(|db| {
        db.run_atomic_tx("mollie_webhook", |db| {
            // Combined status="paid" + amountRefunded>0: fulfill voucher or book capture atomically INSIDE this tx!
            if status_s == "paid" && refunded_minor > 0 && meta_kind == "voucher_order"
                && let Some(oref) = v.pointer("/metadata/reference").and_then(Value::as_str)
            {
                let cap_key = format!("{event_id}:capture");
                let _ = db.fulfill_voucher_order_paid_webhook(company_id, oref, Some(paid_amount_minor), currency, VoucherCaptureMeta {
                    provider: PaymentProvider::Mollie, external_event_id: &cap_key,
                    stripe_payment_intent_id: Some(event_id), stripe_charge_id: None, fee_minor: fee_minor_early, raw_payload: &raw,
                })?;
            } else if status_s == "paid" && refunded_minor > 0 && paid_amount_minor > 0 && meta_kind != "voucher_order" {
                let cap_id = format!("{event_id}:capture");
                let _ = db.ingest_payment_webhook(&PaymentWebhookRequest {
                    company_id, provider: PaymentProvider::Mollie, external_event_id: &cap_id,
                    event_kind: PaymentEventKind::Capture, order_id, reference,
                    gross_minor: paid_amount_minor, fee_minor, currency, raw_payload: &raw, signature_valid: sig_valid,
                })?;
            }
            let (gross_minor, scoped_mollie_id) = if kind == PaymentEventKind::Refund && sub_id.is_none() {
                let target_cum = if refunded_minor > 0 { refunded_minor } else { raw_gross };
                let prev = db.mollie_booked_refund_sum(company_id, event_id)?;
                let delta = target_cum.saturating_sub(prev);
                if delta == 0 {
                    return Ok(None);
                }
                (delta, format!("{event_id}:refund:bare:{target_cum}"))
            } else if kind == PaymentEventKind::Refund && let Some(sid) = sub_id {
                let id_s = format!("{event_id}:refund:{sid}");
                if raw_gross == 0 {
                    (0, id_s)
                } else {
                    let mut net = db.mollie_reconcile_sub_refund_tx(company_id, event_id, &id_s, raw_gross, currency, &raw)?;
                    if refunded_minor > 0 {
                        let prev = db.mollie_booked_refund_sum(company_id, event_id)?;
                        net = net.min(refunded_minor.saturating_sub(prev));
                    }
                    if net == 0 {
                        return Ok(None);
                    }
                    (net, id_s)
                }
            } else {
                let id_s = match (kind, sub_id) {
                    (PaymentEventKind::Dispute, Some(sid)) => format!("{event_id}:{kind_tag}:{sid}"),
                    (PaymentEventKind::Dispute, None) => format!("{event_id}:{kind_tag}:{raw_gross}"),
                    _ => format!("{event_id}:{kind_tag}"),
                };
                (raw_gross, id_s)
            };
            if kind == PaymentEventKind::Refund {
                let voucher_oref: Option<String> = if meta_kind == "voucher_order" {
                    v.pointer("/metadata/reference").and_then(Value::as_str).map(ToOwned::to_owned)
                } else {
                    db.find_voucher_order_ref_by_stripe_ids(company_id, Some(event_id), None, Some(reference))?
                };
                if let Some(oref) = voucher_oref {
                    return db.refund_voucher_order_atomic(&VoucherRefundReq { company_id, provider: PaymentProvider::Mollie, external_event_id: &scoped_mollie_id, order_ref: &oref, refund_minor: gross_minor, currency, raw_payload: &raw, stripe_re_cover: false }).map(Some);
                }
            }
            db.ingest_payment_webhook(&PaymentWebhookRequest {
                company_id, provider: PaymentProvider::Mollie, external_event_id: &scoped_mollie_id, event_kind: kind,
                order_id, reference, gross_minor, fee_minor, currency, raw_payload: &raw, signature_valid: sig_valid,
            }).map(Some)
        })
    });
    match res {
        Ok(None) => (StatusCode::OK, Json(json!({ "ok": true, "ignored": true, "reason": "refund_already_booked" }))).into_response(),
        Ok(Some(out)) => match out.decision {
            PaymentWebhookDecision::RejectedSignature => (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false, "outcome": out }))).into_response(),
            PaymentWebhookDecision::RejectedInvalidAmount => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "outcome": out }))).into_response(),
            PaymentWebhookDecision::Posted | PaymentWebhookDecision::DuplicateNoop => {
                st.emit_for(company_id, "accounting", &format!("Mollie {} {:?}", event_id, out.decision));
                (StatusCode::OK, Json(json!({ "ok": true, "outcome": out }))).into_response()
            }
        },
        Err(e) => store_err_response(&e),
    }
}

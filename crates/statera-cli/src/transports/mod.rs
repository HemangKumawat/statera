//! Wave 1.1 HTTP Endpoints:
//! - Public signed Payment Webhooks: `POST /webhooks/stripe` and `POST /webhooks/mollie`
//! - Protected Transport config, durable outbox queue, manual dispatch trigger, and IMAP inbound sync.

pub mod dispatcher;
pub mod imap_client;
pub mod imap_discovery;
pub mod mail_api;
pub mod mail_mime;
pub mod mail_sync_svc;
pub mod payment_checkout;
pub mod smtp_imap;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::Action;
use statera_core::transports::{PaymentEventKind, PaymentProvider, PaymentWebhookDecision};
use statera_store::transports::{
    NewOutboxJob, PaymentWebhookRequest, UpsertTransportConfig, verify_mollie_signature,
    verify_stripe_signature,
};

use crate::transports::dispatcher::build_pqc_http_client;
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub fn attach_transport_public_routes(r: Router<AppState>) -> Router<AppState> {
    r.route("/webhooks/stripe", post(webhook_stripe))
        .route("/webhooks/mollie", post(webhook_mollie))
}

pub fn attach_transport_protected_routes(r: Router<AppState>) -> Router<AppState> {
    r.route(
        "/api/v3/transports/config",
        get(api_list_transport_configs).post(api_upsert_transport_config),
    )
    .route(
        "/api/v3/transports/outbox",
        get(api_list_outbox).post(api_enqueue_outbox),
    )
    .route("/api/v3/transports/outbox/dispatch", post(api_dispatch_outbox_now))
    .route("/api/v3/transports/imap/sync", post(mail_api::api_sync_imap_enhanced))
    .route("/api/v3/transports/email/status", get(mail_api::api_email_status))
    .route("/api/v3/transports/email/setup", post(mail_api::api_email_setup))
    .route("/api/v3/transports/email/test", post(mail_api::api_email_test))
    .route("/api/v3/transports/email/ingest-batch", post(mail_api::api_email_ingest_batch))
    .route("/api/v3/payments/webhooks", get(api_list_payment_webhooks))
}

fn resolve_payment_secret(st: &AppState, company_id: u64, channel: &str) -> Vec<u8> {
    if let Ok(Some(cfg)) = st.pool.read(|db| db.get_transport_config(company_id, channel)) {
        if !cfg.active {
            return Vec::new();
        }
        if !cfg.secret_ref.is_empty() {
            return cfg.secret_ref.into_bytes();
        }
    }
    if company_id == 1 {
        return (*st.webhook_secret).clone().into_bytes();
    }
    Vec::new()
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
    let sig_hdr = headers
        .get("stripe-signature")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let secret = resolve_payment_secret(&st, company_id, "stripe");
    let sig_valid = verify_stripe_signature(&secret, sig_hdr, &raw, Utc::now().timestamp(), 300);
    if !sig_valid {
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
    if event_type == "checkout.session.completed"
        && meta_kind == "reservation_guarantee"
        && let Some(res_id) = obj.pointer("/metadata/reference").and_then(Value::as_str).and_then(|s| s.parse::<u64>().ok())
    {
        let pm = obj.get("setup_intent").or_else(|| obj.get("id")).and_then(Value::as_str).unwrap_or(event_id);
        let _ = st.pool.write(|db| db.authorize_reservation_guarantee(company_id, res_id, pm));
        return (StatusCode::OK, Json(json!({ "ok": true, "guarantee_authorized": res_id }))).into_response();
    }
    if event_type == "checkout.session.completed"
        && meta_kind == "voucher_order"
        && pay_status == "paid"
        && let Some(oref) = obj.pointer("/metadata/reference").and_then(Value::as_str)
    {
        return match st.pool.write(|db| db.fulfill_voucher_order_paid(oref, true)) {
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
    let fee_minor = obj.get("fee_minor").or_else(|| obj.pointer("/metadata/fee_minor")).and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0);
    let order_id = obj.pointer("/metadata/order_id").and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())));
    let default_ref = obj.pointer("/metadata/reference").and_then(Value::as_str).or_else(|| obj.get("id").and_then(Value::as_str)).unwrap_or(event_id);
    let currency = obj.get("currency").and_then(Value::as_str).unwrap_or("EUR").to_ascii_uppercase();

    // Atomic single-transaction Stripe ingestion: eliminates TOCTOU refund-sum races AND cross-event double-posting.
    let res = st.pool.write(|db| {
        db.run_atomic_tx("stripe_webhook", |db| {
            if kind == PaymentEventKind::Refund {
                if event_type == "refund.updated" {
                    let re_id = obj.get("id").and_then(Value::as_str).unwrap_or(event_id);
                    let amt = obj.get("amount").and_then(Value::as_u64).unwrap_or(0);
                    let ch_ref = obj.get("charge").and_then(Value::as_str);
                    let ref_s = ch_ref.unwrap_or(default_ref);
                    let key = format!("stripe:ref:{re_id}");
                    let out = db.ingest_stripe_re_refund(&PaymentWebhookRequest {
                        company_id, provider: PaymentProvider::Stripe, external_event_id: &key, event_kind: kind,
                        order_id, reference: ref_s, gross_minor: amt, fee_minor: 0, currency: &currency, raw_payload: &raw, signature_valid: true,
                    }, ch_ref)?;
                    return Ok(Some(out));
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
                        let out = db.ingest_stripe_re_refund(&PaymentWebhookRequest {
                            company_id, provider: PaymentProvider::Stripe, external_event_id: &key, event_kind: kind,
                            order_id, reference: ch_id, gross_minor: amt, fee_minor: 0, currency: &currency, raw_payload: &raw, signature_valid: true,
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
                    order_id, reference: ch_id, gross_minor: delta, fee_minor: 0, currency: &currency, raw_payload: &raw, signature_valid: true,
                })?;
                return Ok(Some(out));
            }
            let amt = obj.get("amount_received").or_else(|| obj.get("amount_total")).or_else(|| obj.get("amount_paid")).or_else(|| obj.get("amount")).and_then(Value::as_u64).unwrap_or(0);
            let oid = obj.get("payment_intent").filter(|_| kind == PaymentEventKind::Capture).and_then(Value::as_str)
                .or_else(|| obj.get("id").and_then(Value::as_str)).unwrap_or(event_id);
            let key = if kind == PaymentEventKind::Capture { format!("stripe:cap:{oid}") } else { format!("stripe:disp:{oid}") };
            let out = db.ingest_payment_webhook(&PaymentWebhookRequest {
                company_id, provider: PaymentProvider::Stripe, external_event_id: &key, event_kind: kind,
                order_id, reference: default_ref, gross_minor: amt, fee_minor, currency: &currency, raw_payload: &raw, signature_valid: true,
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

/// `POST /webhooks/mollie` — verifies `X-Mollie-Signature` and posts idempotent GL.
pub async fn webhook_mollie(
    State(st): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> impl IntoResponse {
    let Ok(v) = serde_json::from_slice::<Value>(&raw) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid Mollie webhook JSON");
    };
    let company_id = v
        .pointer("/metadata/company_id")
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(1);
    let sig_hdr = headers
        .get("x-mollie-signature")
        .or_else(|| headers.get("x-statera-signature"))
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let secret = resolve_payment_secret(&st, company_id, "mollie");
    let sig_valid = verify_mollie_signature(&secret, sig_hdr, &raw);
    if !sig_valid {
        return json_err(StatusCode::UNAUTHORIZED, "invalid Mollie webhook signature");
    }

    let Some(event_id) = v.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
        return json_err(StatusCode::BAD_REQUEST, "Mollie webhook missing non-empty payment id");
    };
    let status_s = v.get("status").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
    let (kind, kind_tag) = match status_s.as_str() {
        "paid" => (PaymentEventKind::Capture, "capture"),
        "refunded" => (PaymentEventKind::Refund, "refund"),
        "chargeback" | "disputed" => (PaymentEventKind::Dispute, "dispute"),
        _ => {
            return (StatusCode::OK, Json(json!({ "ok": true, "ignored": true, "status": status_s }))).into_response();
        }
    };
    let gross_minor = v.get("amount_minor").and_then(Value::as_u64).unwrap_or(0);
    let sub_id = v
        .get("refund_id")
        .or_else(|| v.pointer("/refund/id"))
        .or_else(|| v.get("chargeback_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let scoped_mollie_id = match (kind, sub_id) {
        (PaymentEventKind::Refund | PaymentEventKind::Dispute, Some(sid)) => format!("{event_id}:{kind_tag}:{sid}"),
        (PaymentEventKind::Refund | PaymentEventKind::Dispute, None) => format!("{event_id}:{kind_tag}:{gross_minor}"),
        _ => format!("{event_id}:{kind_tag}"),
    };
    let fee_minor = v.get("fee_minor").and_then(Value::as_u64).unwrap_or(0);
    let order_id = v
        .pointer("/metadata/order_id")
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())));
    let reference = v
        .pointer("/metadata/reference")
        .and_then(Value::as_str)
        .unwrap_or(event_id);
    let currency = v.get("currency").and_then(Value::as_str).unwrap_or("EUR");

    let res = st.pool.write(|db| {
        db.ingest_payment_webhook(&PaymentWebhookRequest {
            company_id,
            provider: PaymentProvider::Mollie,
            external_event_id: &scoped_mollie_id,
            event_kind: kind,
            order_id,
            reference,
            gross_minor,
            fee_minor,
            currency,
            raw_payload: &raw,
            signature_valid: sig_valid,
        })
    });
    match res {
        Ok(out) => match out.decision {
            PaymentWebhookDecision::RejectedSignature => {
                (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false, "outcome": out }))).into_response()
            }
            PaymentWebhookDecision::RejectedInvalidAmount => {
                (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "outcome": out }))).into_response()
            }
            PaymentWebhookDecision::Posted | PaymentWebhookDecision::DuplicateNoop => {
                st.emit_for(company_id, "accounting", &format!("Mollie {} {:?}", event_id, out.decision));
                (StatusCode::OK, Json(json!({ "ok": true, "outcome": out }))).into_response()
            }
        },
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct TransportConfigBody {
    channel: String,
    #[serde(default = "default_safe")]
    mode: String,
    #[serde(default)]
    endpoint: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    secret_ref: String,
    #[serde(default)]
    from_address: String,
    #[serde(default = "default_obj")]
    extra_json: String,
    #[serde(default = "default_true")]
    active: bool,
}

fn default_safe() -> String {
    "safe_outbox".to_owned()
}
fn default_obj() -> String {
    "{}".to_owned()
}
fn default_true() -> bool {
    true
}

async fn api_list_transport_configs(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager)
        || !session.allowed_venues.is_empty()
    {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may inspect transport configurations");
    }
    match st.pool.read(|db| db.list_transport_configs(session.active_company_id)) {
        Ok(mut rows) => {
            for r in &mut rows {
                if !r.secret_ref.is_empty() {
                    "[REDACTED]".clone_into(&mut r.secret_ref);
                }
            }
            (StatusCode::OK, Json(json!({ "ok": true, "configs": rows }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_upsert_transport_config(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<TransportConfigBody>) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may configure company payment/mail transports");
    }
    let cid = session.active_company_id;
    let ch_lower = b.channel.trim().to_ascii_lowercase();
    let is_mail_ch = matches!(ch_lower.as_str(), "imap" | "smtp" | "email");
    let raw_sec = b.secret_ref.trim();
    if is_mail_ch && let Some(slug) = raw_sec.strip_prefix(mail_sync_svc::VAULT_REF_PREFIX)
        && !slug.is_empty() && slug != mail_sync_svc::MAIL_VAULT_SLUG
    {
        return json_err(StatusCode::FORBIDDEN, "Mail transport vault reference may only target msg-smtp-imap");
    }
    if is_mail_ch && st.fiscal_mode != statera_store::slice9::FiscalMode::DevSandbox {
        let ex: serde_json::Value = serde_json::from_str(&b.extra_json).unwrap_or_else(|_| json!({}));
        let tls_bad = (ch_lower == "imap" && ex.get("use_tls").and_then(serde_json::Value::as_bool) == Some(false))
            || (ch_lower != "imap" && ex.get("tls_mode").and_then(serde_json::Value::as_str)
                .is_some_and(|m| smtp_imap::validate_smtp_tls_mode(m).unwrap_or(true)));
        if tls_bad {
            return json_err(StatusCode::BAD_REQUEST, "Plaintext IMAP/SMTP is disabled in production; enable TLS");
        }
    }
    let vault_dir = vault_dir_for_db(&st.db_path);
    let has_mail_vault = is_mail_ch
        && statera_store::connectors_store::read_connector_secret_0600(&vault_dir, cid, mail_sync_svc::MAIL_VAULT_SLUG)
            .is_some_and(|s| !s.is_empty());
    let wants_vault_reuse = is_mail_ch
        && (raw_sec.starts_with(mail_sync_svc::VAULT_REF_PREFIX) || (raw_sec.is_empty() && has_mail_vault));
    let reuses_secret = raw_sec == "[REDACTED]" || wants_vault_reuse;
    let resolved_secret = if reuses_secret {
        match st.pool.read(|db| db.list_transport_configs(cid)) {
            Ok(cfgs) => match cfgs.into_iter().find(|c| c.channel.eq_ignore_ascii_case(&ch_lower)) {
                Some(prev)
                    if prev.endpoint.trim().eq_ignore_ascii_case(b.endpoint.trim())
                        && (!wants_vault_reuse || mail_sync_svc::is_vault_bound_mail_secret(&prev.secret_ref)) =>
                {
                    if raw_sec == "[REDACTED]" { prev.secret_ref } else { b.secret_ref.clone() }
                }
                _ => return json_err(StatusCode::FORBIDDEN, "Cannot reuse or promote a saved/vault transport secret on a new, changed, or non-vault endpoint"),
            },
            Err(e) => return store_err_response(&e),
        }
    } else { b.secret_ref.clone() };
    match st.pool.write(|db| db.upsert_transport_config(&UpsertTransportConfig {
        company_id: cid, channel: &b.channel, mode: &b.mode, endpoint: &b.endpoint, username: &b.username,
        secret_ref: &resolved_secret, from_address: &b.from_address, extra_json: &b.extra_json, active: b.active,
    })) {
        Ok(mut row) => {
            if !row.secret_ref.is_empty() { "[REDACTED]".clone_into(&mut row.secret_ref); }
            st.emit_for(row.company_id, "transports", &format!("Updated transport {}", row.channel));
            (StatusCode::OK, Json(json!({ "ok": true, "config": row }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct EnqueueOutboxBody {
    channel: String,
    #[serde(default)]
    contact_id: Option<u64>,
    #[serde(default)]
    thread_key: String,
    destination: String,
    #[serde(default)]
    subject: String,
    payload_json: String,
    idempotency_key: String,
    #[serde(default = "default_max_att")]
    max_attempts: u32,
}

fn default_max_att() -> u32 {
    5
}

async fn api_list_outbox(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Outbound transport outbox requires Owner or Manager role");
    }
    if let Err(resp) = deny_venue_scoped(&session, "outbound transport outbox") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| Ok((db.list_outbox_jobs(cid, 100)?, db.outbox_metrics(cid)?))) {
        Ok((jobs, metrics)) => (StatusCode::OK, Json(json!({ "ok": true, "metrics": metrics, "jobs": jobs }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_enqueue_outbox(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<EnqueueOutboxBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company transport outbox") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        if let Some(contact_id) = b.contact_id {
            let contact = db.get_crm_contact(contact_id)?;
            if contact.company_id != cid {
                return Err(statera_store::db::StoreError::Forbidden(format!(
                    "contact #{contact_id} does not belong to company #{cid}"
                )));
            }
        }
        let scoped_idem = format!("api:{cid}:{}", b.idempotency_key.trim());
        db.enqueue_outbox_job(&NewOutboxJob {
            company_id: cid,
            channel: &b.channel,
            contact_id: b.contact_id,
            thread_key: &b.thread_key,
            destination: &b.destination,
            subject: &b.subject,
            payload_json: &b.payload_json,
            idempotency_key: &scoped_idem,
            max_attempts: b.max_attempts,
        })
    }) {
        Ok(job) => (StatusCode::OK, Json(json!({ "ok": true, "job": job }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_dispatch_outbox_now(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "outbox dispatch") { return resp; }
    let Ok(client) = build_pqc_http_client() else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "HTTP client init failed");
    };
    let cid = session.active_company_id;
    let vault_dir = vault_dir_for_db(&st.db_path);
    let allow_local = st.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox;
    match dispatcher::dispatch_outbox_with_vault_scoped(&st.pool, &client, &st.webhook_secret, 5, Some(&vault_dir), Some(cid), allow_local).await {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_list_payment_webhooks(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company payment webhooks") { return resp; }
    match st.pool.read(|db| db.list_payment_webhook_events(session.active_company_id)) {
        Ok(events) => (StatusCode::OK, Json(json!({ "ok": true, "events": events }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

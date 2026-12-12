//! Wave 1.1 HTTP Endpoints:
//! - Public signed Payment Webhooks: `POST /webhooks/stripe` and `POST /webhooks/mollie`
//! - Protected Transport config, durable outbox queue, manual dispatch trigger, and IMAP inbound sync.

pub mod dispatcher;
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
use statera_core::attribution::SixChannel;
use statera_core::banking::Action;
use statera_core::transports::{PaymentEventKind, PaymentProvider, PaymentWebhookDecision};
use statera_store::transports::{
    NewOutboxJob, PaymentWebhookRequest, UpsertTransportConfig, verify_mollie_signature,
    verify_stripe_signature,
};

use crate::transports::dispatcher::{build_pqc_http_client, dispatch_outbox_with_vault};
use crate::transports::smtp_imap::imap_fetch_unseen;
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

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
    .route("/api/v3/transports/imap/sync", post(api_sync_imap_now))
    .route("/api/v3/payments/webhooks", get(api_list_payment_webhooks))
}

fn resolve_payment_secret(st: &AppState, company_id: u64, channel: &str) -> Vec<u8> {
    st.pool
        .read(|db| db.get_transport_config(company_id, channel))
        .ok()
        .flatten()
        .map(|c| c.secret_ref)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| (*st.webhook_secret).clone())
        .into_bytes()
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

    let event_id = v
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("evt_missing");
    let event_type = v.get("type").and_then(Value::as_str).unwrap_or("");
    let kind = if event_type.contains("refund") {
        PaymentEventKind::Refund
    } else if event_type.contains("dispute") {
        PaymentEventKind::Dispute
    } else {
        PaymentEventKind::Capture
    };
    let obj = v.pointer("/data/object").unwrap_or(&Value::Null);
    let gross_minor = obj
        .get("amount_refunded")
        .filter(|_| kind == PaymentEventKind::Refund)
        .or_else(|| obj.get("amount_received"))
        .or_else(|| obj.get("amount"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let fee_minor = obj
        .get("fee_minor")
        .or_else(|| obj.pointer("/metadata/fee_minor"))
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0);
    let order_id = obj
        .pointer("/metadata/order_id")
        .and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.parse().ok())));
    let reference = obj
        .pointer("/metadata/reference")
        .and_then(Value::as_str)
        .or_else(|| obj.get("id").and_then(Value::as_str))
        .unwrap_or(event_id);
    let currency = obj
        .get("currency")
        .and_then(Value::as_str)
        .unwrap_or("EUR")
        .to_ascii_uppercase();

    let res = st.pool.write(|db| {
        db.ingest_payment_webhook(&PaymentWebhookRequest {
            company_id,
            provider: PaymentProvider::Stripe,
            external_event_id: event_id,
            event_kind: kind,
            order_id,
            reference,
            gross_minor,
            fee_minor,
            currency: &currency,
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
                st.emit("accounting", &format!("Stripe {} {:?}", event_id, out.decision));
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

    let event_id = v.get("id").and_then(Value::as_str).unwrap_or("tr_missing");
    let status_s = v.get("status").and_then(Value::as_str).unwrap_or("paid");
    let kind = match status_s {
        "refunded" => PaymentEventKind::Refund,
        "chargeback" | "disputed" => PaymentEventKind::Dispute,
        _ => PaymentEventKind::Capture,
    };
    let gross_minor = v.get("amount_minor").and_then(Value::as_u64).unwrap_or(0);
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
            external_event_id: event_id,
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
                st.emit("accounting", &format!("Mollie {} {:?}", event_id, out.decision));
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

async fn api_list_transport_configs(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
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

async fn api_upsert_transport_config(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<TransportConfigBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid,
            channel: &b.channel,
            mode: &b.mode,
            endpoint: &b.endpoint,
            username: &b.username,
            secret_ref: &b.secret_ref,
            from_address: &b.from_address,
            extra_json: &b.extra_json,
            active: b.active,
        })
    }) {
        Ok(mut row) => {
            if !row.secret_ref.is_empty() {
                "[REDACTED]".clone_into(&mut row.secret_ref);
            }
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
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    if let Err(resp) = crate::web::auth::deny_betriebspruefer(&session, "outbound transport outbox") {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| Ok((db.list_outbox_jobs(cid, 100)?, db.outbox_metrics(cid)?))) {
        Ok((jobs, metrics)) => {
            (StatusCode::OK, Json(json!({ "ok": true, "metrics": metrics, "jobs": jobs }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_enqueue_outbox(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<EnqueueOutboxBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.enqueue_outbox_job(&NewOutboxJob {
            company_id: cid,
            channel: &b.channel,
            contact_id: b.contact_id,
            thread_key: &b.thread_key,
            destination: &b.destination,
            subject: &b.subject,
            payload_json: &b.payload_json,
            idempotency_key: &b.idempotency_key,
            max_attempts: b.max_attempts,
        })
    }) {
        Ok(job) => (StatusCode::OK, Json(json!({ "ok": true, "job": job }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_dispatch_outbox_now(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let Ok(client) = build_pqc_http_client() else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "HTTP client init failed");
    };
    let vault_dir = vault_dir_for_db(&st.db_path);
    match dispatch_outbox_with_vault(&st.pool, &client, &st.webhook_secret, 5, Some(&vault_dir)).await {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_sync_imap_now(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let cfg_opt = st
        .pool
        .read(|db| db.get_transport_config(cid, "imap"))
        .ok()
        .flatten();
    let Some(cfg) = cfg_opt.filter(|c| c.active) else {
        return json_err(StatusCode::PRECONDITION_FAILED, "IMAP transport not configured");
    };
    let extra: Value = serde_json::from_str(&cfg.extra_json).unwrap_or_else(|_| json!({}));
    let use_tls = extra.get("use_tls").and_then(Value::as_bool).unwrap_or(true);
    let trimmed = cfg
        .endpoint
        .trim()
        .trim_start_matches("imap://")
        .trim_start_matches("imaps://");
    let (host, port) = trimmed.rsplit_once(':').map_or_else(
        || (trimmed.to_owned(), if use_tls { 993 } else { 143 }),
        |(h, p)| (h.to_owned(), p.parse::<u16>().unwrap_or(993)),
    );
    let msgs = match imap_fetch_unseen(&host, port, use_tls, &cfg.username, &cfg.secret_ref, 25).await
    {
        Ok(m) => m,
        Err(e) => return json_err(StatusCode::BAD_GATEWAY, e),
    };
    let mut imported = 0_u64;
    let mut retired = 0_u64;
    let ingest_res = st.pool.write(|db| {
        for m in &msgs {
            let contact = db.upsert_crm_contact(cid, &m.from_email, &m.from_email, "", "imap", None)?;
            let body = if m.subject.is_empty() {
                m.body.clone()
            } else {
                format!("[{}] {}", m.subject, m.body)
            };
            retired += db.retire_answered_for_contact(cid, contact.id)?;
            let _ = db.ingest_inbox_message(
                cid,
                contact.id,
                SixChannel::Email,
                "email_inbound",
                &body,
                &format!("imap-{}", m.uid),
            )?;
            imported += 1;
        }
        Ok(())
    });
    match ingest_res {
        Ok(()) => {
            st.emit_for(cid, "inbox", &format!("IMAP synced {imported} inbound emails (retired {retired} follow-ups)"));
            (StatusCode::OK, Json(json!({ "ok": true, "imported": imported, "retired_followups": retired }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_list_payment_webhooks(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    match st.pool.read(|db| db.list_payment_webhook_events(session.active_company_id)) {
        Ok(events) => (StatusCode::OK, Json(json!({ "ok": true, "events": events }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

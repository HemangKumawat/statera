//! Public widget HTTP routes: `/w.js`, `/widget/{pk}`, config, message, SSE stream, escalate, resolve.

use std::convert::Infallible;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;
use statera_store::support_desk::SupportWidgetConfig;
use tokio::sync::broadcast::error::RecvError;

use crate::support_api::agent::process_support_visitor_turn;
use crate::support_api::widget_loader::{SUPPORT_WIDGET_LOADER_JS, render_widget_iframe_html};
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

pub(super) fn widget_vault_dir(st: &AppState) -> std::path::PathBuf {
    st.db_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("vault")
}

pub(super) fn load_widget_cfg(st: &AppState, public_key: &str) -> Result<SupportWidgetConfig, Response> {
    match st.pool.read(|db| db.find_support_widget_by_public_key(public_key)) {
        Ok(Some(cfg)) => {
            crate::web::auth::enforce_module_enabled(st, cfg.company_id, "support-desk")?;
            Ok(cfg)
        }
        Ok(None) => Err(json_err(StatusCode::NOT_FOUND, "unknown widget public key")),
        Err(e) => Err(store_err_response(&e)),
    }
}

/// `GET /w.js` — 1-line drop-in embeddable launcher script.
pub async fn public_widget_loader_js() -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
            (header::HeaderName::from_static("cross-origin-resource-policy"), "cross-origin"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        ],
        SUPPORT_WIDGET_LOADER_JS,
    )
}

/// `GET /widget/{public_key}` — iframe-isolated Support Chat HTML/JS app.
pub async fn public_widget_iframe(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(mut r) => {
            r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
            return r;
        }
    };
    let lp = st.pool.read(|db| db.get_company_legal_profile(cfg.company_id)).ok();
    let mut resp = Html(render_widget_iframe_html(&cfg, lp.as_ref())).into_response();
    resp.headers_mut().insert(
        header::HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' https: data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors *; object-src 'none'; base-uri 'none'",
        ),
    );
    resp
}

/// `GET /api/v3/support/widget/{public_key}/config` — public widget theme & URL visibility config.
pub async fn public_widget_config(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(mut r) => {
            r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
            return r;
        }
    };
    let mut resp = (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "public_key": cfg.public_key,
            "brand_title": cfg.brand_title,
            "welcome_message": cfg.welcome_message,
            "accent_color": cfg.accent_color,
            "theme_mode": cfg.theme_mode,
            "position": cfg.position,
            "logo_url": cfg.logo_url,
            "include_paths": cfg.include_paths,
            "exclude_paths": cfg.exclude_paths,
            "support_portal_slug": cfg.support_portal_slug,
        })),
    )
        .into_response();
    resp.headers_mut()
        .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    resp
}

#[derive(Debug, Deserialize)]
pub struct WidgetMessageBody {
    #[serde(default)]
    pub session_token: Option<String>,
    pub message: String,
    #[serde(default)]
    pub visitor_name: String,
    #[serde(default)]
    pub visitor_email: String,
    #[serde(default)]
    pub visitor_phone: String,
    #[serde(default)]
    pub page_url: String,
    #[serde(default)]
    pub page_title: String,
    #[serde(default)]
    pub page_summary: String,
}

/// `POST /api/v3/support/widget/{public_key}/message` — visitor message -> grounded BYO-AI / KB / OTP / Escalation.
pub async fn public_widget_message(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
    Json(b): Json<WidgetMessageBody>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(mut r) => {
            r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
            return r;
        }
    };
    if b.message.trim().is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "message cannot be empty");
    }
    let cid = cfg.company_id;
    let session = match st.pool.write(|db| {
        db.upsert_support_session(
            cid,
            b.session_token.as_deref(),
            &b.visitor_name,
            &b.visitor_email,
            &b.visitor_phone,
            &b.page_url,
            &b.page_title,
        )
    }) {
        Ok(s) => s,
        Err(e) => return store_err_response(&e),
    };
    let prior_visitor_msg = st
        .pool
        .read(|db| db.list_support_messages(cid, session.id))
        .ok()
        .and_then(|msgs| {
            msgs.into_iter()
                .rev()
                .find(|m| m.sender_role == "visitor")
                .map(|m| m.body)
        });
    if let Err(e) = st.pool.write(|db| {
        db.append_support_message(cid, session.id, "visitor", &b.message, "[]", "")
    }) {
        return store_err_response(&e);
    }
    st.emit_for(cid, "inbox", &format!("Widget message in session #{}", session.id));

    let vault_dir = widget_vault_dir(&st);
    let plan = process_support_visitor_turn(
        &st,
        &vault_dir,
        &cfg,
        &session,
        &b.message,
        prior_visitor_msg.as_deref(),
        &b.page_summary,
    )
    .await;

    let mut reply_msg_id: Option<u64> = None;
    if !plan.reply_text.is_empty() {
        let cites_json = serde_json::to_string(&plan.citations).unwrap_or_else(|_| "[]".to_owned());
        if let Ok(saved) = st.pool.write(|db| {
            db.append_support_message(
                cid,
                session.id,
                "ai",
                &plan.reply_text,
                &cites_json,
                &plan.action_taken,
            )
        }) {
            reply_msg_id = Some(saved.id);
            let sse_payload = json!({
                "id": saved.id,
                "sender_role": "ai",
                "body": saved.body,
                "citations": plan.citations,
                "action_taken": saved.action_taken,
            })
            .to_string();
            st.emit_for(cid, &format!("support_session:{}", session.session_token), &sse_payload);
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "session_id": session.id,
            "session_token": session.session_token,
            "reply_message_id": reply_msg_id,
            "reply": plan.reply_text,
            "citations": plan.citations,
            "provider": plan.provider,
            "action_taken": plan.action_taken,
            "needs_otp": plan.needs_otp,
            "escalated": plan.escalated,
            "unanswered_logged": plan.unanswered_logged,
            "verified_bookings": plan.verified_bookings,
            "verified_orders": plan.verified_orders,
        })),
    )
        .into_response()
}

/// `GET /api/v3/support/widget/{public_key}/stream/{session_token}` — real-time SSE replies.
pub async fn public_widget_stream(
    State(st): State<AppState>,
    AxumPath((public_key, session_token)): AxumPath<(String, String)>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(mut r) => {
            r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
            return r;
        }
    };
    let cid = cfg.company_id;
    let valid = st
        .pool
        .read(|db| db.get_support_session_by_token(cid, &session_token))
        .ok()
        .flatten()
        .is_some();
    if !valid {
        return json_err(StatusCode::NOT_FOUND, "unknown support session");
    }
    let target_topic = format!("support_session:{}", session_token.trim());
    let rx = st.tx_live.subscribe();
    let stream = stream::unfold(rx, move |mut rx| {
        let topic = target_topic.clone();
        async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        if ev.company_id == Some(cid) && ev.topic == topic {
                            let sse_ev = Event::default().event("support_reply").data(ev.summary);
                            return Some((Ok::<Event, Infallible>(sse_ev), rx));
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return None,
                }
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default()).into_response()
}

#[derive(Debug, Deserialize)]
pub struct SessionActionBody {
    #[serde(default)]
    pub session_token: Option<String>,
    #[serde(default)]
    pub reason: String,
}

pub async fn public_widget_escalate(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
    Json(b): Json<SessionActionBody>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(mut r) => {
            r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
            return r;
        }
    };
    let cid = cfg.company_id;
    let session = match st.pool.write(|db| {
        db.upsert_support_session(cid, b.session_token.as_deref(), "", "", "", "/", "")
    }) {
        Ok(s) => s,
        Err(e) => return store_err_response(&e),
    };
    let reason = if b.reason.trim().is_empty() {
        "Visitor requested human agent"
    } else {
        b.reason.trim()
    };
    match st.pool.write(|db| db.escalate_support_session(cid, session.id, reason)) {
        Ok(updated) => {
            st.emit_for(cid, "inbox", &format!("Widget session #{} escalated to human", updated.id));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "session_token": updated.session_token, "session": updated })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn public_widget_resolve(
    State(st): State<AppState>,
    AxumPath(public_key): AxumPath<String>,
    Json(b): Json<SessionActionBody>,
) -> Response {
    let cfg = match load_widget_cfg(&st, &public_key) {
        Ok(c) => c,
        Err(mut r) => {
            r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
            return r;
        }
    };
    let cid = cfg.company_id;
    let Some(tok) = b.session_token.as_deref() else {
        return json_err(StatusCode::BAD_REQUEST, "session_token required");
    };
    let Some(sess) = st
        .pool
        .read(|db| db.get_support_session_by_token(cid, tok))
        .ok()
        .flatten()
    else {
        return json_err(StatusCode::NOT_FOUND, "unknown support session");
    };
    match st.pool.write(|db| db.resolve_support_session(cid, sess.id, !sess.escalated_to_human)) {
        Ok(updated) => {
            st.emit_for(cid, "support", &format!("Support session #{} resolved", updated.id));
            (StatusCode::OK, Json(json!({ "ok": true, "session": updated }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

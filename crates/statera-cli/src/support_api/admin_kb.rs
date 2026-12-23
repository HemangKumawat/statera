//! Protected `SupportDesk` admin KB, URL crawler, live-data sync, unanswered queue,
//! widget config, and custom-domain DNS TXT verification handlers.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_store::slice9::FiscalMode;
use statera_store::support_desk::UpdateWidgetConfigInput;

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::support_api::crawler_assist::{crawl_public_url_to_text, try_ollama_embedding};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub async fn api_v3_support_update_config(
    State(st): State<AppState>,
    peer: Option<axum::Extension<axum::extract::ConnectInfo<crate::web::tls::PeerAddr>>>,
    headers: axum::http::HeaderMap,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpdateWidgetConfigInput>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk config") { return resp; }
    let domain_norm = statera_core::support_desk::normalize_host_header(&b.custom_domain);
    if !domain_norm.is_empty() {
        let req_host = headers
            .get(axum::http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(statera_core::support_desk::normalize_host_header)
            .unwrap_or_default();
        let fwd_host = if crate::web::origin_security::peer_is_trusted_proxy(peer.map(|c| c.0.0.0)) {
            statera_core::support_desk::normalize_host_header(
                &crate::web::origin_security::rightmost_header_token(&headers, "x-forwarded-host"),
            )
        } else {
            String::new()
        };
        if (!req_host.is_empty() && domain_norm.eq_ignore_ascii_case(&req_host))
            || (!fwd_host.is_empty() && domain_norm.eq_ignore_ascii_case(&fwd_host))
        {
            return json_err(StatusCode::CONFLICT, "custom_domain cannot collide with the primary instance hostname");
        }
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.update_support_widget_config(cid, &b)) {
        Ok(cfg) => {
            st.emit_for(cid, "support", "Updated SupportDesk widget & portal configuration");
            (StatusCode::OK, Json(json!({ "ok": true, "config": cfg }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct DomainVerifyBody {
    #[serde(default)]
    pub sandbox_confirm: bool,
}

/// `POST /api/v3/support/domain/verify` — verifies DNS TXT `_statera-support-challenge.<domain>`.
pub async fn api_v3_support_verify_domain(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<DomainVerifyBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk domain verify") { return resp; }
    let cid = session.active_company_id;
    let cfg = match st.pool.write(|db| db.ensure_support_widget_config(cid)) {
        Ok(c) => c,
        Err(e) => return store_err_response(&e),
    };
    if cfg.custom_domain.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Configure a custom domain first");
    }
    if b.sandbox_confirm && st.fiscal_mode != FiscalMode::DevSandbox {
        return json_err(
            StatusCode::FORBIDDEN,
            "Sandbox DNS verification is disabled in production; verify via live DNS TXT record",
        );
    }
    let (verified, detail) = if b.sandbox_confirm {
        (
            true,
            "Verified in dev_sandbox mode (production checks live DNS TXT record)".to_owned(),
        )
    } else {
        let expected_tok = cfg.dns_challenge_token.trim();
        let doh_url = format!(
            "https://cloudflare-dns.com/dns-query?name={}&type=TXT",
            cfg.dns_challenge_record
        );
        if !expected_tok.is_empty()
            && let Ok((client, parsed)) =
                pqc_client_for_url(&doh_url, EgressPolicy::PublicHttps, std::time::Duration::from_secs(6)).await
            && let Ok(resp) = client
                .get(parsed)
                .header("accept", "application/dns-json")
                .send()
                .await
            && resp.status().is_success()
            && let Ok(v) = crate::egress::read_response_json_capped::<serde_json::Value>(resp, 256 * 1024, "DoH TXT").await
        {
            let expected_name = cfg.dns_challenge_record.trim().trim_end_matches('.').to_ascii_lowercase();
            let found = v["Status"].as_i64() == Some(0)
                && v["Answer"].as_array().is_some_and(|arr| {
                    arr.iter().any(|a| {
                        a["type"].as_i64() == Some(16)
                            && a["name"]
                                .as_str()
                                .is_some_and(|n| n.trim().trim_end_matches('.').eq_ignore_ascii_case(&expected_name))
                            && a["data"].as_str().is_some_and(|raw| {
                                // Concatenate RFC 1035 quoted TXT strings and require exact token match.
                                let unquoted: String = raw
                                    .trim()
                                    .split('"')
                                    .enumerate()
                                    .filter(|(i, s)| if raw.trim().starts_with('"') { i % 2 == 1 } else { !s.is_empty() })
                                    .map(|(_, s)| s)
                                    .collect();
                                unquoted.trim() == expected_tok
                            })
                    })
                });
            let msg = if found {
                format!("DNS TXT verified for {}", cfg.dns_challenge_record)
            } else {
                format!(
                    "TXT record '{}' does not yet contain '{}'",
                    cfg.dns_challenge_record, cfg.dns_challenge_token
                )
            };
            (found, msg)
        } else {
            (
                false,
                format!(
                    "Could not resolve live DNS TXT for '{}' (add TXT value '{}' and retry)",
                    cfg.dns_challenge_record, cfg.dns_challenge_token
                ),
            )
        }
    };
    match st.pool.write(|db| db.set_support_domain_verified(cid, &cfg.custom_domain, &cfg.dns_challenge_token, verified)) {
        Ok(updated) => (
            StatusCode::OK,
            Json(json!({ "ok": verified, "verified": verified, "error": if verified { "" } else { detail.as_str() }, "detail": detail, "config": updated })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpsertFaqBody {
    pub title: String,
    pub body_text: String,
    #[serde(default = "default_faq_cat")]
    pub category: String,
    #[serde(default)]
    pub source_url: String,
}
fn default_faq_cat() -> String {
    "FAQ".to_owned()
}

pub async fn api_v3_support_kb_faq(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpsertFaqBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk KB") { return resp; }
    if b.title.trim().is_empty() || b.body_text.trim().is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "title and body_text required");
    }
    let cid = session.active_company_id;
    let url = if b.source_url.trim().is_empty() {
        format!(
            "faq://{}",
            b.title
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .take(40)
                .collect::<String>()
        )
    } else {
        b.source_url.trim().to_owned()
    };
    let ollama = st
        .pool
        .read(|db| db.list_service_connectors_status(cid))
        .unwrap_or_default()
        .into_iter()
        .find(|s| s.installed && s.manifest.category == "ai_local");
    let emb = try_ollama_embedding(ollama.as_ref(), &format!("{}\n{}", b.title, b.body_text)).await;
    match st.pool.write(|db| {
        db.upsert_support_kb_doc(
            cid,
            &url,
            &b.title,
            &b.body_text,
            &b.category,
            "faq",
            emb.as_ref().map(|(m, _)| m.as_str()),
            emb.as_ref().map(|(_, v)| v.as_slice()),
        )
    }) {
        Ok(doc_id) => {
            st.emit_for(cid, "support", &format!("Indexed FAQ doc #{doc_id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "doc_id": doc_id, "embedded": emb.is_some() })))
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CrawlUrlBody {
    pub url: String,
    #[serde(default = "default_web_cat")]
    pub category: String,
}
fn default_web_cat() -> String {
    "Website".to_owned()
}

pub async fn api_v3_support_kb_crawl(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CrawlUrlBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk KB crawl") { return resp; }
    let (title, body_text) = match crawl_public_url_to_text(&b.url).await {
        Ok(v) => v,
        Err(reason) => return json_err(StatusCode::BAD_REQUEST, reason),
    };
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_support_kb_doc(cid, b.url.trim(), &title, &body_text, &b.category, "url", None, None)
    }) {
        Ok(doc_id) => {
            st.emit_for(cid, "support", &format!("Crawled URL into KB #{doc_id}"));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "doc_id": doc_id, "title": title, "chars": body_text.len() })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_support_kb_sync_live(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk KB live sync") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.sync_live_business_data_to_kb(cid)) {
        Ok(out) => {
            st.emit_for(cid, "support", &format!("Synced {} live Statera data docs to KB", out.docs_synced));
            (StatusCode::OK, Json(json!({ "ok": true, "sync": out }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct KbSearchBody {
    pub query: String,
    #[serde(default)]
    pub prior_turn: Option<String>,
}

pub async fn api_v3_support_kb_search(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<KbSearchBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk KB search") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| db.search_support_kb_contextual(cid, &b.query, b.prior_turn.as_deref(), None, 6))
    {
        Ok(hits) => (StatusCode::OK, Json(json!({ "ok": true, "hits": hits }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_support_kb_delete(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk KB delete") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.delete_support_kb_doc(cid, id)) {
        Ok(deleted) => (StatusCode::OK, Json(json!({ "ok": deleted }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PromoteFaqBody {
    #[serde(default)]
    pub title: String,
    pub answer_body: String,
    #[serde(default = "default_faq_cat")]
    pub category: String,
}

pub async fn api_v3_support_promote_unanswered(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<PromoteFaqBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk unanswered queue") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.promote_unanswered_to_faq(cid, id, &b.title, &b.answer_body, &b.category))
    {
        Ok(doc_id) => {
            st.emit_for(cid, "support", &format!("Promoted unanswered #{id} -> FAQ #{doc_id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "doc_id": doc_id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_support_dismiss_unanswered(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SupportDesk unanswered queue") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.dismiss_unanswered_question(cid, id)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

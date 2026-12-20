//! Sandboxed HTML email renderer, `'self'` inline `cid:` media server, and SSRF-hardened
//! privacy-stripping remote image proxy (`Phase 29`).

#![forbid(unsafe_code)]

use std::net::IpAddr;

use axum::Json;
use axum::Router;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::mail_sanitize::{sanitize_email_html, url_encode_component};
use statera_pqc::sha3_256_hex;

use crate::transports::dispatcher::build_pqc_http_client;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

const MAX_PROXY_IMAGE_BYTES: usize = 5 * 1024 * 1024;

pub fn mail_media_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/inbox/messages/{id}/render", get(api_v3_inbox_render_html))
        .route("/api/v3/inbox/messages/{id}/cid/{cid}", get(api_v3_inbox_inline_cid))
        .route("/api/v3/inbox/image-proxy", get(api_v3_inbox_image_proxy))
}

fn sign_proxy_url(secret: &str, company_id: u64, url: &str) -> String {
    // Sponge-based SHA3-256 keyed MAC (immune to length-extension attacks).
    let preimage = format!("statera-img-proxy-v1|{secret}|{company_id}|{url}");
    sha3_256_hex(preimage.as_bytes())
}

fn verify_proxy_sig(secret: &str, company_id: u64, url: &str, sig_hex: &str) -> bool {
    let expected = sign_proxy_url(secret, company_id, url);
    let got = sig_hex.trim().to_ascii_lowercase();
    if expected.len() != got.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (a, b) in expected.bytes().zip(got.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_broadcast()
                && !v4.is_documentation()
                && !v4.is_unspecified()
                && !(v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64)
        }
        IpAddr::V6(v6) => {
            !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
                && (v6.segments()[0] & 0xfe00) != 0xfc00
                && (v6.segments()[0] & 0xffc0) != 0xfe80
        }
    }
}

#[derive(Debug, Default, Deserialize)]
struct RenderQuery {
    #[serde(default)]
    load_remote: Option<u8>,
}

async fn api_v3_inbox_render_html(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<RenderQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    if let Err(resp) = deny_venue_scoped(&session, "company inbox HTML reader") {
        return resp;
    }
    let cid = session.active_company_id;
    let load_res = st.pool.read(|db| {
        let msgs = db.list_inbox_messages(cid, 500)?;
        let Some(msg) = msgs.into_iter().find(|m| m.id == id) else {
            return Ok(None);
        };
        let allowed_senders = db.list_calm_mail_image_allowed_senders(cid)?;
        let summary = db.calm_mail_summary_readonly(cid)?;
        let state_row = summary
            .and_then(|s| s.states.into_iter().find(|r| r.message_id == id));
        Ok(Some((msg, allowed_senders, state_row)))
    });

    match load_res {
        Ok(Some((msg, allowed_senders, state_row))) => {
            let bucket = state_row.as_ref().map_or(
                statera_core::calm_mail::MailBucket::Screener,
                |r| r.bucket,
            );
            let sender_key = state_row
                .as_ref()
                .map_or_else(String::new, |r| r.sender_key.clone());
            let bucket_safe_for_auto = matches!(
                bucket,
                statera_core::calm_mail::MailBucket::Imbox
                    | statera_core::calm_mail::MailBucket::TheFeed
                    | statera_core::calm_mail::MailBucket::PaperTrail
            );
            let sender_allowed = bucket_safe_for_auto
                && !sender_key.is_empty()
                && allowed_senders.iter().any(|s| s.eq_ignore_ascii_case(&sender_key));
            let load_remote = q.load_remote == Some(1) || sender_allowed;
            let secret = (*st.webhook_secret).clone();
            let builder = |u: &str| {
                let sig = sign_proxy_url(&secret, cid, u);
                format!(
                    "/api/v3/inbox/image-proxy?url={}&sig={sig}",
                    url_encode_component(u)
                )
            };
            let san = sanitize_email_html(
                &msg.body_html,
                msg.id,
                if load_remote { Some(&builder) } else { None },
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "message_id": msg.id,
                    "has_html": !msg.body_html.trim().is_empty(),
                    "html": san.html,
                    "has_remote_images": san.has_remote_images,
                    "remote_image_count": san.remote_image_count,
                    "stripped_trackers": san.stripped_trackers,
                    "remote_loaded": load_remote,
                    "sender_allowed": sender_allowed,
                })),
            )
                .into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, format!("message #{id} not found")),
        Err(e) => store_err_response(&e),
    }
}

async fn api_v3_inbox_inline_cid(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath((id, cid_param)): AxumPath<(u64, String)>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    if let Err(resp) = deny_venue_scoped(&session, "company inbox inline media") {
        return resp;
    }
    let company_id = session.active_company_id;
    match st
        .pool
        .read(|db| db.get_inbox_inline_media(company_id, id, &cid_param))
    {
        Ok(Some(media)) => {
            let ct = HeaderValue::from_str(&media.content_type)
                .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, ct),
                    (
                        header::CACHE_CONTROL,
                        HeaderValue::from_static("private, max-age=86400"),
                    ),
                    (
                        header::X_CONTENT_TYPE_OPTIONS,
                        HeaderValue::from_static("nosniff"),
                    ),
                ],
                media.bytes,
            )
                .into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "inline image not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ImageProxyQuery {
    url: String,
    sig: String,
}

async fn api_v3_inbox_image_proxy(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<ImageProxyQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    if let Err(resp) = deny_venue_scoped(&session, "company inbox image proxy") {
        return resp;
    }
    let cid = session.active_company_id;
    let url_str = q.url.trim();
    if !verify_proxy_sig(&st.webhook_secret, cid, url_str, &q.sig) {
        return json_err(StatusCode::FORBIDDEN, "invalid image proxy signature");
    }
    let Ok(parsed) = reqwest::Url::parse(url_str) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid image URL");
    };
    if !matches!(parsed.scheme(), "https" | "http") {
        return json_err(StatusCode::BAD_REQUEST, "only http/https images are allowed");
    }
    let Some(host) = parsed.host_str() else {
        return json_err(StatusCode::BAD_REQUEST, "missing image host");
    };
    let port = parsed.port_or_known_default().unwrap_or(443);
    // Strict SSRF check: resolve DNS and refuse all private/loopback/link-local/CGNAT targets.
    let Ok(addrs) = tokio::net::lookup_host((host, port)).await else {
        return json_err(StatusCode::BAD_GATEWAY, "image host resolution failed");
    };
    let resolved: Vec<std::net::SocketAddr> = addrs.collect();
    if resolved.is_empty() || !resolved.iter().all(|a| is_public_ip(a.ip())) {
        return json_err(StatusCode::FORBIDDEN, "refusing private/local image proxy target");
    }
    let Ok(client) = build_pqc_http_client() else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "HTTP client init failed");
    };
    let Ok(Ok(resp)) = tokio::time::timeout(
        std::time::Duration::from_secs(12),
        client
            .get(parsed)
            .header(header::USER_AGENT, "Statera-Privacy-Image-Proxy/1.0")
            .header(header::ACCEPT, "image/avif,image/webp,image/png,image/jpeg,image/gif,*/*;q=0.1")
            .send(),
    )
    .await else {
        return json_err(StatusCode::BAD_GATEWAY, "upstream image fetch failed");
    };
    if !resp.status().is_success() {
        return json_err(StatusCode::BAD_GATEWAY, "upstream image rejected");
    }
    let ct_raw = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !ct_raw.starts_with("image/") || ct_raw.contains("svg") {
        return json_err(StatusCode::UNSUPPORTED_MEDIA_TYPE, "non-raster image blocked");
    }
    if resp.content_length().is_some_and(|n| n > u64::try_from(MAX_PROXY_IMAGE_BYTES).unwrap_or(u64::MAX)) {
        return json_err(StatusCode::PAYLOAD_TOO_LARGE, "image exceeds 5 MiB limit");
    }
    let Ok(bytes) = resp.bytes().await else {
        return json_err(StatusCode::BAD_GATEWAY, "image body read failed");
    };
    if bytes.is_empty() || bytes.len() > MAX_PROXY_IMAGE_BYTES {
        return json_err(StatusCode::PAYLOAD_TOO_LARGE, "image size out of bounds");
    }
    let ct_hdr = HeaderValue::from_str(&ct_raw)
        .unwrap_or_else(|_| HeaderValue::from_static("image/png"));
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, ct_hdr),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=3600"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        bytes,
    )
        .into_response()
}

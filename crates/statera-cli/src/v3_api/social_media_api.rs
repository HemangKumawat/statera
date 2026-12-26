//! Social Autopilot Direct Image Upload (`POST/GET /api/v3/social-autopilot/media`)
//! and 1-Click Social Publishing Bridge Connection (`POST /api/v3/social-autopilot/bridge`).

use std::path::PathBuf;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_store::connectors_store::save_connector_secret_0600;

use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_external_fiscal, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

const MAX_SOCIAL_MEDIA_BYTES: usize = 10 * 1024 * 1024;

fn sniff_image_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8 && bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some(("png", "image/png"));
    }
    if bytes.len() >= 3 && bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(("jpg", "image/jpeg"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some(("gif", "image/gif"));
    }
    None
}

fn social_media_dir(st: &AppState, company_id: u64) -> PathBuf {
    vault_dir_for_db(&st.db_path).join("social-media").join(format!("co_{company_id}"))
}

fn valid_media_id(id: &str) -> Option<&'static str> {
    let (stem, ext) = id.split_once('.')?;
    if stem.len() < 16 || stem.len() > 64 || !stem.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    match ext {
        "png" => Some("image/png"),
        "jpg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

pub async fn api_social_upload_media(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "social autopilot media upload") { return r; }
    if let Err(r) = deny_external_fiscal(&session, "social autopilot media upload") { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.is_module_enabled(cid, "social-autopilot")) {
        Ok(true) => {}
        Ok(false) => return json_err(StatusCode::FORBIDDEN, "Module 'social-autopilot' is disabled"),
        Err(e) => return store_err_response(&e),
    }
    if body.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Uploaded image file is empty");
    }
    if body.len() > MAX_SOCIAL_MEDIA_BYTES {
        return json_err(StatusCode::PAYLOAD_TOO_LARGE, "Image exceeds 10 MiB limit");
    }
    let Some((ext, content_type)) = sniff_image_type(&body) else {
        return json_err(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Only PNG, JPEG, WEBP, and GIF images are supported");
    };
    let Ok(tok) = statera_pqc::random_token_hex(16) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "CSPRNG unavailable");
    };
    let id = format!("{tok}.{ext}");
    let dir = social_media_dir(&st, cid);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("failed creating media dir: {e}"));
    }
    if let Err(e) = std::fs::write(dir.join(&id), &body) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("failed writing media file: {e}"));
    }
    (StatusCode::OK, Json(json!({
        "ok": true,
        "id": id,
        "media_url": format!("/api/v3/social-autopilot/media/{id}"),
        "content_type": content_type,
        "bytes": body.len(),
    }))).into_response()
}

pub async fn api_social_get_media(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Social media access requires Owner or Manager role");
    }
    if let Err(r) = deny_venue_scoped(&session, "social autopilot media") { return r; }
    if let Err(r) = deny_external_fiscal(&session, "social autopilot media") { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.is_module_enabled(cid, "social-autopilot")) {
        Ok(true) => {}
        Ok(false) => return json_err(StatusCode::FORBIDDEN, "Module 'social-autopilot' is disabled"),
        Err(e) => return store_err_response(&e),
    }
    let Some(content_type) = valid_media_id(&id) else {
        return json_err(StatusCode::BAD_REQUEST, "Invalid media identifier");
    };
    let path = social_media_dir(&st, cid).join(&id);
    let Ok(bytes) = std::fs::read(&path) else {
        return json_err(StatusCode::NOT_FOUND, "Media file not found");
    };
    let mut hdrs = HeaderMap::new();
    if let Ok(v) = content_type.parse() { hdrs.insert(header::CONTENT_TYPE, v); }
    if let Ok(v) = "nosniff".parse() { hdrs.insert(header::X_CONTENT_TYPE_OPTIONS, v); }
    if let Ok(v) = "private, max-age=3600".parse() { hdrs.insert(header::CACHE_CONTROL, v); }
    (StatusCode::OK, hdrs, bytes).into_response()
}

#[derive(Debug, Deserialize)]
pub struct SocialBridgeConnectBody {
    pub api_key: String,
    #[serde(default)]
    pub endpoint_url: String,
    #[serde(default)]
    pub integration_id: String,
}

pub async fn api_social_connect_bridge(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SocialBridgeConnectBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Connecting a social publishing bridge requires unscoped Owner role");
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.is_module_enabled(cid, "social-autopilot")) {
        Ok(true) => {}
        Ok(false) => return json_err(StatusCode::FORBIDDEN, "Module 'social-autopilot' is disabled"),
        Err(e) => return store_err_response(&e),
    }
    let key = b.api_key.trim();
    if key.len() < 6 || key.chars().any(char::is_control) {
        return json_err(StatusCode::BAD_REQUEST, "Valid Social Publishing Bridge API Key is required");
    }
    let ep = b.endpoint_url.trim().to_owned();
    if ep.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Social Publishing Bridge endpoint URL is required");
    }
    if let Err(msg) = crate::egress::validate_egress_url(&ep, crate::egress::EgressPolicy::ConnectorOrLocal) {
        return json_err(StatusCode::BAD_REQUEST, format!("Invalid social bridge endpoint: {msg}"));
    }
    let vault_dir = vault_dir_for_db(&st.db_path);
    if let Err(e) = save_connector_secret_0600(&vault_dir, cid, "social-bridge", key) {
        return store_err_response(&e);
    }
    let cfg_json = json!({ "endpoint_url": ep, "integration_id": b.integration_id.trim() }).to_string();
    let manifest = statera_core::service_connectors::ServiceConnectorManifest {
        slug: "social-bridge".to_owned(),
        name: "Social Publishing Bridge".to_owned(),
        category: "messaging".to_owned(),
        auth_mode: "api_key".to_owned(),
        version: "1.0.0".to_owned(),
        cli_binary: String::new(),
        endpoint_url: ep.clone(),
        default_model: String::new(),
        config_fields: vec!["endpoint_url".to_owned(), "integration_id".to_owned()],
        notes: "Live external social publishing bridge (webhook/REST compatible API)".to_owned(),
        github_path: String::new(),
    };
    match st.pool.write(|db| {
        db.upsert_service_connector(cid, &manifest, "builtin", &ep, &cfg_json, true, false, true)?;
        Ok(())
    }) {
        Ok(()) => {
            st.emit_for(cid, "social_autopilot", "Connected live social publishing bridge");
            (StatusCode::OK, Json(json!({ "ok": true, "connected": true, "endpoint_url": ep }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

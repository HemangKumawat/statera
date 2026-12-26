//! Installable PWA App Shell, Cross-Computer Synced Adaptive UI Surfaces, and
//! Live Multi-Device LAN Sync Status API.
//!
//! - Public PWA shell: `GET /manifest.webmanifest`, `GET /sw.js`, `GET /icon.svg`
//! - `GET|PUT|DELETE /api/v3/ui/surfaces/{route}` — cross-device synced Bento & LLM adaptive layouts
//! - `GET /api/v3/sync/status` — live LAN URLs, connected peer devices (RAM), ledger tip & sync seq

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};
use crate::web::blackbox_ring::discover_lan_ipv4s;

const PWA_ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <rect width="128" height="128" rx="28" fill="#111214"/>
  <text x="64" y="84" text-anchor="middle" font-family="Inter,system-ui,sans-serif" font-weight="800" font-size="68" fill="#ffffff">S</text>
  <rect x="86" y="86" width="22" height="22" rx="6" fill="#c81e3a"/>
</svg>"##;

const DEFAULT_THEME_COLOR: &str = "#1E5B53";

const PWA_SW_JS: &str = r"const CACHE = 'statera-shell-v2';
self.addEventListener('install', (e) => {
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(['/', '/manifest.webmanifest', '/icon.svg'])).catch(() => {}));
  self.skipWaiting();
});
self.addEventListener('activate', (e) => {
  e.waitUntil(caches.keys().then((ks) => Promise.all(ks.filter((k) => k !== CACHE).map((k) => caches.delete(k)))));
  self.clients.claim();
});
self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  if (url.origin !== self.location.origin) return;
  if (e.request.method !== 'GET') return;
  const p = url.pathname;
  if (
    p === '/up' || p === '/health' || p === '/llms.txt' || p === '/sw.js' ||
    p === '/w.js' || p === '/t.js' || p === '/reserve.js' || p === '/order.js' || p === '/widget.js' ||
    p.startsWith('/api/') || p.startsWith('/json/') || p.startsWith('/widget/') ||
    p.startsWith('/web/') || p.startsWith('/webhooks/')
  ) return;
  e.respondWith(
    fetch(e.request)
      .then((res) => {
        if (res.ok && (p === '/' || p.startsWith('/assets/'))) {
          const copy = res.clone();
          caches.open(CACHE).then((c) => c.put(e.request, copy)).catch(() => {});
        }
        return res;
      })
      .catch(() => caches.match(e.request).then((m) => {
        if (m) return m;
        if (e.request.mode === 'navigate') return caches.match('/');
        return Response.error();
      }))
  );
});
";

pub fn attach_pwa_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/manifest.webmanifest", get(serve_pwa_manifest))
        .route("/sw.js", get(serve_pwa_sw))
        .route("/icon.svg", get(serve_pwa_icon))
        .route("/api/v2/public/branding", get(super::mahnung_einvoice_api::api_v2_public_branding))
}

pub fn pwa_and_surface_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v3/ui/surfaces/{route}",
            get(api_ui_surface_get)
                .put(api_ui_surface_put)
                .delete(api_ui_surface_delete),
        )
        .route("/api/v3/sync/status", get(api_sync_status))
}

pub(crate) fn require_any_workspace_role(
    session: &statera_store::auth::AuthenticatedSession,
) -> Result<(), axum::response::Response> {
    if enforce_cedar(session, Action::ReadLedger, false).is_ok()
        || enforce_cedar(session, Action::RingPos, false).is_ok()
        || enforce_cedar(session, Action::TakeOrder, false).is_ok()
        || enforce_cedar(session, Action::ViewKds, false).is_ok()
        || enforce_cedar(session, Action::BookTable, false).is_ok()
        || matches!(
            session.role,
            Role::Cleaner | Role::Technician | Role::LabTechnician | Role::TempWorker
        )
    {
        Ok(())
    } else {
        Err(json_err(StatusCode::FORBIDDEN, "Workspace authentication required"))
    }
}

async fn serve_pwa_manifest(State(st): State<AppState>) -> impl IntoResponse {
    let (branding, enabled_mods) = st
        .pool
        .read(|db| {
            let b = db.get_primary_public_branding().ok();
            let mods = db.list_company_modules(1).map(|m| m.enabled_ids).unwrap_or_default();
            Ok((b, mods))
        })
        .unwrap_or_else(|_| (None, Vec::new()));
    let has_mod = |id: &str| enabled_mods.iter().any(|m| m == id);
    let org_name = branding.as_ref().map(|b| b.name.trim()).filter(|s| !s.is_empty()).unwrap_or("Statera");
    let display_name = if org_name.eq_ignore_ascii_case("Statera") {
        "Statera - Modular Self-Hosted Business OS".to_owned()
    } else {
        format!("{org_name} - Statera")
    };
    let short_name: String = org_name.chars().take(16).collect();
    let theme_color = branding
        .as_ref()
        .map(|b| b.brand_color.trim())
        .filter(|c| c.starts_with('#') && c.len() == 7)
        .unwrap_or(DEFAULT_THEME_COLOR);
    let mut shortcuts = Vec::new();
    if has_mod("inbox-crm") {
        shortcuts.push(json!({ "name": "Inbox", "short_name": "Inbox", "url": "/?view=inbox", "icons": [{ "src": "/icon.svg", "sizes": "any" }] }));
    }
    if has_mod("hospitality-pos") {
        shortcuts.push(json!({ "name": "POS & Floor", "short_name": "POS", "url": "/?view=pos", "icons": [{ "src": "/icon.svg", "sizes": "any" }] }));
    }
    if enabled_mods.iter().any(|m| m.starts_with("ngo-")) {
        shortcuts.push(json!({ "name": "Nonprofit Hub", "short_name": "NGO", "url": "/?view=ngo", "icons": [{ "src": "/icon.svg", "sizes": "any" }] }));
    }
    if has_mod("science-lab-ops") {
        shortcuts.push(json!({ "name": "Science Lab", "short_name": "Lab", "url": "/?view=science", "icons": [{ "src": "/icon.svg", "sizes": "any" }] }));
    }
    shortcuts.push(json!({ "name": "Accounting", "short_name": "Books", "url": "/?view=accounting", "icons": [{ "src": "/icon.svg", "sizes": "any" }] }));
    shortcuts.push(json!({ "name": "Ask & Build", "short_name": "Studio", "url": "/?studio=1", "icons": [{ "src": "/icon.svg", "sizes": "any" }] }));
    let manifest = json!({
        "name": display_name,
        "short_name": short_name,
        "description": "Verified, self-hosted, real-time synced accounting, CRM, operations & adaptive workspace.",
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "orientation": "any",
        "background_color": "#F7F6F2",
        "theme_color": theme_color,
        "icons": [
            { "src": "/icon.svg", "sizes": "any", "type": "image/svg+xml", "purpose": "any maskable" }
        ],
        "shortcuts": shortcuts,
    });
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/manifest+json; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        manifest.to_string(),
    )
}

async fn serve_pwa_sw() -> impl IntoResponse {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        PWA_SW_JS,
    )
}

async fn serve_pwa_icon() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
        PWA_ICON_SVG,
    )
}

#[derive(Debug, Deserialize)]
struct SurfaceQuery {
    #[serde(default)]
    scope: Option<String>,
}

async fn api_ui_surface_get(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(route): AxumPath<String>,
    Query(q): Query<SurfaceQuery>,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    if let Err(resp) = crate::web::auth::deny_external_fiscal(&session, "workspace adaptive surfaces") {
        return resp;
    }
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role cannot read workspace adaptive surfaces");
    }
    if route.trim() == "__plugin_sources__"
        && (session.role != Role::Owner || !session.allowed_venues.is_empty())
    {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may inspect saved plugin server sources");
    }
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| db.get_adaptive_surface(cid, &session.user_email, &route, q.scope.as_deref()))
    {
        Ok(surface) => (StatusCode::OK, Json(json!({ "ok": true, "surface": surface }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct SurfacePutBody {
    #[serde(default = "default_user_scope")]
    scope: String,
    surface: Value,
}

fn default_user_scope() -> String {
    "user".to_owned()
}

async fn api_ui_surface_put(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(route): AxumPath<String>,
    Json(b): Json<SurfacePutBody>,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    if let Err(resp) = crate::web::auth::deny_external_fiscal(&session, "workspace adaptive surfaces") {
        return resp;
    }
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role cannot mutate workspace UI layouts");
    }
    let cid = session.active_company_id;
    let clean_route = route.trim();
    if clean_route == "__plugin_sources__" {
        if session.role != Role::Owner || !session.allowed_venues.is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may manage saved plugin server sources");
        }
        if b.scope != "company" {
            return json_err(StatusCode::BAD_REQUEST, "Saved plugin sources must use company scope");
        }
    }
    let owner_email = if b.scope == "company" {
        if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager can save a shared team layout");
        }
        ""
    } else {
        session.user_email.as_str()
    };
    match st
        .pool
        .write(|db| db.upsert_adaptive_surface(cid, owner_email, clean_route, &b.surface, &session.user_email))
    {
        Ok(saved) => {
            st.emit_for(
                cid,
                "ui_surface",
                &format!("Synced {} layout for '{clean_route}'", saved.scope),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "surface": saved }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_ui_surface_delete(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(route): AxumPath<String>,
    Query(q): Query<SurfaceQuery>,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    if let Err(resp) = crate::web::auth::deny_external_fiscal(&session, "workspace adaptive surfaces") {
        return resp;
    }
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role cannot reset workspace UI layouts");
    }
    let cid = session.active_company_id;
    let clean_route = route.trim();
    if clean_route == "__plugin_sources__" {
        if session.role != Role::Owner || !session.allowed_venues.is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may remove saved plugin server sources");
        }
        if q.scope.as_deref() != Some("company") {
            return json_err(StatusCode::BAD_REQUEST, "Saved plugin sources require scope=company");
        }
    }
    let owner_email = if q.scope.as_deref() == Some("company") {
        if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager can reset a shared team layout");
        }
        ""
    } else {
        session.user_email.as_str()
    };
    match st.pool.write(|db| db.delete_adaptive_surface(cid, owner_email, clean_route)) {
        Ok(deleted) => {
            st.emit_for(cid, "ui_surface", &format!("Reset layout for '{clean_route}'"));
            (StatusCode::OK, Json(json!({ "ok": true, "deleted": deleted }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_sync_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(resp) = require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let is_admin = matches!(session.role, Role::Owner | Role::Manager) && session.allowed_venues.is_empty();
    let peers = if is_admin { st.blackbox_ring.peers_for_company(cid) } else { Vec::new() };
    let host_hdr = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("127.0.0.1:8080");
    let scheme = if st.tls_enabled { "https" } else { "http" };
    let port_part = if let Some(rest) = host_hdr.strip_prefix('[') {
        rest.split_once("]:").map(|(_, p)| p)
    } else {
        host_hdr.rsplit_once(':').map(|(_, p)| p)
    }
    .and_then(|p| p.trim().parse::<u16>().ok())
    .map(|p| p.to_string());
    let host_only = host_hdr.strip_prefix('[').and_then(|r| r.split_once(']').map(|(h, _)| h))
        .unwrap_or_else(|| host_hdr.split(':').next().unwrap_or(host_hdr));
    let is_loopback_bind = matches!(host_only, "127.0.0.1" | "::1" | "localhost")
        || std::env::var("STATERA_BIND_ADDR").is_ok_and(|b| b.starts_with("127.0.0.1") || b.starts_with("[::1]"));
    let in_container = std::path::Path::new("/.dockerenv").exists() || std::path::Path::new("/run/.containerenv").exists();
    let (lan_urls, hostname_urls) = if is_admin {
        let ips: Vec<String> = discover_lan_ipv4s()
            .iter()
            .map(|ip| match port_part.as_deref() {
                Some(p) => format!("{scheme}://{ip}:{p}"),
                None => format!("{scheme}://{ip}"),
            })
            .collect();
        let mut hosts = Vec::new();
        if let Ok(pub_u) = std::env::var("STATERA_PUBLIC_URL") {
            let trimmed = pub_u.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                hosts.push(trimmed.to_owned());
            }
        }
        if !in_container && let Ok(hn) = std::fs::read_to_string("/etc/hostname") {
            let clean = hn.trim();
            let looks_like_container_id = clean.len() == 12 && clean.bytes().all(|b| b.is_ascii_hexdigit());
            if !clean.is_empty() && !looks_like_container_id && clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
                let mdns = if clean.contains('.') { clean.to_owned() } else { format!("{clean}.local") };
                let u = match port_part {
                    Some(p) => format!("{scheme}://{mdns}:{p}"),
                    None => format!("{scheme}://{mdns}"),
                };
                if !hosts.contains(&u) {
                    hosts.push(u);
                }
            }
        }
        (ips, hosts)
    } else {
        (Vec::new(), Vec::new())
    };
    let origin_url = format!("{scheme}://{host_hdr}");
    let qr_target = hostname_urls
        .first()
        .or_else(|| lan_urls.first())
        .cloned()
        .unwrap_or_else(|| origin_url.clone());
    let lan_qr_svg = if is_admin {
        statera_core::banking::render_qr_svg_with_label(&qr_target, 180, "Statera LiveSync QR").unwrap_or_default()
    } else {
        String::new()
    };
    let bind_warning = if is_loopback_bind && hostname_urls.is_empty() {
        Some("Server is currently accessed via loopback (127.0.0.1 / localhost). To connect tablets or phones on your LAN, bind 0.0.0.0 behind HTTPS/Tailscale and set STATERA_PUBLIC_URL.")
    } else {
        None
    };
    let tip = match st.pool.read(statera_store::db::StateraDb::verify_tip_fast) {
        Ok(t) => t,
        Err(e) => return store_err_response(&e),
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "company_id": cid,
            "user_email": session.user_email,
            "sync_seq": st.current_seq(),
            "ledger_tip_ok": tip.0,
            "ledger_entries": tip.1,
            "connected_peers": peers,
            "connected_peer_count": peers.len(),
            "origin_url": origin_url,
            "lan_urls": lan_urls,
            "hostname_urls": hostname_urls,
            "lan_qr_svg": lan_qr_svg,
            "bind_warning": bind_warning,
            "passkey_origin_hint": "WebAuthn Passkeys & PWA install require HTTPS on a real hostname (e.g. Tailscale MagicDNS, *.local mDNS with TLS, or reverse-proxy domain) or localhost — raw http://<LAN-IP> cannot bind Passkeys.",
            "pwa_installable": true,
            "auto_sync_transport": "sse+reconnect-catchup",
        })),
    )
        .into_response()
}

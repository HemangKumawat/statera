//! Public Native Delivery Platform Webhooks (`Lieferando`, `Wolt`, `Uber Eats`, `Glovo`,
//! `Bolt Food`, `Deliveroo`, `DoorDash`) & Direct €0-Commission Ordering (`/order` + `/order.js`).

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use statera_core::delivery::DeliveryPlatform;
use statera_store::db::StoreError;
use statera_store::delivery_store::DirectOrderReq;

use crate::v3_api::delivery_ops_api::{
    api_delivery_accept_order, api_delivery_advance_status, api_delivery_overview,
    api_delivery_pause_channels, api_delivery_reconcile, api_delivery_simulate_webhook,
    api_delivery_sync_menu, api_delivery_upsert_channel,
};
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

/// 1-line zero-commission embeddable Direct Online Ordering widget (`GET /order.js`).
pub async fn api_order_embed_js() -> impl IntoResponse {
    let js = r"(function(){
  var s = document.currentScript;
  var base = s && s.src ? new URL(s.src).origin : window.location.origin;
  var venue = (s && s.getAttribute('data-venue')) || '';
  var company = (s && s.getAttribute('data-company')) || '';
  var height = (s && s.getAttribute('data-height')) || '780';
  var iframe = document.createElement('iframe');
  iframe.src = base + '/order?embed=1' + (venue ? '&venue=' + encodeURIComponent(venue) : '') + (company ? '&company=' + encodeURIComponent(company) : '');
  iframe.style.width = '100%';
  iframe.style.minHeight = height + 'px';
  iframe.style.border = '0';
  iframe.style.borderRadius = '12px';
  iframe.title = 'Statera Direct Online Ordering (€0 Commission)';
  iframe.loading = 'lazy';
  if (s && s.parentNode) s.parentNode.insertBefore(iframe, s.nextSibling);
})();";
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::HeaderName::from_static("cross-origin-resource-policy"), "cross-origin"),
        ],
        js,
    )
}

/// JET Connect / Lieferando `aliveUrl` keep-alive probe (`GET /api/v3/webhooks/delivery/alive`).
pub async fn api_delivery_webhook_alive() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "status": "alive", "engine": "statera-delivery-v1" })),
    )
}

fn extract_platform_signature(
    platform: DeliveryPlatform,
    headers: &HeaderMap,
) -> (Option<&str>, Option<&str>) {
    let h = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let sig = match platform {
        DeliveryPlatform::UberEats => h("x-uber-signature"),
        DeliveryPlatform::Wolt => h("wolt-signature").or_else(|| h("x-wolt-signature")),
        DeliveryPlatform::Lieferando => {
            h("x-lieferando-signature").or_else(|| h("x-flyt-signature")).or_else(|| h("x-jet-signature"))
        }
        DeliveryPlatform::Glovo => h("x-glovo-signature"),
        DeliveryPlatform::BoltFood => h("x-bolt-signature"),
        DeliveryPlatform::Deliveroo => h("x-deliveroo-hmac-sha256"),
        DeliveryPlatform::DoorDash => h("x-doordash-signature"),
        _ => h("x-statera-signature").or_else(|| h("x-delivery-signature")),
    }
    .or_else(|| h("x-statera-signature"));

    let api_key = h("x-flyt-api-key")
        .or_else(|| h("x-api-key"))
        .or_else(|| h("authorization"));
    (sig, api_key)
}

/// Real native inbound webhook endpoint for Lieferando, Wolt, Uber Eats, Glovo, Bolt Food,
/// Deliveroo, `DoorDash`, and Custom webhooks:
/// `POST /api/v3/webhooks/delivery/{platform}/{store_id}`
pub async fn api_delivery_webhook_ingest(
    State(st): State<AppState>,
    AxumPath((platform_slug, store_id)): AxumPath<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let Some(platform) = DeliveryPlatform::parse_slug(&platform_slug) else {
        return json_err(StatusCode::BAD_REQUEST, format!("Unknown delivery platform '{platform_slug}'"));
    };
    let (sig_hdr, key_hdr) = extract_platform_signature(platform, &headers);
    let sig_owned = sig_hdr.map(str::to_owned);
    let key_owned = key_hdr.map(str::to_owned);
    // Read-first signature & enabled check BEFORE acquiring the writer lock; uniform 401 prevents store/state oracle.
    let auth_ok = st
        .pool
        .read(|db| db.verify_delivery_webhook_auth(platform, &store_id, &body, sig_owned.as_deref(), key_owned.as_deref()))
        .unwrap_or(false);
    if !auth_ok {
        return json_err(StatusCode::UNAUTHORIZED, "invalid delivery webhook signature");
    }
    let fiscal = st.fiscal_mode;
    match st.pool.write(|db| {
        db.ingest_delivery_webhook(
            platform,
            &store_id,
            &body,
            sig_owned.as_deref(),
            key_owned.as_deref(),
            fiscal,
        )
    }) {
        Ok((order, duplicate)) => {
            if !duplicate {
                st.emit_for_venue(
                    order.company_id,
                    &order.venue_name,
                    "delivery",
                    &format!("New {} order {}", order.platform.to_uppercase(), order.display_code),
                );
            }
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "duplicate": duplicate,
                    "order": order,
                })),
            )
                .into_response()
        }
        Err(StoreError::Forbidden(m)) => json_err(StatusCode::UNAUTHORIZED, m),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PublicMenuQuery {
    #[serde(default)]
    pub venue: String,
    #[serde(default, alias = "company_id")]
    pub company: Option<u64>,
}

/// Public Direct €0-Commission Online Ordering Menu (`GET /api/v3/public/order/menu`).
pub async fn api_public_order_menu(
    State(st): State<AppState>,
    Query(q): Query<PublicMenuQuery>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, q.company) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["delivery-aggregators", "hospitality-pos"]) {
        return r;
    }
    match st.pool.read(|db| {
        let comp = db.get_company(cid).ok();
        let channels = db.list_delivery_channels(cid)?;
        let req_venue = q.venue.trim();
        let direct = if !req_venue.is_empty() && !req_venue.eq_ignore_ascii_case("ALL") {
            channels.iter().find(|c| c.platform == "direct" && c.venue_name.eq_ignore_ascii_case(req_venue))
                .or_else(|| channels.iter().find(|c| c.platform == "direct"))
                .cloned()
        } else {
            channels.iter().find(|c| c.platform == "direct").cloned()
        };
        let now_u = u64::try_from(chrono::Utc::now().timestamp().max(0)).unwrap_or(0);
        let paused = direct
            .as_ref()
            .is_some_and(|c| !c.enabled || now_u < c.paused_until_unix);
        let mut items = db.list_menu_items(cid)?;
        let venues: Vec<String> = items
            .iter()
            .map(|m| m.venue_name.clone())
            .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("ALL"))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if !req_venue.is_empty() && !req_venue.eq_ignore_ascii_case("ALL") {
            items.retain(|m| m.venue_name.is_empty() || m.venue_name.eq_ignore_ascii_case("ALL") || m.venue_name.eq_ignore_ascii_case(req_venue));
        }
        Ok((comp, venues, items, paused, direct))
    }) {
        Ok((comp, venues, items, paused, direct)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "company_name": comp.map_or_else(|| "Statera Kitchen".to_owned(), |c| c.name),
                "venues": venues,
                "items": items,
                "paused": paused,
                "pause_reason": direct.as_ref().map_or("", |c| c.pause_reason.as_str()),
                "default_prep_mins": direct.as_ref().map_or(25, |c| c.default_prep_mins),
                "commission_pct": 0,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Public Direct €0-Commission Order Placement (`POST /api/v3/public/order/place`).
pub async fn api_public_order_place(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    Json(req): Json<DirectOrderReq>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["delivery-aggregators", "hospitality-pos"]) {
        return r;
    }
    let fiscal = st.fiscal_mode;
    match st
        .pool
        .write(|db| db.place_direct_delivery_order(cid, &req, fiscal))
    {
        Ok(order) => {
            let checkout_token = order.external_order_id.clone();
            st.emit_for_venue(
                order.company_id,
                &order.venue_name,
                "delivery",
                &format!("New DIRECT €0 order {}", order.display_code),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "order": order,
                    "checkout_token": checkout_token,
                    "commission_saved_minor": u64::try_from((u128::from(order.gross_total_minor) * 3000 + 5000) / 10_000).unwrap_or(u64::MAX),
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_delivery_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/order", get(crate::v2_api::serve_embeddable_spa_index))
        .route("/order.js", get(api_order_embed_js))
        .route("/api/v3/webhooks/delivery/alive", get(api_delivery_webhook_alive))
        .route(
            "/api/v3/webhooks/delivery/{platform}/{store_id}",
            post(api_delivery_webhook_ingest),
        )
        .route("/api/v3/public/order/menu", get(api_public_order_menu))
        .route("/api/v3/public/order/place", post(api_public_order_place))
}

pub fn attach_delivery_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/delivery/overview", get(api_delivery_overview))
        .route("/api/v3/delivery/channels", post(api_delivery_upsert_channel))
        .route("/api/v3/delivery/channels/pause", post(api_delivery_pause_channels))
        .route(
            "/api/v3/delivery/channels/{id}/sync-menu",
            post(api_delivery_sync_menu),
        )
        .route(
            "/api/v3/delivery/orders/{id}/accept",
            post(api_delivery_accept_order),
        )
        .route(
            "/api/v3/delivery/orders/{id}/status",
            post(api_delivery_advance_status),
        )
        .route(
            "/api/v3/delivery/simulate/{platform}",
            post(api_delivery_simulate_webhook),
        )
        .route(
            "/api/v3/delivery/settlements/reconcile",
            post(api_delivery_reconcile),
        )
}

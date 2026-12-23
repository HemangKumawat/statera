//! Staff & Owner Delivery Hub APIs (Overview, Channel Config, Kitchen Busy Pause,
//! Master Menu Push, Order Accept/Status, Sandbox Simulator & Payout Reconciliation).

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::delivery::{
    BUILTIN_DELIVERY_DRIVERS, DeliveryPlatform, sample_native_webhook_payload,
};
use statera_core::omarchy_workflows::can_access_module_endpoint;
use statera_core::pos::TseStamp;
use statera_store::delivery_store::{DeliveryReconcileReq, DeliveryUpsertChannelReq};
use statera_store::slice9::FiscalMode;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct DeliveryOverviewQuery {
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub venue: String,
}

fn require_delivery_module(st: &AppState, cid: u64) -> Result<(), axum::response::Response> {
    let enabled = st
        .pool
        .read(|db| db.is_module_enabled(cid, "delivery-aggregators"))
        .unwrap_or(false);
    if !can_access_module_endpoint(false, enabled) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'delivery-aggregators' is disabled for this company. Install it in App Store.",
        ));
    }
    Ok(())
}

/// `GET /api/v3/delivery/overview` — accessible to Owner, Manager, `WaiterPos`, `OrderTaker`, `KitchenKds`.
/// Strips financial settlements & webhook secrets for floor staff (`zero-leakage`).
pub async fn api_delivery_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<DeliveryOverviewQuery>,
) -> impl IntoResponse {
    if matches!(session.role, Role::Betriebspruefer | Role::TaxAdvisor | Role::AiAgent) {
        return json_err(StatusCode::FORBIDDEN, "External fiscal / AI agent scope excludes delivery customer PII");
    }
    if enforce_cedar(&session, Action::TakeOrder, false).is_err()
        && enforce_cedar(&session, Action::ViewKds, false).is_err()
        && enforce_cedar(&session, Action::ExportPii, false).is_err()
    {
        return json_err(StatusCode::FORBIDDEN, "Delivery hub requires POS, KDS, or Owner/Manager access");
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) {
        return resp;
    }
    let can_see_finance = matches!(session.role, Role::Owner | Role::Manager | Role::TaxAdvisor);
    let allowed_venues = session.allowed_venues;
    let plat_f = if q.platform.trim().is_empty() || q.platform == "ALL" {
        None
    } else {
        Some(q.platform.trim().to_owned())
    };
    let venue_f = if q.venue.trim().is_empty() || q.venue == "ALL" {
        None
    } else {
        Some(q.venue.trim().to_owned())
    };
    match st.pool.read(|db| {
        let mut channels = db.list_delivery_channels(cid)?;
        let mut orders = db.list_delivery_orders(cid, plat_f.as_deref(), 100)?;
        let mut outbox = db.list_delivery_outbox(cid, 40)?;
        let settlements = if can_see_finance && allowed_venues.is_empty() {
            db.list_delivery_settlements(cid)?
        } else {
            Vec::new()
        };
        if !allowed_venues.is_empty() {
            channels.retain(|c| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&c.venue_name)));
            orders.retain(|o| allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(&o.venue_name)));
            let allowed_ch_ids: std::collections::HashSet<u64> = channels.iter().map(|c| c.id).collect();
            outbox.retain(|ob| allowed_ch_ids.contains(&ob.channel_id));
        }
        if let Some(ref vf) = venue_f {
            channels.retain(|c| c.venue_name.eq_ignore_ascii_case(vf));
            orders.retain(|o| o.venue_name.eq_ignore_ascii_case(vf));
        }
        let incoming_count = orders.iter().filter(|o| o.status == "incoming").count();
        let active_count = orders
            .iter()
            .filter(|o| matches!(o.status.as_str(), "incoming" | "accepted" | "preparing" | "ready_for_pickup"))
            .count();
        let total_gross: u64 = orders
            .iter()
            .filter(|o| !matches!(o.status.as_str(), "rejected" | "cancelled"))
            .fold(0_u64, |acc, o| acc.saturating_add(o.gross_total_minor));
        let total_comm: u64 = orders
            .iter()
            .filter(|o| !matches!(o.status.as_str(), "rejected" | "cancelled"))
            .fold(0_u64, |acc, o| acc.saturating_add(o.commission_minor.saturating_add(o.commission_vat_minor)));
        let direct_gross: u64 = orders
            .iter()
            .filter(|o| o.platform == "direct" && !matches!(o.status.as_str(), "rejected" | "cancelled"))
            .fold(0_u64, |acc, o| acc.saturating_add(o.gross_total_minor));
        Ok((
            channels,
            orders,
            outbox,
            settlements,
            incoming_count,
            active_count,
            total_gross,
            total_comm,
            direct_gross,
        ))
    }) {
        Ok((
            channels,
            orders,
            outbox,
            settlements,
            incoming_count,
            active_count,
            total_gross,
            total_comm,
            direct_gross,
        )) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "drivers": BUILTIN_DELIVERY_DRIVERS,
                "channels": channels,
                "orders": orders,
                "outbox": outbox,
                "settlements": settlements,
                "can_manage_channels": matches!(session.role, Role::Owner | Role::Manager),
                "can_reconcile": can_see_finance,
                "fiscal_mode": st.fiscal_mode.as_str(),
                "summary": {
                    "incoming_count": incoming_count,
                    "active_count": active_count,
                    "total_gross_minor": if can_see_finance { total_gross } else { 0 },
                    "total_commission_minor": if can_see_finance { total_comm } else { 0 },
                    "direct_gross_minor": if can_see_finance { direct_gross } else { 0 },
                    "direct_commission_saved_minor": if can_see_finance { u64::try_from((u128::from(direct_gross) * 3000 + 5000) / 10_000).unwrap_or(u64::MAX) } else { 0 },
                }
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_delivery_upsert_channel(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(req): Json<DeliveryUpsertChannelReq>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager can configure delivery platforms");
    }
    if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &req.venue_name) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| db.upsert_delivery_channel(cid, &req)) {
        Ok(ch) => {
            st.emit_for_venue(cid, &ch.venue_name, "delivery", &format!("Updated delivery channel {}", ch.display_name));
            (StatusCode::OK, Json(json!({ "ok": true, "channel": ch }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PauseChannelsBody {
    #[serde(default)]
    pub channel_id: Option<u64>,
    pub pause_mins: u64,
    #[serde(default)]
    pub reason: String,
}

pub async fn api_delivery_pause_channels(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PauseChannelsBody>,
) -> impl IntoResponse {
    if enforce_cedar(&session, Action::ManageMenu86, false).is_err()
        && !matches!(session.role, Role::Owner | Role::Manager)
    {
        return json_err(StatusCode::FORBIDDEN, "Pausing delivery channels requires Kitchen, Waiter POS, or Manager role");
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) {
        return resp;
    }
    if !session.allowed_venues.is_empty() && b.channel_id.is_none() {
        return json_err(StatusCode::FORBIDDEN, "Venue-scoped staff may only pause a specific channel in their venue");
    }
    let reason = if b.reason.trim().is_empty() {
        "Kitchen peak rush"
    } else {
        b.reason.trim()
    };
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty()
            && let Some(ch_id) = b.channel_id
        {
            let venue = db.get_delivery_channel_venue(cid, ch_id)?;
            crate::web::auth::check_venue_store(&session, &venue)?;
        }
        db.pause_delivery_channels(cid, b.channel_id, b.pause_mins, reason)
    }) {
        Ok(mut channels) => {
            if !session.allowed_venues.is_empty() {
                channels.retain(|c| {
                    session
                        .allowed_venues
                        .iter()
                        .any(|v| v.trim().eq_ignore_ascii_case(c.venue_name.trim()))
                });
            }
            let msg = if b.pause_mins == 0 {
                "Resumed delivery channels".to_owned()
            } else {
                format!("Paused delivery intake for {} min ({reason})", b.pause_mins)
            };
            let venues: std::collections::BTreeSet<&str> = channels.iter().map(|c| c.venue_name.trim()).filter(|v| !v.is_empty()).collect();
            if venues.is_empty() { st.emit_for(cid, "delivery", &msg); } else { for v in venues { st.emit_for_venue(cid, v, "delivery", &msg); } }
            (StatusCode::OK, Json(json!({ "ok": true, "channels": channels }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_delivery_sync_menu(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(channel_id): AxumPath<u64>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::WaiterPos) {
        return json_err(StatusCode::FORBIDDEN, "Master Menu Push requires Owner, Manager, or Waiter POS role");
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| {
        let venue = db.get_delivery_channel_venue(cid, channel_id)?;
        if !session.allowed_venues.is_empty() {
            crate::web::auth::check_venue_store(&session, &venue)?;
        }
        let (outbox_id, item_count) = db.sync_master_menu_to_channel(cid, channel_id)?;
        Ok((outbox_id, item_count, venue))
    }) {
        Ok((outbox_id, item_count, venue)) => {
            st.emit_for_venue(cid, &venue, "delivery", &format!("Queued Master Menu Push ({item_count} dishes) for channel #{channel_id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "outbox_id": outbox_id, "item_count": item_count }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AcceptDeliveryBody {
    #[serde(default = "default_25")]
    pub prep_mins: u64,
    #[serde(default)]
    pub certified_tse: Option<TseStamp>,
}

const fn default_25() -> u64 {
    25
}

pub async fn api_delivery_accept_order(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(order_id): AxumPath<u64>,
    Json(b): Json<AcceptDeliveryBody>,
) -> impl IntoResponse {
    if enforce_cedar(&session, Action::TakeOrder, false).is_err()
        && !matches!(session.role, Role::Owner | Role::Manager)
    {
        return json_err(StatusCode::FORBIDDEN, "Accepting delivery orders requires POS / Order Taker access");
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) { return resp; }
    let fiscal = st.fiscal_mode;
    let had_tse = b.certified_tse.is_some();
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_delivery_order_venue(cid, order_id)?;
            crate::web::auth::check_venue_store(&session, &venue)?;
        }
        db.accept_delivery_order(cid, order_id, b.prep_mins, fiscal, b.certified_tse)
    }) {
        Ok(order) => {
            let tse_note = if fiscal == statera_store::slice9::FiscalMode::DeProd && had_tse && order.tse_receipt_id.is_some() {
                " & signed TSE"
            } else {
                ""
            };
            st.emit_for_venue(
                cid,
                &order.venue_name,
                "kds",
                &format!("Accepted {} {} -> fired KDS #{:?}{tse_note}", order.platform.to_uppercase(), order.display_code, order.kds_ticket_id),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "order": order }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AdvanceDeliveryBody {
    pub status: String,
    #[serde(default)]
    pub reason: String,
}

pub async fn api_delivery_advance_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(order_id): AxumPath<u64>,
    Json(b): Json<AdvanceDeliveryBody>,
) -> impl IntoResponse {
    if enforce_cedar(&session, Action::ViewKds, false).is_err()
        && enforce_cedar(&session, Action::TakeOrder, false).is_err()
    {
        return json_err(StatusCode::FORBIDDEN, "Updating delivery status requires KDS or POS access");
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) { return resp; }
    if !session.allowed_venues.is_empty() {
        let venue = match st.pool.read(|db| db.get_delivery_order_venue(cid, order_id)) { Ok(v) => v, Err(e) => return store_err_response(&e) };
        if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &venue) { return resp; }
    }
    let next_s = b.status.trim();
    let Some(next_status) = statera_core::delivery::DeliveryStatus::parse_str(next_s) else {
        return json_err(StatusCode::BAD_REQUEST, format!("Unknown delivery status '{next_s}'"));
    };
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd && next_status == statera_core::delivery::DeliveryStatus::Cancelled {
        let cancel_info = match st.pool.read(|db| {
            let ord = db.get_delivery_order(cid, order_id)?;
            if !statera_core::delivery::DeliveryStatus::parse_str(&ord.status).is_some_and(|cur| statera_core::delivery::can_transition_delivery(cur, statera_core::delivery::DeliveryStatus::Cancelled)) {
                return Err(statera_store::db::StoreError::Conflict(format!("cannot transition delivery order from '{}' to 'cancelled'", ord.status)));
            }
            if matches!(ord.status.as_str(), "incoming" | "cancelled" | "rejected") { return Ok(None); }
            let (gross, v19, v7, v0) = db.delivery_order_cancel_vat_buckets(cid, order_id)?;
            if gross == 0 { return Ok(None); }
            let pay_type = if ord.payment_status == "cash_on_delivery" { "CASH" } else { "NON_CASH" };
            Ok(Some((ord.venue_name, gross, v19, v7, v0, pay_type.to_owned())))
        }) {
            Ok(v) => v, Err(e) => return store_err_response(&e),
        };
        if let Some((venue, gross, v19, v7, v0, pay_type)) = cancel_info {
            let req = crate::tse_live::TseSignRequest {
                process_type: "AVBelegstorno".to_owned(), process_data: String::new(),
                gross_minor: gross, vat19_minor: v19, vat7_minor: v7, vat0_minor: v0, payment_type: pay_type, payment_legs: Vec::new(),
            };
            let (stamp, reg) = match crate::v3_api::pos_sign::sign_venue_tse_or_err(&st, cid, &venue, &req, "German KassenSichV de_prod requires an active certified BSI TSE register to cancel an accepted delivery order").await {
                Ok(v) => v, Err(resp) => return resp,
            };
            return match st.pool.write(|db| {
                if !session.allowed_venues.is_empty() {
                    let cur_v = db.get_delivery_order_venue(cid, order_id)?;
                    crate::web::auth::check_venue_store(&session, &cur_v)?;
                }
                db.advance_delivery_order_status_with_tse(cid, order_id, next_status.as_str(), b.reason.trim(), st.fiscal_mode, Some(&stamp))
            }) {
                Ok(order) => {
                    st.emit_for_venue(cid, &order.venue_name, "delivery", &format!("Cancelled delivery {} with BSI TSE Storno", order.display_code));
                    (StatusCode::OK, Json(json!({ "ok": true, "order": order }))).into_response()
                }
                Err(e) => { crate::v2_api::pos_sign::send_tse_abort_live(&st, cid, &format!("delivery cancel #{order_id}"), &stamp, &reg).await; store_err_response(&e) }
            };
        }
    }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let cur_v = db.get_delivery_order_venue(cid, order_id)?;
            crate::web::auth::check_venue_store(&session, &cur_v)?;
        }
        db.advance_delivery_order_status_with_tse(cid, order_id, next_status.as_str(), b.reason.trim(), st.fiscal_mode, None)
    }) {
        Ok(order) => {
            st.emit_for_venue(cid, &order.venue_name, "delivery", &format!("Delivery {} -> {}", order.display_code, order.status));
            (StatusCode::OK, Json(json!({ "ok": true, "order": order }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// Strictly `dev_sandbox` ONLY: runs a real HMAC-SHA256 signed Lieferando / Wolt / Uber Eats / Glovo
/// webhook payload through the exact production ingestion pipeline! Refused (`403`) in `de_prod`.
pub async fn api_delivery_simulate_webhook(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(platform_slug): AxumPath<String>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Delivery webhook simulator requires Owner or Manager role");
    }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "delivery webhook simulator") {
        return resp;
    }
    if st.fiscal_mode != FiscalMode::DevSandbox {
        return json_err(StatusCode::FORBIDDEN, "Delivery webhook simulator is disabled in de_prod mode");
    }
    let Some(plat) = DeliveryPlatform::parse_slug(&platform_slug) else {
        return json_err(StatusCode::BAD_REQUEST, format!("Unknown platform '{platform_slug}'"));
    };
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) {
        return resp;
    }
    let fiscal = st.fiscal_mode;
    match st.pool.write(|db| {
        let (store_id, secret) = db.get_channel_raw_secret_for_sandbox(cid, plat)?;
        let suffix = statera_pqc::random_token_hex(2)?.to_ascii_uppercase();
        let ext_id = format!("SIM-{}-{suffix}", plat.as_str().to_ascii_uppercase());
        let payload = sample_native_webhook_payload(plat, &ext_id);
        let raw = serde_json::to_vec(&payload)?;
        let sig = statera_pqc::compute_hmac_sha256_hex(secret.as_bytes(), &raw);
        let (order, _) = db.ingest_delivery_webhook(plat, &store_id, &raw, Some(&sig), None, fiscal)?;
        Ok(order)
    }) {
        Ok(order) => {
            st.emit_for_venue(cid, &order.venue_name, "delivery", &format!("Simulated {} webhook {}", order.platform.to_uppercase(), order.display_code));
            (StatusCode::OK, Json(json!({ "ok": true, "order": order }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_delivery_reconcile(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(req): Json<DeliveryReconcileReq>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Payout reconciliation requires Owner or Manager role");
    }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company-wide delivery payout reconciliation") {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_delivery_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| db.reconcile_delivery_settlement(cid, &req)) {
        Ok(settlement) => {
            st.emit_for(
                cid,
                "accounting",
                &format!("Reconciled {} payout batch #{}", settlement.platform, settlement.id),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "settlement": settlement }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

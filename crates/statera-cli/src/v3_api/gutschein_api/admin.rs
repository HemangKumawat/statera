//! Admin Gutschein overview/catalog/7%-19% split redemption, `.ics` invite, prepaid order checkout,
//! Zenchef no-show guarantee capture, and reservation lifecycle sweep.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::gutschein_revenue::{
    DiningIcsSpec, NoShowCaptureDecision, render_dining_reservation_ics,
};
use statera_store::gutschein_store::UpsertVoucherProductInput;
use statera_store::slice2::current_period_id;

use crate::transports::payment_checkout::{
    CheckoutMode, OutboundCheckoutRequest, create_outbound_checkout, select_psp_credentials,
};
use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response,
};

use super::origin_from_headers;

pub(super) async fn api_public_reservation_ics(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    let origin = origin_from_headers(&headers);
    let res = st.pool.read(|db| {
        let Some(r) = db.get_reservation_by_manage_token(&token)? else {
            return Ok(None);
        };
        let comp = db.company_name(r.company_id).unwrap_or_else(|_| "Statera".to_owned());
        Ok(Some((comp, r)))
    });
    match res {
        Ok(Some((comp, r))) => {
            let uid = format!("statera-res-{}@statera.local", r.id);
            let manage_url = format!("{origin}/booking/{}", r.manage_token);
            let ics = render_dining_reservation_ics(&DiningIcsSpec {
                uid: &uid,
                company_name: &comp,
                venue_name: &r.venue_name,
                guest_name: &r.guest_name,
                party_size: r.party_size,
                res_date: &r.res_date,
                start_hhmm: &r.start_time,
                end_hhmm: &r.end_time,
                manage_url: &manage_url,
            });
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"reservation.ics\"",
                    ),
                ],
                ics,
            )
                .into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "reservation link not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct PrepaidOrderCheckoutBody {
    order_id: u64,
    #[serde(default)]
    customer_email: String,
    #[serde(default)]
    preferred_provider: Option<String>,
}

pub(super) async fn api_public_prepaid_order_checkout(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<PrepaidOrderCheckoutBody>,
) -> impl IntoResponse {
    let origin = origin_from_headers(&headers);
    let ord = match st.pool.read(|db| db.get_delivery_order(1, b.order_id)) {
        Ok(o) => o,
        Err(e) => return store_err_response(&e),
    };
    let success_url = format!("{origin}/order?paid={}", ord.display_code);
    let cancel_url = format!("{origin}/order?cancelled={}", ord.display_code);
    let webhook_url = format!("{origin}/webhooks/mollie");
    let creds = st
        .pool
        .read(|db| Ok(select_psp_credentials(db, 1, b.preferred_provider.as_deref())))
        .ok()
        .flatten();
    match create_outbound_checkout(
        creds.as_ref().map(|(p, k)| (p.as_str(), k.as_str())),
        st.fiscal_mode,
        &OutboundCheckoutRequest {
            company_id: 1,
            reference: &ord.display_code,
            metadata_kind: "direct_order",
            title: &format!("Direct Order {}", ord.display_code),
            amount_minor: ord.gross_total_minor,
            customer_email: &b.customer_email,
            success_url: &success_url,
            cancel_url: &cancel_url,
            webhook_url: &webhook_url,
            mode: CheckoutMode::OneOffPayment,
        },
    )
    .await
    {
        Ok(ck) => (StatusCode::OK, Json(json!({ "ok": true, "checkout": ck }))).into_response(),
        Err(msg) => json_err(StatusCode::SERVICE_UNAVAILABLE, msg),
    }
}

pub(super) async fn api_gutschein_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.ensure_default_voucher_products(cid)?;
        let products = db.list_voucher_products(cid, false)?;
        let orders = db.list_voucher_orders(cid)?;
        let vouchers = db.list_gift_vouchers(cid)?;
        Ok((products, orders, vouchers))
    }) {
        Ok((products, orders, vouchers)) => {
            let outstanding_minor: u64 = vouchers.iter().map(|v| v.balance_minor).sum();
            let online_paid_minor: u64 = orders
                .iter()
                .filter(|o| o.payment_status == "paid")
                .map(|o| o.amount_minor)
                .sum();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "embed_snippet": "<script src=\"/gutschein.js\" async></script>",
                    "public_shop_path": "/gutschein",
                    "outstanding_liability_minor": outstanding_minor,
                    "online_paid_total_minor": online_paid_minor,
                    "products": products,
                    "orders": orders,
                    "vouchers": vouchers,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub(super) async fn api_gutschein_upsert_product(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertVoucherProductInput>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Managing voucher catalog requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "Gutschein catalog management") {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_voucher_product(cid, &inp)) {
        Ok(p) => (StatusCode::OK, Json(json!({ "ok": true, "product": p }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct RedeemSplitBody {
    code: String,
    #[serde(default)]
    food_7_minor: u64,
    #[serde(default)]
    drink_19_minor: u64,
    #[serde(default)]
    venue_name: String,
}

pub(super) async fn api_gutschein_redeem_split(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<RedeemSplitBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::RingPos, false) {
        return r;
    }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st.pool.write(|db| {
        db.redeem_gift_voucher_split(cid, period, &b.code, b.food_7_minor, b.drink_19_minor, &b.venue_name)
    }) {
        Ok(res) => {
            st.emit_for(cid, "pos", &format!("Redeemed Gutschein {}", res.code));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct CaptureNoShowBody {
    capture_minor: u64,
}

pub(super) async fn api_capture_no_show_guarantee(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(res_id): AxumPath<u64>,
    Json(b): Json<CaptureNoShowBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Capturing no-show guarantee requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.capture_no_show_guarantee(cid, res_id, b.capture_minor))
    {
        Ok((NoShowCaptureDecision::CaptureAllowed, g)) => {
            st.emit_for(cid, "pos", &format!("Captured no-show guarantee on reservation #{res_id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "decision": NoShowCaptureDecision::CaptureAllowed, "guarantee": g }))).into_response()
        }
        Ok((dec, g)) => (
            StatusCode::CONFLICT,
            Json(json!({ "ok": false, "decision": dec, "guarantee": g, "error": format!("No-show capture denied: {dec:?}") })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub(super) async fn api_run_reservation_lifecycle_sweep(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::HostDesk) {
        return json_err(StatusCode::FORBIDDEN, "Reservation lifecycle sweep requires Owner, Manager, or HostDesk role");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.run_reservation_lifecycle_sweep(cid)) {
        Ok(summary) => (StatusCode::OK, Json(json!({ "ok": true, "summary": summary }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

//! REST v3 API for Online Gutschein Shop (`/gutschein` + `/gutschein.js`),
//! Branded Printable PDF Vouchers with Vector QR, Prepaid Direct Ordering,
//! Hospitality No-Show Card Guarantees, `.ics` Invites & Automatic Lifecycle Sweeps.


mod admin;

use axum::Json;
use axum::Router;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use statera_core::gutschein_revenue::{CheckoutFulfillDecision, VoucherProductKind};
use statera_store::gutschein_store::NewVoucherOrderInput;
use statera_store::slice9::FiscalMode;

use crate::transports::payment_checkout::{
    CheckoutMode, OutboundCheckoutRequest, create_outbound_checkout, select_psp_credentials,
};
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

/// Hook run immediately after a public table reservation is saved: queues instant `.ics`
/// confirmation email and records a card-guarantee mandate when the shift carries a no-show fee.
pub(crate) fn on_public_booking_created(
    db: &mut statera_store::db::StateraDb,
    cid: u64,
    fiscal_mode: statera_store::slice9::FiscalMode,
    booking: &statera_store::reservations_store::DiningReservationRow,
) {
    if let Err(e) = db.enqueue_reservation_confirm_message(cid, booking.id) {
        eprintln!("[statera][reservations] reservation #{} confirm email queue failed: {e}", booking.id);
    }
    if booking.deposit_minor > 0 {
        let sid = format!("guar_res_{}", booking.id);
        let url = format!("/booking/{}", booking.manage_token);
        let provider = if fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
            "stripe_pending"
        } else {
            "sandbox"
        };
        if let Err(e) = db.upsert_reservation_guarantee(
            cid,
            booking.id,
            provider,
            &sid,
            &url,
            booking.deposit_minor,
            2,
        ) {
            eprintln!("[statera][reservations] reservation #{} guarantee init failed: {e}", booking.id);
        }
    }
}

pub fn attach_gutschein_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/gutschein", get(crate::v2_api::serve_embeddable_spa_index))
        .route("/gutschein.js", get(api_gutschein_embed_js))
        .route("/api/v3/public/gutschein/catalog", get(api_public_gutschein_catalog))
        .route("/api/v3/public/gutschein/checkout", post(api_public_gutschein_checkout))
        .route(
            "/api/v3/public/gutschein/sandbox-complete",
            post(api_public_gutschein_sandbox_complete),
        )
        .route(
            "/api/v3/public/gutschein/check/{code}",
            get(api_public_gutschein_check),
        )
        .route(
            "/api/v3/public/gutschein/{code}/voucher.pdf",
            get(api_public_gutschein_pdf),
        )
        .route(
            "/api/v3/public/reservations/{token}/invite.ics",
            get(admin::api_public_reservation_ics),
        )
        .route(
            "/api/v3/public/order/checkout",
            post(admin::api_public_prepaid_order_checkout),
        )
}

pub fn gutschein_protected_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/gutschein/overview", get(admin::api_gutschein_overview))
        .route("/api/v3/gutschein/products", post(admin::api_gutschein_upsert_product))
        .route("/api/v3/gutschein/redeem-split", post(admin::api_gutschein_redeem_split))
        .route(
            "/api/v3/reservations/{id}/guarantee/checkout",
            post(admin::api_create_reservation_guarantee_checkout),
        )
        .route(
            "/api/v3/reservations/{id}/guarantee/capture",
            post(admin::api_capture_no_show_guarantee),
        )
        .route(
            "/api/v3/reservations/lifecycle/sweep",
            post(admin::api_run_reservation_lifecycle_sweep),
        )
}

pub(super) fn origin_from_headers(st: &AppState, headers: &HeaderMap) -> Result<String, axum::response::Response> {
    crate::web::origin_security::resolve_public_base_url(headers, st.tls_enabled, st.fiscal_mode, true)
        .map_err(|msg| json_err(StatusCode::FAILED_DEPENDENCY, msg))
}

/// 1-line zero-commission embeddable Online Gutschein Shop widget (`GET /gutschein.js`).
async fn api_gutschein_embed_js() -> impl IntoResponse {
    let js = r"(function(){
  var s = document.currentScript;
  var base = s && s.src ? new URL(s.src).origin : window.location.origin;
  var height = (s && s.getAttribute('data-height')) || '820';
  var company = (s && s.getAttribute('data-company')) || '';
  var iframe = document.createElement('iframe');
  iframe.src = base + '/gutschein?embed=1' + (company ? '&company=' + encodeURIComponent(company) : '');
  iframe.style.width = '100%';
  iframe.style.minHeight = height + 'px';
  iframe.style.border = '0';
  iframe.style.borderRadius = '12px';
  iframe.title = 'Statera Online Gutschein Shop (0% Commission)';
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

async fn api_public_gutschein_catalog(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["hospitality-pos", "banquet-events"]) {
        return r;
    }
    match st.pool.write(|db| {
        db.ensure_default_voucher_products(cid)?;
        let products = db.list_voucher_products(cid, true)?;
        let comp = db.company_name(cid).unwrap_or_else(|_| "Statera".to_owned());
        Ok((comp, products))
    }) {
        Ok((company_name, products)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "company_name": company_name,
                "fiscal_mode": st.fiscal_mode.as_str(),
                "commission_pct": 0,
                "products": products,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct PublicGutscheinCheckoutBody {
    #[serde(default, alias = "company")]
    company_id: Option<u64>,
    #[serde(default)]
    product_id: Option<u64>,
    #[serde(default)]
    custom_amount_minor: Option<u64>,
    buyer_name: String,
    buyer_email: String,
    recipient_name: String,
    #[serde(default)]
    recipient_email: String,
    #[serde(default)]
    greeting_message: String,
    #[serde(default)]
    send_at_date: String,
    #[serde(default)]
    preferred_provider: Option<String>,
}

async fn api_public_gutschein_checkout(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    headers: HeaderMap,
    Json(b): Json<PublicGutscheinCheckoutBody>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company.or(b.company_id)) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["hospitality-pos", "banquet-events"]) {
        return r;
    }
    let origin = match origin_from_headers(&st, &headers) {
        Ok(o) => o,
        Err(r) => return r,
    };
    let order = match st.pool.write(|db| {
        db.ensure_default_voucher_products(cid)?;
        let prods = db.list_voucher_products(cid, true)?;
        let chosen = if let Some(pid) = b.product_id {
            let found = prods.iter().find(|p| p.id == pid).ok_or_else(|| {
                statera_store::db::StoreError::NotFound(format!("voucher product #{pid}"))
            })?;
            Some(found)
        } else {
            prods.first()
        };
        let (title, kind, amt) = if let Some(p) = chosen {
            let amount = if p.allow_custom_amount {
                let raw = b.custom_amount_minor.unwrap_or(p.price_minor);
                raw.clamp(p.min_custom_minor, p.max_custom_minor)
            } else {
                p.price_minor
            };
            (p.title.clone(), VoucherProductKind::parse(&p.kind), amount)
        } else {
            (
                "Wertgutschein".to_owned(),
                VoucherProductKind::ValueMehrzweck,
                b.custom_amount_minor.unwrap_or(5_000),
            )
        };
        db.create_voucher_order(
            cid,
            &NewVoucherOrderInput {
                product_id: chosen.map(|p| p.id),
                product_title: &title,
                voucher_kind: kind,
                amount_minor: amt,
                buyer_name: &b.buyer_name,
                buyer_email: &b.buyer_email,
                recipient_name: &b.recipient_name,
                recipient_email: &b.recipient_email,
                greeting_message: &b.greeting_message,
                send_at_date: &b.send_at_date,
                provider: "pending",
            },
        )
    }) {
        Ok(o) => o,
        Err(e) => return store_err_response(&e),
    };

    let success_url = format!("{origin}/gutschein?paid={}", order.order_ref);
    let cancel_url = format!("{origin}/gutschein?cancelled={}", order.order_ref);
    let webhook_url = format!("{origin}/webhooks/mollie");
    let creds = match st
        .pool
        .read(|db| select_psp_credentials(db, cid, b.preferred_provider.as_deref()))
    {
        Ok(c) => c,
        Err(e) => return store_err_response(&e),
    };
    let checkout_res = create_outbound_checkout(
        creds.as_ref().map(|(p, k)| (p.as_str(), k.as_str())),
        st.fiscal_mode,
        &OutboundCheckoutRequest {
            company_id: cid,
            reference: &order.order_ref,
            metadata_kind: "voucher_order",
            title: &order.product_title,
            amount_minor: order.amount_minor,
            customer_email: &order.buyer_email,
            success_url: &success_url,
            cancel_url: &cancel_url,
            webhook_url: &webhook_url,
            mode: CheckoutMode::OneOffPayment,
        },
    )
    .await;
    let ck = match checkout_res {
        Ok(c) => c,
        Err(msg) => return json_err(StatusCode::SERVICE_UNAVAILABLE, msg),
    };
    match st.pool.write(|db| {
        db.attach_voucher_checkout_session(
            &order.order_ref,
            &ck.provider,
            &ck.session_id,
            &ck.checkout_url,
        )
    }) {
        Ok(updated) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "order": updated,
                "checkout_url": ck.checkout_url,
                "provider": ck.provider,
                "live_psp": ck.live_psp,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct SandboxCompleteBody {
    order_ref: String,
    #[serde(default, alias = "company")]
    company_id: Option<u64>,
}

async fn api_public_gutschein_sandbox_complete(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    Json(b): Json<SandboxCompleteBody>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company.or(b.company_id)) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["hospitality-pos", "banquet-events"]) {
        return r;
    }
    if st.fiscal_mode != FiscalMode::DevSandbox {
        return json_err(
            StatusCode::FORBIDDEN,
            "Sandbox completion is disabled in production; live Stripe/Mollie webhooks fulfill orders",
        );
    }
    match st
        .pool
        .write(|db| db.fulfill_voucher_order_paid(cid, &b.order_ref, true))
    {
        Ok((order, dec)) => {
            if dec == CheckoutFulfillDecision::FulfillAndIssue {
                st.emit_for(
                    order.company_id,
                    "pos",
                    &format!("Online Gutschein order #{} fulfilled", order.id),
                );
            }
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "decision": dec,
                    "order": order,
                    "pdf_url": format!("/api/v3/public/gutschein/{}/voucher.pdf?company={cid}", order.voucher_code),
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_public_gutschein_check(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    AxumPath(code): AxumPath<String>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["hospitality-pos", "banquet-events"]) {
        return r;
    }
    match st.pool.read(|db| db.lookup_public_voucher_balance(cid, &code)) {
        Ok(Some(v)) => (StatusCode::OK, Json(json!({ "ok": true, "voucher": v }))).into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Voucher code not found"),
        Err(e) => store_err_response(&e),
    }
}

async fn api_public_gutschein_pdf(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    headers: HeaderMap,
    AxumPath(code): AxumPath<String>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company) {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["hospitality-pos", "banquet-events"]) {
        return r;
    }
    let origin = match origin_from_headers(&st, &headers) {
        Ok(o) => o,
        Err(r) => return r,
    };
    match st
        .pool
        .read(|db| db.render_voucher_pdf_by_code(cid, &code, &origin))
    {
        Ok(Some(pdf)) => {
            let safe_code: String = code
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .take(40)
                .collect();
            let disp = format!("inline; filename=\"gutschein-{safe_code}.pdf\"");
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/pdf".to_owned()),
                    (header::CONTENT_DISPOSITION, disp),
                ],
                pdf,
            )
                .into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Voucher not found"),
        Err(e) => store_err_response(&e),
    }
}


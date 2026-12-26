//! Statera v2 REST JSON API & embedded React/Vite SPA asset server.

pub mod banquet_docs;
pub mod bootstrap;
pub mod commerce_bank;
pub mod crm_inbox;
pub mod growth_team;
pub mod pos_sign;

use std::path::{Path, PathBuf};

use axum::extract::{DefaultBodyLimit, Path as AxumPath};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::Router;

use crate::web::AppState;

include!(concat!(env!("OUT_DIR"), "/embedded_ui.rs"));

pub(crate) fn vault_dir_for_db(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        .join("vault")
}

pub async fn serve_spa_index() -> impl IntoResponse {
    if let Some((bytes, mime)) = lookup_ui_asset("index.html") {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response();
    }
    (
        StatusCode::OK,
        Html(
            "<!doctype html><html><body style='font-family:system-ui;padding:2rem'><h1>Statera UI not built</h1><p>Run <code>npm run build</code> inside <code>ui/app</code> and rebuild the binary.</p></body></html>",
        ),
    )
        .into_response()
}

/// Public embeddable SPA shell (`/book`, `/order`, `/gutschein`) allowing external host iframes
/// from `/reserve.js`, `/order.js`, and `/gutschein.js` while keeping `/app/*` & `/sign/*` locked to `frame-ancestors 'none'`.
pub async fn serve_embeddable_spa_index() -> impl IntoResponse {
    let mut resp = serve_spa_index().await.into_response();
    resp.headers_mut().insert(
        header::HeaderName::from_static("content-security-policy"),
        header::HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data: blob:; media-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors *",
        ),
    );
    resp
}

pub async fn serve_spa_asset(AxumPath(path): AxumPath<String>) -> impl IntoResponse {
    let clean = path.trim_start_matches('/');
    if clean.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let key = format!("assets/{clean}");
    if let Some((bytes, mime)) = lookup_ui_asset(&key) {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            bytes,
        )
            .into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

pub async fn serve_spa_static_root(AxumPath(file): AxumPath<String>) -> impl IntoResponse {
    if let Some((bytes, mime)) = lookup_ui_asset(&file) {
        return (StatusCode::OK, [(header::CONTENT_TYPE, mime)], bytes).into_response();
    }
    serve_spa_index().await.into_response()
}

pub fn attach_v2_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/assets/{*path}", get(serve_spa_asset))
        .route("/sign/{token}", get(serve_spa_index))
        .route("/forms", get(serve_spa_index))
        .route("/forms/", get(serve_spa_index))
        .route("/forms/{slug}", get(serve_spa_index))
        .route("/book/", get(serve_embeddable_spa_index))
        .route("/order/", get(serve_embeddable_spa_index))
        .route("/gutschein/", get(serve_embeddable_spa_index))
        .route("/widerruf/", get(serve_embeddable_spa_index))
        .route("/app/{*rest}", get(serve_spa_index))
        .route(
            "/favicon.svg",
            get(|| serve_spa_static_root(AxumPath("favicon.svg".to_owned()))),
        )
        .route(
            "/api/v2/public/sign/{token}",
            get(pos_sign::api_v2_public_sign_get),
        )
        .route(
            "/api/v2/public/sign/{token}/complete",
            post(pos_sign::api_v2_public_sign_complete),
        )
        .route(
            "/api/v2/public/enquiry",
            post(growth_team::api_v2_public_enquiry),
        )
}

pub fn attach_v2_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v2/bootstrap", get(bootstrap::api_v2_bootstrap))
        .route("/api/v2/inbox/reply", post(crm_inbox::api_v2_inbox_reply))
        .route(
            "/api/v2/inbox/snippets",
            post(crm_inbox::api_v2_create_snippet),
        )
        .route("/api/v2/contacts", post(crm_inbox::api_v2_create_contact))
        .route(
            "/api/v2/contacts/{id}/meta",
            post(crm_inbox::api_v2_update_contact_meta),
        )
        .route("/api/v2/opportunities", post(crm_inbox::api_v2_create_opp))
        .route(
            "/api/v2/opportunities/{id}/stage",
            post(crm_inbox::api_v2_move_opp_stage),
        )
        .route(
            "/api/v2/opportunities/{id}/convert",
            post(crm_inbox::api_v2_convert_opp),
        )
        .route(
            "/api/v2/chatter/{record_type}/{record_id}",
            get(crm_inbox::api_v2_list_chatter).post(crm_inbox::api_v2_add_chatter),
        )
        .route(
            "/api/v2/chatter/{id}/toggle",
            post(crm_inbox::api_v2_toggle_chatter),
        )
        .route(
            "/api/v2/banquet/bookings",
            post(banquet_docs::api_v2_create_banquet),
        )
        .route(
            "/api/v2/banquet/bookings/{id}/state",
            post(banquet_docs::api_v2_transition_banquet),
        )
        .route("/api/v2/docs", get(banquet_docs::api_v2_search_docs))
        .route(
            "/api/v2/docs/upload",
            post(banquet_docs::api_v2_upload_doc)
                .layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/api/v2/docs/reclassify", post(banquet_docs::api_v2_reclassify_docs))
        .route("/api/v2/docs/{id}", get(banquet_docs::api_v2_get_doc))
        .route(
            "/api/v2/docs/{id}/file",
            get(banquet_docs::api_v2_serve_doc_file),
        )
        .route(
            "/api/v2/docs/{id}/to-order",
            post(banquet_docs::api_v2_doc_to_order),
        )
        .route("/api/v2/orders", post(commerce_bank::api_v2_create_order))
        .route(
            "/api/v2/orders/{id}/confirm",
            post(commerce_bank::api_v2_confirm_order),
        )
        .route(
            "/api/v2/orders/{id}/invoice",
            post(commerce_bank::api_v2_invoice_order),
        )
        .route(
            "/api/v2/orders/{id}/xrechnung.xml",
            get(commerce_bank::api_v2_order_xrechnung),
        )
        .route(
            "/api/v2/bank/import-camt",
            post(commerce_bank::api_v2_import_camt),
        )
        .route(
            "/api/v2/bank/import-csv",
            post(commerce_bank::api_v2_import_bank_csv),
        )
        .route(
            "/api/v2/bank/transactions/{id}/reconcile",
            post(commerce_bank::api_v2_reconcile_tx),
        )
        .route(
            "/api/v2/bank/sepa-batch",
            post(commerce_bank::api_v2_sepa_batch),
        )
        .route(
            "/api/v2/pos/tables/{id}/check",
            post(pos_sign::api_v2_save_table_check),
        )
        .route(
            "/api/v2/pos/tables/{id}/checkout",
            post(pos_sign::api_v2_checkout_table),
        )
        .route(
            "/api/v2/pos/sessions/open",
            post(pos_sign::api_v2_pos_open),
        )
        .route(
            "/api/v2/pos/sessions/{id}/close",
            post(pos_sign::api_v2_pos_close),
        )
        .route(
            "/api/v2/vouchers/issue",
            post(pos_sign::api_v2_issue_voucher),
        )
        .route("/api/v2/menu", post(pos_sign::api_v2_add_menu_item))
        .route(
            "/api/v2/sign/requests",
            post(pos_sign::api_v2_create_sign_request),
        )
        .route(
            "/api/v2/workflows",
            post(growth_team::api_v2_create_workflow),
        )
        .route(
            "/api/v2/workflows/{id}/toggle",
            post(growth_team::api_v2_toggle_workflow),
        )
        .route(
            "/api/v2/workflows/{id}/run",
            post(growth_team::api_v2_run_workflow),
        )
        .route(
            "/api/v2/reviews/request",
            post(growth_team::api_v2_request_review),
        )
        .route("/api/v2/links", post(growth_team::api_v2_create_link))
        .route(
            "/api/v2/ad-spend",
            post(growth_team::api_v2_record_ad_spend),
        )
        .route("/api/v2/capi/queue", post(growth_team::api_v2_queue_capi))
        .route(
            "/api/v2/team/employees",
            post(growth_team::api_v2_add_employee),
        )
        .route(
            "/api/v2/team/employees/{id}/clock",
            post(growth_team::api_v2_clock_employee),
        )
        .route(
            "/api/v2/team/shifts",
            post(growth_team::api_v2_create_shift),
        )
        .route(
            "/api/v2/security/policy-check",
            post(growth_team::api_v2_policy_check),
        )
        .route(
            "/api/v2/snapshots/hospitality",
            post(growth_team::api_v2_apply_snapshot),
        )
}

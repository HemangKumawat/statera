//! v2 Restaurant POS (`FiscalMode` `D3`), Gift Vouchers, Menu & E-Sign portal handlers.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::hospitality::DiningMode;
use statera_core::pos::{PaymentMethod, TseStamp};
use statera_store::slice2::current_period_id;
use statera_store::slice8::NewMenuItem;
use statera_store::slice9::PosCheckItem;

use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, enforce_venue_access, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct TableCheckBody {
    #[serde(default = "default_two")]
    pub guest_count: u64,
    #[serde(default)]
    pub note: String,
    pub items: Vec<PosCheckItem>,
}

fn default_two() -> u64 {
    2
}

pub async fn api_v2_save_table_check(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TableCheckBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::TakeOrder, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let table_venue = match st.pool.read(|db| db.list_pos_tables(cid)) {
        Ok(tbls) => tbls.into_iter().find(|x| x.id == id).map(|x| x.venue_name),
        Err(e) => return store_err_response(&e),
    };
    if !session.allowed_venues.is_empty() {
        let Some(ref vn) = table_venue else { return StatusCode::NOT_FOUND.into_response(); };
        if let Err(resp) = enforce_venue_access(&session, vn) { return resp; }
    }
    match st
        .pool
        .write(|db| db.save_pos_table_check(cid, id, b.guest_count, &b.note, &b.items))
    {
        Ok(()) => {
            if let Some(vn) = table_venue.as_deref() {
                st.emit_for_venue(cid, vn, "pos", &format!("Updated table #{id} ({} guests)", b.guest_count));
            } else {
                st.emit_for(cid, "pos", &format!("Updated table #{id} ({} guests)", b.guest_count));
            }
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TableCheckoutBody {
    #[serde(default = "default_card")]
    pub method: String,
    #[serde(default)]
    pub tip_minor: u64,
    #[serde(default)]
    pub voucher_code: Option<String>,
    #[serde(default)]
    pub certified_tse: Option<TseStamp>,
}

fn default_card() -> String {
    "card".to_owned()
}

pub async fn api_v2_checkout_table(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TableCheckoutBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::RingPos, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let table_venue = match st.pool.read(|db| db.list_pos_tables(cid)) {
        Ok(tbls) => tbls.into_iter().find(|x| x.id == id).map(|x| x.venue_name),
        Err(e) => return store_err_response(&e),
    };
    if !session.allowed_venues.is_empty() {
        let Some(ref vn) = table_venue else { return StatusCode::NOT_FOUND.into_response(); };
        if let Err(resp) = enforce_venue_access(&session, vn) { return resp; }
    }
    let method = if b.method.eq_ignore_ascii_case("cash") {
        PaymentMethod::Cash
    } else {
        PaymentMethod::Card
    };
    match st.pool.write(|db| {
        db.checkout_pos_table(
            cid,
            id,
            method,
            b.tip_minor,
            b.voucher_code.as_deref(),
            st.fiscal_mode,
            b.certified_tse,
        )
    }) {
        Ok(receipt) => {
            if let Some(vn) = table_venue.as_deref() {
                st.emit_for_venue(cid, vn, "pos", &format!("Checked out table #{id}"));
            } else {
                st.emit_for(cid, "pos", &format!("Checked out table #{id}"));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "receipt": receipt }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PosOpenBody {
    pub opening_cash_minor: u64,
}

pub async fn api_v2_pos_open(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PosOpenBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company POS sessions") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.open_pos_session(cid, b.opening_cash_minor))
    {
        Ok(s) => (StatusCode::OK, Json(json!({ "ok": true, "session": s }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_pos_close(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company POS Z-report close") { return resp; }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st.pool.write(|db| {
        if !db.list_pos_sessions(cid)?.iter().any(|s| s.id == id) {
            return Err(statera_store::db::StoreError::NotFound(format!("POS session #{id}")));
        }
        db.close_pos_session(id, period)
    }) {
        Ok(r) => (StatusCode::OK, Json(json!({ "ok": true, "result": r }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct VoucherIssueBody {
    pub code: String,
    pub recipient_name: String,
    pub amount_minor: u64,
}

pub async fn api_v2_issue_voucher(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<VoucherIssueBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company gift voucher issuance") { return resp; }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st.pool.write(|db| {
        db.issue_gift_voucher(cid, period, b.code.trim(), b.recipient_name.trim(), b.amount_minor)
    }) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "voucher": v }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct MenuAddBody {
    pub venue_name: String,
    pub category: String,
    pub name: String,
    pub price_minor: u64,
    #[serde(default = "default_dine_in")]
    pub dining_mode: String,
    #[serde(default)]
    pub allergens: String,
}

fn default_dine_in() -> String {
    "dine_in".to_owned()
}

pub async fn api_v2_add_menu_item(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<MenuAddBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) {
        return resp;
    }
    let cid = session.active_company_id;
    let mode = if b.dining_mode.eq_ignore_ascii_case("takeaway") {
        DiningMode::Takeaway
    } else {
        DiningMode::DineIn
    };
    match st.pool.write(|db| {
        db.add_menu_item(
            cid,
            &NewMenuItem {
                venue_name: b.venue_name,
                category: b.category,
                name: b.name,
                price_minor: b.price_minor,
                dining_mode: mode,
                allergens: b.allergens,
            },
        )
    }) {
        Ok(m) => (StatusCode::OK, Json(json!({ "ok": true, "item": m }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SignCreateBody {
    pub template_id: u64,
    pub title: String,
    pub signer_name: String,
    pub signer_email: String,
    #[serde(default)]
    pub opportunity_id: Option<u64>,
}

pub async fn api_v2_create_sign_request(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SignCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company e-signature requests") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_sign_request(
            cid,
            b.template_id,
            b.title.trim(),
            b.signer_name.trim(),
            b.signer_email.trim(),
            b.opportunity_id,
        )
    }) {
        Ok(req) => (StatusCode::OK, Json(json!({ "ok": true, "request": req }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_public_sign_get(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    match st.pool.read(|db| db.get_sign_request_by_token(&token)) {
        Ok(Some((req, tmpl))) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "request": req, "template": tmpl })),
        )
            .into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Signing link not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SignCompleteBody {
    pub signer_name: String,
    pub signature_text: String,
    #[serde(default)]
    pub signature_image_b64: String,
}

pub async fn api_v2_public_sign_complete(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(b): Json<SignCompleteBody>,
) -> impl IntoResponse {
    let vault_root = vault_dir_for_db(&st.db_path);
    match st.pool.write(|db| {
        if let Some((existing, _)) = db.get_sign_request_by_token(&token)?
            && existing.status == "signed"
        {
            return Ok((existing, false));
        }
        let req = db.complete_sign_request(
            &token,
            b.signer_name.trim(),
            b.signature_text.trim(),
            Some(&vault_root),
        )?;
        if !b.signature_image_b64.trim().is_empty() {
            db.store_sign_canvas_and_countersign(
                req.id,
                b.signature_image_b64.trim(),
                None,
            )?;
        }
        let _ = db.fire_event_workflows(req.company_id, "contract_signed", None);
        Ok((req, true))
    }) {
        Ok((req, newly_signed)) => {
            if newly_signed {
                st.emit_for(
                    req.company_id,
                    "sign",
                    &format!("Contract #{} signed by {}", req.id, req.signer_name),
                );
            }
            (StatusCode::OK, Json(json!({ "ok": true, "already_signed": !newly_signed, "request": req }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

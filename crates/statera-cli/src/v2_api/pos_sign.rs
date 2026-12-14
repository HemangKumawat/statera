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

pub(crate) async fn auto_sign_de_prod_tse(
    st: &AppState,
    cid: u64,
    table_venue: Option<&str>,
    items: &[statera_store::slice9::PosCheckItem],
    tip_minor: u64,
    voucher_code: Option<&str>,
    method: PaymentMethod,
) -> Result<Option<TseStamp>, axum::response::Response> {
    if st.fiscal_mode != statera_store::slice9::FiscalMode::DeProd {
        return Ok(None);
    }
    let reg = match st.pool.read(|db| {
        let regs = db.list_fiscal_registers(cid)?;
        let candidate = regs.iter().find(|r| {
            r.active
                && matches!(r.adapter_kind, statera_store::tse::TseAdapterKind::FiskalyCloudV2 | statera_store::tse::TseAdapterKind::SwissbitUsbLocal)
                && table_venue.is_some_and(|v| r.venue_name.eq_ignore_ascii_case(v))
        }).or_else(|| {
            regs.iter().find(|r| {
                r.active
                    && matches!(r.adapter_kind, statera_store::tse::TseAdapterKind::FiskalyCloudV2 | statera_store::tse::TseAdapterKind::SwissbitUsbLocal)
            })
        });
        match candidate {
            Some(c) => db.get_fiscal_register_raw(cid, c.id),
            None => Ok(None),
        }
    }) {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(None),
        Err(e) => return Err(store_err_response(&e)),
    };
    let mut v19 = 0_u64;
    let mut v7 = 0_u64;
    let mut v0_food = 0_u64;
    for it in items {
        let g = it.unit_minor.saturating_mul(it.qty);
        match it.vat_bps {
            700 => v7 = v7.saturating_add(g),
            0 => v0_food = v0_food.saturating_add(g),
            _ => v19 = v19.saturating_add(g),
        }
    }
    let food_total = v19.saturating_add(v7).saturating_add(v0_food);
    let gross_before_voucher = food_total.saturating_add(tip_minor);
    if gross_before_voucher == 0 {
        return Ok(None);
    }
    let mut payable = gross_before_voucher;
    if let Some(code) = voucher_code.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(vs) = st.pool.read(|db| db.list_gift_vouchers(cid))
        && let Some(v) = vs.into_iter().find(|x| x.code.eq_ignore_ascii_case(code) && x.balance_minor > 0)
    {
        payable = payable.saturating_sub(payable.min(v.balance_minor));
    }
    // Match pos_floor.rs / pos_split_tasks.rs 1-for-1: even 100%-voucher checkouts in DeProd
    // require a certified BSI TSE stamp over `gross_before_voucher`; tip stays un-discounted.
    let sign_gross = if payable > 0 { payable } else { gross_before_voucher };
    let tip_payable = tip_minor.min(sign_gross);
    let food_payable = sign_gross.saturating_sub(tip_payable);
    let (s19, s7, s0_food) = if food_payable == 0 {
        (0, 0, 0)
    } else if food_total == 0 {
        (food_payable, 0, 0)
    } else if food_payable == food_total {
        (v19, v7, v0_food)
    } else {
        let mut buckets: Vec<(u32, u64)> = Vec::new();
        if v0_food > 0 { buckets.push((0, v0_food)); }
        if v7 > 0 { buckets.push((700, v7)); }
        if v19 > 0 { buckets.push((1900, v19)); }
        let mut alloc = 0_u64;
        let (mut a19, mut a7, mut a0) = (0_u64, 0_u64, 0_u64);
        let n = buckets.len();
        for (idx, (bps, raw)) in buckets.into_iter().enumerate() {
            let part = if idx + 1 == n {
                food_payable.saturating_sub(alloc)
            } else {
                u64::try_from(u128::from(raw) * u128::from(food_payable) / u128::from(food_total)).unwrap_or(0)
            };
            alloc = alloc.saturating_add(part);
            match bps { 700 => a7 = part, 0 => a0 = part, _ => a19 = part }
        }
        (a19, a7, a0)
    };
    let s0 = s0_food.saturating_add(tip_payable);
    let pay_tag = if method == PaymentMethod::Cash { "Bar" } else { "Unbar" };
    let req = crate::tse_live::TseSignRequest {
        process_type: "Kassenbeleg-V1".to_owned(),
        process_data: format!("Beleg^{pay_tag}^{sign_gross}"),
        gross_minor: sign_gross,
        vat19_minor: s19,
        vat7_minor: s7,
        vat0_minor: s0,
        payment_type: if method == PaymentMethod::Cash { "CASH".to_owned() } else { "NON_CASH".to_owned() },
    };
    let signed = match crate::tse_live::sign_pos_transaction_live(&reg, st.fiscal_mode, &req).await {
        Ok(tx) => tx,
        Err((code, msg)) => return Err(json_err(code, msg)),
    };
    match st.pool.write(|db| db.record_tse_transaction(cid, &signed)) {
        Ok(row) => Ok(Some(row.to_stamp())),
        Err(e) => Err(store_err_response(&e)),
    }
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
    let table_opt = match st.pool.read(|db| db.list_pos_tables(cid)) {
        Ok(tbls) => tbls.into_iter().find(|x| x.id == id),
        Err(e) => return store_err_response(&e),
    };
    let table_venue = table_opt.as_ref().map(|x| x.venue_name.clone());
    if !session.allowed_venues.is_empty() {
        let Some(ref vn) = table_venue else { return StatusCode::NOT_FOUND.into_response(); };
        if let Err(resp) = enforce_venue_access(&session, vn) { return resp; }
    }
    let method = if b.method.eq_ignore_ascii_case("cash") {
        PaymentMethod::Cash
    } else {
        PaymentMethod::Card
    };
    let tse_stamp = match b.certified_tse {
        Some(stamp) => Some(stamp),
        None => match table_opt.as_ref() {
            Some(tbl) => match auto_sign_de_prod_tse(
                &st, cid, Some(&tbl.venue_name), &tbl.items, b.tip_minor, b.voucher_code.as_deref(), method,
            ).await {
                Ok(s) => s,
                Err(resp) => return resp,
            },
            None => None,
        },
    };
    match st.pool.write(|db| {
        db.checkout_pos_table(
            cid,
            id,
            method,
            b.tip_minor,
            b.voucher_code.as_deref(),
            st.fiscal_mode,
            tse_stamp,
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

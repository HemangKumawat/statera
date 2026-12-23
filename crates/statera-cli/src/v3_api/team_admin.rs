//! v3 Inventory/FIFO (`D11`), POs, Shift Management, Attendance Payroll CSV (`D20`),
//! Users (`Argon2id`), Legal Entities (`D2`) & Test Inbox.

use std::fmt::Write as _;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::SixChannel;
use statera_core::banking::{Action, Role};
use statera_core::security::ConsolidationMode;
use statera_store::slice34::NewProduct;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct ProductCreateBody {
    pub sku: String,
    #[serde(default)]
    pub barcode_gs1: String,
    pub name: String,
    pub unit_price_minor: u64,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
    #[serde(default)]
    pub standard_cost_minor: u64,
    #[serde(default)]
    pub initial_qty: u64,
}

fn default_vat19() -> u64 {
    1900
}

pub async fn api_v3_create_product(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ProductCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company inventory catalog") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        db.run_atomic_tx("create_product_with_stock", |db| {
            let prod = db.create_product(&NewProduct {
                company_id: cid,
                sku: b.sku.trim(),
                barcode_gs1: b.barcode_gs1.trim(),
                name: b.name.trim(),
                unit_price_minor: b.unit_price_minor,
                vat_rate_bps: b.vat_rate_bps,
                standard_cost_minor: b.standard_cost_minor,
            })?;
            if b.initial_qty > 0 {
                let delta = i64::try_from(b.initial_qty).unwrap_or(0);
                db.adjust_stock_and_fifo(cid, prod.id, delta, b.standard_cost_minor.max(100))?;
            }
            Ok(prod)
        })
    });
    match res {
        Ok(prod) => {
            st.emit_for(cid, "inventory", &format!("Added SKU {} ({})", prod.sku, prod.name));
            (StatusCode::OK, Json(json!({ "ok": true, "product": prod }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct StockAdjustBody {
    pub product_id: u64,
    pub delta_qty: i64,
    #[serde(default = "default_cost")]
    pub unit_cost_minor: u64,
}

fn default_cost() -> u64 {
    500
}

pub async fn api_v3_adjust_stock(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<StockAdjustBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company FIFO stock adjustments") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.adjust_stock_and_fifo(cid, b.product_id, b.delta_qty, b.unit_cost_minor))
    {
        Ok(()) => {
            st.emit_for(cid, 
                "inventory",
                &format!("Adjusted product #{} by {:+}", b.product_id, b.delta_qty),
            );
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PoCreateBody {
    pub reference: String,
    pub supplier_name: String,
    pub product_sku: String,
    pub product_name: String,
    pub qty: u64,
    pub unit_cost_minor: u64,
}

pub async fn api_v3_receive_po(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company purchase order receiving") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.receive_purchase_order(cid, id)) {
        Ok(po) => {
            st.emit_for(cid, "inventory", &format!("Received PO {} (+{} {})", po.reference, po.qty, po.product_sku));
            (StatusCode::OK, Json(json!({ "ok": true, "po": po }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_create_po(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PoCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company purchase orders") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_purchase_order(
            cid,
            &b.reference,
            &b.supplier_name,
            &b.product_sku,
            &b.product_name,
            b.qty,
            b.unit_cost_minor,
        )
    }) {
        Ok(po) => {
            st.emit_for(cid, "inventory", &format!("Created PO {} ({})", po.reference, po.supplier_name));
            (StatusCode::OK, Json(json!({ "ok": true, "po": po }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_delete_shift(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may delete HR shifts");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let shifts = db.list_staff_shifts(cid)?;
        let sh = shifts
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("shift #{id}")))?;
        if !session.allowed_venues.is_empty() {
            crate::web::auth::check_venue_store(&session, &sh.venue_name)?;
        }
        db.delete_staff_shift(cid, id)?;
        Ok(sh.venue_name)
    }) {
        Ok(vname) => {
            st.emit_for_venue(cid, &vname, "team", &format!("Deleted shift #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ClaimShiftBody {
    pub employee_id: u64,
}

pub async fn api_v3_claim_shift(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ClaimShiftBody>,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may assign or claim HR shifts");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let shifts = db.list_staff_shifts(cid)?;
        let sh = shifts
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("shift #{id}")))?;
        if !session.allowed_venues.is_empty() {
            crate::web::auth::check_venue_store(&session, &sh.venue_name)?;
            let emp_venue = db.get_staff_employee_venue(cid, b.employee_id)?;
            crate::web::auth::check_venue_store(&session, &emp_venue)?;
        }
        db.claim_open_shift(cid, id, b.employee_id)?;
        Ok(sh.venue_name)
    }) {
        Ok(vname) => {
            st.emit_for_venue(cid, &vname, "team", &format!("Employee #{} claimed shift #{id}", b.employee_id));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub(crate) fn csv_text_cell(raw: &str) -> String {
    let clean = raw.replace(['\r', '\n'], " ");
    let guard = if clean.starts_with(['=', '+', '-', '@', '\t']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", clean.replace('"', "\"\""))
}

/// Real attendance-computed payroll CSV (`GET /api/v2/team/payroll.csv`, `D20`).
pub async fn api_v3_payroll_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let allowed_venues = session.allowed_venues;
    let rows = match st
        .pool
        .read(|db| db.compute_payroll_rows_from_attendance(cid))
    {
        Ok(r) => r
            .into_iter()
            .filter(|row| {
                allowed_venues.is_empty()
                    || (!row.venue_name.trim().is_empty()
                        && allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(row.venue_name.trim())))
            })
            .collect::<Vec<_>>(),
        Err(e) => return store_err_response(&e),
    };
    let mut csv = String::from(
        "employee_id,name,role,venue,hourly_eur,completed_sessions,worked_minutes,worked_hours,gross_pay_eur\n",
    );
    for r in rows {
        let hrs_whole = r.worked_minutes / 60;
        let hrs_hund = ((r.worked_minutes % 60) * 100) / 60;
        let _ = writeln!(
            csv,
            "{},{},{},{},{}.{:02},{},{},{hrs_whole}.{hrs_hund:02},{}.{:02}",
            r.employee_id,
            csv_text_cell(&r.name),
            csv_text_cell(&r.role),
            csv_text_cell(&r.venue_name),
            r.hourly_rate_minor / 100,
            r.hourly_rate_minor % 100,
            r.completed_sessions,
            r.worked_minutes,
            r.gross_pay_minor / 100,
            r.gross_pay_minor % 100,
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"statera-payroll-export.csv\"",
            ),
        ],
        csv,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct AppUserBody {
    pub email: String,
    pub display_name: String,
    pub role: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub allowed_companies: Vec<u64>,
}

pub async fn api_v3_upsert_user(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AppUserBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner role may manage user accounts");
    }
    let Some(role) = Role::parse(&b.role) else {
        return json_err(StatusCode::BAD_REQUEST, format!("unknown role '{}'", b.role));
    };
    let companies = if b.allowed_companies.is_empty() {
        vec![session.active_company_id]
    } else {
        b.allowed_companies
    };
    if !companies
        .iter()
        .all(|c| session.allowed_companies.contains(c))
    {
        return json_err(
            StatusCode::FORBIDDEN,
            "cannot grant access to companies outside your owner scope",
        );
    }
    match st.pool.write(|db| {
        if let Some(existing) = db.get_auth_user_by_email(&b.email)?
            && (existing.allowed_companies.is_empty()
                || !existing.allowed_companies.iter().all(|c| session.allowed_companies.contains(c)))
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "cannot modify user belonging to another tenant scope".to_owned(),
            ));
        }
        db.upsert_auth_user(
            &b.email,
            &b.display_name,
            role,
            b.password.as_deref(),
            &companies,
        )
    }) {
        Ok(u) => {
            st.emit_for(
                session.active_company_id,
                "security",
                &format!("Upserted user #{} ({})", u.id, u.role.as_str()),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "user": u }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CompanyEntityBody {
    pub name: String,
    #[serde(default = "default_gmbh")]
    pub legal_form: String,
    #[serde(default)]
    pub vat_id: String,
    #[serde(default)]
    pub iban: String,
    #[serde(default = "default_berlin")]
    pub city: String,
    #[serde(default = "default_consolidation")]
    pub consolidation_mode: String,
    #[serde(default = "default_ownership")]
    pub ownership_bps: u32,
}

fn default_gmbh() -> String {
    "GmbH".to_owned()
}
fn default_berlin() -> String {
    "Berlin".to_owned()
}
fn default_consolidation() -> String {
    "controlled_full".to_owned()
}
fn default_ownership() -> u32 {
    10_000
}

pub async fn api_v3_upsert_company(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CompanyEntityBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only unscoped Owner role may add or modify legal entities",
        );
    }
    let clean_name = b.name.trim();
    if clean_name.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Company name is required");
    }
    let mode = ConsolidationMode::parse(&b.consolidation_mode);
    let allowed = session.allowed_companies;
    match st.pool.write(|db| {
        let all_companies = db.list_company_entities()?;
        let target_name = if let Some(existing) = all_companies
            .iter()
            .find(|c| c.name.trim().eq_ignore_ascii_case(clean_name))
        {
            if !allowed.contains(&existing.id) {
                return Err(statera_store::db::StoreError::Forbidden(
                    "cannot modify a legal entity outside your company scope".to_owned(),
                ));
            }
            existing.name.clone()
        } else {
            if !all_companies.iter().all(|c| allowed.contains(&c.id)) {
                return Err(statera_store::db::StoreError::Forbidden(
                    "Only a full-instance Owner may create new legal entities".to_owned(),
                ));
            }
            clean_name.to_owned()
        };
        db.upsert_company_entity(&target_name, &b.legal_form, &b.vat_id, &b.iban, &b.city, mode, b.ownership_bps)
    }) {
        Ok(comp) => {
            st.emit_for(comp.id, "security", &format!("Updated legal entity {} ({})", comp.name, comp.consolidation_mode.as_str()));
            (StatusCode::OK, Json(json!({ "ok": true, "company": comp }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ReceiveTestMsgBody {
    pub contact_id: u64,
    #[serde(default = "default_wa")]
    pub channel: String,
    pub body: String,
}

fn default_wa() -> String {
    "whatsapp".to_owned()
}

pub async fn api_v3_receive_test_msg(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ReceiveTestMsgBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company inbox test messages") { return resp; }
    let cid = session.active_company_id;
    let ch = SixChannel::parse(&b.channel);
    match st.pool.write(|db| {
        db.ingest_inbox_message(
            cid,
            b.contact_id,
            ch,
            "inbound",
            b.body.trim(),
            "simulated-inbound",
        )
    }) {
        Ok(msg) => {
            let summary = format!("New inbound {} message #{}", ch.as_str(), msg.id);
            st.emit_for(cid, "inbox", &summary);
            st.emit_for(cid, "calm_mail", &summary);
            (StatusCode::OK, Json(json!({ "ok": true, "message": msg }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

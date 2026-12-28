//! v3 Multi-Line Orders, Storno Credit Notes (`D10`), DIN 5008 Invoice PDF,
//! Vendor Bills, Fixed Assets, Subscriptions & Approvals.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::operations::ProductKind;
use statera_store::german::{QuoteDisplayMode, render_din5008_zugferd_pdfa3};
use statera_store::slice2::current_period_id;
use statera_store::slice10::{NewOrderLine, NewVendorBill};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, store_err_response};

#[derive(Debug, Deserialize)]
pub struct MultiLineOrderBody {
    pub reference: String,
    pub buyer_name: String,
    #[serde(default)]
    pub buyer_vat: String,
    #[serde(default)]
    pub leitweg_id: Option<String>,
    #[serde(default)]
    pub venue_name: Option<String>,
    pub lines: Vec<NewOrderLine>,
}

pub async fn api_v3_create_multiline_order(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<MultiLineOrderBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "multi-line sales orders") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let (mut order, lines) = db.create_multiline_order(
            cid,
            b.reference.trim(),
            b.buyer_name.trim(),
            b.buyer_vat.trim(),
            &b.lines,
        )?;
        if b.venue_name.is_some() || b.leitweg_id.is_some() {
            db.set_sales_order_scope(cid, order.id, b.venue_name.as_deref(), b.leitweg_id.as_deref(), None)?;
            order = db.get_sales_order(order.id)?;
        }
        Ok((order, lines))
    }) {
        Ok((order, lines)) => {
            st.emit_for(cid, "accounting", &format!("Created multi-line order {}", order.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "order": order, "lines": lines })))
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreditNoteBody {
    #[serde(default = "default_storno_reason")]
    pub reason: String,
}

fn default_storno_reason() -> String {
    "Kundenkorrektur / Teilgutschrift".to_owned()
}

pub async fn api_v3_credit_note(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<CreditNoteBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "credit notes") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.issue_credit_note(cid, id, b.reason.trim()))
    {
        Ok(move_id) => {
            let ref_code = format!("CN-{id}-{move_id}");
            st.emit_for(cid, 
                "accounting",
                &format!("Issued credit note {ref_code} (GL #{move_id})"),
            );
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "credit_note_ref": ref_code, "move_id": move_id })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_order_invoice_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if session.role == statera_core::banking::Role::AiAgent {
        return crate::web::auth::json_err(StatusCode::FORBIDDEN, "AI agents cannot export invoice PDFs containing customer/owner PII");
    }
    if let Err(resp) = deny_venue_scoped(&session, "order invoice PDFs") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| crate::fiscal_api::build_order_invoice_extended(db, cid, id))
    {
        Ok(Some(ext)) => {
            if let Err(msg) = statera_store::german::validate_xrechnung_br_de(&ext) {
                return crate::web::auth::json_err(StatusCode::UNPROCESSABLE_ENTITY, msg);
            }
            let pdf = render_din5008_zugferd_pdfa3(&ext, QuoteDisplayMode::Itemized);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/pdf"),
                    (
                        header::CONTENT_DISPOSITION,
                        "inline; filename=\"statera-invoice.pdf\"",
                    ),
                ],
                pdf,
            )
                .into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct VendorBillBody {
    pub reference: String,
    #[serde(alias = "supplier_name")]
    pub vendor_name: String,
    #[serde(default = "default_venue")]
    pub venue_name: String,
    #[serde(default)]
    pub bill_date: String,
    #[serde(default)]
    pub due_date: String,
    pub net_minor: u64,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
    #[serde(default, alias = "doc_vault_id")]
    pub vault_doc_id: Option<u64>,
}

fn default_venue() -> String {
    "Main Venue".to_owned()
}
fn default_vat19() -> u64 {
    1900
}

pub async fn api_v3_create_vendor_bill(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<VendorBillBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "vendor bills") { return resp; }
    let cid = session.active_company_id;
    let today = statera_store::slice9::berlin_today_and_hhmm().0;
    let due = statera_store::slice9::berlin_today_plus_days(14);
    match st.pool.write(|db| {
        db.create_vendor_bill(
            cid,
            &NewVendorBill {
                reference: b.reference,
                supplier_name: b.vendor_name,
                venue_name: b.venue_name,
                bill_date: if b.bill_date.trim().is_empty() { today } else { b.bill_date },
                due_date: if b.due_date.trim().is_empty() { due } else { b.due_date },
                net_minor: b.net_minor,
                vat_rate_bps: b.vat_rate_bps,
                doc_vault_id: b.vault_doc_id,
            },
        )
    }) {
        Ok(bill) => {
            st.emit_for(cid, "accounting", &format!("Created vendor bill {}", bill.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "bill": bill }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_post_vendor_bill(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "vendor bill posting") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.post_vendor_bill(cid, id)) {
        Ok(bill) => {
            st.emit_for(cid, 
                "accounting",
                &format!("Posted vendor bill {} to SKR03 GL", bill.reference),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "bill": bill }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AssetCreateBody {
    pub name: String,
    pub acquisition_minor: u64,
    #[serde(default)]
    pub salvage_minor: u64,
    #[serde(default = "default_periods")]
    pub periods_total: u64,
}

fn default_periods() -> u64 {
    60
}

pub async fn api_v3_create_asset(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AssetCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "fixed assets") { return resp; }
    if b.periods_total == 0 || b.periods_total > 1200 {
        return crate::web::auth::json_err(StatusCode::BAD_REQUEST, "periods_total must be between 1 and 1200 monthly periods");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_fixed_asset(
            cid,
            b.name.trim(),
            b.acquisition_minor,
            b.salvage_minor,
            b.periods_total,
        )
    }) {
        Ok(asset) => {
            st.emit_for(cid, "accounting", &format!("Registered fixed asset {}", asset.name));
            (StatusCode::OK, Json(json!({ "ok": true, "asset": asset }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_depreciate_asset(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "asset depreciation") { return resp; }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st
        .pool
        .write(|db| db.post_asset_depreciation_step_for_company(cid, id, period))
    {
        Ok(res) => {
            st.emit_for(cid, "accounting", &format!("Posted AfA depreciation for asset #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SubscriptionCreateBody {
    pub customer_name: String,
    pub plan_name: String,
    pub recurring_minor: u64,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
}

pub async fn api_v3_create_subscription(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SubscriptionCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "subscriptions") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_subscription(
            cid,
            b.customer_name.trim(),
            b.plan_name.trim(),
            ProductKind::Service,
            b.recurring_minor,
            b.vat_rate_bps,
        )
    }) {
        Ok(sub) => {
            st.emit_for(cid, "accounting", &format!("Created subscription {}", sub.plan_name));
            (StatusCode::OK, Json(json!({ "ok": true, "subscription": sub }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SubBillBody {
    #[serde(default)]
    pub period_id: Option<u64>,
}

pub async fn api_v3_bill_subscription(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SubBillBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "subscription billing") { return resp; }
    let cid = session.active_company_id;
    let period = b.period_id.unwrap_or_else(current_period_id);
    match st
        .pool
        .write(|db| db.bill_subscription_period_for_company(cid, id, period))
    {
        Ok(res) => {
            st.emit_for(cid, "accounting", &format!("Billed subscription #{id} for period {period}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_approve_proposal(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "proposal approvals") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.approve_proposal_for_company(cid, id))
    {
        Ok(res) => {
            st.emit_for(cid, "approvals", &format!("Approved draft proposal #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

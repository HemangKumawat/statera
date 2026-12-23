//! Phase 3 HTTP API: Wave 3.1 Enterprise Accounting & Fiscal (`O1–O3`) + Wave 3.2/3.3 (`wms_hr_api`).

pub mod wms_hr_api;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_store::enterprise_acct::peppol_reports::{
    PeppolInvoiceInput, build_peppol_bis3_ubl, validate_peppol_bis3_rules,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct ConsolidationLinkBody {
    pub child_company_id: u64,
    pub voting_share_bps: u64,
    #[serde(default)]
    pub has_control_agreement: bool,
}

pub async fn api_v3_consolidation_link(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ConsolidationLinkBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "HGB consolidation") { return resp; }
    if !session.allowed_companies.contains(&b.child_company_id) {
        return json_err(StatusCode::FORBIDDEN, "child company not in user scope");
    }
    match st.pool.write(|db| {
        db.upsert_consolidation_link(
            session.active_company_id,
            b.child_company_id,
            b.voting_share_bps,
            b.has_control_agreement,
        )
    }) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "link": row }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct EliminationBody {
    pub group_run_ref: String,
    pub seller_company_id: u64,
    pub buyer_company_id: u64,
    pub amount_minor: u64,
}

pub async fn api_v3_consolidation_eliminate(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<EliminationBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "intercompany eliminations") { return resp; }
    if !session.allowed_companies.contains(&b.seller_company_id)
        || !session.allowed_companies.contains(&b.buyer_company_id)
    {
        return json_err(StatusCode::FORBIDDEN, "seller/buyer company not in user scope");
    }
    match st.pool.write(|db| {
        db.post_intercompany_elimination(
            &b.group_run_ref,
            session.active_company_id,
            b.seller_company_id,
            b.buyer_company_id,
            b.amount_minor,
        )
    }) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "elimination": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CashBasisInvBody {
    pub invoice_ref: String,
    pub net_minor: u64,
    #[serde(default = "default_vat")]
    pub vat_rate_bps: u64,
}
const fn default_vat() -> u64 { 1900 }

pub async fn api_v3_cash_basis_invoice(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CashBasisInvBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "cash-basis VAT invoicing") { return resp; }
    match st.pool.write(|db| {
        db.post_cash_basis_invoice(session.active_company_id, &b.invoice_ref, b.net_minor, b.vat_rate_bps)
    }) {
        Ok(s) => (StatusCode::OK, Json(json!({ "ok": true, "cash_basis": s }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CashBasisPayBody {
    pub invoice_ref: String,
    pub payment_minor: u64,
}

pub async fn api_v3_cash_basis_pay(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CashBasisPayBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "cash-basis VAT payments") { return resp; }
    match st.pool.write(|db| {
        db.record_cash_basis_payment(session.active_company_id, &b.invoice_ref, b.payment_minor)
    }) {
        Ok((s, released, move_id)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "cash_basis": s, "vat_released_minor": released, "move_id": move_id })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct FxRevalBody {
    pub ref_code: String,
    pub currency: String,
    pub foreign_minor: u64,
    pub booking_rate_micro: u64,
    pub closing_rate_micro: u64,
    #[serde(default)]
    pub reverse_next_period: bool,
}

pub async fn api_v3_fx_reval(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<FxRevalBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "FX revaluation") { return resp; }
    match st.pool.write(|db| {
        db.revalue_fx_open_item(
            session.active_company_id,
            &b.ref_code,
            &b.currency,
            b.foreign_minor,
            b.booking_rate_micro,
            b.closing_rate_micro,
            b.reverse_next_period,
        )
    }) {
        Ok(r) => (StatusCode::OK, Json(json!({ "ok": true, "revaluation": r }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_peppol_bis3(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut b): Json<PeppolInvoiceInput>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "PEPPOL BIS 3.0 export") { return resp; }
    if matches!(session.role, Role::AiAgent) {
        return json_err(StatusCode::FORBIDDEN, "PEPPOL BIS 3.0 export requires a human ledger role");
    }
    let target_year = b.issue_date.trim().get(0..4).and_then(|s| s.parse::<i32>().ok());
    let (is_ku, comp_stnr, comp_hrb) = match st.pool.read(|db| {
        let ku = db.check_kleinunternehmer_for_sale_in_year(session.active_company_id, target_year, b.net_minor)?;
        let (stnr, hrb) = db
            .get_company(session.active_company_id)
            .map(|c| (c.steuernummer, c.hrb_ref))
            .unwrap_or_default();
        Ok((ku, stnr, hrb))
    }) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    if is_ku && b.vat_rate_bps > 0 {
        return json_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "§ 19 UStG Kleinunternehmer cannot emit a PEPPOL BIS 3.0 invoice with vat_rate_bps > 0",
        );
    }
    if !is_ku && b.is_kleinunternehmer {
        return json_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Non-Kleinunternehmer entity cannot emit a § 19 UStG Kleinunternehmer PEPPOL BIS 3.0 invoice",
        );
    }
    b.is_kleinunternehmer = is_ku;
    if b.seller_tax_number.trim().is_empty() && !comp_stnr.trim().is_empty() {
        comp_stnr.trim().clone_into(&mut b.seller_tax_number);
    }
    if b.seller_legal_id.trim().is_empty() && !comp_hrb.trim().is_empty() {
        comp_hrb.trim().clone_into(&mut b.seller_legal_id);
    }
    if b.seller_vat_id.trim().is_empty() && b.seller_legal_id.trim().is_empty() && b.seller_id.trim().is_empty() {
        b.seller_id = format!("STATERA-CO-{}", session.active_company_id);
    }
    match build_peppol_bis3_ubl(&b) {
        Ok(xml) => match validate_peppol_bis3_rules(&xml) {
            Ok(()) => (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
                xml,
            )
                .into_response(),
            Err(errs) => json_err(StatusCode::UNPROCESSABLE_ENTITY, errs.join("; ")),
        },
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_declarative_report(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(kind): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company financial reports") { return resp; }
    match st.pool.read(|db| db.run_declarative_report(session.active_company_id, &kind)) {
        Ok(lines) => (StatusCode::OK, Json(json!({ "ok": true, "report": kind, "lines": lines }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_enterprise_protected_routes(router: Router<AppState>) -> Router<AppState> {
    wms_hr_api::attach_wms_hr_routes(
        router
            .route("/api/v3/consolidation/links", post(api_v3_consolidation_link))
            .route("/api/v3/consolidation/eliminate", post(api_v3_consolidation_eliminate))
            .route("/api/v3/vat/cash-basis/invoice", post(api_v3_cash_basis_invoice))
            .route("/api/v3/vat/cash-basis/pay", post(api_v3_cash_basis_pay))
            .route("/api/v3/fx/revalue", post(api_v3_fx_reval))
            .route("/api/v3/peppol/bis3", post(api_v3_peppol_bis3))
            .route("/api/v3/reports/{kind}", get(api_v3_declarative_report)),
    )
}

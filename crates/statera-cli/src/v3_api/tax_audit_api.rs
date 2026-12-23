//! German Tax Auditing (`Betriebsprüfung § 193 AO`, `Kassen-Nachschau § 146b AO`,
//! Auto-Generated 4-Section `GoBD` `Verfahrensdokumentation`, & Period-Scoped `GoBD Z3 index.xml`)
//! HTTP API — every statutory export carries `X-Statera-SHA3-256` & `X-Statera-Signature`.

use axum::routing::{get, post};
use axum::{Json, Router};
use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_pqc::{SigDomain, sha3_256_hex, sign_detached_in};
use statera_store::german::datev_gobd_elster::render_gobd_index_xml;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Default, Deserialize)]
pub struct AuditReadinessQuery {
    #[serde(default)]
    pub year: Option<u32>,
}

/// Attach `SHA3-256` digest and `FIPS 204 ML-DSA-65` detached signature (`SigDomain::Export`)
/// to any German tax/audit export HTTP response.
pub fn signed_export_response(
    st: &AppState,
    content_type: &'static str,
    disposition: &str,
    body: impl Into<Vec<u8>>,
) -> Response {
    let bytes: Vec<u8> = body.into();
    let sha3 = sha3_256_hex(&bytes);
    let kp = match st.pool.write(|db| db.active_audit_keypair()) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("[statera][export] audit keypair read failed: {e}");
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Statutory export signing unavailable");
        }
    };
    let sig = match sign_detached_in(SigDomain::Export, &kp, &bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[statera][export] detached export signing failed: {e}");
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Statutory export signing unavailable");
        }
    };
    let key_fp = sha3_256_hex(kp.public_key_hex.as_bytes());
    let mut resp = Response::new(axum::body::Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if let Ok(v) = HeaderValue::from_str(disposition) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = HeaderValue::from_str(&sha3) {
        h.insert("x-statera-sha3-256", v);
    }
    if let Ok(v) = HeaderValue::from_str(&sig) {
        h.insert("x-statera-signature", v);
    }
    if let Ok(v) = HeaderValue::from_str(&key_fp) {
        h.insert("x-statera-key-fp", v);
    }
    resp
}

/// Private Owner Pre-Audit `Betriebsprüfungs-Simulator` (`§ 193 AO` & `§ 146b AO` Kassen-Nachschau).
/// Explicitly denies `Role::Betriebspruefer` because pre-audit diagnostics are confidential owner work product.
pub async fn api_v3_tax_audit_readiness(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<AuditReadinessQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    if !matches!(session.role, Role::Owner | Role::Manager | Role::TaxAdvisor) {
        return json_err(
            StatusCode::FORBIDDEN,
            "Pre-audit Betriebsprüfungs-Simulator is confidential owner/advisor work product",
        );
    }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company-wide tax pre-audit readiness") {
        return resp;
    }
    let cid = session.active_company_id;
    let year = q
        .year
        .unwrap_or_else(|| u32::try_from(statera_store::slice9::berlin_today_ymd().0).unwrap_or(2026));
    match st
        .pool
        .read(|db| db.compute_tax_audit_readiness(cid, year))
    {
        Ok(report) => (StatusCode::OK, Json(json!({ "ok": true, "report": report }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Auto-generated 4-section `GoBD` `Verfahrensdokumentation` (print-ready HTML, `ML-DSA-65`-signed).
pub async fn api_v3_tax_verfahrensdoku_html(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> Response {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.render_verfahrensdokumentation_html(cid)) {
        Ok(html) => signed_export_response(
            &st,
            "text/html; charset=utf-8",
            "inline; filename=\"statera-verfahrensdokumentation.html\"",
            html,
        ),
        Err(e) => store_err_response(&e),
    }
}

/// Auto-generated 4-section `GoBD` `Verfahrensdokumentation` (Markdown, `ML-DSA-65`-signed).
pub async fn api_v3_tax_verfahrensdoku_md(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> Response {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.render_verfahrensdokumentation_md(cid)) {
        Ok(md) => signed_export_response(
            &st,
            "text/markdown; charset=utf-8",
            "attachment; filename=\"statera-verfahrensdokumentation.md\"",
            md,
        ),
        Err(e) => store_err_response(&e),
    }
}

pub fn tax_routes() -> Router<AppState> {
    use crate::v3_api::tax_api;
    Router::new()
        .route("/api/v3/tax/cockpit", get(tax_api::api_v3_tax_cockpit))
        .route("/api/v3/tax/deduction-check", post(tax_api::api_v3_tax_deduction_check))
        .route("/api/v3/tax/export/euer.xml", get(tax_api::api_v3_tax_export_euer_xml))
        .route("/api/v3/tax/export/ebilanz.xbrl.xml", get(tax_api::api_v3_tax_export_ebilanz_xbrl))
        .route("/api/v3/tax/export/susa.csv", get(tax_api::api_v3_tax_export_susa_csv))
        .route("/api/v3/tax/deadlines.ics", get(tax_api::api_v3_tax_deadlines_ics))
        .route("/api/v3/tax/filings/prepare", post(tax_api::api_v3_tax_prepare_filing))
        .route("/api/v3/tax/filings/{id}/submit", post(tax_api::api_v3_tax_submit_filing))
        .route("/api/v3/tax/filings/{id}/xml", get(tax_api::api_v3_tax_download_filing_xml))
        .route("/api/v3/tax/audit/readiness", get(api_v3_tax_audit_readiness))
        .route("/api/v3/tax/verfahrensdokumentation.html", get(api_v3_tax_verfahrensdoku_html))
        .route("/api/v3/tax/verfahrensdokumentation.md", get(api_v3_tax_verfahrensdoku_md))
        .route("/api/v3/tax/export/gdpdu-index.xml", get(api_v3_tax_export_gdpdu_index_xml))
        .route("/api/v3/tax/steuerberater-pack.zip", get(tax_api::api_v3_tax_steuerberater_pack_zip))
}
pub async fn api_v3_tax_export_gdpdu_index_xml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> Response {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.company_name(cid)) {
        Ok(cname) => signed_export_response(
            &st,
            "application/xml; charset=utf-8",
            "attachment; filename=\"index.xml\"",
            render_gobd_index_xml(&cname),
        ),
        Err(e) => store_err_response(&e),
    }
}

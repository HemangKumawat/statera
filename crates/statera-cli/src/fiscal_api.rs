//! Wave 1.3a German/EU Open-Standard Fiscal, E-Invoice (`XRechnung 3.0.2` & `ZUGFeRD 2.3 PDF/A-3b`),
//! `GoBD Z3 IDEA ZIP`, `ELSTER` XML (`UStVA` / `Organschaft`), Multi-Tx `SEPA` (`pain.001`/`pain.008`),
//! `SKR03`/`SKR04`, and `Personenkonto` HTTP API routes.

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::idempotency::InvoiceLine;
use statera_pqc::sha3_256_hex;
use statera_store::db::{StateraDb, StoreError};
use statera_store::german::{
    DeInvoiceExtended, DeInvoiceSpec, QuoteDisplayMode, SepaCreditTransfer, SepaDirectDebitItem,
    build_gobd_z3_zip, render_din5008_zugferd_pdfa3, render_elster_ustva_xml,
    render_sepa_pain001_batch_xml, render_sepa_pain008_batch_xml,
};
use statera_store::slice2::current_period_id;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

/// Build a `KoSIT` / EN 16931 [`DeInvoiceExtended`] for a company's sales order using real
/// company metadata from `SQLite` (`companies` table).
pub fn build_order_invoice_extended(
    db: &StateraDb,
    company_id: u64,
    order_id: u64,
) -> Result<Option<DeInvoiceExtended>, StoreError> {
    let comp = db.get_company(company_id).ok();
    let orders = db.list_sales_orders(company_id)?;
    let all_lines = db.list_all_order_lines()?;
    let Some(ord) = orders.into_iter().find(|o| o.id == order_id) else {
        return Ok(None);
    };
    let stored_lines: Vec<_> = all_lines.into_iter().filter(|l| l.order_id == order_id).collect();
    let invoice_lines = if stored_lines.is_empty() {
        vec![InvoiceLine {
            description: format!("Leistung ({})", ord.reference),
            net_minor: ord.unit_net_minor.saturating_mul(ord.qty),
            rate_bps: ord.vat_rate_bps,
        }]
    } else {
        stored_lines
            .into_iter()
            .map(|l| InvoiceLine {
                description: format!("{} (x{})", l.description, l.qty),
                net_minor: l.line_net_minor,
                rate_bps: l.vat_rate_bps,
            })
            .collect()
    };
    let seller_name = comp
        .as_ref()
        .map_or_else(|| "Statera Company".to_owned(), |c| c.name.clone());
    let seller_vat = comp
        .as_ref()
        .map(|c| c.vat_id.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "DE123456789".to_owned());
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let due = (Utc::now() + chrono::Duration::days(14))
        .format("%Y-%m-%d")
        .to_string();
    let base = DeInvoiceSpec {
        invoice_number: ord.reference,
        issue_date: today,
        seller_name,
        seller_vat_id: seller_vat,
        buyer_name: ord.buyer_name,
        buyer_vat_id: ord.buyer_vat,
        buyer_reference: "LEITWEG-991-00000-19".to_owned(),
        lines: invoice_lines,
    };
    let mut ext = DeInvoiceExtended::from_base(base);
    ext.due_date = due;
    if let Some(c) = comp {
        if !c.iban.trim().is_empty() {
            ext.seller_iban = c.iban.trim().replace(' ', "");
        }
        if !c.city.trim().is_empty() {
            ext.seller_city = c.city;
        }
        if !c.country.trim().is_empty() {
            ext.seller_country = c.country;
        }
    }
    if let Ok(bic) = std::env::var("STATERA_COMPANY_BIC")
        && !bic.trim().is_empty()
    {
        bic.trim().clone_into(&mut ext.seller_bic);
    }
    Ok(Some(ext))
}

#[derive(Debug, Deserialize)]
pub struct ZugferdQuery {
    #[serde(default)]
    pub mode: Option<String>,
}

fn parse_quote_mode(raw: Option<&str>) -> QuoteDisplayMode {
    match raw.unwrap_or("itemized").trim().to_ascii_lowercase().as_str() {
        "grouped" => QuoteDisplayMode::Grouped,
        "lump_sum" | "lumpsum" | "pauschal" => QuoteDisplayMode::LumpSum,
        _ => QuoteDisplayMode::Itemized,
    }
}

pub async fn api_v3_order_zugferd_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<ZugferdQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let mode = parse_quote_mode(q.mode.as_deref());
    match st
        .pool
        .read(|db| build_order_invoice_extended(db, cid, id))
    {
        Ok(Some(ext)) => {
            let pdf = render_din5008_zugferd_pdfa3(&ext, mode);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/pdf"),
                    (
                        header::CONTENT_DISPOSITION,
                        "inline; filename=\"statera-zugferd-2.3.pdf\"",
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

pub async fn api_v3_export_gobd_z3_zip(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| build_gobd_z3_zip(db, cid)) {
        Ok(zip_bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/zip"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"statera-gobd-z3-idea.zip\"",
                ),
            ],
            zip_bytes,
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ElsterUstvaQuery {
    #[serde(default)]
    pub period: Option<u64>,
    #[serde(default)]
    pub organschaft: bool,
    #[serde(default)]
    pub test: bool,
    #[serde(default)]
    pub steuernummer: Option<String>,
}

pub async fn api_v3_export_elster_ustva(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<ElsterUstvaQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let period = q.period.unwrap_or_else(current_period_id);
    match st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        let (ids, ustva) = db.compute_organschaft_ustva(cid, period, q.organschaft)?;
        Ok((comp, ids, ustva))
    }) {
        Ok((comp, _ids, ustva)) => {
            let stnr = q
                .steuernummer
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("11/123/45678");
            let xml = render_elster_ustva_xml(stnr, &comp.name, &ustva, q.test);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"elster-ustva.xml\"",
                    ),
                ],
                xml,
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct Pain001BatchBody {
    pub msg_id: String,
    #[serde(default)]
    pub execution_date: String,
    pub transfers: Vec<SepaCreditTransfer>,
    #[serde(default)]
    pub stepup_token: Option<String>,
}

pub async fn api_v3_sepa_pain001_batch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<Pain001BatchBody>,
) -> impl IntoResponse {
    if b.transfers.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "transfers must not be empty");
    }
    let cid = session.active_company_id;
    let total_minor: u64 = b.transfers.iter().map(|t| t.amount_minor).sum();
    let payload_hash = sha3_256_hex(
        format!("sepa-batch|{cid}|{}|{total_minor}", b.msg_id.trim()).as_bytes(),
    );
    let stepup_verified = match b.stepup_token.as_deref() {
        Some(tok) if !tok.trim().is_empty() => st
            .pool
            .write(|db| {
                db.consume_stepup_token(tok, &session.user_email, "approve_sepa", &payload_hash)
            })
            .unwrap_or(false),
        _ => false,
    };
    if let Err(resp) = enforce_cedar(&session, Action::ApproveSepaBatch, stepup_verified) {
        return resp;
    }
    let exec_date = if b.execution_date.trim().is_empty() {
        Utc::now().format("%Y-%m-%d").to_string()
    } else {
        b.execution_date.trim().to_owned()
    };
    let comp = st.pool.read(|db| db.get_company(cid)).ok();
    let debtor_name = comp
        .as_ref()
        .map_or_else(|| "Statera Company".to_owned(), |c| c.name.clone());
    let debtor_iban = comp
        .as_ref()
        .map(|c| c.iban.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "DE89370400440532013000".to_owned());
    let xml = render_sepa_pain001_batch_xml(
        b.msg_id.trim(),
        &exec_date,
        &debtor_name,
        &debtor_iban,
        &b.transfers,
    );
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "msg_id": b.msg_id,
            "count": b.transfers.len(),
            "total_minor": total_minor,
            "xml": xml,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct Pain008BatchBody {
    pub msg_id: String,
    #[serde(default)]
    pub collection_date: String,
    pub creditor_scheme_id: String,
    #[serde(default = "default_core")]
    pub scheme: String,
    #[serde(default = "default_rcur")]
    pub sequence_type: String,
    pub debits: Vec<SepaDirectDebitItem>,
}

fn default_core() -> String {
    "CORE".to_owned()
}
fn default_rcur() -> String {
    "RCUR".to_owned()
}

pub async fn api_v3_sepa_pain008_batch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<Pain008BatchBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    if b.debits.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "debits must not be empty");
    }
    let cid = session.active_company_id;
    let col_date = if b.collection_date.trim().is_empty() {
        Utc::now().format("%Y-%m-%d").to_string()
    } else {
        b.collection_date.trim().to_owned()
    };
    let comp = st.pool.read(|db| db.get_company(cid)).ok();
    let cred_name = comp
        .as_ref()
        .map_or_else(|| "Statera Company".to_owned(), |c| c.name.clone());
    let cred_iban = comp
        .as_ref()
        .map(|c| c.iban.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "DE89370400440532013000".to_owned());
    let xml = render_sepa_pain008_batch_xml(
        b.msg_id.trim(),
        &col_date,
        &cred_name,
        &cred_iban,
        b.creditor_scheme_id.trim(),
        &b.scheme,
        &b.sequence_type,
        &b.debits,
    );
    (StatusCode::OK, Json(json!({ "ok": true, "count": b.debits.len(), "xml": xml }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct MandateBody {
    pub mandate_ref: String,
    pub debtor_name: String,
    pub debtor_iban: String,
    #[serde(default = "default_core")]
    pub scheme: String,
    #[serde(default = "default_rcur")]
    pub sequence_type: String,
    pub signed_date: String,
}

pub async fn api_v3_upsert_sepa_mandate(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<MandateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_sepa_mandate(
            cid,
            &b.mandate_ref,
            &b.debtor_name,
            &b.debtor_iban,
            &b.scheme,
            &b.sequence_type,
            &b.signed_date,
        )
    }) {
        Ok(m) => (StatusCode::OK, Json(json!({ "ok": true, "mandate": m }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_sepa_mandates(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_sepa_mandates(cid)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "mandates": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ChartPresetBody {
    pub preset: String,
}

pub async fn api_v3_seed_chart_preset(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ChartPresetBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.seed_chart_preset(cid, b.preset.trim())) {
        Ok(count) => {
            (StatusCode::OK, Json(json!({ "ok": true, "preset": b.preset, "accounts_seeded": count })))
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PersonenkontoBody {
    pub partner_name: String,
    #[serde(default)]
    pub is_creditor: bool,
}

pub async fn api_v3_allocate_personenkonto(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PersonenkontoBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.allocate_personenkonto(cid, b.is_creditor, &b.partner_name))
    {
        Ok(code) => (StatusCode::OK, Json(json!({ "ok": true, "account_code": code }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TaxGroupBody {
    pub organtraeger_id: Option<u64>,
}

pub async fn api_v3_set_tax_group(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(subsidiary_id): AxumPath<u64>,
    Json(b): Json<TaxGroupBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    if !session.allowed_companies.contains(&subsidiary_id) {
        return json_err(StatusCode::FORBIDDEN, "subsidiary company not in user scope");
    }
    match st
        .pool
        .write(|db| db.set_tax_group_parent(subsidiary_id, b.organtraeger_id))
    {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "subsidiary_id": subsidiary_id, "organtraeger_id": b.organtraeger_id })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_fiscal_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/orders/{id}/zugferd.pdf", get(api_v3_order_zugferd_pdf))
        .route("/api/v3/export/gobd-z3.zip", get(api_v3_export_gobd_z3_zip))
        .route("/api/v3/export/elster/ustva.xml", get(api_v3_export_elster_ustva))
        .route("/api/v3/sepa/pain001-batch", post(api_v3_sepa_pain001_batch))
        .route("/api/v3/sepa/pain008-batch", post(api_v3_sepa_pain008_batch))
        .route(
            "/api/v3/sepa/mandates",
            get(api_v3_list_sepa_mandates).post(api_v3_upsert_sepa_mandate),
        )
        .route("/api/v3/accounts/chart-preset", post(api_v3_seed_chart_preset))
        .route("/api/v3/accounts/personenkonto", post(api_v3_allocate_personenkonto))
        .route("/api/v3/companies/{id}/tax-group", post(api_v3_set_tax_group))
}

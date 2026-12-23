//! Slice S8 Protected API Endpoints + Optional Local-GPU Ollama Classifier Hook:
//! - Auto-Sorting & Auto-Renaming `GoBD` Document Vault (`GET/POST /api/v1/docs`)
//! - 0%-Fee German SEPA `GiroCode` QR SVG (`GET /api/v1|v2/orders/{id}/girocode.svg`)
//! - 1-Click `DATEV EXTF` CSV (`GET /api/v1/export/datev.csv`)
//!
//! Zero unsafe code; optional local Ollama calls use `egress::pqc_client_for_url` (`LoopbackOnly`).

use std::path::PathBuf;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, render_epc_girocode_payload, render_qr_svg};
use statera_core::docvault::ClassifierHint;
use statera_store::slice8::DocIngestRequest;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

fn vault_dir_for_db(db_path: &std::path::Path) -> PathBuf {
    db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("vault"), |p| p.join("vault"))
}

/// Optional local-GPU Ollama classifier hook via SSRF-hardened `pqc_client_for_url` (`LoopbackOnly`).
pub async fn query_ollama_doc_hint_async(
    ollama_url: &str,
    model: &str,
    original_filename: &str,
    extracted_text: &str,
    known_venues: &[String],
) -> Option<ClassifierHint> {
    let base = ollama_url.trim().trim_end_matches('/');
    let gen_url = if base.contains("/api/") {
        base.to_owned()
    } else {
        format!("{base}/api/generate")
    };
    let (client, parsed) = crate::egress::pqc_client_for_url(
        &gen_url,
        crate::egress::EgressPolicy::LoopbackOnly,
        Duration::from_secs(30),
    )
    .await
    .ok()?;

    let snippet: String = extracted_text.chars().take(1800).collect();
    let venues_csv = if known_venues.is_empty() {
        "General".to_owned()
    } else {
        known_venues.join(", ")
    };
    let prompt = format!(
        "Classify this German/English business document into strict JSON with keys: \
         category (one of: incoming_invoice, outgoing_invoice, bank_statement, tax_notice, \
         contract_lease, payroll_hr, event_banquet, pos_z_report, general), \
         venue (match one of [{venues_csv}] if mentioned else null), \
         counterparty (short vendor/client/authority name), \
         doc_date (YYYY-MM-DD or null), doc_ref (short ref code or null), \
         summary (one crisp sentence).\n\
         Original filename: {original_filename}\n\
         Document text:\n{snippet}"
    );
    let resp = client
        .post(parsed)
        .json(&json!({
            "model": model,
            "prompt": prompt,
            "format": "json",
            "stream": false,
            "options": { "temperature": 0.0, "num_predict": 220 }
        }))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let outer: serde_json::Value =
        crate::egress::read_response_json_capped(resp, 1024 * 1024, "Ollama doc classifier").await.ok()?;
    let inner_str = outer.get("response")?.as_str()?;
    serde_json::from_str::<ClassifierHint>(inner_str.trim()).ok()
}

/// Synchronous wrapper for CLI document scan commands.
pub fn query_ollama_doc_hint(
    ollama_url: &str,
    model: &str,
    original_filename: &str,
    extracted_text: &str,
    known_venues: &[String],
) -> Option<ClassifierHint> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?
        .block_on(query_ollama_doc_hint_async(
            ollama_url,
            model,
            original_filename,
            extracted_text,
            known_venues,
        ))
}

#[derive(Debug, Deserialize)]
pub struct DocSearchQuery {
    #[serde(default)]
    pub q: String,
}

pub async fn api_docs_list(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<DocSearchQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "GoBD Document Vault") { return resp; }
    if session.role == statera_core::banking::Role::AiAgent && !q.q.trim().is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Full-text GoBD document search requires a human ledger role");
    }
    let cid = session.active_company_id;
    let strip_non_fiscal_pii = matches!(
        session.role,
        statera_core::banking::Role::Betriebspruefer
            | statera_core::banking::Role::TaxAdvisor
            | statera_core::banking::Role::AiAgent
    );
    match st.pool.read(|db| db.search_doc_vault_filtered(cid, &q.q, strip_non_fiscal_pii)) {
        Ok(mut rows) => {
            if session.role == statera_core::banking::Role::AiAgent { for d in &mut rows { crate::json2::redact_ai_doc(d); } }
            (
                StatusCode::OK,
                Json(json!({ "count": rows.len(), "documents": rows })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ApiDocIngestBody {
    pub original_filename: String,
    pub content_text: String,
    #[serde(default)]
    pub use_ollama: bool,
}

pub async fn api_docs_ingest(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<ApiDocIngestBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "GoBD Document Vault ingest") { return resp; }
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    let ollama_url = std::env::var("STATERA_OLLAMA_URL").ok();
    let ollama_model =
        std::env::var("STATERA_OLLAMA_MODEL").unwrap_or_else(|_| "llava:latest".to_owned());

    let venues: Vec<String> = st
        .pool
        .read(|db| db.list_venue_spaces(cid))
        .unwrap_or_default()
        .into_iter()
        .map(|v| v.venue_name)
        .collect();
    let (hint, source) = if body.use_ollama {
        if let Some(url) = ollama_url.as_deref() {
            match query_ollama_doc_hint_async(
                url,
                &ollama_model,
                &body.original_filename,
                &body.content_text,
                &venues,
            )
            .await
            {
                Some(h) => (Some(h), format!("ollama_gpu:{ollama_model}")),
                None => (None, "builtin".to_owned()),
            }
        } else {
            (None, "builtin".to_owned())
        }
    } else {
        (None, "builtin".to_owned())
    };

    let req = DocIngestRequest {
        original_filename: body.original_filename,
        raw_bytes: body.content_text.as_bytes().to_vec(),
        text_override: Some(body.content_text),
        hint,
        classifier_source: source,
    };
    match st
        .pool
        .write(|db| db.ingest_and_autosort_document(cid, Some(&vault_root), &req))
    {
        Ok(res) => (StatusCode::OK, Json(json!(res))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Render a scannable ISO/IEC 18004 SEPA `GiroCode` (`EPC069-12`) QR SVG for a company sales order.
pub async fn order_girocode_svg(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(order_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "order SEPA GiroCode QR") { return resp; }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "SEPA GiroCode QR export requires a human ledger role");
    }
    let cid = session.active_company_id;
    let res = st.pool.read(|db| {
        let comp = db.get_company(cid).ok();
        let orders = db.list_sales_orders(cid)?;
        Ok((comp, orders))
    });
    let Ok((comp, orders)) = res else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "db unavailable").into_response();
    };
    let company = comp
        .as_ref()
        .map_or_else(|| "Statera Company".to_owned(), |c| c.name.clone());
    let Some(iban) = comp
        .as_ref()
        .map(|c| c.iban.trim().replace(' ', ""))
        .filter(|s| s.len() >= 15)
        .or_else(|| std::env::var("STATERA_COMPANY_IBAN").ok().map(|s| s.trim().replace(' ', "")).filter(|s| s.len() >= 15))
    else {
        return (
            StatusCode::BAD_REQUEST,
            "Company IBAN must be configured before generating SEPA GiroCode QR",
        )
            .into_response();
    };
    let bic = std::env::var("STATERA_COMPANY_BIC").unwrap_or_default();
    let Some(order) = orders.into_iter().find(|o| o.id == order_id) else {
        return (StatusCode::NOT_FOUND, "Sales order not found").into_response();
    };
    let prepaid = st.pool.read(|db| db.order_down_payments_minor(cid, &order.reference)).unwrap_or(0);
    let remaining_payable = order.gross_total_minor.saturating_sub(prepaid);
    if remaining_payable == 0 {
        return (StatusCode::BAD_REQUEST, "Order already fully prepaid via down payment").into_response();
    }
    let rem = format!("{} {}", order.reference, order.buyer_name);
    let Some(payload) =
        render_epc_girocode_payload(&bic, &company, &iban, remaining_payable, &rem)
    else {
        return (StatusCode::BAD_REQUEST, "Invalid GiroCode parameters").into_response();
    };
    let Some(svg) = render_qr_svg(&payload, 240) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "QR encoding failed").into_response();
    };
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
        svg,
    )
        .into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct DatevExportQuery {
    #[serde(default)]
    pub year: Option<u32>,
}

/// 1-click `DATEV EXTF` Buchungsstapel CSV export (`GET /api/v1/export/datev.csv?year=YYYY`).
pub async fn api_export_datev_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<DatevExportQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    if let Some(y) = q.year
        && !(1990..=2100).contains(&y)
    {
        return json_err(StatusCode::BAD_REQUEST, "year must be between 1990 and 2100");
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.export_datev_extf_csv_for_year(cid, q.year)) {
        Ok(csv_body) => crate::v3_api::tax_audit_api::signed_export_response(
            &st,
            "text/csv; charset=utf-8",
            "attachment; filename=\"statera-datev-extf.csv\"",
            csv_body.into_bytes(),
        ),
        Err(e) => store_err_response(&e),
    }
}

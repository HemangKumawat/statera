//! Slice S8 Protected API Endpoints + Optional Local-GPU Ollama Classifier Hook:
//! - Auto-Sorting & Auto-Renaming `GoBD` Document Vault (`GET/POST /api/v1/docs`)
//! - 0%-Fee German SEPA `GiroCode` QR SVG (`GET /api/v1|v2/orders/{id}/girocode.svg`)
//! - 1-Click `DATEV EXTF` CSV (`GET /api/v1/export/datev.csv`)
//!
//! Zero unsafe code, zero extra HTTP client crates (`std::net::TcpStream` for optional Ollama).

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs as _};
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
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, store_err_response};

fn vault_dir_for_db(db_path: &std::path::Path) -> PathBuf {
    db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("vault"), |p| p.join("vault"))
}

fn decode_chunked_body(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_crlf) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_hex = String::from_utf8_lossy(&raw[pos..pos + rel_crlf]);
        let size_clean = size_hex.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(size_clean, 16) else {
            break;
        };
        pos = match pos.checked_add(rel_crlf + 2) {
            Some(p) => p,
            None => break,
        };
        let Some(end) = pos.checked_add(chunk_len) else {
            break;
        };
        if chunk_len == 0 || end > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[pos..end]);
        pos = match end.checked_add(2) {
            Some(p) => p,
            None => break,
        };
    }
    out
}

/// Optional local-GPU Ollama classifier hook (zero external crate deps, pure `TcpStream`).
pub fn query_ollama_doc_hint(
    ollama_url: &str,
    model: &str,
    original_filename: &str,
    extracted_text: &str,
    known_venues: &[String],
) -> Option<ClassifierHint> {
    let stripped = ollama_url
        .trim()
        .strip_prefix("http://")
        .unwrap_or(ollama_url.trim());
    let host_port = stripped.split('/').next()?.trim();
    let addr: SocketAddr = host_port.to_socket_addrs().ok()?.next()?;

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
    let body = serde_json::to_vec(&json!({
        "model": model,
        "prompt": prompt,
        "format": "json",
        "stream": false,
        "options": { "temperature": 0.0, "num_predict": 220 }
    }))
    .ok()?;

    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let req = format!(
        "POST /api/generate HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(req.as_bytes()).ok()?;
    stream.write_all(&body).ok()?;
    stream.flush().ok()?;

    let mut raw_resp = Vec::new();
    let _ = stream.read_to_end(&mut raw_resp);
    let sep = raw_resp.windows(4).position(|w| w == b"\r\n\r\n")?;
    let header_str = String::from_utf8_lossy(&raw_resp[..sep]).to_ascii_lowercase();
    let body_bytes = if header_str.contains("transfer-encoding: chunked") {
        decode_chunked_body(&raw_resp[sep + 4..])
    } else {
        raw_resp[sep + 4..].to_vec()
    };

    let outer: serde_json::Value = serde_json::from_slice(&body_bytes).ok()?;
    let inner_str = outer.get("response")?.as_str()?;
    serde_json::from_str::<ClassifierHint>(inner_str.trim()).ok()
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
    let cid = session.active_company_id;
    let strip_non_fiscal_pii = matches!(
        session.role,
        statera_core::banking::Role::Betriebspruefer
            | statera_core::banking::Role::TaxAdvisor
            | statera_core::banking::Role::AiAgent
    );
    match st.pool.read(|db| db.search_doc_vault(cid, &q.q)) {
        Ok(mut rows) => {
            if strip_non_fiscal_pii {
                rows.retain(|d| !matches!(d.category.as_str(), "payroll_hr" | "contract_lease"));
            }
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
            match query_ollama_doc_hint(
                url,
                &ollama_model,
                &body.original_filename,
                &body.content_text,
                &venues,
            ) {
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
    let rem = format!("{} {}", order.reference, order.buyer_name);
    let Some(payload) =
        render_epc_girocode_payload(&bic, &company, &iban, order.gross_total_minor, &rem)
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

/// 1-click `DATEV EXTF` Buchungsstapel CSV export (`GET /api/v1/export/datev.csv`).
pub async fn api_export_datev_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.export_datev_extf_csv(cid)) {
        Ok(csv_body) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"statera-datev-extf.csv\"",
                ),
            ],
            csv_body,
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

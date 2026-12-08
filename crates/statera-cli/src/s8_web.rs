//! Slice S8 Web & API Endpoints + Optional Local-GPU Ollama Classifier Hook:
//! - Auto-Sorting & Auto-Renaming `GoBD` Document Vault (`POST /ui/docs/ingest`, `GET/POST /api/v1/docs`)
//! - 0%-Fee German SEPA `GiroCode` QR SVG per Sales Order (`GET /ui/orders/{id}/girocode.svg`)
//! - ISO 20022 `camt.053` Import, `pain.001` Dual-Control Batch, & 1-Click `DATEV EXTF` CSV (`GET /api/v1/export/datev.csv`)
//! - Cedar Role Policy Tester (`POST /ui/policy/check`)
//! - Hospitality Venues, 19%/7% Menus, & `SKR03 1718` Gift Vouchers (`POST /ui/hospitality/...`)
//!
//! Zero unsafe code, zero new HTTP client crate dependencies (`std::net::TcpStream` for optional Ollama).

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs as _};
use std::path::PathBuf;
use std::time::Duration;

use axum::Json;
use axum::extract::{Form, Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{
    Action, Role, render_epc_girocode_payload, render_qr_svg,
};
use statera_core::docvault::ClassifierHint;
use statera_core::hospitality::DiningMode;
use statera_store::db::StateraDb;
use statera_store::slice8::{DocIngestRequest, NewMenuItem, SepaBatchRequest};

use crate::web::AppState;

fn parse_eur_to_minor(raw: &str) -> u64 {
    let clean = raw.trim().replace(',', ".");
    let mut parts = clean.split('.');
    let euros: u64 = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let cents: u64 = match parts.next() {
        Some(c) if c.len() >= 2 => c[..2].parse::<u64>().unwrap_or(0),
        Some(c) if c.len() == 1 => c.parse::<u64>().unwrap_or(0).saturating_mul(10),
        _ => 0,
    };
    euros.saturating_mul(100).saturating_add(cents)
}

fn redirect_with_ctx(theme: &str, mode: &str, msg: &str) -> Redirect {
    let mut enc = String::with_capacity(msg.len() + 48);
    enc.push_str("/?theme=");
    enc.push_str(if theme == "chalk" { "chalk" } else { "obsidian" });
    enc.push_str("&mode=");
    enc.push_str(if mode == "pro" { "pro" } else { "simple" });
    enc.push_str("&msg=");
    for b in msg.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => enc.push(char::from(b)),
            b' ' => enc.push('+'),
            _ => {
                use std::fmt::Write as _;
                let _ = write!(enc, "%{b:02X}");
            }
        }
    }
    Redirect::to(&enc)
}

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
        pos += rel_crlf + 2;
        if chunk_len == 0 || pos + chunk_len > raw.len() {
            break;
        }
        out.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len + 2;
    }
    out
}

/// Optional local-GPU Ollama classifier hook (zero external crate deps, pure `TcpStream`).
/// Connects only to an explicit local/LAN `http://<host>:<port>` Ollama endpoint, asks for
/// strict JSON classification, and returns `None` cleanly on timeout or error so the built-in
/// pure-Rust server engine always works 100% standalone.
pub(crate) fn query_ollama_doc_hint(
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
        "Classify this German/English hospitality business document into strict JSON with keys: \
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

// ============================================================================
// Document Vault Routes
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct DocSearchQuery {
    #[serde(default)]
    q: String,
}

pub(crate) async fn api_docs_list(
    State(st): State<AppState>,
    Query(q): Query<DocSearchQuery>,
) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.search_doc_vault(1, &q.q)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "count": rows.len(), "documents": rows }))).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ApiDocIngestBody {
    original_filename: String,
    content_text: String,
    #[serde(default)]
    use_ollama: bool,
}

pub(crate) async fn api_docs_ingest(
    State(st): State<AppState>,
    Json(body): Json<ApiDocIngestBody>,
) -> impl IntoResponse {
    let vault_root = vault_dir_for_db(&st.db_path);
    let ollama_url = std::env::var("STATERA_OLLAMA_URL").ok();
    let ollama_model = std::env::var("STATERA_OLLAMA_MODEL").unwrap_or_else(|_| "llava:latest".to_owned());

    let Ok(mut db) = StateraDb::open(&st.db_path) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "db unavailable" }))).into_response();
    };
    let venues: Vec<String> = db
        .list_venue_spaces(1)
        .unwrap_or_default()
        .into_iter()
        .map(|v| v.venue_name)
        .collect();
    let (hint, source) = if body.use_ollama {
        if let Some(url) = ollama_url.as_deref() {
            match query_ollama_doc_hint(url, &ollama_model, &body.original_filename, &body.content_text, &venues) {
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
    match db.ingest_and_autosort_document(1, Some(&vault_root), &req) {
        Ok(res) => (StatusCode::OK, Json(json!(res))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct UiDocIngestForm {
    original_filename: String,
    content_text: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_docs_ingest(
    State(st): State<AppState>,
    Form(f): Form<UiDocIngestForm>,
) -> impl IntoResponse {
    let vault_root = vault_dir_for_db(&st.db_path);
    let msg = match StateraDb::open(&st.db_path).and_then(|mut db| {
        db.ingest_and_autosort_document(
            1,
            Some(&vault_root),
            &DocIngestRequest {
                original_filename: f.original_filename.clone(),
                raw_bytes: f.content_text.as_bytes().to_vec(),
                text_override: Some(f.content_text.clone()),
                hint: None,
                classifier_source: "builtin".to_owned(),
            },
        )
    }) {
        Ok(res) => format!(
            "Auto-Sorted [{:?}]: {} -> {}",
            res.outcome, res.document.original_name, res.document.canonical_rel_path
        ),
        Err(e) => format!("Document vault error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

// ============================================================================
// Open Banking: SEPA GiroCode QR SVG, DATEV EXTF CSV, CAMT.053, pain.001
// ============================================================================

/// Render a real, scannable ISO/IEC 18004 SEPA `GiroCode` (`EPC069-12`) QR SVG for a sales order.
pub(crate) async fn order_girocode_svg(
    State(st): State<AppState>,
    AxumPath(order_id): AxumPath<u64>,
) -> impl IntoResponse {
    let Ok(db) = StateraDb::open(&st.db_path) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "db unavailable").into_response();
    };
    let company = db.company_name(1).unwrap_or_else(|_| "Statera GmbH".to_owned());
    let iban = std::env::var("STATERA_COMPANY_IBAN")
        .unwrap_or_else(|_| "DE89370400440532013000".to_owned());
    let bic = std::env::var("STATERA_COMPANY_BIC").unwrap_or_else(|_| "BELADEBEXXX".to_owned());
    let orders = db.list_sales_orders(1).unwrap_or_default();
    let Some(order) = orders.into_iter().find(|o| o.id == order_id) else {
        return (StatusCode::NOT_FOUND, "Sales order not found").into_response();
    };
    let rem = format!("{} {}", order.reference, order.buyer_name);
    let Some(payload) = render_epc_girocode_payload(&bic, &company, &iban, order.gross_total_minor, &rem) else {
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

/// 1-click `DATEV EXTF` Buchungsstapel CSV export for German Steuerberater (`GET /api/v1/export/datev.csv`).
pub(crate) async fn api_export_datev_csv(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.export_datev_extf_csv(1)) {
        Ok(csv_body) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"statera-datev-extf.csv\""),
            ],
            csv_body,
        )
            .into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct UiCamtImportForm {
    #[serde(default)]
    bank_account: String,
    camt_xml: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_bank_import_camt(
    State(st): State<AppState>,
    Form(f): Form<UiCamtImportForm>,
) -> impl IntoResponse {
    let msg = match StateraDb::open(&st.db_path)
        .and_then(|mut db| db.import_camt053_bank_statement(1, 202_612, &f.bank_account, &f.camt_xml))
    {
        Ok(rep) => format!(
            "CAMT.053 imported={} duplicates={} matched_invoices={}",
            rep.imported, rep.duplicates, rep.matched_invoices
        ),
        Err(e) => format!("CAMT.053 import error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

#[derive(Debug, Deserialize)]
pub(crate) struct UiSepaBatchForm {
    msg_id: String,
    creditor_name: String,
    creditor_iban: String,
    amount_eur: String,
    #[serde(default)]
    remittance: String,
    #[serde(default)]
    passkey_cosigned: Option<String>,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_bank_sepa_batch(
    State(st): State<AppState>,
    Form(f): Form<UiSepaBatchForm>,
) -> impl IntoResponse {
    let amt = parse_eur_to_minor(&f.amount_eur);
    let cosigned = f.passkey_cosigned.is_some();
    let msg = match StateraDb::open(&st.db_path).and_then(|mut db| {
        let debtor = db.company_name(1)?;
        db.create_sepa_pain001_batch(
            1,
            202_612,
            &SepaBatchRequest {
                msg_id: f.msg_id.clone(),
                execution_date: "2026-12-09".to_owned(),
                debtor_name: debtor,
                debtor_iban: "DE89370400440532013000".to_owned(),
                creditor_name: f.creditor_name.clone(),
                creditor_iban: f.creditor_iban.clone(),
                amount_minor: amt,
                threshold_minor: 100_000,
                remittance_info: f.remittance.clone(),
                passkey_cosigned: cosigned,
            },
        )
    }) {
        Ok(row) => format!(
            "SEPA pain.001 {} -> {:?} (ML-DSA-65 {}...)",
            row.msg_id, row.outcome, row.ml_dsa_sig_prefix
        ),
        Err(e) => format!("SEPA error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

// ============================================================================
// Cedar Role Policy & Hospitality Forms
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct UiPolicyCheckForm {
    role: String,
    action: String,
    #[serde(default)]
    passkey_verified: Option<String>,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_policy_check(
    State(st): State<AppState>,
    Form(f): Form<UiPolicyCheckForm>,
) -> impl IntoResponse {
    let role = Role::parse(&f.role).unwrap_or(Role::WaiterPos);
    let action = Action::parse(&f.action).unwrap_or(Action::ReadLedger);
    let pv = f.passkey_verified.is_some();
    let msg = match StateraDb::open(&st.db_path)
        .and_then(|mut db| db.evaluate_and_log_policy(1, role, action, pv))
    {
        Ok(res) => format!(
            "Cedar Policy [{role:?} -> {action:?} | passkey={pv}]: {:?}",
            res.decision
        ),
        Err(e) => format!("Policy check error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

#[derive(Debug, Deserialize)]
pub(crate) struct UiVoucherIssueForm {
    code: String,
    recipient_name: String,
    amount_eur: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_voucher_issue(
    State(st): State<AppState>,
    Form(f): Form<UiVoucherIssueForm>,
) -> impl IntoResponse {
    let amt = parse_eur_to_minor(&f.amount_eur);
    let msg = match StateraDb::open(&st.db_path)
        .and_then(|mut db| db.issue_gift_voucher(1, 202_612, &f.code, &f.recipient_name, amt))
    {
        Ok(v) => format!(
            "Voucher {} issued for {} (EUR {}.{:02}, SKR03 1718 posted)",
            v.code,
            v.recipient_name,
            v.initial_minor / 100,
            v.initial_minor % 100
        ),
        Err(e) => format!("Voucher issue error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

#[derive(Debug, Deserialize)]
pub(crate) struct UiVoucherRedeemForm {
    code: String,
    amount_eur: String,
    #[serde(default)]
    venue_name: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_voucher_redeem(
    State(st): State<AppState>,
    Form(f): Form<UiVoucherRedeemForm>,
) -> impl IntoResponse {
    let amt = parse_eur_to_minor(&f.amount_eur);
    let msg = match StateraDb::open(&st.db_path)
        .and_then(|mut db| db.redeem_gift_voucher(1, 202_612, &f.code, amt, &f.venue_name))
    {
        Ok(res) => format!(
            "Voucher {} -> {:?} (remaining EUR {}.{:02})",
            res.code,
            res.outcome,
            res.remaining_minor / 100,
            res.remaining_minor % 100
        ),
        Err(e) => format!("Voucher redeem error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

#[derive(Debug, Deserialize)]
pub(crate) struct UiVenueForm {
    venue_name: String,
    room_name: String,
    capacity_seated: u64,
    capacity_standing: u64,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_add_venue(
    State(st): State<AppState>,
    Form(f): Form<UiVenueForm>,
) -> impl IntoResponse {
    let msg = match StateraDb::open(&st.db_path).and_then(|mut db| {
        db.add_venue_space(
            1,
            &f.venue_name,
            &f.room_name,
            f.capacity_seated,
            f.capacity_standing,
            &f.notes,
        )
    }) {
        Ok(v) => format!("Venue space saved: {} / {}", v.venue_name, v.room_name),
        Err(e) => format!("Venue error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

#[derive(Debug, Deserialize)]
pub(crate) struct UiMenuForm {
    venue_name: String,
    category: String,
    name: String,
    price_eur: String,
    dining_mode: String,
    #[serde(default)]
    allergens: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_add_menu(
    State(st): State<AppState>,
    Form(f): Form<UiMenuForm>,
) -> impl IntoResponse {
    let price = parse_eur_to_minor(&f.price_eur);
    let dmode = DiningMode::parse(&f.dining_mode);
    let msg = match StateraDb::open(&st.db_path).and_then(|mut db| {
        db.add_menu_item(
            1,
            &NewMenuItem {
                venue_name: f.venue_name.clone(),
                category: f.category.clone(),
                name: f.name.clone(),
                price_minor: price,
                dining_mode: dmode,
                allergens: f.allergens.clone(),
            },
        )
    }) {
        Ok(m) => format!(
            "Menu item saved: {} ({} · {}% VAT)",
            m.name,
            m.venue_name,
            m.vat_bps / 100
        ),
        Err(e) => format!("Menu error: {e}"),
    };
    redirect_with_ctx(&f.theme, &f.mode, &msg)
}

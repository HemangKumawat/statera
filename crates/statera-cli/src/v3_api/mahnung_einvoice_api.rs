//! `v0.15.0` APIs:
//! - `POST /api/v3/accounting/einvoice-import` (1-click `XRechnung`/`ZUGFeRD` upload -> `GoBD` Vault + Draft Vendor Bill)
//! - `POST /api/v3/accounting/orders/{id}/mahnung` & `GET .../mahnungen` (3-stage German DIN 5008 Mahnung)
//! - `GET|POST /api/v3/company/branding` & `GET /api/v2/public/branding` (Org brand color/logo + setup status)
//! - `POST /api/v3/ai/generative-ui/stream` (SSE line-by-line `OpenUI` Lang streaming)
//! - `GET /api/v3/ai/generative-ui/saved/{id}/cartridge.toml` (Shareable GitHub/Omarchy cartridge export)

use std::convert::Infallible;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::Router;
use futures_util::stream;
use serde::{Deserialize, Serialize};
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::docvault::ClassifierHint;
use statera_store::german::einvoice_parse::parse_inbound_einvoice_bytes;
use statera_store::german::mahnung_einvoice::IssueMahnungSpec;
use statera_store::slice8::DocIngestRequest;

use crate::v2_api::vault_dir_for_db;
use crate::v3_api::generative_ui_api::{
    GenerativeUiReq, compose_generative_ui_core, read_saved_surfaces,
};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v3/accounting/einvoice-import",
            post(api_v3_einvoice_import).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route(
            "/api/v3/accounting/orders/{id}/mahnung",
            post(api_v3_issue_mahnung),
        )
        .route(
            "/api/v3/accounting/orders/{id}/mahnungen",
            get(api_v3_list_order_mahnungen),
        )
        .route(
            "/api/v3/company/branding",
            get(api_v3_get_branding).post(api_v3_update_branding),
        )
        .route(
            "/api/v3/ai/generative-ui/stream",
            post(api_v3_generative_ui_stream),
        )
        .route(
            "/api/v3/ai/generative-ui/saved/{id}/cartridge.toml",
            get(api_v3_export_surface_cartridge_toml),
        )
}

#[derive(Debug, Default, Deserialize)]
struct EinvoiceImportQuery {
    #[serde(default)]
    filename: String,
    #[serde(default)]
    venue: String,
}

async fn api_v3_einvoice_import(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<EinvoiceImportQuery>,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "E-Rechnung import") { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "E-Rechnung import requires unscoped Owner or Manager role");
    }
    if body.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Uploaded E-Rechnung file is empty");
    }
    let parsed = match parse_inbound_einvoice_bytes(&body) {
        Ok(p) => p,
        Err(msg) => return json_err(StatusCode::UNPROCESSABLE_ENTITY, msg),
    };
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    let clean_name: String = q
        .filename
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') { c } else { '_' })
        .take(120)
        .collect();
    let filename = if clean_name.is_empty() {
        if body.starts_with(b"%PDF-") {
            format!("einvoice_{}.pdf", parsed.invoice_number.replace('/', "-"))
        } else {
            format!("einvoice_{}.xml", parsed.invoice_number.replace('/', "-"))
        }
    } else {
        clean_name
    };
    let req = DocIngestRequest {
        original_filename: filename,
        raw_bytes: body.to_vec(),
        text_override: Some(format!(
            "E-Rechnung {} {} {} EUR {}.{:02}",
            parsed.format, parsed.invoice_number, parsed.seller_name,
            parsed.gross_total_minor / 100, parsed.gross_total_minor % 100
        )),
        hint: Some(ClassifierHint {
            category: Some("incoming_invoice".to_owned()),
            venue: (!q.venue.trim().is_empty()).then(|| q.venue.trim().to_owned()),
            counterparty: (!parsed.seller_name.trim().is_empty()).then(|| parsed.seller_name.clone()),
            doc_date: (!parsed.issue_date.trim().is_empty()).then(|| parsed.issue_date.clone()),
            doc_ref: (!parsed.invoice_number.trim().is_empty()).then(|| parsed.invoice_number.clone()),
            summary: Some(format!("{} ({}) · IBAN {}", parsed.seller_name, parsed.format, parsed.seller_iban)),
        }),
        classifier_source: format!("einvoice_import:{}", parsed.format),
    };
    let venue_copy = q.venue.trim().to_owned();
    let parsed_for_tx = parsed.clone();
    match st.pool.write(|db| {
        let doc_res = db.ingest_and_autosort_document(cid, Some(&vault_root), &req)?;
        let auto = db.try_autocreate_einvoice_vendor_bill_parsed(
            cid,
            Some(doc_res.document.id),
            &parsed_for_tx,
            &venue_copy,
        )?;
        Ok((doc_res, auto))
    }) {
        Ok((doc_res, Some(auto))) => {
            st.emit_for(cid, "docs", &format!("Archived E-Rechnung {}", doc_res.document.canonical_filename));
            st.emit_for(cid, "accounting", &format!("Auto-drafted vendor bill {} ({})", auto.bill.reference, auto.bill.supplier_name));
            (StatusCode::OK, Json(json!({
                "ok": true,
                "created_new": auto.created_new,
                "parsed": auto.parsed,
                "bill": auto.bill,
                "document": doc_res.document,
            }))).into_response()
        }
        Ok((doc_res, None)) => (StatusCode::OK, Json(json!({
            "ok": true,
            "created_new": false,
            "parsed": parsed,
            "document": doc_res.document,
        }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_v3_issue_mahnung(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(order_id): AxumPath<u64>,
    Json(body): Json<IssueMahnungSpec>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "German Mahnung dunning") { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Issuing Mahnungen requires unscoped Owner or Manager role");
    }
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    let actor = session.user_email;
    match st.pool.write(|db| db.issue_german_mahnung(cid, order_id, Some(&vault_root), &body, &actor)) {
        Ok(outcome) => {
            st.emit_for(cid, "accounting", &format!("Issued Mahnung stage {} for order #{order_id}", outcome.mahnung.stage));
            st.emit_for(cid, "docs", &format!("Archived Mahnung PDF {}", outcome.doc_filename));
            (StatusCode::OK, Json(json!({ "ok": true, "result": outcome }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_v3_list_order_mahnungen(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(order_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "Mahnung history") { return r; }
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AI agents cannot inspect customer dunning history");
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_mahnungen_for_order(cid, order_id)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "mahnungen": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_v3_get_branding(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(r) = super::pwa_sync_api::require_any_workspace_role(&session) { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.get_company_branding(cid)) {
        Ok(branding) => (StatusCode::OK, Json(json!({ "ok": true, "branding": branding }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct BrandingUpdateBody {
    #[serde(default)]
    brand_color: Option<String>,
    #[serde(default)]
    brand_logo_url: Option<String>,
    #[serde(default)]
    mark_setup_completed: bool,
}

async fn api_v3_update_branding(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<BrandingUpdateBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may update organization branding");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| {
        db.update_company_branding(
            cid,
            b.brand_color.as_deref(),
            b.brand_logo_url.as_deref(),
            b.mark_setup_completed,
            &actor,
        )
    }) {
        Ok(branding) => {
            st.emit_for(cid, "accounting", &format!("Updated organization branding ({})", branding.brand_color));
            (StatusCode::OK, Json(json!({ "ok": true, "branding": branding }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub(super) async fn api_v2_public_branding(State(st): State<AppState>) -> impl IntoResponse {
    match st.pool.read(statera_store::db::StateraDb::get_primary_public_branding) {
        Ok(branding) => (
            StatusCode::OK,
            [(header::CACHE_CONTROL, "no-cache")],
            Json(json!({ "ok": true, "branding": branding })),
        ).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_v3_generative_ui_stream(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(req): Json<GenerativeUiReq>,
) -> axum::response::Response {
    let outcome = match compose_generative_ui_core(&st, &session, &req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let mut events: Vec<Result<Event, Infallible>> = Vec::new();
    let meta = json!({
        "title": outcome.title,
        "engine": outcome.engine,
        "provider": outcome.provider,
    }).to_string();
    events.push(Ok(Event::default().event("meta").data(meta)));
    for line in outcome.openui_code.lines() {
        let chunk = json!({ "line": line }).to_string();
        events.push(Ok(Event::default().event("chunk").data(chunk)));
    }
    let done = json!({
        "ok": true,
        "title": outcome.title,
        "engine": outcome.engine,
        "provider": outcome.provider,
        "openui_code": outcome.openui_code,
    }).to_string();
    events.push(Ok(Event::default().event("done").data(done)));
    Sse::new(stream::iter(events))
        .keep_alive(KeepAlive::default())
        .into_response()
}

#[derive(Serialize)]
struct ExportedCartridgeMeta {
    slug: String,
    name: String,
    version: String,
    description: String,
    author: String,
    pin_overview: bool,
    pin_sidebar: bool,
}

#[derive(Serialize)]
struct ExportedOpenUiSection {
    code: String,
}

#[derive(Serialize)]
struct ExportedCartridgeDoc {
    schema_version: u8,
    kind: &'static str,
    cartridge: ExportedCartridgeMeta,
    openui: ExportedOpenUiSection,
}

async fn api_v3_export_surface_cartridge_toml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(r) = deny_venue_scoped(&session, "mini-app cartridge export") { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Exporting mini-app cartridges requires unscoped Owner or Manager role");
    }
    let items = read_saved_surfaces(&st, session.active_company_id);
    let Some(surface) = items.into_iter().find(|s| s.id == id) else {
        return json_err(StatusCode::NOT_FOUND, "Saved mini-app surface not found");
    };
    let slug: String = surface
        .title
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let safe_slug = if slug.is_empty() { format!("miniapp-{}", surface.id) } else { slug.chars().take(40).collect() };
    let clean_ctrl = |s: &str, keep_nl: bool| -> String {
        s.chars()
            .filter(|&c| (keep_nl && c == '\n') || (!c.is_control() && c != '\u{007f}'))
            .collect()
    };
    let doc = ExportedCartridgeDoc {
        schema_version: 1,
        kind: "openui_miniapp",
        cartridge: ExportedCartridgeMeta {
            slug: safe_slug.clone(),
            name: clean_ctrl(&surface.title, false),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            description: clean_ctrl(if surface.prompt.is_empty() { &surface.title } else { &surface.prompt }, false),
            author: clean_ctrl(&surface.created_by, false),
            pin_overview: surface.pin_overview,
            pin_sidebar: surface.pin_sidebar,
        },
        openui: ExportedOpenUiSection {
            code: clean_ctrl(&surface.openui_code.replace("\r\n", "\n"), true),
        },
    };
    let Ok(serialized) = toml::to_string_pretty(&doc) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to serialize cartridge TOML");
    };
    let toml_body = format!("# Statera OpenUI Mini-App Cartridge (Omarchy-style shareable GitHub plugin)\n{serialized}");
    let disp = format!("attachment; filename=\"statera-{safe_slug}.toml\"");
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/toml; charset=utf-8".to_owned()),
            (header::CONTENT_DISPOSITION, disp),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        toml_body,
    )
        .into_response()
}

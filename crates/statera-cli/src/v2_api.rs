//! Statera v2 REST JSON API, binary document upload/preview, live public E-Sign & Banquet
//! Enquiry endpoints, and embedded React/Vite Stark Varg SPA asset server.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::{AdDestination, SixChannel};
use statera_core::banking::{Action, Role};
use statera_core::growth::{Channel, ConsentBasis, DndStatus, hospitality_snapshot_preset};
use statera_core::hospitality::DiningMode;
use statera_core::idempotency::InvoiceLine;
use statera_core::pos::PaymentMethod;
use statera_store::db::StateraDb;
use statera_store::german::{DeInvoiceSpec, render_xrechnung_ubl_xml};
use statera_store::slice34::NewSalesOrder;
use statera_store::slice6::NewOpportunity;
use statera_store::slice7::CapiDispatchRequest;
use statera_store::slice8::{DocIngestRequest, NewMenuItem, SepaBatchRequest};
use statera_store::slice9::{ContactMetaRow, NewBanquetBooking, PosCheckItem};

use crate::web::AppState;

include!(concat!(env!("OUT_DIR"), "/embedded_ui.rs"));

fn vault_dir_for_db(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        .join("vault")
}

fn json_err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

fn open_db(st: &AppState) -> Result<StateraDb, Response> {
    StateraDb::open(&st.db_path).map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

// ============================================================================
// Embedded SPA Asset & Route Serving
// ============================================================================

pub(crate) async fn serve_spa_index() -> impl IntoResponse {
    if let Some((bytes, mime)) = lookup_ui_asset("index.html") {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response();
    }
    (
        StatusCode::OK,
        Html(
            "<!doctype html><html><body style='font-family:system-ui;padding:2rem'><h1>Statera v2 UI not built</h1><p>Run <code>npm run build</code> inside <code>ui/app</code> and rebuild the binary.</p></body></html>",
        ),
    )
        .into_response()
}

pub(crate) async fn serve_spa_asset(AxumPath(path): AxumPath<String>) -> impl IntoResponse {
    let clean = path.trim_start_matches('/');
    if clean.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let key = format!("assets/{clean}");
    if let Some((bytes, mime)) = lookup_ui_asset(&key) {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            bytes,
        )
            .into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

pub(crate) async fn serve_spa_static_root(AxumPath(file): AxumPath<String>) -> impl IntoResponse {
    if let Some((bytes, mime)) = lookup_ui_asset(&file) {
        return (StatusCode::OK, [(header::CONTENT_TYPE, mime)], bytes).into_response();
    }
    serve_spa_index().await.into_response()
}

// ============================================================================
// Unified Bootstrap (One Atomic Read for All 11 Workspaces)
// ============================================================================

pub(crate) async fn api_v2_bootstrap(State(st): State<AppState>) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    if let Err(e) = db.ensure_slice9_tables() {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    if let Err(e) = db.ensure_slice10_tables() {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let company_name = db
        .company_name(1)
        .unwrap_or_else(|_| "Sodhi Gastro Group GmbH".to_owned());
    let verification = db.verify_all().ok();
    let venues = db.list_venue_spaces(1).unwrap_or_default();
    let menu_items = db.list_menu_items(1).unwrap_or_default();
    let contacts_raw = db.list_crm_contacts(1).unwrap_or_default();
    let metas: HashMap<u64, ContactMetaRow> = db
        .list_contact_metas()
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.contact_id, m))
        .collect();
    let contacts: Vec<serde_json::Value> = contacts_raw
        .into_iter()
        .map(|c| {
            let meta = metas.get(&c.id);
            let attr = db.get_attribution(c.id).ok().flatten();
            json!({
                "id": c.id,
                "name": c.name,
                "email_lower": c.email_lower,
                "phone_e164": c.phone_e164,
                "global_dnd": c.global_dnd,
                "email_dnd": c.email_dnd,
                "sms_dnd": c.sms_dnd,
                "whatsapp_dnd": c.whatsapp_dnd,
                "tags": c.tags,
                "source_utm": c.source_utm,
                "lead_score": meta.map_or(55, |m| m.lead_score),
                "segment": meta.map_or("Lead", |m| m.segment.as_str()),
                "company_name": meta.map_or("", |m| m.company_name.as_str()),
                "preferred_venue": meta.map_or("Tegeler Seeterrassen", |m| m.preferred_venue.as_str()),
                "notes": meta.map_or("", |m| m.notes.as_str()),
                "attribution": attr,
            })
        })
        .collect();
    let opp_extras = db.list_opp_extras().unwrap_or_default();
    let opportunities_raw = db.list_crm_opportunities(1).unwrap_or_default();
    let pipeline_open_minor: u64 = opportunities_raw
        .iter()
        .filter(|o| o.status == statera_core::growth::OppStatus::Open)
        .map(|o| o.monetary_value_minor)
        .sum();
    let opportunities: Vec<serde_json::Value> = opportunities_raw
        .into_iter()
        .map(|o| {
            let ex = opp_extras.get(&o.id);
            let mut val = json!(o);
            if let Some(obj) = val.as_object_mut() {
                obj.insert(
                    "expected_close".to_owned(),
                    json!(ex.map_or("", |e| e.0.as_str())),
                );
                obj.insert(
                    "lost_reason".to_owned(),
                    json!(ex.map_or("", |e| e.1.as_str())),
                );
            }
            val
        })
        .collect();
    let inbox_messages = db.list_inbox_messages(1, 200).unwrap_or_default();
    let inbox_snippets = db.list_inbox_snippets(1).unwrap_or_default();
    let banquet_bookings = db.list_banquet_bookings(1).unwrap_or_default();
    let orders = db.list_sales_orders(1).unwrap_or_default();
    let order_lines = db.list_all_order_lines().unwrap_or_default();
    let vendor_bills = db.list_vendor_bills(1).unwrap_or_default();
    let pos_sessions = db.list_pos_sessions(1).unwrap_or_default();
    let pos_tables = db.list_pos_tables(1).unwrap_or_default();
    let kitchen_tickets = db.list_kitchen_tickets(1).unwrap_or_default();
    let gift_vouchers = db.list_gift_vouchers(1).unwrap_or_default();
    let bank_transactions = db.list_bank_transactions(1).unwrap_or_default();
    let sepa_batches = db.list_sepa_batches(1).unwrap_or_default();
    let trial_balance = db.trial_balance(1).unwrap_or_default();
    let journal_moves = db.list_journal_moves_detailed(1).unwrap_or_default();
    let documents = db.list_doc_vault(1).unwrap_or_default();
    let sign_templates = db.list_sign_templates(1).unwrap_or_default();
    let sign_extras = db.list_sign_extras().unwrap_or_default();
    let sign_requests_raw = db.list_sign_requests(1).unwrap_or_default();
    let pending_sign_count = sign_requests_raw.iter().filter(|s| s.status != "signed").count();
    let sign_requests: Vec<serde_json::Value> = sign_requests_raw
        .into_iter()
        .map(|s| {
            let ex = sign_extras.get(&s.id);
            let mut val = json!(s);
            if let Some(obj) = val.as_object_mut() {
                obj.insert(
                    "signature_image_b64".to_owned(),
                    json!(ex.map_or("", |e| e.signature_image_b64.as_str())),
                );
                obj.insert(
                    "countersigner_name".to_owned(),
                    json!(ex.map_or("", |e| e.countersigner_name.as_str())),
                );
                obj.insert(
                    "countersigned_at".to_owned(),
                    json!(ex.and_then(|e| e.countersigned_at.as_deref())),
                );
            }
            val
        })
        .collect();
    let workflow_rules = db.list_workflow_rules(1).unwrap_or_default();
    let trigger_links = db.list_trigger_links(1).unwrap_or_default();
    let capi_outbox = db.list_capi_outbox(1, 100).unwrap_or_default();
    let roas = db.compute_cash_roas_summary(1).ok();
    let employees = db.list_staff_employees(1).unwrap_or_default();
    let shifts = db.list_staff_shifts(1).unwrap_or_default();
    let approvals = db.list_proposals().unwrap_or_default();
    let project_tasks = db.list_project_tasks(1).unwrap_or_default();
    let campaigns = db.list_campaigns(1).unwrap_or_default();
    let custom_forms = db.list_custom_forms(1).unwrap_or_default();
    let stock_levels = db.list_stock_levels(1).unwrap_or_default();
    let purchase_orders = db.list_purchase_orders(1).unwrap_or_default();
    let fixed_assets = db.list_fixed_assets(1).unwrap_or_default();
    let subscriptions = db.list_subscriptions(1).unwrap_or_default();
    let loyalty_accounts = db.list_loyalty_accounts(1).unwrap_or_default();
    let users = db.list_app_users().unwrap_or_default();
    let company_entities = db.list_company_entities().unwrap_or_default();
    let transport_outbox = db.list_transport_outbox(1).unwrap_or_default();

    let unmatched_bank_count = bank_transactions
        .iter()
        .filter(|t| t.matched_ref.trim().is_empty())
        .count();
    let active_bookings_count = banquet_bookings
        .iter()
        .filter(|b| b.state == "option" || b.state == "bestaetigt")
        .count();
    let open_kds_count = kitchen_tickets
        .iter()
        .filter(|k| k.status != "served")
        .count();
    let open_tasks_count = project_tasks.iter().filter(|t| t.stage != "done").count();

    let mut body = serde_json::Map::new();
    body.insert("ok".to_owned(), json!(true));
    body.insert("version".to_owned(), json!(env!("CARGO_PKG_VERSION")));
    body.insert("lean_theorems".to_owned(), json!(150));
    body.insert("event_seq".to_owned(), json!(st.current_seq()));
    body.insert(
        "transports".to_owned(),
        json!({
            "mode": if std::env::var("STATERA_LIVE_SMTP").as_deref() == Ok("1") { "live_smtp" } else { "safe_outbox" },
            "smtp_configured": std::env::var("STATERA_LIVE_SMTP").as_deref() == Ok("1"),
            "openwa_configured": std::env::var("STATERA_LIVE_OPENWA").as_deref() == Ok("1"),
        }),
    );
    body.insert(
        "company".to_owned(),
        json!({
            "id": 1,
            "name": company_name,
            "country": "DE",
            "iban": std::env::var("STATERA_COMPANY_IBAN").unwrap_or_else(|_| "DE89370400440532013000".to_owned()),
            "bic": std::env::var("STATERA_COMPANY_BIC").unwrap_or_else(|_| "BELADEBEXXX".to_owned()),
        }),
    );
    body.insert(
        "kpis".to_owned(),
        json!({
            "pipeline_open_minor": pipeline_open_minor,
            "unmatched_bank_count": unmatched_bank_count,
            "pending_sign_count": pending_sign_count,
            "active_bookings_count": active_bookings_count,
            "documents_count": documents.len(),
            "inbox_count": inbox_messages.len(),
            "open_kds_count": open_kds_count,
            "open_tasks_count": open_tasks_count,
            "vendor_bills_count": vendor_bills.len(),
            "stock_skus_count": stock_levels.len(),
        }),
    );
    body.insert("verification".to_owned(), json!(verification));
    body.insert("venues".to_owned(), json!(venues));
    body.insert("menu_items".to_owned(), json!(menu_items));
    body.insert("contacts".to_owned(), json!(contacts));
    body.insert("opportunities".to_owned(), json!(opportunities));
    body.insert("inbox_messages".to_owned(), json!(inbox_messages));
    body.insert("inbox_snippets".to_owned(), json!(inbox_snippets));
    body.insert("banquet_bookings".to_owned(), json!(banquet_bookings));
    body.insert("orders".to_owned(), json!(orders));
    body.insert("order_lines".to_owned(), json!(order_lines));
    body.insert("vendor_bills".to_owned(), json!(vendor_bills));
    body.insert("pos_sessions".to_owned(), json!(pos_sessions));
    body.insert("pos_tables".to_owned(), json!(pos_tables));
    body.insert("kitchen_tickets".to_owned(), json!(kitchen_tickets));
    body.insert("gift_vouchers".to_owned(), json!(gift_vouchers));
    body.insert("bank_transactions".to_owned(), json!(bank_transactions));
    body.insert("sepa_batches".to_owned(), json!(sepa_batches));
    body.insert("trial_balance".to_owned(), json!(trial_balance));
    body.insert("journal_moves".to_owned(), json!(journal_moves));
    body.insert("documents".to_owned(), json!(documents));
    body.insert("sign_templates".to_owned(), json!(sign_templates));
    body.insert("sign_requests".to_owned(), json!(sign_requests));
    body.insert("workflow_rules".to_owned(), json!(workflow_rules));
    body.insert("trigger_links".to_owned(), json!(trigger_links));
    body.insert("capi_outbox".to_owned(), json!(capi_outbox));
    body.insert("roas".to_owned(), json!(roas));
    body.insert("employees".to_owned(), json!(employees));
    body.insert("shifts".to_owned(), json!(shifts));
    body.insert("approvals".to_owned(), json!(approvals));
    body.insert("project_tasks".to_owned(), json!(project_tasks));
    body.insert("campaigns".to_owned(), json!(campaigns));
    body.insert("custom_forms".to_owned(), json!(custom_forms));
    body.insert("stock_levels".to_owned(), json!(stock_levels));
    body.insert("purchase_orders".to_owned(), json!(purchase_orders));
    body.insert("fixed_assets".to_owned(), json!(fixed_assets));
    body.insert("subscriptions".to_owned(), json!(subscriptions));
    body.insert("loyalty_accounts".to_owned(), json!(loyalty_accounts));
    body.insert("users".to_owned(), json!(users));
    body.insert("company_entities".to_owned(), json!(company_entities));
    body.insert("transport_outbox".to_owned(), json!(transport_outbox));

    (StatusCode::OK, Json(serde_json::Value::Object(body)))
        .into_response()
}

// ============================================================================
// Inbox & Snippets
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct InboxReplyBody {
    contact_id: u64,
    channel: String,
    body: String,
    #[serde(default)]
    internal_note: bool,
}

async fn api_v2_inbox_reply(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<InboxReplyBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    if b.internal_note {
        return match db.add_chatter(1, "contact", b.contact_id, "note", "Team", b.body.trim(), "") {
            Ok(c) => {
                st.emit("inbox", &format!("Internal note on contact #{}", b.contact_id));
                (StatusCode::OK, Json(json!({ "ok": true, "internal_note": true, "chatter": c }))).into_response()
            }
            Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
        };
    }
    let ch = SixChannel::parse(&b.channel);
    let mtype = if ch == SixChannel::Gmb { "review_reply" } else { "reply" };
    match db.send_inbox_reply(1, b.contact_id, ch, mtype, b.body.trim()) {
        Ok(r) => {
            if r.sent {
                let _ = db.queue_transport_outbox(
                    1,
                    ch.as_str(),
                    &format!("contact#{}", b.contact_id),
                    mtype,
                    b.body.trim(),
                    "safe_outbox",
                    "queued",
                );
            }
            st.emit("inbox", &format!("Reply on {} for contact #{}", ch.as_str(), b.contact_id));
            (StatusCode::OK, Json(json!({ "ok": r.sent, "result": r }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct SnippetBody {
    title: String,
    #[serde(default = "default_all")]
    channel: String,
    body: String,
}

fn default_all() -> String {
    "All".to_owned()
}

async fn api_v2_create_snippet(
    State(st): State<AppState>,
    Json(b): Json<SnippetBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.upsert_inbox_snippet(1, b.title.trim(), b.channel.trim(), b.body.trim()) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "snippet": row }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Contacts & CRM Pipeline
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct ContactCreateBody {
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    source_utm: String,
    #[serde(default)]
    global_dnd: bool,
    #[serde(default = "default_true")]
    promo_consent: bool,
    #[serde(default = "default_score")]
    lead_score: u64,
    #[serde(default = "default_segment")]
    segment: String,
    #[serde(default)]
    company_name: String,
    #[serde(default = "default_venue")]
    preferred_venue: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    notes: String,
}

fn default_true() -> bool {
    true
}
fn default_score() -> u64 {
    60
}
fn default_segment() -> String {
    "Event Lead".to_owned()
}
fn default_venue() -> String {
    "Tegeler Seeterrassen".to_owned()
}

async fn api_v2_create_contact(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<ContactCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let row = match db.upsert_crm_contact(
        1,
        b.name.trim(),
        b.email.trim(),
        b.phone.trim(),
        b.source_utm.trim(),
        None,
    ) {
        Ok(r) => r,
        Err(e) => return json_err(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if b.global_dnd {
        let _ = db.set_contact_dnd(
            row.id,
            true,
            DndStatus::Permanent,
            DndStatus::Permanent,
            DndStatus::Permanent,
        );
    }
    if b.promo_consent && !b.global_dnd {
        let _ = db.record_crm_consent(row.id, Channel::Email, ConsentBasis::Consent, true, "v2-ui-opt-in");
        let _ = db.record_crm_consent(row.id, Channel::Whatsapp, ConsentBasis::Consent, true, "v2-ui-opt-in");
    }
    if !b.tags.is_empty() {
        let _ = db.update_contact_tags(1, row.id, &b.tags);
    }
    let _ = db.upsert_contact_meta(&ContactMetaRow {
        contact_id: row.id,
        lead_score: b.lead_score,
        segment: b.segment,
        company_name: b.company_name,
        preferred_venue: b.preferred_venue,
        notes: b.notes,
        custom_fields_json: "{}".to_owned(),
    });
    (StatusCode::OK, Json(json!({ "ok": true, "contact": row }))).into_response()
}

#[derive(Debug, Deserialize)]
pub(crate) struct ContactMetaBody {
    #[serde(default)]
    lead_score: Option<u64>,
    #[serde(default)]
    segment: Option<String>,
    #[serde(default)]
    company_name: Option<String>,
    #[serde(default)]
    preferred_venue: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default)]
    global_dnd: Option<bool>,
}

async fn api_v2_update_contact_meta(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ContactMetaBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    if let Some(tags) = b.tags {
        let _ = db.update_contact_tags(1, id, &tags);
    }
    if let Some(dnd) = b.global_dnd {
        let st_dnd = if dnd {
            DndStatus::Permanent
        } else {
            DndStatus::Inactive
        };
        let _ = db.set_contact_dnd(id, dnd, st_dnd, st_dnd, st_dnd);
    }
    let existing = db
        .list_contact_metas()
        .unwrap_or_default()
        .into_iter()
        .find(|m| m.contact_id == id);
    let merged = ContactMetaRow {
        contact_id: id,
        lead_score: b
            .lead_score
            .unwrap_or_else(|| existing.as_ref().map_or(60, |m| m.lead_score)),
        segment: b
            .segment
            .unwrap_or_else(|| existing.as_ref().map_or_else(|| "Lead".to_owned(), |m| m.segment.clone())),
        company_name: b
            .company_name
            .unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.company_name.clone())),
        preferred_venue: b.preferred_venue.unwrap_or_else(|| {
            existing
                .as_ref()
                .map_or_else(|| "Tegeler Seeterrassen".to_owned(), |m| m.preferred_venue.clone())
        }),
        notes: b
            .notes
            .unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.notes.clone())),
        custom_fields_json: existing
            .map_or_else(|| "{}".to_owned(), |m| m.custom_fields_json),
    };
    match db.upsert_contact_meta(&merged) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "meta": merged }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct OppCreateBody {
    contact_id: u64,
    #[serde(default = "default_pipeline")]
    pipeline_name: String,
    #[serde(default = "default_stage")]
    stage_name: String,
    title: String,
    monetary_value_minor: u64,
}

fn default_pipeline() -> String {
    "Events & Banquets".to_owned()
}
fn default_stage() -> String {
    "Anfrage".to_owned()
}

async fn api_v2_create_opp(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<OppCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_crm_opportunity(&NewOpportunity {
        company_id: 1,
        contact_id: b.contact_id,
        pipeline_name: &b.pipeline_name,
        stage_name: &b.stage_name,
        title: b.title.trim(),
        monetary_value_minor: b.monetary_value_minor,
        vendor_id: None,
    }) {
        Ok(o) => {
            let _ = db.add_chatter(
                1,
                "deal",
                o.id,
                "system",
                "Statera",
                &format!("Deal created in stage '{}'", o.stage_name),
                "",
            );
            (StatusCode::OK, Json(json!({ "ok": true, "opportunity": o }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct OppStageBody {
    stage_name: String,
    #[serde(default)]
    status: Option<String>,
}

async fn api_v2_move_opp_stage(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<OppStageBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.update_crm_opportunity_stage(1, id, b.stage_name.trim(), b.status.as_deref()) {
        Ok(o) => {
            let _ = db.fire_event_workflows(1, "stage_changed", Some(o.contact_id));
            if b.status.as_deref() == Some("won") || b.stage_name.eq_ignore_ascii_case("gewonnen") {
                let _ = db.fire_event_workflows(1, "deal_won", Some(o.contact_id));
            }
            st.emit("pipeline", &format!("Moved deal #{id} -> {}", o.stage_name));
            (StatusCode::OK, Json(json!({ "ok": true, "opportunity": o }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_convert_opp(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.convert_opportunity_to_order(id, 1, 1, 1900) {
        Ok(ord) => {
            let _ = db.update_crm_opportunity_stage(1, id, "Gewonnen", Some("won"));
            let _ = db.add_chatter(
                1,
                "deal",
                id,
                "system",
                "Statera",
                &format!("Converted to Sales Order {}", ord.reference),
                "",
            );
            (StatusCode::OK, Json(json!({ "ok": true, "order": ord }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Universal Chatter & Activities
// ============================================================================

async fn api_v2_list_chatter(
    State(st): State<AppState>,
    AxumPath((record_type, record_id)): AxumPath<(String, u64)>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.list_chatter(1, &record_type, record_id) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "items": rows }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ChatterAddBody {
    #[serde(default = "default_note")]
    kind: String,
    #[serde(default = "default_author")]
    author: String,
    body: String,
    #[serde(default)]
    due_date: String,
}

fn default_note() -> String {
    "note".to_owned()
}
fn default_author() -> String {
    "Team".to_owned()
}

async fn api_v2_add_chatter(
    State(st): State<AppState>,
    AxumPath((record_type, record_id)): AxumPath<(String, u64)>,
    Json(b): Json<ChatterAddBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.add_chatter(
        1,
        &record_type,
        record_id,
        &b.kind,
        &b.author,
        b.body.trim(),
        b.due_date.trim(),
    ) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "item": row }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_toggle_chatter(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.toggle_chatter_done(1, id) {
        Ok(done) => (StatusCode::OK, Json(json!({ "ok": true, "done": done }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Banquet Bookings (`sodi_banquet` half-open overlap guard)
// ============================================================================

async fn api_v2_create_banquet(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<NewBanquetBooking>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_banquet_booking(1, &b) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "booking": row }))).into_response(),
        Err(e) => json_err(StatusCode::CONFLICT, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct BanquetStateBody {
    state: String,
}

async fn api_v2_transition_banquet(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<BanquetStateBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.transition_banquet_booking(1, id, &b.state) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "booking": row }))).into_response(),
        Err(e) => json_err(StatusCode::CONFLICT, e.to_string()),
    }
}

// ============================================================================
// Documents Vault (Real Binary Upload + Preview + Doc -> Draft Order)
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct DocSearchQuery {
    #[serde(default)]
    q: String,
}

async fn api_v2_search_docs(
    State(st): State<AppState>,
    Query(q): Query<DocSearchQuery>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.search_doc_vault(1, &q.q) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "documents": rows }))).into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct DocUploadQuery {
    #[serde(default = "default_upload_name")]
    filename: String,
}

fn default_upload_name() -> String {
    "document.txt".to_owned()
}

async fn api_v2_upload_doc(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<DocUploadQuery>,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    if body.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Uploaded file is empty");
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let vault_root = vault_dir_for_db(&st.db_path);
    let safe_name: String = q
        .filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let req = DocIngestRequest {
        original_filename: if safe_name.trim().is_empty() {
            "upload.bin".to_owned()
        } else {
            safe_name
        },
        raw_bytes: body.to_vec(),
        text_override: None,
        hint: None,
        classifier_source: "builtin-v2-upload".to_owned(),
    };
    match db.ingest_and_autosort_document(1, Some(&vault_root), &req) {
        Ok(res) => {
            let _ = db.fire_event_workflows(1, "document_ingested", None);
            st.emit("docs", &format!("Auto-sorted document {}", res.document.canonical_filename));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_get_doc(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.get_doc_with_text(1, id) {
        Ok(Some((doc, extracted_text))) => {
            let file_path = vault_dir_for_db(&st.db_path).join(&doc.canonical_rel_path);
            let has_binary = file_path.is_file();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "document": doc,
                    "extracted_text": extracted_text,
                    "has_binary": has_binary,
                })),
            )
                .into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Document not found"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_v2_serve_doc_file(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let Ok(Some((doc, extracted_text))) = db.get_doc_with_text(1, id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let vault_root = vault_dir_for_db(&st.db_path);
    let file_path = vault_root.join(&doc.canonical_rel_path);
    let ext = Path::new(&doc.canonical_filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let content_type = match ext.as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("xml") => "application/xml; charset=utf-8",
        Some("csv") => "text/csv; charset=utf-8",
        _ => "text/plain; charset=utf-8",
    };
    let bytes = if file_path.is_file() {
        fs::read(&file_path).unwrap_or_else(|_| extracted_text.into_bytes())
    } else {
        extracted_text.into_bytes()
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, "sandbox"),
        ],
        bytes,
    )
        .into_response()
}

async fn api_v2_doc_to_order(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let Ok(Some((doc, _))) = db.get_doc_with_text(1, id) else {
        return json_err(StatusCode::NOT_FOUND, "Document not found");
    };
    let ref_code = if doc.doc_ref.trim().is_empty() {
        format!("DOC-{id}")
    } else {
        format!("DOC-{}-{}", id, doc.doc_ref.trim())
    };
    let net_minor = if doc.amount_minor > 0 {
        doc.amount_minor.saturating_mul(100) / 119
    } else {
        10_000
    };
    match db.create_sales_order(&NewSalesOrder {
        company_id: 1,
        reference: &ref_code,
        buyer_name: &doc.counterparty,
        buyer_vat: "",
        product_id: 1,
        qty: 1,
        unit_net_minor: net_minor.max(100),
        vat_rate_bps: 1900,
    }) {
        Ok(ord) => (StatusCode::OK, Json(json!({ "ok": true, "order": ord }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Accounting, Orders, XRechnung, Bank Reconciliation & SEPA
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct OrderCreateBody {
    reference: String,
    buyer_name: String,
    #[serde(default)]
    buyer_vat: String,
    #[serde(default = "default_one")]
    qty: u64,
    unit_net_minor: u64,
    #[serde(default = "default_vat19")]
    vat_rate_bps: u64,
}

fn default_one() -> u64 {
    1
}
fn default_vat19() -> u64 {
    1900
}

async fn api_v2_create_order(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<OrderCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_sales_order(&NewSalesOrder {
        company_id: 1,
        reference: b.reference.trim(),
        buyer_name: b.buyer_name.trim(),
        buyer_vat: b.buyer_vat.trim(),
        product_id: 1,
        qty: b.qty.max(1),
        unit_net_minor: b.unit_net_minor,
        vat_rate_bps: b.vat_rate_bps,
    }) {
        Ok(ord) => {
            st.emit("accounting", &format!("Created order {}", ord.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "order": ord }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_confirm_order(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.confirm_sales_order(id) {
        Ok(r) => {
            st.emit("accounting", &format!("Confirmed order #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": r }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_invoice_order(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.invoice_sales_order(id, 202_612) {
        Ok(r) => {
            let _ = db.fire_event_workflows(1, "invoice_posted", None);
            st.emit("accounting", &format!("Invoiced order #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": r }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_order_xrechnung(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let seller = db
        .company_name(1)
        .unwrap_or_else(|_| "Sodhi Gastro Group GmbH".to_owned());
    let orders = db.list_sales_orders(1).unwrap_or_default();
    let Some(ord) = orders.into_iter().find(|o| o.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let stored_lines: Vec<_> = db
        .list_all_order_lines()
        .unwrap_or_default()
        .into_iter()
        .filter(|l| l.order_id == id)
        .collect();
    let invoice_lines = if stored_lines.is_empty() {
        vec![InvoiceLine {
            description: format!("Hospitality & Banquet Service ({})", ord.reference),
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
    let spec = DeInvoiceSpec {
        invoice_number: ord.reference.clone(),
        issue_date: "2026-12-08".to_owned(),
        seller_name: seller,
        seller_vat_id: "DE299112233".to_owned(),
        buyer_name: ord.buyer_name,
        buyer_vat_id: ord.buyer_vat,
        buyer_reference: "991-00000-19".to_owned(),
        lines: invoice_lines,
    };
    let xml = render_xrechnung_ubl_xml(&spec);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"xrechnung-3.0.xml\"",
            ),
        ],
        xml,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub(crate) struct CamtImportBody {
    #[serde(default = "default_iban")]
    bank_account: String,
    camt_xml: String,
}

fn default_iban() -> String {
    "DE89370400440532013000".to_owned()
}

async fn api_v2_import_camt(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<CamtImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.import_camt053_bank_statement(1, 202_612, &b.bank_account, &b.camt_xml) {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReconcileBody {
    matched_ref: String,
}

async fn api_v2_reconcile_tx(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ReconcileBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.reconcile_bank_tx(1, id, b.matched_ref.trim()) {
        Ok(move_id) => (StatusCode::OK, Json(json!({ "ok": true, "move_id": move_id }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct SepaBatchBody {
    msg_id: String,
    creditor_name: String,
    creditor_iban: String,
    amount_minor: u64,
    #[serde(default)]
    remittance: String,
    #[serde(default)]
    passkey_cosigned: bool,
}

async fn api_v2_sepa_batch(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<SepaBatchBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::ApproveSepaBatch, b.passkey_cosigned) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let debtor = db
        .company_name(1)
        .unwrap_or_else(|_| "Sodhi Gastro Group GmbH".to_owned());
    match db.create_sepa_pain001_batch(
        1,
        202_612,
        &SepaBatchRequest {
            msg_id: b.msg_id,
            execution_date: "2026-12-09".to_owned(),
            debtor_name: debtor,
            debtor_iban: "DE89370400440532013000".to_owned(),
            creditor_name: b.creditor_name,
            creditor_iban: b.creditor_iban,
            amount_minor: b.amount_minor,
            threshold_minor: 100_000,
            remittance_info: b.remittance,
            passkey_cosigned: b.passkey_cosigned,
        },
    ) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "batch": row }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Restaurant POS Floor Plan, Checks & Gift Vouchers
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct TableCheckBody {
    #[serde(default = "default_two")]
    guest_count: u64,
    #[serde(default)]
    note: String,
    items: Vec<PosCheckItem>,
}

fn default_two() -> u64 {
    2
}

async fn api_v2_save_table_check(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TableCheckBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::RingPos, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.save_pos_table_check(1, id, b.guest_count, &b.note, &b.items) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct TableCheckoutBody {
    #[serde(default = "default_card")]
    method: String,
    #[serde(default)]
    tip_minor: u64,
    #[serde(default)]
    voucher_code: Option<String>,
}

fn default_card() -> String {
    "card".to_owned()
}

async fn api_v2_checkout_table(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TableCheckoutBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::RingPos, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let method = if b.method.eq_ignore_ascii_case("cash") {
        PaymentMethod::Cash
    } else {
        PaymentMethod::Card
    };
    match db.checkout_pos_table(1, id, method, b.tip_minor, b.voucher_code.as_deref()) {
        Ok(receipt) => (StatusCode::OK, Json(json!({ "ok": true, "receipt": receipt }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct PosOpenBody {
    opening_cash_minor: u64,
}

async fn api_v2_pos_open(
    State(st): State<AppState>,
    Json(b): Json<PosOpenBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.open_pos_session(1, b.opening_cash_minor) {
        Ok(s) => (StatusCode::OK, Json(json!({ "ok": true, "session": s }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_pos_close(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.close_pos_session(id, 202_612) {
        Ok(r) => (StatusCode::OK, Json(json!({ "ok": true, "result": r }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct VoucherIssueBody {
    code: String,
    recipient_name: String,
    amount_minor: u64,
}

async fn api_v2_issue_voucher(
    State(st): State<AppState>,
    Json(b): Json<VoucherIssueBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.issue_gift_voucher(1, 202_612, b.code.trim(), b.recipient_name.trim(), b.amount_minor) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "voucher": v }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct MenuAddBody {
    venue_name: String,
    category: String,
    name: String,
    price_minor: u64,
    #[serde(default = "default_dine_in")]
    dining_mode: String,
    #[serde(default)]
    allergens: String,
}

fn default_dine_in() -> String {
    "dine_in".to_owned()
}

async fn api_v2_add_menu_item(
    State(st): State<AppState>,
    Json(b): Json<MenuAddBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let mode = if b.dining_mode.eq_ignore_ascii_case("takeaway") {
        DiningMode::Takeaway
    } else {
        DiningMode::DineIn
    };
    match db.add_menu_item(
        1,
        &NewMenuItem {
            venue_name: b.venue_name,
            category: b.category,
            name: b.name,
            price_minor: b.price_minor,
            dining_mode: mode,
            allergens: b.allergens,
        },
    ) {
        Ok(m) => (StatusCode::OK, Json(json!({ "ok": true, "item": m }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// E-Sign (`sign` + Live Public Signing Portal `/sign/{token}`)
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct SignCreateBody {
    template_id: u64,
    title: String,
    signer_name: String,
    signer_email: String,
    #[serde(default)]
    opportunity_id: Option<u64>,
}

async fn api_v2_create_sign_request(
    State(st): State<AppState>,
    Json(b): Json<SignCreateBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_sign_request(
        1,
        b.template_id,
        b.title.trim(),
        b.signer_name.trim(),
        b.signer_email.trim(),
        b.opportunity_id,
    ) {
        Ok(req) => (StatusCode::OK, Json(json!({ "ok": true, "request": req }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_public_sign_get(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.get_sign_request_by_token(&token) {
        Ok(Some((req, tmpl))) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "request": req, "template": tmpl })),
        )
            .into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Signing link not found"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct SignCompleteBody {
    signer_name: String,
    signature_text: String,
    #[serde(default)]
    signature_image_b64: String,
}

async fn api_v2_public_sign_complete(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(b): Json<SignCompleteBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let vault_root = vault_dir_for_db(&st.db_path);
    match db.complete_sign_request(
        &token,
        b.signer_name.trim(),
        b.signature_text.trim(),
        Some(&vault_root),
    ) {
        Ok(req) => {
            if !b.signature_image_b64.trim().is_empty() {
                let _ = db.store_sign_canvas_and_countersign(req.id, b.signature_image_b64.trim(), None);
            }
            let _ = db.fire_event_workflows(1, "contract_signed", None);
            st.emit("sign", &format!("Contract #{} signed by {}", req.id, req.signer_name));
            (StatusCode::OK, Json(json!({ "ok": true, "request": req }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// GHL Workflows, Reputation, Trigger Links, Ad Spend, CAPI & Public Enquiry Form
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowCreateBody {
    name: String,
    #[serde(default)]
    description: String,
    trigger_event: String,
    #[serde(default)]
    condition_summary: String,
    #[serde(default = "default_steps")]
    steps_json: String,
}

fn default_steps() -> String {
    "[]".to_owned()
}

async fn api_v2_create_workflow(
    State(st): State<AppState>,
    Json(b): Json<WorkflowCreateBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.upsert_workflow_rule(
        1,
        b.name.trim(),
        b.description.trim(),
        b.trigger_event.trim(),
        b.condition_summary.trim(),
        &b.steps_json,
        true,
    ) {
        Ok(rule) => (StatusCode::OK, Json(json!({ "ok": true, "workflow": rule }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_toggle_workflow(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.toggle_workflow_rule(1, id) {
        Ok(active) => (StatusCode::OK, Json(json!({ "ok": true, "active": active }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowRunBody {
    #[serde(default)]
    contact_id: Option<u64>,
}

async fn api_v2_run_workflow(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<WorkflowRunBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.execute_workflow_rule(1, id, b.contact_id) {
        Ok(run) => (StatusCode::OK, Json(json!({ "ok": true, "run": run }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReviewRequestBody {
    contact_id: u64,
    #[serde(default = "default_whatsapp")]
    channel: String,
    #[serde(default = "default_src_doc")]
    source_doc: String,
}

fn default_whatsapp() -> String {
    "whatsapp".to_owned()
}
fn default_src_doc() -> String {
    "manual-review-invite".to_owned()
}

async fn api_v2_request_review(
    State(st): State<AppState>,
    Json(b): Json<ReviewRequestBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let ch = match b.channel.trim().to_ascii_lowercase().as_str() {
        "email" => Channel::Email,
        "sms" => Channel::Sms,
        _ => Channel::Whatsapp,
    };
    match db.request_review_for_source(b.contact_id, ch, &b.source_doc) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": res.created, "result": res }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct LinkCreateBody {
    slug: String,
    name: String,
    target_url: String,
}

async fn api_v2_create_link(
    State(st): State<AppState>,
    Json(b): Json<LinkCreateBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_trigger_link(1, b.slug.trim(), b.name.trim(), b.target_url.trim()) {
        Ok(l) => (StatusCode::OK, Json(json!({ "ok": true, "link": l }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct AdSpendBody {
    platform: String,
    campaign: String,
    spend_minor: u64,
    #[serde(default = "default_period_ym")]
    period_ym: String,
}

fn default_period_ym() -> String {
    "2026-12".to_owned()
}

async fn api_v2_record_ad_spend(
    State(st): State<AppState>,
    Json(b): Json<AdSpendBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.record_ad_spend(1, b.platform.trim(), b.campaign.trim(), b.spend_minor, &b.period_ym) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct CapiQueueBody {
    contact_id: u64,
    destination: String,
    event_name: String,
    event_id: String,
    source_doc: String,
    revenue_minor: u64,
}

async fn api_v2_queue_capi(
    State(st): State<AppState>,
    Json(b): Json<CapiQueueBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.queue_capi_conversion(&CapiDispatchRequest {
        company_id: 1,
        contact_id: b.contact_id,
        destination: AdDestination::parse(&b.destination),
        event_name: b.event_name,
        event_id: b.event_id,
        source_doc: b.source_doc,
        requires_posted_revenue: b.revenue_minor > 0,
        source_posted: b.revenue_minor > 0,
        revenue_minor: b.revenue_minor,
    }) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "outbox": row }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct PublicEnquiryBody {
    name: String,
    email: String,
    #[serde(default)]
    phone: String,
    venue_name: String,
    room_name: String,
    event_type: String,
    guests: u64,
    event_date: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    utm_source: String,
    #[serde(default = "default_true")]
    dsgvo_consent: bool,
}

async fn api_v2_public_enquiry(
    State(st): State<AppState>,
    Json(b): Json<PublicEnquiryBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let utm = if b.utm_source.trim().is_empty() {
        "website-banquet-form"
    } else {
        b.utm_source.trim()
    };
    let contact = match db.upsert_crm_contact(1, b.name.trim(), b.email.trim(), b.phone.trim(), utm, None) {
        Ok(c) => c,
        Err(e) => return json_err(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if b.dsgvo_consent {
        let _ = db.record_crm_consent(contact.id, Channel::Email, ConsentBasis::Consent, true, "banquet-form-opt-in");
        let _ = db.record_crm_consent(contact.id, Channel::Whatsapp, ConsentBasis::Consent, true, "banquet-form-opt-in");
    }
    let _ = db.upsert_contact_meta(&ContactMetaRow {
        contact_id: contact.id,
        lead_score: 78,
        segment: b.event_type.clone(),
        company_name: String::new(),
        preferred_venue: b.venue_name.clone(),
        notes: b.message.clone(),
        custom_fields_json: json!({ "guests": b.guests, "requested_date": b.event_date }).to_string(),
    });
    let est_minor = b.guests.max(20).saturating_mul(8500);
    let title = format!("{} {} ({}p)", b.event_type, b.name.trim(), b.guests);
    let opp = db
        .create_crm_opportunity(&NewOpportunity {
            company_id: 1,
            contact_id: contact.id,
            pipeline_name: "Events & Banquets",
            stage_name: "Anfrage",
            title: &title,
            monetary_value_minor: est_minor,
            vendor_id: None,
        })
        .ok();
    let occ_from = format!("{}T14:00", b.event_date.trim());
    let occ_until = format!("{}T22:00", b.event_date.trim());
    let booking = db
        .create_banquet_booking(
            1,
            &NewBanquetBooking {
                venue_name: b.venue_name.clone(),
                room_name: b.room_name.clone(),
                title: title.clone(),
                contact_id: Some(contact.id),
                opportunity_id: opp.as_ref().map(|o| o.id),
                contact_name: contact.name.clone(),
                event_type: b.event_type.clone(),
                guests: b.guests,
                occ_from,
                occ_until,
                event_start: format!("{}T15:00", b.event_date.trim()),
                event_end: format!("{}T21:30", b.event_date.trim()),
                state: "anfrage".to_owned(),
                notes: b.message.clone(),
            },
        )
        .ok();
    let _ = db.ingest_inbox_message(
        1,
        contact.id,
        SixChannel::Email,
        "inbound",
        &format!(
            "Neue Bankettanfrage ({}, {} · {} Gäste am {}): {}",
            b.venue_name, b.room_name, b.guests, b.event_date, b.message
        ),
        "public-banquet-form",
    );
    let auto_runs = db.fire_event_workflows(1, "banquet_enquiry", Some(contact.id));
    st.emit(
        "banquet",
        &format!("New public banquet enquiry from {} ({} workflow runs)", contact.name, auto_runs.len()),
    );
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "contact": contact,
            "opportunity": opp,
            "booking": booking,
            "workflow_runs": auto_runs,
        })),
    )
        .into_response()
}

// ============================================================================
// Team, Shifts & Attendance
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct EmployeeBody {
    name: String,
    role: String,
    venue_name: String,
    #[serde(default)]
    email: String,
    #[serde(default = "default_rate")]
    hourly_rate_minor: u64,
}

fn default_rate() -> u64 {
    1850
}

async fn api_v2_add_employee(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<EmployeeBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.upsert_staff_employee(
        1,
        b.name.trim(),
        b.role.trim(),
        b.venue_name.trim(),
        b.email.trim(),
        b.hourly_rate_minor,
    ) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_clock_employee(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.clock_staff_attendance(1, id) {
        Ok(checked_in) => (StatusCode::OK, Json(json!({ "ok": true, "checked_in": checked_in }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct ShiftBody {
    #[serde(default)]
    employee_id: Option<u64>,
    venue_name: String,
    role: String,
    shift_date: String,
    start_time: String,
    end_time: String,
    #[serde(default)]
    notes: String,
}

async fn api_v2_create_shift(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<ShiftBody>,
) -> impl IntoResponse {
    if let Err(resp) = crate::v3_api::enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_staff_shift(
        1,
        b.employee_id,
        b.venue_name.trim(),
        b.role.trim(),
        b.shift_date.trim(),
        b.start_time.trim(),
        b.end_time.trim(),
        b.notes.trim(),
    ) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Trust, Cedar Policy & Snapshots
// ============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct PolicyCheckBody {
    role: String,
    action: String,
    #[serde(default)]
    passkey_verified: bool,
}

async fn api_v2_policy_check(
    State(st): State<AppState>,
    Json(b): Json<PolicyCheckBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let role = Role::parse(&b.role).unwrap_or(Role::WaiterPos);
    let action = Action::parse(&b.action).unwrap_or(Action::ReadLedger);
    match db.evaluate_and_log_policy(1, role, action, b.passkey_verified) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v2_apply_snapshot(State(st): State<AppState>) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let spec = hospitality_snapshot_preset();
    match db.apply_vertical_snapshot(1, &spec, 0, true) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response(),
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Router Attachment
// ============================================================================

pub(crate) fn attach_v2_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/assets/{*path}", get(serve_spa_asset))
        .route("/sign/{token}", get(serve_spa_index))
        .route("/forms/{slug}", get(serve_spa_index))
        .route("/app/{*rest}", get(serve_spa_index))
        .route("/api/v2/bootstrap", get(api_v2_bootstrap))
        .route("/api/v2/inbox/reply", post(api_v2_inbox_reply))
        .route("/api/v2/inbox/snippets", post(api_v2_create_snippet))
        .route("/api/v2/contacts", post(api_v2_create_contact))
        .route("/api/v2/contacts/{id}/meta", post(api_v2_update_contact_meta))
        .route("/api/v2/opportunities", post(api_v2_create_opp))
        .route("/api/v2/opportunities/{id}/stage", post(api_v2_move_opp_stage))
        .route("/api/v2/opportunities/{id}/convert", post(api_v2_convert_opp))
        .route(
            "/api/v2/chatter/{record_type}/{record_id}",
            get(api_v2_list_chatter).post(api_v2_add_chatter),
        )
        .route("/api/v2/chatter/{id}/toggle", post(api_v2_toggle_chatter))
        .route("/api/v2/banquet/bookings", post(api_v2_create_banquet))
        .route("/api/v2/banquet/bookings/{id}/state", post(api_v2_transition_banquet))
        .route("/api/v2/docs", get(api_v2_search_docs))
        .route(
            "/api/v2/docs/upload",
            post(api_v2_upload_doc).layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/api/v2/docs/{id}", get(api_v2_get_doc))
        .route("/api/v2/docs/{id}/file", get(api_v2_serve_doc_file))
        .route("/api/v2/docs/{id}/to-order", post(api_v2_doc_to_order))
        .route("/api/v2/orders", post(api_v2_create_order))
        .route("/api/v2/orders/{id}/confirm", post(api_v2_confirm_order))
        .route("/api/v2/orders/{id}/invoice", post(api_v2_invoice_order))
        .route("/api/v2/orders/{id}/xrechnung.xml", get(api_v2_order_xrechnung))
        .route("/api/v2/bank/import-camt", post(api_v2_import_camt))
        .route("/api/v2/bank/transactions/{id}/reconcile", post(api_v2_reconcile_tx))
        .route("/api/v2/bank/sepa-batch", post(api_v2_sepa_batch))
        .route("/api/v2/pos/tables/{id}/check", post(api_v2_save_table_check))
        .route("/api/v2/pos/tables/{id}/checkout", post(api_v2_checkout_table))
        .route("/api/v2/pos/sessions/open", post(api_v2_pos_open))
        .route("/api/v2/pos/sessions/{id}/close", post(api_v2_pos_close))
        .route("/api/v2/vouchers/issue", post(api_v2_issue_voucher))
        .route("/api/v2/menu", post(api_v2_add_menu_item))
        .route("/api/v2/sign/requests", post(api_v2_create_sign_request))
        .route("/api/v2/public/sign/{token}", get(api_v2_public_sign_get))
        .route("/api/v2/public/sign/{token}/complete", post(api_v2_public_sign_complete))
        .route("/api/v2/workflows", post(api_v2_create_workflow))
        .route("/api/v2/workflows/{id}/toggle", post(api_v2_toggle_workflow))
        .route("/api/v2/workflows/{id}/run", post(api_v2_run_workflow))
        .route("/api/v2/reviews/request", post(api_v2_request_review))
        .route("/api/v2/links", post(api_v2_create_link))
        .route("/api/v2/ad-spend", post(api_v2_record_ad_spend))
        .route("/api/v2/capi/queue", post(api_v2_queue_capi))
        .route("/api/v2/public/enquiry", post(api_v2_public_enquiry))
        .route("/api/v2/team/employees", post(api_v2_add_employee))
        .route("/api/v2/team/employees/{id}/clock", post(api_v2_clock_employee))
        .route("/api/v2/team/shifts", post(api_v2_create_shift))
        .route("/api/v2/security/policy-check", post(api_v2_policy_check))
        .route("/api/v2/snapshots/hospitality", post(api_v2_apply_snapshot))
        .route("/favicon.svg", get(|| serve_spa_static_root(AxumPath("favicon.svg".to_owned()))))
}

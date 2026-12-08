//! Statera v3 REST API: Cedar RBAC enforcement, live event cursor, multi-line invoices,
//! credit notes, vendor bills, printable DIN 5008 / BEO / E-Sign PDFs, RFC 5545 `.ics` feeds,
//! POS Kitchen Display System (KDS), per-item split-bill checkout, projects, campaigns,
//! custom hosted forms, inventory/FIFO/POs, assets, subscriptions, and `GoBD` Steuerberater export.

use std::fmt::Write as _;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::SixChannel;
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_core::growth::{Channel, ConsentBasis, DndStatus};
use statera_core::operations::ProductKind;
use statera_core::pos::PaymentMethod;
use statera_store::db::StateraDb;
use statera_store::slice6::{GhlExportBundle, NewOpportunity};
use statera_store::slice9::ContactMetaRow;
use statera_store::slice10::{
    NewOrderLine, NewVendorBill, UpdateBookingFields, UpdateDealFields, UpdateDocMeta,
    render_simple_pdf,
};

use crate::web::AppState;

fn json_err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

fn open_db(st: &AppState) -> Result<StateraDb, Response> {
    StateraDb::open(&st.db_path)
        .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

fn fmt_eur(minor: u64) -> String {
    format!("{}.{:02} EUR", minor / 100, minor % 100)
}

/// Parse `X-Statera-Role` header into a Lean-4-proved `Role` (defaults to `Role::Owner` when
/// omitted for backwards-compatible single-operator CLI/API usage).
pub(crate) fn parse_request_role(headers: &HeaderMap) -> Role {
    let raw = headers
        .get("x-statera-role")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("owner");
    match raw.trim().to_ascii_lowercase().as_str() {
        "manager" => Role::Manager,
        "waiter_pos" | "waiter" | "pos" => Role::WaiterPos,
        "accountant_readonly" | "accountant" | "tax_advisor" | "steuerberater" | "auditor" => {
            Role::TaxAdvisor
        }
        "bounded_ai_agent" | "ai_agent" | "agent" => Role::AiAgent,
        _ => Role::Owner,
    }
}

/// Enforce Lean-4-proved Cedar RBAC policy (`Statera.BankingAndSecurity.evalRolePolicy`).
pub(crate) fn enforce_cedar(
    headers: &HeaderMap,
    action: Action,
    passkey_verified: bool,
) -> Result<Role, Response> {
    let role = parse_request_role(headers);
    let pk_header = headers
        .get("x-statera-passkey")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("verified") || v == "1" || v == "true");
    let pk = passkey_verified || pk_header;
    if eval_role_policy(role, action, pk) == PolicyDecision::Allow {
        Ok(role)
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "denied_by": "cedar_lean4",
                "role": role.as_str(),
                "action": action.as_str(),
                "error": format!(
                    "Cedar Policy Denied: role '{}' cannot execute '{}' (passkey_verified={pk})",
                    role.as_str(),
                    action.as_str()
                ),
            })),
        )
            .into_response())
    }
}

// ============================================================================
// 1. Live Event Cursor (`GET /api/v2/events?since=<seq>`)
// ============================================================================

#[derive(Debug, Deserialize)]
struct EventsQuery {
    #[serde(default)]
    since: u64,
}

async fn api_v3_events(
    State(st): State<AppState>,
    Query(q): Query<EventsQuery>,
) -> impl IntoResponse {
    let (seq, events) = st.events_since(q.since);
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "seq": seq, "events": events })),
    )
}

// ============================================================================
// 2. Full CRUD Edit: Opportunities, Contacts, Merge, GHL/CSV Import & Export
// ============================================================================

async fn api_v3_edit_opp(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<UpdateDealFields>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.update_crm_opportunity_full(1, id, &b) {
        Ok(opp) => {
            let _ = db.fire_event_workflows(1, "stage_changed", Some(opp.contact_id));
            st.emit("pipeline", &format!("Updated deal #{id} ({})", opp.title));
            (StatusCode::OK, Json(json!({ "ok": true, "opportunity": opp }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct ContactEditBody {
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    source_utm: String,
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

async fn api_v3_edit_contact(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ContactEditBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    if let Err(e) = db.update_crm_contact_full(1, id, &b.name, &b.email, &b.phone, &b.source_utm) {
        return json_err(StatusCode::BAD_REQUEST, e.to_string());
    }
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
        segment: b.segment.unwrap_or_else(|| {
            existing
                .as_ref()
                .map_or_else(|| "Lead".to_owned(), |m| m.segment.clone())
        }),
        company_name: b.company_name.unwrap_or_else(|| {
            existing
                .as_ref()
                .map_or_else(String::new, |m| m.company_name.clone())
        }),
        preferred_venue: b.preferred_venue.unwrap_or_else(|| {
            existing
                .as_ref()
                .map_or_else(|| "Tegeler Seeterrassen".to_owned(), |m| m.preferred_venue.clone())
        }),
        notes: b
            .notes
            .unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.notes.clone())),
        custom_fields_json: existing.map_or_else(|| "{}".to_owned(), |m| m.custom_fields_json),
    };
    let _ = db.upsert_contact_meta(&merged);
    st.emit("contacts", &format!("Edited contact #{id} ({})", b.name.trim()));
    (StatusCode::OK, Json(json!({ "ok": true, "contact_id": id }))).into_response()
}

#[derive(Debug, Deserialize)]
struct ContactMergeBody {
    survivor_id: u64,
    loser_id: u64,
}

async fn api_v3_merge_contacts(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<ContactMergeBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    if b.survivor_id == b.loser_id {
        return json_err(StatusCode::BAD_REQUEST, "Cannot merge a contact into itself");
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.merge_crm_contacts(b.survivor_id, b.loser_id) {
        Ok(survivor) => {
            st.emit(
                "contacts",
                &format!("Merged contact #{} into #{}", b.loser_id, b.survivor_id),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "survivor": survivor }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_import_ghl(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(bundle): Json<GhlExportBundle>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.import_ghl_bundle(1, &bundle) {
        Ok(rep) => {
            st.emit(
                "contacts",
                &format!("Imported GHL bundle: {} contacts, {} deals", rep.contacts_imported, rep.opportunities_imported),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct CsvImportBody {
    csv_text: String,
}

async fn api_v3_import_csv(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<CsvImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let mut imported = 0_u64;
    for (idx, line) in b.csv_text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = trimmed.split([',', ';']).map(str::trim).collect();
        if idx == 0 && cols.first().is_some_and(|h| h.eq_ignore_ascii_case("name")) {
            continue;
        }
        let name = cols.first().copied().unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let email = cols.get(1).copied().unwrap_or("");
        let phone = cols.get(2).copied().unwrap_or("");
        let venue = cols.get(3).copied().unwrap_or("Tegeler Seeterrassen");
        if let Ok(c) = db.upsert_crm_contact(1, name, email, phone, "csv-import", None) {
            let _ = db.record_crm_consent(c.id, Channel::Email, ConsentBasis::Consent, true, "csv-import");
            let _ = db.upsert_contact_meta(&ContactMetaRow {
                contact_id: c.id,
                lead_score: 65,
                segment: "CSV Import".to_owned(),
                company_name: String::new(),
                preferred_venue: venue.to_owned(),
                notes: "Imported via Statera CSV".to_owned(),
                custom_fields_json: "{}".to_owned(),
            });
            imported = imported.saturating_add(1);
        }
    }
    st.emit("contacts", &format!("Imported {imported} contacts from CSV"));
    (StatusCode::OK, Json(json!({ "ok": true, "imported": imported }))).into_response()
}

async fn api_v3_export_contacts_csv(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::ExportPii, false) {
        return resp;
    }
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let contacts = db.list_crm_contacts(1).unwrap_or_default();
    let mut csv = String::from("id,name,email,phone,global_dnd,tags,source_utm\n");
    for c in contacts {
        let tags = c.tags.join("|");
        let _ = writeln!(
            csv,
            "{},\"{}\",\"{}\",\"{}\",{},\"{}\",\"{}\"",
            c.id,
            c.name.replace('"', "\"\""),
            c.email_lower.replace('"', "\"\""),
            c.phone_e164.replace('"', "\"\""),
            c.global_dnd,
            tags.replace('"', "\"\""),
            c.source_utm.replace('"', "\"\"")
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"statera-contacts.csv\"",
            ),
        ],
        csv,
    )
        .into_response()
}

// ============================================================================
// 3. Multi-Line Orders, Storno Credit Notes, DIN 5008 PDF, Vendor Bills, Assets, Subs
// ============================================================================

#[derive(Debug, Deserialize)]
struct MultiLineOrderBody {
    reference: String,
    buyer_name: String,
    #[serde(default)]
    buyer_vat: String,
    lines: Vec<NewOrderLine>,
}

async fn api_v3_create_multiline_order(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<MultiLineOrderBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_multiline_order(1, b.reference.trim(), b.buyer_name.trim(), b.buyer_vat.trim(), &b.lines) {
        Ok((order, lines)) => {
            st.emit("accounting", &format!("Created multi-line order {}", order.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "order": order, "lines": lines }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct CreditNoteBody {
    #[serde(default = "default_storno_reason")]
    reason: String,
}

fn default_storno_reason() -> String {
    "Kundenkorrektur / Teilgutschrift".to_owned()
}

async fn api_v3_credit_note(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<CreditNoteBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.issue_credit_note(1, id, b.reason.trim()) {
        Ok(move_id) => {
            let ref_code = format!("CN-{id}-{move_id}");
            st.emit("accounting", &format!("Issued credit note {ref_code} (GL #{move_id})"));
            (StatusCode::OK, Json(json!({ "ok": true, "credit_note_ref": ref_code, "move_id": move_id }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_order_invoice_pdf(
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
    let all_lines = db.list_all_order_lines().unwrap_or_default();
    let my_lines: Vec<_> = all_lines.into_iter().filter(|l| l.order_id == id).collect();
    let mut lines = vec![
        format!("Aussteller: {seller} | USt-IdNr: DE299112233 | Berlin"),
        format!("Rechnung / Angebot: {}   Datum: 2026-12-08   Status: {:?}", ord.reference, ord.state),
        format!("Empfaenger: {} {}", ord.buyer_name, if ord.buyer_vat.is_empty() { String::new() } else { format!("({})", ord.buyer_vat) }),
        "------------------------------------------------------------------------".to_owned(),
        "Pos | Beschreibung                           | Menge | MwSt | Brutto".to_owned(),
        "------------------------------------------------------------------------".to_owned(),
    ];
    if my_lines.is_empty() {
        lines.push(format!(
            "01  | Hospitality & Banquet Service          | {:>5} | {:>3}% | {}",
            ord.qty,
            ord.vat_rate_bps / 100,
            fmt_eur(ord.gross_total_minor)
        ));
    } else {
        for (idx, l) in my_lines.iter().enumerate() {
            let desc: String = l.description.chars().take(36).collect();
            let disc_tag = if l.discount_bps > 0 {
                format!(" (-{}%)", l.discount_bps / 100)
            } else {
                String::new()
            };
            lines.push(format!(
                "{:02}  | {:<36} | {:>5} | {:>3}% | {}{}",
                idx + 1,
                desc,
                l.qty,
                l.vat_rate_bps / 100,
                fmt_eur(l.line_gross_minor),
                disc_tag
            ));
        }
    }
    lines.push("------------------------------------------------------------------------".to_owned());
    lines.push(format!("GESAMTBETRAG BRUTTO: {}", fmt_eur(ord.gross_total_minor)));
    lines.push(String::new());
    lines.push("Zahlung per 0%-Fee SEPA Ueberweisung / GiroCode QR:".to_owned());
    lines.push("IBAN: DE89 3704 0044 0532 0130 00   BIC: BELADEBEXXX".to_owned());
    lines.push(format!("Verwendungszweck: {}", ord.reference));
    lines.push("GoBD / EN 16931 XRechnung 3.0 XML verfuegbar unter /api/v2/orders/{id}/xrechnung.xml".to_owned());
    let pdf = render_simple_pdf(&format!("DIN 5008 RECHNUNG — {}", ord.reference), &lines);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CONTENT_DISPOSITION, "inline; filename=\"statera-invoice.pdf\""),
        ],
        pdf,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct VendorBillBody {
    reference: String,
    #[serde(alias = "supplier_name")]
    vendor_name: String,
    #[serde(default = "default_venue")]
    venue_name: String,
    #[serde(default = "default_today")]
    bill_date: String,
    #[serde(default = "default_due")]
    due_date: String,
    net_minor: u64,
    #[serde(default = "default_vat19")]
    vat_rate_bps: u64,
    #[serde(default, alias = "doc_vault_id")]
    vault_doc_id: Option<u64>,
}

fn default_venue() -> String {
    "Tegeler Seeterrassen".to_owned()
}
fn default_today() -> String {
    "2026-12-08".to_owned()
}
fn default_due() -> String {
    "2026-12-22".to_owned()
}
fn default_vat19() -> u64 {
    1900
}

async fn api_v3_create_vendor_bill(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<VendorBillBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_vendor_bill(
        1,
        &NewVendorBill {
            reference: b.reference,
            supplier_name: b.vendor_name,
            venue_name: b.venue_name,
            bill_date: b.bill_date,
            due_date: b.due_date,
            net_minor: b.net_minor,
            vat_rate_bps: b.vat_rate_bps,
            doc_vault_id: b.vault_doc_id,
        },
    ) {
        Ok(bill) => {
            st.emit("accounting", &format!("Created vendor bill {}", bill.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "bill": bill }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_post_vendor_bill(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.post_vendor_bill(1, id) {
        Ok(bill) => {
            st.emit("accounting", &format!("Posted vendor bill {} to SKR03 GL", bill.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "bill": bill }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct AssetCreateBody {
    name: String,
    acquisition_minor: u64,
    #[serde(default)]
    salvage_minor: u64,
    #[serde(default = "default_periods")]
    periods_total: u64,
}

fn default_periods() -> u64 {
    60
}

async fn api_v3_create_asset(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<AssetCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_fixed_asset(1, b.name.trim(), b.acquisition_minor, b.salvage_minor, b.periods_total.max(1)) {
        Ok(asset) => {
            st.emit("accounting", &format!("Registered fixed asset {}", asset.name));
            (StatusCode::OK, Json(json!({ "ok": true, "asset": asset }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_depreciate_asset(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.post_asset_depreciation_step(id, 202_612) {
        Ok(res) => {
            st.emit("accounting", &format!("Posted AfA depreciation for asset #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct SubscriptionCreateBody {
    customer_name: String,
    plan_name: String,
    recurring_minor: u64,
    #[serde(default = "default_vat19")]
    vat_rate_bps: u64,
}

async fn api_v3_create_subscription(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<SubscriptionCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_subscription(
        1,
        b.customer_name.trim(),
        b.plan_name.trim(),
        ProductKind::Service,
        b.recurring_minor,
        b.vat_rate_bps,
    ) {
        Ok(sub) => {
            st.emit("accounting", &format!("Created subscription {}", sub.plan_name));
            (StatusCode::OK, Json(json!({ "ok": true, "subscription": sub }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct SubBillBody {
    #[serde(default = "default_period_id")]
    period_id: u64,
}

fn default_period_id() -> u64 {
    202_612
}

async fn api_v3_bill_subscription(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SubBillBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.bill_subscription_period(id, b.period_id) {
        Ok(res) => {
            st.emit("accounting", &format!("Billed subscription #{id} for period {}", b.period_id));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_approve_proposal(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.approve_proposal(id) {
        Ok(res) => {
            st.emit("approvals", &format!("Approved draft proposal #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// 4. Banquet Edit, Printable BEO PDF, RFC 5545 `.ics` Feed & Public Slot Picker
// ============================================================================

async fn api_v3_edit_banquet(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<UpdateBookingFields>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.update_banquet_booking(1, id, &b) {
        Ok(booking) => {
            st.emit("banquet", &format!("Updated booking #{id} ({})", booking.title));
            (StatusCode::OK, Json(json!({ "ok": true, "booking": booking }))).into_response()
        }
        Err(e) => json_err(StatusCode::CONFLICT, e.to_string()),
    }
}

async fn api_v3_banquet_beo_pdf(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let bookings = db.list_banquet_bookings(1).unwrap_or_default();
    let Some(bk) = bookings.into_iter().find(|b| b.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let tasks: Vec<_> = db
        .list_project_tasks(1)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.linked_booking_id == Some(id))
        .collect();
    let mut lines = vec![
        format!("Veranstaltung: {}  (#{})", bk.title, bk.id),
        format!("Venue / Raum: {} — {}", bk.venue_name, bk.room_name),
        format!("Ansprechpartner: {}   Event-Typ: {}   Gaeste: {}", bk.contact_name, bk.event_type, bk.guests),
        format!("Status: {}", bk.state.to_ascii_uppercase()),
        "------------------------------------------------------------------------".to_owned(),
        format!("Raumbelegung (Aufbau bis Abbau): {}  ->  {}", bk.occ_from, bk.occ_until),
        format!("Event-Zeit (Gaeste):             {}  ->  {}", bk.event_start, bk.event_end),
        "------------------------------------------------------------------------".to_owned(),
        "Ablauf, Aufbau & Kuechenhinweise:".to_owned(),
        if bk.notes.trim().is_empty() {
            "Standard Bankett-Bestuhlung, Sektempfang, 3-Gang-Menue + Technik.".to_owned()
        } else {
            bk.notes.clone()
        },
        String::new(),
        "Verknuepfte Checklisten / Team-Aufgaben:".to_owned(),
    ];
    if tasks.is_empty() {
        lines.push("- [ ] Raumaufbau & Bestuhlung pruefen".to_owned());
        lines.push("- [ ] Kuechen-Timing & Allergene abstimmen".to_owned());
        lines.push("- [ ] Technik, Licht & Sektempfang vorbereiten".to_owned());
    } else {
        for t in tasks {
            let mark = if t.stage == "done" { "x" } else { " " };
            lines.push(format!("- [{mark}] {} (Zustaendig: {}, Faellig: {})", t.title, t.assignee, t.due_date));
        }
    }
    lines.push(String::new());
    lines.push("Erstellt mit Statera — Formal verifiziertes Hospitality ERP (sodi_banquet Overlap Guard)".to_owned());
    let pdf = render_simple_pdf(&format!("BANKETT EVENT ORDER (BEO) — {}", bk.title), &lines);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CONTENT_DISPOSITION, "inline; filename=\"banquet-beo.pdf\""),
        ],
        pdf,
    )
        .into_response()
}

async fn api_v3_banquet_ics_all(State(st): State<AppState>) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.render_banquet_ics(1, None) {
        Ok(ics) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
                (header::CONTENT_DISPOSITION, "inline; filename=\"statera-banquet.ics\""),
            ],
            ics,
        )
            .into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_v3_banquet_ics_one(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.render_banquet_ics(1, Some(id)) {
        Ok(ics) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"booking.ics\""),
            ],
            ics,
        )
            .into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct PublicSlotsQuery {
    #[serde(default = "default_slot_date")]
    date: String,
    #[serde(default = "default_venue")]
    venue: String,
}

fn default_slot_date() -> String {
    "2026-12-18".to_owned()
}

async fn api_v3_public_slots(
    State(st): State<AppState>,
    Query(q): Query<PublicSlotsQuery>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let venues: Vec<_> = db
        .list_venue_spaces(1)
        .unwrap_or_default()
        .into_iter()
        .filter(|v| q.venue.trim().is_empty() || v.venue_name.eq_ignore_ascii_case(q.venue.trim()))
        .collect();
    let bookings = db.list_banquet_bookings(1).unwrap_or_default();
    let windows = [("10:00", "14:00"), ("14:00", "18:00"), ("18:00", "23:00")];
    let mut slots = Vec::new();
    for v in &venues {
        for (start, end) in windows {
            let cand_from = format!("{}T{start}", q.date.trim());
            let cand_until = format!("{}T{end}", q.date.trim());
            let busy = bookings.iter().any(|b| {
                (b.state == "option" || b.state == "bestaetigt")
                    && b.venue_name.eq_ignore_ascii_case(&v.venue_name)
                    && b.room_name.eq_ignore_ascii_case(&v.room_name)
                    && b.occ_from < cand_until
                    && cand_from < b.occ_until
            });
            slots.push(json!({
                "venue_name": v.venue_name,
                "room_name": v.room_name,
                "capacity_seated": v.capacity_seated,
                "capacity_standing": v.capacity_standing,
                "date": q.date,
                "start": start,
                "end": end,
                "available": !busy,
            }));
        }
    }
    (StatusCode::OK, Json(json!({ "ok": true, "date": q.date, "slots": slots }))).into_response()
}

// ============================================================================
// 5. Documents Metadata Edit, Doc -> Vendor Bill & GoBD Steuerberater Bundle
// ============================================================================

async fn api_v3_edit_doc(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<UpdateDocMeta>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.update_doc_metadata(1, id, &b) {
        Ok(()) => {
            st.emit("docs", &format!("Re-filed document #{id} -> {}", b.folder.trim()));
            (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_doc_to_vendor_bill(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let Ok(Some((doc, _))) = db.get_doc_with_text(1, id) else {
        return json_err(StatusCode::NOT_FOUND, "Document not found");
    };
    let ref_code = if doc.doc_ref.trim().is_empty() {
        format!("ER-DOC-{id}")
    } else {
        format!("ER-{}-{}", id, doc.doc_ref.trim())
    };
    let net_minor = if doc.amount_minor > 0 {
        doc.amount_minor.saturating_mul(100) / 119
    } else {
        15_000
    };
    let bill_date = if doc.doc_date.trim().is_empty() {
        "2026-12-08".to_owned()
    } else {
        doc.doc_date.clone()
    };
    match db.create_vendor_bill(
        1,
        &NewVendorBill {
            reference: ref_code,
            supplier_name: doc.counterparty,
            venue_name: doc.venue,
            bill_date,
            due_date: "2026-12-22".to_owned(),
            net_minor: net_minor.max(100),
            vat_rate_bps: 1900,
            doc_vault_id: Some(doc.id),
        },
    ) {
        Ok(bill) => {
            st.emit("accounting", &format!("Created vendor bill {} from doc #{id}", bill.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "bill": bill }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_gobd_bundle(State(st): State<AppState>) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.build_gobd_steuerberater_bundle(1) {
        Ok(bundle) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"statera-gobd-steuerberater-bundle.json\"",
                ),
            ],
            bundle.to_string(),
        )
            .into_response(),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// ============================================================================
// 6. POS KDS, Table Transfer, Per-Item Split Bill & Loyalty
// ============================================================================

#[derive(Debug, Deserialize)]
struct FireKdsBody {
    #[serde(default = "default_main_course")]
    course: String,
    #[serde(default)]
    kitchen_note: String,
}

fn default_main_course() -> String {
    "Hauptgang".to_owned()
}

async fn api_v3_fire_kds(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<FireKdsBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::RingPos, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.fire_kitchen_ticket(1, id, b.course.trim(), b.kitchen_note.trim()) {
        Ok(ticket) => {
            st.emit("kds", &format!("Fired KDS ticket #{} for {}", ticket.id, ticket.table_label));
            (StatusCode::OK, Json(json!({ "ok": true, "ticket": ticket }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct KdsStatusBody {
    status: String,
}

async fn api_v3_kds_status(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<KdsStatusBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::RingPos, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.advance_kitchen_ticket(1, id, b.status.trim()) {
        Ok(()) => {
            st.emit("kds", &format!("KDS ticket #{id} -> {}", b.status.trim()));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct TransferTableBody {
    to_table_id: u64,
}

async fn api_v3_transfer_table(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TransferTableBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::RingPos, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.transfer_pos_table(1, id, b.to_table_id) {
        Ok(()) => {
            st.emit("pos", &format!("Transferred table #{id} -> #{}", b.to_table_id));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct SplitCheckoutBody {
    selected_indices: Vec<usize>,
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

async fn api_v3_checkout_table_items(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SplitCheckoutBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::RingPos, false) {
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
    match db.checkout_pos_table_items(
        1,
        id,
        &b.selected_indices,
        method,
        b.tip_minor,
        b.voucher_code.as_deref(),
    ) {
        Ok(receipt) => {
            st.emit("pos", &format!("Split-bill TSE checkout on table #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "receipt": receipt }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct LoyaltyAwardBody {
    contact_id: u64,
    #[serde(default = "default_one")]
    stamps: u64,
    #[serde(default = "default_fifty")]
    points: u64,
}

fn default_one() -> u64 {
    1
}
fn default_fifty() -> u64 {
    50
}

async fn api_v3_award_loyalty(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<LoyaltyAwardBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::RingPos, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.award_loyalty_points(1, b.contact_id, b.stamps, b.points) {
        Ok(acc) => {
            st.emit("pos", &format!("Awarded +{} stamps to contact #{}", b.stamps, b.contact_id));
            (StatusCode::OK, Json(json!({ "ok": true, "account": acc }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// 7. E-Sign Templates, Manager Countersign & Sealed Completion Certificate PDF
// ============================================================================

#[derive(Debug, Deserialize)]
struct SignTemplateBody {
    title: String,
    #[serde(default = "default_contract_cat")]
    category: String,
    body_markdown: String,
    #[serde(default = "default_fields")]
    fields_json: String,
}

fn default_contract_cat() -> String {
    "Vertrag".to_owned()
}
fn default_fields() -> String {
    "[\"Kundenname\",\"Datum\",\"Unterschrift\"]".to_owned()
}

async fn api_v3_upsert_sign_template(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<SignTemplateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.upsert_sign_template(1, b.title.trim(), b.category.trim(), &b.body_markdown, &b.fields_json) {
        Ok(t) => {
            st.emit("sign", &format!("Saved E-Sign template {}", t.title));
            (StatusCode::OK, Json(json!({ "ok": true, "template": t }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct CountersignBody {
    countersigner_name: String,
}

async fn api_v3_countersign(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<CountersignBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.store_sign_canvas_and_countersign(id, "", Some(b.countersigner_name.trim())) {
        Ok(()) => {
            st.emit("sign", &format!("Countersigned contract #{id} by {}", b.countersigner_name.trim()));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_sign_certificate_pdf(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let reqs = db.list_sign_requests(1).unwrap_or_default();
    let Some(req) = reqs.into_iter().find(|r| r.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let extras = db.list_sign_extras().unwrap_or_default();
    let extra = extras.get(&id);
    let has_canvas = extra.is_some_and(|e| !e.signature_image_b64.is_empty());
    let cs_name = extra.map_or("Pending", |e| {
        if e.countersigner_name.is_empty() {
            "Pending"
        } else {
            e.countersigner_name.as_str()
        }
    });
    let cs_at = extra
        .and_then(|e| e.countersigned_at.as_deref())
        .unwrap_or("-");
    let lines = vec![
        format!("Vertrag / Document: {} (#{})", req.title, req.id),
        format!("Status: {}", req.status.to_ascii_uppercase()),
        "------------------------------------------------------------------------".to_owned(),
        format!("Unterzeichner / Signer: {} <{}>", req.signer_name, req.signer_email),
        format!("Signatur-Text:          {}", if req.signature_text.is_empty() { "-" } else { &req.signature_text }),
        format!("Handschrift-Canvas:     {}", if has_canvas { "CAPTURED (PNG Data URL stored)" } else { "Typed signature" }),
        format!("Zeitstempel (UTC):      {}", req.signed_at.as_deref().unwrap_or("Pending")),
        "------------------------------------------------------------------------".to_owned(),
        format!("Gegengezeichnet durch:  {cs_name}"),
        format!("Gegenzeichnung (UTC):   {cs_at}"),
        "------------------------------------------------------------------------".to_owned(),
        format!("SHA3-256 Digest: {}", if req.audit_hash_hex.is_empty() { "pending" } else { &req.audit_hash_hex }),
        format!("GoBD Vault Doc ID: {}", req.vault_doc_id.map_or_else(|| "pending".to_owned(), |d| format!("#{d}"))),
        "Signiert & archiviert im ML-DSA-65 Post-Quantum Audit Log von Statera.".to_owned(),
    ];
    let pdf = render_simple_pdf(&format!("E-SIGN ABSCHLUSSZERTIFIKAT — #{}", req.id), &lines);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CONTENT_DISPOSITION, "inline; filename=\"esign-certificate.pdf\""),
        ],
        pdf,
    )
        .into_response()
}

// ============================================================================
// 8. Multi-Step Workflow Editor, Projects, Campaigns, Custom Forms, Inventory, Team
// ============================================================================

#[derive(Debug, Deserialize)]
struct WorkflowStepsBody {
    #[serde(default)]
    description: String,
    trigger_event: String,
    #[serde(default)]
    condition_summary: String,
    steps_json: String,
}

async fn api_v3_update_workflow_steps(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<WorkflowStepsBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.update_workflow_rule_steps(
        1,
        id,
        &b.description,
        &b.trigger_event,
        &b.condition_summary,
        &b.steps_json,
    ) {
        Ok(rule) => {
            st.emit("workflows", &format!("Updated steps for workflow {}", rule.name));
            (StatusCode::OK, Json(json!({ "ok": true, "workflow": rule }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct ProjectTaskBody {
    #[serde(default = "default_proj")]
    project_name: String,
    #[serde(default = "default_venue")]
    venue_name: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_assignee")]
    assignee: String,
    #[serde(default = "default_prio")]
    priority: String,
    #[serde(default = "default_today")]
    due_date: String,
    #[serde(default)]
    linked_booking_id: Option<u64>,
}

fn default_proj() -> String {
    "Event Checklists".to_owned()
}
fn default_assignee() -> String {
    "Team".to_owned()
}
fn default_prio() -> String {
    "normal".to_owned()
}

async fn api_v3_create_project_task(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<ProjectTaskBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_project_task(
        1,
        &b.project_name,
        &b.venue_name,
        &b.title,
        &b.description,
        &b.assignee,
        &b.priority,
        &b.due_date,
        b.linked_booking_id,
    ) {
        Ok(task) => {
            st.emit("projects", &format!("Created task: {}", task.title));
            (StatusCode::OK, Json(json!({ "ok": true, "task": task }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct TaskStageBody {
    stage: String,
}

async fn api_v3_move_project_task(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TaskStageBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.move_project_task(1, id, b.stage.trim()) {
        Ok(()) => {
            st.emit("projects", &format!("Moved task #{id} -> {}", b.stage.trim()));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct CampaignBody {
    name: String,
    #[serde(default = "default_email_ch")]
    channel: String,
    #[serde(default = "default_all_seg")]
    segment: String,
    subject: String,
    body: String,
}

fn default_email_ch() -> String {
    "email".to_owned()
}
fn default_all_seg() -> String {
    "all".to_owned()
}

async fn api_v3_create_campaign(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<CampaignBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_and_send_campaign(1, &b.name, &b.channel, &b.segment, &b.subject, &b.body) {
        Ok(camp) => {
            st.emit(
                "marketing",
                &format!(
                    "Campaign '{}': {} queued, {} DND-blocked",
                    camp.name, camp.sent_count, camp.blocked_dnd_count
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "campaign": camp }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct CustomFormBody {
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    fields_json: String,
}

async fn api_v3_upsert_form(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<CustomFormBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.upsert_custom_form(1, &b.slug, &b.title, &b.description, &b.fields_json) {
        Ok(form) => {
            st.emit("marketing", &format!("Saved hosted form /forms/{}", form.slug));
            (StatusCode::OK, Json(json!({ "ok": true, "form": form }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_public_get_form(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let forms = db.list_custom_forms(1).unwrap_or_default();
    let Some(form) = forms.into_iter().find(|f| f.slug == slug) else {
        return json_err(StatusCode::NOT_FOUND, "Form not found");
    };
    (StatusCode::OK, Json(json!({ "ok": true, "form": form }))).into_response()
}

#[derive(Debug, Deserialize)]
struct CustomFormSubmitBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    answers: serde_json::Value,
}

async fn api_v3_public_submit_form(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
    Json(b): Json<CustomFormSubmitBody>,
) -> impl IntoResponse {
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let _ = db.increment_form_submissions(&slug);
    let name = if b.name.trim().is_empty() {
        "Form Visitor"
    } else {
        b.name.trim()
    };
    let contact = db
        .upsert_crm_contact(1, name, b.email.trim(), b.phone.trim(), &format!("form:{slug}"), None)
        .ok();
    if let Some(ref c) = contact {
        let _ = db.ingest_inbox_message(
            1,
            c.id,
            SixChannel::Email,
            "inbound",
            &format!("Form /{slug} submission: {}", b.answers),
            &format!("form-{slug}"),
        );
        let _ = db.create_crm_opportunity(&NewOpportunity {
            company_id: 1,
            contact_id: c.id,
            pipeline_name: "Events & Banquets",
            stage_name: "Anfrage",
            title: &format!("Form [{slug}] — {name}"),
            monetary_value_minor: 250_000,
            vendor_id: None,
        });
        let _ = db.fire_event_workflows(1, "banquet_enquiry", Some(c.id));
    }
    st.emit("marketing", &format!("New submission on /forms/{slug} from {name}"));
    (StatusCode::OK, Json(json!({ "ok": true, "slug": slug, "contact": contact }))).into_response()
}

#[derive(Debug, Deserialize)]
struct ProductCreateBody {
    sku: String,
    #[serde(default)]
    barcode_gs1: String,
    name: String,
    unit_price_minor: u64,
    #[serde(default = "default_vat19")]
    vat_rate_bps: u64,
    #[serde(default)]
    standard_cost_minor: u64,
    #[serde(default)]
    initial_qty: u64,
}

async fn api_v3_create_product(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<ProductCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let prod = match db.create_product(&statera_store::slice34::NewProduct {
        company_id: 1,
        sku: b.sku.trim(),
        barcode_gs1: b.barcode_gs1.trim(),
        name: b.name.trim(),
        unit_price_minor: b.unit_price_minor,
        vat_rate_bps: b.vat_rate_bps,
        standard_cost_minor: b.standard_cost_minor,
    }) {
        Ok(p) => p,
        Err(e) => return json_err(StatusCode::BAD_REQUEST, e.to_string()),
    };
    if b.initial_qty > 0 {
        let delta = i64::try_from(b.initial_qty).unwrap_or(0);
        let _ = db.adjust_stock_and_fifo(1, prod.id, delta, b.standard_cost_minor.max(100));
    }
    st.emit("inventory", &format!("Added SKU {} ({})", prod.sku, prod.name));
    (StatusCode::OK, Json(json!({ "ok": true, "product": prod }))).into_response()
}

#[derive(Debug, Deserialize)]
struct StockAdjustBody {
    product_id: u64,
    delta_qty: i64,
    #[serde(default = "default_cost")]
    unit_cost_minor: u64,
}

fn default_cost() -> u64 {
    500
}

async fn api_v3_adjust_stock(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<StockAdjustBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.adjust_stock_and_fifo(1, b.product_id, b.delta_qty, b.unit_cost_minor) {
        Ok(()) => {
            st.emit("inventory", &format!("Adjusted product #{} by {:+}", b.product_id, b.delta_qty));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct PoCreateBody {
    reference: String,
    supplier_name: String,
    product_sku: String,
    product_name: String,
    qty: u64,
    unit_cost_minor: u64,
}

async fn api_v3_create_po(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<PoCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.create_purchase_order(
        1,
        &b.reference,
        &b.supplier_name,
        &b.product_sku,
        &b.product_name,
        b.qty,
        b.unit_cost_minor,
    ) {
        Ok(po) => {
            st.emit("inventory", &format!("Created PO {} ({})", po.reference, po.supplier_name));
            (StatusCode::OK, Json(json!({ "ok": true, "po": po }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_delete_shift(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.delete_staff_shift(1, id) {
        Ok(()) => {
            st.emit("team", &format!("Deleted shift #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct ClaimShiftBody {
    employee_id: u64,
}

async fn api_v3_claim_shift(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ClaimShiftBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.claim_open_shift(1, id, b.employee_id) {
        Ok(()) => {
            st.emit("team", &format!("Assigned open shift #{id} to employee #{}", b.employee_id));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

async fn api_v3_payroll_csv(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::ExportPii, false) {
        return resp;
    }
    let db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let employees = db.list_staff_employees(1).unwrap_or_default();
    let shifts = db.list_staff_shifts(1).unwrap_or_default();
    let mut csv = String::from("employee_id,name,role,venue,hourly_rate_eur,scheduled_shifts,est_hours,est_gross_eur\n");
    for e in employees {
        let emp_shifts: Vec<_> = shifts.iter().filter(|s| s.employee_id == Some(e.id)).collect();
        let shift_count = u64::try_from(emp_shifts.len()).unwrap_or(0);
        let est_hours = shift_count.saturating_mul(8);
        let gross_minor = est_hours.saturating_mul(e.hourly_rate_minor);
        let _ = writeln!(
            csv,
            "{},\"{}\",\"{}\",\"{}\",{}.{:02},{},{},{}.{:02}",
            e.id,
            e.name.replace('"', "\"\""),
            e.role.replace('"', "\"\""),
            e.venue_name.replace('"', "\"\""),
            e.hourly_rate_minor / 100,
            e.hourly_rate_minor % 100,
            shift_count,
            est_hours,
            gross_minor / 100,
            gross_minor % 100
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"statera-payroll-2026-12.csv\""),
        ],
        csv,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct UserUpsertBody {
    email: String,
    display_name: String,
    role: String,
}

async fn api_v3_upsert_user(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<UserUpsertBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.upsert_app_user(&b.email, &b.display_name, &b.role) {
        Ok(()) => {
            st.emit("security", &format!("Saved role user {} ({})", b.email.trim(), b.role.trim()));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct CompanyEntityBody {
    name: String,
    #[serde(default = "default_gmbh")]
    legal_form: String,
    #[serde(default)]
    vat_id: String,
    #[serde(default)]
    iban: String,
    #[serde(default = "default_berlin")]
    city: String,
}

fn default_gmbh() -> String {
    "GmbH".to_owned()
}
fn default_berlin() -> String {
    "Berlin".to_owned()
}

async fn api_v3_upsert_company(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<CompanyEntityBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::MutateLedger, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    match db.upsert_company_entity(&b.name, &b.legal_form, &b.vat_id, &b.iban, &b.city) {
        Ok(()) => {
            st.emit("security", &format!("Updated GmbH entity {}", b.name.trim()));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

#[derive(Debug, Deserialize)]
struct ReceiveTestMsgBody {
    contact_id: u64,
    #[serde(default = "default_wa")]
    channel: String,
    body: String,
}

fn default_wa() -> String {
    "whatsapp".to_owned()
}

async fn api_v3_receive_test_msg(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<ReceiveTestMsgBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&headers, Action::BookTable, false) {
        return resp;
    }
    let mut db = match open_db(&st) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let ch = SixChannel::parse(&b.channel);
    match db.ingest_inbox_message(1, b.contact_id, ch, "inbound", b.body.trim(), "simulated-inbound") {
        Ok(msg) => {
            st.emit("inbox", &format!("New inbound {} message #{}", ch.as_str(), msg.id));
            (StatusCode::OK, Json(json!({ "ok": true, "message": msg }))).into_response()
        }
        Err(e) => json_err(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// Router Attachment
// ============================================================================

pub(crate) fn attach_v3_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/book", get(crate::v2_api::serve_spa_index))
        .route("/api/v2/events", get(api_v3_events))
        .route("/api/v2/opportunities/{id}/edit", post(api_v3_edit_opp))
        .route("/api/v2/contacts/{id}/edit", post(api_v3_edit_contact))
        .route("/api/v2/contacts/merge", post(api_v3_merge_contacts))
        .route("/api/v2/contacts/import-ghl", post(api_v3_import_ghl))
        .route("/api/v2/contacts/import-csv", post(api_v3_import_csv))
        .route("/api/v2/contacts/export.csv", get(api_v3_export_contacts_csv))
        .route("/api/v2/orders/multiline", post(api_v3_create_multiline_order))
        .route("/api/v2/orders/{id}/credit-note", post(api_v3_credit_note))
        .route("/api/v2/orders/{id}/invoice.pdf", get(api_v3_order_invoice_pdf))
        .route("/api/v2/vendor-bills", post(api_v3_create_vendor_bill))
        .route("/api/v2/vendor-bills/{id}/post", post(api_v3_post_vendor_bill))
        .route("/api/v2/assets", post(api_v3_create_asset))
        .route("/api/v2/assets/{id}/depreciate", post(api_v3_depreciate_asset))
        .route("/api/v2/subscriptions", post(api_v3_create_subscription))
        .route("/api/v2/subscriptions/{id}/bill", post(api_v3_bill_subscription))
        .route("/api/v2/approvals/{id}/approve", post(api_v3_approve_proposal))
        .route("/api/v2/banquet/bookings/{id}/edit", post(api_v3_edit_banquet))
        .route("/api/v2/banquet/bookings/{id}/beo.pdf", get(api_v3_banquet_beo_pdf))
        .route("/api/v2/banquet/calendar.ics", get(api_v3_banquet_ics_all))
        .route("/api/v2/banquet/bookings/{id}/ics", get(api_v3_banquet_ics_one))
        .route("/api/v2/public/slots", get(api_v3_public_slots))
        .route("/api/v2/docs/{id}/edit", post(api_v3_edit_doc))
        .route("/api/v2/docs/{id}/to-vendor-bill", post(api_v3_doc_to_vendor_bill))
        .route("/api/v2/export/gobd-bundle.json", get(api_v3_gobd_bundle))
        .route("/api/v2/pos/tables/{id}/fire-kds", post(api_v3_fire_kds))
        .route("/api/v2/pos/kds/{id}/status", post(api_v3_kds_status))
        .route("/api/v2/pos/tables/{id}/transfer", post(api_v3_transfer_table))
        .route("/api/v2/pos/tables/{id}/checkout-items", post(api_v3_checkout_table_items))
        .route("/api/v2/loyalty/award", post(api_v3_award_loyalty))
        .route("/api/v2/sign/templates", post(api_v3_upsert_sign_template))
        .route("/api/v2/sign/requests/{id}/countersign", post(api_v3_countersign))
        .route("/api/v2/sign/requests/{id}/certificate.pdf", get(api_v3_sign_certificate_pdf))
        .route("/api/v2/workflows/{id}/steps", post(api_v3_update_workflow_steps))
        .route("/api/v2/projects/tasks", post(api_v3_create_project_task))
        .route("/api/v2/projects/tasks/{id}/stage", post(api_v3_move_project_task))
        .route("/api/v2/campaigns", post(api_v3_create_campaign))
        .route("/api/v2/forms", post(api_v3_upsert_form))
        .route("/api/v2/public/forms/{slug}", get(api_v3_public_get_form))
        .route("/api/v2/public/forms/{slug}/submit", post(api_v3_public_submit_form))
        .route("/api/v2/inventory/products", post(api_v3_create_product))
        .route("/api/v2/inventory/adjust", post(api_v3_adjust_stock))
        .route("/api/v2/inventory/po", post(api_v3_create_po))
        .route("/api/v2/team/shifts/{id}/delete", post(api_v3_delete_shift))
        .route("/api/v2/team/shifts/{id}/claim", post(api_v3_claim_shift))
        .route("/api/v2/team/payroll.csv", get(api_v3_payroll_csv))
        .route("/api/v2/users", post(api_v3_upsert_user))
        .route("/api/v2/companies", post(api_v3_upsert_company))
        .route("/api/v2/inbox/receive-test", post(api_v3_receive_test_msg))
}

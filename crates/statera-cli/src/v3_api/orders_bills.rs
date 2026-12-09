//! v3 Multi-Line Orders, Storno Credit Notes (`D10`), DIN 5008 Invoice PDF,
//! Vendor Bills, Fixed Assets, Subscriptions & Approvals.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::operations::ProductKind;
use statera_store::slice2::current_period_id;
use statera_store::slice10::{NewOrderLine, NewVendorBill, render_simple_pdf};

use crate::v3_api::fmt_eur;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct MultiLineOrderBody {
    pub reference: String,
    pub buyer_name: String,
    #[serde(default)]
    pub buyer_vat: String,
    pub lines: Vec<NewOrderLine>,
}

pub async fn api_v3_create_multiline_order(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<MultiLineOrderBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_multiline_order(
            cid,
            b.reference.trim(),
            b.buyer_name.trim(),
            b.buyer_vat.trim(),
            &b.lines,
        )
    }) {
        Ok((order, lines)) => {
            st.emit("accounting", &format!("Created multi-line order {}", order.reference));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.issue_credit_note(cid, id, b.reason.trim()))
    {
        Ok(move_id) => {
            let ref_code = format!("CN-{id}-{move_id}");
            st.emit(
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
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let res = st.pool.read(|db| {
        let comp = db.get_company(cid).ok();
        let orders = db.list_sales_orders(cid)?;
        let lines = db.list_all_order_lines()?;
        Ok((comp, orders, lines))
    });
    let Ok((comp, orders, all_lines)) = res else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let seller = comp
        .as_ref()
        .map_or_else(|| "Statera Company".to_owned(), |c| c.name.clone());
    let vat_id = comp
        .as_ref()
        .map(|c| c.vat_id.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "DE000000000".to_owned());
    let iban = comp
        .as_ref()
        .map(|c| c.iban.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "DE89 3704 0044 0532 0130 00".to_owned());
    let Some(ord) = orders.into_iter().find(|o| o.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let my_lines: Vec<_> = all_lines.into_iter().filter(|l| l.order_id == id).collect();
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let mut lines = vec![
        format!("Aussteller: {seller} | USt-IdNr: {vat_id}"),
        format!("Rechnung / Angebot: {}   Datum: {today}   Status: {:?}", ord.reference, ord.state),
        format!(
            "Empfaenger: {} {}",
            ord.buyer_name,
            if ord.buyer_vat.is_empty() {
                String::new()
            } else {
                format!("({})", ord.buyer_vat)
            }
        ),
        "------------------------------------------------------------------------".to_owned(),
        "Pos | Beschreibung                           | Menge | MwSt | Brutto".to_owned(),
        "------------------------------------------------------------------------".to_owned(),
    ];
    if my_lines.is_empty() {
        lines.push(format!(
            "01  | Leistung / Service                     | {:>5} | {:>3}% | {}",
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
    lines.push(format!("IBAN: {iban}   BIC: BELADEBEXXX"));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let due = (Utc::now() + chrono::Duration::days(14))
        .format("%Y-%m-%d")
        .to_string();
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
            st.emit("accounting", &format!("Created vendor bill {}", bill.reference));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.post_vendor_bill(cid, id)) {
        Ok(bill) => {
            st.emit(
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_fixed_asset(
            cid,
            b.name.trim(),
            b.acquisition_minor,
            b.salvage_minor,
            b.periods_total.max(1),
        )
    }) {
        Ok(asset) => {
            st.emit("accounting", &format!("Registered fixed asset {}", asset.name));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let period = current_period_id();
    match st
        .pool
        .write(|db| db.post_asset_depreciation_step(id, period))
    {
        Ok(res) => {
            st.emit("accounting", &format!("Posted AfA depreciation for asset #{id}"));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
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
            st.emit("accounting", &format!("Created subscription {}", sub.plan_name));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let period = b.period_id.unwrap_or_else(current_period_id);
    match st.pool.write(|db| db.bill_subscription_period(id, period)) {
        Ok(res) => {
            st.emit("accounting", &format!("Billed subscription #{id} for period {period}"));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    match st.pool.write(|db| db.approve_proposal(id)) {
        Ok(res) => {
            st.emit("approvals", &format!("Approved draft proposal #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

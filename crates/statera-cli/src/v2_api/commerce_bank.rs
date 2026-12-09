//! v2 Sales Orders, `XRechnung` 3.0 XML, `CAMT.053` Reconciliation & Server-Stepup SEPA Batches (`D7`).

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::idempotency::InvoiceLine;
use statera_pqc::sha3_256_hex;
use statera_store::german::{DeInvoiceSpec, render_xrechnung_ubl_xml};
use statera_store::slice2::current_period_id;
use statera_store::slice34::NewSalesOrder;
use statera_store::slice8::SepaBatchRequest;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

/// Deterministic payload hash bound to server-minted `approve_sepa` step-up tokens.
pub fn sepa_batch_payload_hash(
    company_id: u64,
    msg_id: &str,
    creditor_iban: &str,
    amount_minor: u64,
) -> String {
    sha3_256_hex(
        format!(
            "sepa|{company_id}|{}|{}|{amount_minor}",
            msg_id.trim(),
            creditor_iban.trim().replace(' ', "").to_ascii_uppercase()
        )
        .as_bytes(),
    )
}

#[derive(Debug, Deserialize)]
pub struct OrderCreateBody {
    pub reference: String,
    pub buyer_name: String,
    #[serde(default)]
    pub buyer_vat: String,
    #[serde(default = "default_one")]
    pub qty: u64,
    pub unit_net_minor: u64,
    #[serde(default = "default_vat19")]
    pub vat_rate_bps: u64,
}

fn default_one() -> u64 {
    1
}
fn default_vat19() -> u64 {
    1900
}

pub async fn api_v2_create_order(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<OrderCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_sales_order(&NewSalesOrder {
            company_id: cid,
            reference: b.reference.trim(),
            buyer_name: b.buyer_name.trim(),
            buyer_vat: b.buyer_vat.trim(),
            product_id: 1,
            qty: b.qty.max(1),
            unit_net_minor: b.unit_net_minor,
            vat_rate_bps: b.vat_rate_bps,
        })
    }) {
        Ok(ord) => {
            st.emit("accounting", &format!("Created order {}", ord.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "order": ord }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_confirm_order(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.confirm_sales_order_for_company(cid, id))
    {
        Ok(r) => {
            st.emit("accounting", &format!("Confirmed order #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": r }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_invoice_order(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st.pool.write(|db| {
        let r = db.invoice_sales_order_for_company(cid, id, period)?;
        let _ = db.fire_event_workflows(cid, "invoice_posted", None);
        Ok(r)
    }) {
        Ok(r) => {
            st.emit("accounting", &format!("Invoiced order #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "result": r }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_order_xrechnung(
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
    let seller_vat = comp
        .as_ref()
        .map(|c| c.vat_id.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "DE000000000".to_owned());
    let Some(ord) = orders.into_iter().find(|o| o.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let stored_lines: Vec<_> = all_lines.into_iter().filter(|l| l.order_id == id).collect();
    let invoice_lines = if stored_lines.is_empty() {
        vec![InvoiceLine {
            description: format!("Service ({})", ord.reference),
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
        issue_date: Utc::now().format("%Y-%m-%d").to_string(),
        seller_name: seller,
        seller_vat_id: seller_vat,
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
pub struct CamtImportBody {
    #[serde(default = "default_iban")]
    pub bank_account: String,
    pub camt_xml: String,
}

fn default_iban() -> String {
    "DE89370400440532013000".to_owned()
}

pub async fn api_v2_import_camt(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CamtImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st
        .pool
        .write(|db| db.import_camt053_bank_statement(cid, period, &b.bank_account, &b.camt_xml))
    {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ReconcileBody {
    pub matched_ref: String,
}

pub async fn api_v2_reconcile_tx(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ReconcileBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.reconcile_bank_tx(cid, id, b.matched_ref.trim()))
    {
        Ok(move_id) => {
            st.emit("accounting", &format!("Reconciled bank tx #{id} -> move #{move_id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "move_id": move_id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SepaBatchBody {
    pub msg_id: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub amount_minor: u64,
    #[serde(default)]
    pub remittance: String,
    /// Server-minted one-time step-up token from `/api/v3/auth/webauthn/verify` or `/totp/stepup`.
    /// Client booleans (`passkey_cosigned`) are explicitly ignored (`D7`).
    #[serde(default)]
    pub stepup_token: Option<String>,
}

pub async fn api_v2_sepa_batch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SepaBatchBody>,
) -> impl IntoResponse {
    let cid = session.active_company_id;
    let payload_hash = sepa_batch_payload_hash(cid, &b.msg_id, &b.creditor_iban, b.amount_minor);

    // D7: Consume ONLY a valid server-minted step-up token bound to `(user_email, "approve_sepa", payload_hash)`.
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

    let period = current_period_id();
    let exec_date = Utc::now().format("%Y-%m-%d").to_string();
    let res = st.pool.write(|db| {
        let comp = db.get_company(cid).ok();
        let debtor = comp
            .as_ref()
            .map_or_else(|| "Statera Company".to_owned(), |c| c.name.clone());
        let debtor_iban = comp
            .as_ref()
            .map(|c| c.iban.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(default_iban);
        db.create_sepa_pain001_batch(
            cid,
            period,
            &SepaBatchRequest {
                msg_id: b.msg_id,
                execution_date: exec_date,
                debtor_name: debtor,
                debtor_iban,
                creditor_name: b.creditor_name,
                creditor_iban: b.creditor_iban,
                amount_minor: b.amount_minor,
                threshold_minor: 100_000,
                remittance_info: b.remittance,
                passkey_cosigned: stepup_verified,
            },
        )
    });
    match res {
        Ok(row) => {
            st.emit("accounting", &format!("SEPA batch {} ({:?})", row.msg_id, row.outcome));
            (StatusCode::OK, Json(json!({ "ok": true, "batch": row }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

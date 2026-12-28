//! v2 Sales Orders, `XRechnung` 3.0 XML, `CAMT.053` Reconciliation & Server-Stepup SEPA Batches (`D7`).

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, SepaBatchOutcome};
use statera_pqc::sha3_256_hex;
use statera_store::german::{render_xrechnung_ubl_extended, validate_xrechnung_br_de};
use statera_store::slice2::current_period_id;
use statera_store::slice34::NewSalesOrder;
use statera_store::slice8::SepaBatchRequest;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

/// Deterministic payload hash bound to server-minted `approve_sepa` step-up tokens.
pub fn sepa_batch_payload_hash(
    company_id: u64,
    msg_id: &str,
    creditor_iban: &str,
    amount_minor: u64,
) -> String {
    sepa_batch_payload_hash_vop(company_id, msg_id, creditor_iban, amount_minor, statera_store::german::VopStatus::Match, false)
}

pub fn sepa_batch_payload_hash_vop(
    company_id: u64,
    msg_id: &str,
    creditor_iban: &str,
    amount_minor: u64,
    vop_status: statera_store::german::VopStatus,
    allow_close_match_override: bool,
) -> String {
    sha3_256_hex(
        format!(
            "sepa|{company_id}|{}|{}|{amount_minor}|{vop_status:?}|{allow_close_match_override}",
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
    #[serde(default)]
    pub leitweg_id: Option<String>,
    #[serde(default)]
    pub venue_name: Option<String>,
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company sales orders") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let mut ord = db.create_sales_order(&NewSalesOrder {
            company_id: cid,
            reference: b.reference.trim(),
            buyer_name: b.buyer_name.trim(),
            buyer_vat: b.buyer_vat.trim(),
            product_id: 1,
            qty: b.qty.max(1),
            unit_net_minor: b.unit_net_minor,
            vat_rate_bps: b.vat_rate_bps,
        })?;
        if b.venue_name.is_some() || b.leitweg_id.is_some() {
            db.set_sales_order_scope(cid, ord.id, b.venue_name.as_deref(), b.leitweg_id.as_deref(), None)?;
            ord = db.get_sales_order(ord.id)?;
        }
        Ok(ord)
    }) {
        Ok(ord) => {
            st.emit_for(cid, "accounting", &format!("Created order {}", ord.reference));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company sales orders") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.confirm_sales_order_for_company(cid, id))
    {
        Ok(r) => {
            st.emit_for(cid, "accounting", &format!("Confirmed order #{id}"));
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company invoicing") { return resp; }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st.pool.write(|db| {
        let r = db.invoice_sales_order_for_company(cid, id, period)?;
        let _ = db.fire_event_workflows(cid, "invoice_posted", None);
        Ok(r)
    }) {
        Ok(r) => {
            st.emit_for(cid, "accounting", &format!("Invoiced order #{id}"));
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
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AI agents cannot export XRechnung invoices containing customer/owner PII");
    }
    if let Err(resp) = deny_venue_scoped(&session, "XRechnung invoices") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| crate::fiscal_api::build_order_invoice_extended(db, cid, id))
    {
        Ok(Some(ext)) => {
            if let Err(msg) = validate_xrechnung_br_de(&ext) {
                return json_err(StatusCode::BAD_REQUEST, msg);
            }
            let xml = render_xrechnung_ubl_extended(&ext);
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
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CamtImportBody {
    #[serde(default)]
    pub bank_account: String,
    pub camt_xml: String,
}

pub async fn api_v2_import_camt(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CamtImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "CAMT.053 bank statement import") { return resp; }
    let cid = session.active_company_id;
    let period = current_period_id();
    match st.pool.write(|db| {
        let acct = if b.bank_account.trim().is_empty() {
            let iban = db.get_company(cid)?.iban;
            if iban.trim().is_empty() {
                return Err(statera_store::db::StoreError::Integrity(
                    "bank_account IBAN required (configure company IBAN or pass bank_account)".to_owned(),
                ));
            }
            iban
        } else {
            b.bank_account.trim().to_owned()
        };
        db.import_camt053_bank_statement(cid, period, &acct, &b.camt_xml)
    }) {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct BankCsvImportBody {
    #[serde(default)]
    pub bank_account: String,
    #[serde(alias = "csv")]
    pub csv_text: String,
}

/// Auto-detect and idempotently import German Sparkasse/Volksbank/N26/generic bank CSV statements.
pub async fn api_v2_import_bank_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<BankCsvImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "Bank CSV statement import") { return resp; }
    let entries = match statera_store::german::csv_importers::parse_bank_csv_entries(&b.csv_text) {
        Ok(e) => e,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    let cid = session.active_company_id;
    let period = current_period_id();
    match st.pool.write(|db| {
        let acct = if b.bank_account.trim().is_empty() {
            let iban = db.get_company(cid)?.iban;
            if iban.trim().is_empty() { "DE-CSV-BANK".to_owned() } else { iban }
        } else {
            b.bank_account.trim().to_owned()
        };
        db.import_bank_entries(cid, period, &acct, entries)
    }) {
        Ok(rep) => {
            st.emit_for(cid, "accounting", &format!("Imported {} bank CSV entries ({} matched)", rep.imported, rep.matched_invoices));
            (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response()
        }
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "bank reconciliation") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.reconcile_bank_tx(cid, id, b.matched_ref.trim()))
    {
        Ok(move_id) => {
            st.emit_for(cid, "accounting", &format!("Reconciled bank tx #{id} -> move #{move_id}"));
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
    #[serde(default)]
    pub vop_status: statera_store::german::VopStatus,
    #[serde(default)]
    pub allow_close_match_override: bool,
    #[serde(default)]
    pub creditor_address: statera_store::german::SepaPostalAddress,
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
    if let Err(resp) = deny_venue_scoped(&session, "SEPA pain.001 batches") { return resp; }
    let cid = session.active_company_id;
    let payload_hash = sepa_batch_payload_hash_vop(cid, &b.msg_id, &b.creditor_iban, b.amount_minor, b.vop_status, b.allow_close_match_override);

    // D7: Consume ONLY a valid server-minted step-up token bound to `(user_email, "approve_sepa", payload_hash)`.
    let stepup_verified = match b.stepup_token.as_deref() {
        Some(tok) if !tok.trim().is_empty() => match st
            .pool
            .write(|db| db.consume_stepup_token_strict(tok, &session.user_email, "approve_sepa", &payload_hash))
        {
            Ok(v) => v,
            Err(e) => return store_err_response(&e),
        },
        _ => false,
    };

    if let Err(resp) = enforce_cedar(&session, Action::ApproveSepaBatch, stepup_verified) {
        return resp;
    }
    if let Err(e) = statera_store::german::validate_vop_status(b.vop_status, b.allow_close_match_override, "SEPA pain.001 batch") {
        return store_err_response(&e);
    }

    let period = current_period_id();
    let exec_date = statera_store::slice9::berlin_today_and_hhmm().0;
    let res = st.pool.write(|db| {
        let comp = db.get_company(cid)?;
        let debtor_iban = comp.iban.trim().to_owned();
        if debtor_iban.is_empty() {
            return Err(statera_store::db::StoreError::Integrity(
                "company IBAN must be configured before SEPA pain.001 export".to_owned(),
            ));
        }
        let debtor_addr = statera_store::german::SepaPostalAddress {
            street_name: comp.street.clone(), building_no: String::new(),
            postal_code: comp.postal_code.clone(), town_name: comp.city.clone(),
            country: if comp.country.trim().is_empty() { "DE".to_owned() } else { comp.country.trim().to_ascii_uppercase() },
        };
        let tx = statera_store::german::SepaStructuredTransfer {
            msg_id: b.msg_id.clone(), creditor_name: b.creditor_name.clone(), creditor_iban: b.creditor_iban.clone(),
            creditor_address: b.creditor_address.clone(), amount_minor: b.amount_minor,
            remittance_info: b.remittance.clone(), vop_status: b.vop_status,
        };
        let xml = statera_store::german::render_sepa_pain001_v09_structured_xml_checked(
            &b.msg_id, &exec_date, &comp.name, &debtor_iban, &debtor_addr, std::slice::from_ref(&tx), b.allow_close_match_override,
        )?;
        db.persist_sepa_batch_xml(
            cid, period,
            &SepaBatchRequest {
                msg_id: b.msg_id, execution_date: exec_date, debtor_name: comp.name, debtor_iban,
                creditor_name: b.creditor_name, creditor_iban: b.creditor_iban, amount_minor: b.amount_minor,
                threshold_minor: 100_000, remittance_info: b.remittance, passkey_cosigned: stepup_verified,
            },
            &xml, "bank.sepa.pain001",
        )
    });
    match res {
        Ok(row) if row.outcome == SepaBatchOutcome::Admitted => {
            st.emit_for(cid, "accounting", &format!("SEPA batch {} ({:?})", row.msg_id, row.outcome));
            (StatusCode::OK, Json(json!({ "ok": true, "batch": row }))).into_response()
        }
        Ok(row) => (
            StatusCode::CONFLICT,
            Json(json!({
                "ok": false,
                "batch_id": row.id,
                "outcome": row.outcome,
                "error": format!("SEPA batch not approved ({:?})", row.outcome),
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct Pain001V09Body {
    pub msg_id: String,
    #[serde(default)]
    pub execution_date: String,
    #[serde(default)]
    pub debtor_address: statera_store::german::SepaPostalAddress,
    pub transfers: Vec<statera_store::german::SepaStructuredTransfer>,
    #[serde(default)]
    pub allow_close_match_override: bool,
    #[serde(default)]
    pub stepup_token: Option<String>,
}

/// ISO 20022 `pain.001.001.09` structured-address + EU Instant Payments `VoP` (`NoMatch`/`Unchecked` gated) endpoint.
pub async fn api_v3_sepa_pain001_v09(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<Pain001V09Body>,
) -> impl IntoResponse {
    if let Err(resp) = deny_venue_scoped(&session, "SEPA v09 VoP credit transfer batch") { return resp; }
    if b.transfers.is_empty() { return json_err(StatusCode::BAD_REQUEST, "transfers must not be empty"); }
    let cid = session.active_company_id;
    let Some(total_minor) = b.transfers.iter().try_fold(0_u64, |acc, t| acc.checked_add(t.amount_minor)) else {
        return json_err(StatusCode::BAD_REQUEST, "SEPA v09 transfer total overflow");
    };
    let digest = b.transfers.iter()
        .map(|t| format!("{}:{}:{:?}", t.creditor_iban.trim().to_ascii_uppercase(), t.amount_minor, t.vop_status))
        .collect::<Vec<_>>().join(",");
    let ph = sha3_256_hex(format!("sepa-v09|{cid}|{}|{total_minor}|{}|{digest}", b.msg_id.trim(), b.allow_close_match_override).as_bytes());
    let stepup_verified = match b.stepup_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tok) => match st.pool.write(|db| db.consume_stepup_token_strict(tok, &session.user_email, "approve_sepa", &ph)) {
            Ok(v) => v,
            Err(e) => return store_err_response(&e),
        },
        None => false,
    };
    if let Err(resp) = enforce_cedar(&session, Action::ApproveSepaBatch, stepup_verified) { return resp; }
    let exec_date = if b.execution_date.trim().is_empty() { statera_store::slice9::berlin_today_and_hhmm().0 } else { b.execution_date.trim().to_owned() };
    let res = st.pool.write(|db| {
        let comp = db.get_company(cid)?;
        let debtor_iban = comp.iban.trim();
        if debtor_iban.is_empty() {
            return Err(statera_store::db::StoreError::Integrity("company IBAN must be configured before SEPA v09 export".to_owned()));
        }
        let xml = statera_store::german::render_sepa_pain001_v09_structured_xml_checked(
            b.msg_id.trim(), &exec_date, &comp.name, debtor_iban, &b.debtor_address, &b.transfers, b.allow_close_match_override,
        )?;
        let first = b.transfers.first();
        let batch = db.persist_sepa_batch_xml(
            cid, current_period_id(),
            &SepaBatchRequest {
                msg_id: b.msg_id.trim().to_owned(), execution_date: exec_date.clone(),
                debtor_name: comp.name.clone(), debtor_iban: debtor_iban.to_owned(),
                creditor_name: first.map_or("Batch", |t| t.creditor_name.as_str()).to_owned(),
                creditor_iban: first.map_or("", |t| t.creditor_iban.as_str()).to_owned(),
                amount_minor: total_minor, remittance_info: format!("SEPA pain.001 v09 VoP ({} transfers)", b.transfers.len()),
                threshold_minor: 500_000, passkey_cosigned: stepup_verified,
            },
            &xml, "bank.sepa.pain001_v09",
        )?;
        Ok((batch.id, batch.outcome, xml))
    });
    match res {
        Ok((batch_id, SepaBatchOutcome::Admitted, xml)) => (StatusCode::OK, Json(json!({ "ok": true, "batch_id": batch_id, "xml": xml }))).into_response(),
        Ok((batch_id, outcome, _)) => (StatusCode::CONFLICT, Json(json!({ "ok": false, "batch_id": batch_id, "outcome": outcome, "error": format!("SEPA v09 batch not approved ({outcome:?})") }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

//! Wave 1.3b Live Multi-TSE Adapter Engine (`Fiskaly Cloud v2`, `Swissbit USB Local`,
//! `NonFiscal`, `DevSandbox`) + `DSFinV-K 2.3/3.0` ZIP + 1-Click `§ 146b AO` `Kassennachschau` Pack.

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::banking::Action;
use statera_pqc::sha3_256_hex;
use statera_store::slice9::FiscalMode;
use statera_store::tse::{
    FiscalRegisterRow, NewFiscalRegister, NewTseTransaction, TseAdapterKind, TseTransactionRow,
    build_dsfinvk_zip, build_kassennachschau_zip,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Clone, Deserialize)]
pub struct TseSignRequest {
    #[serde(default = "default_kassenbeleg")]
    pub process_type: String,
    #[serde(default)]
    pub process_data: String,
    pub gross_minor: u64,
    #[serde(default)]
    pub vat19_minor: u64,
    #[serde(default)]
    pub vat7_minor: u64,
    #[serde(default)]
    pub vat0_minor: u64,
    #[serde(default = "default_cash_type")]
    pub payment_type: String,
}

fn default_kassenbeleg() -> String {
    "Kassenbeleg-V1".to_owned()
}
fn default_cash_type() -> String {
    "CASH".to_owned()
}

fn fmt_dec(minor: u64) -> String {
    format!("{}.{:02}", minor / 100, minor % 100)
}

#[derive(Debug, Clone, Serialize)]
pub struct TseSignOutcome {
    pub transaction: TseTransactionRow,
    pub stamp: statera_core::pos::TseStamp,
}

async fn sign_fiskaly_v2(
    reg: &FiscalRegisterRow,
    req: &TseSignRequest,
    tx_id: &str,
) -> Result<NewTseTransaction, String> {
    let cfg: Value = serde_json::from_str(&reg.config_json).unwrap_or_else(|_| json!({}));
    let api_key = cfg.get("api_key").and_then(Value::as_str).unwrap_or("");
    let api_secret = cfg.get("api_secret").and_then(Value::as_str).unwrap_or("");
    let base = if reg.endpoint.trim().is_empty() {
        "https://kassensichv-middleware.fiskaly.com"
    } else {
        reg.endpoint.trim().trim_end_matches('/').trim_end_matches("/api/v2").trim_end_matches('/')
    };
    let (client, _) = crate::egress::pqc_client_for_url(
        base,
        crate::egress::EgressPolicy::ConnectorOrLocal,
        std::time::Duration::from_secs(15),
    )
    .await?;

    // 1. Authenticate (`POST /api/v2/auth`)
    let auth_resp = client
        .post(format!("{base}/api/v2/auth"))
        .json(&json!({ "api_key": api_key, "api_secret": api_secret }))
        .send()
        .await
        .map_err(|e| format!("fiskaly auth failed: {e}"))?;
    if !auth_resp.status().is_success() {
        return Err(format!("fiskaly auth HTTP {}", auth_resp.status().as_u16()));
    }
    let auth_json: Value = auth_resp
        .json()
        .await
        .map_err(|e| format!("fiskaly auth JSON: {e}"))?;
    let token = auth_json
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| "fiskaly auth missing access_token".to_owned())?;

    // 2. Start transaction (`PUT /api/v2/tss/{tss_id}/tx/{tx_id}?tx_revision=1`)
    let tx_url = format!("{base}/api/v2/tss/{}/tx/{tx_id}", reg.tss_id);
    let start_resp = client
        .put(format!("{tx_url}?tx_revision=1"))
        .bearer_auth(token)
        .json(&json!({ "state": "ACTIVE", "client_id": reg.client_id }))
        .send()
        .await
        .map_err(|e| format!("fiskaly tx start failed: {e}"))?;
    if !start_resp.status().is_success() {
        return Err(format!("fiskaly tx start HTTP {}", start_resp.status().as_u16()));
    }

    // 3. Finish transaction (`PUT /api/v2/tss/{tss_id}/tx/{tx_id}?tx_revision=2`)
    let mut vat_arr = Vec::new();
    if req.vat19_minor > 0 {
        vat_arr.push(json!({ "vat_rate": "NORMAL", "amount": fmt_dec(req.vat19_minor) }));
    }
    if req.vat7_minor > 0 {
        vat_arr.push(json!({ "vat_rate": "REDUCED_1", "amount": fmt_dec(req.vat7_minor) }));
    }
    if req.vat0_minor > 0 || vat_arr.is_empty() {
        let amt = if req.vat0_minor > 0 { req.vat0_minor } else { req.gross_minor };
        vat_arr.push(json!({ "vat_rate": "NULL", "amount": fmt_dec(amt) }));
    }
    let fin_resp = client
        .put(format!("{tx_url}?tx_revision=2"))
        .bearer_auth(token)
        .json(&json!({
            "state": "FINISHED",
            "client_id": reg.client_id,
            "schema": {
                "standard_v1": {
                    "receipt": {
                        "receipt_type": "RECEIPT",
                        "amounts_per_vat_rate": vat_arr,
                        "amounts_per_payment_type": [{
                            "payment_type": req.payment_type,
                            "amount": fmt_dec(req.gross_minor),
                        }],
                    }
                }
            }
        }))
        .send()
        .await
        .map_err(|e| format!("fiskaly tx finish failed: {e}"))?;
    if !fin_resp.status().is_success() {
        return Err(format!("fiskaly tx finish HTTP {}", fin_resp.status().as_u16()));
    }
    let fin: Value = fin_resp
        .json()
        .await
        .map_err(|e| format!("fiskaly tx finish JSON: {e}"))?;
    let tx_number = fin.get("number").and_then(Value::as_u64).unwrap_or(1);
    let sig_counter = fin
        .pointer("/signature/counter")
        .and_then(Value::as_u64)
        .unwrap_or(tx_number);
    let sig_val = fin
        .pointer("/signature/value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let serial = fin
        .get("tss_serial_number")
        .and_then(Value::as_str)
        .unwrap_or(&reg.tss_id)
        .to_owned();
    let now = Utc::now().to_rfc3339();
    Ok(NewTseTransaction {
        register_id: reg.id, client_id: reg.client_id.clone(), tx_id: tx_id.to_owned(), tx_number,
        adapter_kind: TseAdapterKind::FiskalyCloudV2, certified_bsi: !sig_val.is_empty() && sig_counter > 0,
        process_type: req.process_type.clone(), process_data: req.process_data.clone(),
        gross_minor: req.gross_minor, vat19_minor: req.vat19_minor, vat7_minor: req.vat7_minor, vat0_minor: req.vat0_minor,
        signature_b64: sig_val, signature_counter: sig_counter,
        log_time_start: fin.get("time_start").and_then(Value::as_str).unwrap_or(&now).to_owned(),
        log_time_end: fin.get("time_end").and_then(Value::as_str).unwrap_or(&now).to_owned(),
        serial_number: serial,
    })
}

async fn sign_swissbit_local(
    reg: &FiscalRegisterRow,
    req: &TseSignRequest,
    tx_id: &str,
) -> Result<NewTseTransaction, String> {
    if reg.endpoint.trim().is_empty() {
        return Err("Swissbit local USB/worm bridge endpoint is required".to_owned());
    }
    let base = reg.endpoint.trim().trim_end_matches('/');
    let (client, _) = crate::egress::pqc_client_for_url(
        base,
        crate::egress::EgressPolicy::ConnectorOrLocal,
        std::time::Duration::from_secs(15),
    )
    .await?;
    // Construct canonical DSFinV-K Kassenbeleg-V1 process_data server-side so Swissbit hardware TSE
    // cryptographically binds exact gross + VAT split (caller-controlled free text cannot spoof amounts).
    let pay_lbl = if req.payment_type.eq_ignore_ascii_case("CASH") { "Bar" } else { "Unbar" };
    let canonical_pd = format!(
        "Beleg^{}_{}_0.00_0.00_{}^{pay_lbl}:{}",
        fmt_dec(req.vat19_minor),
        fmt_dec(req.vat7_minor),
        fmt_dec(req.vat0_minor),
        fmt_dec(req.gross_minor)
    );
    let start_resp = client
        .post(format!("{base}/worm/transaction/start"))
        .json(&json!({
            "client_id": reg.client_id,
            "process_type": req.process_type,
            "process_data": canonical_pd,
        }))
        .send()
        .await
        .map_err(|e| format!("swissbit start failed: {e}"))?;
    if !start_resp.status().is_success() {
        return Err(format!("swissbit start HTTP {}", start_resp.status().as_u16()));
    }
    let start_json: Value = start_resp.json().await.map_err(|e| format!("swissbit start JSON: {e}"))?;
    let tx_number = start_json.get("tx_number").and_then(Value::as_u64).unwrap_or(1);

    let fin_resp = client
        .post(format!("{base}/worm/transaction/finish"))
        .json(&json!({
            "client_id": reg.client_id,
            "tx_number": tx_number,
            "process_type": req.process_type,
            "process_data": canonical_pd,
        }))
        .send()
        .await
        .map_err(|e| format!("swissbit finish failed: {e}"))?;
    if !fin_resp.status().is_success() {
        return Err(format!("swissbit finish HTTP {}", fin_resp.status().as_u16()));
    }
    let fin: Value = fin_resp.json().await.map_err(|e| format!("swissbit finish JSON: {e}"))?;
    let sig_counter = fin.get("signature_counter").and_then(Value::as_u64).unwrap_or(tx_number);
    let sig_b64 = fin
        .get("signature_b64")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let serial = fin
        .get("serial_number")
        .and_then(Value::as_str)
        .unwrap_or(&reg.tss_id)
        .to_owned();
    let now = Utc::now().to_rfc3339();
    Ok(NewTseTransaction {
        register_id: reg.id, client_id: reg.client_id.clone(), tx_id: tx_id.to_owned(), tx_number,
        adapter_kind: TseAdapterKind::SwissbitUsbLocal, certified_bsi: !sig_b64.is_empty() && sig_counter > 0,
        process_type: req.process_type.clone(), process_data: canonical_pd,
        gross_minor: req.gross_minor, vat19_minor: req.vat19_minor, vat7_minor: req.vat7_minor, vat0_minor: req.vat0_minor,
        signature_b64: sig_b64, signature_counter: sig_counter,
        log_time_start: now.clone(), log_time_end: now, serial_number: serial,
    })
}

/// Sign a POS transaction on the register's configured TSE adapter, refusing uncertified
/// adapters in `FiscalMode::DeProd`.
pub async fn sign_pos_transaction_live(
    reg: &FiscalRegisterRow,
    fiscal_mode: FiscalMode,
    req: &TseSignRequest,
) -> Result<NewTseTransaction, (StatusCode, String)> {
    let vat_sum = req.vat19_minor.checked_add(req.vat7_minor).and_then(|s| s.checked_add(req.vat0_minor));
    if req.gross_minor == 0 || vat_sum != Some(req.gross_minor) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "KassenSichV TSE signing requires gross_minor > 0 and vat19_minor + vat7_minor + vat0_minor == gross_minor (got gross={}, sum={vat_sum:?})",
                req.gross_minor
            ),
        ));
    }
    let now_ms = u64::try_from(Utc::now().timestamp_millis().max(1)).unwrap_or(1);
    let tx_id = format!("tx-{}-{now_ms}", reg.client_id);
    match reg.adapter_kind {
        TseAdapterKind::FiskalyCloudV2 => sign_fiskaly_v2(reg, req, &tx_id)
            .await
            .map_err(|e| (StatusCode::BAD_GATEWAY, e)),
        TseAdapterKind::SwissbitUsbLocal => sign_swissbit_local(reg, req, &tx_id)
            .await
            .map_err(|e| (StatusCode::BAD_GATEWAY, e)),
        TseAdapterKind::NonFiscal | TseAdapterKind::DevSandbox => {
            if fiscal_mode == FiscalMode::DeProd {
                return Err((
                    StatusCode::FORBIDDEN,
                    format!(
                        "TSE adapter '{}' is forbidden in German de_prod fiscal mode; use fiskaly_cloud_v2 or swissbit_usb_local",
                        reg.adapter_kind.as_str()
                    ),
                ));
            }
            let now = Utc::now().to_rfc3339();
            let sig = sha3_256_hex(format!("sandbox|{}|{tx_id}|{}", reg.client_id, req.gross_minor).as_bytes());
            Ok(NewTseTransaction {
                register_id: reg.id,
                client_id: reg.client_id.clone(),
                tx_id,
                tx_number: now_ms,
                adapter_kind: reg.adapter_kind,
                certified_bsi: false,
                process_type: req.process_type.clone(),
                process_data: req.process_data.clone(),
                gross_minor: req.gross_minor,
                vat19_minor: req.vat19_minor,
                vat7_minor: req.vat7_minor,
                vat0_minor: req.vat0_minor,
                signature_b64: sig,
                signature_counter: now_ms,
                log_time_start: now.clone(),
                log_time_end: now,
                serial_number: format!("SANDBOX-{}", reg.register_code),
            })
        }
    }
}

pub async fn api_v3_list_registers(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(
        session.role,
        statera_core::banking::Role::Owner
            | statera_core::banking::Role::Manager
            | statera_core::banking::Role::WaiterPos
            | statera_core::banking::Role::OrderTaker
            | statera_core::banking::Role::Technician
    ) {
        return json_err(StatusCode::FORBIDDEN, "Fiscal register listing requires Owner, Manager, POS, or Technician role");
    }
    let cid = session.active_company_id;
    let allowed = session.allowed_venues;
    match st.pool.read(|db| db.list_fiscal_registers(cid)) {
        Ok(mut regs) => {
            if !allowed.is_empty() {
                regs.retain(|r| r.venue_name.trim().is_empty() || allowed.iter().any(|a| a.eq_ignore_ascii_case(r.venue_name.trim())));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "registers": regs }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_upsert_register(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<NewFiscalRegister>,
) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Managing fiscal TSE registers requires unscoped Owner role");
    }
    if !body.endpoint.trim().is_empty() {
        let policy = crate::egress::EgressPolicy::ConnectorOrLocal;
        if let Err(msg) = crate::egress::validate_egress_url(body.endpoint.trim(), policy) {
            return json_err(StatusCode::BAD_REQUEST, format!("invalid TSE endpoint: {msg}"));
        }
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_fiscal_register(cid, &body)) {
        Ok(reg) => (StatusCode::OK, Json(json!({ "ok": true, "register": reg }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_sign_register_tx(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(register_id): AxumPath<u64>,
    Json(body): Json<TseSignRequest>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::RingPos, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let reg = match st.pool.read(|db| db.get_fiscal_register_raw(cid, register_id)) {
        Ok(Some(r)) => r,
        Ok(None) => return json_err(StatusCode::NOT_FOUND, "fiscal register not found"),
        Err(e) => return store_err_response(&e),
    };
    if !session.allowed_venues.is_empty() {
        if reg.venue_name.trim().is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Venue-scoped staff cannot sign on company-wide TSE registers");
        }
        if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &reg.venue_name) {
            return resp;
        }
    }
    let signed = match sign_pos_transaction_live(&reg, st.fiscal_mode, &body).await {
        Ok(tx) => tx,
        Err((code, msg)) => return json_err(code, msg),
    };
    match st.pool.write(|db| db.record_tse_transaction(cid, &signed)) {
        Ok(row) => {
            let stamp = row.to_stamp();
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "result": TseSignOutcome { transaction: row, stamp } })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_export_dsfinvk_zip(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| build_dsfinvk_zip(db, cid)) {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/zip"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"statera-dsfinvk.zip\"",
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct KassePackQuery {
    #[serde(default)]
    pub steuernummer: Option<String>,
}

pub async fn api_v3_export_kassennachschau_zip(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<KassePackQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let stnr = q
        .steuernummer
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("11/123/45678");
    match st
        .pool
        .read(|db| build_kassennachschau_zip(db, cid, stnr))
    {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/zip"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"statera-kassennachschau-146b.zip\"",
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_tse_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route(
            "/api/v3/pos/registers",
            get(api_v3_list_registers).post(api_v3_upsert_register),
        )
        .route("/api/v3/pos/registers/{id}/sign", post(api_v3_sign_register_tx))
        .route("/api/v3/pos/dsfinvk.zip", get(api_v3_export_dsfinvk_zip))
        .route(
            "/api/v3/pos/kassennachschau.zip",
            get(api_v3_export_kassennachschau_zip),
        )
}

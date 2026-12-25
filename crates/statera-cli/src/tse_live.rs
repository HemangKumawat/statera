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
    build_dsfinvk_zip_checked, build_kassennachschau_zip,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

static SANDBOX_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Debug, Clone, Deserialize)]
pub struct TsePaymentLeg { pub payment_type: String, pub amount_minor: u64 }

#[derive(Debug, Clone, Deserialize)]
pub struct TseSignRequest {
    #[serde(default = "default_kassenbeleg")] pub process_type: String,
    #[serde(default)] pub process_data: String,
    pub gross_minor: u64,
    #[serde(default)] pub vat19_minor: u64,
    #[serde(default)] pub vat7_minor: u64,
    #[serde(default)] pub vat0_minor: u64,
    #[serde(default = "default_cash_type")] pub payment_type: String,
    #[serde(default)] pub payment_legs: Vec<TsePaymentLeg>,
}

fn default_kassenbeleg() -> String { "Kassenbeleg-V1".to_owned() }
fn default_cash_type() -> String { "CASH".to_owned() }
fn fmt_dec(minor: u64) -> String { format!("{}.{:02}", minor / 100, minor % 100) }

#[derive(Debug, Clone, Serialize)]
pub struct TseSignOutcome {
    pub transaction: TseTransactionRow,
    pub stamp: statera_core::pos::TseStamp,
}

async fn sign_fiskaly_v2(reg: &FiscalRegisterRow, fiscal_mode: FiscalMode, mock_port: Option<u16>, req: &TseSignRequest, tx_id: &str) -> Result<NewTseTransaction, String> {
    let cfg: Value = serde_json::from_str(&reg.config_json).unwrap_or_else(|_| json!({}));
    let api_key = cfg.get("api_key").and_then(Value::as_str).unwrap_or("");
    let api_secret = cfg.get("api_secret").and_then(Value::as_str).unwrap_or("");
    let base = if reg.endpoint.trim().is_empty() {
        "https://kassensichv-middleware.fiskaly.com"
    } else {
        reg.endpoint.trim().trim_end_matches('/').trim_end_matches("/api/v2").trim_end_matches('/')
    };
    let is_test_mock = mock_port.is_some_and(|p| reqwest::Url::parse(base).is_ok_and(|u| u.host_str() == Some("127.0.0.1") && u.port() == Some(p)));
    let policy = if is_test_mock {
        crate::egress::EgressPolicy::LoopbackOnly
    } else if fiscal_mode == FiscalMode::DeProd {
        crate::egress::EgressPolicy::PublicHttps
    } else {
        crate::egress::EgressPolicy::ConnectorOrLocal
    };
    let (client, _) = crate::egress::pqc_client_for_url(base, policy, std::time::Duration::from_secs(15)).await?;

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
    let auth_json: Value = crate::egress::read_response_json_capped(auth_resp, 256 * 1024, "fiskaly auth").await?;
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
    let is_abort = req.process_type == "AVBelegabbruch";
    let is_storno = req.process_type == "AVBelegstorno";
    let fmt_signed = |minor: u64| if is_storno { format!("-{}", fmt_dec(minor)) } else { fmt_dec(minor) };
    let mut vat_arr = Vec::new();
    if is_abort {
        vat_arr.push(json!({ "vat_rate": "NULL", "amount": "0.00" }));
    } else {
        if req.vat19_minor > 0 { vat_arr.push(json!({ "vat_rate": "NORMAL", "amount": fmt_signed(req.vat19_minor) })); }
        if req.vat7_minor > 0 { vat_arr.push(json!({ "vat_rate": "REDUCED_1", "amount": fmt_signed(req.vat7_minor) })); }
        if req.vat0_minor > 0 || vat_arr.is_empty() {
            let amt = if req.vat0_minor > 0 { req.vat0_minor } else { req.gross_minor };
            vat_arr.push(json!({ "vat_rate": "NULL", "amount": fmt_signed(amt) }));
        }
    }
    let pay_arr: Vec<Value> = if is_abort {
        vec![json!({ "payment_type": "NON_CASH", "amount": "0.00" })]
    } else if req.payment_legs.is_empty() {
        vec![json!({ "payment_type": norm_payment_type(&req.payment_type), "amount": fmt_signed(req.gross_minor) })]
    } else {
        req.payment_legs.iter().filter(|l| l.amount_minor > 0)
            .map(|l| json!({ "payment_type": norm_payment_type(&l.payment_type), "amount": fmt_signed(l.amount_minor) })).collect()
    };
    let receipt_type = if is_abort { "CANCELLATION" } else { "RECEIPT" };
    let fin_resp = match client
        .put(format!("{tx_url}?tx_revision=2"))
        .bearer_auth(token)
        .json(&json!({
            "state": "FINISHED",
            "client_id": reg.client_id,
            "schema": {
                "standard_v1": {
                    "receipt": {
                        "receipt_type": receipt_type,
                        "amounts_per_vat_rate": vat_arr,
                        "amounts_per_payment_type": pay_arr,
                    }
                }
            }
        }))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        other => {
            let cancel_note = match client.put(format!("{tx_url}?tx_revision=2")).bearer_auth(token)
                .json(&json!({ "state": "CANCELLED", "client_id": reg.client_id })).send().await {
                Ok(cr) if cr.status().is_success() => "cancelled".to_owned(),
                Ok(cr) => { eprintln!("[statera][TSE_ORPHAN_ALERT] fiskaly cancel HTTP {} for {tx_id}", cr.status().as_u16()); format!("CRITICAL orphan cancel HTTP {}", cr.status().as_u16()) }
                Err(ce) => { eprintln!("[statera][TSE_ORPHAN_ALERT] fiskaly cancel err for {tx_id}: {ce}"); format!("CRITICAL orphan cancel err: {ce}") }
            };
            return match other {
                Ok(r) => Err(format!("fiskaly tx finish HTTP {} ({cancel_note})", r.status().as_u16())),
                Err(e) => Err(format!("fiskaly tx finish failed ({e}; {cancel_note})")),
            };
        }
    };
    let fin: Value = crate::egress::read_response_json_capped(fin_resp, 256 * 1024, "fiskaly tx finish").await?;
    let tx_number = fin.get("number").and_then(Value::as_u64).filter(|&n| n > 0)
        .ok_or_else(|| "fiskaly tx finish missing positive transaction number".to_owned())?;
    let sig_counter = fin.pointer("/signature/counter").and_then(Value::as_u64).filter(|&c| c > 0)
        .ok_or_else(|| "fiskaly tx finish missing positive signature counter".to_owned())?;
    let sig_val = fin.pointer("/signature/value").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        .ok_or_else(|| "fiskaly tx finish missing cryptographic signature value".to_owned())?.to_owned();
    let serial = fin.get("tss_serial_number").and_then(Value::as_str).unwrap_or(&reg.tss_id).to_owned();
    let now = Utc::now().to_rfc3339();
    let eff_process_data = canonical_kassenbeleg_pd(req);
    Ok(NewTseTransaction {
        register_id: reg.id, client_id: reg.client_id.clone(), tx_id: tx_id.to_owned(), tx_number,
        adapter_kind: TseAdapterKind::FiskalyCloudV2, certified_bsi: true,
        process_type: req.process_type.clone(), process_data: eff_process_data,
        gross_minor: req.gross_minor, vat19_minor: req.vat19_minor, vat7_minor: req.vat7_minor, vat0_minor: req.vat0_minor,
        signature_b64: sig_val, signature_counter: sig_counter,
        log_time_start: parse_tse_ts(fin.get("time_start"), &now),
        log_time_end: parse_tse_ts(fin.get("time_end"), &now),
        serial_number: serial,
    })
}

fn norm_payment_type(raw: &str) -> &'static str {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("CASH") || t.eq_ignore_ascii_case("BAR") { "CASH" } else { "NON_CASH" }
}

fn parse_tse_ts(val: Option<&Value>, fallback: &str) -> String {
    let from_epoch = |n: i64| {
        if n.abs() >= 1_000_000_000_000 { chrono::DateTime::from_timestamp_millis(n) } else { chrono::DateTime::from_timestamp(n, 0) }
    };
    if let Some(v) = val {
        if let Some(n) = v.as_i64() && let Some(dt) = from_epoch(n) { return dt.to_rfc3339(); }
        if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(n) = s.parse::<i64>() && let Some(dt) = from_epoch(n) { return dt.to_rfc3339(); }
            return s.to_owned();
        }
    }
    fallback.to_owned()
}

fn canonical_kassenbeleg_pd(req: &TseSignRequest) -> String {
    if req.process_type == "AVBelegabbruch" {
        if req.process_data.trim().starts_with("AVBelegabbruch^") { return req.process_data.trim().to_owned(); }
        return "AVBelegabbruch^0.00_0.00_0.00_0.00_0.00^Unbar:0.00".to_owned();
    }
    let neg = if req.process_type == "AVBelegstorno" { "-" } else { "" };
    let fmt_s = |m: u64| if m > 0 { format!("{neg}{}", fmt_dec(m)) } else { "0.00".to_owned() };
    let legs = if req.payment_legs.is_empty() {
        let pay_lbl = if norm_payment_type(&req.payment_type) == "CASH" { "Bar" } else { "Unbar" };
        format!("{pay_lbl}:{}", fmt_s(req.gross_minor))
    } else {
        req.payment_legs.iter().filter(|l| l.amount_minor > 0)
            .map(|l| format!("{}:{}", if norm_payment_type(&l.payment_type) == "CASH" { "Bar" } else { "Unbar" }, fmt_s(l.amount_minor)))
            .collect::<Vec<_>>().join("_")
    };
    format!("Beleg^{}_{}_0.00_0.00_{}^{legs}", fmt_s(req.vat19_minor), fmt_s(req.vat7_minor), fmt_s(req.vat0_minor))
}

async fn sign_swissbit_local(reg: &FiscalRegisterRow, req: &TseSignRequest, tx_id: &str) -> Result<NewTseTransaction, String> {
    if reg.endpoint.trim().is_empty() { return Err("Swissbit local USB/worm bridge endpoint is required".to_owned()); }
    let base = reg.endpoint.trim().trim_end_matches('/');
    let (client, _) = crate::egress::pqc_client_for_url(base, crate::egress::EgressPolicy::ConnectorOrLocal, std::time::Duration::from_secs(15)).await?;
    let canonical_pd = canonical_kassenbeleg_pd(req);
    let start_resp = client.post(format!("{base}/worm/transaction/start"))
        .json(&json!({ "client_id": reg.client_id, "process_type": req.process_type, "process_data": canonical_pd }))
        .send().await.map_err(|e| format!("swissbit start failed: {e}"))?;
    if !start_resp.status().is_success() { return Err(format!("swissbit start HTTP {}", start_resp.status().as_u16())); }
    let start_json: Value = crate::egress::read_response_json_capped(start_resp, 256 * 1024, "swissbit start").await?;
    let tx_number = start_json.get("tx_number").and_then(Value::as_u64).filter(|&n| n > 0)
        .ok_or_else(|| "swissbit start missing positive tx_number".to_owned())?;

    let fin_resp = match client
        .post(format!("{base}/worm/transaction/finish"))
        .json(&json!({
            "client_id": reg.client_id, "tx_number": tx_number,
            "process_type": req.process_type, "process_data": canonical_pd,
        }))
        .send().await
    {
        Ok(r) if r.status().is_success() => r,
        other => {
            let cancel_note = match client.post(format!("{base}/worm/transaction/cancel"))
                .json(&json!({ "client_id": reg.client_id, "tx_number": tx_number })).send().await {
                Ok(cr) if cr.status().is_success() => "cancelled".to_owned(),
                Ok(cr) => { eprintln!("[statera][TSE_ORPHAN_ALERT] swissbit cancel HTTP {} for tx #{tx_number}", cr.status().as_u16()); format!("CRITICAL orphan cancel HTTP {}", cr.status().as_u16()) }
                Err(ce) => { eprintln!("[statera][TSE_ORPHAN_ALERT] swissbit cancel err for tx #{tx_number}: {ce}"); format!("CRITICAL orphan cancel err: {ce}") }
            };
            return match other {
                Ok(r) => Err(format!("swissbit finish HTTP {} ({cancel_note})", r.status().as_u16())),
                Err(e) => Err(format!("swissbit finish failed ({e}; {cancel_note})")),
            };
        }
    };
    let fin: Value = crate::egress::read_response_json_capped(fin_resp, 256 * 1024, "swissbit finish").await?;
    let sig_counter = fin
        .get("signature_counter")
        .and_then(Value::as_u64)
        .filter(|&c| c > 0)
        .ok_or_else(|| "swissbit finish missing positive signature_counter".to_owned())?;
    let sig_b64 = fin
        .get("signature_b64")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "swissbit finish missing cryptographic signature_b64".to_owned())?
        .to_owned();
    let serial = fin
        .get("serial_number")
        .and_then(Value::as_str)
        .unwrap_or(&reg.tss_id)
        .to_owned();
    let now = Utc::now().to_rfc3339();
    Ok(NewTseTransaction {
        register_id: reg.id, client_id: reg.client_id.clone(), tx_id: tx_id.to_owned(), tx_number,
        adapter_kind: TseAdapterKind::SwissbitUsbLocal, certified_bsi: true,
        process_type: req.process_type.clone(), process_data: canonical_pd,
        gross_minor: req.gross_minor, vat19_minor: req.vat19_minor, vat7_minor: req.vat7_minor, vat0_minor: req.vat0_minor,
        signature_b64: sig_b64, signature_counter: sig_counter,
        log_time_start: parse_tse_ts(fin.get("log_time_start").or_else(|| fin.get("time_start")), &now),
        log_time_end: parse_tse_ts(fin.get("log_time_end").or_else(|| fin.get("time_end")), &now),
        serial_number: serial,
    })
}

fn new_uuid_v4() -> String {
    let raw = statera_pqc::random_token_hex(16)
        .unwrap_or_else(|_| format!("{:032x}", Utc::now().timestamp_nanos_opt().unwrap_or(1)));
    let mut bytes = [0_u8; 16];
    if let Ok(decoded) = hex::decode(&raw)
        && decoded.len() >= 16
    {
        bytes.copy_from_slice(&decoded[..16]);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40; // RFC 4122 version 4
    bytes[8] = (bytes[8] & 0x3f) | 0x80; // RFC 4122 variant 1
    let h = hex::encode(bytes);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Sign a POS transaction on the register's configured TSE adapter, refusing uncertified
/// adapters in `FiscalMode::DeProd`.
pub async fn sign_pos_transaction_live(
    reg: &FiscalRegisterRow, fiscal_mode: FiscalMode, mock_port: Option<u16>, req: &TseSignRequest,
) -> Result<NewTseTransaction, (StatusCode, String)> {
    let is_abort = req.process_type == "AVBelegabbruch";
    let vat_sum = req.vat19_minor.checked_add(req.vat7_minor).and_then(|s| s.checked_add(req.vat0_minor));
    if is_abort {
        if req.gross_minor != 0 || vat_sum != Some(0) {
            return Err((StatusCode::BAD_REQUEST, "AVBelegabbruch requires gross_minor == 0 and zero VAT amounts".to_owned()));
        }
    } else if req.gross_minor == 0 || vat_sum != Some(req.gross_minor) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "KassenSichV TSE signing requires gross_minor > 0 and vat19_minor + vat7_minor + vat0_minor == gross_minor (got gross={}, sum={vat_sum:?})",
                req.gross_minor
            ),
        ));
    }
    if !req.payment_legs.is_empty() {
        let mut leg_sum = 0_u64;
        for leg in &req.payment_legs {
            if leg.amount_minor == 0 {
                return Err((StatusCode::BAD_REQUEST, "KassenSichV TSE payment_legs must have positive amount_minor".to_owned()));
            }
            leg_sum = leg_sum.checked_add(leg.amount_minor).ok_or_else(|| (StatusCode::BAD_REQUEST, "payment_legs overflow".to_owned()))?;
        }
        if leg_sum != req.gross_minor {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("KassenSichV TSE payment_legs sum ({leg_sum}) must equal gross_minor ({})", req.gross_minor),
            ));
        }
    }
    let tx_id = new_uuid_v4();
    match reg.adapter_kind {
        TseAdapterKind::FiskalyCloudV2 => sign_fiskaly_v2(reg, fiscal_mode, mock_port, req, &tx_id)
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
            let seq = SANDBOX_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let now = Utc::now().to_rfc3339();
            let eff_pd = canonical_kassenbeleg_pd(req);
            let sig = sha3_256_hex(format!("sandbox|{}|{tx_id}|{}|{seq}", reg.client_id, req.gross_minor).as_bytes());
            Ok(NewTseTransaction {
                register_id: reg.id, client_id: reg.client_id.clone(), tx_id, tx_number: seq,
                adapter_kind: reg.adapter_kind, certified_bsi: false, process_type: req.process_type.clone(),
                process_data: eff_pd, gross_minor: req.gross_minor, vat19_minor: req.vat19_minor,
                vat7_minor: req.vat7_minor, vat0_minor: req.vat0_minor, signature_b64: sig,
                signature_counter: seq, log_time_start: now.clone(), log_time_end: now,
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
                regs.retain(|r| !r.venue_name.trim().is_empty() && allowed.iter().any(|a| a.eq_ignore_ascii_case(r.venue_name.trim())));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "registers": regs }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_upsert_register(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(body): Json<NewFiscalRegister>) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Managing fiscal TSE registers requires unscoped Owner role");
    }
    if st.fiscal_mode == FiscalMode::DeProd && matches!(TseAdapterKind::parse(&body.adapter_kind), TseAdapterKind::DevSandbox | TseAdapterKind::NonFiscal) {
        return json_err(StatusCode::FORBIDDEN, "Cannot register uncertified dev_sandbox/non_fiscal TSE adapter in de_prod; configure a BSI-certified Fiskaly or Swissbit TSE");
    }
    if !body.endpoint.trim().is_empty()
        && let Err(msg) = crate::egress::validate_egress_url(body.endpoint.trim(), crate::egress::EgressPolicy::ConnectorOrLocal)
    {
        return json_err(StatusCode::BAD_REQUEST, format!("invalid TSE endpoint: {msg}"));
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_fiscal_register_with_mode(cid, &body, st.fiscal_mode)) {
        Ok(reg) => (StatusCode::OK, Json(json!({ "ok": true, "register": reg }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_sign_register_tx(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(register_id): AxumPath<u64>, Json(mut body): Json<TseSignRequest>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::RingPos, false) { return resp; }
    if body.process_type.trim() != "Kassenbeleg-V1" {
        return json_err(StatusCode::FORBIDDEN, "Direct POS TSE signing only permits process_type 'Kassenbeleg-V1'; cancellations must use the server-controlled Storno workflow");
    }
    "Kassenbeleg-V1".clone_into(&mut body.process_type);
    let cid = session.active_company_id;
    let reg = match st.pool.read(|db| db.get_fiscal_register_raw(cid, register_id)) {
        Ok(Some(r)) if r.active => r,
        Ok(Some(_)) => return json_err(StatusCode::CONFLICT, "fiscal register is inactive"),
        Ok(None) => return json_err(StatusCode::NOT_FOUND, "fiscal register not found"),
        Err(e) => return store_err_response(&e),
    };
    if !session.allowed_venues.is_empty() {
        if reg.venue_name.trim().is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Venue-scoped staff cannot sign on company-wide TSE registers");
        }
        if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &reg.venue_name) { return resp; }
    }
    let signed = match sign_pos_transaction_live(&reg, st.fiscal_mode, st.mock_bank_loopback_port, &body).await {
        Ok(tx) => tx,
        Err((code, msg)) => return json_err(code, msg),
    };
    match st.pool.write(|db| db.record_tse_transaction_with_mode(cid, &signed, st.fiscal_mode)) {
        Ok(row) => {
            let stamp = row.to_stamp();
            (StatusCode::OK, Json(json!({ "ok": true, "result": TseSignOutcome { transaction: row, stamp } }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_export_dsfinvk_zip(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| build_dsfinvk_zip_checked(db, cid, st.fiscal_mode == FiscalMode::DeProd || db.is_latched_de_prod()? || FiscalMode::env_explicit_de_prod())) {
        Ok(bytes) => zip_download_response("statera-dsfinvk.zip", bytes),
        Err(e) => store_err_response(&e),
    }
}

fn zip_download_response(filename: &str, bytes: Vec<u8>) -> axum::response::Response {
    let disp = format!("attachment; filename=\"{filename}\"");
    (StatusCode::OK, [(header::CONTENT_TYPE, "application/zip".to_owned()), (header::CONTENT_DISPOSITION, disp)], bytes).into_response()
}

#[derive(Debug, Deserialize)]
pub struct KassePackQuery { #[serde(default)] pub steuernummer: Option<String> }

pub async fn api_v3_export_kassennachschau_zip(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, Query(q): Query<KassePackQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) { return resp; }
    let cid = session.active_company_id;
    let stored = match st.pool.read(|db| db.get_company(cid).map(|c| c.steuernummer)) { Ok(s) => s, Err(e) => return store_err_response(&e) };
    let stnr = q.steuernummer.as_deref().map(str::trim).filter(|s| !s.is_empty())
        .or_else(|| (!stored.trim().is_empty()).then_some(stored.trim()));
    let effective_stnr = match stnr {
        Some(s) => s,
        None if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd => {
            return crate::web::auth::json_err(StatusCode::UNPROCESSABLE_ENTITY, "Finanzamt Steuernummer is required in de_prod (configure it under Settings -> Letterhead & Tax IDs)");
        }
        None => "SANDBOX_STEUERNUMMER_UNSET",
    };
    let is_test = st.fiscal_mode != statera_store::slice9::FiscalMode::DeProd;
    let h_ovr = st.elster_hersteller_id.as_deref().map(String::as_str);
    match st.pool.read(|db| build_kassennachschau_zip(db, cid, effective_stnr, is_test, h_ovr)) {
        Ok(bytes) => zip_download_response("statera-kassennachschau-146b.zip", bytes),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_tse_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/pos/registers", get(api_v3_list_registers).post(api_v3_upsert_register))
        .route("/api/v3/pos/registers/fiskaly/auto-provision", post(crate::v3_api::fiskaly_provision::api_v3_fiskaly_auto_provision))
        .route("/api/v3/pos/registers/{id}/sign", post(api_v3_sign_register_tx))
        .route("/api/v3/pos/dsfinvk.zip", get(api_v3_export_dsfinvk_zip))
        .route("/api/v3/pos/kassennachschau.zip", get(api_v3_export_kassennachschau_zip))
}

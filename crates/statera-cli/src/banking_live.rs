//! Wave 1.3b Live Multi-Rail Banking Sync (`FinTS 3.0`, `EBICS 3.0`, `PSD2 Open Banking`,
//! `MT940`/`CAMT.053` file import) + Optional Ring-3 `ELSTER ERiC` Companion Bridge.
//!
//! Zero proprietary FFI in Ring 1 Core: `ERiC` validation/transmission communicates over
//! HMAC-signed JSON (`X-Statera-Signature`) with an optional external Ring-3 `ERiC` sidecar.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::Action;
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::banking_rails::{
    BankRailConfigRow, BankRailKind, FinTsAuthSpec, NewBankRailConfig, build_ebics_btd_request,
    build_fints_hkcaz_request, parse_ebics_response, parse_fints_response, parse_mt940_entries,
};
use statera_store::german::{Camt053Entry, parse_camt053_entries};
use statera_store::slice2::current_period_id;

use crate::transports::dispatcher::build_pqc_http_client;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

fn parse_psd2_json_entries(body: &Value) -> Vec<Camt053Entry> {
    let booked = body
        .pointer("/transactions/booked")
        .and_then(Value::as_array)
        .or_else(|| body.get("booked").and_then(Value::as_array));
    let Some(arr) = booked else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, tx) in arr.iter().enumerate() {
        let amt_str = tx
            .pointer("/transactionAmount/amount")
            .and_then(Value::as_str)
            .unwrap_or("0");
        let is_neg = amt_str.trim().starts_with('-');
        let abs_s = amt_str.trim().trim_start_matches(['-', '+']);
        let minor = if let Some((w, f)) = abs_s.split_once('.') {
            let wu: u64 = w.parse().unwrap_or(0);
            let fp = match f.len() {
                0 => "00".to_owned(),
                1 => format!("{f}0"),
                _ => f[..2].to_owned(),
            };
            let fu: u64 = fp.parse().unwrap_or(0);
            wu.saturating_mul(100).saturating_add(fu)
        } else {
            abs_s.parse::<u64>().unwrap_or(0).saturating_mul(100)
        };
        if minor == 0 {
            continue;
        }
        let bank_tx_id = tx
            .get("transactionId")
            .or_else(|| tx.get("entryReference"))
            .and_then(Value::as_str)
            .map_or_else(|| format!("psd2-tx-{idx}"), ToOwned::to_owned);
        let booking_date = tx
            .get("bookingDate")
            .or_else(|| tx.get("valueDate"))
            .and_then(Value::as_str)
            .map_or_else(|| Utc::now().format("%Y-%m-%d").to_string(), ToOwned::to_owned);
        let remit = tx
            .get("remittanceInformationUnstructured")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        out.push(Camt053Entry {
            bank_tx_id,
            amount_minor: minor,
            is_credit: !is_neg,
            booking_date,
            remittance_info: remit,
        });
    }
    out
}

async fn fetch_entries_from_rail(
    rail: &BankRailConfigRow,
    from_date: &str,
    to_date: &str,
    webhook_secret: &str,
) -> Result<(Vec<Camt053Entry>, Value), String> {
    let cfg: Value = serde_json::from_str(&rail.config_json).unwrap_or_else(|_| json!({}));
    let client = build_pqc_http_client()?;

    match rail.rail_kind {
        BankRailKind::FinTs3Hbci => {
            if rail.endpoint.trim().is_empty() {
                return Err("FinTS 3.0 endpoint URL required".to_owned());
            }
            let auth = FinTsAuthSpec {
                bank_code: rail.bank_code.clone(),
                user_id: rail.user_id.clone(),
                pin: cfg.get("pin").and_then(Value::as_str).unwrap_or("").to_owned(),
                product_id: cfg
                    .get("product_id")
                    .and_then(Value::as_str)
                    .unwrap_or("STATERA-FINTS")
                    .to_owned(),
                dialog_id: "0".to_owned(),
                system_id: "0".to_owned(),
                tan_process: "4".to_owned(),
            };
            let b64_body = build_fints_hkcaz_request(
                &auth,
                &rail.iban,
                &rail.bic,
                &from_date.replace('-', ""),
                &to_date.replace('-', ""),
            );
            let resp = client
                .post(rail.endpoint.trim())
                .header("Content-Type", "text/plain")
                .body(b64_body)
                .send()
                .await
                .map_err(|e| format!("FinTS HTTP failed: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("FinTS HTTP {}", resp.status().as_u16()));
            }
            let text = resp.text().await.map_err(|e| format!("FinTS read: {e}"))?;
            let parsed = parse_fints_response(&text);
            let mut entries = Vec::new();
            for chunk in &parsed.binary_payloads {
                let s = String::from_utf8_lossy(chunk);
                if s.contains("<Ntry") || s.contains(":Ntry") {
                    entries.extend(parse_camt053_entries(&s));
                } else if s.contains(":61:") {
                    entries.extend(parse_mt940_entries(&s));
                }
            }
            Ok((
                entries,
                json!({
                    "rail": "fints_3_hbci",
                    "dialog_id": parsed.dialog_id,
                    "return_codes": parsed.return_codes,
                    "sca_required": parsed.sca_required,
                }),
            ))
        }
        BankRailKind::Ebics3 => {
            if rail.endpoint.trim().is_empty() {
                return Err("EBICS 3.0 endpoint URL required".to_owned());
            }
            let host_id = cfg
                .get("host_id")
                .and_then(Value::as_str)
                .unwrap_or(&rail.bank_code);
            let xml_req = build_ebics_btd_request(
                host_id,
                &rail.customer_id,
                &rail.user_id,
                "C53",
                from_date,
                to_date,
            );
            let resp = client
                .post(rail.endpoint.trim())
                .header("Content-Type", "text/xml; charset=UTF-8")
                .body(xml_req)
                .send()
                .await
                .map_err(|e| format!("EBICS HTTP failed: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("EBICS HTTP {}", resp.status().as_u16()));
            }
            let text = resp.text().await.map_err(|e| format!("EBICS read: {e}"))?;
            let ebics = parse_ebics_response(&text);
            let payload_str = String::from_utf8_lossy(&ebics.order_data);
            let entries = if payload_str.contains("<Ntry") || payload_str.contains(":Ntry") {
                parse_camt053_entries(&payload_str)
            } else if payload_str.contains(":61:") {
                parse_mt940_entries(&payload_str)
            } else {
                Vec::new()
            };
            Ok((
                entries,
                json!({
                    "rail": "ebics_3",
                    "technical_return_code": ebics.technical_return_code,
                    "business_return_code": ebics.business_return_code,
                    "transaction_id": ebics.transaction_id,
                }),
            ))
        }
        BankRailKind::Psd2OpenBanking => {
            if rail.endpoint.trim().is_empty() {
                return Err("PSD2 AIS endpoint URL required".to_owned());
            }
            let token = cfg
                .get("access_token")
                .and_then(Value::as_str)
                .unwrap_or("");
            let mut req_b = client.get(rail.endpoint.trim());
            if !token.is_empty() {
                req_b = req_b.bearer_auth(token);
            }
            let resp = req_b
                .send()
                .await
                .map_err(|e| format!("PSD2 AIS HTTP failed: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("PSD2 AIS HTTP {}", resp.status().as_u16()));
            }
            let val: Value = resp.json().await.map_err(|e| format!("PSD2 JSON: {e}"))?;
            let entries = parse_psd2_json_entries(&val);
            Ok((entries, json!({ "rail": "psd2_open_banking" })))
        }
        BankRailKind::AqBankingBridge => {
            let base = if rail.endpoint.trim().is_empty() {
                std::env::var("STATERA_AQBANKING_BRIDGE_URL").map_err(|_| "Ring-3 AqBanking/Hibiscus bridge URL required".to_owned())?
            } else {
                rail.endpoint.trim().to_owned()
            };
            let prod = cfg.get("product_id").and_then(Value::as_str).unwrap_or("STATERA-FINTS");
            let envelope = json!({
                "protocol": "statera.thread/1", "action": "fetch_transactions",
                "bank_code": rail.bank_code, "iban": rail.iban, "bic": rail.bic,
                "user_id": rail.user_id, "customer_id": rail.customer_id,
                "product_id": prod, "from_date": from_date, "to_date": to_date,
            });
            let raw = serde_json::to_vec(&envelope).map_err(|e| e.to_string())?;
            let sig = compute_hmac_sha256_hex(webhook_secret.as_bytes(), &raw);
            let resp = client.post(base.trim()).header("Content-Type", "application/json").header("X-Statera-Signature", sig).body(raw).send().await
                .map_err(|e| format!("AqBanking/Hibiscus bridge unreachable: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("AqBanking/Hibiscus bridge HTTP {}", resp.status().as_u16()));
            }
            let val: Value = resp.json().await.map_err(|e| format!("bridge JSON: {e}"))?;
            let entries = if let Some(xml) = val.get("camt053_xml").and_then(Value::as_str) {
                parse_camt053_entries(xml)
            } else if let Some(mt) = val.get("mt940_text").and_then(Value::as_str) {
                parse_mt940_entries(mt)
            } else {
                parse_psd2_json_entries(&val)
            };
            Ok((entries, json!({
                "rail": "aqbanking_bridge",
                "bridge": val.get("bridge").cloned().unwrap_or_else(|| json!("aqbanking")),
                "sca_required": val.get("sca_required").and_then(Value::as_bool).unwrap_or(false),
                "sca_challenge": val.get("sca_challenge").cloned().unwrap_or(Value::Null),
            })))
        }
        BankRailKind::FileImport => Ok((
            Vec::new(),
            json!({ "rail": "file_import", "note": "use /api/v2/bank/import-camt or /api/v3/banking/import-mt940" }),
        )),
    }
}

pub async fn api_v3_list_bank_rails(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_bank_rail_configs(cid)) {
        Ok(rails) => (StatusCode::OK, Json(json!({ "ok": true, "rails": rails }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_upsert_bank_rail(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(body): Json<NewBankRailConfig>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_bank_rail_config(cid, &body)) {
        Ok(rail) => (StatusCode::OK, Json(json!({ "ok": true, "rail": rail }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct RailSyncBody {
    #[serde(default)]
    pub from_date: String,
    #[serde(default)]
    pub to_date: String,
}

pub async fn api_v3_sync_bank_rail(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(rail_id): AxumPath<u64>,
    Json(b): Json<RailSyncBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let rail = match st.pool.read(|db| db.get_bank_rail_config(cid, rail_id)) {
        Ok(Some(r)) => r,
        Ok(None) => return json_err(StatusCode::NOT_FOUND, "bank rail config not found"),
        Err(e) => return store_err_response(&e),
    };
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let from = if b.from_date.trim().is_empty() { &today } else { b.from_date.trim() };
    let to = if b.to_date.trim().is_empty() { &today } else { b.to_date.trim() };
    let (entries, meta) = match fetch_entries_from_rail(&rail, from, to, &st.webhook_secret).await {
        Ok(pair) => pair,
        Err(msg) => return json_err(StatusCode::BAD_GATEWAY, msg),
    };
    let period = current_period_id();
    match st.pool.write(|db| {
        let rep = db.import_bank_entries(cid, period, &rail.iban, entries)?;
        db.mark_bank_rail_synced(cid, rail.id)?;
        Ok(rep)
    }) {
        Ok(rep) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "meta": meta, "report": rep })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct Mt940ImportBody {
    #[serde(default = "default_iban")]
    pub bank_account: String,
    pub mt940_text: String,
}

fn default_iban() -> String {
    "DE89370400440532013000".to_owned()
}

pub async fn api_v3_import_mt940(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<Mt940ImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let period = current_period_id();
    let entries = parse_mt940_entries(&b.mt940_text);
    match st
        .pool
        .write(|db| db.import_bank_entries(cid, period, &b.bank_account, entries))
    {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct EricBridgeBody {
    pub datenart: String,
    pub xml_payload: String,
    #[serde(default)]
    pub test_mode: bool,
    #[serde(default)]
    pub sidecar_url: Option<String>,
}

async fn call_eric_sidecar(
    st: &AppState,
    action: &str,
    body: &EricBridgeBody,
) -> Result<Value, (StatusCode, String)> {
    let base = body
        .sidecar_url
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| std::env::var("STATERA_ERIC_SIDECAR_URL").ok())
        .ok_or_else(|| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Ring-3 ERiC sidecar not configured (set STATERA_ERIC_SIDECAR_URL or pass sidecar_url)".to_owned(),
            )
        })?;
    let envelope = json!({
        "protocol": "statera.thread/1",
        "action": action,
        "datenart": body.datenart,
        "test_mode": body.test_mode,
        "xml_payload": body.xml_payload,
    });
    let raw = serde_json::to_vec(&envelope).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let sig = compute_hmac_sha256_hex(st.webhook_secret.as_bytes(), &raw);
    let client = build_pqc_http_client().map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let url = format!("{}/eric/{action}", base.trim().trim_end_matches('/'));
    let resp = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("X-Statera-Signature", sig)
        .body(raw)
        .send()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("ERiC sidecar unreachable: {e}")))?;
    let status = resp.status();
    let val: Value = resp
        .json()
        .await
        .unwrap_or_else(|_| json!({ "ok": status.is_success() }));
    if !status.is_success() {
        return Err((StatusCode::BAD_GATEWAY, format!("ERiC sidecar HTTP {}: {val}", status.as_u16())));
    }
    Ok(val)
}

pub async fn api_v3_eric_validate(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<EricBridgeBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    match call_eric_sidecar(&st, "validate", &b).await {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "eric": res }))).into_response(),
        Err((code, msg)) => json_err(code, msg),
    }
}

pub async fn api_v3_eric_transmit(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<EricBridgeBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    match call_eric_sidecar(&st, "transmit", &b).await {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "eric": res }))).into_response(),
        Err((code, msg)) => json_err(code, msg),
    }
}

#[derive(Debug, Deserialize)]
pub struct BridgeSepaDispatchBody {
    pub msg_id: String,
    pub creditor_iban: String,
    pub amount_minor: u64,
    pub pain001_xml: String,
    #[serde(default)]
    pub stepup_token: Option<String>,
}

/// Forward a Passkey-approved SEPA `pain.001` batch to a Ring-3 AqBanking/Hibiscus bridge.
pub async fn api_v3_dispatch_sepa_via_bridge(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(rail_id): AxumPath<u64>, Json(b): Json<BridgeSepaDispatchBody>,
) -> impl IntoResponse {
    let cid = session.active_company_id;
    let payload_hash = crate::v2_api::commerce_bank::sepa_batch_payload_hash(cid, &b.msg_id, &b.creditor_iban, b.amount_minor);
    let stepup = b.stepup_token.as_deref().is_some_and(|tok| !tok.trim().is_empty() && st.pool.write(|db| db.consume_stepup_token(tok, &session.user_email, "approve_sepa", &payload_hash)).unwrap_or(false));
    if let Err(resp) = enforce_cedar(&session, Action::ApproveSepaBatch, stepup) { return resp; }
    let rail = match st.pool.read(|db| db.get_bank_rail_config(cid, rail_id)) {
        Ok(Some(r)) => r,
        Ok(None) => return json_err(StatusCode::NOT_FOUND, "bank rail config not found"),
        Err(e) => return store_err_response(&e),
    };
    if rail.rail_kind != BankRailKind::AqBankingBridge || rail.endpoint.trim().is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "SEPA bridge dispatch requires an aqbanking_bridge rail with endpoint");
    }
    let env = json!({ "protocol": "statera.thread/1", "action": "sepa_transfer", "iban": rail.iban, "bic": rail.bic, "msg_id": b.msg_id, "pain001_xml": b.pain001_xml });
    let Ok(raw) = serde_json::to_vec(&env) else { return json_err(StatusCode::INTERNAL_SERVER_ERROR, "serialize failed"); };
    let sig = compute_hmac_sha256_hex(st.webhook_secret.as_bytes(), &raw);
    let Ok(client) = build_pqc_http_client() else { return json_err(StatusCode::INTERNAL_SERVER_ERROR, "HTTP client failed"); };
    match client.post(rail.endpoint.trim()).header("Content-Type", "application/json").header("X-Statera-Signature", sig).body(raw).send().await {
        Ok(resp) if resp.status().is_success() => (StatusCode::OK, Json(json!({ "ok": true, "bridge": resp.json::<Value>().await.unwrap_or_else(|_| json!({ "ok": true })) }))).into_response(),
        Ok(resp) => json_err(StatusCode::BAD_GATEWAY, format!("SEPA bridge HTTP {}", resp.status().as_u16())),
        Err(e) => json_err(StatusCode::BAD_GATEWAY, format!("SEPA bridge unreachable: {e}")),
    }
}

pub fn attach_banking_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/banking/rails", get(api_v3_list_bank_rails).post(api_v3_upsert_bank_rail))
        .route("/api/v3/banking/rails/{id}/sync", post(api_v3_sync_bank_rail))
        .route("/api/v3/banking/rails/{id}/sepa-dispatch", post(api_v3_dispatch_sepa_via_bridge))
        .route("/api/v3/banking/import-mt940", post(api_v3_import_mt940))
        .route("/api/v3/elster/eric/validate", post(api_v3_eric_validate))
        .route("/api/v3/elster/eric/transmit", post(api_v3_eric_transmit))
}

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
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role, SepaBatchOutcome};
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::banking_rails::{
    BankRailConfigRow, BankRailKind, FinTsAuthSpec, NewBankRailConfig, build_ebics_btd_request,
    build_fints_hkcaz_request, parse_ebics_response, parse_fints_response, parse_mt940_entries,
};
use statera_store::german::{Camt053Entry, parse_camt053_entries};
use statera_store::slice2::current_period_id;

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

fn parse_psd2_amount_signed(amt_str: &str) -> Result<(u64, bool), String> {
    let trimmed = amt_str.trim();
    let is_neg = trimmed.starts_with('-');
    let abs_s = trimmed.trim_start_matches(['-', '+']);
    if abs_s.is_empty() || !abs_s.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
        || abs_s.bytes().filter(|&b| b == b'.' || b == b',').count() > 1
    {
        return Err(format!("malformed PSD2 amount '{amt_str}'"));
    }
    let clean = abs_s.replace(',', ".");
    let minor = if let Some((w, f)) = clean.split_once('.') {
        if w.is_empty() || f.len() > 2 {
            return Err(format!("malformed PSD2 decimal amount '{amt_str}'"));
        }
        let wu: u64 = w.parse().map_err(|_| format!("invalid PSD2 whole amount '{amt_str}'"))?;
        let fu: u64 = match f.len() { 0 => 0, 1 => f.parse::<u64>().map_err(|_| format!("invalid PSD2 frac '{amt_str}'"))? * 10, _ => f.parse().map_err(|_| format!("invalid PSD2 frac '{amt_str}'"))? };
        wu.checked_mul(100).and_then(|v| v.checked_add(fu)).ok_or_else(|| format!("PSD2 amount overflow '{amt_str}'"))?
    } else {
        clean.parse::<u64>().map_err(|_| format!("invalid PSD2 amount '{amt_str}'"))?.checked_mul(100).ok_or_else(|| format!("PSD2 amount overflow '{amt_str}'"))?
    };
    Ok((minor, !is_neg))
}

fn parse_psd2_json_entries(body: &Value) -> Result<Vec<Camt053Entry>, String> {
    let arr = body.pointer("/transactions/booked").and_then(Value::as_array)
        .or_else(|| body.get("booked").and_then(Value::as_array))
        .ok_or_else(|| "PSD2 response missing transactions.booked array".to_owned())?;
    let mut out = Vec::new();
    for (idx, tx) in arr.iter().enumerate() {
        let ccy = tx.pointer("/transactionAmount/currency").and_then(Value::as_str).map_or("", str::trim);
        if !ccy.eq_ignore_ascii_case("EUR") {
            return Err(format!("PSD2 transaction #{idx} non-EUR or missing currency '{ccy}' rejected"));
        }
        let amt_str = tx.pointer("/transactionAmount/amount").and_then(Value::as_str)
            .ok_or_else(|| format!("PSD2 transaction #{idx} missing transactionAmount.amount"))?;
        let (minor, is_credit) = parse_psd2_amount_signed(amt_str)?;
        if minor == 0 { continue; }
        let booking_date = tx.get("bookingDate").or_else(|| tx.get("valueDate")).and_then(Value::as_str)
            .map_or_else(|| statera_store::slice9::berlin_today_and_hhmm().0, ToOwned::to_owned);
        let remit = tx.get("remittanceInformationUnstructured").and_then(Value::as_str).unwrap_or("").to_owned();
        let cpty = tx.get("debtorName").or_else(|| tx.get("creditorName")).and_then(Value::as_str).unwrap_or("");
        let bank_tx_id = tx.get("transactionId").or_else(|| tx.get("entryReference")).and_then(Value::as_str)
            .map(str::trim).filter(|s| !s.is_empty()).map_or_else(|| {
                let sig = statera_pqc::sha3_256_hex(
                    format!("{booking_date}|{minor}|{is_credit}|{cpty}|{remit}").as_bytes(),
                );
                format!("psd2-h-{}", &sig[..24])
            }, ToOwned::to_owned);
        out.push(Camt053Entry { bank_tx_id, amount_minor: minor, is_credit, booking_date, remittance_info: remit });
    }
    Ok(out)
}

fn bank_egress_policy(mock_port: Option<u16>, endpoint: &str, is_bridge: bool) -> EgressPolicy {
    if is_bridge || mock_port.is_some_and(|p| reqwest::Url::parse(endpoint.trim()).is_ok_and(|u| u.host_str() == Some("127.0.0.1") && u.port() == Some(p))) {
        EgressPolicy::LoopbackOnly
    } else {
        EgressPolicy::PublicHttps
    }
}

async fn fetch_entries_from_rail(
    rail: &BankRailConfigRow, from_date: &str, to_date: &str, webhook_secret: &str,
    fiscal_mode: statera_store::slice9::FiscalMode, mock_bank_port: Option<u16>,
) -> Result<(Vec<Camt053Entry>, Value), String> {
    let cfg: Value = serde_json::from_str(&rail.config_json).unwrap_or_else(|_| json!({}));
    let timeout = std::time::Duration::from_secs(20);
    let bank_egress = bank_egress_policy(mock_bank_port, &rail.endpoint, false);

    match rail.rail_kind {
        BankRailKind::FinTs3Hbci => {
            if fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
                return Err("Live FinTS 3.0 / HBCI (HKIDN/HKSYN + HNVSK/HNVSD PIN/TAN) requires the local AqBanking/Hibiscus bridge (aqbanking_bridge) or PSD2/CAMT.053 import in production".to_owned());
            }
            if rail.endpoint.trim().is_empty() { return Err("FinTS 3.0 endpoint URL required".to_owned()); }
            let (client, _) = pqc_client_for_url(rail.endpoint.trim(), bank_egress, timeout).await?;
            let auth = FinTsAuthSpec {
                bank_code: rail.bank_code.clone(), user_id: rail.user_id.clone(),
                pin: cfg.get("pin").and_then(Value::as_str).unwrap_or("").to_owned(),
                product_id: cfg.get("product_id").and_then(Value::as_str).unwrap_or("STATERA-FINTS").to_owned(),
                dialog_id: "0".to_owned(), system_id: "0".to_owned(), tan_process: "4".to_owned(),
            };
            let b64_body = build_fints_hkcaz_request(&auth, &rail.iban, &rail.bic, &from_date.replace('-', ""), &to_date.replace('-', ""));
            let resp = client.post(rail.endpoint.trim()).header("Content-Type", "text/plain").body(b64_body).send().await.map_err(|e| format!("FinTS HTTP failed: {e}"))?;
            if !resp.status().is_success() { return Err(format!("FinTS HTTP {}", resp.status().as_u16())); }
            let text = crate::egress::read_response_text_capped(resp, 4 * 1024 * 1024, "FinTS").await?;
            let parsed = parse_fints_response(&text);
            if let Some(err_code) = parsed.return_codes.iter().find(|c| c.trim().starts_with('9')) { return Err(format!("FinTS bank returned error code {err_code}")); }
            let mut entries = Vec::new();
            for chunk in &parsed.binary_payloads {
                let s = String::from_utf8_lossy(chunk);
                if s.contains("<Ntry") || s.contains(":Ntry") { entries.extend(parse_camt053_entries(&s)?); }
                else if s.contains(":61:") { entries.extend(parse_mt940_entries(&s)?); }
            }
            Ok((entries, json!({ "rail": "fints_3_hbci", "dialog_id": parsed.dialog_id, "return_codes": parsed.return_codes, "sca_required": parsed.sca_required })))
        }
        BankRailKind::Ebics3 => {
            if fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
                return Err("Live EBICS 3.0 (XML-DSig AuthSignature + encrypted 2-phase Transfer/Receipt) requires the local AqBanking/Hibiscus bridge (aqbanking_bridge) or PSD2/CAMT.053 import in production".to_owned());
            }
            if rail.endpoint.trim().is_empty() { return Err("EBICS 3.0 endpoint URL required".to_owned()); }
            let (client, _) = pqc_client_for_url(rail.endpoint.trim(), bank_egress, timeout).await?;
            let host_id = cfg.get("ebics_host_id").or_else(|| cfg.get("host_id")).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&rail.bank_code);
            let xml_req = build_ebics_btd_request(host_id, &rail.customer_id, &rail.user_id, "C53", from_date, to_date);
            let resp = client.post(rail.endpoint.trim()).header("Content-Type", "text/xml; charset=UTF-8").body(xml_req).send().await.map_err(|e| format!("EBICS HTTP failed: {e}"))?;
            if !resp.status().is_success() { return Err(format!("EBICS HTTP {}", resp.status().as_u16())); }
            let text = crate::egress::read_response_text_capped(resp, 4 * 1024 * 1024, "EBICS").await?;
            let ebics = parse_ebics_response(&text)?;
            let tech_rc = ebics.technical_return_code.trim();
            if !tech_rc.is_empty() && tech_rc != "000000" { return Err(format!("EBICS technical error return code {tech_rc}")); }
            let biz_rc = ebics.business_return_code.trim();
            if !biz_rc.is_empty() && biz_rc != "000000" { return Err(format!("EBICS business error return code {biz_rc}")); }
            let payload_str = String::from_utf8_lossy(&ebics.order_data);
            let entries = if payload_str.contains("<Ntry") || payload_str.contains(":Ntry") { parse_camt053_entries(&payload_str)? }
                else if payload_str.contains(":61:") { parse_mt940_entries(&payload_str)? } else { Vec::new() };
            Ok((entries, json!({ "rail": "ebics_3", "technical_return_code": ebics.technical_return_code, "business_return_code": ebics.business_return_code, "transaction_id": ebics.transaction_id })))
        }
        BankRailKind::Psd2OpenBanking => {
            if rail.endpoint.trim().is_empty() { return Err("PSD2 AIS endpoint URL required".to_owned()); }
            let (client, _) = pqc_client_for_url(rail.endpoint.trim(), bank_egress, timeout).await?;
            let token = cfg.get("access_token").and_then(Value::as_str).unwrap_or("");
            let mut req_b = client.get(rail.endpoint.trim());
            if !token.is_empty() { req_b = req_b.bearer_auth(token); }
            let resp = req_b.send().await.map_err(|e| format!("PSD2 AIS HTTP failed: {e}"))?;
            if !resp.status().is_success() { return Err(format!("PSD2 AIS HTTP {}", resp.status().as_u16())); }
            let val: Value = crate::egress::read_response_json_capped(resp, 4 * 1024 * 1024, "PSD2").await?;
            Ok((parse_psd2_json_entries(&val)?, json!({ "rail": "psd2_open_banking" })))
        }
        BankRailKind::AqBankingBridge => {
            // In DeProd, NEVER accept caller-supplied rail.endpoint (prevents SSRF + webhook_secret HMAC signing oracle).
            let base = if fiscal_mode == statera_store::slice9::FiscalMode::DeProd || rail.endpoint.trim().is_empty() {
                std::env::var("STATERA_AQBANKING_BRIDGE_URL")
                    .map_err(|_| "Local AqBanking/Hibiscus bridge URL (STATERA_AQBANKING_BRIDGE_URL) required".to_owned())?
            } else {
                rail.endpoint.trim().to_owned()
            };
            let (client, _) = pqc_client_for_url(base.trim(), EgressPolicy::LoopbackOnly, timeout).await?;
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
            if !resp.status().is_success() { return Err(format!("AqBanking/Hibiscus bridge HTTP {}", resp.status().as_u16())); }
            let val: Value = crate::egress::read_response_json_capped(resp, 4 * 1024 * 1024, "AqBanking bridge").await?;
            let entries = if let Some(xml) = val.get("camt053_xml").and_then(Value::as_str) { parse_camt053_entries(xml)? }
                else if let Some(mt) = val.get("mt940_text").and_then(Value::as_str) { parse_mt940_entries(mt)? }
                else { parse_psd2_json_entries(&val)? };
            Ok((entries, json!({
                "rail": "aqbanking_bridge", "bridge": val.get("bridge").cloned().unwrap_or_else(|| json!("aqbanking")),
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

pub async fn api_v3_list_bank_rails(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "banking rails") { return resp; }
    match st.pool.read(|db| db.list_bank_rail_configs(session.active_company_id)) {
        Ok(rails) => (StatusCode::OK, Json(json!({ "ok": true, "rails": rails }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_upsert_bank_rail(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(body): Json<NewBankRailConfig>) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may configure banking rails");
    }
    let rk = body.rail_kind.trim().to_ascii_lowercase();
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd && matches!(rk.as_str(), "fints_3_hbci" | "ebics_3") {
        return json_err(
            StatusCode::BAD_REQUEST,
            format!("Direct '{rk}' banking rail is disabled in de_prod; use 'aqbanking_bridge', 'psd2_open_banking', or CAMT.053/MT940 file import"),
        );
    }
    let ep = body.endpoint.trim();
    if !ep.is_empty() {
        let policy = bank_egress_policy(st.mock_bank_loopback_port, ep, body.rail_kind.trim().eq_ignore_ascii_case("aqbanking_bridge"));
        if let Err(msg) = crate::egress::validate_egress_url(ep, policy) {
            return json_err(StatusCode::BAD_REQUEST, format!("Invalid bank rail endpoint: {msg}"));
        }
    }
    match st.pool.write(|db| db.upsert_bank_rail_config(session.active_company_id, &body)) {
        Ok(rail) => (StatusCode::OK, Json(json!({ "ok": true, "rail": rail }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct RailSyncBody {
    #[serde(default)] pub from_date: String,
    #[serde(default)] pub to_date: String,
}

pub async fn api_v3_sync_bank_rail(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(rail_id): AxumPath<u64>, Json(b): Json<RailSyncBody>,
) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may trigger live bank rail sync");
    }
    let cid = session.active_company_id;
    let rail = match st.pool.read(|db| db.get_bank_rail_config(cid, rail_id)) {
        Ok(Some(r)) => r,
        Ok(None) => return json_err(StatusCode::NOT_FOUND, "bank rail config not found"),
        Err(e) => return store_err_response(&e),
    };
    let today = statera_store::slice9::berlin_today_and_hhmm().0;
    let from = if b.from_date.trim().is_empty() { &today } else { b.from_date.trim() };
    let to = if b.to_date.trim().is_empty() { &today } else { b.to_date.trim() };
    let (entries, meta) = match fetch_entries_from_rail(&rail, from, to, &st.webhook_secret, st.fiscal_mode, st.mock_bank_loopback_port).await {
        Ok(pair) => pair,
        Err(msg) => return json_err(StatusCode::BAD_GATEWAY, msg),
    };
    match st.pool.write(|db| {
        let rep = db.import_bank_entries(cid, current_period_id(), &rail.iban, entries)?;
        db.mark_bank_rail_synced(cid, rail.id)?;
        Ok(rep)
    }) {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "meta": meta, "report": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct Mt940ImportBody { #[serde(default)] pub bank_account: String, pub mt940_text: String }

pub async fn api_v3_import_mt940(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<Mt940ImportBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "MT940 bank statement import") { return resp; }
    let cid = session.active_company_id;
    let period = current_period_id();
    let entries = match parse_mt940_entries(&b.mt940_text) {
        Ok(e) => e,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    match st.pool.write(|db| {
        let acct = if b.bank_account.trim().is_empty() {
            let iban = db.get_company(cid)?.iban;
            if iban.trim().is_empty() {
                return Err(statera_store::db::StoreError::Integrity(
                    "bank_account IBAN required for MT940 import".to_owned(),
                ));
            }
            iban
        } else {
            b.bank_account.trim().to_owned()
        };
        db.import_bank_entries(cid, period, &acct, entries)
    }) {
        Ok(rep) => (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct EricBridgeBody {
    #[serde(default)] pub filing_id: Option<u64>,
    #[serde(default)] pub datenart: String,
    #[serde(default)] pub xml_payload: String,
    #[serde(default)] pub test_mode: bool,
    #[serde(default)] pub explicit_confirm: bool,
    #[serde(default)] pub stepup_token: String,
}

async fn call_eric_sidecar(st: &AppState, action: &str, body: &EricBridgeBody) -> Result<Value, (StatusCode, String)> {
    // Never accept caller-supplied sidecar_url (prevents SSRF + webhook_secret HMAC signing oracle).
    let base = st.eric_sidecar_url.as_deref().map(String::as_str).filter(|s| !s.trim().is_empty()).ok_or_else(|| {
        (StatusCode::SERVICE_UNAVAILABLE, "Local ERiC sidecar not configured (set STATERA_ERIC_SIDECAR_URL on server)".to_owned())
    })?;
    let url = format!("{}/eric/{action}", base.trim().trim_end_matches('/'));
    let (client, _) = crate::egress::pqc_client_for_url(&url, crate::egress::EgressPolicy::LoopbackOnly, std::time::Duration::from_secs(20))
        .await.map_err(|e| (StatusCode::FORBIDDEN, format!("ERiC sidecar egress blocked: {e}")))?;
    let envelope = json!({
        "protocol": "statera.thread/1", "action": action,
        "datenart": body.datenart, "test_mode": body.test_mode, "xml_payload": body.xml_payload,
    });
    let raw = serde_json::to_vec(&envelope).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let sig = compute_hmac_sha256_hex(st.webhook_secret.as_bytes(), &raw);
    let resp = client.post(&url).header("Content-Type", "application/json").header("X-Statera-Signature", sig).body(raw).send()
        .await.map_err(|e| (StatusCode::BAD_GATEWAY, format!("ERiC sidecar unreachable: {e}")))?;
    let status = resp.status();
    let val: Value = crate::egress::read_response_json_capped(resp, 4 * 1024 * 1024, "ERiC sidecar").await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("ERiC sidecar HTTP {}: {e}", status.as_u16())))?;
    if !status.is_success() {
        return Err((StatusCode::BAD_GATEWAY, format!("ERiC sidecar HTTP {}: {val}", status.as_u16())));
    }
    Ok(val)
}

pub async fn api_v3_eric_validate(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<EricBridgeBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "ELSTER ERiC validation") { return resp; }
    match call_eric_sidecar(&st, "validate", &b).await {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "eric": res }))).into_response(),
        Err((code, msg)) => json_err(code, msg),
    }
}

pub async fn api_v3_eric_transmit(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<EricBridgeBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "ELSTER ERiC transmission") { return resp; }
    let Some(filing_id) = b.filing_id else {
        return json_err(StatusCode::BAD_REQUEST, "ELSTER transmission requires a staged filing_id prepared via /api/v3/tax/filings/prepare");
    };
    let cid = session.active_company_id;
    let ph = statera_pqc::sha3_256_hex(format!("elster_submit|{cid}|{filing_id}").as_bytes());
    let is_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    let (kind, staged_xml) = match st.pool.write(|db| {
        if !statera_core::german_tax::elster_can_transmit(true, b.explicit_confirm, db.verify_company(cid)?.ok) {
            return Err(statera_store::db::StoreError::Conflict("Blocked by ELSTER 2-step submission gate: explicit_confirm=true and verified balanced ledger required".to_owned()));
        }
        if !db.consume_stepup_token_strict(&b.stepup_token, &session.user_email, "elster_submit", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden("Valid step-up verification token required for ELSTER ERiC transmission".to_owned()));
        }
        let preview = db.get_tax_filing_by_id(cid, filing_id)?;
        if is_prod && matches!(preview.filing_kind.as_str(), "euer" | "ebilanz") {
            return Err(statera_store::db::StoreError::Conflict(format!("'{}' generates an internal preview summary — export to DATEV/Steuerberater rather than live ERiC", preview.filing_kind)));
        }
        db.claim_tax_filing_for_submission(cid, filing_id)
    }) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    if !b.datenart.trim().is_empty() && !b.datenart.trim().eq_ignore_ascii_case(&kind) {
        if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, filing_id, "awaiting_confirm")) { eprintln!("[statera][eric] reset claim failed: {re}"); }
        return json_err(StatusCode::BAD_REQUEST, format!("datenart '{}' does not match staged filing kind '{kind}'", b.datenart.trim()));
    }
    let bridge_req = EricBridgeBody {
        filing_id: Some(filing_id), datenart: kind, xml_payload: staged_xml,
        test_mode: !is_prod, explicit_confirm: true, stepup_token: String::new(),
    };
    let val = match call_eric_sidecar(&st, "transmit", &bridge_req).await {
        Ok(v) => v,
        Err((code, msg)) => {
            let next_st = if matches!(code, StatusCode::SERVICE_UNAVAILABLE | StatusCode::FORBIDDEN) { "awaiting_confirm" } else { "submission_uncertain" };
            if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, filing_id, next_st)) { eprintln!("[statera][eric] claim status update failed: {re}"); }
            return json_err(code, msg);
        }
    };
    let Some(ticket) = val.get("transfer_ticket").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
        if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, filing_id, "submission_uncertain")) { eprintln!("[statera][eric] claim status update failed: {re}"); }
        return json_err(StatusCode::BAD_GATEWAY, "ERiC sidecar returned 200 without transfer_ticket — flagged submission_uncertain");
    };
    match st.pool.write(|db| db.mark_tax_filing_submitted(cid, filing_id, "eric_sidecar", ticket)) {
        Ok(filing) => (StatusCode::OK, Json(json!({ "ok": true, "filing": filing, "eric": val }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct BridgeSepaDispatchBody {
    pub msg_id: String, pub creditor_iban: String, pub amount_minor: u64, pub pain001_xml: String,
    #[serde(default)] pub recipient_name: String, #[serde(default)] pub purpose: String,
    #[serde(default)] pub vop_status: Option<String>, #[serde(default)] pub allow_close_match_override: bool, #[serde(default)] pub stepup_token: Option<String>,
}

fn xml_local_inner<'a>(xml: &'a str, local: &str) -> Option<&'a str> {
    let mut scan = xml;
    while let Some(lt) = scan.find('<') {
        let rest = &scan[lt + 1..];
        let gt = rest.find('>')?;
        let hdr = rest[..gt].trim();
        let tok = hdr.split_whitespace().next().unwrap_or("");
        if !hdr.starts_with('/') && !hdr.ends_with('/') && tok.rsplit_once(':').map_or(tok, |(_, l)| l) == local {
            let body = &rest[gt + 1..];
            if let Some(end) = body.find(&format!("</{tok}>")) { let v = body[..end].trim(); return (!v.is_empty()).then_some(v); }
        }
        scan = &rest[gt + 1..];
    }
    None
}

/// Forward a Passkey-approved SEPA `pain.001` batch to a Ring-3 AqBanking/Hibiscus bridge.
pub async fn api_v3_dispatch_sepa_via_bridge(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(rail_id): AxumPath<u64>, Json(b): Json<BridgeSepaDispatchBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() { return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may dispatch SEPA batches via local banking bridge"); }
    let (msg_id, cred_iban) = (b.msg_id.trim(), b.creditor_iban.trim().to_ascii_uppercase());
    if b.pain001_xml.trim().is_empty() || msg_id.is_empty() || cred_iban.is_empty() || b.amount_minor == 0 || msg_id.contains('|') || cred_iban.contains('|') { return json_err(StatusCode::BAD_REQUEST, "valid msg_id, creditor_iban, positive amount_minor, and pain001_xml required"); }
    let cid = session.active_company_id;
    let rail = match st.pool.read(|db| db.get_bank_rail_config(cid, rail_id)) {
        Ok(Some(r)) => r, Ok(None) => return json_err(StatusCode::NOT_FOUND, "bank rail config not found"), Err(e) => return store_err_response(&e),
    };
    if rail.rail_kind != BankRailKind::AqBankingBridge { return json_err(StatusCode::BAD_REQUEST, "SEPA bridge dispatch requires an aqbanking_bridge rail"); }
    let vop = statera_store::german::VopStatus::parse(b.vop_status.as_deref().unwrap_or("unchecked"));
    if let Err(e) = statera_store::german::validate_sepa_pain001_dispatch_xml_bound(&b.pain001_xml, &rail.iban, &cred_iban, b.amount_minor, vop, b.allow_close_match_override, Some(msg_id)) { return store_err_response(&e); }
    let xml_hash = statera_pqc::sha3_256_hex(b.pain001_xml.as_bytes());
    let payload_hash = statera_pqc::sha3_256_hex(format!("sepa-bridge|{cid}|{msg_id}|{cred_iban}|{}|{vop:?}|{}|{xml_hash}", b.amount_minor, b.allow_close_match_override).as_bytes());
    let stepup = match b.stepup_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tok) => match st.pool.write(|db| db.consume_stepup_token_strict(tok, &session.user_email, "approve_sepa", &payload_hash)) { Ok(v) => v, Err(e) => return store_err_response(&e) },
        None => false,
    };
    if let Err(resp) = enforce_cedar(&session, Action::ApproveSepaBatch, stepup) { return resp; }
    let base = if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd || rail.endpoint.trim().is_empty() {
        match std::env::var("STATERA_AQBANKING_BRIDGE_URL") { Ok(u) if !u.trim().is_empty() => u.trim().to_owned(), _ => return json_err(StatusCode::SERVICE_UNAVAILABLE, "STATERA_AQBANKING_BRIDGE_URL required for DeProd SEPA bridge dispatch") }
    } else { rail.endpoint.trim().to_owned() };
    let xml_recip = xml_local_inner(&b.pain001_xml, "Cdtr").and_then(|s| xml_local_inner(s, "Nm"));
    let recipient_opt = if b.recipient_name.trim().is_empty() { xml_recip.map(str::to_owned) } else { Some(b.recipient_name.trim().to_owned()) };
    let recipient_name = recipient_opt.clone().unwrap_or_else(|| "Bridge Beneficiary".to_owned());
    let purpose = if b.purpose.trim().is_empty() { xml_local_inner(&b.pain001_xml, "Ustrd").map_or_else(|| format!("SEPA bridge dispatch {msg_id}"), str::to_owned) } else { b.purpose.trim().to_owned() };
    // Enforce evaluate_sepa_batch + period lock + audit chain BEFORE touching the bridge.
    let batch_id = match st.pool.write(|db| {
        let comp = db.get_company(cid)?;
        let batch = db.persist_sepa_batch_xml(
            cid, current_period_id(),
            &statera_store::slice8::SepaBatchRequest {
                msg_id: msg_id.to_owned(), execution_date: statera_store::slice9::berlin_today_and_hhmm().0,
                debtor_name: comp.name, debtor_iban: rail.iban.clone(), creditor_name: recipient_name.clone(),
                creditor_iban: cred_iban.clone(), amount_minor: b.amount_minor,
                remittance_info: purpose.clone(), threshold_minor: 500_000, passkey_cosigned: stepup,
            },
            &b.pain001_xml, "bank.sepa.bridge_dispatch",
        )?;
        Ok((batch.id, batch.outcome))
    }) {
        Ok((id, SepaBatchOutcome::Admitted)) => id,
        Ok((id, outcome)) => return (StatusCode::CONFLICT, Json(json!({ "ok": false, "batch_id": id, "outcome": outcome, "error": format!("SEPA bridge dispatch blocked by dual-control / period lock ({outcome:?})") }))).into_response(),
        Err(e) => return store_err_response(&e),
    };
    let mut env = json!({
        "protocol": "statera.thread/1", "action": "sepa_transfer", "dry_run": false,
        "batch_id": batch_id, "iban": rail.iban, "from_iban": rail.iban, "bic": rail.bic,
        "msg_id": msg_id, "to_iban": cred_iban, "creditor_iban": cred_iban,
        "amount_minor": b.amount_minor, "purpose": purpose, "pain001_xml": b.pain001_xml,
    });
    if let Some(rn) = recipient_opt && let Some(obj) = env.as_object_mut() {
        obj.insert("recipient_name".to_owned(), json!(rn));
    }
    let Ok(raw) = serde_json::to_vec(&env) else { return json_err(StatusCode::INTERNAL_SERVER_ERROR, "serialize failed"); };
    let sig = compute_hmac_sha256_hex(st.webhook_secret.as_bytes(), &raw);
    let client = match pqc_client_for_url(&base, EgressPolicy::LoopbackOnly, std::time::Duration::from_secs(20)).await {
        Ok((c, _)) => c, Err(e) => return json_err(StatusCode::FORBIDDEN, format!("SEPA bridge egress blocked: {e}")),
    };
    match client.post(&base).header("Content-Type", "application/json").header("X-Statera-Signature", sig).body(raw).send().await {
        Ok(resp) if resp.status().is_success() => match crate::egress::read_response_json_capped::<Value>(resp, 1024 * 1024, "SEPA bridge").await {
            Ok(parsed) => (StatusCode::OK, Json(json!({ "ok": true, "batch_id": batch_id, "bridge": parsed }))).into_response(),
            Err(e) => json_err(StatusCode::BAD_GATEWAY, format!("SEPA bridge response error: {e}")),
        },
        Ok(resp) if resp.status() == StatusCode::NOT_IMPLEMENTED => (StatusCode::NOT_IMPLEMENTED, Json(json!({ "ok": false, "batch_id": batch_id, "error": "AqBanking bridge does not automate live pain.001 transmission; batch was admitted & sealed — export pain.001 XML for manual bank/Hibiscus upload." }))).into_response(),
        Ok(resp) => json_err(StatusCode::BAD_GATEWAY, format!("SEPA bridge HTTP {}", resp.status().as_u16())),
        Err(e) => json_err(StatusCode::BAD_GATEWAY, format!("SEPA bridge unreachable: {e}")),
    }
}

pub fn attach_banking_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router.route("/api/v3/banking/rails", get(api_v3_list_bank_rails).post(api_v3_upsert_bank_rail))
        .route("/api/v3/banking/rails/{id}/sync", post(api_v3_sync_bank_rail))
        .route("/api/v3/banking/rails/{id}/sepa-dispatch", post(api_v3_dispatch_sepa_via_bridge))
        .route("/api/v3/banking/import-mt940", post(api_v3_import_mt940))
        .route("/api/v3/elster/eric/validate", post(api_v3_eric_validate))
        .route("/api/v3/elster/eric/transmit", post(api_v3_eric_transmit))
}

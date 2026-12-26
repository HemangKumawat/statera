//! 1-Click Fiskaly Cloud TSE v2 Auto-Provisioning (`POST /api/v3/pos/registers/fiskaly/auto-provision`).
//!
//! Owners enter ONLY their Fiskaly API Key + API Secret (plus optional register code/venue).
//! Statera authenticates against Fiskaly `KassenSichV` v2, reuses an existing `INITIALIZED` TSS
//! (or provisions + initializes a new `UUIDv4` TSS), reuses or creates a POS client, and saves
//! the ready-to-sign fiscal register automatically.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_store::slice9::FiscalMode;
use statera_store::tse::NewFiscalRegister;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, json_err, store_err_response};

const DEFAULT_FISKALY_ENDPOINT: &str = "https://kassensichv-middleware.fiskaly.com";

#[derive(Debug, Deserialize)]
pub struct FiskalyAutoProvisionBody {
    #[serde(default)]
    pub register_code: String,
    #[serde(default)]
    pub venue_name: String,
    pub api_key: String,
    pub api_secret: String,
    #[serde(default)]
    pub endpoint: String,
}

fn new_uuid_v4() -> Result<String, String> {
    let hex_str = statera_pqc::random_token_hex(16).map_err(|e| format!("CSPRNG failed: {e}"))?;
    let mut b = hex::decode(hex_str).map_err(|e| format!("UUID hex decode failed: {e}"))?;
    if b.len() != 16 {
        return Err("UUID entropy length mismatch".to_owned());
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    ))
}

async fn fiskaly_discover_or_create_tss(
    client: &reqwest::Client,
    base: &str,
    bearer: &str,
) -> Result<(String, bool, Option<String>, Option<String>), String> {
    let list_url = format!("{base}/api/v2/tss?states=INITIALIZED");
    let list_resp = client.get(&list_url).bearer_auth(bearer).send().await
        .map_err(|e| format!("Fiskaly TSS list failed: {e}"))?;
    if list_resp.status().is_success() {
        let j: Value = crate::egress::read_response_json_capped(list_resp, 512 * 1024, "fiskaly tss list").await?;
        if let Some(id) = j.get("data").and_then(Value::as_array)
            .and_then(|arr| arr.iter().find_map(|item| {
                let st = item.get("state").and_then(Value::as_str).unwrap_or("");
                (st == "INITIALIZED").then(|| item.get("_id").and_then(Value::as_str)).flatten()
            }))
        {
            return Ok((id.to_owned(), false, None, None));
        }
    }
    let tss_id = new_uuid_v4()?;
    let tss_url = format!("{base}/api/v2/tss/{tss_id}");
    let create_resp = client.put(&tss_url).bearer_auth(bearer).json(&json!({})).send().await
        .map_err(|e| format!("Fiskaly TSS creation failed: {e}"))?;
    if !create_resp.status().is_success() {
        return Err(format!("Fiskaly TSS creation rejected (HTTP {})", create_resp.status().as_u16()));
    }
    let created: Value = crate::egress::read_response_json_capped(create_resp, 256 * 1024, "fiskaly tss create").await?;
    let admin_puk = created.get("admin_puk").and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let patch_uninit = client.patch(&tss_url).bearer_auth(bearer)
        .json(&json!({ "state": "UNINITIALIZED" })).send().await
        .map_err(|e| format!("Fiskaly TSS state UNINITIALIZED failed: {e}"))?;
    if !patch_uninit.status().is_success() {
        return Err(format!("Fiskaly TSS UNINITIALIZED rejected (HTTP {})", patch_uninit.status().as_u16()));
    }
    let admin_pin = statera_pqc::random_token_hex(8)
        .map_err(|e| format!("CSPRNG failed generating Fiskaly admin PIN: {e}"))?;
    if !admin_puk.is_empty() {
        let _ = client.patch(format!("{tss_url}/admin")).bearer_auth(bearer)
            .json(&json!({ "admin_puk": admin_puk, "new_admin_pin": admin_pin })).send().await;
    }
    let _ = client.post(format!("{tss_url}/admin/auth")).bearer_auth(bearer)
        .json(&json!({ "admin_pin": admin_pin })).send().await;
    let patch_init = client.patch(&tss_url).bearer_auth(bearer)
        .json(&json!({ "state": "INITIALIZED" })).send().await
        .map_err(|e| format!("Fiskaly TSS initialization failed: {e}"))?;
    if !patch_init.status().is_success() {
        return Err(format!("Fiskaly TSS initialization rejected (HTTP {})", patch_init.status().as_u16()));
    }
    let puk_opt = (!admin_puk.is_empty()).then_some(admin_puk);
    Ok((tss_id, true, Some(admin_pin), puk_opt))
}

async fn fiskaly_discover_or_create_client(
    client: &reqwest::Client,
    base: &str,
    bearer: &str,
    tss_id: &str,
    serial_number: &str,
) -> Result<(String, bool), String> {
    let list_url = format!("{base}/api/v2/tss/{tss_id}/client");
    let list_resp = client.get(&list_url).bearer_auth(bearer).send().await
        .map_err(|e| format!("Fiskaly client list failed: {e}"))?;
    if list_resp.status().is_success() {
        let j: Value = crate::egress::read_response_json_capped(list_resp, 256 * 1024, "fiskaly client list").await?;
        if let Some(id) = j.get("data").and_then(Value::as_array)
            .and_then(|arr| arr.iter().find_map(|item| {
                let st = item.get("state").and_then(Value::as_str).unwrap_or("REGISTERED");
                (st == "REGISTERED").then(|| item.get("_id").and_then(Value::as_str)).flatten()
            }))
        {
            return Ok((id.to_owned(), false));
        }
    }
    let client_id = new_uuid_v4()?;
    let url = format!("{base}/api/v2/tss/{tss_id}/client/{client_id}");
    let resp = client.put(&url).bearer_auth(bearer)
        .json(&json!({ "serial_number": serial_number })).send().await
        .map_err(|e| format!("Fiskaly client creation failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Fiskaly client creation rejected (HTTP {})", resp.status().as_u16()));
    }
    Ok((client_id, true))
}

pub async fn api_v3_fiskaly_auto_provision(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<FiskalyAutoProvisionBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Auto-provisioning Fiskaly TSE requires unscoped Owner role");
    }
    let api_key = b.api_key.trim();
    let api_secret = b.api_secret.trim();
    if api_key.is_empty() || api_secret.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Fiskaly API Key and API Secret are required");
    }
    let raw_ep = b.endpoint.trim();
    let base = if raw_ep.is_empty() {
        DEFAULT_FISKALY_ENDPOINT.to_owned()
    } else {
        raw_ep.trim_end_matches('/').to_owned()
    };
    let policy = if st.fiscal_mode == FiscalMode::DevSandbox {
        crate::egress::EgressPolicy::ConnectorOrLocal
    } else {
        crate::egress::EgressPolicy::PublicHttps
    };
    let (client, _) = match crate::egress::pqc_client_for_url(&format!("{base}/api/v2/auth"), policy, Duration::from_secs(20)).await {
        Ok(pair) => pair,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid Fiskaly endpoint: {msg}")),
    };
    let auth_resp = match client.post(format!("{base}/api/v2/auth"))
        .json(&json!({ "api_key": api_key, "api_secret": api_secret })).send().await
    {
        Ok(r) => r,
        Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("Fiskaly authentication failed: {e}")),
    };
    if !auth_resp.status().is_success() {
        return json_err(StatusCode::BAD_GATEWAY, format!("Fiskaly rejected API Key/Secret (HTTP {})", auth_resp.status().as_u16()));
    }
    let auth_json: Value = match crate::egress::read_response_json_capped(auth_resp, 256 * 1024, "fiskaly auth").await {
        Ok(v) => v,
        Err(e) => return json_err(StatusCode::BAD_GATEWAY, e),
    };
    let Some(bearer) = auth_json.get("access_token").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return json_err(StatusCode::BAD_GATEWAY, "Fiskaly auth response missing access_token");
    };
    let (tss_id, provisioned_tss, admin_pin_opt, admin_puk_opt) = match fiskaly_discover_or_create_tss(&client, &base, bearer).await {
        Ok(v) => v,
        Err(e) => return json_err(StatusCode::BAD_GATEWAY, e),
    };
    let reg_code = if b.register_code.trim().is_empty() { "KASSE-1" } else { b.register_code.trim() };
    let (client_id, provisioned_client) = match fiskaly_discover_or_create_client(&client, &base, bearer, &tss_id, reg_code).await {
        Ok(v) => v,
        Err(e) => return json_err(StatusCode::BAD_GATEWAY, e),
    };
    let mut cfg_obj = serde_json::Map::new();
    cfg_obj.insert("api_key".to_owned(), Value::String(api_key.to_owned()));
    cfg_obj.insert("api_secret".to_owned(), Value::String(api_secret.to_owned()));
    if let Some(ref pin) = admin_pin_opt {
        cfg_obj.insert("admin_pin".to_owned(), Value::String(pin.clone()));
    }
    if let Some(ref puk) = admin_puk_opt {
        cfg_obj.insert("admin_puk".to_owned(), Value::String(puk.clone()));
    }
    let reg_input = NewFiscalRegister {
        register_code: reg_code.to_owned(),
        venue_name: b.venue_name.trim().to_owned(),
        adapter_kind: "fiskaly_cloud_v2".to_owned(),
        endpoint: base,
        tss_id,
        client_id,
        config_json: Value::Object(cfg_obj).to_string(),
        registered_elster: false,
    };
    let cid = session.active_company_id;
    let vault_dir = crate::v2_api::vault_dir_for_db(&st.db_path);
    match st.pool.write(|db| db.upsert_fiscal_register_with_mode(cid, &reg_input, st.fiscal_mode)) {
        Ok(register) => {
            if admin_pin_opt.is_some() || admin_puk_opt.is_some() {
                let escrow = json!({
                    "admin_pin": admin_pin_opt.as_deref().unwrap_or(""),
                    "admin_puk": admin_puk_opt.as_deref().unwrap_or(""),
                })
                .to_string();
                if let Err(e) = statera_store::vault_pq::save_connector_secret_pq(
                    &vault_dir,
                    cid,
                    &format!("fiscal_reg:{}", register.id),
                    &escrow,
                ) {
                    return store_err_response(&e);
                }
            }
            st.emit_for(cid, "pos", &format!("Connected Fiskaly Cloud TSE v2 register '{}'", register.register_code));
            (StatusCode::OK, Json(json!({
                "ok": true, "register": register,
                "provisioned_tss": provisioned_tss, "provisioned_client": provisioned_client,
                "admin_puk": admin_puk_opt,
            }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

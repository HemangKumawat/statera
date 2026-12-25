//! HTTP REST v3 API for Frontier Edge Ops Remote Desk & Hardware IP-KVM
//! (vendor-neutral remote desktop & IP-KVM).
//!
//! Strictly gated by `venue-edge-ops` module (`403` when disabled) + Lean-proved
//! `eval_remote_desk_access` (`WebAuthn` passkey enrollment/verification required, break-glass
//! lease for technicians, out-of-band hardware check for ATX power / Virtual ISO / Serial).

use axum::Json;
use axum::Router;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Role;
use statera_core::remote_desk_kvm::{
    RemoteAccessDecision, RemoteActionKind, StreamProfileSpec, render_remote_adapter_bundle,
};
use statera_store::remote_kvm_store::UpsertRemoteDeskHostInput;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, json_err, store_err_response};

pub fn remote_kvm_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/edge/remote/overview", get(api_remote_overview))
        .route("/api/v3/edge/remote/discover", get(api_remote_discover_peers))
        .route("/api/v3/edge/remote/hosts", post(api_remote_upsert_host))
        .route("/api/v3/edge/remote/hosts/{id}/session", post(api_remote_start_session))
        .route("/api/v3/edge/remote/hosts/{id}/power", post(api_remote_power_action))
        .route("/api/v3/edge/remote/hosts/{id}/export-config", get(api_remote_export_config))
        .route("/api/v3/edge/remote/sessions/{id}/end", post(api_remote_end_session))
}

async fn api_remote_discover_peers(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(r) = require_remote_role(session.role, true) { return r; }
    if let Err(r) = require_edge_ops_enabled(&st, session.active_company_id) { return r; }
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        tokio::process::Command::new("tailscale").args(["status", "--json"]).output(),
    ).await;
    let Ok(Ok(cmd)) = out else {
        return (StatusCode::OK, Json(json!({ "ok": true, "tailscale_available": false, "peers": [] }))).into_response();
    };
    if !cmd.status.success() {
        return (StatusCode::OK, Json(json!({ "ok": true, "tailscale_available": false, "peers": [] }))).into_response();
    }
    let parsed: serde_json::Value = serde_json::from_slice(&cmd.stdout).unwrap_or_else(|_| json!({}));
    let mut peers = Vec::new();
    if let Some(map) = parsed.get("Peer").and_then(serde_json::Value::as_object) {
        for p in map.values() {
            let dns = p.get("DNSName").and_then(serde_json::Value::as_str).unwrap_or("").trim_end_matches('.');
            let host = p.get("HostName").and_then(serde_json::Value::as_str).unwrap_or("");
            let ip = p.get("TailscaleIPs").and_then(serde_json::Value::as_array)
                .and_then(|a| a.first()).and_then(serde_json::Value::as_str).unwrap_or("");
            let target = if dns.is_empty() { ip } else { dns };
            if target.is_empty() { continue; }
            peers.push(json!({
                "name": if host.is_empty() { target } else { host },
                "dns_name": dns,
                "ip": ip,
                "os": p.get("OS").and_then(serde_json::Value::as_str).unwrap_or(""),
                "online": p.get("Online").and_then(serde_json::Value::as_bool).unwrap_or(false),
                "suggested_endpoint": format!("{target}:7443"),
                "suggested_adapter": "tailremote",
                "suggested_transport": "tailscale_overlay",
            }));
        }
    }
    peers.sort_by(|a, b| b["online"].as_bool().cmp(&a["online"].as_bool()).then_with(|| a["name"].as_str().cmp(&b["name"].as_str())));
    (StatusCode::OK, Json(json!({ "ok": true, "tailscale_available": true, "peers": peers }))).into_response()
}

fn require_edge_ops_enabled(
    st: &AppState,
    cid: u64,
) -> Result<(), axum::response::Response> {
    match st.pool.read(|db| db.is_module_enabled(cid, "venue-edge-ops")) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'venue-edge-ops' is disabled for this workspace (enable it in App Store)",
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

fn require_remote_role(role: Role, write_hosts: bool) -> Result<(), axum::response::Response> {
    let ok = if write_hosts {
        matches!(role, Role::Owner | Role::Manager)
    } else {
        matches!(
            role,
            Role::Owner | Role::Manager | Role::Technician | Role::LabTechnician
        )
    };
    if ok {
        Ok(())
    } else {
        Err(json_err(
            StatusCode::FORBIDDEN,
            "Remote Desk & IP-KVM requires Owner, Manager, or break-glass Technician role",
        ))
    }
}

fn venue_allowed(allowed_venues: &[String], venue_name: &str) -> bool {
    allowed_venues.is_empty()
        || (!venue_name.trim().is_empty()
            && allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(venue_name.trim())))
}

async fn api_remote_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(r) = require_remote_role(session.role, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_edge_ops_enabled(&st, cid) { return r; }
    let allowed = session.allowed_venues;
    let role = session.role;
    let actor = session.user_email;
    match st.pool.read(|db| {
        if matches!(role, Role::Technician | Role::LabTechnician)
            && !db.has_any_remote_break_glass_lease(cid, &actor)?
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "Active break-glass Remote Desk or IP-KVM diagnostic grant required".to_owned(),
            ));
        }
        let mut ov = db.remote_desk_overview(cid)?;
        if !allowed.is_empty() {
            ov.hosts.retain(|h| venue_allowed(&allowed, &h.venue_name));
            let host_ids: std::collections::HashSet<u64> = ov.hosts.iter().map(|h| h.id).collect();
            ov.sessions.retain(|s| host_ids.contains(&s.host_id));
            ov.total_hosts = ov.hosts.len();
            ov.hdr10_240hz_hosts = ov.hosts.iter().filter(|h| h.supports_hdr10 && h.max_refresh_hz >= 120).count();
            ov.ip_kvm_hosts = ov.hosts.iter().filter(|h| h.supports_out_of_band_kvm).count();
            ov.active_sessions = ov.sessions.iter().filter(|s| s.status == "active" || s.status == "session_authorized").count();
        }
        Ok(ov)
    }) {
        Ok(ov) => (StatusCode::OK, Json(json!({ "ok": true, "remote": ov }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_remote_upsert_host(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertRemoteDeskHostInput>,
) -> impl IntoResponse {
    if let Err(r) = require_remote_role(session.role, true) { return r; }
    if !venue_allowed(&session.allowed_venues, &inp.venue_name) {
        return json_err(StatusCode::FORBIDDEN, "Remote host venue is outside your allowed scope");
    }
    let cid = session.active_company_id;
    if let Err(r) = require_edge_ops_enabled(&st, cid) { return r; }
    let actor = session.user_email;
    let allowed = session.allowed_venues;
    match st.pool.write(|db| {
        if let Some(existing) = db.get_remote_desk_host_by_name(cid, &inp.name)?
            && !venue_allowed(&allowed, &existing.venue_name)
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "Remote host with this name already belongs to another venue outside your allowed scope".to_owned(),
            ));
        }
        db.upsert_remote_desk_host(cid, &actor, &inp)
    }) {
        Ok(host) => {
            st.emit_for_venue(cid, &host.venue_name, "edge_ops", &format!("Registered Remote Desk/IP-KVM host '{}' ({})", host.name, host.adapter_kind));
            (StatusCode::OK, Json(json!({ "ok": true, "host": host }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct StartRemoteSessionBody {
    #[serde(default)]
    action: String,
    #[serde(default)]
    profile: Option<StreamProfileSpec>,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    stepup_token: Option<String>,
}

async fn api_remote_start_session(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(host_id): AxumPath<u64>,
    Json(b): Json<StartRemoteSessionBody>,
) -> impl IntoResponse {
    if let Err(r) = require_remote_role(session.role, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_edge_ops_enabled(&st, cid) { return r; }
    let action = if b.action.trim().is_empty() {
        RemoteActionKind::ControlInput
    } else {
        match RemoteActionKind::parse(&b.action) {
            Some(a) => a,
            None => return json_err(StatusCode::BAD_REQUEST, "Invalid remote action kind"),
        }
    };
    let actor = session.user_email;
    let role = session.role;
    let allowed = session.allowed_venues;
    let payload_hash = statera_pqc::sha3_256_hex(format!("remote_kvm|{cid}|{host_id}|{}", action.as_str()).as_bytes());
    match st.pool.write(|db| {
        let host = db.get_remote_desk_host(cid, host_id)?;
        if !venue_allowed(&allowed, &host.venue_name) {
            return Err(statera_store::db::StoreError::Forbidden("Remote host venue is outside your allowed scope".to_owned()));
        }
        let passkey_ok = match b.stepup_token.as_deref() {
            Some(tok) => db.consume_stepup_token_strict(tok, &actor, "remote_kvm", &payload_hash)?,
            None => false,
        };
        let launched = db.launch_remote_desk_session(cid, host_id, &actor, role, passkey_ok, action, b.profile.as_ref(), &b.reason)?;
        Ok((host.venue_name, launched))
    }) {
        Ok((venue, launched)) => {
            if launched.decision != RemoteAccessDecision::AllowSession {
                let code = match launched.decision {
                    RemoteAccessDecision::DenyPasskeyRequired
                    | RemoteAccessDecision::DenyRoleForbidden
                    | RemoteAccessDecision::DenyLeaseExpired => StatusCode::FORBIDDEN,
                    _ => StatusCode::CONFLICT,
                };
                return (code, Json(json!({ "ok": false, "decision": launched.decision }))).into_response();
            }
            st.emit_for_venue(cid, &venue, "edge_ops", &format!("Authorized remote session audit record on host #{host_id} (bridge/client required to stream)"));
            (StatusCode::OK, Json(json!({ "ok": true, "executed_on_hardware": false, "bridge_required": true, "launch": launched }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct RemotePowerActionBody {
    #[serde(default)]
    action: String, // "power_atx" | "mount_virtual_iso" | "serial_console"
    #[serde(default)]
    reason: String,
    #[serde(default)]
    stepup_token: Option<String>,
}

async fn api_remote_power_action(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(host_id): AxumPath<u64>,
    Json(b): Json<RemotePowerActionBody>,
) -> impl IntoResponse {
    if let Err(r) = require_remote_role(session.role, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_edge_ops_enabled(&st, cid) { return r; }
    let action = match RemoteActionKind::parse(&b.action) {
        Some(a) if a.is_out_of_band() => a,
        _ => return json_err(StatusCode::BAD_REQUEST, "action must be power_atx, mount_virtual_iso, or serial_console"),
    };
    let actor = session.user_email;
    let role = session.role;
    let allowed = session.allowed_venues;
    let payload_hash = statera_pqc::sha3_256_hex(format!("remote_kvm|{cid}|{host_id}|{}", action.as_str()).as_bytes());
    match st.pool.write(|db| {
        let host = db.get_remote_desk_host(cid, host_id)?;
        if !venue_allowed(&allowed, &host.venue_name) {
            return Err(statera_store::db::StoreError::Forbidden("Remote host venue is outside your allowed scope".to_owned()));
        }
        let passkey_ok = match b.stepup_token.as_deref() {
            Some(tok) => db.consume_stepup_token_strict(tok, &actor, "remote_kvm", &payload_hash)?,
            None => false,
        };
        let launched = db.launch_remote_desk_session(cid, host_id, &actor, role, passkey_ok, action, None, &b.reason)?;
        Ok((host.venue_name, launched))
    }) {
        Ok((venue, launched)) => {
            if launched.decision != RemoteAccessDecision::AllowSession {
                let code = match launched.decision {
                    RemoteAccessDecision::DenyPasskeyRequired
                    | RemoteAccessDecision::DenyRoleForbidden
                    | RemoteAccessDecision::DenyLeaseExpired => StatusCode::FORBIDDEN,
                    _ => StatusCode::CONFLICT,
                };
                return (code, Json(json!({ "ok": false, "decision": launched.decision }))).into_response();
            }
            st.emit_for_venue(cid, &venue, "edge_ops", &format!("Authorized OOB IP-KVM audit intent '{}' on host #{host_id} (no KVM hardware bridge executed — export adapter config to apply)", action.as_str()));
            (StatusCode::OK, Json(json!({ "ok": true, "executed_on_hardware": false, "bridge_required": true, "launch": launched }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_remote_export_config(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(host_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = require_remote_role(session.role, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_edge_ops_enabled(&st, cid) { return r; }
    let allowed = session.allowed_venues;
    let role = session.role;
    let actor = session.user_email;
    match st.pool.read(|db| {
        if matches!(role, Role::Technician | Role::LabTechnician)
            && !db.has_any_remote_break_glass_lease(cid, &actor)?
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "Active break-glass Remote Desk or IP-KVM diagnostic grant required to export adapter configs".to_owned(),
            ));
        }
        let host = db.get_remote_desk_host(cid, host_id)?;
        if !venue_allowed(&allowed, &host.venue_name) {
            return Err(statera_store::db::StoreError::Forbidden("Remote host venue is outside your allowed scope".to_owned()));
        }
        Ok(host)
    }) {
        Ok(host) => {
            let (filename, content) = render_remote_adapter_bundle(&host.adapter_kind, &host.name, &host.endpoint_address);
            (StatusCode::OK, Json(json!({ "ok": true, "host_id": host.id, "adapter_kind": host.adapter_kind, "filename": filename, "content": content }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_remote_end_session(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(session_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(r) = require_remote_role(session.role, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_edge_ops_enabled(&st, cid) { return r; }
    let actor = session.user_email;
    let role = session.role;
    let allowed = session.allowed_venues;
    match st.pool.write(|db| {
        let sess = db.get_remote_desk_session(cid, session_id)?;
        if matches!(role, Role::Technician | Role::LabTechnician) {
            if !db.has_any_remote_break_glass_lease(cid, &actor)? {
                return Err(statera_store::db::StoreError::Forbidden(
                    "Active break-glass Remote Desk or IP-KVM diagnostic grant required".to_owned(),
                ));
            }
            if !sess.actor_email.eq_ignore_ascii_case(&actor) {
                return Err(statera_store::db::StoreError::Forbidden(
                    "Technicians may only end their own Remote Desk sessions".to_owned(),
                ));
            }
        }
        let host = db.get_remote_desk_host(cid, sess.host_id)?;
        if !allowed.is_empty() && !venue_allowed(&allowed, &host.venue_name) {
            return Err(statera_store::db::StoreError::Forbidden("Remote session host venue is outside your allowed scope".to_owned()));
        }
        let row = db.end_remote_desk_session(cid, session_id, &actor)?;
        Ok((host.venue_name, row))
    }) {
        Ok((venue, row)) => {
            st.emit_for_venue(cid, &venue, "edge_ops", &format!("Ended remote session #{session_id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "session": row }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

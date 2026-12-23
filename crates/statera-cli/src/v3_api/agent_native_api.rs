//! DHH × Omarchy AI-Native HTTP Discovery & Remote Streamable MCP Endpoints:
//! - Public `GET  /llms.txt` — compact progressive-disclosure agent entrypoint
//! - Auth   `GET  /api/v1/agent/manifest.json` — live company-scoped routes, CLI catalog & installed `x_*` schemas
//! - Auth   `POST /api/v3/mcp` — remote JSON-RPC 2.0 MCP server (reuses `mcp::handle_mcp_jsonrpc` + Cedar RBAC)

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde_json::Value;
use statera_core::agent_gate::AgentCapability;
use statera_core::agent_manifest::{render_agent_build_guide, render_llms_txt};
use statera_core::banking::{Action, Role};

use crate::mcp::{build_live_agent_manifest, handle_mcp_jsonrpc_with_mode};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_external_fiscal, enforce_cedar, json_err, store_err_response};

pub fn agent_native_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/agent/manifest.json", get(api_v1_agent_manifest))
        .route("/api/v3/mcp", post(api_v3_remote_mcp))
}

/// Public `/llms.txt` pointer for AI agents discovering a live Statera instance.
pub async fn api_llms_txt() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        render_llms_txt(
            statera_core::ota_update::compiled_release_version(),
            statera_core::LEAN_THEOREMS,
            statera_core::SYNTHESIZED_VERIFIED_SPECS,
        ),
    )
}

/// Public `/agent-build-guide.md` complete Rust-only / Lean-4 / Ring-2 build guide for AI agents.
pub async fn api_agent_build_guide() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
        render_agent_build_guide(statera_core::ota_update::compiled_release_version(), statera_core::LEAN_THEOREMS),
    )
}

fn capability_for_session(session: &statera_store::auth::AuthenticatedSession) -> AgentCapability {
    let can_mutate = matches!(session.role, Role::Owner | Role::Manager);
    AgentCapability {
        agent_id: format!("http-mcp:{}", session.user_email),
        revoked: false,
        allowed_companies: vec![session.active_company_id],
        allowed_models: vec![
            "ledger.move".to_owned(),
            "stock.move".to_owned(),
            "system.verify".to_owned(),
        ],
        max_auto_commit_minor: 50_000,
        allow_live_commit: can_mutate,
        effective_role: Some(session.role),
    }
}

/// Live company-filtered JSON capability manifest (enabled routes, `/json/2/` models, CLI catalog,
/// installed Ring-2 `x_*` cartridge schemas with exact fields, and `AgentGate` bounds).
pub async fn api_v1_agent_manifest(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    if let Err(resp) = deny_external_fiscal(&session, "agent capability manifest & x_* schemas") {
        return resp;
    }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role cannot read full workspace module/cartridge manifest");
    }
    // Fail-closed: venue-scoped managers cannot bypass venue walls through company-wide MCP tools.
    if !session.allowed_venues.is_empty() {
        return json_err(
            StatusCode::FORBIDDEN,
            "Venue-scoped staff must use venue-scoped REST endpoints rather than company-wide HTTP MCP",
        );
    }
    let cap = capability_for_session(&session);
    let cid = session.active_company_id;
    match st.pool.read(|db| Ok(build_live_agent_manifest(db, cid, &cap))) {
        Ok(manifest) => (StatusCode::OK, Json(manifest)).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Remote JSON-RPC 2.0 MCP endpoint over HTTP (`POST /api/v3/mcp`), bounded identically by Cedar RBAC
/// and `AgentGate.lean` (`WaiterPos`/`KitchenKds`/`OrderTaker` denied cleanly; read-only roles get
/// `allow_live_commit = false`; writes above ceiling require a server-minted `stepup_token`).
pub async fn api_v3_remote_mcp(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(req): Json<Value>,
) -> impl IntoResponse {
    if matches!(
        session.role,
        Role::Betriebspruefer | Role::TaxAdvisor
    ) {
        return crate::web::auth::json_err(
            StatusCode::FORBIDDEN,
            "External fiscal roles (Betriebsprüfer / TaxAdvisor) cannot invoke operational MCP tools",
        );
    }
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    if let Err(resp) = deny_external_fiscal(&session, "agent capability manifest & x_* schemas") {
        return resp;
    }
    // Fail-closed: venue-scoped managers cannot bypass venue walls through company-wide MCP tools.
    if !session.allowed_venues.is_empty() {
        return json_err(
            StatusCode::FORBIDDEN,
            "Venue-scoped staff must use venue-scoped REST endpoints rather than company-wide HTTP MCP",
        );
    }
    let cid = session.active_company_id;
    let cap = capability_for_session(&session);
    let is_surface_mut = req.get("method").and_then(Value::as_str) == Some("tools/call")
        && req
            .get("params")
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            == Some("statera_adaptive_surface")
        && matches!(
            req.get("params")
                .and_then(|p| p.get("arguments"))
                .and_then(|a| a.get("action"))
                .and_then(Value::as_str),
            Some("save" | "reset")
        );
    let fm = st.fiscal_mode;
    match st.pool.write(|db| Ok(handle_mcp_jsonrpc_with_mode(db, &cap, Some(fm), &req))) {
        Ok(resp) => {
            if is_surface_mut {
                st.emit_for(cid, "ui_surface", "Updated adaptive surface via MCP");
            }
            (StatusCode::OK, Json(resp)).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

//! Omarchy-Style Custom Workflows HTTP API (`/api/v3/omarchy/workflows/...`).
//!
//! Lets any business create, fork, paste/import `.toml` recipes, dry-run against sample events,
//! export `.toml`, toggle, or delete custom workflows on top of Statera under Lean-proved guards.

use axum::Json;
use axum::Router;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::omarchy_workflows::{
    builtin_omarchy_workflow_templates, can_access_module_endpoint, render_omarchy_workflow_toml,
};

use crate::cli::workflow_cli::fetch_omarchy_workflow_from_url_checked;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, json_err, store_err_response};

fn require_omarchy_module(st: &AppState, cid: u64) -> Result<(), axum::response::Response> {
    let enabled = st
        .pool
        .read(|db| db.is_module_enabled(cid, "omarchy-workflows"))
        .unwrap_or(false);
    if !can_access_module_endpoint(false, enabled) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'omarchy-workflows' is disabled for this company. Install it in App Store.",
        ));
    }
    Ok(())
}

pub async fn api_omarchy_workflows_list(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Custom workflows require Owner or Manager access");
    }
    if let Err(resp) = deny_venue_scoped(&session, "Omarchy workflows") {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_omarchy_module(&st, cid) {
        return resp;
    }
    match st.pool.read(|db| {
        let workflows = db.list_omarchy_workflows(cid)?;
        let runs = db.list_omarchy_workflow_runs(cid, 30)?;
        let modules = db.list_company_modules(cid)?;
        Ok((workflows, runs, modules.enabled_ids))
    }) {
        Ok((workflows, runs, enabled_modules)) => {
            let mut seen_slugs = std::collections::HashSet::new();
            let mut templates: Vec<Value> = Vec::new();
            for t in builtin_omarchy_workflow_templates() {
                if seen_slugs.insert(t.slug.clone()) {
                    let toml = render_omarchy_workflow_toml(&t);
                    templates.push(json!({ "spec": t, "toml": toml }));
                }
            }
            for bundled in [
                include_str!("../../../../cartridges/workflows/whatsapp-vip-nudge.toml"),
                include_str!("../../../../cartridges/workflows/event-press-seo-sync.toml"),
                include_str!("../../../../cartridges/workflows/seasonal-winter-blitz.toml"),
                include_str!("../../../../cartridges/workflows/social-48h-staleness-alert.toml"),
                include_str!("../../../../cartridges/workflows/ngo-donation-receipt.toml"),
                include_str!("../../../../cartridges/workflows/ngo-zpp-reimbursement.toml"),
                include_str!("../../../../cartridges/workflows/ngo-social-promo-fanout.toml"),
                include_str!("../../../../cartridges/workflows/ngo-ad-grants-pacing.toml"),
                include_str!("../../../../cartridges/workflows/ngo-chapter-staleness-nudge.toml"),
                include_str!("../../../../cartridges/workflows/ngo-field-device-watchdog.toml"),
                include_str!("../../../../cartridges/workflows/ngo-media-watch-digest.toml"),
                include_str!("../../../../cartridges/workflows/volunteer-commitment-due-ping.toml"),
                include_str!("../../../../cartridges/workflows/uni-hiwi-expiry-alert.toml"),
            ] {
                if let Ok(spec) = statera_core::omarchy_workflows::parse_omarchy_workflow_toml(bundled)
                    && seen_slugs.insert(spec.slug.clone())
                {
                    templates.push(json!({ "spec": spec, "toml": bundled }));
                }
            }
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "workflows": workflows,
                    "runs": runs,
                    "templates": templates,
                    "enabled_modules": enabled_modules,
                    "safe_actions": [
                        "notify_staff",
                        "tag_contact",
                        "create_task",
                        "append_chatter",
                        "pause_delivery",
                        "emit_webhook"
                    ],
                    "triggers": [
                        "delivery.order.received",
                        "menu.item.86d",
                        "reservation.created",
                        "pos.checkout.completed",
                        "banquet.enquiry.received",
                        "esign.completed",
                        "deal.stage.won",
                        "invoice.posted",
                        "bank.tx.imported",
                        "review.received",
                        "task.stage_changed",
                        "ngo.donation.recorded",
                        "ngo.zpp.packet_issued",
                        "ngo.social.drop_fanout",
                        "ngo.promo.created",
                        "ngo.watch.item_recorded",
                        "ngo.field_device.outage",
                        "ngo.chapter.stale_detected",
                        "ngo.ad_grants.pacing_checked",
                        "social.post.published",
                        "science.dataset.sorted",
                        "edge.camera.alert",
                        "schedule.daily"
                    ],
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpsertWorkflowBody {
    pub toml_source: String,
    #[serde(default = "default_origin")]
    pub source_origin: String,
}

fn default_origin() -> String {
    "studio".to_owned()
}

pub async fn api_omarchy_workflow_upsert(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpsertWorkflowBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager can install custom workflows");
    }
    if let Err(resp) = deny_venue_scoped(&session, "Omarchy workflows") { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = require_omarchy_module(&st, cid) {
        return resp;
    }
    match st
        .pool
        .write(|db| db.upsert_omarchy_workflow_toml(cid, &b.toml_source, &b.source_origin))
    {
        Ok(wf) => {
            st.emit_for(cid, "workflow", &format!("Saved Omarchy workflow '{}' ({})", wf.slug, wf.trigger_event));
            (StatusCode::OK, Json(json!({ "ok": true, "workflow": wf }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ToggleWorkflowBody {
    pub enabled: bool,
}

pub async fn api_omarchy_workflow_toggle(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
    Json(b): Json<ToggleWorkflowBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager can toggle custom workflows");
    }
    if let Err(resp) = deny_venue_scoped(&session, "Omarchy workflows") { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = require_omarchy_module(&st, cid) {
        return resp;
    }
    match st
        .pool
        .write(|db| db.toggle_omarchy_workflow(cid, &slug, b.enabled))
    {
        Ok(wf) => (StatusCode::OK, Json(json!({ "ok": true, "workflow": wf }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_omarchy_workflow_delete(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager can remove custom workflows");
    }
    if let Err(resp) = deny_venue_scoped(&session, "Omarchy workflows") { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = require_omarchy_module(&st, cid) {
        return resp;
    }
    match st.pool.write(|db| db.delete_omarchy_workflow(cid, &slug)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "deleted": slug }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TestWorkflowBody {
    #[serde(default = "default_true")]
    pub dry_run: bool,
    #[serde(default)]
    pub event: Value,
}

const fn default_true() -> bool {
    true
}

pub async fn api_omarchy_workflow_test(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
    Json(b): Json<TestWorkflowBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager can test custom workflows");
    }
    if let Err(resp) = deny_venue_scoped(&session, "Omarchy workflows") { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = require_omarchy_module(&st, cid) {
        return resp;
    }
    let ev = if b.event.is_null() {
        json!({
            "event_id": "wf-dry-run-1",
            "title": "Sample Workflow Event",
            "contact_name": "Alex Meyer",
            "stage": "won",
            "amount_minor": 4800,
            "date": "2027-07-10"
        })
    } else {
        b.event
    };
    match st
        .pool
        .write(|db| db.run_omarchy_workflow(cid, &slug, &ev, b.dry_run, 0))
    {
        Ok(run) => {
            if !run.dry_run && run.outcome == "executed" {
                st.emit_for(cid, "workflows", &format!("Executed Omarchy workflow '{}' ({} actions)", run.workflow_slug, run.actions_executed.len()));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "run": run }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_omarchy_workflow_export_toml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Export requires Owner or Manager access");
    }
    if let Err(resp) = deny_venue_scoped(&session, "Omarchy workflow export") {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_omarchy_module(&st, cid) {
        return resp;
    }
    match st.pool.read(|db| db.get_omarchy_workflow(cid, &slug)) {
        Ok(wf) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            wf.toml_source,
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct InstallUrlBody {
    pub url: String,
}

/// `POST /api/v3/omarchy/workflows/install-url` — download & Lean-validate an Omarchy `workflow.toml`
/// directly from a GitHub raw/blob URL over PQC TLS 1.3 (`X25519MLKEM768`).
pub async fn api_omarchy_workflow_install_url(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<InstallUrlBody>,
) -> impl IntoResponse {
    let strict_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    let role_ok = if strict_prod {
        session.role == Role::Owner
    } else {
        matches!(session.role, Role::Owner | Role::Manager)
    };
    if !role_ok {
        return json_err(StatusCode::FORBIDDEN, "Remote workflow URL install requires Owner role in production");
    }
    if let Err(resp) = deny_venue_scoped(&session, "Omarchy workflows") {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = require_omarchy_module(&st, cid) {
        return resp;
    }
    let (resolved, raw_toml) = match fetch_omarchy_workflow_from_url_checked(&b.url, strict_prod).await {
        Ok(pair) => pair,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    match st
        .pool
        .write(|db| db.upsert_omarchy_workflow_toml(cid, &raw_toml, &format!("url:{resolved}")))
    {
        Ok(wf) => {
            st.emit_for(cid, "workflow", &format!("Installed remote Omarchy workflow '{}' from {resolved}", wf.slug));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "resolved_url": resolved, "workflow": wf })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_omarchy_workflow_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route(
            "/api/v3/omarchy/workflows",
            get(api_omarchy_workflows_list).post(api_omarchy_workflow_upsert),
        )
        .route(
            "/api/v3/omarchy/workflows/install-url",
            post(api_omarchy_workflow_install_url),
        )
        .route(
            "/api/v3/omarchy/workflows/{slug}/toggle",
            post(api_omarchy_workflow_toggle),
        )
        .route(
            "/api/v3/omarchy/workflows/{slug}/delete",
            post(api_omarchy_workflow_delete),
        )
        .route(
            "/api/v3/omarchy/workflows/{slug}/test",
            post(api_omarchy_workflow_test),
        )
        .route(
            "/api/v3/omarchy/workflows/{slug}/export.toml",
            get(api_omarchy_workflow_export_toml),
        )
}

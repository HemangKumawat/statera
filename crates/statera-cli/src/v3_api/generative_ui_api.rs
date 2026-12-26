//! Grounded Generative UI API powered by `OpenUI` Lang (`thesysdev/openui`, MIT).
//!
//! - `POST /api/v3/ai/generative-ui`: Composes compact, streaming-friendly `OpenUI` Lang
//!   (`root = Surface(...)`) grounded in live, RBAC-scoped company records — using the user's
//!   own BYO-AI connector (`claude`/`gemini`/Ollama/API) when available, with an instant
//!   zero-latency deterministic `OpenUI` Lang composer as offline/zero-key fallback.
//! - `GET/POST/PATCH/DELETE /api/v3/ai/generative-ui/saved`: Pin custom generated mini-apps
//!   directly onto the Overview Bento Grid (`pin_overview`) and/or Sidebar (`pin_sidebar`).

use std::path::PathBuf;
use std::sync::Mutex;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::docvault::is_non_fiscal_restricted_doc_category;

use crate::v2_api::vault_dir_for_db;
use crate::v3_api::ai_runner::run_byo_ai_draft;
use crate::v3_api::generative_ui_composer::{
    LiveGroundFacts, compose_grounded_openui, sanitize_openui_prompt_spec,
};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

const MAX_SAVED_SURFACES: usize = 24;
static SURFACE_IO_LOCK: Mutex<()> = Mutex::new(());
const STATERA_OPENUI_SPEC: &str = "\
Surface(title, subtitle?, badge?, children[]) · HeroBanner(headline, subline, tone?: calm|live|warn) · \
LiveMetricStrip(title, topics[]) · SectionGrid(children[]) · MetricTile(label, value, hint?, tone?: calm|ok|warn) · \
Checklist(title, items[]) · DataTable(title, columns[], rows[][]) · Callout(title, message, tone?: info|draft|warn) · \
EventCalculator(title, guests, foodEur, drinkEur, foodVatPct, drinkVatPct) · \
SplitCalculator(title, totalEur, shares, tipPct?, note?) · ProgressRing(label, percent, hint?) · \
BarChart(title, items[][]) · FilterableTable(title, columns[], rows[][]) · MiniKanban(title, items[]) · \
QuickActionForm(title, actionType, fields[], submitLabel) · ActionStrip(buttons[]).";

#[derive(Debug, Deserialize)]
pub struct GenerativeUiReq {
    pub prompt: String,
    #[serde(default)]
    pub openui_prompt_spec: String,
    #[serde(default)]
    pub prefer_instant: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedOpenUiSurface {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub openui_code: String,
    #[serde(default)]
    pub pin_overview: bool,
    #[serde(default)]
    pub pin_sidebar: bool,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct SaveSurfaceBody {
    pub title: String,
    #[serde(default)]
    pub prompt: String,
    pub openui_code: String,
    #[serde(default)]
    pub pin_overview: bool,
    #[serde(default = "default_true")]
    pub pin_sidebar: bool,
}

#[derive(Debug, Deserialize)]
pub struct PatchSurfaceBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub pin_overview: Option<bool>,
    #[serde(default)]
    pub pin_sidebar: Option<bool>,
}

const fn default_true() -> bool { true }

fn extract_openui_program(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let candidate = if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let body = after.split_once('\n').map_or(after, |(_, rest)| rest);
        body.split("```").next().unwrap_or(body).trim()
    } else {
        trimmed
    };
    if candidate.contains("root =") && candidate.contains("Surface(") && candidate.len() <= 24_000 {
        Some(candidate.to_owned())
    } else {
        None
    }
}

fn saved_surfaces_path(st: &AppState, company_id: u64) -> PathBuf {
    vault_dir_for_db(&st.db_path).join("openui-surfaces").join(format!("co_{company_id}.json"))
}

pub(super) fn read_saved_surfaces(st: &AppState, company_id: u64) -> Vec<SavedOpenUiSurface> {
    let _guard = SURFACE_IO_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let p = saved_surfaces_path(st, company_id);
    std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub(crate) fn upsert_saved_surface_atomic(
    vault_dir: &std::path::Path,
    company_id: u64,
    entry: SavedOpenUiSurface,
) -> Result<(), String> {
    let _guard = SURFACE_IO_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let p = vault_dir.join("openui-surfaces").join(format!("co_{company_id}.json"));
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create openui dir failed: {e}"))?;
    }
    let mut items: Vec<SavedOpenUiSurface> = std::fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    items.retain(|s| s.id != entry.id);
    items.insert(0, entry);
    items.truncate(24);
    let data = serde_json::to_string_pretty(&items).map_err(|e| format!("serialize surfaces failed: {e}"))?;
    let tmp = p.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, &data).map_err(|e| format!("write surfaces tmp failed: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &p).map_err(|e| format!("commit surfaces failed: {e}"))
}

fn write_saved_surfaces_locked(st: &AppState, company_id: u64, items: &[SavedOpenUiSurface]) -> Result<(), String> {
    let p = saved_surfaces_path(st, company_id);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create openui dir failed: {e}"))?;
    }
    let data = serde_json::to_string_pretty(items).map_err(|e| format!("serialize surfaces failed: {e}"))?;
    let tmp = p.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, &data).map_err(|e| format!("write surfaces tmp failed: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &p).map_err(|e| format!("commit surfaces failed: {e}"))
}

pub(super) struct GenerativeUiOutcome {
    pub title: String,
    pub openui_code: String,
    pub engine: String,
    pub provider: String,
}

pub(super) async fn compose_generative_ui_core(
    st: &AppState,
    session: &statera_store::auth::AuthenticatedSession,
    req: &GenerativeUiReq,
) -> Result<GenerativeUiOutcome, axum::response::Response> {
    let role = session.role;
    if !matches!(role, Role::Owner | Role::Manager | Role::TaxAdvisor | Role::Betriebspruefer) {
        return Err(json_err(StatusCode::FORBIDDEN, "Generative UI Studio is restricted to Owner, Manager, Tax Advisor, or Auditor roles"));
    }
    let prompt = req.prompt.trim();
    if prompt.is_empty() || prompt.len() > 2000 {
        return Err(json_err(StatusCode::BAD_REQUEST, "Prompt must be between 1 and 2000 characters"));
    }
    let cid = session.active_company_id;
    let allowed_venues = session.allowed_venues.clone();
    let tax_only = matches!(role, Role::TaxAdvisor | Role::Betriebspruefer);
    let is_unscoped_mgr = matches!(role, Role::Owner | Role::Manager) && allowed_venues.is_empty();
    let venue_ok = |v: &str| allowed_venues.is_empty() || allowed_venues.iter().any(|a| a.trim().eq_ignore_ascii_case(v.trim()));

    let (facts, active_ai, profile_slug, pulse) = match st.pool.read(|db| {
        let co = db.get_company(cid)?;
        let mods = db.list_company_modules(cid)?.enabled_ids;
        let has_inbox = mods.iter().any(|m| m == "inbox-crm");
        let has_banquet = mods.iter().any(|m| m == "banquet-events");
        let mut docs = if is_unscoped_mgr || tax_only { db.list_doc_vault(cid).unwrap_or_default() } else { Vec::new() };
        if tax_only {
            docs.retain(|d| !is_non_fiscal_restricted_doc_category(d.category.as_str()));
        }
        let inbox = if is_unscoped_mgr && has_inbox { db.list_inbox_messages(cid, 200).unwrap_or_default() } else { Vec::new() };
        let contacts = if is_unscoped_mgr && has_inbox { db.list_crm_contacts(cid).unwrap_or_default() } else { Vec::new() };
        let mut bookings = if matches!(role, Role::Owner | Role::Manager) && has_banquet {
            db.list_banquet_bookings(cid).unwrap_or_default()
        } else {
            Vec::new()
        };
        if !allowed_venues.is_empty() {
            bookings.retain(|b| venue_ok(&b.venue_name));
        }
        let mail_connected = is_unscoped_mgr && has_inbox
            && db.get_transport_config(cid, "imap").ok().flatten().is_some_and(|c| c.active && !c.endpoint.is_empty());
        let tse_count = db.list_fiscal_registers(cid).map_or(0, |r| r.len());
        let svcs = if is_unscoped_mgr { db.list_service_connectors_status(cid).unwrap_or_default() } else { Vec::new() };
        let active_ai = svcs.into_iter().find(|s| s.installed && s.is_active_default && s.manifest.category.starts_with("ai_"));
        let pulse = if is_unscoped_mgr { db.compute_ops_live_pulse(cid).unwrap_or_default() } else { statera_store::ops_pulse::OpsLivePulse::default() };
        let recent_docs = docs.iter().take(12).map(|d| (if d.original_name.is_empty() { d.canonical_filename.clone() } else { d.original_name.clone() }, d.folder.clone(), d.doc_date.clone())).collect();
        let upcoming_bookings = bookings.iter().take(10).map(|b| (b.title.clone(), b.venue_name.clone(), b.guests)).collect();
        let profile_slug = co.preset.clone();
        Ok((LiveGroundFacts {
            company_name: co.name, docs_count: docs.len(), inbox_count: inbox.len(),
            contacts_count: contacts.len(), bookings_count: bookings.len(), mail_connected,
            tse_count, enabled_modules: mods, recent_docs, upcoming_bookings,
        }, active_ai, profile_slug, pulse))
    }) {
        Ok(v) => v,
        Err(e) => return Err(store_err_response(&e)),
    };

    let (title, fallback_code) = compose_grounded_openui(prompt, &facts, role);
    let mut engine = "statera_grounded_openui".to_owned();
    let mut provider = "Instant Workspace Builder".to_owned();
    let mut openui_code = fallback_code;

    if !req.prefer_instant && is_unscoped_mgr && active_ai.is_some() {
        let vault_dir = vault_dir_for_db(&st.db_path);
        let effective_spec = sanitize_openui_prompt_spec(&req.openui_prompt_spec);
        let spec_str = effective_spec.as_deref().unwrap_or(STATERA_OPENUI_SPEC);
        let enabled_csv = facts.enabled_modules.join(", ");
        let tse_clause = if facts.has_mod("hospitality-pos") {
            format!(", tse_registers={}", facts.tse_count)
        } else {
            String::new()
        };
        let llm_prompt = format!(
            "Return ONLY valid OpenUI Lang starting with `root = Surface(...)` matching this component library:\n{spec_str}\n\
             Only reference actions/routes available in enabled modules: [{enabled_csv}].\n\
             Grounded facts for {}: docs={}, inbox={}, contacts={}, bookings={}, mail_connected={}{tse_clause}.\n\
             User request: {prompt}",
            facts.company_name, facts.docs_count, facts.inbox_count, facts.contacts_count,
            facts.bookings_count, facts.mail_connected,
        );
        let outcome = run_byo_ai_draft(&vault_dir, cid, active_ai.as_ref(), Some(&profile_slug), "generative_ui", &llm_prompt, &pulse, &[]).await;
        if let Some(parsed) = extract_openui_program(&outcome.draft) {
            openui_code = parsed;
            engine = outcome.mode;
            provider = outcome.provider;
        }
    }

    Ok(GenerativeUiOutcome { title, openui_code, engine, provider })
}

pub async fn api_v3_generative_ui(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(req): Json<GenerativeUiReq>,
) -> impl IntoResponse {
    match compose_generative_ui_core(&st, &session, &req).await {
        Ok(out) => (StatusCode::OK, Json(json!({
            "ok": true, "title": out.title, "openui_code": out.openui_code, "engine": out.engine, "provider": out.provider,
        }))).into_response(),
        Err(resp) => resp,
    }
}

pub async fn api_v3_list_saved_surfaces(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(r) = deny_venue_scoped(&session, "pinned mini-apps") { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Pinned mini-apps require unscoped Owner or Manager role");
    }
    let items = read_saved_surfaces(&st, session.active_company_id);
    (StatusCode::OK, Json(json!({ "ok": true, "surfaces": items }))).into_response()
}

pub async fn api_v3_save_surface(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<SaveSurfaceBody>,
) -> impl IntoResponse {
    if let Err(r) = deny_venue_scoped(&session, "pinned mini-apps") { return r; }
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Pinning custom mini-apps requires Owner or Manager role");
    }
    let title = b.title.trim();
    let code = b.openui_code.trim();
    if title.is_empty() || title.len() > 120 || code.is_empty() || code.len() > 24_000 || !code.contains("Surface(") {
        return json_err(StatusCode::BAD_REQUEST, "Valid title and Surface definition are required");
    }
    let cid = session.active_company_id;
    let Ok(id) = statera_pqc::random_token_hex(8) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "CSPRNG unavailable");
    };
    let entry = SavedOpenUiSurface {
        id, title: title.to_owned(), prompt: b.prompt.trim().chars().take(400).collect(),
        openui_code: code.to_owned(), pin_overview: b.pin_overview, pin_sidebar: b.pin_sidebar,
        created_by: session.user_email, created_at: chrono::Utc::now().to_rfc3339(),
    };
    let save_res = {
        let _guard = SURFACE_IO_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let p = saved_surfaces_path(&st, cid);
        let mut items: Vec<SavedOpenUiSurface> = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        items.insert(0, entry.clone());
        items.truncate(MAX_SAVED_SURFACES);
        write_saved_surfaces_locked(&st, cid, &items)
    };
    if let Err(e) = save_res { return json_err(StatusCode::INTERNAL_SERVER_ERROR, e); }
    st.emit_for(cid, "ui_surface", &format!("Pinned mini-app '{title}'"));
    (StatusCode::OK, Json(json!({ "ok": true, "surface": entry }))).into_response()
}

pub async fn api_v3_patch_saved_surface(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<String>, Json(b): Json<PatchSurfaceBody>,
) -> impl IntoResponse {
    if let Err(r) = deny_venue_scoped(&session, "pinned mini-apps") { return r; }
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Updating pinned mini-apps requires Owner or Manager role");
    }
    let cid = session.active_company_id;
    let patch_res: Result<Option<SavedOpenUiSurface>, String> = {
        let _guard = SURFACE_IO_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let p = saved_surfaces_path(&st, cid);
        let mut items: Vec<SavedOpenUiSurface> = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if let Some(item) = items.iter_mut().find(|s| s.id == id) {
            if let Some(t) = b.title.as_deref().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 120) { t.clone_into(&mut item.title); }
            if let Some(ov) = b.pin_overview { item.pin_overview = ov; }
            if let Some(sb) = b.pin_sidebar { item.pin_sidebar = sb; }
            let updated = item.clone();
            write_saved_surfaces_locked(&st, cid, &items).map(|()| Some(updated))
        } else {
            Ok(None)
        }
    };
    match patch_res {
        Ok(Some(updated)) => {
            st.emit_for(cid, "ui_surface", &format!("Updated pinned mini-app '{}'", updated.title));
            (StatusCode::OK, Json(json!({ "ok": true, "surface": updated }))).into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Saved surface not found"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

pub async fn api_v3_delete_saved_surface(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(r) = deny_venue_scoped(&session, "pinned mini-apps") { return r; }
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Removing pinned mini-apps requires Owner or Manager role");
    }
    let cid = session.active_company_id;
    let del_res: Result<bool, String> = {
        let _guard = SURFACE_IO_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let p = saved_surfaces_path(&st, cid);
        let mut items: Vec<SavedOpenUiSurface> = std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let before = items.len();
        items.retain(|s| s.id != id);
        if items.len() == before { Ok(false) } else { write_saved_surfaces_locked(&st, cid, &items).map(|()| true) }
    };
    match del_res {
        Ok(true) => {
            st.emit_for(cid, "ui_surface", &format!("Removed pinned mini-app '{id}'"));
            (StatusCode::OK, Json(json!({ "ok": true, "removed": id }))).into_response()
        }
        Ok(false) => json_err(StatusCode::NOT_FOUND, "Saved surface not found"),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

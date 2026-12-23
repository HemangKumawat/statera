//! DHH + Omarchy Module Manager HTTP API & Practical Ops Automation Endpoints:
//! - `GET /api/v3/modules` · `POST /api/v3/modules/{id}/toggle` · `POST /api/v3/modules/profile/{slug}`
//! - `POST /api/v3/modules/cartridges/install` · `POST /api/v3/modules/cartridges/{slug}/remove`
//! - `POST /api/v2/menu/{id}/availability` (Auto-86 sold-out lock & portion countdown)
//! - `POST /api/v2/pos/tables/{id}/void-item` (`GoBD` / `KassenSichV` immutable Storno void audit)
//! - `GET /api/v3/ops/live-pulse` (Live Labor Cost %, Missing-Receipt `GoBD` Watchdog, Storno/86/Hold)

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::cartridge_registry::{
    BUNDLED_REGISTRY_TOML, default_registry_url, parse_registry_toml, search_registry,
};
use statera_core::modules::VERTICAL_PROFILES;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_external_fiscal, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub async fn api_v3_list_modules(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role cannot inspect full workspace module inventory");
    }
    if let Err(resp) = deny_external_fiscal(&session, "workspace module configuration") {
        return resp;
    }
    if let Err(resp) = deny_venue_scoped(&session, "workspace module configuration") {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_company_modules(cid)) {
        Ok(overview) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "overview": overview,
                "profiles": VERTICAL_PROFILES,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ModuleToggleBody {
    pub enabled: bool,
    #[serde(default)]
    pub cascade: bool,
}

pub async fn api_v3_toggle_module(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(module_id): AxumPath<String>,
    Json(b): Json<ModuleToggleBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may toggle workspace modules");
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.set_company_module(cid, &module_id, b.enabled, b.cascade))
    {
        Ok(overview) => {
            st.emit_for(cid, 
                "security",
                &format!(
                    "Module '{module_id}' {} for company #{cid}",
                    if b.enabled { "enabled" } else { "disabled" }
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_apply_profile(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may switch vertical profiles");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.apply_vertical_profile(cid, &slug)) {
        Ok(overview) => {
            st.emit_for(cid, "security", &format!("Applied vertical profile '{slug}'"));
            (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct InstallCartridgeBody {
    pub slug: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub manifest_text: Option<String>,
    #[serde(default)]
    pub enable_dependencies: bool,
}

pub async fn api_v3_install_cartridge(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<InstallCartridgeBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may install extension packs");
    }
    // Catalog install never accepts arbitrary inline manifest/model overrides (use signed /upload for custom packs).
    let _ = (&b.name, &b.model_name, &b.manifest_text);
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let cart = db.install_cartridge_opt_deps(cid, &b.slug, None, None, None, b.enable_dependencies)?;
        let overview = db.list_company_modules(cid)?;
        Ok((cart, overview))
    }) {
        Ok((cartridge, overview)) => {
            st.emit_for(cid, "security", &format!("Installed extension pack '{}'", cartridge.slug));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "cartridge": cartridge, "overview": overview })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_remove_cartridge(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may remove extension packs");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.remove_cartridge(cid, &slug)?;
        db.list_company_modules(cid)
    }) {
        Ok(overview) => {
            st.emit_for(cid, "security", &format!("Removed extension pack '{slug}'"));
            (StatusCode::OK, Json(json!({ "ok": true, "overview": overview }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RegistryQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub live: bool,
}

/// Browse/search the App Store Cartridge Registry (`GET /api/v3/modules/registry?q=...&source=...&live=true`).
/// Supports both the offline bundled catalog and live GitHub / self-hosted HTTPS plugin hosting servers.
pub async fn api_v3_cartridge_registry(
    AuthCtx(session): AuthCtx,
    Query(q): Query<RegistryQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    if let Err(resp) = deny_external_fiscal(&session, "extension pack registry") {
        return resp;
    }
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role cannot browse workspace extension pack registry");
    }
    if let Err(resp) = deny_venue_scoped(&session, "extension pack registry") {
        return resp;
    }
    let custom_source = q.source.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let default_url = default_registry_url();
    let (source_url, live, mut entries) = if custom_source.is_some() || q.live {
        if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
            return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may fetch remote plugin registries");
        }
        let target = custom_source.unwrap_or(default_url.as_str());
        let (resolved, raw) = match crate::cli::plugin_store_url::fetch_plugin_text_from_url(target, "registry.toml", "plugin registry").await {
            Ok(v) => v,
            Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
        };
        let all = parse_registry_toml(&raw);
        let list = search_registry(&all, &q.q);
        (resolved, true, list)
    } else {
        let all = parse_registry_toml(BUNDLED_REGISTRY_TOML);
        let list = search_registry(&all, &q.q);
        (default_url.clone(), false, list)
    };
    let is_official_source = custom_source.is_none() && source_url == default_url;
    entries.retain_mut(|e| {
        if !is_official_source {
            e.verified_official = false;
        }
        if let Ok(resolved) = crate::cli::plugin_store_url::resolve_registry_entry_manifest_url(&source_url, &e.manifest_url) {
            e.manifest_url = resolved;
            true
        } else {
            false
        }
    });
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "live": live,
            "source_url": source_url,
            "registry_url": source_url,
            "count": entries.len(),
            "entries": entries,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct InstallCartridgeUrlBody {
    pub url: String,
    #[serde(default)]
    pub apply_profile: bool,
    #[serde(default)]
    pub allow_community_unsigned: bool,
    #[serde(default)]
    pub enable_dependencies: bool,
}

/// Download, Ring-2 validate, verify `ML-DSA-65` signature, and install a community cartridge
/// `manifest.toml` from GitHub or a self-hosted HTTPS plugin server over PQC TLS 1.3.
pub async fn api_v3_install_cartridge_url(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<InstallCartridgeUrlBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may install remote extension packs");
    }
    let (resolved, raw, parsed, sig_ok) =
        match crate::cli::plugin_store_url::fetch_store_cartridge_manifest(&b.url, b.allow_community_unsigned).await {
            Ok(tuple) => tuple,
            Err(msg) => {
                let code = if msg.contains("signature") { StatusCode::FORBIDDEN } else { StatusCode::BAD_REQUEST };
                return json_err(code, msg);
            }
        };
    if !sig_ok {
        if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
            return json_err(StatusCode::FORBIDDEN, "Unsigned community packs are blocked in production (valid pinned release signature required)");
        }
        if !b.allow_community_unsigned {
            return json_err(StatusCode::FORBIDDEN, "Remote extension pack manifests require a valid pinned release signature");
        }
        let clean_slug = parsed.slug.trim().to_ascii_lowercase();
        let reg_all = parse_registry_toml(BUNDLED_REGISTRY_TOML);
        let shadows_slug = statera_core::modules::find_builtin_cartridge(&clean_slug).is_some()
            || statera_core::cartridge_registry::find_registry_entry(&reg_all, &clean_slug).is_some();
        let shadows_model = std::iter::once(parsed.provides_model.as_str())
            .chain(parsed.custom_objects.iter().map(String::as_str))
            .any(|m| statera_core::cartridge_registry::is_official_reserved_model(m, &reg_all));
        if shadows_slug || shadows_model {
            return json_err(StatusCode::FORBIDDEN, format!("Unsigned community pack cannot shadow official cartridge slug or model ('{clean_slug}')"));
        }
    }
    let cid = session.active_company_id;
    // Unsigned community packs are strictly confined to Ring-2 data tables: zero vertical profile or Ring-1 module mutation!
    let prof_opt = if sig_ok { b.apply_profile.then_some(parsed.profile.as_deref()).flatten() } else { None };
    let enable_deps = sig_ok && b.enable_dependencies;
    match st.pool.write(|db| {
        let cart = db.apply_cartridge_install(
            cid,
            statera_store::modules_store::CartridgeInstallRequest {
                profile_slug: prof_opt,
                slug: &parsed.slug,
                name: Some(&parsed.name),
                model: Some(&parsed.provides_model),
                manifest_text: Some(&raw),
                enable_dependencies: enable_deps,
            },
        )?;
        let overview = db.list_company_modules(cid)?;
        Ok((cart, overview))
    }) {
        Ok((cartridge, overview)) => {
            st.emit_for(cid, "security", &format!("Installed extension pack '{}' from {} (sig={sig_ok})", cartridge.slug, resolved));
            (StatusCode::OK, Json(json!({
                "ok": true, "source_url": resolved, "ml_dsa_65_verified": sig_ok,
                "community_unsigned": !sig_ok, "cartridge": cartridge, "overview": overview,
            }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct MenuAvailabilityBody {
    pub sold_out: bool,
    #[serde(default)]
    pub portions_left: Option<u64>,
}

pub async fn api_v3_menu_availability(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<MenuAvailabilityBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ManageMenu86, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = crate::web::auth::enforce_module_enabled(&st, cid, "hospitality-pos") {
        return resp;
    }
    match st.pool.write(|db| {
        let m = db
            .list_menu_items(cid)?
            .into_iter()
            .find(|x| x.id == id)
            .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("menu item #{id}")))?;
        if !session.allowed_venues.is_empty() {
            if m.venue_name.trim().is_empty() || m.venue_name.trim().eq_ignore_ascii_case("ALL") {
                return Err(statera_store::db::StoreError::Forbidden(
                    "venue-scoped staff cannot globally Auto-86 company-wide menu items".to_owned(),
                ));
            }
            crate::web::auth::check_venue_store(&session, &m.venue_name)?;
        }
        db.set_menu_item_86(cid, id, b.sold_out, b.portions_left)?;
        Ok(m.venue_name)
    }) {
        Ok(vname) => {
            let v_str = if vname.trim().eq_ignore_ascii_case("ALL") { "" } else { vname.trim() };
            st.emit_for_venue(
                cid,
                v_str,
                "pos",
                &format!(
                    "Menu item #{id} availability updated (sold_out={})",
                    b.sold_out
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "id": id, "sold_out": b.sold_out }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct VoidItemBody {
    pub item_index: usize,
    pub reason_code: String,
    #[serde(default)]
    pub reason_text: String,
}

pub async fn api_v3_void_table_item(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(table_id): AxumPath<u64>,
    Json(b): Json<VoidItemBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::VoidPosItem, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = crate::web::auth::enforce_module_enabled(&st, cid, "hospitality-pos") {
        return resp;
    }
    let actor = session.user_email.clone();
    match st.pool.write(|db| {
        let t = db.list_pos_tables(cid)?.into_iter().find(|x| x.id == table_id);
        if !session.allowed_venues.is_empty() {
            let tbl = t.as_ref().ok_or_else(|| statera_store::db::StoreError::NotFound(format!("POS table #{table_id}")))?;
            crate::web::auth::check_venue_store(&session, &tbl.venue_name)?;
        }
        let venue = t.map(|x| x.venue_name).unwrap_or_default();
        let audit = db.void_pos_table_item(cid, table_id, b.item_index, &b.reason_code, &b.reason_text, &actor)?;
        Ok((audit, venue))
    }) {
        Ok((audit, venue)) => {
            st.emit_for_venue(cid, &venue, "pos", &format!("GoBD Storno on {}: {} ({})", audit.table_label, audit.item_name, audit.reason_code));
            (StatusCode::OK, Json(json!({ "ok": true, "void_audit": audit }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_ops_live_pulse(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    if let Err(resp) = deny_external_fiscal(&session, "live operational labor & floor pulse") {
        return resp;
    }
    if let Err(resp) = deny_venue_scoped(&session, "company-wide live operational pulse") {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| {
        let pulse = db.compute_ops_live_pulse(cid)?;
        let voids = if db.is_module_enabled(cid, "hospitality-pos")? {
            db.list_pos_void_audit(cid)?
        } else {
            Vec::new()
        };
        Ok((pulse, voids))
    }) {
        Ok((pulse, voids)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "pulse": pulse, "voids": voids })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

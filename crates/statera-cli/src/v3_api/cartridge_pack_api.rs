//! Uploadable Ring-2 Extra Feature Pack API & Live Cartridge Workspace:
//! - `POST /api/v3/modules/cartridges/upload` — upload a local `.toml` cartridge manifest (+ optional `ML-DSA-65` sig)
//! - `GET  /api/v3/modules/cartridges/{slug}/manifest.toml` — export any extra/installed cartridge as a portable `.toml`
//! - `GET  /api/v3/modules/cartridges/{slug}/records` — load an installed cartridge's schema + live records
//! - `POST /api/v3/modules/cartridges/{slug}/records` — create a record inside an installed cartridge workspace
//! - `DELETE /api/v3/modules/cartridges/{slug}/records/{id}` — delete a record from an installed cartridge workspace

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role};
use statera_core::cartridge_registry::{
    BUNDLED_REGISTRY_TOML, find_registry_entry, parse_and_validate_cartridge_manifest,
    parse_registry_toml, render_cartridge_manifest_toml,
};
use statera_pqc::verify_pinned_release;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_external_fiscal, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

const MAX_MANIFEST_BYTES: usize = 64 * 1024;

pub fn cartridge_pack_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/modules/cartridges/upload", post(api_v3_upload_cartridge_toml))
        .route(
            "/api/v3/modules/cartridges/{slug}/manifest.toml",
            get(api_v3_download_cartridge_toml),
        )
        .route(
            "/api/v3/modules/cartridges/{slug}/records",
            get(api_v3_list_cartridge_records).post(api_v3_create_cartridge_record),
        )
        .route(
            "/api/v3/modules/cartridges/{slug}/records/{id}",
            delete(api_v3_delete_cartridge_record),
        )
}

#[derive(Debug, Deserialize)]
pub struct UploadCartridgeBody {
    pub manifest_toml: String,
    #[serde(default)]
    pub signature_hex: Option<String>,
    #[serde(default)]
    pub apply_profile: bool,
}

/// Upload and install a local `.toml` Ring-2 cartridge pack (validates `ring == 2`, `x_*` models,
/// safe `[a-z0-9_]` fields, and optional `ML-DSA-65` signature against Statera's release pubkey).
pub async fn api_v3_upload_cartridge_toml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UploadCartridgeBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may upload extension packs");
    }
    if b.manifest_toml.trim().is_empty() || b.manifest_toml.len() > MAX_MANIFEST_BYTES {
        return json_err(
            StatusCode::BAD_REQUEST,
            "Cartridge manifest.toml must be non-empty and <= 64 KiB",
        );
    }
    let parsed = match parse_and_validate_cartridge_manifest(&b.manifest_toml) {
        Ok(p) => p,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    let sig_ok = match b.signature_hex.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(sig) => {
            if !verify_pinned_release(b.manifest_toml.as_bytes(), sig).unwrap_or(false) {
                return json_err(
                    StatusCode::FORBIDDEN,
                    "Supplied signature.hex did not verify against release pubkey",
                );
            }
            true
        }
        None => false,
    };
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd && !sig_ok {
        return json_err(
            StatusCode::FORBIDDEN,
            "Production uploads require a valid pinned signature_hex",
        );
    }
    if b.apply_profile && !sig_ok {
        return json_err(
            StatusCode::FORBIDDEN,
            "apply_profile requires a valid pinned signature_hex",
        );
    }
    if !sig_ok {
        let clean_slug = parsed.slug.trim().to_ascii_lowercase();
        let reg_all = statera_core::cartridge_registry::parse_registry_toml(
            statera_core::cartridge_registry::BUNDLED_REGISTRY_TOML,
        );
        let shadows_slug = statera_core::modules::find_builtin_cartridge(&clean_slug).is_some()
            || statera_core::cartridge_registry::find_registry_entry(&reg_all, &clean_slug).is_some();
        let shadows_model = std::iter::once(parsed.provides_model.as_str())
            .chain(parsed.custom_objects.iter().map(String::as_str))
            .any(|m| statera_core::cartridge_registry::is_official_reserved_model(m, &reg_all));
        if shadows_slug || shadows_model {
            return json_err(
                StatusCode::FORBIDDEN,
                format!("Unsigned cartridge upload cannot shadow official cartridge slug or model ('{clean_slug}')"),
            );
        }
    }
    let cid = session.active_company_id;
    let prof_opt = b.apply_profile.then_some(parsed.profile.as_deref()).flatten();
    match st.pool.write(|db| {
        let cart = db.apply_profile_and_install_cartridge(
            cid,
            prof_opt,
            &parsed.slug,
            Some(&parsed.name),
            Some(&parsed.provides_model),
            Some(&b.manifest_toml),
        )?;
        let overview = db.list_company_modules(cid)?;
        Ok((cart, overview))
    }) {
        Ok((cartridge, overview)) => {
            st.emit_for(
                cid,
                "security",
                &format!("Uploaded extension pack '{}' (sig={sig_ok})", cartridge.slug),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "ml_dsa_65_verified": sig_ok,
                    "fields": parsed.fields,
                    "cartridge": cartridge,
                    "overview": overview,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// Download any registry or installed cartridge as a portable, re-uploadable Ring-2 `.toml` file.
pub async fn api_v3_download_cartridge_toml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    if let Err(resp) = deny_external_fiscal(&session, "extension pack custom records") { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "extension pack custom records") { return resp; }
    let clean = slug.trim().to_ascii_lowercase();
    let bundled = parse_registry_toml(BUNDLED_REGISTRY_TOML);
    let toml_body = if let Some(entry) = find_registry_entry(&bundled, &clean) {
        render_cartridge_manifest_toml(
            &entry.slug,
            &entry.name,
            &entry.source_suite,
            &entry.summary,
            &entry.provides_model,
            &entry.fields,
        )
    } else {
        let cid = session.active_company_id;
        match st.pool.read(|db| db.cartridge_workspace_schema(cid, &clean)) {
            Ok((name, model, fields)) => render_cartridge_manifest_toml(
                &clean,
                &name,
                "Custom Upload",
                "Portable Statera extension pack manifest",
                &model,
                &fields,
            ),
            Err(e) => return store_err_response(&e),
        }
    };
    let disp = format!("attachment; filename=\"{clean}.toml\"");
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8".to_owned()),
            (header::CONTENT_DISPOSITION, disp),
        ],
        toml_body,
    )
        .into_response()
}

/// Fetch schema (`fields`, `provides_model`, `name`) and all persisted live records for an installed cartridge.
pub async fn api_v3_list_cartridge_records(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    if let Err(resp) = deny_external_fiscal(&session, "extension pack custom records") { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "extension pack custom records") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| {
        let (name, model, fields) = db.cartridge_workspace_schema(cid, &slug)?;
        db.check_x_model_access(cid, &model)?;
        let records = db.list_custom_records(cid, &model)?;
        Ok((name, model, fields, records))
    }) {
        Ok((name, model, fields, records)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "slug": slug.trim().to_ascii_lowercase(),
                "name": name,
                "provides_model": model,
                "fields": fields,
                "records": records,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Insert a live record into an installed Ring-2 cartridge's `x_*` custom object table.
pub async fn api_v3_create_cartridge_record(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "extension pack records") { return resp; }
    if !payload.is_object() {
        return json_err(StatusCode::BAD_REQUEST, "Cartridge record body must be a JSON object");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let (name, model, fields) = db.cartridge_workspace_schema(cid, &slug)?;
        db.check_x_model_access(cid, &model)?;
        let id = db.create_custom_record(cid, &model, &payload)?;
        let records = db.list_custom_records(cid, &model)?;
        Ok((name, model, fields, id, records))
    }) {
        Ok((name, model, fields, id, records)) => {
            st.emit_for(cid, "security", &format!("Created record #{id} in extension pack '{slug}' ({model})"));
            (
                StatusCode::CREATED,
                Json(json!({
                    "ok": true,
                    "id": id,
                    "name": name,
                    "provides_model": model,
                    "fields": fields,
                    "records": records,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// Delete a record from an installed Ring-2 cartridge workspace.
pub async fn api_v3_delete_cartridge_record(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath((slug, id)): AxumPath<(String, u64)>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "extension pack records") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let (_, model, _) = db.cartridge_workspace_schema(cid, &slug)?;
        db.check_x_model_access(cid, &model)?;
        let deleted = db.delete_custom_record(cid, &model, id)?;
        let records = db.list_custom_records(cid, &model)?;
        Ok((deleted, records))
    }) {
        Ok((deleted, records)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "deleted": deleted, "records": records })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

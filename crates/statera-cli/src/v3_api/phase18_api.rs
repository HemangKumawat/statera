//! Phase 18 (`v0.6.0`) HTTP REST API:
//! - Pro Local CCTV alert toggles, Art. 6(1)(f) legal holds & multi-venue/campus Wi-Fi RF/QoS tuning
//!   (`/api/v3/edge/tuning/*`, `/api/v3/edge/alerts/rules`, `/api/v3/edge/legal-holds`)
//! - Opt-in `science-lab-ops` (`/api/v3/science/*`): ELN, `OpenIRIS` bookings, German `GefStoffV` CSV,
//!   Cryo aliquots, deterministic dataset auto-sorting + RO-Crate FAIR `manifest.json`, and `x_sci.*` hooks.

use std::fmt::Write as _;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::science_autosort::WIFI_TUNING_PRESETS;
use statera_store::edge_tuning_store::{
    ApplyWifiPresetInput, CreateLegalHoldInput, UpsertCameraAlertRuleInput,
};
use statera_store::science_lab_store::{
    AutoSortDatasetInput, CreateSciBookingInput, RegisterSciHookInput, UpsertChemicalInput,
    UpsertExperimentInput, UpsertSampleInput,
};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, check_venue_store, enforce_cedar, json_err, store_err_response};

pub fn phase18_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/edge/tuning/overview", get(api_edge_tuning_overview))
        .route("/api/v3/edge/alerts/rules", post(api_edge_upsert_alert_rule))
        .route("/api/v3/edge/legal-holds", post(api_edge_create_legal_hold))
        .route("/api/v3/edge/wifi/tuning/apply", post(api_edge_apply_wifi_preset))
        .route("/api/v3/edge/wifi/tuning/{node_id}/export", get(api_edge_export_wifi_config))
        .route("/api/v3/science/overview", get(api_sci_overview))
        .route("/api/v3/science/experiments", post(api_sci_upsert_experiment))
        .route("/api/v3/science/experiments/{id}/sign", post(api_sci_sign_experiment))
        .route("/api/v3/science/bookings", post(api_sci_book_instrument))
        .route("/api/v3/science/chemicals", post(api_sci_upsert_chemical))
        .route("/api/v3/science/gefahrstoffkataster.csv", get(api_sci_gefahrstoff_csv))
        .route("/api/v3/science/samples", post(api_sci_upsert_sample))
        .route("/api/v3/science/datasets/autosort", post(api_sci_autosort_dataset))
        .route("/api/v3/science/datasets/{id}/manifest.json", get(api_sci_dataset_manifest))
        .route("/api/v3/science/hooks", post(api_sci_register_hook))
}

fn require_mod(st: &AppState, cid: u64, mod_id: &str) -> Result<(), axum::response::Response> {
    match st.pool.read(|db| db.is_module_enabled(cid, mod_id)) {
        Ok(true) => Ok(()),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            format!("Module '{mod_id}' is disabled for this company"),
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

fn clean_cfg_token(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\'' | '"' | ';' | '$' | '`' | '\\'))
        .collect()
}

fn csv_cell(raw: &str) -> String {
    let cleaned = raw.replace(['\r', '\n'], " ");
    let safe = if cleaned.starts_with(['=', '+', '-', '@', '\t']) {
        format!("'{cleaned}")
    } else {
        cleaned
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

async fn api_edge_tuning_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::Technician) {
        return json_err(StatusCode::FORBIDDEN, "Edge Ops Tuning requires Owner, Manager, or Technician role");
    }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    let allowed = session.allowed_venues;
    match st.pool.read(|db| {
        let mut ov = db.edge_tuning_overview(cid)?;
        let has_pos = db.is_module_enabled(cid, "hospitality-pos").unwrap_or(false);
        let has_banquet = db.is_module_enabled(cid, "banquet-events").unwrap_or(false);
        let has_lab = db.is_module_enabled(cid, "science-lab-ops").unwrap_or(false);
        let has_ngo = db.is_module_enabled(cid, "ngo-funds-grants").unwrap_or(false);
        if !allowed.is_empty() {
            let edge = db.edge_ops_overview(cid, None)?;
            let vok = |v: &str| !v.trim().is_empty() && allowed.iter().any(|a| a.eq_ignore_ascii_case(v.trim()));
            let cam_ids: std::collections::HashSet<i64> = edge.cameras.into_iter().filter(|c| vok(&c.venue_name)).map(|c| c.id).collect();
            let node_ids: std::collections::HashSet<i64> = edge.wifi_nodes.into_iter().filter(|w| vok(&w.venue_name)).map(|w| w.id).collect();
            ov.alert_rules.retain(|r| cam_ids.contains(&r.camera_id));
            ov.legal_holds.retain(|h| cam_ids.contains(&h.camera_id));
            ov.wifi_tuning_profiles.retain(|p| node_ids.contains(&p.node_id));
        }
        Ok((ov, has_pos, has_banquet, has_lab, has_ngo))
    }) {
        Ok((ov, has_pos, has_banquet, has_lab, has_ngo)) => {
            let filtered_presets: Vec<_> = WIFI_TUNING_PRESETS
                .iter()
                .filter(|p| match p.slug {
                    "restaurant_pos_guest" => has_pos,
                    "banquet_high_density" => has_banquet || has_pos,
                    "campus_lecture_eduroam" | "research_lab_airgap" => has_lab,
                    "ngo_small_office_soho" => has_ngo,
                    _ => true,
                })
                .collect();
            (StatusCode::OK, Json(json!({ "ok": true, "tuning": ov, "wifi_presets": filtered_presets }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_upsert_alert_rule(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertCameraAlertRuleInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.write(|db| {
        let venue = db.get_edge_camera_venue(cid, inp.camera_id)?;
        if !session.allowed_venues.is_empty() { check_venue_store(&session, &venue)?; }
        Ok((db.upsert_camera_alert_rule(cid, &inp)?, venue))
    }) {
        Ok((id, venue)) => {
            st.emit_for_venue(cid, &venue, "edge_ops", &format!("Updated camera alert rule #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "rule_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_create_legal_hold(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut inp): Json<CreateLegalHoldInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    inp.locked_by_email.clone_from(&session.user_email);
    match st.pool.write(|db| {
        let venue = db.get_edge_camera_venue(cid, inp.camera_id)?;
        if !session.allowed_venues.is_empty() { check_venue_store(&session, &venue)?; }
        let (id, sha) = db.create_camera_legal_hold(cid, &inp)?;
        Ok((id, sha, venue))
    }) {
        Ok((id, sha, venue)) => {
            st.emit_for_venue(cid, &venue, "edge_ops", &format!("Created DSGVO Art. 6(1)(f) legal hold #{id}"));
            (StatusCode::CREATED, Json(json!({ "ok": true, "hold_id": id, "clip_sha3_256": sha }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_apply_wifi_preset(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<ApplyWifiPresetInput>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    match st.pool.write(|db| {
        let venue = db.get_edge_wifi_node_venue(cid, inp.node_id)?;
        if !session.allowed_venues.is_empty() { check_venue_store(&session, &venue)?; }
        Ok((db.apply_wifi_tuning_preset(cid, &inp)?, venue))
    }) {
        Ok((profile, venue)) => {
            st.emit_for_venue(cid, &venue, "edge_ops", &format!("Saved Wi-Fi tuning profile '{}' for node #{} (config-only — export snippet to apply on router)", profile.preset_slug, profile.node_id));
            (StatusCode::OK, Json(json!({ "ok": true, "applied_on_hardware": false, "export_required": true, "profile": profile }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_edge_export_wifi_config(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(node_id): AxumPath<i64>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::Technician) {
        return json_err(StatusCode::FORBIDDEN, "Edge Ops Wi-Fi Config requires Owner, Manager, or Technician role");
    }
    let cid = session.active_company_id;
    if let Err(r) = require_mod(&st, cid, "venue-edge-ops") { return r; }
    let res = st.pool.read(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_edge_wifi_node_venue(cid, node_id)?;
            check_venue_store(&session, &venue)?;
        }
        let edge = db.edge_ops_overview(cid, None)?;
        let tuning = db.edge_tuning_overview(cid)?;
        let node = edge.wifi_nodes.into_iter().find(|n| n.id == node_id);
        let prof = tuning.wifi_tuning_profiles.into_iter().find(|p| p.node_id == node_id);
        Ok((node, prof))
    });
    match res {
        Ok((Some(node), Some(p))) => {
            let safe_venue = clean_cfg_token(&node.venue_name);
            let safe_radsec = clean_cfg_token(&p.eduroam_radsec_host);
            let safe_cc = clean_cfg_token(&p.country_code);
            let safe_qdisc = clean_cfg_token(&p.sqm_qdisc);
            let safe_diffserv = clean_cfg_token(&p.sqm_diffserv);
            let safe_preset = clean_cfg_token(&p.preset_slug);
            let snippet = match node.vendor.as_str() {
                "mikrotik" => format!(
                    "# MikroTik RouterOS v7 Dry-Run Snippet ({safe_venue} — preset: {safe_preset})\n\
                     /interface/wifi/channel set [find band~\"2ghz\"] width={}mhz\n\
                     /interface/wifi/channel set [find band~\"5ghz\"] width={}mhz skip-dfs-channels=10min-cac\n\
                     /interface/wifi/configuration set [find] country={safe_cc} tx-power={}\n\
                     /interface/wifi/access-list add signal-range={}..-120 action=reject\n\
                     /queue/type add name=statera-cake kind={safe_qdisc} cake-diffserv={safe_diffserv} cake-nat=yes\n\
                     # Instrument VLAN {} air-gapped={}\n\
                     # eduroam 802.1X={} radsec={safe_radsec}",
                    p.bw_2g_mhz, p.bw_5g_mhz, p.tx_power_5g_dbm, p.min_rssi_kick_dbm,
                    p.instrument_vlan_id, p.instrument_vlan_airgapped, p.eduroam_enabled
                ),
                "openwrt" => format!(
                    "# OpenWrt UCI Dry-Run Snippet ({safe_venue} — preset: {safe_preset})\n\
                     uci set wireless.radio0.htmode='HT{}'\n\
                     uci set wireless.radio1.htmode='HE{}'\n\
                     uci set wireless.radio1.txpower='{}'\n\
                     uci set sqm.eth1.qdisc='{safe_qdisc}'\n\
                     uci set sqm.eth1.script='layer_cake.qos'\n\
                     # min-rssi kick {} dBm via usteer/dawn · mDNS reflector={}",
                    p.bw_2g_mhz, p.bw_5g_mhz, p.tx_power_5g_dbm, p.min_rssi_kick_dbm, p.mdns_reflector_enabled
                ),
                _ => format!(
                    "# Vendor '{}' Dry-Run Profile ({safe_venue} — preset: {safe_preset})\n\
                     # 2.4GHz={}MHz ({}dBm) | 5GHz={}MHz ({}dBm, DFS={}) | MinRSSI={}dBm | SQM={safe_qdisc} {safe_diffserv} | AirGapVLAN={} | eduroam={}\n\
                     # Degraded knobs: {:?}",
                    clean_cfg_token(&node.vendor), p.bw_2g_mhz, p.tx_power_2g_dbm,
                    p.bw_5g_mhz, p.tx_power_5g_dbm, p.dfs_enabled, p.min_rssi_kick_dbm,
                    p.instrument_vlan_airgapped, p.eduroam_enabled, p.degraded_knobs
                ),
            };
            (StatusCode::OK, Json(json!({ "ok": true, "vendor": node.vendor, "config_sha3": p.desired_config_sha3, "degraded_knobs": p.degraded_knobs, "dry_run_snippet": snippet }))).into_response()
        }
        Ok(_) => json_err(StatusCode::NOT_FOUND, "Wi-Fi node or tuning profile not found"),
        Err(e) => store_err_response(&e),
    }
}

fn guard_science_access(st: &AppState, session: &statera_store::auth::AuthenticatedSession) -> Result<u64, axum::response::Response> {
    enforce_cedar(session, Action::OperateLabSafety, false)?;
    crate::web::auth::deny_venue_scoped(session, "Science Lab OS")?;
    let cid = session.active_company_id;
    require_mod(st, cid, "science-lab-ops")?;
    Ok(cid)
}

async fn api_sci_overview(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    match st.pool.read(|db| db.science_lab_overview(cid)) {
        Ok(ov) => (StatusCode::OK, Json(json!({ "ok": true, "overview": ov }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_upsert_experiment(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut inp): Json<UpsertExperimentInput>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    if inp.eln_code.trim().is_empty() {
        inp.eln_code = format!("ELN-{}", chrono::Utc::now().timestamp_millis());
    }
    inp.author_email = session.user_email;
    match st.pool.write(|db| db.upsert_sci_experiment(cid, &inp)) {
        Ok(id) => {
            st.emit_for(cid, "science_lab", &format!("Saved ELN experiment {}", inp.eln_code));
            (StatusCode::OK, Json(json!({ "ok": true, "experiment_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_sign_experiment(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    // 4-eyes integrity: witness identity is ALWAYS stamped from the authenticated session, never request body.
    let witness = session.user_email;
    match st.pool.write(|db| db.sign_sci_experiment(cid, id, &witness)) {
        Ok(seal) => (StatusCode::OK, Json(json!({ "ok": true, "experiment_id": id, "status": "signed_locked", "content_sha3_256": seal }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_book_instrument(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(mut inp): Json<CreateSciBookingInput>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    if inp.user_email.trim().is_empty() {
        inp.user_email = session.user_email;
    }
    if inp.slot_start_utc.trim().is_empty() || inp.slot_end_utc.trim().is_empty() {
        let now = chrono::Utc::now();
        let mins = inp.billable_minutes.clamp(15, 24 * 60);
        inp.slot_start_utc = now.to_rfc3339();
        inp.slot_end_utc = (now + chrono::Duration::minutes(mins)).to_rfc3339();
    }
    match st.pool.write(|db| db.book_sci_instrument(cid, &inp)) {
        Ok((id, cents)) => {
            st.emit_for(cid, "science_lab", &format!("Booked instrument {}", inp.instrument_ref));
            (StatusCode::CREATED, Json(json!({ "ok": true, "booking_id": id, "total_cents": cents }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_upsert_chemical(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertChemicalInput>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    match st.pool.write(|db| db.upsert_sci_chemical_lot(cid, &inp)) {
        Ok((id, warnings)) => (StatusCode::CREATED, Json(json!({ "ok": true, "chemical_id": id, "trgs510_warnings": warnings }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_gefahrstoff_csv(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    match st.pool.read(|db| db.science_lab_overview(cid)) {
        Ok(ov) => {
            let mut csv = String::from("substance_name,cas_number,signal_word,ghs_pictograms,h_statements,cmr_category,wgk_class,trgs510_class,quantity,quantity_band,work_area,sds_ref,expires_at\n");
            for c in ov.chemicals {
                let qty = format!("{} {}", c.quantity_value, c.quantity_unit);
                let _ = writeln!(
                    csv,
                    "{},{},{},{},{},{},{},{},{},{},{},{},{}",
                    csv_cell(&c.substance_name), csv_cell(&c.cas_number), csv_cell(&c.signal_word),
                    csv_cell(&c.ghs_pictograms.join(";")), csv_cell(&c.h_statements.join(";")),
                    csv_cell(&c.cmr_category), csv_cell(&c.wgk_class), csv_cell(&c.trgs510_storage_class),
                    csv_cell(&qty), csv_cell(&c.quantity_band), csv_cell(&c.work_area),
                    csv_cell(&c.sds_document_ref), csv_cell(&c.expires_at)
                );
            }
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=\"gefahrstoffkataster-gefstoffv-6-12.csv\""),
                ],
                csv,
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_upsert_sample(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertSampleInput>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    match st.pool.write(|db| db.upsert_sci_sample_aliquot(cid, &inp)) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "sample_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_autosort_dataset(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<AutoSortDatasetInput>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    match st.pool.write(|db| db.autosort_sci_dataset(cid, &inp)) {
        Ok((id, dec)) => (StatusCode::CREATED, Json(json!({ "ok": true, "dataset_id": id, "decision": dec }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_dataset_manifest(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<i64>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    match st.pool.read(|db| db.get_sci_dataset_run(cid, id)) {
        Ok(Some(run)) => (StatusCode::OK, Json(json!({
            "@context": "https://w3id.org/ro/crate/1.1/context",
            "statera_schema": "x_sci.fair_ro_crate_v1",
            "dfg_gwp_leitlinie_17_retention_until": run.retention_until,
            "run": run
        }))).into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Dataset run not found"),
        Err(e) => store_err_response(&e),
    }
}

async fn api_sci_register_hook(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<RegisterSciHookInput>,
) -> impl IntoResponse {
    let cid = match guard_science_access(&st, &session) { Ok(c) => c, Err(r) => return r };
    match st.pool.write(|db| db.register_sci_extension_hook(cid, &inp)) {
        Ok(id) => (StatusCode::CREATED, Json(json!({ "ok": true, "hook_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

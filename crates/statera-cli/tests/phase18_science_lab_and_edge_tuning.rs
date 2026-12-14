//! Phase 18 (`v0.6.0`) integration tests:
//! 1. 50 `ML-DSA-65`-signed cartridges (incl. 8 Science Lab & Campus Edge packs).
//! 2. Pro local CCTV alert toggles (local-only VLM guard, cooldown guard, Art. 6(1)(f) legal holds).
//! 3. Unified multi-venue & university campus Wi-Fi RF/QoS tuning (2.4 GHz <= 20 MHz guard,
//!    5 presets incl. `research_lab_airgap` + `eduroam`, dry-run vendor config export).
//! 4. Opt-in `science-lab-ops`: immutable SHA3-256 ELN locking, `OpenIRIS` safety-briefing gate,
//!    German `GefStoffV` § 6 Abs. 12 CSV + `TRGS 510` conflict check, `.czi`/`.lif` auto-sorting +
//!    RO-Crate FAIR `manifest.json`, future `x_sci.*` hook slots, MCP tools & `403` module gate.

mod common;

use std::path::PathBuf;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::modules::find_module;
use statera_store::cutover::verify_signed_cartridges_dir;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase18_science_lab_cctv_alert_toggles_wifi_tuning_and_50_cartridges() {
    assert!(find_module("science-lab-ops").is_some());
    let cartridges_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("repo root")
        .join("cartridges");
    let sig_rep = verify_signed_cartridges_dir(&cartridges_dir).expect("verify 50 cartridges");
    assert!(sig_rep.all_valid, "all 50 ML-DSA-65 signatures must verify");
    assert!(sig_rep.total_verified >= 50, "expected >=50 signed cartridges, got {}", sig_rep.total_verified);

    let ws = TempWorkspace::new("p18-science-edge-v060");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "venue-edge-ops", true, false).expect("enable edge");
        db.set_company_module(1, "science-lab-ops", true, false).expect("enable science");
    }
    let state = AppState::open(ws.db_path.clone(), "sec-p18".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let cookie = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let hdr = [("cookie", cookie.as_str())];

    // 1. Pro CCTV Alert Toggles: cloud VLM blocked, local VLM allowed, Legal Hold requires incident_ref
    let (st_cloud, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/alerts/rules",
        &hdr,
        Some(json!({ "camera_id": 1, "zone_name": "cloud_test", "vlm_verify_enabled": true, "vlm_endpoint_local": "https://api.openai.com/v1/chat" })),
    )
    .await;
    assert_eq!(st_cloud, StatusCode::BAD_REQUEST, "cloud VLM endpoint must be blocked under DSGVO");

    let (st_local, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/alerts/rules",
        &hdr,
        Some(json!({ "camera_id": 1, "zone_name": "gate_vlm", "vlm_verify_enabled": true, "vlm_endpoint_local": "http://127.0.0.1:11434/api/generate", "alert_cooldown_sec": 60 })),
    )
    .await;
    assert_eq!(st_local, StatusCode::OK);

    let (st_lh_bad, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/legal-holds",
        &hdr,
        Some(json!({ "camera_id": 1, "incident_ref": "" })),
    )
    .await;
    assert_eq!(st_lh_bad, StatusCode::BAD_REQUEST, "legal hold without incident_ref must fail");

    let (st_lh_ok, lh_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/legal-holds",
        &hdr,
        Some(json!({ "camera_id": 1, "incident_ref": "POL-BER-2026-555" })),
    )
    .await;
    assert_eq!(st_lh_ok, StatusCode::CREATED, "{lh_raw}");

    // 2. Unified Wi-Fi Tuning: 2.4 GHz 40 MHz blocked, research_lab_airgap preset + MikroTik export
    let (st_40, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/wifi/tuning/apply",
        &hdr,
        Some(json!({ "node_id": 1, "preset_slug": "restaurant_pos_guest", "bw_2g_mhz_override": 40 })),
    )
    .await;
    assert_eq!(st_40, StatusCode::BAD_REQUEST, "2.4 GHz 40 MHz must be blocked");

    let (st_tune, tune_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/wifi/tuning/apply",
        &hdr,
        Some(json!({ "node_id": 1, "preset_slug": "research_lab_airgap", "eduroam_radsec_host": "radsec.lab.de" })),
    )
    .await;
    assert_eq!(st_tune, StatusCode::OK, "{tune_raw}");
    let tune_j: Value = serde_json::from_str(&tune_raw).expect("tune json");
    assert_eq!(tune_j["profile"]["instrument_vlan_airgapped"], true);

    let (st_exp, exp_raw, _) = send_req(&app, Method::GET, "/api/v3/edge/wifi/tuning/1/export", &hdr, None).await;
    assert_eq!(st_exp, StatusCode::OK, "{exp_raw}");
    assert!(exp_raw.contains("dry_run_snippet"));

    // 3. Science Lab OS: ELN immutable lock, OpenIRIS safety gate, GefStoffV CSV + TRGS 510 conflict, auto-sort + RO-Crate
    let (st_eln, eln_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/science/experiments",
        &hdr,
        Some(json!({ "eln_code": "ELN-TEST-99", "title": "Confocal Calibration Run", "project_ref": "DFG-SFB1444", "body_markdown": "Laser aligned." })),
    )
    .await;
    assert_eq!(st_eln, StatusCode::OK, "{eln_raw}");
    let eln_id = serde_json::from_str::<Value>(&eln_raw).expect("eln")["experiment_id"].as_i64().expect("id");

    // Same-user self-witnessing MUST be blocked even if body passes another witness_email
    let (st_self_sign, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/science/experiments/{eln_id}/sign"),
        &hdr,
        Some(json!({ "witness_email": "pi@uni.de" })),
    )
    .await;
    assert_eq!(st_self_sign, StatusCode::FORBIDDEN, "author must not self-witness own ELN");

    // Genuine 4-eyes witness lock from a second authenticated user (Manager/PI)
    let mgr_cookie = passkey_login_cookie(&app, &ws.db_path, "manager@statera.demo", Some(1)).await;
    let mgr_hdr = [("cookie", mgr_cookie.as_str())];
    let (st_sign, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/science/experiments/{eln_id}/sign"),
        &mgr_hdr,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_sign, StatusCode::OK);

    let (st_edit_locked, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/science/experiments",
        &hdr,
        Some(json!({ "eln_code": "ELN-TEST-99", "title": "Tampered Title" })),
    )
    .await;
    assert_eq!(st_edit_locked, StatusCode::BAD_REQUEST, "signed_locked ELN cannot be modified");

    let (st_unsafe, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/science/bookings",
        &hdr,
        Some(json!({ "instrument_ref": "ZEISS-LSM980", "user_email": "u@uni.de", "grant_ref": "DFG-1", "safety_briefing_ok": false, "slot_start_utc": "2026-12-16T09:00:00Z", "slot_end_utc": "2026-12-16T10:00:00Z" })),
    )
    .await;
    assert_eq!(st_unsafe, StatusCode::BAD_REQUEST, "unbriefed booking must be blocked");

    // TRGS 510 conflict: add class 5.1A oxidizer to Flammables Cabinet A1 (contains class 3 Ethanol)
    let (st_chem, chem_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/science/chemicals",
        &hdr,
        Some(json!({ "substance_name": "Hydrogen Peroxide 30%", "trgs510_storage_class": "5.1A", "work_area": "Flammables Cabinet A1 (Optics Lab 101)" })),
    )
    .await;
    assert_eq!(st_chem, StatusCode::CREATED, "{chem_raw}");
    let chem_j: Value = serde_json::from_str(&chem_raw).expect("chem");
    assert!(chem_j["trgs510_warnings"].as_array().is_some_and(|a| !a.is_empty()), "must flag TRGS 510 conflict");

    let (st_csv, csv_raw, _) = send_req(&app, Method::GET, "/api/v3/science/gefahrstoffkataster.csv", &hdr, None).await;
    assert_eq!(st_csv, StatusCode::OK);
    assert!(csv_raw.contains("substance_name,cas_number") && csv_raw.contains("Ethanol"));

    // Auto-sort tagged .czi + download RO-Crate manifest
    let (st_as, as_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/science/datasets/autosort",
        &hdr,
        Some(json!({ "instrument_ref": "ZEISS-LSM980", "original_filename": "[G:DFG-SFB1444][S:SMP-01]_run.czi", "size_bytes": 123_456 })),
    )
    .await;
    assert_eq!(st_as, StatusCode::CREATED, "{as_raw}");
    let as_j: Value = serde_json::from_str(&as_raw).expect("as");
    let ds_id = as_j["dataset_id"].as_i64().expect("ds_id");
    assert_eq!(as_j["decision"]["ingest_state"], "sorted");

    let (st_mf, mf_raw, _) = send_req(&app, Method::GET, &format!("/api/v3/science/datasets/{ds_id}/manifest.json"), &hdr, None).await;
    assert_eq!(st_mf, StatusCode::OK, "{mf_raw}");
    assert!(mf_raw.contains("https://w3id.org/ro/crate/1.1/context"));

    // MCP tools + module toggle 403 isolation
    let (st_mcp, mcp_raw, _) = send_req(&app, Method::POST, "/api/v3/mcp", &hdr, Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))).await;
    assert_eq!(st_mcp, StatusCode::OK);
    assert!(mcp_raw.contains("statera_science_lab") && mcp_raw.contains("statera_edge_tuning"));

    let (st_off, _, _) = send_req(&app, Method::POST, "/api/v3/modules/science-lab-ops/toggle", &hdr, Some(json!({ "enabled": false }))).await;
    assert_eq!(st_off, StatusCode::OK);
    let (st_403, _, _) = send_req(&app, Method::GET, "/api/v3/science/overview", &hdr, None).await;
    assert_eq!(st_403, StatusCode::FORBIDDEN);
}

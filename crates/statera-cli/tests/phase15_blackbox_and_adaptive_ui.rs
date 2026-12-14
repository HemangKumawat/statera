//! Phase 15 Integration Tests — Opt-In Voice Blackbox (RAM-only ±1h + 30s pre/post),
//! Cross-Computer Synced Auto-Snapping Adaptive Surfaces, Live LAN Sync & PWA App Shell.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::blackbox_ring::sanitize_request_path;
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase15_voice_blackbox_ram_ring_adaptive_surfaces_and_pwa_sync() {
    // 0. Adversarial path sanitization test (query secrets & token segments stripped before RAM)
    assert_eq!(
        sanitize_request_path("/enroll/secret-token-xyz?api_key=12345"),
        "/enroll/:redacted"
    );
    assert_eq!(
        sanitize_request_path("/api/v3/sync/status?token=leak"),
        "/api/v3/sync/status"
    );

    let ws = TempWorkspace::new("p15-blackbox-adaptive");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "voice-blackbox", true, false).expect("enable opt-in blackbox");
        db.upsert_auth_user("waiter@statera.demo", "Waiter", Role::WaiterPos, None, &[1])
            .expect("waiter");
    }
    let state = AppState::open(
        ws.db_path.clone(),
        "sec-p15".to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("state");
    let app = build_router(state);

    // 1. Installable Desktop/Mobile PWA App Shell public assets
    let (m_st, m_body, _) = send_req(&app, Method::GET, "/manifest.webmanifest", &[], None).await;
    assert_eq!(m_st, StatusCode::OK);
    let manifest: Value = serde_json::from_str(&m_body).expect("manifest json");
    assert_eq!(manifest["display"], "standalone");
    assert_eq!(
        send_req(&app, Method::GET, "/sw.js", &[], None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        send_req(&app, Method::GET, "/icon.svg", &[], None).await.0,
        StatusCode::OK
    );

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];
    let waiter_hdr = [("cookie", waiter_ck.as_str())];

    // 2. RAM-only diagnostic ring populates on normal traffic with ZERO SQLite blackbox rows written
    let (boot_st, boot_body, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &waiter_hdr, None).await;
    assert_eq!(boot_st, StatusCode::OK, "{boot_body}");
    let waiter_boot: Value = serde_json::from_str(&boot_body).expect("waiter boot");
    let waiter_mods = waiter_boot["modules"]["enabled_ids"].as_array().expect("enabled_ids");
    assert!(
        waiter_mods.iter().any(|v| v == "voice-blackbox"),
        "waiter should receive opt-in voice-blackbox module when enabled"
    );

    let (st_code, st_body, _) = send_req(&app, Method::GET, "/api/v3/blackbox/status", &owner_hdr, None).await;
    assert_eq!(st_code, StatusCode::OK, "{st_body}");
    let status_j: Value = serde_json::from_str(&st_body).expect("status json");
    assert_eq!(status_j["module_enabled"], true);
    assert_eq!(status_j["ring"]["ram_only"], true);
    assert_eq!(status_j["ring"]["ssd_writes_idle"], 0);
    assert!(status_j["ring"]["entry_count"].as_u64().unwrap_or(0) >= 1);

    let (list0_st, list0_body, _) = send_req(&app, Method::GET, "/api/v3/blackbox/reports", &owner_hdr, None).await;
    assert_eq!(list0_st, StatusCode::OK);
    let list0_j: Value = serde_json::from_str(&list0_body).expect("list0");
    assert_eq!(list0_j["reports"].as_array().expect("arr").len(), 0);

    // 3. Even floor staff (WaiterPos) can submit a voice blackbox report (30s pre/post + ±1h logs)
    let (sub_st, sub_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/blackbox/reports",
        &waiter_hdr,
        Some(json!({
            "category": "feature",
            "title": "Table 4 button should be larger on ultrawide POS",
            "transcript": "When I tap table 4 on the wide screen, please snap the check pane closer",
            "route": "pos",
            "viewport": { "width": 3440, "height": 1440, "aspectLabel": "21:9", "tier": "superwide" },
            "replay_mode": "rrweb",
            "replay_json": "[{\"type\":4,\"timestamp\":1000},{\"type\":2,\"timestamp\":2000}]",
            "pre_client_logs": [{ "kind": "route", "summary": "Navigated to /pos" }]
        })),
    )
    .await;
    assert_eq!(sub_st, StatusCode::CREATED, "{sub_body}");
    let sub_j: Value = serde_json::from_str(&sub_body).expect("sub json");
    let report_id = sub_j["id"].as_u64().expect("report id");
    assert!(sub_j["pre_server_log_count"].as_u64().unwrap_or(0) >= 1);

    // Trigger post-click server activity: Waiter's own request IS captured, while Owner's admin
    // request MUST NOT leak into Waiter's post-click RAM watcher (Pass-8 D-P0-2 isolation).
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/banks/drivers", &owner_hdr, None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/sync/status", &waiter_hdr, None).await.0,
        StatusCode::OK
    );
    // Attach post-click client RAM logs
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            &format!("/api/v3/blackbox/reports/{report_id}/post-logs"),
            &waiter_hdr,
            Some(json!({ "post_client_logs": [{ "kind": "action", "summary": "Tapped table 4" }] })),
        )
        .await
        .0,
        StatusCode::OK
    );

    let (get_st, get_body, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/blackbox/reports/{report_id}"),
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(get_st, StatusCode::OK, "{get_body}");
    let get_j: Value = serde_json::from_str(&get_body).expect("detail json");
    let post_srv = get_j["report"]["post_server_logs"]
        .as_array()
        .expect("post_server_logs");
    assert!(
        post_srv.iter().any(|e| e["path"] == "/api/v3/sync/status"),
        "post-click 1h RAM watcher should capture waiter's own subsequent requests: {get_body}"
    );
    assert!(
        !post_srv.iter().any(|e| e["path"] == "/api/v3/banks/drivers"),
        "post-click 1h RAM watcher MUST NOT leak Owner's requests into Waiter's report: {get_body}"
    );
    assert_eq!(
        get_j["report"]["post_client_logs"].as_array().expect("post_client_logs").len(),
        1
    );

    // 4. Cross-computer synced draggable Bento / Adaptive Surface persistence + RBAC
    let sample_surface = json!({
        "schema_version": "statera.adaptive.v1",
        "layouts": { "superwide": [{ "i": "revenue", "x": 0, "y": 0, "w": 12, "h": 6 }] },
        "blocks": [{ "id": "custom_kpi", "type": "metric_tile", "title": "Ultrawide KPI", "props": { "value": "42" } }]
    });
    assert_eq!(
        send_req(
            &app,
            Method::PUT,
            "/api/v3/ui/surfaces/overview",
            &waiter_hdr,
            Some(json!({ "scope": "company", "surface": sample_surface })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (put_st, put_body, _) = send_req(
        &app,
        Method::PUT,
        "/api/v3/ui/surfaces/overview",
        &owner_hdr,
        Some(json!({ "scope": "user", "surface": sample_surface })),
    )
    .await;
    assert_eq!(put_st, StatusCode::OK, "{put_body}");
    let (surf_st, surf_body, _) = send_req(&app, Method::GET, "/api/v3/ui/surfaces/overview", &owner_hdr, None).await;
    assert_eq!(surf_st, StatusCode::OK, "{surf_body}");
    let surf_j: Value = serde_json::from_str(&surf_body).expect("surf json");
    assert_eq!(
        surf_j["surface"]["surface"]["layouts"]["superwide"][0]["w"],
        12
    );

    // 5. Live Multi-Computer LAN Sync status endpoint
    let (sync_st, sync_body, _) = send_req(&app, Method::GET, "/api/v3/sync/status", &owner_hdr, None).await;
    assert_eq!(sync_st, StatusCode::OK, "{sync_body}");
    let sync_j: Value = serde_json::from_str(&sync_body).expect("sync json");
    assert_eq!(sync_j["pwa_installable"], true);
    assert_eq!(sync_j["ledger_tip_ok"], true);
    assert!(sync_j["sync_seq"].as_u64().unwrap_or(0) >= 2);
    assert!(sync_j["lan_urls"].is_array());

    // 6. AI-Native MCP tools for blackbox reports & adaptive UI catalog
    let (mcp_cat_st, mcp_cat_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/mcp",
        &owner_hdr,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": { "name": "statera_adaptive_surface", "arguments": { "action": "catalog" } }
        })),
    )
    .await;
    assert_eq!(mcp_cat_st, StatusCode::OK, "{mcp_cat_body}");
    assert!(mcp_cat_body.contains("statera.adaptive.v1"));

    let (mcp_bb_st, mcp_bb_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/mcp",
        &owner_hdr,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": { "name": "statera_blackbox_reports", "arguments": { "action": "triage", "report_id": report_id, "status": "triaged" } }
        })),
    )
    .await;
    assert_eq!(mcp_bb_st, StatusCode::OK, "{mcp_bb_body}");
    assert!(mcp_bb_body.contains("triaged"));

    // 7. Disabling the opt-in `voice-blackbox` module blocks capture & removes it from bootstrap
    let (tog_st, tog_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/voice-blackbox/toggle",
        &owner_hdr,
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(tog_st, StatusCode::OK, "{tog_body}");
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/blackbox/reports",
            &waiter_hdr,
            Some(json!({ "title": "Should be blocked when module disabled" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

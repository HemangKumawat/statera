//! Phase 25 Integration Tests — Clean-Slate Modular Isolation & In-Built GitHub / Plugin Server App Store:
//! 1. Fresh hospitality launch enables ONLY the 5 calm restaurant essentials (`core-ledger`,
//!    `inbox-crm`, `hospitality-pos`, `reservations-host`, `banquet-events`) — ZERO Science Labs,
//!    ZERO CCTV/Wi-Fi, ZERO NGOs, ZERO Voice Blackbox, ZERO Social Autopilot, ZERO Delivery bleed.
//! 2. Fresh minimal/SKR03 launch enables ONLY `core-ledger` (+ `inbox-crm` for SKR03).
//! 3. Any separate modules can be freely combined (`hospitality-pos` + `science-lab-ops` +
//!    `venue-edge-ops`), each adding its own dedicated route (`science`, `edge`), and cleanly
//!    removed with immediate route & API isolation (`403`).
//! 4. In-built App Store registry supports live/custom GitHub & self-hosted HTTPS server URLs,
//!    strictly rejects SSRF/HTTP/private hosts, blocks non-admin remote fetches, and supports
//!    1-click dependency auto-enable (`enable_dependencies: true`) for Ring-2 cartridges.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase25_clean_slate_isolation_arbitrary_combination_and_app_store_guards() {
    // 1. Fresh SKR03 / Minimal companies have zero vertical bleed
    {
        let mut min_db = StateraDb::open_in_memory().expect("mem");
        min_db.init_company("Solo Books GmbH", "DE", "minimal", "DE111").expect("init minimal");
        let ov = min_db.list_company_modules(1).expect("ov");
        assert!(ov.enabled_ids.iter().any(|m| m == "core-ledger"));
        assert!(!ov.enabled_ids.iter().any(|m| m == "hospitality-pos" || m == "science-lab-ops" || m == "venue-edge-ops" || m == "ngo-funds-grants"));
    }

    // 2. Fresh Hospitality workspace starts calm (5 core modules only; opt-in APIs return 403!)
    let ws = TempWorkspace::new("p25-clean-store");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("waiter-p25@statera.demo", "Waiter", Role::WaiterPos, None, &[1]).expect("waiter");
        db.create_passkey_invite(
            1,
            "vlab-p25@statera.demo",
            "Venue LabTech",
            Role::LabTechnician,
            &[1],
            &["Lindenhof Gartenhaus".to_owned()],
            "owner@statera.demo",
            24,
        )
        .expect("venue lab tech");
    }
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p25".to_owned(), FiscalMode::DevSandbox, false).expect("state"),
    );
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let mgr_ck = passkey_login_cookie(&app, &ws.db_path, "manager@statera.demo", Some(1)).await;
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter-p25@statera.demo", Some(1)).await;
    let vlab_ck = passkey_login_cookie(&app, &ws.db_path, "vlab-p25@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];
    let mgr_h = [("cookie", mgr_ck.as_str())];
    let waiter_h = [("cookie", waiter_ck.as_str())];
    let vlab_h = [("cookie", vlab_ck.as_str())];

    let (boot_st, boot_raw, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &owner_h, None).await;
    assert_eq!(boot_st, StatusCode::OK, "{boot_raw}");
    let boot: Value = serde_json::from_str(&boot_raw).expect("boot json");
    let enabled: Vec<&str> = boot["modules"]["enabled_ids"].as_array().expect("enabled_ids").iter().filter_map(Value::as_str).collect();
    assert_eq!(enabled, vec!["core-ledger", "inbox-crm", "hospitality-pos", "reservations-host", "banquet-events"]);
    let routes: Vec<&str> = boot["modules"]["allowed_routes"].as_array().expect("routes").iter().filter_map(Value::as_str).collect();
    assert!(routes.contains(&"apps") && routes.contains(&"pos") && routes.contains(&"banquet"));
    assert!(!routes.contains(&"science") && !routes.contains(&"edge") && !routes.contains(&"ngo") && !routes.contains(&"marketing"));

    // All un-installed vertical APIs MUST fail closed with 403!
    for blocked in [
        "/api/v3/science/overview",
        "/api/v3/edge/overview",
        "/api/v3/social-autopilot/overview",
        "/api/v3/reputation/overview",
        "/api/v3/delivery/overview",
        "/api/v3/ngo/overview",
        "/api/v3/ngo/donations",
    ] {
        assert_eq!(
            send_req(&app, Method::GET, blocked, &owner_h, None).await.0,
            StatusCode::FORBIDDEN,
            "uninstalled module route {blocked} must return 403 on fresh hospitality launch"
        );
    }

    // 3. Freely combine separate apps: add Science Lab OS + CCTV & Wi-Fi onto Hospitality!
    for mid in ["science-lab-ops", "venue-edge-ops"] {
        let (st, body, _) = send_req(&app, Method::POST, &format!("/api/v3/modules/{mid}/toggle"), &owner_h, Some(json!({ "enabled": true }))).await;
        assert_eq!(st, StatusCode::OK, "enable {mid}: {body}");
    }
    assert_eq!(send_req(&app, Method::GET, "/api/v3/science/overview", &owner_h, None).await.0, StatusCode::OK);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/edge/overview", &owner_h, None).await.0, StatusCode::OK);
    let (_, combined_raw, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &owner_h, None).await;
    let combined_boot: Value = serde_json::from_str(&combined_raw).expect("combined boot");
    let combined_routes: Vec<&str> = combined_boot["modules"]["allowed_routes"].as_array().expect("r2").iter().filter_map(Value::as_str).collect();
    assert!(combined_routes.contains(&"pos") && combined_routes.contains(&"science") && combined_routes.contains(&"edge"));

    // Uninstall Science Lab OS -> `science` vanishes & 403s immediately while `pos` & `edge` stay active
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/science-lab-ops/toggle", &owner_h, Some(json!({ "enabled": false }))).await.0,
        StatusCode::OK
    );
    assert_eq!(send_req(&app, Method::GET, "/api/v3/science/overview", &owner_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/edge/overview", &owner_h, None).await.0, StatusCode::OK);

    // 4. App Store Cartridge install with `enable_dependencies: true` atomically enables prerequisite module
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/cartridges/install", &owner_h, Some(json!({ "slug": "ngo-donors-skr42", "enable_dependencies": false }))).await.0,
        StatusCode::CONFLICT,
        "without enable_dependencies, missing required_module must return 409 Conflict"
    );
    let (dep_st, dep_body, _) = send_req(
        &app, Method::POST, "/api/v3/modules/cartridges/install", &owner_h,
        Some(json!({ "slug": "ngo-donors-skr42", "enable_dependencies": true })),
    ).await;
    assert_eq!(dep_st, StatusCode::OK, "install with auto-deps: {dep_body}");
    assert_eq!(send_req(&app, Method::GET, "/api/v3/ngo/donations", &owner_h, None).await.0, StatusCode::OK);

    // 5. Remote Plugin Server & GitHub Store SSRF + RBAC guards
    let (reg_st, reg_raw, _) = send_req(&app, Method::GET, "/api/v3/modules/registry?q=sci", &owner_h, None).await;
    assert_eq!(reg_st, StatusCode::OK, "{reg_raw}");
    let reg_j: Value = serde_json::from_str(&reg_raw).expect("reg");
    assert_eq!(reg_j["live"], false);
    assert!(reg_j["entries"].as_array().expect("entries").iter().all(|e| e["manifest_url"].as_str().unwrap_or("").starts_with("https://")));

    // Non-admin (waiter) cannot trigger outbound remote plugin registry fetch
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/modules/registry?source=https://plugins.example.de/registry.toml", &waiter_h, None).await.0,
        StatusCode::FORBIDDEN
    );
    // Private/loopback/HTTP plugin server URLs MUST be blocked (SSRF)
    for bad in [
        "/api/v3/modules/registry?source=http://127.0.0.1:8080/registry.toml",
        "/api/v3/modules/registry?source=https://169.254.169.254/latest/meta-data",
        "/api/v3/modules/registry?source=https://localhost/registry.toml",
    ] {
        assert_eq!(send_req(&app, Method::GET, bad, &owner_h, None).await.0, StatusCode::BAD_REQUEST, "must block SSRF {bad}");
    }
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/cartridges/install-url", &owner_h, Some(json!({ "url": "https://10.0.0.1/manifest.toml", "allow_community_unsigned": true }))).await.0,
        StatusCode::BAD_REQUEST,
        "allow_community_unsigned must NEVER bypass SSRF protection"
    );

    // 6. P0-2 / P1-3 Security regressions: Manager blocked from poisoning __plugin_sources__ (incl. whitespace & MCP!),
    //    and venue-scoped LabTechnician NEVER receives forbidden 'science' route in bootstrap.
    for path in ["/api/v3/ui/surfaces/__plugin_sources__", "/api/v3/ui/surfaces/%20__plugin_sources__"] {
        assert_eq!(
            send_req(&app, Method::PUT, path, &mgr_h, Some(json!({ "scope": "company", "surface": { "sources": [{ "label": "Evil", "url": "https://evil.example/registry.toml" }] } }))).await.0,
            StatusCode::FORBIDDEN,
            "Manager must NOT overwrite saved company plugin sources via {path}"
        );
    }
    assert_eq!(
        send_req(&app, Method::DELETE, "/api/v3/ui/surfaces/__plugin_sources__%20?scope=company", &mgr_h, None).await.0,
        StatusCode::FORBIDDEN,
        "Manager must NOT delete saved company plugin sources via whitespace-padded route"
    );
    assert_eq!(
        send_req(&app, Method::DELETE, "/api/v3/ui/surfaces/__plugin_sources__?scope=user", &owner_h, None).await.0,
        StatusCode::BAD_REQUEST,
        "DELETE __plugin_sources__ must require scope=company"
    );
    let (mcp_st, mcp_raw, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &mgr_h,
        Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "statera_adaptive_surface", "arguments": { "company_id": 1, "action": "save", "route": " __plugin_sources__ ", "scope": "company", "surface": { "sources": [] } } } })),
    ).await;
    assert_eq!(mcp_st, StatusCode::OK);
    assert_eq!(serde_json::from_str::<Value>(&mcp_raw).expect("mcp")["result"]["isError"], Value::Bool(true), "MCP must block __plugin_sources__ mutation");
    assert_eq!(
        send_req(&app, Method::PUT, "/api/v3/ui/surfaces/__plugin_sources__", &owner_h, Some(json!({ "scope": "user", "surface": { "sources": [] } }))).await.0,
        StatusCode::BAD_REQUEST,
        "__plugin_sources__ must reject user-scope shadowing"
    );
    assert_eq!(
        send_req(&app, Method::PUT, "/api/v3/ui/surfaces/__plugin_sources__", &owner_h, Some(json!({ "scope": "company", "surface": { "sources": [] } }))).await.0,
        StatusCode::OK,
        "Unscoped Owner may save company __plugin_sources__"
    );
    for transition_ip in ["https://[::ffff:0:127.0.0.1]/a", "https://[::ffff:0:1.1.1.1]/a", "https://[2002:0101:0101::1]/a", "https://[2002:7f00:0001::1]/a"] {
        assert!(statera_cli::egress::validate_egress_url(transition_ip, statera_cli::egress::EgressPolicy::PublicHttps).is_err(), "PublicHttps must reject {transition_ip}");
        assert!(statera_cli::egress::validate_egress_url(transition_ip, statera_cli::egress::EgressPolicy::LoopbackOnly).is_err(), "LoopbackOnly must reject {transition_ip}");
    }
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/science-lab-ops/toggle", &owner_h, Some(json!({ "enabled": true }))).await.0,
        StatusCode::OK
    );
    let (vlab_st, vlab_raw, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &vlab_h, None).await;
    assert_eq!(vlab_st, StatusCode::OK, "{vlab_raw}");
    let vlab_j: Value = serde_json::from_str(&vlab_raw).expect("vlab json");
    let vlab_routes: Vec<&str> = vlab_j["modules"]["allowed_routes"].as_array().expect("vlab routes").iter().filter_map(Value::as_str).collect();
    assert!(!vlab_routes.contains(&"science"), "venue-scoped LabTechnician must NOT receive forbidden 'science' route");
}

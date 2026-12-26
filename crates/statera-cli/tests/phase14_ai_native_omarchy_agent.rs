//! Phase 14 Integration Tests — DHH × Omarchy AI-Native Control Plane:
//! 1. Public `GET /llms.txt` & live company-filtered `GET /api/v1/agent/manifest.json`
//! 2. Remote HTTP JSON-RPC 2.0 MCP (`POST /api/v3/mcp`): `initialize`, `tools/list` (28 tools),
//!    `resources/list` (4 resources), `resources/read` (`statera://skills/statera`),
//!    universal `/json/2/` `statera_query` (core operational models + installed `x_*` cartridges),
//!    `statera_mutate_custom`, `statera_modules`, AND Cedar RBAC block on `WaiterPos`.
//! 3. Omarchy-style `materialize_and_link_skills` preserves user-owned skill folders/links.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::cli::agent_cli::materialize_and_link_skills;
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase14_ai_native_omarchy_mcp_manifest_and_skills_link() {
    let ws = TempWorkspace::new("p14-ai-native");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("waiter@statera.demo", "Waiter", Role::WaiterPos, None, &[1])
            .expect("waiter");
    }
    let state = AppState::open(ws.db_path.clone(), "sec-p14".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);

    // 1. Public /llms.txt is reachable without auth and advertises live MCP + manifest + Lean theorems
    let (llms_st, llms_body, _) = send_req(&app, Method::GET, "/llms.txt", &[], None).await;
    assert_eq!(llms_st, StatusCode::OK);
    assert!(llms_body.contains("/api/v3/mcp"));
    assert!(llms_body.contains("/api/v1/agent/manifest.json"));
    assert!(llms_body.contains(&statera_core::LEAN_THEOREMS.to_string()));

    // Unauthenticated /api/v1/agent/manifest.json and /api/v3/mcp MUST fail closed (401)
    assert_eq!(
        send_req(&app, Method::GET, "/api/v1/agent/manifest.json", &[], None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/mcp", &[], Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }))).await.0,
        StatusCode::UNAUTHORIZED
    );

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];

    // 2. Remote HTTP MCP initialize, tools/list (>= 28 tools) & resources/list (4 resources)
    let (init_status, init_body, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" })),
    ).await;
    assert_eq!(init_status, StatusCode::OK, "{init_body}");
    let init_j: Value = serde_json::from_str(&init_body).expect("init json");
    assert!(init_j["result"]["capabilities"]["resources"].is_object());

    let (tools_status, tools_body, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })),
    ).await;
    assert_eq!(tools_status, StatusCode::OK);
    let tools = serde_json::from_str::<Value>(&tools_body).expect("tools")["result"]["tools"].as_array().cloned().unwrap_or_default();
    assert!(tools.len() >= 28, "expected >= 28 MCP tools, got {}", tools.len());
    assert!(tools.iter().any(|t| t["name"] == "statera_query"));
    assert!(tools.iter().any(|t| t["name"] == "statera_modules"));
    assert!(
        !tools.iter().any(|t| t["name"] == "statera_ngo"),
        "statera_ngo must be filtered out when NGO modules are disabled"
    );

    let (res_list_status, res_list_body, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" })),
    ).await;
    assert_eq!(res_list_status, StatusCode::OK);
    let resources = serde_json::from_str::<Value>(&res_list_body).expect("res")["result"]["resources"].as_array().cloned().expect("arr");
    assert_eq!(resources.len(), 12);
    assert!(resources.iter().any(|r| r["uri"] == "statera://notes"));
    assert!(resources.iter().any(|r| r["uri"] == "statera://skills/raw-data-intake"));
    assert!(resources.iter().any(|r| r["uri"] == "statera://skills/accounting-tax"));
    assert!(!resources.iter().any(|r| r["uri"] == "statera://skills/meeting-crm"), "disabled meeting-crm skill must be hidden from resources/list");
    assert!(resources.iter().any(|r| r["uri"] == "statera://skills/agent-build-guide"));

    // Read embedded runtime skill directly from MCP resource (works with zero repo checkout!)
    let (skill_status, skill_body, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/read", "params": { "uri": "statera://skills/statera" } })),
    ).await;
    assert_eq!(skill_status, StatusCode::OK);
    let skill_txt = serde_json::from_str::<Value>(&skill_body).expect("skill")["result"]["contents"][0]["text"].as_str().unwrap_or("").to_owned();
    assert!(skill_txt.contains("name: statera") && skill_txt.contains("accounting-tax.md"));

    // 3. Install Hotel PMS extra cartridge via MCP `statera_modules`, mutate via `statera_mutate_custom`,
    //    query back via `statera_query`, AND confirm `/api/v1/agent/manifest.json` exposes its live `fields`!
    let (pms_install_st, pms_install_b, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({
            "jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": { "name": "statera_modules", "arguments": { "company_id": 1, "action": "install", "slug": "addon-hotel-pms" } }
        })),
    ).await;
    assert_eq!(pms_install_st, StatusCode::OK, "{pms_install_b}");

    let (mut_st, mut_b, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({
            "jsonrpc": "2.0", "id": 6, "method": "tools/call",
            "params": {
                "name": "statera_mutate_custom",
                "arguments": {
                    "company_id": 1, "model": "x_hotel.room_folio", "method": "create",
                    "vals": { "room_no": "305", "guest_name": "Dr. Hoffmann", "status": "checked_in" }
                }
            }
        })),
    ).await;
    assert_eq!(mut_st, StatusCode::OK, "{mut_b}");
    assert!(!serde_json::from_str::<Value>(&mut_b).expect("mut")["result"]["isError"].as_bool().unwrap_or(false));

    let (query_st, query_b, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": "statera_query", "arguments": { "company_id": 1, "model": "x_hotel.room_folio" } }
        })),
    ).await;
    assert_eq!(query_st, StatusCode::OK);
    let q_txt = serde_json::from_str::<Value>(&query_b).expect("q")["result"]["content"][0]["text"].as_str().unwrap_or("").to_owned();
    assert!(q_txt.contains("Dr. Hoffmann"), "statera_query must return created x_* record: {q_txt}");

    // Also query operational core model `pos.table` via MCP `statera_query`
    let (pos_st, pos_b, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &owner_hdr,
        Some(json!({
            "jsonrpc": "2.0", "id": 8, "method": "tools/call",
            "params": { "name": "statera_query", "arguments": { "company_id": 1, "model": "pos.table" } }
        })),
    ).await;
    assert_eq!(pos_st, StatusCode::OK);
    assert!(!serde_json::from_str::<Value>(&pos_b).expect("pos")["result"]["isError"].as_bool().unwrap_or(false));

    // Live manifest MUST include installed `addon-hotel-pms` with `room_no` field!
    let (man_st, man_b, _) = send_req(&app, Method::GET, "/api/v1/agent/manifest.json", &owner_hdr, None).await;
    assert_eq!(man_st, StatusCode::OK, "{man_b}");
    let man_j: Value = serde_json::from_str(&man_b).expect("man json");
    let carts = man_j["installed_cartridges"].as_array().expect("installed_cartridges");
    let pms = carts.iter().find(|c| c["slug"] == "addon-hotel-pms").expect("pms in manifest");
    assert!(pms["fields"].as_array().expect("fields").iter().any(|f| f == "room_no"));

    // 4. WaiterPos MUST be denied access to `/api/v3/mcp` (Cedar RBAC!)
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter@statera.demo", Some(1)).await;
    let waiter_hdr = [("cookie", waiter_ck.as_str())];
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/mcp", &waiter_hdr, Some(json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/list" }))).await.0,
        StatusCode::FORBIDDEN
    );

    // 5. Omarchy skills-link materializes embedded skills and NEVER clobbers a user's own skill folder!
    let tmp_skills = std::env::temp_dir().join(format!("statera-skills-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_skills);
    let src_dir = tmp_skills.join("src");
    let harness_dir = tmp_skills.join("claude-skills");
    std::fs::create_dir_all(harness_dir.join("statera-make-workflow")).expect("user dir");
    std::fs::write(harness_dir.join("statera-make-workflow/SKILL.md"), "USER_OWNED").expect("user file");

    let (linked, skipped) = materialize_and_link_skills(&src_dir, std::slice::from_ref(&harness_dir)).expect("skills-link");
    assert!(linked.iter().any(|p| p.ends_with("/statera")));
    assert!(linked.iter().any(|p| p.ends_with("/statera-make-cartridge")));
    assert!(skipped.iter().any(|p| p.ends_with("/statera-make-workflow")));
    assert_eq!(
        std::fs::read_to_string(harness_dir.join("statera-make-workflow/SKILL.md")).expect("keep user"),
        "USER_OWNED"
    );
    assert!(harness_dir.join("statera/SKILL.md").is_file());
    let _ = std::fs::remove_dir_all(&tmp_skills);
}

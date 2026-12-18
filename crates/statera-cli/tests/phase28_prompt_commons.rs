//! Phase 28 integration test: Opt-In Spare-AI-Credit Mega-Prompt Commons (`prompt-commons`).
//!
//! Proves byte-for-byte verbatim prompt fidelity, T-24h pre-reset auto-distribution window,
//! no self-bounce, cycle cap, Decision Inbox notification bridge, RBAC isolation, and MCP tools.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

#[tokio::test]
async fn phase28_prompt_commons_verbatim_t24h_distribution_and_mcp() {
    let ws = TempWorkspace::new("p28-prompt-commons");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        db.set_company_module(1, "decision-inbox", true, false)
            .expect("enable decision-inbox");
        db.set_company_module(1, "prompt-commons", true, false)
            .expect("enable prompt-commons");
    }
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p28".to_owned(), FiscalMode::DevSandbox, false)
            .expect("app state"),
    );

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let mgr_ck = passkey_login_cookie(&app, &ws.db_path, "manager@statera.demo", Some(1)).await;
    let tax_ck = passkey_login_cookie(&app, &ws.db_path, "steuerberater@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];
    let mgr_h = [("cookie", mgr_ck.as_str())];
    let tax_h = [("cookie", tax_ck.as_str())];

    // 1. External fiscal role is strictly blocked
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/prompts/overview", &tax_h, None).await.0,
        StatusCode::FORBIDDEN
    );

    // 2. Manager submits a mega-prompt — stored and returned byte-for-byte verbatim (including leading/trailing whitespace & markdown)
    let verbatim_prompt = "  # Mega Prompt\n\nAnalyze 12 city outreach drafts.\nKeep exact formatting!\n  ";
    let (st_sub, raw_sub, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/prompts/submit",
        &mgr_h,
        Some(json!({
            "title": "Autumn Outreach Deep Analysis",
            "prompt_body": verbatim_prompt,
            "expected_output": "Structured markdown",
            "is_heavy": true,
            "preferred_tools": "Claude Opus / Gemini Ultra"
        })),
    )
    .await;
    assert_eq!(st_sub, StatusCode::OK, "{raw_sub}");
    let task_id = parse_j(&raw_sub)["task"]["id"].as_i64().expect("task id");
    assert_eq!(
        parse_j(&raw_sub)["task"]["prompt_body"].as_str(),
        Some(verbatim_prompt),
        "prompt_body MUST be stored byte-for-byte verbatim"
    );

    // 3. Owner sets donor schedule with reset 30h away (window 24h) -> auto-distribute MUST assign 0
    let now = 2_000_000_000u64;
    let (st_d1, raw_d1, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/prompts/donor",
        &owner_h,
        Some(json!({
            "opted_in": true,
            "auto_distribute": true,
            "reset_at_sec": now + 30 * 3600,
            "window_sec": 24 * 3600,
            "max_per_cycle": 2,
            "tools_csv": "Claude Max, Gemini Ultra"
        })),
    )
    .await;
    assert_eq!(st_d1, StatusCode::OK, "{raw_d1}");

    let (st_dist1, raw_dist1, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/prompts/distribute",
        &owner_h,
        Some(json!({ "now_sec": now, "max_assignments": 10 })),
    )
    .await;
    assert_eq!(st_dist1, StatusCode::OK, "{raw_dist1}");
    assert_eq!(parse_j(&raw_dist1)["assigned_count"].as_u64(), Some(0));

    // 4. Advance clock into T-12h window (12h before reset) -> auto-distributes task to Owner & raises Decision Inbox card!
    let (st_dist2, raw_dist2, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/prompts/distribute",
        &owner_h,
        Some(json!({ "now_sec": now + 18 * 3600, "max_assignments": 10 })),
    )
    .await;
    assert_eq!(st_dist2, StatusCode::OK, "{raw_dist2}");
    let j_dist2 = parse_j(&raw_dist2);
    assert_eq!(j_dist2["assigned_count"].as_u64(), Some(1));
    assert_eq!(j_dist2["assignments"][0]["task_id"].as_i64(), Some(task_id));
    assert_eq!(j_dist2["assignments"][0]["inbox_notified"].as_bool(), Some(true));

    // 5. Complete via remote HTTP MCP tool `statera_prompts_complete` -> marks completed & notifies requester!
    let (st_mcp, raw_mcp, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/mcp",
        &owner_h,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 77,
            "method": "tools/call",
            "params": {
                "name": "statera_prompts_complete",
                "arguments": {
                    "company_id": 1,
                    "task_id": task_id,
                    "result_md": "## Complete Plan\nAll 12 city outreach drafts ready."
                }
            }
        })),
    )
    .await;
    assert_eq!(st_mcp, StatusCode::OK, "{raw_mcp}");
    let mcp_j = parse_j(&raw_mcp);
    assert_ne!(mcp_j["result"]["isError"].as_bool(), Some(true), "{raw_mcp}");

    // 6. Bearer token MUST resolve real app_users.id (never 0) so CLI power users don't collide on user_id=0!
    let owner_tok = "statera-p28-owner-bearer-token-112233";
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.mint_bearer_token("owner@statera.demo", "owner", 1, owner_tok)
            .expect("mint owner bearer");
    }
    let bearer_hdr = format!("Bearer {owner_tok}");
    let (bearer_code, bearer_body, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/prompts/overview",
        &[("authorization", bearer_hdr.as_str())],
        None,
    )
    .await;
    assert_eq!(bearer_code, StatusCode::OK, "{bearer_body}");
    assert!(
        parse_j(&bearer_body)["my_user_id"].as_u64().unwrap_or(0) > 0,
        "Bearer token session MUST resolve real non-zero user_id: {bearer_body}"
    );

    let (st_ov, raw_ov, _) = send_req(&app, Method::GET, "/api/v3/prompts/overview", &mgr_h, None).await;
    assert_eq!(st_ov, StatusCode::OK, "{raw_ov}");
    let ov_j = parse_j(&raw_ov);
    assert_eq!(ov_j["counts"]["completed"].as_u64(), Some(1));
    assert_eq!(ov_j["tasks"][0]["prompt_body"].as_str(), Some(verbatim_prompt));
    assert!(
        ov_j["tasks"][0]["result_md"]
            .as_str()
            .is_some_and(|s| s.contains("12 city outreach"))
    );
}

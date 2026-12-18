//! Phase 30 Integration Tests: Opt-In `statera-forge` Maintainer Control Plane Plugin
//! ("Statera Managing Statera"):
//! - Strictly hidden/denied (`403`) until enabled in App Store
//! - Live Ring 0/1/2 + Bank Driver compatibility matrix, active signed rulepack, OTA fleet, Lean counts
//! - Voice Blackbox -> Forge Roadmap 1-click idempotent promotion
//! - Lean-proved release promotion gate (`deny_unhealthy_canary`, `deny_unsigned`, `deny_version_regression`)
//! - Full GL + `ML-DSA-65` audit chain verification.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or_else(|e| panic!("invalid JSON ({e}): {body}"))
}

#[tokio::test]
async fn phase30_statera_forge_opt_in_control_plane_and_lean_release_gate() {
    let ws = TempWorkspace::new("phase30_statera_forge");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        let all_cids: Vec<u64> = db.list_companies().expect("companies").into_iter().map(|c| c.id).collect();
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &all_cids)
            .expect("owner");
    }

    let state = AppState::open(
        ws.db_path.clone(),
        "whsec_phase30_test_secret_32bytes".to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("state");
    let app = build_router(state);
    let owner_c = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_c.as_str())];

    // 1. Default disabled: normal businesses MUST receive 403 FORBIDDEN
    let (st_off, body_off, _) =
        send_req(&app, Method::GET, "/api/v3/forge/overview", &owner_h, None).await;
    assert_eq!(st_off, StatusCode::FORBIDDEN, "{body_off}");

    // 2. Enable `statera-forge` & `voice-blackbox` via Modules Manager
    let (st_en, body_en, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/statera-forge/toggle",
        &owner_h,
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(st_en, StatusCode::OK, "{body_en}");

    let (st_bb_en, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/voice-blackbox/toggle",
        &owner_h,
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(st_bb_en, StatusCode::OK);

    // 3. Overview aggregates Lean 4 metrics, Ring 0/1/2 + Bank Driver matrix, Rulepack & OTA Fleet
    let (st_ov, body_ov, _) =
        send_req(&app, Method::GET, "/api/v3/forge/overview", &owner_h, None).await;
    assert_eq!(st_ov, StatusCode::OK, "{body_ov}");
    let ov = parse_j(&body_ov);
    assert!(ov["forge"]["lean_proof_modules"].as_u64().unwrap_or(0) >= 50);
    assert!(ov["forge"]["lean_theorems"].as_u64().unwrap_or(0) >= 404);
    let matrix = ov["forge"]["module_matrix"].as_array().expect("matrix");
    assert!(matrix.iter().any(|m| m["id"] == "statera-forge" && m["compatible"] == true));
    assert!(matrix.iter().any(|m| m["kind"] == "bank_driver"));

    // 4. Voice Blackbox capture -> 1-click idempotent promotion to Forge Roadmap -> status advance
    let (st_rep, body_rep, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/blackbox/reports",
        &owner_h,
        Some(json!({
            "category": "bug",
            "title": "KDS ticket bell delayed on ultra-wide display",
            "transcript": "When clicking Fire Course on 34-inch monitor, bell sounds 2s late",
            "route": "pos"
        })),
    )
    .await;
    assert_eq!(st_rep, StatusCode::CREATED, "{body_rep}");
    let rep_id = parse_j(&body_rep)["id"].as_u64().expect("report id");

    let (st_pr1, body_pr1, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/promote-blackbox/{rep_id}"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(st_pr1, StatusCode::OK, "{body_pr1}");
    let pr1 = parse_j(&body_pr1);
    assert_eq!(pr1["created"], true);
    let item_id = pr1["item"]["id"].as_u64().expect("item id");

    // Re-promoting same Blackbox report is idempotent (created: false)
    let (st_pr2, body_pr2, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/promote-blackbox/{rep_id}"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(st_pr2, StatusCode::OK, "{body_pr2}");
    assert_eq!(parse_j(&body_pr2)["created"], false);

    let (move_status, move_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/roadmap/{item_id}/status"),
        &owner_h,
        Some(json!({ "status": "in_progress" })),
    )
    .await;
    assert_eq!(move_status, StatusCode::OK, "{move_body}");
    assert_eq!(parse_j(&move_body)["item"]["status"], "in_progress");

    // 5. Lean-Proved Release Promotion Gate
    let (stage_status, stage_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/forge/releases",
        &owner_h,
        Some(json!({
            "version": "0.9.0",
            "release_seq": 10,
            "min_core_api": 1,
            "signed_ml_dsa_65": true,
            "lean_verified": true,
            "notes": "DE 2027 compliance + Gutschein + Forge + Remote Desk"
        })),
    )
    .await;
    assert_eq!(stage_status, StatusCode::OK, "{stage_body}");
    let release_id = parse_j(&stage_body)["release"]["id"].as_u64().expect("release id");

    // Premature Ring 2 Stable promotion without Canary pass MUST be DENIED (409)
    let (st_deny_c, body_deny_c, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/releases/{release_id}/promote"),
        &owner_h,
        Some(json!({ "target_channel": "ring2_stable" })),
    )
    .await;
    assert_eq!(st_deny_c, StatusCode::CONFLICT, "{body_deny_c}");
    assert_eq!(parse_j(&body_deny_c)["decision"], "deny_unhealthy_canary");

    // Pass Canary soak -> Ring 2 Stable promotion ALLOWED!
    let (st_cp, body_cp, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/releases/{release_id}/canary-pass"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(st_cp, StatusCode::OK, "{body_cp}");

    let (promote_status, promote_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/releases/{release_id}/promote"),
        &owner_h,
        Some(json!({ "target_channel": "ring2_stable" })),
    )
    .await;
    assert_eq!(promote_status, StatusCode::OK, "{promote_body}");
    assert_eq!(parse_j(&promote_body)["decision"], "allow_promotion");

    // Version regression (seq 9 <= 10) MUST be DENIED
    let (st_reg_st, body_reg_st, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/forge/releases",
        &owner_h,
        Some(json!({
            "version": "0.8.9",
            "release_seq": 9,
            "signed_ml_dsa_65": true,
            "lean_verified": true
        })),
    )
    .await;
    assert_eq!(st_reg_st, StatusCode::OK, "{body_reg_st}");
    let downgrade_id = parse_j(&body_reg_st)["release"]["id"].as_u64().expect("downgrade id");
    let (st_reg_p, body_reg_p, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/releases/{downgrade_id}/promote"),
        &owner_h,
        Some(json!({ "target_channel": "ring0_canary" })),
    )
    .await;
    assert_eq!(st_reg_p, StatusCode::CONFLICT, "{body_reg_p}");
    assert_eq!(parse_j(&body_reg_p)["decision"], "deny_version_regression");

    // Unsigned release MUST be DENIED
    let (st_u_st, body_u_st, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/forge/releases",
        &owner_h,
        Some(json!({
            "version": "0.9.1-unsigned",
            "release_seq": 11,
            "signed_ml_dsa_65": false,
            "lean_verified": true
        })),
    )
    .await;
    assert_eq!(st_u_st, StatusCode::OK, "{body_u_st}");
    let u_id = parse_j(&body_u_st)["release"]["id"].as_u64().expect("u id");
    let (st_u_p, body_u_p, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/forge/releases/{u_id}/promote"),
        &owner_h,
        Some(json!({ "target_channel": "ring0_canary" })),
    )
    .await;
    assert_eq!(st_u_p, StatusCode::CONFLICT, "{body_u_p}");
    assert_eq!(parse_j(&body_u_p)["decision"], "deny_unsigned");

    // Verify full double-entry GL + ML-DSA-65 audit chain integrity
    let db = StateraDb::open(&ws.db_path).expect("db");
    assert!(db.verify_all().expect("verify").ok);
}

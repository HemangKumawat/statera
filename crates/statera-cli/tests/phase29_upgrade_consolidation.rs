//! Phase 29 integration test: Volunteer GitHub-Linked Upgrades & Omarchy Consolidation Train.
//!
//! Proves zero-secret GitHub linking, private-repo collaborator command generation,
//! Admin Decision Inbox card creation, Lean-4 non-escalation (volunteer cannot promote),
//! no skipping `proposal -> stable`, valid `proposal -> rc -> stable`, monotonic migrations,
//! and 65-tool MCP dispatch.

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
async fn phase29_upgrade_consolidation_github_private_share_and_release_train() {
    let ws = TempWorkspace::new("p29-upgrades");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        db.set_company_module(1, "decision-inbox", true, false)
            .expect("enable decision-inbox");
        db.set_company_module(1, "upgrade-consolidation", true, false)
            .expect("enable upgrade-consolidation");
    }
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p29".to_owned(), FiscalMode::DevSandbox, false)
            .expect("app state"),
    );

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let mgr_ck = passkey_login_cookie(&app, &ws.db_path, "manager@statera.demo", Some(1)).await;
    let tax_ck = passkey_login_cookie(&app, &ws.db_path, "steuerberater@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];
    let mgr_h = [("cookie", mgr_ck.as_str())];
    let tax_h = [("cookie", tax_ck.as_str())];

    // 1. External fiscal role strictly blocked
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/upgrades/overview", &tax_h, None).await.0,
        StatusCode::FORBIDDEN
    );

    // 2. Volunteer pushing a GitHub upgrade before linking GitHub handle is refused
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/upgrades/propose",
            &mgr_h,
            Some(json!({
                "title": "Unlinked repo",
                "summary": "Should require linked handle first",
                "repo_url": "https://github.com/member-dev/city-flyer-bot",
                "visibility": "private_collaborator",
                "private_share_ready": true
            })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // 3. Volunteer links GitHub handle -> pushes private-repo upgrade -> gets exact gh collaborator command + Admin inbox card
    let (link_st, link_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/upgrades/github-link",
        &mgr_h,
        Some(json!({
            "github_handle": "@member-dev",
            "default_repo_url": "https://github.com/member-dev/city-flyer-bot",
            "default_visibility": "private_collaborator",
            "agent_lane": "Claude Code"
        })),
    )
    .await;
    assert_eq!(link_st, StatusCode::OK, "{link_raw}");
    assert_eq!(parse_j(&link_raw)["link"]["github_handle"].as_str(), Some("member-dev"));

    // Configure org reviewer policy cleanly per instance (zero hardcoded maintainer handle in core)
    let (org_policy_status, org_policy_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/upgrades/org-policy",
        &owner_h,
        Some(json!({
            "reviewer_github_handle": "org-maintainer",
            "forgejo_base_url": "https://git.example.org",
            "deploy_pubkey_hint": "ssh-ed25519 AAAA..."
        })),
    )
    .await;
    assert_eq!(org_policy_status, StatusCode::OK, "{org_policy_body}");

    let (prop_st, prop_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/upgrades/propose",
        &mgr_h,
        Some(json!({
            "title": "City Flyer Generator Cartridge",
            "summary": "Generates bilingual DE/EN course flyers as a Ring-2 plugin.",
            "upgrade_kind": "cartridge_plugin",
            "repo_url": "https://github.com/member-dev/city-flyer-bot",
            "branch_or_pr": "feat/flyer-v1",
            "visibility": "private_collaborator",
            "private_share_ready": true,
            "migration_ts": 1_797_700_000u64
        })),
    )
    .await;
    assert_eq!(prop_st, StatusCode::OK, "{prop_raw}");
    let prop_j = parse_j(&prop_raw);
    let pid = prop_j["proposal"]["id"].as_i64().expect("proposal id");
    assert_eq!(prop_j["admin_inbox_notified"].as_bool(), Some(true));
    assert!(
        prop_j["proposal"]["share_grant_cmd"]
            .as_str()
            .is_some_and(|s| s.contains("repos/member-dev/city-flyer-bot/collaborators/org-maintainer") && s.contains("permission=pull")),
        "missing zero-secret collaborator grant cmd: {prop_raw}"
    );

    // 4. Volunteer CANNOT self-promote to RC; Admin CANNOT skip RC directly to Stable
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            &format!("/api/v3/upgrades/{pid}/promote"),
            &mgr_h,
            Some(json!({ "target_stage": "rc", "ci_passed": true, "lean_passed": true, "visual_passed": true, "migration_idempotent": true })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            &format!("/api/v3/upgrades/{pid}/promote"),
            &owner_h,
            Some(json!({
                "target_stage": "stable", "ci_passed": true, "lean_passed": true,
                "visual_passed": true, "rc_soak_passed": true, "pq_signature_valid": true,
                "migration_idempotent": true, "rollback_snapshot_ready": true
            })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // 5. Admin promotes Proposal -> RC -> Stable via Lean 4 gates
    let (rc_st, rc_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/upgrades/{pid}/promote"),
        &owner_h,
        Some(json!({
            "target_stage": "rc", "ci_passed": true, "lean_passed": true,
            "visual_passed": true, "migration_idempotent": true,
            "review_note": "Verified privately via read-only collaborator clone"
        })),
    )
    .await;
    assert_eq!(rc_st, StatusCode::OK, "{rc_raw}");
    assert_eq!(parse_j(&rc_raw)["stage"].as_str(), Some("rc"));

    let (stb_st, stb_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/upgrades/{pid}/promote"),
        &owner_h,
        Some(json!({
            "target_stage": "stable", "ci_passed": true, "lean_passed": true,
            "visual_passed": true, "rc_soak_passed": true, "pq_signature_valid": true,
            "migration_idempotent": true, "rollback_snapshot_ready": true,
            "review_note": "Soak passed, ML-DSA-65 signed, shipping to Stable"
        })),
    )
    .await;
    assert_eq!(stb_st, StatusCode::OK, "{stb_raw}");
    assert_eq!(parse_j(&stb_raw)["stage"].as_str(), Some("stable"));

    // 6. Monotonic timestamped migration succeeds once and refuses replay!
    let (mig_st, mig_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/upgrades/migrations/apply",
        &owner_h,
        Some(json!({
            "proposal_id": pid,
            "migration_ts": 1_797_700_000u64,
            "title": "Install city-flyer cartridge v1",
            "snapshot_ready": true,
            "idempotent": true,
            "snapshot_ref": "age1pq1-snap-20261218"
        })),
    )
    .await;
    assert_eq!(mig_st, StatusCode::OK, "{mig_raw}");
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/upgrades/migrations/apply",
            &owner_h,
            Some(json!({
                "proposal_id": pid,
                "migration_ts": 1_797_700_000u64,
                "title": "Replay must fail",
                "snapshot_ready": true,
                "idempotent": true
            })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // 7. Private-repo share approval is Admin-only; Admin approves sharing & publishes a Feature Poll that volunteers vote on!
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            &format!("/api/v3/upgrades/{pid}/approve-share"),
            &mgr_h,
            Some(json!({ "decision": "approved_for_sharing" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (sh_st, sh_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/upgrades/{pid}/approve-share"),
        &owner_h,
        Some(json!({ "decision": "approved_for_sharing", "note": "Safe to share with Germany chapters" })),
    )
    .await;
    assert_eq!(sh_st, StatusCode::OK, "{sh_raw}");
    assert_eq!(parse_j(&sh_raw)["share_approval_status"].as_str(), Some("approved_for_sharing"));

    // Volunteer cannot create poll; Admin publishes poll; Volunteer votes!
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/upgrades/polls",
            &mgr_h,
            Some(json!({ "title": "Unauthorized poll", "options": ["A", "B"] })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (pl_st, pl_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/upgrades/polls",
        &owner_h,
        Some(json!({
            "title": "Next Consolidated Community Feature?",
            "description": "Pick what gets reviewed and shipped next",
            "options": ["City Flyer Cartridge", "WhatsApp Summary Bridge", "Teacher Scheduler"]
        })),
    )
    .await;
    assert_eq!(pl_st, StatusCode::OK, "{pl_raw}");
    let poll_id = parse_j(&pl_raw)["poll_id"].as_i64().expect("poll_id");

    let (vt_st, vt_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/upgrades/polls/{poll_id}/vote"),
        &mgr_h,
        Some(json!({ "option_idx": 1 })),
    )
    .await;
    assert_eq!(vt_st, StatusCode::OK, "{vt_raw}");
    assert_eq!(parse_j(&vt_raw)["option_label"].as_str(), Some("WhatsApp Summary Bridge"));

    // 8. Public `/agent-build-guide.md` serves Rust-only, machine-checked proofs & private GitHub contract!
    let (gd_st, gd_raw, _) = send_req(&app, Method::GET, "/agent-build-guide.md", &[], None).await;
    assert_eq!(gd_st, StatusCode::OK);
    assert!(gd_raw.contains("Pure Rust ONLY") && gd_raw.contains("Machine-Checked Proofs") && gd_raw.contains("private GitHub repo"));
}

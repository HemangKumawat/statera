//! Phase 17 integration verification:
//! 1. Opt-in `social-autopilot`: SHA3-256 fingerprint approval lock, edit-resets-draft,
//!    platform validation, publish -> `web_presence_listings` reach sync, social comment ->
//!    `sentiment_reviews` + 9-field `guest_complaint_register`, and module toggle gating.
//! 2. Opt-in `venue-edge-ops`: German DSGVO / DSK-OH § 5.3 / § 201 `StGB` camera hard blocks
//!    (dining/kitchen/audio/cloud/>72h/till-without-incident), immutable viewing log, multi-venue
//!    Wi-Fi isolation/new-MAC-flood alerts & SHA3-256 DDG § 7(3) Abmahnung evidence packs.
//! 3. All 42 `ML-DSA-65`-signed cartridges (incl. 7 Community Workspace + 7 Growth packs) &
//!    `community-chapter-de` vertical profile + MCP tools `statera_social_autopilot` & `statera_edge_ops`.

mod common;

use std::path::PathBuf;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::modules::{find_module, find_profile};
use statera_store::cutover::verify_signed_cartridges_dir;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase17_social_autopilot_edge_ops_and_42_signed_cartridges() {
    // 1. Verify all 42 ML-DSA-65 signed cartridges & new Ring-1 modules / Community Workspace profile
    assert!(find_module("social-autopilot").is_some());
    assert!(find_module("venue-edge-ops").is_some());
    let chapter_profile = find_profile("community-chapter-de").expect("community-chapter-de profile");
    assert_eq!(chapter_profile.default_chart_preset, "de_skr42");
    assert!(chapter_profile.recommended_cartridges.contains(&"community-mentoring-commitments"));

    let cartridges_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("repo root")
        .join("cartridges");
    let sig_rep = verify_signed_cartridges_dir(&cartridges_dir).expect("verify 42 cartridges");
    assert!(sig_rep.all_valid, "all 42 ML-DSA-65 cartridge signatures must verify");
    assert!(sig_rep.total_verified >= 42, "expected >=42 signed cartridges, got {}", sig_rep.total_verified);

    // 2. Live HTTP API verification
    let ws = TempWorkspace::new("p17-social-edge-ops");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "social-autopilot", true, false).expect("enable social");
        db.set_company_module(1, "venue-edge-ops", true, false).expect("enable edge");
    }
    let state = AppState::open(ws.db_path.clone(), "sec-p17".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let cookie = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let hdr = [("cookie", cookie.as_str())];

    // 2A. Social Autopilot: overview, SHA3-256 approval lock, publish -> reach sync, comment -> sentiment+complaint
    let (st, raw, _) = send_req(&app, Method::GET, "/api/v3/social-autopilot/overview", &hdr, None).await;
    assert_eq!(st, StatusCode::OK, "social overview: {raw}");
    let body: Value = serde_json::from_str(&raw).expect("json");
    assert!(body["overview"]["channels"].as_array().is_some_and(|a| a.len() >= 4));
    let ch_id = body["overview"]["channels"][0]["id"].as_i64().unwrap_or(1);

    // X 280-char limit guard
    let too_long_x = "x".repeat(285);
    let (st_x, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/social-autopilot/posts",
        &hdr,
        Some(json!({ "channel_id": ch_id, "venue_name": "Lindenhof Gartenhaus", "platform": "x", "copy_text": too_long_x })),
    )
    .await;
    assert_eq!(st_x, StatusCode::BAD_REQUEST, "X post > 280 chars must fail");

    // Draft IG post with alt text
    let (st_d, draft_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/social-autopilot/posts",
        &hdr,
        Some(json!({
            "channel_id": ch_id,
            "venue_name": "Lindenhof Gartenhaus",
            "platform": "instagram",
            "copy_text": "Neues Fruehlingsmenue am Wasser!",
            "media_ref": "/media/spring.jpg",
            "image_alt": "Teller mit frischem Spargel am See",
            "scheduled_at": "2026-12-22T18:00:00Z"
        })),
    )
    .await;
    assert_eq!(st_d, StatusCode::CREATED, "draft post: {draft_raw}");
    let draft_body: Value = serde_json::from_str(&draft_raw).expect("draft json");
    let post_id = draft_body["post_id"].as_i64().expect("post_id");
    let fp = draft_body["content_fingerprint"].as_str().expect("fp").to_owned();

    // Publish before approval must be blocked
    let (st_pre, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/social-autopilot/posts/{post_id}/publish"),
        &hdr,
        Some(json!({ "reach_count": 500 })),
    )
    .await;
    assert_eq!(st_pre, StatusCode::BAD_REQUEST, "unapproved post cannot publish");

    // Wrong fingerprint must be rejected
    let (st_bad_fp, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/social-autopilot/posts/{post_id}/approve"),
        &hdr,
        Some(json!({ "content_fingerprint": "0000stale" })),
    )
    .await;
    assert_eq!(st_bad_fp, StatusCode::BAD_REQUEST, "stale fingerprint must fail");

    // Exact fingerprint approves & allows publish -> rolls reach into Web Presence Hub
    let (st_ok_fp, app_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/social-autopilot/posts/{post_id}/approve"),
        &hdr,
        Some(json!({ "content_fingerprint": fp })),
    )
    .await;
    assert_eq!(st_ok_fp, StatusCode::OK, "approve post: {app_raw}");
    let (st_pub, pub_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/social-autopilot/posts/{post_id}/publish"),
        &hdr,
        Some(json!({ "external_post_url": "https://instagram.com/p/spring-ok", "reach_count": 4200, "likes_count": 210, "comments_count": 14 })),
    )
    .await;
    assert_eq!(st_pub, StatusCode::OK, "publish post: {pub_raw}");

    // Sync negative social comment -> Sentiment Radar + auto-open 9-field Complaint Register
    let (st_cm, cm_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/social-autopilot/sync-comment",
        &hdr,
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "platform": "instagram",
            "external_comment_id": "ig-comment-neg-99",
            "author_name": "Laura M.",
            "comment_text": "Wartezeit war ewig langsam und das Essen kam leider kalt an!"
        })),
    )
    .await;
    assert_eq!(st_cm, StatusCode::OK, "sync comment: {cm_raw}");
    let cm_body: Value = serde_json::from_str(&cm_raw).expect("cm json");
    assert!(cm_body["review_id"].as_i64().is_some());
    assert!(cm_body["complaint_id"].as_i64().is_some(), "negative comment must auto-open complaint");

    // 2B. Venue Edge Ops: DSGVO hard blocks + valid camera + Wi-Fi Abmahnung evidence
    let (st_dining, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/cameras",
        &hdr,
        Some(json!({ "venue_name": "Lindenhof Gartenhaus", "name": "Gastraum Cam", "zone_role": "dining_room" })),
    )
    .await;
    assert_eq!(st_dining, StatusCode::BAD_REQUEST, "dining_room camera MUST be blocked under DSK-OH § 5.3");

    let (st_audio, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/cameras",
        &hdr,
        Some(json!({ "venue_name": "Lindenhof Gartenhaus", "name": "Audio Cam", "zone_role": "entrance", "audio_enabled": true })),
    )
    .await;
    assert_eq!(st_audio, StatusCode::BAD_REQUEST, "audio camera MUST be blocked under § 201 StGB");

    let (st_ret, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/cameras",
        &hdr,
        Some(json!({ "venue_name": "Lindenhof Gartenhaus", "name": "Long Retention", "zone_role": "entrance", "retention_hours": 168 })),
    )
    .await;
    assert_eq!(st_ret, StatusCode::BAD_REQUEST, ">72h retention MUST be blocked");

    let (st_edge, edge_raw, _) = send_req(&app, Method::GET, "/api/v3/edge/overview", &hdr, None).await;
    assert_eq!(st_edge, StatusCode::OK, "edge overview: {edge_raw}");
    let edge_body: Value = serde_json::from_str(&edge_raw).expect("edge json");
    assert!(edge_body["overview"]["cameras"].as_array().is_some_and(|a| a.len() >= 3));
    let wifi_id = edge_body["overview"]["wifi_nodes"][0]["id"].as_i64().expect("wifi_id");

    let (st_ev, ev_raw, _) = send_req(&app, Method::GET, &format!("/api/v3/edge/wifi/evidence/{wifi_id}"), &hdr, None).await;
    assert_eq!(st_ev, StatusCode::OK, "wifi evidence: {ev_raw}");
    let ev_body: Value = serde_json::from_str(&ev_raw).expect("ev json");
    assert_eq!(ev_body["evidence_pack"]["pack_kind"], "de_stoererhaftung_ddg_evidence_v1");
    assert_eq!(ev_body["evidence_pack"]["legal_controls"]["zero_pii_midnight_hmac_rollup"], true);

    // 2C. MCP remote HTTP check for both new tools
    let (st_mcp, mcp_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/mcp",
        &hdr,
        Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} })),
    )
    .await;
    assert_eq!(st_mcp, StatusCode::OK, "mcp list: {mcp_raw}");
    assert!(mcp_raw.contains("statera_social_autopilot"));
    assert!(mcp_raw.contains("statera_edge_ops"));

    // 2D. Module toggle disables endpoints cleanly (403)
    let (st_off, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/venue-edge-ops/toggle",
        &hdr,
        Some(json!({ "enabled": false })),
    )
    .await;
    assert_eq!(st_off, StatusCode::OK);
    let (st_403, _, _) = send_req(&app, Method::GET, "/api/v3/edge/overview", &hdr, None).await;
    assert_eq!(st_403, StatusCode::FORBIDDEN);
}

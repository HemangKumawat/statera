//! Phase 16 Integration Tests — Opt-In Adaptive Sentiment Tracking & Consolidated
//! Agent-Scraped Web Presence / Event Pages / Reach Hub (`reputation-reach` module).

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase16_sentiment_radar_and_consolidated_web_presence_reach() {
    let ws = TempWorkspace::new("p16-reputation-reach");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "reputation-reach", true, false).expect("enable opt-in reputation");
    }
    let state = AppState::open(
        ws.db_path.clone(),
        "sec-p16".to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("state");
    let app = build_router(state);
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let hdr = [("cookie", owner_ck.as_str())];

    // 1. Seeded overview has restaurant aspect heatmap + consolidated reach card + EventInc drift
    let (ov_st, ov_body, _) = send_req(&app, Method::GET, "/api/v3/reputation/overview", &hdr, None).await;
    assert_eq!(ov_st, StatusCode::OK, "{ov_body}");
    let ov_j: Value = serde_json::from_str(&ov_body).expect("ov json");
    assert!(ov_j["overview"]["review_count"].as_u64().unwrap_or(0) >= 6);
    assert!(ov_j["overview"]["reach_card"]["total_places"].as_u64().unwrap_or(0) >= 7);
    assert!(ov_j["overview"]["reach_card"]["total_reach_30d"].as_u64().unwrap_or(0) > 100_000);
    assert!(ov_j["overview"]["reach_card"]["drift_alerts_count"].as_u64().unwrap_or(0) >= 1);
    let aspects = ov_j["overview"]["aspects"].as_array().expect("aspects");
    assert!(aspects.iter().any(|a| a["aspect"] == "food_quality"));
    assert!(aspects.iter().any(|a| a["aspect"] == "service_speed"));

    // 2. Idempotent review ingestion with bilingual aspect auto-scoring
    let (ing_st, ing_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/reputation/reviews/ingest",
        &hdr,
        Some(json!({
            "reviews": [
                {
                    "venue_name": "Lindenhof Gartenhaus",
                    "platform": "google_maps",
                    "external_id": "gmaps-p16-unique",
                    "author_name": "Anna Schmidt",
                    "rating_tenths": 50,
                    "review_text": "Amazing food and friendly staff, wonderful terrace view!",
                    "language": "en",
                    "scraped_by": "test-agent"
                },
                {
                    "venue_name": "Lindenhof Gartenhaus",
                    "platform": "google_maps",
                    "external_id": "gmaps-p16-unique",
                    "author_name": "Anna Schmidt",
                    "rating_tenths": 50,
                    "review_text": "Amazing food and friendly staff, wonderful terrace view!",
                    "language": "en",
                    "scraped_by": "test-agent"
                }
            ]
        })),
    )
    .await;
    assert_eq!(ing_st, StatusCode::CREATED, "{ing_body}");
    let ing_j: Value = serde_json::from_str(&ing_body).expect("ing json");
    let ids = ing_j["ids"].as_array().expect("ids");
    assert_eq!(ids[0], ids[1], "same (platform, external_id) must upsert idempotently");
    let rev_id = ids[0].as_u64().expect("rev id");

    // 3. Approve owner reply draft (draft-only)
    let (rep_st, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/reputation/reviews/{rev_id}/reply-draft"),
        &hdr,
        Some(json!({ "reply_draft": "Vielen Dank Anna, wir freuen uns auf Ihren nächsten Besuch!", "reply_status": "approved" })),
    )
    .await;
    assert_eq!(rep_st, StatusCode::OK);

    // 4. Agent upserts a newly scraped event page & triggers scrape job via MCP + HTTP
    let (up_st, up_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/reputation/presence/upsert",
        &hdr,
        Some(json!({
            "listing": {
                "venue_name": "Lindenhof Gartenhaus",
                "kind": "event_posting",
                "platform": "eventbrite",
                "title": "Summer Lakefront Jazz Dinner",
                "url": "https://eventbrite.de/e/lindenhof-jazz",
                "reach_30d": 12400,
                "impressions_30d": 22000,
                "clicks_30d": 640,
                "enquiries_30d": 85,
                "nap_hours_ok": true,
                "scraped_by": "mcp-scraper"
            }
        })),
    )
    .await;
    assert_eq!(up_st, StatusCode::CREATED, "{up_body}");

    let (scr_st, scr_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/reputation/presence/request-scrape",
        &hdr,
        Some(json!({ "venue_name": "Lindenhof Gartenhaus" })),
    )
    .await;
    assert_eq!(scr_st, StatusCode::CREATED, "{scr_body}");
    assert!(scr_body.contains("agent_note_id"));

    // 5. MCP tools `statera_sentiment` & `statera_web_presence`
    let (m1_st, m1_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/mcp",
        &hdr,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "tools/call",
            "params": { "name": "statera_sentiment", "arguments": { "action": "aspects_catalog", "preset": "hospitality" } }
        })),
    )
    .await;
    assert_eq!(m1_st, StatusCode::OK, "{m1_body}");
    assert!(m1_body.contains("food_quality"));

    let (m2_st, m2_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/mcp",
        &hdr,
        Some(json!({
            "jsonrpc": "2.0",
            "id": 22,
            "method": "tools/call",
            "params": { "name": "statera_web_presence", "arguments": { "action": "overview" } }
        })),
    )
    .await;
    assert_eq!(m2_st, StatusCode::OK, "{m2_body}");
    assert!(m2_body.contains("Summer Lakefront Jazz Dinner"));

    // 6. Disabling the opt-in `reputation-reach` module fails closed (403)
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/modules/reputation-reach/toggle",
            &hdr,
            Some(json!({ "enabled": false })),
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/reputation/overview", &hdr, None).await.0,
        StatusCode::FORBIDDEN
    );
}

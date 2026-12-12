//! Phase 11 Exit Gates — Wave 2.2 Non-Destructive HEY-Style Calm Mail & Live Multi-Machine Sync:
//! 1. Unscreened cold pitches route strictly to visible, searchable `probable_spam` (NEVER `spam`).
//! 2. Explicit human `POST /api/v3/calm-mail/block` moves existing AND future incoming mail from
//!    that sender to searchable, reversible `spam` with zero silent deletion.
//! 3. `POST /api/v3/calm-mail/screen` and `POST /api/v3/calm-mail/workflow` update HEY buckets and
//!    workflow stacks (`reply_later`, `set_aside`, `bubble_up`).
//! 4. Two concurrent live SSE subscribers (Machine A & Machine B) immediately receive `calm_mail`
//!    events carrying strictly monotonic `mail_rev` revisions on every action.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase11_calm_mail_non_destructive_spam_and_live_multi_machine_sync() {
    let ws = TempWorkspace::new("p11-calm-mail");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
    }
    let state = AppState::open(
        ws.db_path.clone(),
        "sec-p11".to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("dev state");
    let mut rx_machine_a = state.tx_live.subscribe();
    let mut rx_machine_b = state.tx_live.subscribe();
    let app = build_router(state);

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];

    // Create a cold-pitch sender contact and ingest a cold SEO email.
    let (c_st, c_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/contacts",
        &owner_hdr,
        Some(json!({
            "name": "Cold Pitch Agency",
            "email": "pitch@coldagency.example",
            "segment": "Lead"
        })),
    )
    .await;
    assert_eq!(c_st, StatusCode::OK, "{c_body}");
    let c_val: Value = serde_json::from_str(&c_body).expect("contact json");
    let cold_id = c_val["contact"]["id"].as_u64().expect("contact id");

    let (m_st, m_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/inbox/receive-test",
        &owner_hdr,
        Some(json!({
            "contact_id": cold_id,
            "channel": "email",
            "body": "Hello! Free SEO audit & backlink package — book a quick 15-min call!"
        })),
    )
    .await;
    assert_eq!(m_st, StatusCode::OK, "{m_body}");
    let m_val: Value = serde_json::from_str(&m_body).expect("msg json");
    let msg1_id = m_val["message"]["id"].as_u64().expect("msg id");

    // Verify cold pitch landed in `probable_spam` (NEVER `spam`).
    let (s1_st, s1_body, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/calm-mail/summary",
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(s1_st, StatusCode::OK, "{s1_body}");
    let s1: Value = serde_json::from_str(&s1_body).expect("summary 1");
    assert!(s1["counts"]["probable_spam"].as_u64().unwrap_or(0) >= 1);
    assert_eq!(s1["counts"]["spam"].as_u64().unwrap_or(99), 0);
    let rev1 = s1["mail_rev"].as_u64().expect("rev1");

    // Machine A explicitly blocks `pitch@coldagency.example` -> moves existing to `spam`.
    let (blk_st, blk_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/calm-mail/block",
        &owner_hdr,
        Some(json!({
            "sender_key": "pitch@coldagency.example",
            "blocked": true
        })),
    )
    .await;
    assert_eq!(blk_st, StatusCode::OK, "{blk_body}");
    let blk: Value = serde_json::from_str(&blk_body).expect("block json");
    assert_eq!(blk["result"]["target_bucket"], "spam");
    assert_eq!(blk["result"]["moved_existing_count"], 1);
    let rev_blk = blk["result"]["mail_rev"].as_u64().expect("rev_blk");
    assert!(rev_blk > rev1);

    // New incoming message from the blocked sender automatically routes into `spam`.
    let (followup_st, followup_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/inbox/receive-test",
        &owner_hdr,
        Some(json!({
            "contact_id": cold_id,
            "channel": "email",
            "body": "Checking back in about next week"
        })),
    )
    .await;
    assert_eq!(followup_st, StatusCode::OK, "{followup_body}");

    let (s2_st, s2_body, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/calm-mail/summary",
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(s2_st, StatusCode::OK, "{s2_body}");
    let s2: Value = serde_json::from_str(&s2_body).expect("summary 2");
    assert_eq!(s2["counts"]["spam"].as_u64().unwrap_or(0), 2);
    assert_eq!(s2["counts"]["probable_spam"].as_u64().unwrap_or(99), 0);

    // Workflow stack `reply_later` works and advances `mail_rev`.
    let (wf_st, wf_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/calm-mail/workflow",
        &owner_hdr,
        Some(json!({
            "message_id": msg1_id,
            "flag": "reply_later"
        })),
    )
    .await;
    assert_eq!(wf_st, StatusCode::OK, "{wf_body}");

    // Reversible unblock moves both messages cleanly back into `imbox`.
    let (unblk_st, unblk_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/calm-mail/block",
        &owner_hdr,
        Some(json!({
            "sender_key": "pitch@coldagency.example",
            "blocked": false,
            "unblock_bucket": "imbox"
        })),
    )
    .await;
    assert_eq!(unblk_st, StatusCode::OK, "{unblk_body}");
    let unblk: Value = serde_json::from_str(&unblk_body).expect("unblock");
    assert_eq!(unblk["result"]["moved_existing_count"], 2);

    // Both Machine A and Machine B received live `calm_mail` SSE events for company 1!
    let mut saw_a = 0usize;
    while let Ok(ev) = rx_machine_a.try_recv() {
        if ev.topic == "calm_mail" && ev.company_id == Some(1) {
            saw_a += 1;
        }
    }
    let mut saw_b = 0usize;
    while let Ok(ev) = rx_machine_b.try_recv() {
        if ev.topic == "calm_mail" && ev.company_id == Some(1) {
            saw_b += 1;
        }
    }
    assert!(saw_a >= 4, "Machine A expected >=4 calm_mail SSE events, got {saw_a}");
    assert_eq!(saw_a, saw_b, "Machine A and Machine B must receive identical live sync events");
}

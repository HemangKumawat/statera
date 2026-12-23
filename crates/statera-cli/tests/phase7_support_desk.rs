//! Phase 7 End-to-End Integration Tests: Ring-1 `SupportDesk`
//! (1-line `/w.js` + `/widget/{pk}` iframe, SQLite FTS5 + Live Menu/Tables Sync,
//! Contextual Follow-Up RAG, Closed-Loop Unanswered -> 1-Click Promote to FAQ,
//! 6-Digit OTP Gate + Live Booking Reschedule, AI->Human Escalation Monotonicity,
//! Host-Locked Custom Domain Portal, Agent Assist, and `$0/resolution` Deflection KPIs).

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_store::db::StateraDb;
use statera_store::slice9::{FiscalMode, NewTableReservation};

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn support_desk_end_to_end_widget_kb_otp_booking_escalation_and_portal() {
    let ws = TempWorkspace::new("support-desk");
    let mut db = StateraDb::open(&ws.db_path).expect("open db");
    db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
    db.set_company_module(1, "support-desk", true, true).expect("enable support-desk");
    let tables = db.list_pos_tables(1).expect("tables");
    let tid = tables.iter().find(|t| t.seats >= 4).expect("4-seat table").id;
    let res = db
        .book_pos_table(
            1,
            &NewTableReservation {
                table_id: tid,
                guest_name: "Elena Gast".to_owned(),
                guest_email: "elena@lindenhof-guest.de".to_owned(),
                guest_phone: "+49170123456".to_owned(),
                party_size: 4,
                res_date: "2029-06-15".to_owned(),
                start_time: "18:00".to_owned(),
                end_time: "20:00".to_owned(),
                notes: "Sonnenterrasse".to_owned(),
            },
        )
        .expect("seed guest table reservation");
    drop(db);

    let state = AppState::open(
        ws.db_path.clone(),
        "test-webhook-secret".to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("state");
    let app = build_router(state);
    let cookie = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;

    // 1. Admin overview & 1-click Live Statera Menu/Venues/Tables/Products Sync
    let (st_ov, ov_body, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/support/overview",
        &[("cookie", &cookie)],
        None,
    )
    .await;
    assert_eq!(st_ov, StatusCode::OK, "overview failed: {ov_body}");
    let ov: Value = serde_json::from_str(&ov_body).expect("ov json");
    let pk = ov["config"]["public_key"].as_str().expect("public_key").to_owned();
    let slug = ov["config"]["support_portal_slug"].as_str().expect("slug").to_owned();
    assert!(pk.starts_with("pk_st_"));

    let (st_sync, sync_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/support/kb/sync-live",
        &[("cookie", &cookie)],
        Some(json!({})),
    )
    .await;
    assert_eq!(st_sync, StatusCode::OK, "sync failed: {sync_body}");
    let sync_j: Value = serde_json::from_str(&sync_body).expect("sync json");
    assert!(sync_j["sync"]["docs_synced"].as_u64().unwrap_or(0) >= 3);

    // 2. Public 1-line `/w.js` loader & iframe-isolated `/widget/{pk}`
    let (st_js, js_body, _) = send_req(&app, Method::GET, "/w.js", &[], None).await;
    assert_eq!(st_js, StatusCode::OK);
    assert!(js_body.contains("statera-widget/v1"));
    assert!(js_body.contains("data-public-key"));

    let (st_ifr, ifr_body, _) =
        send_req(&app, Method::GET, &format!("/widget/{pk}"), &[], None).await;
    assert_eq!(st_ifr, StatusCode::OK);
    assert!(ifr_body.contains("6-stellige OTP-Bestätigung"));

    // 3. Grounded KB Q&A + contextual short follow-up + closed-loop Unanswered -> Promote to FAQ
    let (st_m1, m1_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/message"),
        &[],
        Some(json!({ "message": "Haben Sie vegane Gerichte und Allergene auf der Karte?", "page_url": "/menu" })),
    )
    .await;
    assert_eq!(st_m1, StatusCode::OK, "msg1 failed: {m1_body}");
    let m1: Value = serde_json::from_str(&m1_body).expect("m1 json");
    let sess_tok = m1["session_token"].as_str().expect("session_token").to_owned();
    assert_ne!(m1["citations"].as_array().expect("cites").len(), 0);

    let (st_unk, unk_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/message"),
        &[],
        Some(json!({ "session_token": sess_tok, "message": "Zebrakopter Landeplatz Tarif 99?" })),
    )
    .await;
    assert_eq!(st_unk, StatusCode::OK);
    let unk: Value = serde_json::from_str(&unk_body).expect("unk json");
    assert_eq!(unk["unanswered_logged"], Value::Bool(true));

    // Promote that unanswered question -> immediately answerable!
    let (_, refresh_body, _) = send_req(&app, Method::GET, "/api/v3/support/overview", &[("cookie", &cookie)], None).await;
    let refresh_j: Value = serde_json::from_str(&refresh_body).expect("refresh_j");
    let unans_id = refresh_j["unanswered"]
        .as_array()
        .expect("unanswered")
        .iter()
        .find(|u| u["question_text"].as_str().is_some_and(|s| s.contains("Zebrakopter")))
        .and_then(|u| u["id"].as_u64())
        .expect("queued unanswered id");
    let (st_prom, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/unanswered/{unans_id}/promote"),
        &[("cookie", &cookie)],
        Some(json!({ "title": "Zebrakopter Landeplatz", "answer_body": "Kein Landeplatz vorhanden — bitte Parkplatz Seestraße 1 nutzen.", "category": "Anfahrt" })),
    )
    .await;
    assert_eq!(st_prom, StatusCode::OK);

    let (_, m_after_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/message"),
        &[],
        Some(json!({ "session_token": sess_tok, "message": "Zebrakopter Landeplatz?" })),
    )
    .await;
    let m_after: Value = serde_json::from_str(&m_after_body).expect("m_after");
    assert_eq!(m_after["unanswered_logged"], Value::Bool(false));
    assert_ne!(m_after["citations"].as_array().expect("cites").len(), 0);

    // 4. Lean-Proved 6-Digit OTP Gate & Live Booking Reschedule!
    let (_, bk_unver_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/message"),
        &[],
        Some(json!({ "session_token": sess_tok, "message": "Move my booking to 20:00 please" })),
    )
    .await;
    let bk_unver: Value = serde_json::from_str(&bk_unver_body).expect("bk_unver");
    assert_eq!(bk_unver["needs_otp"], Value::Bool(true));

    // Direct reschedule MUST be denied (403) before OTP verification
    let (st_deny, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/booking/reschedule"),
        &[],
        Some(json!({
            "session_token": sess_tok,
            "reservation_id": res.id,
            "new_date": "2029-06-15",
            "new_start_time": "20:00",
            "new_end_time": "22:00",
        })),
    )
    .await;
    assert_eq!(st_deny, StatusCode::FORBIDDEN);

    // Request 6-digit OTP -> wrong code fails -> right code unlocks live reschedule!
    let (st_otp_req, otp_req_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/otp/request"),
        &[],
        Some(json!({ "session_token": sess_tok, "email": "elena@lindenhof-guest.de", "channel": "email" })),
    )
    .await;
    assert_eq!(st_otp_req, StatusCode::OK, "otp req: {otp_req_body}");
    let otp_req: Value = serde_json::from_str(&otp_req_body).expect("otp req");
    let code = otp_req["dev_code_echo"].as_str().expect("dev_code_echo").to_owned();

    let (_, bad_v_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/otp/verify"),
        &[],
        Some(json!({ "session_token": sess_tok, "code": "000000" })),
    )
    .await;
    let bad_v: Value = serde_json::from_str(&bad_v_body).expect("bad_v");
    if code != "000000" {
        assert_eq!(bad_v["verified"], Value::Bool(false));
    }

    let (st_good_v, good_v_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/otp/verify"),
        &[],
        Some(json!({ "session_token": sess_tok, "code": code })),
    )
    .await;
    assert_eq!(st_good_v, StatusCode::OK, "otp verify: {good_v_body}");
    let good_v: Value = serde_json::from_str(&good_v_body).expect("good_v");
    assert_eq!(good_v["verified"], Value::Bool(true));
    assert_eq!(good_v["bookings"].as_array().expect("bookings").len(), 1);

    let (st_resch, resch_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/booking/reschedule"),
        &[],
        Some(json!({
            "session_token": sess_tok,
            "reservation_id": res.id,
            "new_date": "2029-06-15",
            "new_start_time": "20:00",
            "new_end_time": "22:00",
        })),
    )
    .await;
    assert_eq!(st_resch, StatusCode::OK, "reschedule failed: {resch_body}");
    let resch: Value = serde_json::from_str(&resch_body).expect("resch");
    assert_eq!(resch["reservation"]["start_time"], "20:00");

    // 5. Mark resolved -> increments AI deflection & self-hosted savings; Escalation stops AI reply!
    let (st_res, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/resolve"),
        &[],
        Some(json!({ "session_token": sess_tok })),
    )
    .await;
    assert_eq!(st_res, StatusCode::OK);

    // Start a second session and escalate -> subsequent messages must NEVER auto-reply
    let (_, s2_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/escalate"),
        &[],
        Some(json!({ "reason": "Need banquet manager" })),
    )
    .await;
    let s2: Value = serde_json::from_str(&s2_body).expect("s2");
    let tok2 = s2["session_token"].as_str().expect("tok2").to_owned();
    let (_, after_esc_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/support/widget/{pk}/message"),
        &[],
        Some(json!({ "session_token": tok2, "message": "Are you still there?" })),
    )
    .await;
    let after_esc: Value = serde_json::from_str(&after_esc_body).expect("after_esc");
    assert_eq!(after_esc["action_taken"], "ai_skipped_escalated_or_disabled");
    assert_eq!(after_esc["reply"], "");

    // 6. Host-Locked Custom Domain Portal & Private Ticket OTP Isolation
    let (st_dom_v, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/support/domain/verify",
        &[("cookie", &cookie)],
        Some(json!({ "sandbox_confirm": true })),
    )
    .await;
    assert_eq!(st_dom_v, StatusCode::OK);

    // Host header wins; spoofed X-Tenant-Id is strictly ignored!
    let (st_host, host_body, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/support/portal/resolve",
        &[("host", "support.example.org"), ("x-tenant-id", "999")],
        None,
    )
    .await;
    assert_eq!(st_host, StatusCode::OK, "host resolve: {host_body}");
    let host_j: Value = serde_json::from_str(&host_body).expect("host_j");
    assert_eq!(host_j["company_id"], 1);

    let (st_port, port_html, _) =
        send_req(&app, Method::GET, &format!("/support/{slug}"), &[], None).await;
    assert_eq!(st_port, StatusCode::OK);
    assert!(port_html.contains("/w.js"));

    // Unverified portal call only sees public tickets; OTP-verified visitor can create & see private tickets
    let (_, pub_t_body, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/support/portal/tickets?public_key={pk}"),
        &[],
        None,
    )
    .await;
    let pub_t: Value = serde_json::from_str(&pub_t_body).expect("pub_t");
    assert!(pub_t["tickets"].as_array().expect("arr").iter().all(|t| t["visibility"] == "public"));

    let (st_ct, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/support/portal/tickets",
        &[],
        Some(json!({ "public_key": pk, "session_token": sess_tok, "subject": "Allergie-Hinweis", "body": "Nussallergie an Tisch 1", "visibility": "private" })),
    )
    .await;
    assert_eq!(st_ct, StatusCode::OK);

    // 7. Human Agent Assist (`draft_reply`, `suggest_replies`, `internal_note`) & Deflection KPIs
    let (st_ast, ast_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/support/assist",
        &[("cookie", &cookie)],
        Some(json!({ "mode": "suggest_replies", "contact_name": "Elena Gast", "latest_message": "Haben Sie vegane Optionen?", "channel": "web_widget" })),
    )
    .await;
    assert_eq!(st_ast, StatusCode::OK, "assist failed: {ast_body}");
    let ast: Value = serde_json::from_str(&ast_body).expect("ast");
    assert_eq!(ast["assist"]["suggestions"].as_array().expect("sug").len(), 3);

    let (_, ov_final_body, _) = send_req(&app, Method::GET, "/api/v3/support/overview", &[("cookie", &cookie)], None).await;
    let ov_final: Value = serde_json::from_str(&ov_final_body).expect("ov_final");
    assert!(ov_final["metrics"]["ai_resolved_sessions"].as_u64().unwrap_or(0) >= 1);
    assert!(ov_final["metrics"]["per_resolution_saved_cents"].as_u64().unwrap_or(0) >= 99);
}

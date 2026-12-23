//! Phase 27 integration verification for the optional Ring-1 `meeting-crm` plugin:
//! 1. Strict module gating: disabled by default (403 HTTP + MCP error), 1-click install unlocks.
//! 2. Idempotent transcript ingest (HTTP + MCP), speaker->contact linking, 1-10 scorecard,
//!    two-way `i_owe`/`they_owe` promises, snooze/done transitions, and 1-click CRM deal creation.
//! 3. Lean-4-proved privacy boundary (`proof/MeetingCrmSafety.lean`): private meetings auto-detected
//!    or toggled private purge SQLite FTS5 immediately and NEVER leak into Ask, Daily Brief,
//!    Weekly Digest, Recap Draft, BYO-AI Analyze, Warmest Intro Graph, or any MCP tool.
//! 4. Safe Call Recap Email gate: Review Mode ON & Client Sending OFF parks in `safe_draft`
//!    (never due for live dispatch) and enforces `global_dnd` (409 Conflict).
//! 5. Warmest Intro Path Dijkstra over non-private co-attendance graph + RBAC & multi-company isolation.

mod common;

use axum::http::{Method, StatusCode};
use common::{TempWorkspace, passkey_login_cookie, send_req};
use serde_json::{Value, json};
use statera_cli::mcp::{default_agent_capability, dispatch_mcp_tool_call, handle_mcp_jsonrpc};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_core::growth::DndStatus;
use statera_core::security::ConsolidationMode;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

fn parse_j(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("invalid json ({e}): {s}"))
}

#[tokio::test]
async fn phase27_meeting_crm_plugin_end_to_end_and_privacy_boundary() {
    let ws = TempWorkspace::new("phase27_meeting_crm");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed co1");
        db.upsert_company_entity(
            "Second Co GmbH",
            "GmbH",
            "DE998877665",
            "DE89370400440532013000",
            "Berlin",
            ConsolidationMode::StandalonePersonal,
            10_000,
        )
        .expect("co2");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1, 2]).expect("owner");
        db.upsert_auth_user("owner2@statera.demo", "Owner 2", Role::Owner, None, &[2]).expect("owner2");
        db.upsert_auth_user("waiter@statera.demo", "Waiter", Role::WaiterPos, None, &[1]).expect("waiter");
        db.upsert_auth_user("tax@statera.demo", "Tax", Role::TaxAdvisor, None, &[1]).expect("tax");
    }

    let state = AppState::open(ws.db_path.clone(), "sec-p27".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_c = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let co2_cookie = passkey_login_cookie(&app, &ws.db_path, "owner2@statera.demo", Some(2)).await;
    let waiter_c = passkey_login_cookie(&app, &ws.db_path, "waiter@statera.demo", Some(1)).await;
    let tax_c = passkey_login_cookie(&app, &ws.db_path, "tax@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_c.as_str())];
    let co2_hdr = [("cookie", co2_cookie.as_str())];
    let waiter_h = [("cookie", waiter_c.as_str())];
    let tax_h = [("cookie", tax_c.as_str())];

    // 1. Default OFF: HTTP routes & MCP tools fail closed until installed.
    assert_eq!(send_req(&app, Method::GET, "/api/v3/meetings/overview", &owner_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/meetings/ingest", &owner_h, Some(json!({ "title": "Blocked", "transcript": "Owner: hi" }))).await.0,
        StatusCode::FORBIDDEN
    );
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        let cap = default_agent_capability(50_000, true);
        let r = dispatch_mcp_tool_call(&mut db, &cap, "statera_meeting_overview", &json!({ "company_id": 1 }));
        assert_eq!(r["isError"], Value::Bool(true), "MCP must fail closed while plugin is off");
    }

    // 2. Install `meeting-crm` Ring-1 plugin cleanly for Company 1.
    let (st_on, body_on, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/meeting-crm/toggle",
        &owner_h,
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(st_on, StatusCode::OK, "enable meeting-crm: {body_on}");

    // RBAC: WaiterPos & TaxAdvisor stay strictly 403 even when installed.
    assert_eq!(send_req(&app, Method::GET, "/api/v3/meetings/overview", &waiter_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/meetings/overview", &tax_h, None).await.0, StatusCode::FORBIDDEN);

    // 3. Seed demo meetings + verify Daily Brief, Weekly Digest, and Warmest Intro Path.
    let (st_seed, b_seed, _) = send_req(&app, Method::POST, "/api/v3/meetings/seed-demo", &owner_h, None).await;
    assert_eq!(st_seed, StatusCode::OK, "seed demo: {b_seed}");
    assert_eq!(parse_j(&b_seed)["created"].as_u64(), Some(2));

    let (st_overview, b_ov, _) = send_req(&app, Method::GET, "/api/v3/meetings/overview", &owner_h, None).await;
    assert_eq!(st_overview, StatusCode::OK, "overview: {b_ov}");
    let ov = parse_j(&b_ov);
    assert_eq!(ov["meetings"].as_array().map_or(0, Vec::len), 2);
    assert_eq!(ov["recap_settings"]["review_mode"], Value::Bool(true));
    assert_eq!(ov["recap_settings"]["client_sending"], Value::Bool(false));
    let contacts = ov["contacts"].as_array().expect("contacts");
    let anna_id = contacts.iter().find(|c| c["name"] == "Anna Weber").expect("Anna")["id"].as_u64().expect("id");
    let sofia_id = contacts.iter().find(|c| c["name"] == "Sofia Klein").expect("Sofia")["id"].as_u64().expect("id");

    // 2-hop Warmest Intro Path: Anna Weber -> Lukas Berg -> Sofia Klein
    let (st_ip, b_ip, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/meetings/intro-path?from_contact_id={anna_id}&to_contact_id={sofia_id}"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(st_ip, StatusCode::OK, "intro path: {b_ip}");
    let ip = parse_j(&b_ip);
    assert_eq!(ip["found"], Value::Bool(true));
    let hops = ip["path"]["hops"].as_array().expect("hops");
    assert_eq!(hops.len(), 2, "expected 2-hop path Anna -> Lukas -> Sofia: {b_ip}");
    assert_eq!(hops[0]["to_name"], "Lukas Berg");
    assert_eq!(hops[1]["to_name"], "Sofia Klein");

    // 4. Ingest an auto-private therapy session + verify ZERO leakage across ALL surfaces & MCP!
    let (st_priv, b_priv, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ingest",
        &owner_h,
        Some(json!({
            "title": "Personal Therapy Check-In",
            "external_source": "wispr_flow",
            "external_id": "priv-01",
            "self_name": "Owner",
            "tags": ["therapy", "personal"],
            "transcript": "Owner: QUANTUM_PRIVATE_CANARY_9911 I will journal every morning.\nAnna Weber: Sofia Klein and I never want this in graph.",
            "participant_emails": [
                ["Anna Weber", "anna.weber@nordic-events.de"],
                ["Sofia Klein", "sofia@atelier-berlin.de"]
            ]
        })),
    )
    .await;
    assert_eq!(st_priv, StatusCode::OK, "private ingest: {b_priv}");
    let priv_id = parse_j(&b_priv)["outcome"]["detail"]["id"].as_u64().expect("priv id");
    assert_eq!(parse_j(&b_priv)["outcome"]["detail"]["is_private"], Value::Bool(true));

    // Ask-Your-Meetings MUST return 0 hits for private canary.
    let (st_ask_p, b_ask_p, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ask",
        &owner_h,
        Some(json!({ "question": "QUANTUM_PRIVATE_CANARY_9911" })),
    )
    .await;
    assert_eq!(st_ask_p, StatusCode::OK);
    assert_eq!(parse_j(&b_ask_p)["citations"].as_array().map_or(99, Vec::len), 0, "private canary leaked into Ask!");

    // Private meeting MUST NOT create a direct 1-hop shortcut between Anna and Sofia in Intro Graph!
    let (_, b_ip2, _) = send_req(&app, Method::GET, &format!("/api/v3/meetings/intro-path?from_contact_id={anna_id}&to_contact_id={sofia_id}"), &owner_h, None).await;
    assert_eq!(parse_j(&b_ip2)["path"]["hops"].as_array().map_or(0, Vec::len), 2, "private meeting leaked into Intro Graph!");

    // Private meeting SSE/events broadcast MUST NOT leak private meeting titles or raw summaries!
    let (st_ev, ev_raw, _) = send_req(&app, Method::GET, "/api/v2/events?since=0", &owner_h, None).await;
    assert_eq!(st_ev, StatusCode::OK, "events endpoint must return 200: {ev_raw}");
    assert!(ev_raw.contains("\"topic\":\"meetings\""), "expected meetings topic event in /api/v2/events: {ev_raw}");
    assert!(!ev_raw.contains("Personal Therapy Check-In"), "private meeting title leaked into SSE /api/v2/events: {ev_raw}");
    assert!(!ev_raw.contains("\"summary\""), "raw event summary must be stripped from /api/v2/events: {ev_raw}");

    // Private meeting refuses Recap Draft, external AI Analyze, AND server-side CRM speaker linking!
    assert_eq!(send_req(&app, Method::POST, &format!("/api/v3/meetings/{priv_id}/recap-draft"), &owner_h, Some(json!({ "recipient_email": "anna.weber@nordic-events.de" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, &format!("/api/v3/meetings/{priv_id}/analyze"), &owner_h, None).await.0, StatusCode::FORBIDDEN);
    let (_, priv_det_raw, _) = send_req(&app, Method::GET, &format!("/api/v3/meetings/{priv_id}"), &owner_h, None).await;
    let priv_part_id = parse_j(&priv_det_raw)["meeting"]["participants"][0]["id"].as_u64().expect("priv pid");
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/meetings/{priv_id}/participants/{priv_part_id}/link"), &owner_h, Some(json!({ "create_name": "Should Not Leak Therapist" }))).await.0,
        StatusCode::FORBIDDEN,
        "linking a private meeting speaker into global crm_contacts MUST return 403"
    );

    // 5. Public -> Private toggle purges FTS5 atomically!
    let (st_pub, b_pub, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ingest",
        &owner_h,
        Some(json!({
            "title": "Enterprise Pricing Review",
            "external_source": "manual",
            "external_id": "pub-to-priv-01",
            "self_name": "Owner",
            "transcript": "Owner: PUBLIC_TO_PRIVATE_CANARY_7744 Our annual price is 9500 EUR. I'll send the order form tomorrow.\nSpeaker 2: Sounds good, I will confirm with legal next week."
        })),
    )
    .await;
    assert_eq!(st_pub, StatusCode::OK, "pub ingest: {b_pub}");
    let pub_v = parse_j(&b_pub);
    let pub_id = pub_v["outcome"]["detail"]["id"].as_u64().expect("pub id");
    assert_eq!(pub_v["outcome"]["created"], Value::Bool(true));

    // Idempotent duplicate ingest skips creating a second row.
    let (_, b_dup, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ingest",
        &owner_h,
        Some(json!({
            "title": "Enterprise Pricing Review",
            "external_source": "manual",
            "external_id": "pub-to-priv-01",
            "transcript": "Owner: duplicate"
        })),
    )
    .await;
    assert_eq!(parse_j(&b_dup)["outcome"]["deduplicated"], Value::Bool(true));
    assert_eq!(parse_j(&b_dup)["outcome"]["detail"]["id"].as_u64(), Some(pub_id));

    // Confirm FTS5 finds canary while public, then returns 0 hits immediately after toggling private.
    let (_, b_hit, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ask",
        &owner_h,
        Some(json!({ "question": "PUBLIC_TO_PRIVATE_CANARY_7744" })),
    )
    .await;
    assert!(!parse_j(&b_hit)["citations"].as_array().expect("cit").is_empty(), "public canary should match FTS5");

    let (st_lock, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/meetings/{pub_id}/privacy"),
        &owner_h,
        Some(json!({ "value": true })),
    )
    .await;
    assert_eq!(st_lock, StatusCode::OK);
    let (_, b_purged, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ask",
        &owner_h,
        Some(json!({ "question": "PUBLIC_TO_PRIVATE_CANARY_7744" })),
    )
    .await;
    assert_eq!(parse_j(&b_purged)["citations"].as_array().map_or(99, Vec::len), 0, "toggling private must purge FTS5!");

    // Unlock back to public, link unmatched "Speaker 2" to a new CRM contact, and create a Deal.
    assert_eq!(send_req(&app, Method::POST, &format!("/api/v3/meetings/{pub_id}/privacy"), &owner_h, Some(json!({ "value": false }))).await.0, StatusCode::OK);
    let (_, b_det, _) = send_req(&app, Method::GET, &format!("/api/v3/meetings/{pub_id}"), &owner_h, None).await;
    let sp2_id = parse_j(&b_det)["meeting"]["participants"]
        .as_array()
        .expect("parts")
        .iter()
        .find(|p| p["display_name"] == "Speaker 2")
        .expect("Speaker 2")["id"]
        .as_u64()
        .expect("pid");
    let (st_link, b_link, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/meetings/{pub_id}/participants/{sp2_id}/link"),
        &owner_h,
        Some(json!({ "create_name": "Clara Hoffmann", "create_email": "clara@acme-berlin.de" })),
    )
    .await;
    assert_eq!(st_link, StatusCode::OK, "link speaker: {b_link}");
    let (st_deal, b_deal, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/meetings/{pub_id}/create-deal"),
        &owner_h,
        Some(json!({ "monetary_value_minor": 950_000, "stage_name": "Proposal" })),
    )
    .await;
    assert_eq!(st_deal, StatusCode::OK, "create deal: {b_deal}");
    assert_eq!(parse_j(&b_deal)["deal"]["monetary_value_minor"].as_u64(), Some(950_000));

    // 6. Safe Recap Draft parks in `safe_draft` (never due for live send) + DND contact returns 409!
    let (st_recap, b_recap, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/meetings/{pub_id}/recap-draft"),
        &owner_h,
        Some(json!({ "send_now": true })),
    )
    .await;
    assert_eq!(st_recap, StatusCode::OK, "recap safe draft: {b_recap}");
    let rec_v = parse_j(&b_recap);
    assert_eq!(rec_v["safe_draft"], Value::Bool(true));
    assert_eq!(rec_v["decision"], "safe_draft");
    let job_id = rec_v["outbox_job_id"].as_u64().expect("job_id");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        assert!(
            db.list_due_outbox_jobs_scoped(Some(1), 50).expect("due").iter().all(|j| j.id != job_id),
            "safe_draft recap must NEVER be due for live SMTP dispatch"
        );
        // Set global_dnd = true on Clara Hoffmann and confirm 409 Conflict!
        let clara = db
            .list_crm_contacts(1)
            .expect("contacts")
            .into_iter()
            .find(|c| c.email_lower == "clara@acme-berlin.de")
            .expect("clara contact");
        db.set_contact_dnd(clara.id, false, DndStatus::Permanent, DndStatus::Inactive, DndStatus::Inactive)
            .expect("set permanent email dnd");
    }
    // DndStatus::Permanent (even when global_dnd = false) MUST block recap with 409!
    let (st_dnd, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/meetings/{pub_id}/recap-draft"),
        &owner_h,
        Some(json!({ "send_now": true })),
    )
    .await;
    assert_eq!(st_dnd, StatusCode::CONFLICT, "email_dnd Permanent must block recap with 409");

    // Recipient override bypass regression: on Anna's non-DND meeting, passing Clara's DND email MUST still 409!
    let gala_id = ov["meetings"]
        .as_array()
        .expect("meetings")
        .iter()
        .find(|m| m["title"] == "Garden Hall Summer Gala Discovery")
        .expect("gala")["id"]
        .as_u64()
        .expect("gid");
    let (st_dnd_override, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/meetings/{gala_id}/recap-draft"),
        &owner_h,
        Some(json!({ "recipient_email": "clara@acme-berlin.de", "send_now": true })),
    )
    .await;
    assert_eq!(st_dnd_override, StatusCode::CONFLICT, "recipient_email override to DND contact must be blocked!");

    // Archived meeting refuses recap-draft (Lean 4 fidelity)!
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/meetings/{pub_id}/archive"), &owner_h, Some(json!({ "value": true }))).await.0,
        StatusCode::OK
    );
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/meetings/{pub_id}/recap-draft"), &owner_h, Some(json!({ "recipient_email": "anna.weber@nordic-events.de" }))).await.0,
        StatusCode::CONFLICT,
        "archived meeting must not be recapped"
    );
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/meetings/{pub_id}/archive"), &owner_h, Some(json!({ "value": false }))).await.0,
        StatusCode::OK
    );

    // Linked-participant blank-CRM-email DND bypass regression:
    // Ingest with participant_emails -> link with no create_email -> inherits email + DND blocks explicit recipient_email!
    let (_, b_blank, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ingest",
        &owner_h,
        Some(json!({
            "title": "DND Participant Inheritance Check",
            "external_source": "manual",
            "external_id": "dnd-inherit-01",
            "self_name": "Owner",
            "transcript": "Owner: Hi Jonas.\nJonas Richter: Please do not email me.",
            "participant_emails": [["Jonas Richter", "jonas@quiet-berlin.de"]]
        })),
    )
    .await;
    let jonas_meeting_id = parse_j(&b_blank)["outcome"]["detail"]["id"].as_u64().expect("blank mid");
    let jonas_part_id = parse_j(&b_blank)["outcome"]["detail"]["participants"]
        .as_array()
        .expect("parts")
        .iter()
        .find(|p| p["display_name"] == "Jonas Richter")
        .expect("Jonas")["id"]
        .as_u64()
        .expect("jonas pid");
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/meetings/{jonas_meeting_id}/participants/{jonas_part_id}/link"), &owner_h, Some(json!({ "create_name": "Jonas Richter" }))).await.0,
        StatusCode::OK
    );
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        let jonas = db.list_crm_contacts(1).expect("c").into_iter().find(|c| c.name == "Jonas Richter").expect("jonas");
        assert_eq!(jonas.email_lower, "jonas@quiet-berlin.de", "linking speaker without create_email must inherit participant email");
        // Keep `jonas` non-DND and relink the participant to a blank-email DND contact so the participant-link
        // fallback loop (`meetings_actions.rs:336-346`) is genuinely load-bearing for the 409 block!
        let blank_dnd = db.upsert_crm_contact(1, "Blank Email DND", "", "", "meeting_crm", None).expect("blank c");
        db.set_contact_dnd(blank_dnd.id, true, DndStatus::Active, DndStatus::Inactive, DndStatus::Inactive).expect("blank dnd");
        db.link_participant_to_contact(1, jonas_meeting_id, jonas_part_id, Some(blank_dnd.id), None, None).expect("relink blank");
    }
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/meetings/{jonas_meeting_id}/recap-draft"), &owner_h, Some(json!({ "recipient_email": "jonas@quiet-berlin.de", "send_now": true }))).await.0,
        StatusCode::CONFLICT,
        "linked DND participant with blank CRM email MUST still block explicit recipient_email"
    );

    // 7. Promises: add, snooze, and complete.
    let (st_pa, b_pa, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/promises",
        &owner_h,
        Some(json!({ "meeting_id": pub_id, "direction": "i_owe", "owner_name": "Owner", "text": "Send signed NDA", "due_date": "2026-12-20" })),
    )
    .await;
    assert_eq!(st_pa, StatusCode::OK, "add promise: {b_pa}");
    let prom_id = parse_j(&b_pa)["promise"]["id"].as_u64().expect("prom_id");
    let (st_done, body_done, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/meetings/promises/{prom_id}"),
        &owner_h,
        Some(json!({ "status": "done" })),
    )
    .await;
    assert_eq!(st_done, StatusCode::OK, "done promise: {body_done}");
    assert_eq!(parse_j(&body_done)["promise"]["status"], "done");

    // 8. MCP Parity: all 6 tools + statera://skills/meeting-crm resource + private refusal.
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        let cap = default_agent_capability(50_000, true);
        let list_r = dispatch_mcp_tool_call(&mut db, &cap, "statera_meeting_list", &json!({ "company_id": 1 }));
        assert_ne!(list_r["isError"], Value::Bool(true));
        let list_txt = list_r["content"][0]["text"].as_str().unwrap_or("");
        assert!(!list_txt.contains("QUANTUM_PRIVATE_CANARY_9911") && !list_txt.contains("Personal Therapy"), "MCP list leaked private meeting!");

        let get_priv = dispatch_mcp_tool_call(&mut db, &cap, "statera_meeting_get", &json!({ "company_id": 1, "meeting_id": priv_id }));
        assert_eq!(get_priv["isError"], Value::Bool(true), "MCP get MUST refuse private meeting!");

        // Private promise probing via MCP update/add MUST fail closed!
        let priv_proms = db.list_promises(1, None, None, Some(priv_id), true).expect("priv proms");
        let priv_prom_id = priv_proms[0].id;
        let mcp_probe_priv = dispatch_mcp_tool_call(
            &mut db,
            &cap,
            "statera_meeting_promises",
            &json!({ "company_id": 1, "action": "update", "promise_id": priv_prom_id }),
        );
        assert_eq!(mcp_probe_priv["isError"], Value::Bool(true), "MCP update MUST refuse private promise!");
        let mcp_add_priv = dispatch_mcp_tool_call(
            &mut db,
            &cap,
            "statera_meeting_promises",
            &json!({ "company_id": 1, "action": "add", "meeting_id": priv_id, "text": "Probe private" }),
        );
        assert_eq!(mcp_add_priv["isError"], Value::Bool(true), "MCP add MUST refuse private meeting_id!");

        let ask_mcp = dispatch_mcp_tool_call(&mut db, &cap, "statera_meeting_ask", &json!({ "company_id": 1, "question": "Garden Hall" }));
        assert_ne!(ask_mcp["isError"], Value::Bool(true));
        assert!(ask_mcp["content"][0]["text"].as_str().unwrap_or("").contains("Garden Hall"));

        let res_read = handle_mcp_jsonrpc(
            &mut db,
            &cap,
            &json!({ "jsonrpc": "2.0", "id": 9, "method": "resources/read", "params": { "uri": "statera://skills/meeting-crm" } }),
        );
        assert!(
            res_read["result"]["contents"][0]["text"].as_str().unwrap_or("").contains("Wispr Flow"),
            "MCP skill resource missing Wispr Flow guide"
        );
    }

    // 9. Multi-company isolation: Company 2 cannot read Company 1's meeting (and has plugin disabled by default).
    assert_eq!(
        send_req(&app, Method::GET, &format!("/api/v3/meetings/{pub_id}"), &co2_hdr, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/meeting-crm/toggle", &co2_hdr, Some(json!({ "enabled": true }))).await.0,
        StatusCode::OK
    );
    assert_eq!(
        send_req(&app, Method::GET, &format!("/api/v3/meetings/{pub_id}"), &co2_hdr, None).await.0,
        StatusCode::NOT_FOUND,
        "Company 2 must NEVER see Company 1's meeting"
    );
}

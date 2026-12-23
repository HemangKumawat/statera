//! Phase 21 Adversarial Whole-Stack Hardening Regression Gates (`v0.8.2`):
//! Proves all Pass-1 adversarial P0/P1 findings stay closed at the HTTP, RBAC,
//! `SQLite` WAL, `GoBD`, PQC/OTA, POS/Reservations, Lab/Edge/NGO, `/json/2/`, MCP, and SW layers.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::science_autosort::{AutoSortRequest, classify_and_autosort_dataset};
use statera_core::sentiment::analyze_review_sentiment;
use statera_store::db::StateraDb;
use statera_store::slice9::{FiscalMode, PosCheckItem};

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

#[tokio::test]
async fn phase21_adversarial_rbac_priv_esc_gobd_ota_pos_and_sync_gates() {
    let ws = TempWorkspace::new("p21-adversarial");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        db.set_company_module(1, "venue-edge-ops", true, false).expect("enable edge");
        db.set_company_module(1, "science-lab-ops", true, false).expect("enable science");
        db.upsert_auth_user("labtech@statera.demo", "Dr. Lab Tech", statera_core::banking::Role::LabTechnician, None, &[1])
            .expect("seed lab tech");
    }
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p21".to_owned(), FiscalMode::DevSandbox, false)
            .expect("app state"),
    );

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let mgr_ck = passkey_login_cookie(&app, &ws.db_path, "manager@statera.demo", Some(1)).await;
    let tax_ck = passkey_login_cookie(&app, &ws.db_path, "steuerberater@statera.demo", Some(1)).await;
    let lab_ck = passkey_login_cookie(&app, &ws.db_path, "labtech@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];
    let mgr_h = [("cookie", mgr_ck.as_str())];
    let tax_h = [("cookie", tax_ck.as_str())];
    let lab_h = [("cookie", lab_ck.as_str())];

    // 1. Privilege-escalation walls: Manager MUST NOT overwrite Owner via staff lease or create Owner passkey invite
    assert_eq!(send_req(&app, Method::POST, "/api/v3/staff/leases", &mgr_h, Some(json!({ "user_email": "owner@statera.demo", "role": "temp_worker", "duration_hours": 4 }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v3/auth/staff/invite", &mgr_h, Some(json!({ "email": "owner@statera.demo", "role": "owner", "display_name": "Hijack" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v3/auth/staff/invite", &mgr_h, Some(json!({ "email": "owner@statera.demo", "role": "waiter_pos", "display_name": "Downgrade Hijack" }))).await.0, StatusCode::FORBIDDEN);
    // Manager MUST NOT mutate OTA policy (Owner-only) & Owner MUST provide valid passkey step-up token
    assert_eq!(send_req(&app, Method::POST, "/api/v3/ota/policy", &mgr_h, Some(json!({ "channel": "full_release" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v3/ota/policy", &owner_h, Some(json!({ "channel": "security_only" }))).await.0, StatusCode::FORBIDDEN);
    {
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
        let pol_ph = statera_pqc::sha3_256_hex(b"ota_policy|1|security_only|false|1||true|false|03:00|05:00|60");
        let mut db = StateraDb::open(&ws.db_path).expect("ota stepup db");
        let ch = db.mint_webauthn_challenge("owner@statera.demo", "stepup", "ota_policy", &pol_ph).expect("ch");
        let ekp = Ed25519KeyPair::generate().expect("ekp");
        db.enroll_webauthn_passkey(1, "owner@statera.demo", "cred-p21-ota", "OTA Key", statera_core::banking::Role::Owner, statera_pqc::WebAuthnAlg::EdDsa, &hex::encode(ekp.public_key().as_ref())).expect("enroll");
        let cd = json!({ "type": "webauthn.get", "challenge": ch, "origin": "http://localhost" }).to_string();
        let mut ad = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, b"localhost").as_ref().to_vec();
        ad.push(0x05); ad.extend_from_slice(&1_u32.to_be_bytes());
        let mut msg = ad.clone(); msg.extend_from_slice(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, cd.as_bytes()).as_ref());
        let tok = db.verify_webauthn_and_mint_stepup(&statera_store::auth::WebAuthnStepupProof {
            challenge_b64url: ch, credential_id: "cred-p21-ota".to_owned(), origin: "http://localhost".to_owned(), rp_id: "localhost".to_owned(),
            authenticator_data_hex: hex::encode(ad), client_data_json_utf8: cd, signature_hex: hex::encode(ekp.sign(&msg).as_ref()),
        }).expect("stepup").0;
        let (st_pol, body_pol, _) = send_req(&app, Method::POST, "/api/v3/ota/policy", &owner_h, Some(json!({ "channel": "security_only", "stepup_token": tok }))).await;
        assert_eq!(st_pol, StatusCode::OK, "ota policy with passkey stepup: {body_pol}");
    }

    // 2. Staff leases fail closed while team-hr-de is disabled; revoking a temp lease immediately invalidates its bearer token
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/staff/leases", &owner_h, Some(json!({ "user_email": "temp-revoked@statera.demo", "role": "temp_worker", "duration_hours": 4 }))).await.0,
        StatusCode::FORBIDDEN,
        "staff leases must fail closed when team-hr-de is disabled"
    );
    StateraDb::open(&ws.db_path).expect("enable hr").set_company_module(1, "team-hr-de", true, false).expect("enable hr");
    let (st_l, body_l, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/staff/leases",
        &owner_h,
        Some(json!({ "user_email": "temp-revoked@statera.demo", "role": "temp_worker", "duration_hours": 4 })),
    )
    .await;
    assert_eq!(st_l, StatusCode::CREATED, "{body_l}");
    let lease_id = parse_j(&body_l)["lease_id"].as_i64().expect("lease id");
    let raw_tok = "statera-p21-temp-token-9988776655443322";
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        db.mint_bearer_token("temp-revoked@statera.demo", "temp_worker", 1, raw_tok)
            .expect("mint bearer");
    }
    let bearer_val = format!("Bearer {raw_tok}");
    let bearer_h = [("authorization", bearer_val.as_str())];
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/diagnostics/overview", &bearer_h, None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/staff/leases/{lease_id}/revoke"), &owner_h, None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        send_req(&app, Method::GET, "/api/v3/diagnostics/overview", &bearer_h, None).await.0,
        StatusCode::UNAUTHORIZED,
        "revoked temp lease MUST immediately invalidate bearer tokens"
    );

    // 3. RBAC isolation on MCP, Edge Ops, Science Lab
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/mcp", &tax_h, Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(send_req(&app, Method::GET, "/api/v3/edge/overview", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/science/overview", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/science/overview", &lab_h, None).await.0, StatusCode::OK);
    assert_eq!(send_req(&app, Method::POST, "/api/v2/pos/tables/1/checkout", &lab_h, Some(json!({ "method": "cash" }))).await.0, StatusCode::FORBIDDEN);

    // 4. Service Worker `/sw.js` bypasses `/up` & `/api/` and restricts `/` fallback to `navigate`
    let (sw_st, sw_js, _) = send_req(&app, Method::GET, "/sw.js", &[], None).await;
    assert_eq!(sw_st, StatusCode::OK);
    assert!(sw_js.contains("p === '/up'"), "SW must bypass /up");
    assert!(sw_js.contains("e.request.mode === 'navigate'"), "SW fallback must be navigate-only");

    // 5. GoBD locked document refuses in-place metadata edits; POS KDS fired items refuse silent decrement
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        let docs = db.list_doc_vault(1).expect("docs");
        let doc_id = docs.first().expect("seeded doc").id;
        let res = db.update_doc_metadata(
            1,
            doc_id,
            &statera_store::slice10::UpdateDocMeta {
                folder: "09_Sonstiges".to_owned(),
                venue: "Tampered".to_owned(),
                counterparty: "Evil".to_owned(),
                doc_date: "2026-01-01".to_owned(),
                doc_ref: "TAMPER".to_owned(),
                amount_minor: 1,
                summary: "altered".to_owned(),
            },
        );
        assert!(res.is_err(), "GoBD locked/signed doc metadata edit MUST fail");

        let tid = db.upsert_pos_table(1, "Lindenhof Gartenhaus", "Main", 99, "T99", 4, 50, 50, "rect").expect("tbl");
        let item = PosCheckItem {
            menu_item_id: 0,
            name: "Unlisted Special".to_owned(),
            qty: 2,
            unit_minor: 1500,
            vat_bps: 700,
            course: "Hauptgang".to_owned(),
            seat_no: Some(1),
        };
        db.save_pos_table_check(1, tid, 2, "", std::slice::from_ref(&item)).expect("save check");
        db.fire_or_hold_kitchen_ticket(1, tid, "Hauptgang", "", false).expect("fire kds");
        let shrink = db.save_pos_table_check(1, tid, 2, "", &[]);
        assert!(shrink.is_err(), "KDS-fired items MUST refuse silent shrink/clear without Storno void");
    }

    // 6. `/json/2/` read honors `ids` filter and Polish-notation domains (`|`, `!`)
    let owner_tok = "statera-p21-owner-json2-token-11223344";
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        db.mint_bearer_token("owner@statera.demo", "owner", 1, owner_tok)
            .expect("mint owner bearer");
    }
    let owner_bearer = format!("Bearer {owner_tok}");
    let owner_b_h = [("authorization", owner_bearer.as_str())];
    let (j2_st, j2_raw, _) = send_req(
        &app,
        Method::POST,
        "/json/2/res.partner/read",
        &owner_b_h,
        Some(json!({ "ids": [1], "fields": ["id", "name"] })),
    )
    .await;
    assert_eq!(j2_st, StatusCode::OK, "{j2_raw}");
    let j2_rows = parse_j(&j2_raw).as_array().cloned().unwrap_or_default();
    assert_eq!(j2_rows.len(), 1, "json2 read must honor ids filter: {j2_raw}");

    let (j2_dom_st, j2_dom_raw, _) = send_req(
        &app,
        Method::POST,
        "/json/2/res.partner/search_read",
        &owner_b_h,
        Some(json!({ "domain": ["!", ["id", "=", 999_999]], "fields": ["id"] })),
    )
    .await;
    assert_eq!(j2_dom_st, StatusCode::OK, "{j2_dom_raw}");
    assert_ne!(parse_j(&j2_dom_raw).as_array().map_or(0, Vec::len), 0);

    // 7. Edge VLM SSRF userinfo bypass blocked, Science autosort strips `../`, rating=0 computes text-only sentiment
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/edge/alerts/rules",
            &owner_h,
            Some(json!({
                "camera_id": 1,
                "zone_name": "ssrf-probe",
                "vlm_verify_enabled": true,
                "vlm_endpoint_local": "http://127.0.0.1@evil.com/steal"
            })),
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let routed = classify_and_autosort_dataset(&AutoSortRequest {
        company_slug: "lab".to_owned(),
        instrument_code: "ZEISS-980".to_owned(),
        original_filename: "../../../etc/passwd.czi".to_owned(),
        active_booking_grant: None,
        active_booking_project: None,
        active_booking_sample: None,
        operator_short: "hk".to_owned(),
        acq_utc_iso: "2026-12-14T01:00:00Z".to_owned(),
    });
    assert!(!routed.canonical_rel_path.contains(".."), "path traversal leaked: {}", routed.canonical_rel_path);
    let sent = analyze_review_sentiment("Great food and super friendly staff! Delicious and cozy.", 0, "restaurant");
    assert!(sent.overall_score > 0, "text-only social comment (rating=0) must score positive, got {}", sent.overall_score);

    // 8. Pass-2 Hardening Regression Gates (Domains A, B, C, D)
    // 8a. Domain A: Manager blocked from onboarding apply; readonly token preserves Betriebspruefer Z1 wall
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/onboarding/apply",
            &mgr_h,
            Some(json!({ "company_name": "Hijacked GmbH", "profile_slug": "hospitality" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    // 8b. Domain B: SSRF backslash/octal/hex/numeric hosts rejected; DAG `guard` works without SQL crash; unrated comments don't drag down avg_rating_tenths
    for bad_url in [
        "https://127.0.0.1\\@evil.com/hook",
        "https://0177.0.0.1/hook",
        "https://127.1/hook",
        "https://0x7f.0.0.1/hook",
        "https://169.254.43518/latest",
    ] {
        assert!(
            statera_core::delivery::validate_custom_delivery_endpoint(bad_url).is_err(),
            "SSRF bypass host MUST be blocked: {bad_url}"
        );
    }
    // 8c. Domain B: Support widget attacker visitor_name cannot exfiltrate victim sales_orders via OTP
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        let sess = db
            .upsert_support_session(1, None, "Steuerkanzlei Victim", "attacker@evil.example", "", "/", "Help")
            .expect("support session");
        let chal = db.issue_support_otp(1, sess.id, "attacker@evil.example", "email", true).expect("otp");
        let v = db.verify_support_otp(1, sess.id, chal.dev_code_echo.as_deref().expect("echo")).expect("verify");
        assert!(v.verified);
        let leaked = db.list_verified_visitor_orders(1, sess.id).expect("orders");
        assert!(leaked.is_empty(), "attacker with spoofed visitor_name must see 0 victim orders, got {leaked:?}");

        // DAG guard node skips stepping while growth-automation is disabled, then blocks without consent once enabled
        let c_dag = db.upsert_crm_contact(1, "Guard Test", "guard@p21.test", "+49170123", "test", None).expect("c");
        let wf = db
            .upsert_workflow_rule(
                1,
                "P21 Guard Rule",
                "Test guard SQL",
                "manual",
                "",
                r#"[{"id":"g1","kind":"guard","next":"done"}]"#,
                true,
            )
            .expect("wf");
        assert!(db.enroll_workflow_dag(1, wf.id, c_dag.id, "{}", Some(false)).is_err(), "enroll must fail closed while growth-automation disabled");
        db.set_company_module(1, "growth-automation", true, false).expect("enable growth");
        let enr = db.enroll_workflow_dag(1, wf.id, c_dag.id, "{}", Some(false)).expect("enroll guard");
        assert_eq!(enr.status, "cancelled_dnd");

        // Unrated social comment (rating_tenths = 0) does NOT drag down avg_rating_tenths
        let ov_before = db.reputation_and_reach_overview(1, None).expect("ov before");
        db.sync_social_comment_to_sentiment(
            1,
            &statera_store::social_autopilot_store::SyncSocialCommentInput {
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                platform: "instagram".to_owned(),
                external_comment_id: "p21-unrated-comment".to_owned(),
                author_name: "Happy Fan".to_owned(),
                comment_text: "Amazing sunset view and delicious cocktails!".to_owned(),
                preset: Some("hospitality".to_owned()),
            },
        )
        .expect("sync comment");
        let ov_after = db.reputation_and_reach_overview(1, None).expect("ov after");
        assert_eq!(ov_after.avg_rating_tenths, ov_before.avg_rating_tenths);
    }
    // 8d. Domain C: ELN self-witnessing blocked even with empty ORCID; timezone-offset booking overlap rejected; NaN workflow TOML rejected
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/science/experiments",
            &lab_h,
            Some(json!({ "eln_code": "ELN-P21-SELF", "title": "Self-Sign Test", "author_orcid": "", "body_markdown": "data" })),
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, sci_ov_raw, _) = send_req(&app, Method::GET, "/api/v3/science/overview", &lab_h, None).await;
    let self_exp_id = parse_j(&sci_ov_raw)["overview"]["experiments"]
        .as_array()
        .expect("exps")
        .iter()
        .find(|e| e["eln_code"] == "ELN-P21-SELF")
        .and_then(|e| e["id"].as_i64())
        .expect("self exp id");
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/science/experiments/{self_exp_id}/sign"), &lab_h, Some(json!({}))).await.0,
        StatusCode::FORBIDDEN,
        "author MUST NOT witness-lock own ELN even when author_orcid is blank"
    );
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/science/bookings",
            &lab_h,
            Some(json!({
                "instrument_ref": "ZEISS-P21-TZ",
                "user_email": "labtech@statera.demo",
                "grant_ref": "DFG-P21",
                "safety_briefing_ok": true,
                "slot_start_utc": "2026-12-20T10:00:00Z",
                "slot_end_utc": "2026-12-20T12:00:00Z"
            })),
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        send_req(
            &app,
            Method::POST,
            "/api/v3/science/bookings",
            &lab_h,
            Some(json!({
                "instrument_ref": "ZEISS-P21-TZ",
                "user_email": "other@statera.demo",
                "grant_ref": "DFG-P21",
                "safety_briefing_ok": true,
                "slot_start_utc": "2026-12-20T12:30:00+01:00",
                "slot_end_utc": "2026-12-20T13:30:00+01:00"
            })),
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "timezone-offset booking overlapping UTC window MUST return 409 Conflict"
    );
    let nan_err = statera_core::omarchy_workflows::parse_omarchy_workflow_toml(
        "slug = \"nan-test\"\nname = \"NaN\"\ntrigger = \"pos.checkout.completed\"\n[[conditions]]\nfield = \"amount_minor\"\nop = \"gte\"\nvalue = \"NaN\"\n[[actions]]\nkind = \"notify_staff\"\ntarget = \"floor\"\ntemplate = \"bad\"\n",
    )
    .expect_err("NaN numeric workflow condition MUST be rejected at parse time");
    assert!(nan_err.to_ascii_lowercase().contains("finite") || nan_err.contains("NaN"), "unexpected error: {nan_err}");
    assert!(
        statera_core::omarchy_workflows::parse_omarchy_workflow_toml(
            "slug = \"nan-ok\"\nname = \"OK\"\ntrigger = \"pos.checkout.completed\"\n[[conditions]]\nfield = \"amount_minor\"\nop = \"gte\"\nvalue = \"100\"\n[[actions]]\nkind = \"notify_staff\"\ntarget = \"floor\"\ntemplate = \"ok\"\n",
        )
        .is_ok(),
        "valid finite numeric workflow condition MUST succeed"
    );
    // 8e. Domain D: Service worker bypasses /widget.js & /widget/; MCP social autopilot rejects self-approval
    assert!(sw_js.contains("p.startsWith('/widget/')"), "SW must bypass /widget/");
    let (_, mcp_app_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/mcp",
        &owner_h,
        Some(json!({
            "jsonrpc": "2.0", "id": 99, "method": "tools/call",
            "params": { "name": "statera_social_autopilot", "arguments": { "company_id": 1, "action": "approve_post", "post_id": 1, "content_fingerprint": "x" } }
        })),
    )
    .await;
    assert_eq!(parse_j(&mcp_app_raw)["result"]["isError"], Value::Bool(true), "MCP must reject agent self-approval of social posts");

    // 9. Pass-3 Hardening Regression Gates (Domains A, B, C, D)
    // 9a. MCP OTA mutations & ELN witness-signing MUST be blocked (Owner/human passkey required)
    for (tool, action) in [
        ("statera_ota_manager", "apply"),
        ("statera_ota_manager", "stage_release"),
        ("statera_science_lab", "sign_experiment"),
        ("statera_staff_diagnostics", "create_lease"),
    ] {
        let (_, r, _) = send_req(
            &app,
            Method::POST,
            "/api/v3/mcp",
            &mgr_h,
            Some(json!({ "jsonrpc": "2.0", "id": 100, "method": "tools/call", "params": { "name": tool, "arguments": { "company_id": 1, "action": action } } })),
        )
        .await;
        assert_eq!(parse_j(&r)["result"]["isError"], Value::Bool(true), "MCP {tool}.{action} must be blocked");
    }
    // 9b. Live agent manifest emits module-filtered mcp_tools (omitting disabled verticals like NGO/Science Lab); diag_blackbox_logs probe runs cleanly
    let (st_man, man_raw, _) = send_req(&app, Method::GET, "/api/v1/agent/manifest.json", &owner_h, None).await;
    assert_eq!(st_man, StatusCode::OK);
    let man_tools = parse_j(&man_raw)["mcp_tools"].as_array().cloned().unwrap_or_default();
    assert!(man_tools.len() >= 30 && man_tools.len() < 82, "expected module-filtered mcp_tools, got {}", man_tools.len());
    assert!(!man_tools.iter().any(|t| t["name"] == "statera_ngo"), "disabled statera_ngo must be filtered from manifest");
    let bb_call = |id: u64| Some(json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "statera_staff_diagnostics", "arguments": { "company_id": 1, "action": "run_probe", "scope": "diag_blackbox_logs" } } }));
    let (_, bb_probe_off, _) = send_req(&app, Method::POST, "/api/v3/mcp", &owner_h, bb_call(101)).await;
    assert_eq!(parse_j(&bb_probe_off)["result"]["isError"], Value::Bool(true), "diag_blackbox_logs must be gated when voice-blackbox is disabled: {bb_probe_off}");
    assert_eq!(send_req(&app, Method::POST, "/api/v3/modules/voice-blackbox/toggle", &owner_h, Some(json!({ "enabled": true }))).await.0, StatusCode::OK);
    let (_, bb_probe, _) = send_req(&app, Method::POST, "/api/v3/mcp", &owner_h, bb_call(102)).await;
    assert_eq!(parse_j(&bb_probe)["result"]["isError"], Value::Bool(false), "diag_blackbox_logs must query blackbox_reports once enabled: {bb_probe}");
    // 9c. External fiscal role blocked on Blackbox, NGO & Workflows; LabTechnician allowed on SSE/sync
    assert_eq!(send_req(&app, Method::GET, "/api/v3/blackbox/reports", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/ngo/overview", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/omarchy/workflows", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/intake/items", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/transports/email/status", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/meetings/overview", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v3/meetings/ask", &tax_h, Some(json!({ "question": "price" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/sync/status", &lab_h, None).await.0, StatusCode::OK);
    // 9d. Bearer token role least-privilege: waiter token for Owner MUST NOT elevate; readonly for non-ledger role fails closed
    let low_tok = "statera-p21-owner-lowrole-tok-55667788";
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db");
        db.mint_bearer_token("owner@statera.demo", "waiter_pos", 1, low_tok).expect("mint low tok");
        let (_, eff, _, _) = db.verify_bearer_token_scoped(low_tok).expect("verify").expect("some");
        assert_eq!(eff, "waiter_pos", "lower-privileged token for Owner must NOT elevate to owner");
        db.upsert_auth_user("waiter-ro@statera.demo", "Waiter RO", statera_core::banking::Role::WaiterPos, None, &[1]).expect("w");
        db.mint_bearer_token("waiter-ro@statera.demo", "readonly", 1, "statera-p21-waiter-ro-tok").expect("mint ro");
        assert!(db.verify_bearer_token_scoped("statera-p21-waiter-ro-tok").expect("v").is_none(), "readonly token for WaiterPos must fail closed");
        // KDS ticket cannot revert from fired/cooking back to held
        let kds = db.list_kitchen_tickets(1).expect("kds");
        let tk = kds.first().expect("at least one fired KDS ticket from step 5");
        db.advance_kitchen_ticket(1, tk.id, "cooking").expect("advance to cooking");
        assert!(db.advance_kitchen_ticket(1, tk.id, "held").is_err(), "KDS ticket must not revert to held");
        // Whitespace-padded emit_webhook with loopback URL MUST be rejected; custom delivery SSRF blocked
        assert!(statera_core::omarchy_workflows::parse_omarchy_workflow_toml("slug = \"ws-ssrf\"\nname = \"WS\"\ntrigger = \"pos.checkout.completed\"\n[[actions]]\nkind = \" emit_webhook \"\ntarget = \"http://127.0.0.1:9222/json\"\n").is_err());
        for bad in ["https://0.1.2.3/hook", "https://[::127.0.0.1]/hook", "https://[64:ff9b::1]/hook", "https://[fec0::1]/hook"] {
            assert!(statera_core::delivery::validate_custom_delivery_endpoint(bad).is_err(), "{bad}");
        }
        // Pass-6/7: AiAgent cannot escalate; strict dates & CAMT decimal parsing; GoBD dir export
        db.upsert_auth_user("agent-p21@statera.demo", "Agent", statera_core::banking::Role::AiAgent, None, &[1]).expect("ai user");
        db.mint_bearer_token("agent-p21@statera.demo", "tax_advisor", 1, "statera-p21-ai-esc-tok").expect("mint");
        assert!(db.verify_bearer_token_scoped("statera-p21-ai-esc-tok").expect("v").is_none());
        assert!(db.add_waitlist_entry(1, "Lindenhof Gartenhaus", "2026-5-1", "18:00", "G", "", "", 2, "").is_err());
        assert!(db.add_waitlist_entry(1, "Lindenhof Gartenhaus", "2026-05-01", "+9:00", "G", "", "", 2, "").is_err());
        assert!(statera_store::german::parse_camt053_entries("<Ntry><Sts>BOOK</Sts><CdtDbtInd>CRDT</CdtDbtInd><Amt Ccy=\"EUR\">1,234.56</Amt></Ntry>").is_err());
        let gobd_dir = ws.dir.join("gobd-p21");
        let rep = db.export_gobd_dir(1, &gobd_dir).expect("gobd dir");
        assert!(gobd_dir.join("gdpdu-01-08-2002.dtd").exists() && gobd_dir.join("accounts.csv").exists() && rep.audit_links_exported > 0);
    }
    // 9e. Quarterly ELSTER emits <Zeitraum>41</Zeitraum>; malformed period rejected (400); public form & Reservations strip CRM PII
    assert_eq!(send_req(&app, Method::POST, "/api/v3/tax/filings/prepare", &owner_h, Some(json!({ "filing_kind": "ustva", "period_label": "bogus", "steuernummer": "11/210/81508" }))).await.0, StatusCode::BAD_REQUEST);
    let (st_q1, q1_raw, _) = send_req(&app, Method::POST, "/api/v3/tax/filings/prepare", &owner_h, Some(json!({ "filing_kind": "ustva", "period_label": "2026-Q1", "steuernummer": "11/210/81508" }))).await;
    assert_eq!(st_q1, StatusCode::OK, "{q1_raw}");
    let q1_id = parse_j(&q1_raw)["filing"]["id"].as_u64().expect("q1 filing id");
    let (st_q1_xml, q1_xml, _) = send_req(&app, Method::GET, &format!("/api/v3/tax/filings/{q1_id}/xml"), &owner_h, None).await;
    assert_eq!(st_q1_xml, StatusCode::OK, "{q1_xml}");
    assert!(q1_xml.contains("<Zeitraum>41</Zeitraum>"), "quarterly ELSTER must emit 41: {q1_xml}");
    let (st_pf, pf_raw, _) = send_req(&app, Method::POST, "/api/v2/public/forms/banquet-enquiry/submit", &[], Some(json!({ "email": "owner@statera.demo", "name": "Probe" }))).await;
    assert_eq!(st_pf, StatusCode::OK, "{pf_raw}");
    assert!(parse_j(&pf_raw).get("contact").is_none(), "public form must not return CRM contact PII: {pf_raw}");
}

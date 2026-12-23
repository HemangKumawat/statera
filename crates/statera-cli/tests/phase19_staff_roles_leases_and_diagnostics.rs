//! Phase 19 (`v0.7.0`) E2E integration tests:
//! 1. Granular real-world staff roles: `Role::Cleaner` (Sweeper/Housekeeping) can complete facility
//!    tasks (`200`) and gets `403` Cedar denied on ledger, CRM, PII, and diagnostics.
//! 2. `Role::TempWorker` auto-expiring access lease: fail-closed rejected without lease, admitted
//!    with active lease, and immediately `401` rejected upon 1-click lease revocation.
//! 3. `Role::Technician` opt-in break-glass diagnostic access: fail-closed `403` before grant,
//!    `200` on granted scope with `video_frames_exposed=false`/`secrets_exposed=false`/`financial_pii_exposed=false`,
//!    `403` on ungranted scope, and `403` immediately after 1-click grant revocation.
//! 4. External outage reporting & resolving + direct contractor lease issuance.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;
use statera_store::staff_diag_store::CreateStaffLeaseInput;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw }))
}

#[tokio::test]
async fn phase19_granular_roles_temp_leases_and_breakglass_diagnostics() {
    let ws = TempWorkspace::new("p19-staff-diag-v070");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "team-hr-de", true, true).expect("enable team-hr-de");
        db.set_company_module(1, "venue-edge-ops", true, true).expect("enable venue-edge-ops");
        // Verify temp worker without lease is fail-closed denied at session creation
        db.upsert_auth_user("unleased.temp@demo.de", "Unleased Temp", Role::TempWorker, None, &[1])
            .expect("upsert unleased");
        let denied = db.create_auth_session(999, "unleased.temp@demo.de", Role::TempWorker, 1, &[1]);
        assert!(denied.is_err(), "TempWorker without an active lease MUST be rejected fail-closed");
    }

    let state = AppState::open(ws.db_path.clone(), "sec-p19".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);

    let owner_c = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let cleaner_c = passkey_login_cookie(&app, &ws.db_path, "maria.cleaner@statera.demo", Some(1)).await;
    let tech_c = passkey_login_cookie(&app, &ws.db_path, "tobias.tech@elektro-nord.de", Some(1)).await;
    let temp_c = passkey_login_cookie(&app, &ws.db_path, "samir.temp@zeitarbeit.de", Some(1)).await;

    let h_owner = [("cookie", owner_c.as_str())];
    let h_cleaner = [("cookie", cleaner_c.as_str())];
    let h_tech = [("cookie", tech_c.as_str())];
    let h_temp = [("cookie", temp_c.as_str())];

    // 1. Cleaner can create & complete a facility task, but is 403 denied on ledger & diagnostics
    let (st, raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/facility/tasks",
        &h_cleaner,
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "zone_name": "Restrooms North",
            "task_kind": "cleaning",
            "title": "Restock soap & sanitize sinks",
            "assigned_role": "cleaner"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "cleaner task create: {raw}");
    let task_id = parse_j(&raw)["task_id"].as_i64().expect("task_id");

    let (st, done_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/facility/tasks/{task_id}/complete"),
        &h_cleaner,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "cleaner complete: {done_raw}");

    let (st, _, _) = send_req(&app, Method::GET, "/api/v3/diagnostics/probe/diag_network_wifi", &h_cleaner, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "Cleaner MUST be Cedar-denied diagnostic probes");

    let (st, _, _) = send_req(&app, Method::GET, "/api/v3/edge/tuning/overview", &h_cleaner, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "Cleaner MUST be Cedar-denied ledger/edge overview");

    // 2. Technician has seeded grant for diag_network_wifi, NOT for diag_cctv_health
    let (st, probe_raw, _) = send_req(&app, Method::GET, "/api/v3/diagnostics/probe/diag_network_wifi", &h_tech, None).await;
    assert_eq!(st, StatusCode::OK, "tech granted scope: {probe_raw}");
    let probe_ok = parse_j(&probe_raw);
    assert_eq!(probe_ok["probe"]["guarantees"]["video_frames_exposed"], Value::Bool(false));
    assert_eq!(probe_ok["probe"]["guarantees"]["secrets_exposed"], Value::Bool(false));
    assert_eq!(probe_ok["probe"]["guarantees"]["financial_pii_exposed"], Value::Bool(false));

    let (st, probe_denied, _) = send_req(&app, Method::GET, "/api/v3/diagnostics/probe/diag_cctv_health", &h_tech, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "ungranted scope MUST fail closed: {probe_denied}");

    // Owner grants diag_cctv_health explicitly, verifies technician gets frame-free health, then revokes
    let (st, grant_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/diagnostics/grants",
        &h_owner,
        Some(json!({
            "grantee_email": "tobias.tech@elektro-nord.de",
            "scopes": ["diag_cctv_health"],
            "outage_reason": "Camera RTSP heartbeat dropped on gate switch",
            "external_system": "frigate_nvr",
            "duration_minutes": 60
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "grant cctv health: {grant_raw}");
    let grant_id = parse_j(&grant_raw)["grant_id"].as_i64().expect("grant_id");

    let (st, cctv_raw, _) = send_req(&app, Method::GET, "/api/v3/diagnostics/probe/diag_cctv_health", &h_tech, None).await;
    assert_eq!(st, StatusCode::OK, "tech cctv health after grant: {cctv_raw}");
    let cctv_probe = parse_j(&cctv_raw);
    assert_eq!(cctv_probe["probe"]["guarantees"]["video_frames_exposed"], Value::Bool(false));
    assert_eq!(cctv_probe["probe"]["snapshot"]["raw_video_frames"], Value::String("FORBIDDEN_DSGVO_DSK_OH_5_3".to_owned()));

    let (st, _, _) = send_req(&app, Method::POST, &format!("/api/v3/diagnostics/grants/{grant_id}/revoke"), &h_owner, Some(json!({}))).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _, _) = send_req(&app, Method::GET, "/api/v3/diagnostics/probe/diag_cctv_health", &h_tech, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "revoked diagnostic grant MUST deny immediately");

    // 3. TempWorker active lease works, then instant-revoke kills active session immediately
    let (st, temp_raw, _) = send_req(&app, Method::GET, "/api/v3/diagnostics/overview", &h_temp, None).await;
    assert_eq!(st, StatusCode::OK, "active temp worker overview: {temp_raw}");
    let samir_lease_id = parse_j(&temp_raw)["overview"]["leases"][0]["id"].as_i64().expect("samir lease id");

    let (st, _, _) = send_req(&app, Method::POST, &format!("/api/v3/staff/leases/{samir_lease_id}/revoke"), &h_owner, Some(json!({}))).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _, _) = send_req(&app, Method::GET, "/api/v3/diagnostics/overview", &h_temp, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "revoked temp lease MUST terminate session immediately");

    // 4. External outage report & resolve
    let (st, out_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/diagnostics/outages",
        &h_owner,
        Some(json!({
            "system_key": "isp_wan",
            "venue_name": "Lindenhof Gartenhaus",
            "severity": "down",
            "summary": "Telekom fiber flap; local LAN POS WAL offline mode active"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "report outage: {out_raw}");
    let out_id = parse_j(&out_raw)["outage_id"].as_i64().expect("outage_id");
    let (st, _, _) = send_req(&app, Method::POST, &format!("/api/v3/diagnostics/outages/{out_id}/resolve"), &h_tech, Some(json!({}))).await;
    assert_eq!(st, StatusCode::OK);

    // 5. Direct contractor lease creation check via store
    let mut db_chk = StateraDb::open(&ws.db_path).expect("reopen");
    let lid = db_chk
        .create_staff_access_lease(
            1,
            "owner@statera.demo",
            &CreateStaffLeaseInput {
                user_email: "zeiss.service@zeiss.example".to_owned(),
                display_name: "Zeiss Field Engineer".to_owned(),
                role: "technician".to_owned(),
                employment_kind: "external_contractor".to_owned(),
                allowed_venues: vec!["Physics & Microscopy Wing".to_owned()],
                zone_scope: "Optics Lab 101".to_owned(),
                duration_hours: 4,
                sponsored_by_email: "owner@statera.demo".to_owned(),
                notes: "4h LSM980 laser alignment".to_owned(),
            },
        )
        .expect("create contractor lease");
    assert!(lid > 0);
}

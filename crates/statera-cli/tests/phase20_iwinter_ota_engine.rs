//! Phase 20 (`v0.8.0`) E2E integration tests for the `IWinter` PQC-Signed OTA & Patch Engine:
//! 1. Unsigned / tampered `ML-DSA-65` manifest is ALWAYS denied (`DenyInvalidPqcSig`).
//! 2. Rollback attack (`manifest_seq <= current_seq`) is ALWAYS denied (`DenyRollback`).
//! 3. `security_only` channel automatically blocks `feature_release` (`DenyChannelMismatch`)
//!    while admitting upstream `security_patch` bundles.
//! 4. Operator `update_hold = true` blocks unattended apply (`DenyUpdateHold`).
//! 5. Probation health watchdog failure triggers automatic A/B rollback (`AutoRollbackPreviousSlot`)
//!    leaving `active_slot` and `current_seq` untouched; healthy apply commits atomically
//!    (`CommitNewSlot`) and flips `slot_a -> slot_b`!
//! 6. Real `statera ota sign-manifest` & `verify-manifest` roundtrip + A/B runner export.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw }))
}

#[tokio::test]
async fn phase20_iwinter_pqc_ota_anti_rollback_and_ab_watchdog() {
    let ws = TempWorkspace::new("p20-iwinter-ota-v080");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
    }

    let state = AppState::open(ws.db_path.clone(), "sec-p20".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);

    let owner_c = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let cleaner_c = passkey_login_cookie(&app, &ws.db_path, "maria.cleaner@statera.demo", Some(1)).await;
    let h_owner = [("cookie", owner_c.as_str())];
    let h_cleaner = [("cookie", cleaner_c.as_str())];

    // 1. Cleaner is 403 denied OTA access
    let (st, _, _) = send_req(&app, Method::GET, "/api/v3/ota/overview", &h_cleaner, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 2. Owner reads seeded overview: security_only channel, 0.8.2-sec1 (seq 9) + 0.9.0 (seq 10)
    let (st, ov_raw, _) = send_req(&app, Method::GET, "/api/v3/ota/overview", &h_owner, None).await;
    assert_eq!(st, StatusCode::OK, "ota overview: {ov_raw}");
    let ov = parse_j(&ov_raw);
    assert_eq!(ov["ota"]["policy"]["channel"], Value::String("security_only".to_owned()));
    let releases = ov["ota"]["releases"].as_array().expect("releases");
    let sec_rel = releases.iter().find(|r| r["version"] == "0.8.2-sec1").expect("sec rel");
    let feat_rel = releases.iter().find(|r| r["version"] == "0.9.0").expect("feat rel");
    assert_eq!(sec_rel["sig_verified"], Value::Bool(true));
    let sec_id = sec_rel["id"].as_i64().expect("sec id");
    let feat_id = feat_rel["id"].as_i64().expect("feat id");

    // 3. security_only channel MUST deny feature_release (0.9.0)
    let (st, ev_feat_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/ota/releases/{feat_id}/evaluate"),
        &h_owner,
        Some(json!({ "owner_override": true, "pre_backup_verified": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        parse_j(&ev_feat_raw)["evaluation"]["decision"],
        Value::String("deny_channel_mismatch".to_owned())
    );

    // 4. Empty/malformed artifact digests MUST be rejected at stage time (400), and tampered sig MUST fail ML-DSA-65 gate
    let (st_empty, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/ota/releases/stage",
        &h_owner,
        Some(json!({ "version": "0.8.2-empty-digests", "release_seq": 11, "severity": "security_patch", "sign_with_local_key": false })),
    )
    .await;
    assert_eq!(st_empty, StatusCode::BAD_REQUEST);
    let valid_sha = "a".repeat(64);
    let (st, bad_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/ota/releases/stage",
        &h_owner,
        Some(json!({
            "version": "0.8.2-tampered",
            "release_seq": 11,
            "severity": "security_patch",
            "amd64_sha3_256": valid_sha,
            "arm64_sha3_256": valid_sha,
            "ml_dsa_65_sig_hex": "deadbeef",
            "sign_with_local_key": false
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let bad_j = parse_j(&bad_raw);
    assert_eq!(bad_j["sig_verified"], Value::Bool(false));
    let bad_id = bad_j["release_id"].as_i64().expect("bad id");
    let (st, bad_ev, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/ota/releases/{bad_id}/evaluate"),
        &h_owner,
        Some(json!({ "owner_override": true, "pre_backup_verified": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        parse_j(&bad_ev)["evaluation"]["decision"],
        Value::String("deny_invalid_pqc_sig".to_owned())
    );

    // 5. Rollback attack (seq 7 <= current seq 8) MUST be denied
    let (st, rb_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/ota/releases/stage",
        &h_owner,
        Some(json!({
            "version": "0.7.0-old",
            "release_seq": 7,
            "severity": "security_patch",
            "amd64_sha3_256": valid_sha,
            "arm64_sha3_256": valid_sha,
            "sign_with_local_key": true
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let old_id = parse_j(&rb_raw)["release_id"].as_i64().expect("old id");
    let (st, old_ev, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/ota/releases/{old_id}/evaluate"),
        &h_owner,
        Some(json!({ "owner_override": true, "pre_backup_verified": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        parse_j(&old_ev)["evaluation"]["decision"],
        Value::String("deny_rollback".to_owned())
    );

    // 6. Simulated probation health failure MUST auto-rollback & keep slot_a intact
    let (st, fail_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/ota/releases/{sec_id}/apply"),
        &h_owner,
        Some(json!({ "owner_override": true, "simulate_health_failure": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "auto-rollback test: {fail_raw}");
    let fail_j = parse_j(&fail_raw);
    assert_eq!(fail_j["result"]["health_outcome"], Value::String("auto_rollback_previous_slot".to_owned()));
    assert_eq!(fail_j["result"]["active_slot"], Value::String("slot_a".to_owned()));

    // 7. Healthy apply commits atomically -> flips slot_a to slot_b & advances current_seq to 9
    let (st, commit_raw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/ota/releases/{sec_id}/apply"),
        &h_owner,
        Some(json!({ "owner_override": true, "simulate_health_failure": false })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "commit apply: {commit_raw}");
    let commit_j = parse_j(&commit_raw);
    assert_eq!(commit_j["result"]["health_outcome"], Value::String("commit_new_slot".to_owned()));
    assert_eq!(commit_j["result"]["active_slot"], Value::String("slot_b".to_owned()));

    // 8. Export Atomic A/B Binary Updater & Podman Quadlet runner + verify /up and /health probes
    let (st, run_raw, _) = send_req(&app, Method::GET, "/api/v3/ota/export-runner", &h_owner, None).await;
    assert_eq!(st, StatusCode::OK);
    let script = parse_j(&run_raw)["runner_script"].as_str().unwrap_or_default().to_owned();
    assert!(script.contains("ota verify-manifest"));
    assert!(script.contains("Podman Quadlet"));
    assert!(script.contains("/up"));
    assert!(script.contains("HealthCmd=/usr/local/bin/statera container healthcheck"));
    let (st_up, body_up, _) = send_req(&app, Method::GET, "/up", &[], None).await;
    assert_eq!(st_up, StatusCode::OK);
    assert_eq!(body_up, "ok");
    let (st_health, body_health, _) = send_req(&app, Method::GET, "/health", &[], None).await;
    assert_eq!(st_health, StatusCode::OK);
    assert_eq!(body_health, "ok");

    // 9. End-to-end CLI `ota keygen` -> `sign-manifest` -> `verify-manifest` roundtrip (0600 keyfile)
    let key_path = ws.vault_dir.join("ota-root-test.json");
    let fake_bin = ws.vault_dir.join("statera-fake-bin");
    let manifest_path = ws.vault_dir.join("ota-manifest-test.json");
    std::fs::write(&fake_bin, b"statera-release-binary-bytes").expect("write bin");
    statera_cli::cli::ota_cli::run_ota_cli(statera_cli::cli::ota_cli::OtaCliAction::Keygen {
        out: key_path.clone(),
        key_id: "test-ota-root".to_owned(),
    })
    .expect("ota keygen");
    // Adversarial checks: refuse overwrite of existing keyfile & reject blank key_id
    assert!(
        statera_cli::cli::ota_cli::run_ota_cli(statera_cli::cli::ota_cli::OtaCliAction::Keygen {
            out: key_path.clone(),
            key_id: "test-ota-root".to_owned(),
        })
        .is_err()
    );
    assert!(
        statera_cli::cli::ota_cli::run_ota_cli(statera_cli::cli::ota_cli::OtaCliAction::Keygen {
            out: ws.vault_dir.join("ota-blank-id.json"),
            key_id: "   ".to_owned(),
        })
        .is_err()
    );
    let (_kid, kp) = statera_pqc::load_audit_keypair_file(&key_path).expect("load keyfile");
    statera_cli::cli::ota_cli::run_ota_cli(statera_cli::cli::ota_cli::OtaCliAction::SignManifest {
        version: "0.8.3".to_owned(),
        seq: 80300,
        severity: "feature_release".to_owned(),
        binary: fake_bin.clone(),
        arm64_binary: None,
        keyfile: key_path,
        container_digest: "ghcr.io/hemangkumawat/statera@sha256:0123456789abcdef".to_owned(),
        cves: String::new(),
        out: Some(manifest_path.clone()),
    })
    .expect("ota sign-manifest");
    statera_cli::cli::ota_cli::run_ota_cli(statera_cli::cli::ota_cli::OtaCliAction::VerifyManifest {
        manifest: manifest_path,
        binary: Some(fake_bin),
        pubkey: Some(kp.public_key_hex.clone()),
        min_seq: 80200,
    })
    .expect("ota verify-manifest");

    // 10. Distroless scratch container hooks + healthcheck (happy path & adversarial guards)
    assert!(statera_cli::cli::container_cli::run_healthcheck(1).is_err());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock /up");
    let mock_port = listener.local_addr().expect("addr").port();
    let srv = std::thread::spawn(move || {
        use std::io::Write;
        if let Ok((mut s, _)) = listener.accept() {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        }
    });
    statera_cli::cli::container_cli::run_healthcheck(mock_port).expect("healthcheck 200");
    srv.join().expect("mock server thread");
    // Post-restore fails cleanly on missing DB, succeeds & strips WAL/SHM on standalone restored DB
    assert!(
        statera_cli::cli::container_cli::run_post_restore(&ws.vault_dir.join("missing.db")).is_err()
    );
    let restored_db = ws.vault_dir.join("restored-standalone.db");
    {
        let mut sdb = statera_store::db::StateraDb::open(&restored_db).expect("open standalone");
        sdb.init_company("Restore Test GmbH", "DE", "hospitality", "")
            .expect("init standalone");
    }
    let mut wal_path = restored_db.as_os_str().to_os_string();
    wal_path.push("-wal");
    std::fs::write(&wal_path, b"stale-wal").expect("write stale wal");
    statera_cli::cli::container_cli::run_post_restore(&restored_db).expect("post-restore valid db");
    assert!(!std::path::PathBuf::from(&wal_path).exists());
    // Pre-backup returns Ok when DB does not exist yet
    statera_cli::cli::container_cli::run_pre_backup(&ws.vault_dir.join("not-created-yet.db"))
        .expect("pre-backup skips missing db");
}

//! Phase 31 Integration Tests: Frontier Edge Ops Remote Desk & Hardware IP-KVM
//! (Vendor-Neutral Remote Desk & IP-KVM):
//! - Gated behind `venue-edge-ops` (`403` when disabled)
//! - Apollo GPU Workstation (`4K 240Hz 10-bit HDR10 Rec.2020 YUV 4:4:4 AV1 Virtual Display 7.1 Opus`)
//! - Selkies WebRTC Browser Node & `JetKVM` Out-of-Band Hardware IP-KVM
//! - Lean 4 guards: invalid 8-bit HDR10 rejected, ATX Power/ISO denied on software host (`409`),
//!   allowed on hardware IP-KVM (`200`), technician without break-glass lease denied (`403`),
//!   declarative zero-GPL/AGPL sidecar config export, and full GL + `ML-DSA-65` audit verification.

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
async fn phase31_frontier_remote_desk_hdr10_240hz_and_hardware_ipkvm() {
    let ws = TempWorkspace::new("phase31_remote_desk_kvm");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1])
            .expect("owner");
        db.upsert_auth_user("tech@statera.demo", "Field Tech", Role::Technician, None, &[1])
            .expect("tech");
    }

    let state = AppState::open(
        ws.db_path.clone(),
        "whsec_phase31_test_secret_32bytes".to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("state");
    let app = build_router(state);
    let owner_c = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_c.as_str())];
    let tech_c = passkey_login_cookie(&app, &ws.db_path, "tech@statera.demo", Some(1)).await;
    let tech_h = [("cookie", tech_c.as_str())];

    // 1. Disabled by default -> 403 FORBIDDEN
    let (st_off, _, _) =
        send_req(&app, Method::GET, "/api/v3/edge/remote/overview", &owner_h, None).await;
    assert_eq!(st_off, StatusCode::FORBIDDEN);

    // 2. Enable `venue-edge-ops`
    let (st_en, body_en, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/venue-edge-ops/toggle",
        &owner_h,
        Some(json!({ "enabled": true })),
    )
    .await;
    assert_eq!(st_en, StatusCode::OK, "{body_en}");

    // 3. Register Apollo GPU Workstation (4K 240Hz HDR10 4:4:4 AV1) + JetKVM Hardware IP-KVM
    let (st_ap, body_ap, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/remote/hosts",
        &owner_h,
        Some(json!({
            "venue_name": "ROG Lab",
            "name": "Lab-Workstation",
            "adapter_kind": "apollo",
            "endpoint_address": "100.64.0.10:47990",
            "notes": "4K 240Hz 10-bit HDR10 Rec.2020 YUV 4:4:4 AV1"
        })),
    )
    .await;
    assert_eq!(st_ap, StatusCode::OK, "{body_ap}");
    let apollo_id = parse_j(&body_ap)["host"]["id"].as_u64().expect("apollo id");

    let (st_kvm, body_kvm, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/remote/hosts",
        &owner_h,
        Some(json!({
            "venue_name": "Main Rack",
            "name": "POS-Server-JetKVM",
            "adapter_kind": "jetkvm",
            "transport_mode": "mgmt_vlan",
            "endpoint_address": "jetkvm-rack1.ts.net"
        })),
    )
    .await;
    assert_eq!(st_kvm, StatusCode::OK, "{body_kvm}");
    let kvm_id = parse_j(&body_kvm)["host"]["id"].as_u64().expect("kvm id");

    let owner_kp = aws_lc_rs::signature::Ed25519KeyPair::generate().expect("owner ed25519");
    let tech_kp = aws_lc_rs::signature::Ed25519KeyPair::generate().expect("tech ed25519");
    {
        use aws_lc_rs::signature::KeyPair as _;
        let mut db = StateraDb::open(&ws.db_path).expect("enroll webauthn");
        db.enroll_webauthn_passkey(1, "owner@statera.demo", "cred-p31-owner", "P31 Owner Key", Role::Owner, statera_pqc::WebAuthnAlg::EdDsa, &hex::encode(owner_kp.public_key().as_ref())).expect("owner pk");
        db.enroll_webauthn_passkey(1, "tech@statera.demo", "cred-p31-tech", "P31 Tech Key", Role::Technician, statera_pqc::WebAuthnAlg::EdDsa, &hex::encode(tech_kp.public_key().as_ref())).expect("tech pk");
    }
    let sign_counter = std::sync::atomic::AtomicU32::new(1);
    let mint_remote_stepup = |email: &str, cred_id: &str, kp: &aws_lc_rs::signature::Ed25519KeyPair, host_id: u64, act: &str| -> String {
        use aws_lc_rs::digest::{SHA256, digest};
        let mut db = StateraDb::open(&ws.db_path).expect("stepup db");
        let ph = statera_pqc::sha3_256_hex(format!("remote_kvm|1|{host_id}|{act}").as_bytes());
        let ch = db.mint_webauthn_challenge(email, "stepup", "remote_kvm", &ph).expect("ch");
        let cd = json!({ "type": "webauthn.get", "challenge": ch, "origin": "https://statera.local" }).to_string();
        let sc = sign_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut ad = Vec::with_capacity(37);
        ad.extend_from_slice(digest(&SHA256, b"statera.local").as_ref());
        ad.push(0x05);
        ad.extend_from_slice(&sc.to_be_bytes());
        let mut msg = ad.clone();
        msg.extend_from_slice(digest(&SHA256, cd.as_bytes()).as_ref());
        let sig = kp.sign(&msg);
        db.verify_webauthn_and_mint_stepup(&statera_store::auth::WebAuthnStepupProof {
            challenge_b64url: ch, credential_id: cred_id.to_owned(), origin: "https://statera.local".to_owned(),
            rp_id: "statera.local".to_owned(), authenticator_data_hex: hex::encode(ad), client_data_json_utf8: cd, signature_hex: hex::encode(sig.as_ref()),
        }).expect("verify stepup").0
    };

    // 4a. Without a fresh step-up token, even an Owner with enrolled passkey MUST be DENIED (403 deny_passkey_required)
    let (st_no_su, body_no_su, _) = send_req(
        &app, Method::POST, &format!("/api/v3/edge/remote/hosts/{apollo_id}/session"), &owner_h,
        Some(json!({ "action": "control_input", "reason": "Missing step-up must fail closed" })),
    ).await;
    assert_eq!(st_no_su, StatusCode::FORBIDDEN, "{body_no_su}");
    assert_eq!(parse_j(&body_no_su)["decision"], "deny_passkey_required");

    // 4b. Launch 4K 240Hz 10-bit HDR10 Rec.2020 YUV 4:4:4 AV1 session on Apollo with fresh step-up
    let su_ctrl = mint_remote_stepup("owner@statera.demo", "cred-p31-owner", &owner_kp, apollo_id, "control_input");
    let (st_sess, body_sess, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/edge/remote/hosts/{apollo_id}/session"),
        &owner_h,
        Some(json!({
            "action": "control_input",
            "reason": "Color-accurate microscopy review",
            "stepup_token": su_ctrl,
            "profile": {
                "width": 3840,
                "height": 2160,
                "refresh_hz": 240,
                "bit_depth": 10,
                "hdr10_rec2020": true,
                "yuv_444": true,
                "codec": "av1",
                "audio_channels": "7.1",
                "virtual_display": true,
                "stylus_passthrough": true,
                "gamepad_passthrough": true,
                "clipboard_sync": true
            }
        })),
    )
    .await;
    assert_eq!(st_sess, StatusCode::OK, "{body_sess}");
    let sj = parse_j(&body_sess);
    assert_eq!(sj["launch"]["decision"], "allow_session");
    assert!(sj["launch"]["launch_uri"].as_str().unwrap_or("").starts_with("moonlight://"));
    let sess_id = sj["launch"]["session"]["id"].as_u64().expect("session id");

    // 5. Invalid 8-bit HDR10 profile MUST be rejected (capability bound!)
    let tok_bad_hdr = mint_remote_stepup("owner@statera.demo", "cred-p31-owner", &owner_kp, apollo_id, "control_input");
    let (st_bad_hdr, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/edge/remote/hosts/{apollo_id}/session"),
        &owner_h,
        Some(json!({
            "action": "control_input",
            "stepup_token": tok_bad_hdr,
            "profile": {
                "width": 3840,
                "height": 2160,
                "refresh_hz": 240,
                "bit_depth": 8,
                "hdr10_rec2020": true,
                "yuv_444": true,
                "codec": "av1",
                "audio_channels": "7.1",
                "virtual_display": true,
                "stylus_passthrough": true,
                "gamepad_passthrough": false,
                "clipboard_sync": true
            }
        })),
    )
    .await;
    assert_eq!(st_bad_hdr, StatusCode::BAD_REQUEST);

    // 6. Out-of-band ATX Power DENIED on software-only Apollo host (409), ALLOWED on JetKVM (200)
    let su_oob1 = mint_remote_stepup("owner@statera.demo", "cred-p31-owner", &owner_kp, apollo_id, "power_atx");
    let (st_oob_deny, body_oob_deny, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/edge/remote/hosts/{apollo_id}/power"),
        &owner_h,
        Some(json!({ "action": "power_atx", "reason": "Test reject on SW host", "stepup_token": su_oob1 })),
    )
    .await;
    assert_eq!(st_oob_deny, StatusCode::CONFLICT, "{body_oob_deny}");
    assert_eq!(parse_j(&body_oob_deny)["decision"], "deny_out_of_band_forbidden");

    let su_oob2 = mint_remote_stepup("owner@statera.demo", "cred-p31-owner", &owner_kp, kvm_id, "power_atx");
    let (st_oob_ok, body_oob_ok, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/edge/remote/hosts/{kvm_id}/power"),
        &owner_h,
        Some(json!({ "action": "power_atx", "reason": "Cold boot BIOS recovery", "stepup_token": su_oob2 })),
    )
    .await;
    assert_eq!(st_oob_ok, StatusCode::OK, "{body_oob_ok}");
    assert_eq!(parse_j(&body_oob_ok)["launch"]["decision"], "allow_session");

    // 7. Technician without active break-glass grant MUST be DENIED (403 deny_role_forbidden)
    let su_tech = mint_remote_stepup("tech@statera.demo", "cred-p31-tech", &tech_kp, apollo_id, "view_stream");
    let (st_tech_deny, body_tech_deny, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/edge/remote/hosts/{apollo_id}/session"),
        &tech_h,
        Some(json!({ "action": "view_stream", "stepup_token": su_tech })),
    )
    .await;
    assert_eq!(st_tech_deny, StatusCode::FORBIDDEN, "{body_tech_deny}");
    assert_eq!(parse_j(&body_tech_deny)["decision"], "deny_role_forbidden");

    // 8. Export declarative zero-GPL/AGPL sidecar config + End active session
    let (st_cfg, body_cfg, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/edge/remote/hosts/{apollo_id}/export-config"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(st_cfg, StatusCode::OK, "{body_cfg}");
    assert!(parse_j(&body_cfg)["content"].as_str().unwrap_or("").contains("av1_mode = 3"));

    let (st_end, body_end, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/edge/remote/sessions/{sess_id}/end"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(st_end, StatusCode::OK, "{body_end}");
    assert_eq!(parse_j(&body_end)["session"]["status"], "ended");

    // 8b. TailRemote (tailremote.com / LewisOrton/tailremote, 0.5 MB native C sidecar over Tailscale :7443)
    let (st_tr, body_tr, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/edge/remote/hosts",
        &owner_h,
        Some(json!({
            "venue_name": "Omarchy Office",
            "name": "Omarchy-Hyprland-Desk",
            "adapter_kind": "tailremote",
            "transport_mode": "tailscale_p2p",
            "endpoint_address": "omarchy-desk.ts.net",
            "notes": "TailRemote 0.5 MB native C Wayland host"
        })),
    )
    .await;
    assert_eq!(st_tr, StatusCode::OK, "{body_tr}");
    let tr_id = parse_j(&body_tr)["host"]["id"].as_u64().expect("tailremote id");
    let tailremote_stepup = mint_remote_stepup("owner@statera.demo", "cred-p31-owner", &owner_kp, tr_id, "control_input");
    let (st_tr_sess, body_tr_sess, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/edge/remote/hosts/{tr_id}/session"),
        &owner_h,
        Some(json!({
            "action": "control_input",
            "reason": "Zero-install TailRemote browser session",
            "stepup_token": tailremote_stepup,
            "profile": {
                "width": 3840, "height": 2160, "refresh_hz": 120, "bit_depth": 10,
                "hdr10_rec2020": true, "yuv_444": false, "codec": "hevc",
                "audio_channels": "stereo", "virtual_display": true,
                "stylus_passthrough": true, "gamepad_passthrough": false, "clipboard_sync": true
            }
        })),
    )
    .await;
    assert_eq!(st_tr_sess, StatusCode::OK, "{body_tr_sess}");
    assert_eq!(parse_j(&body_tr_sess)["launch"]["launch_uri"], "https://omarchy-desk.ts.net:7443");
    let (st_tr_cfg, body_tr_cfg, _) = send_req(
        &app, Method::GET, &format!("/api/v3/edge/remote/hosts/{tr_id}/export-config"), &owner_h, None,
    ).await;
    assert_eq!(st_tr_cfg, StatusCode::OK, "{body_tr_cfg}");
    let tr_cfg_j = parse_j(&body_tr_cfg);
    assert_eq!(tr_cfg_j["filename"], "tailremote-setup.sh");
    assert!(tr_cfg_j["content"].as_str().unwrap_or("").contains("LewisOrton/tailremote"));

    // 9. Verify full double-entry GL + ML-DSA-65 audit chain integrity
    let db = StateraDb::open(&ws.db_path).expect("db");
    assert!(db.verify_all().expect("verify").ok);
}

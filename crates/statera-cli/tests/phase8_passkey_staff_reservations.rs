//! Phase 8 Exit Gates:
//! 1. Passkey-Only Zero-Password Policy (`403 passkey_only_policy` in both `DeProd` & `DevSandbox`).
//! 2. Real P-256 `ES256` SPKI QR Invite Enrollment, Single-Use Replay Rejection, Synced `signCount=0` Login & Instant Revocation.
//! 3. Granular Hospitality Staff Isolation (`OrderTaker`, `WaiterPos`, `KitchenKds`, `HostDesk`) + Zero-Leakage Bootstrap.
//! 4. Full Reservations Replacement (`/reserve.js`, Service Pacing, Same-Floor Table Combination, Waitlist Promotion, Guest Manage Link & Verified Reviews).

mod common;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
    0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

#[tokio::test]
async fn phase8_passkey_only_qr_enrollment_staff_tiers_and_reservations_engine() {
    let ws = TempWorkspace::new("p8-passkey-reservations");
    let (lindenhof_table_id, free_4seat_table_id, menu_item_id) = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        let tables = db.list_pos_tables(1).expect("tables");
        let t_see = tables
            .iter()
            .find(|t| t.venue_name == "Lindenhof Gartenhaus" && t.status == "free")
            .expect("free Lindenhof table");
        let t_4 = tables
            .iter()
            .find(|t| t.status == "free" && t.seats == 4)
            .expect("free 4-seat table");
        let m = db
            .list_menu_items(1)
            .expect("menu")
            .into_iter()
            .find(|item| {
                item.venue_name.is_empty()
                    || item.venue_name.eq_ignore_ascii_case("ALL")
                    || item.venue_name.eq_ignore_ascii_case("Lindenhof Gartenhaus")
            })
            .expect("Lindenhof menu item")
            .id;
        (t_see.id, t_4.id, m)
    };

    // 1. DeProd MUST refuse password login (403), refuse sandbox passkey emulator (403), AND latch against DevSandbox downgrade
    let ws_prod = TempWorkspace::new("phase8-passkey-prod");
    { StateraDb::open(&ws_prod.db_path).expect("open prod db").seed_hospitality_demo(&ws_prod.vault_dir).expect("seed prod"); }
    let prod_app = build_router(AppState::open(ws_prod.db_path.clone(), "sec-p8".to_owned(), FiscalMode::DeProd, false).expect("prod state"));
    assert!(AppState::open(ws_prod.db_path.clone(), "sec-p8".to_owned(), FiscalMode::DevSandbox, false).is_err(), "DB latched in de_prod MUST refuse downgrade to dev_sandbox");
    let (st_pw_prod, body_pw_prod, _) = send_req(&prod_app, Method::POST, "/api/v3/auth/login", &[], Some(json!({ "email": "owner@statera.demo", "password": "any" }))).await;
    assert_eq!(st_pw_prod, StatusCode::FORBIDDEN, "{body_pw_prod}");
    assert!(body_pw_prod.contains("passkey_only_policy"));
    let (st_sbx_prod, _, _) = send_req(&prod_app, Method::POST, "/api/v3/auth/sandbox/passkey-login", &[], Some(json!({ "email": "owner@statera.demo" }))).await;
    assert_eq!(st_sbx_prod, StatusCode::FORBIDDEN);

    // 2. Progressive Passkey Auto-Seal in DevSandbox:
    //    (a) Before any Master/Owner passkey is enrolled, Open-Kitchen Mode keeps passkey_only=false
    //        (zero cold-boot enrollment wall).
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p8".to_owned(), FiscalMode::DevSandbox, false)
            .expect("dev state"),
    );
    let (st_pol0, body_pol0, _) = send_req(&app, Method::GET, "/api/v3/auth/policy", &[], None).await;
    assert_eq!(st_pol0, StatusCode::OK, "{body_pol0}");
    let pol0: Value = serde_json::from_str(&body_pol0).expect("pol0 json");
    assert_eq!(pol0["seal_mode"], "open_kitchen");
    assert_eq!(pol0["passkey_only"], false);
    assert_eq!(pol0["master_passkeys"], 0);

    // 3. Owner enrolls & signs in via real WebAuthn Passkey -> auto-seals Passkey-Only Mode immediately!
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let (st_pol1, body_pol1, _) = send_req(&app, Method::GET, "/api/v3/auth/policy", &[], None).await;
    assert_eq!(st_pol1, StatusCode::OK, "{body_pol1}");
    let pol1: Value = serde_json::from_str(&body_pol1).expect("pol1 json");
    assert_eq!(pol1["seal_mode"], "sealed");
    assert_eq!(pol1["auto_sealed"], true);
    assert_eq!(pol1["passkey_only"], true);

    //    (b) Immediately after Master passkey enrollment, password login is forbidden (403 passkey_only_policy).
    let (st_pw_dev, body_pw_dev, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/login",
        &[],
        Some(json!({ "email": "owner@statera.demo", "password": "statera-demo-2026" })),
    )
    .await;
    assert_eq!(st_pw_dev, StatusCode::FORBIDDEN, "{body_pw_dev}");
    assert!(body_pw_dev.contains("passkey_only_policy"));

    //    Owner mints a single-use QR invite for an Order Taker
    let owner_hdr = [("cookie", owner_ck.as_str()), ("host", "statera.local")];
    let (st_inv, inv_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/staff/invite",
        &owner_hdr,
        Some(json!({
            "email": "runner.es256@statera.demo",
            "display_name": "Max Order-Taker",
            "role": "order_taker",
            "allowed_venues": ["Lindenhof Gartenhaus"],
            "ttl_hours": 24
        })),
    )
    .await;
    assert_eq!(st_inv, StatusCode::OK, "{inv_body}");
    let inv_v: Value = serde_json::from_str(&inv_body).expect("inv json");
    let enroll_token = inv_v["enroll_token"].as_str().expect("enroll_token").to_owned();
    assert!(inv_v["qr_svg"].as_str().unwrap_or("").starts_with("<svg "));

    // 4. Real browser-format P-256 (ES256) SPKI DER Passkey Enrollment + Replay Rejection
    let (st_reg_opt, reg_opt_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/passkey/register/options",
        &[("origin", "https://statera.local"), ("host", "statera.local")],
        Some(json!({ "invite_token": enroll_token })),
    )
    .await;
    assert_eq!(st_reg_opt, StatusCode::OK, "{reg_opt_body}");
    let reg_challenge = serde_json::from_str::<Value>(&reg_opt_body).expect("reg opt")["challenge_b64url"]
        .as_str()
        .expect("reg challenge")
        .to_owned();

    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).expect("p256");
    let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref()).expect("kp");
    let mut spki = P256_SPKI_PREFIX.to_vec();
    spki.extend_from_slice(kp.public_key().as_ref());

    let origin = "https://statera.local";
    let rp_id = "statera.local";
    let rp_hash = digest(&SHA256, rp_id.as_bytes());
    let reg_client_data = json!({ "type": "webauthn.create", "challenge": reg_challenge, "origin": origin }).to_string();
    let cred_raw = b"cred-es256-runner-01";
    let cred_id_b64 = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, cred_raw);
    let reg_auth_data = statera_pqc::build_attested_auth_data_for_test(rp_id, 0x45, 0, cred_raw, -7, kp.public_key().as_ref());

    let (st_reg_ver, reg_ver_body, reg_cookies) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/passkey/register/verify",
        &[("origin", origin), ("host", rp_id)],
        Some(json!({
            "invite_token": enroll_token,
            "challenge_b64url": reg_challenge,
            "credential_id": cred_id_b64,
            "label": "Max iPhone FaceID",
            "device_hint": "iPhone",
            "origin": origin,
            "rp_id": rp_id,
            "client_data_json_utf8": reg_client_data,
            "authenticator_data_hex": hex::encode(&reg_auth_data),
            "public_key_hex": hex::encode(&spki),
            "cose_alg": -7
        })),
    )
    .await;
    assert_eq!(st_reg_ver, StatusCode::OK, "ES256 registration failed: {reg_ver_body}");
    assert_ne!(reg_cookies.len(), 0);

    // Single-use invite MUST reject reuse!
    let (st_reuse, _, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/auth/enroll/{enroll_token}"),
        &[],
        None,
    )
    .await;
    assert_eq!(st_reuse, StatusCode::FORBIDDEN);

    // Synced passkey login (signCount = 0 -> 0) MUST succeed with real P-256 ES256 signature!
    let (status_login_opt, login_opt_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/passkey/login/options",
        &[("origin", origin), ("host", rp_id)],
        Some(json!({ "email": "runner.es256@statera.demo" })),
    )
    .await;
    assert_eq!(status_login_opt, StatusCode::OK, "{login_opt_body}");
    let login_challenge = serde_json::from_str::<Value>(&login_opt_body).expect("lo")["challenge_b64url"]
        .as_str()
        .expect("ch")
        .to_owned();
    let login_client_data = json!({ "type": "webauthn.get", "challenge": login_challenge, "origin": origin }).to_string();
    let mut login_auth_data = Vec::with_capacity(37);
    login_auth_data.extend_from_slice(rp_hash.as_ref());
    login_auth_data.push(0x05);
    login_auth_data.extend_from_slice(&0_u32.to_be_bytes());
    let mut login_msg = login_auth_data.clone();
    login_msg.extend_from_slice(digest(&SHA256, login_client_data.as_bytes()).as_ref());
    let login_sig = kp.sign(&rng, &login_msg).expect("p256 sign");

    let (status_login_verify, login_verify_body, login_cookies) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/passkey/login/verify",
        &[("origin", origin), ("host", rp_id)],
        Some(json!({
            "challenge_b64url": login_challenge,
            "credential_id": cred_id_b64,
            "origin": origin,
            "rp_id": rp_id,
            "authenticator_data_hex": hex::encode(&login_auth_data),
            "client_data_json_utf8": login_client_data,
            "signature_hex": hex::encode(login_sig.as_ref()),
        })),
    )
    .await;
    assert_eq!(status_login_verify, StatusCode::OK, "ES256 synced login failed: {login_verify_body}");
    let ot_ck = login_cookies[0].split(';').next().expect("cookie").to_owned();
    let ot_hdr = [("cookie", ot_ck.as_str())];

    // 5. OrderTaker Zero-Leakage Bootstrap + Granular Cedar Enforcement
    let (status_boot, boot_body, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &ot_hdr, None).await;
    assert_eq!(status_boot, StatusCode::OK, "{boot_body}");
    let bs: Value = serde_json::from_str(&boot_body).expect("bs json");
    assert_eq!(bs["company"]["iban"], "");
    assert_eq!(bs["trial_balance"].as_array().expect("tb").len(), 0);
    assert_eq!(bs["contacts"].as_array().expect("contacts").len(), 0);
    assert_eq!(bs["pos_sessions"].as_array().expect("pos_sessions").len(), 0);
    assert_eq!(bs["capabilities"]["take_order"], Value::Bool(true));
    assert_eq!(bs["capabilities"]["ring_pos"], Value::Bool(false));
    assert_eq!(bs["capabilities"]["void_pos_item"], Value::Bool(false));
    assert!(
        bs["pos_tables"]
            .as_array()
            .expect("tables")
            .iter()
            .all(|t| t["venue_name"] == "Lindenhof Gartenhaus")
    );

    // OrderTaker CAN enter seat-tagged dishes & fire KDS, CANNOT checkout / void / 86 / edit CRM!
    let (st_chk, chk_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/tables/{lindenhof_table_id}/check"),
        &ot_hdr,
        Some(json!({
            "guest_count": 2,
            "note": "No nuts",
            "items": [{ "menu_item_id": menu_item_id, "name": "Zander", "qty": 1, "unit_minor": 2690, "vat_bps": 1900, "course": "Hauptgang", "seat_no": 1 }]
        })),
    )
    .await;
    assert_eq!(st_chk, StatusCode::OK, "{chk_body}");

    let (st_fire, fire_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/tables/{lindenhof_table_id}/fire-kds"),
        &ot_hdr,
        Some(json!({ "course": "Hauptgang", "kitchen_note": "ohne Nuesse", "hold": false })),
    )
    .await;
    assert_eq!(st_fire, StatusCode::OK, "{fire_body}");
    let kds_id = serde_json::from_str::<Value>(&fire_body).expect("fire")["ticket"]["id"]
        .as_u64()
        .expect("ticket id");

    let (st_ot_pay, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/tables/{lindenhof_table_id}/checkout"),
        &ot_hdr,
        Some(json!({ "method": "card" })),
    )
    .await;
    assert_eq!(st_ot_pay, StatusCode::FORBIDDEN, "OrderTaker MUST NOT checkout");

    let (st_ot_void, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/tables/{lindenhof_table_id}/void-item"),
        &ot_hdr,
        Some(json!({ "item_index": 0, "reason_code": "101", "reason_text": "Mistake" })),
    )
    .await;
    assert_eq!(st_ot_void, StatusCode::FORBIDDEN, "OrderTaker MUST NOT void");

    let (st_ot_86, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/menu/{menu_item_id}/availability"),
        &ot_hdr,
        Some(json!({ "sold_out": true })),
    )
    .await;
    assert_eq!(st_ot_86, StatusCode::FORBIDDEN, "OrderTaker MUST NOT toggle 86");

    // 6. KitchenKds CAN bump KDS & Auto-86, CANNOT take orders or checkout
    let kds_ck = passkey_login_cookie(&app, &ws.db_path, "kitchen@statera.demo", Some(1)).await;
    let kds_hdr = [("cookie", kds_ck.as_str())];
    let (st_bump, bump_b, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/kds/{kds_id}/status"),
        &kds_hdr,
        Some(json!({ "status": "cooking" })),
    )
    .await;
    assert_eq!(st_bump, StatusCode::OK, "{bump_b}");
    let (st_k86, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/menu/{menu_item_id}/availability"),
        &kds_hdr,
        Some(json!({ "sold_out": true })),
    )
    .await;
    assert_eq!(st_k86, StatusCode::OK);
    let (status_kitchen_checkout, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/tables/{lindenhof_table_id}/checkout"),
        &kds_hdr,
        Some(json!({ "method": "card" })),
    )
    .await;
    assert_eq!(status_kitchen_checkout, StatusCode::FORBIDDEN);

    // 7. WaiterPos CAN checkout & auto-clear table, CANNOT read DATEV/CRM
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter@statera.demo", Some(1)).await;
    let waiter_hdr = [("cookie", waiter_ck.as_str())];
    let (status_waiter_checkout, waiter_checkout_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/tables/{lindenhof_table_id}/checkout"),
        &waiter_hdr,
        Some(json!({ "method": "card" })),
    )
    .await;
    assert_eq!(status_waiter_checkout, StatusCode::OK, "{waiter_checkout_body}");
    let (status_waiter_datev, _, _) = send_req(&app, Method::GET, "/api/v1/export/datev.csv", &waiter_hdr, None).await;
    assert_eq!(status_waiter_datev, StatusCode::FORBIDDEN);

    // 8. Owner revokes OrderTaker's passkey => active session immediately dies (401)!
    let (status_staff_list, staff_list_body, _) = send_req(&app, Method::GET, "/api/v3/auth/staff", &owner_hdr, None).await;
    assert_eq!(status_staff_list, StatusCode::OK);
    let sl_v: Value = serde_json::from_str(&staff_list_body).expect("staff json");
    let pk_db_id = sl_v["staff"]
        .as_array()
        .expect("staff arr")
        .iter()
        .find(|u| u["email"] == "runner.es256@statera.demo")
        .expect("runner row")["passkeys"][0]["id"]
        .as_u64()
        .expect("pk id");
    let (status_revoke, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/auth/passkeys/{pk_db_id}/revoke"),
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(status_revoke, StatusCode::OK);
    let (status_dead, _, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &ot_hdr, None).await;
    assert_eq!(status_dead, StatusCode::UNAUTHORIZED, "revoked passkey MUST terminate active sessions");

    // 9. Reservations Replacement: /reserve.js, Same-Floor Table Combination (party of 10),
    //    Guest Self-Service Confirm + Verified Review, and HostDesk Waitlist Promotion!
    let (status_embed_js, embed_js_body, _) = send_req(&app, Method::GET, "/reserve.js", &[], None).await;
    assert_eq!(status_embed_js, StatusCode::OK);
    assert!(embed_js_body.contains("/book?embed=1"));

    let (status_avail, avail_body, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/public/reservations/availability?venue=Lindenhof+Gartenhaus&date=2027-07-10&party_size=10",
        &[],
        None,
    )
    .await;
    assert_eq!(status_avail, StatusCode::OK, "{avail_body}");
    let av_v: Value = serde_json::from_str(&avail_body).expect("avail json");
    let dinner_slot = av_v["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .find(|s| s["start"] == "19:00" && s["available"] == Value::Bool(true))
        .expect("19:00 combo slot for 10 guests");
    assert_eq!(dinner_slot["assigned_table_ids"].as_array().expect("ids").len(), 2);

    let (status_reserve, reserve_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/reservations/book",
        &[],
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "res_date": "2027-07-10",
            "start_time": "19:00",
            "party_size": 10,
            "guest_name": "Familie Lindemann",
            "guest_email": "lindemann@example.de",
            "dietary_tags": "Vegan, Geburtstag"
        })),
    )
    .await;
    assert_eq!(status_reserve, StatusCode::OK, "{reserve_body}");
    let bk_v: Value = serde_json::from_str(&reserve_body).expect("bk json");
    let manage_tok = bk_v["reservation"]["manage_token"].as_str().expect("manage token");

    let (status_confirm, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/public/booking/{manage_tok}/action"),
        &[],
        Some(json!({ "action": "confirm" })),
    )
    .await;
    assert_eq!(status_confirm, StatusCode::OK);
    let (status_review, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/public/booking/{manage_tok}/review"),
        &[],
        Some(json!({ "rating": 5, "comment": "Traumhafter Abend am See!" })),
    )
    .await;
    assert_eq!(status_review, StatusCode::OK);

    // HostDesk can manage waitlist & reservations, CANNOT take POS orders or checkout!
    let host_ck = passkey_login_cookie(&app, &ws.db_path, "host@statera.demo", Some(1)).await;
    let host_hdr = [("cookie", host_ck.as_str())];
    let (status_host_pos, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/pos/tables/{lindenhof_table_id}/check"),
        &host_hdr,
        Some(json!({ "guest_count": 2, "items": [] })),
    )
    .await;
    assert_eq!(status_host_pos, StatusCode::FORBIDDEN, "HostDesk MUST NOT take POS orders");

    let (status_waitlist, waitlist_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/waitlist",
        &[],
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "res_date": "2027-07-10",
            "desired_time": "19:30",
            "guest_name": "Large Waitlist Party",
            "party_size": 12
        })),
    )
    .await;
    assert_eq!(status_waitlist, StatusCode::OK, "{waitlist_body}");
    let wl_big_id = serde_json::from_str::<Value>(&waitlist_body).expect("wl")["waitlist"]["id"]
        .as_u64()
        .expect("wl id");
    // Promoting 12-person waitlist party onto 4-seat table MUST fail (Lean-proved)!
    let (status_overcap, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/reservations/waitlist/{wl_big_id}/promote"),
        &host_hdr,
        Some(json!({ "table_id": free_4seat_table_id })),
    )
    .await;
    assert_eq!(status_overcap, StatusCode::CONFLICT);
}

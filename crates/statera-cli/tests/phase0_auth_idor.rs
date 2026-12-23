//! Phase 0 Exit Gates 1 & 2:
//! - Auth boundary, header anti-spoofing, real `EdDSA` `WebAuthn` step-up, replay rejection,
//!   MCP co-sign & cross-company IDOR isolation.
//! - Multi-entity HGB § 290/§ 311 consolidation & cross-entity shared-room overlap guard.

mod common;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::Role;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::security::ConsolidationMode;
use statera_pqc::WebAuthnAlg;
use statera_store::db::StateraDb;
use statera_store::slice2::current_period_id;
use statera_store::slice34::NewSalesOrder;
use statera_store::slice6::NewOpportunity;
use statera_store::slice9::FiscalMode;

use statera_cli::mcp::{dispatch_mcp_tool_call, mcp_post_move_payload_hash};
use statera_cli::v2_api::commerce_bank::sepa_batch_payload_hash;
use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn sign_ed25519_assertion(
    kp: &Ed25519KeyPair,
    challenge: &str,
    origin: &str,
    rp_id: &str,
    sign_count: u32,
) -> (String, String, String) {
    let client_data = json!({
        "type": "webauthn.get",
        "challenge": challenge,
        "origin": origin
    })
    .to_string();
    let mut auth_data = Vec::with_capacity(37);
    auth_data.extend_from_slice(digest(&SHA256, rp_id.as_bytes()).as_ref());
    auth_data.push(0x05);
    auth_data.extend_from_slice(&sign_count.to_be_bytes());

    let cd_hash = digest(&SHA256, client_data.as_bytes());
    let mut signed_msg = Vec::with_capacity(auth_data.len() + 32);
    signed_msg.extend_from_slice(&auth_data);
    signed_msg.extend_from_slice(cd_hash.as_ref());
    let sig = kp.sign(&signed_msg);
    (
        hex::encode(auth_data),
        client_data,
        hex::encode(sig.as_ref()),
    )
}

#[tokio::test]
async fn gate1_auth_idor_webauthn_stepup_and_mcp_cosign() {
    let ws = TempWorkspace::new("gate1");
    let kp = Ed25519KeyPair::generate_pkcs8(&aws_lc_rs::rand::SystemRandom::new())
        .expect("ed25519 pkcs8");
    let keypair = Ed25519KeyPair::from_pkcs8(kp.as_ref()).expect("ed25519 keypair");
    let pk_hex = hex::encode(keypair.public_key().as_ref());

    let (co2_id, co2_order_id, co2_opp_id) = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        let co2 = db
            .upsert_company_entity(
                "Nordsee Events GmbH",
                "GmbH",
                "DE300000002",
                "DE89370400440532013002",
                "Hamburg",
                ConsolidationMode::ControlledFull,
                10_000,
            )
            .expect("company 2");
        db.upsert_auth_user("owner@demo.local", "Owner", Role::Owner, Some("OwnerPass!2026"), &[1, co2.id])
            .expect("owner user");
        db.upsert_auth_user("waiter@demo.local", "Waiter", Role::WaiterPos, Some("WaiterPass!2026"), &[1])
            .expect("waiter user");
        db.enroll_webauthn_passkey(
            1,
            "owner@demo.local",
            "cred-owner-1",
            "YubiKey 5",
            Role::Owner,
            WebAuthnAlg::EdDsa,
            &pk_hex,
        )
        .expect("enroll passkey");
        db.mint_bearer_token("owner@demo.local", "owner", 1, "bearer-co1-token")
            .expect("mint bearer");

        let ord2 = db
            .create_sales_order(&NewSalesOrder {
                company_id: co2.id,
                reference: "CO2-ORD-001",
                buyer_name: "Isolated Buyer",
                buyer_vat: "",
                product_id: 1,
                qty: 1,
                unit_net_minor: 50_000,
                vat_rate_bps: 1900,
            })
            .expect("co2 order");
        let c2 = db
            .upsert_crm_contact(co2.id, "Co2 Contact", "co2@example.test", "+491700000002", "direct", None)
            .expect("co2 contact");
        let opp2 = db
            .create_crm_opportunity(&NewOpportunity {
                company_id: co2.id,
                contact_id: c2.id,
                pipeline_name: "Events",
                stage_name: "Angebot",
                title: "Co2 Private Deal",
                monetary_value_minor: 90_000,
                vendor_id: None,
            })
            .expect("co2 opp");
        (co2.id, ord2.id, opp2.id)
    };
    assert!(co2_id >= 2);

    let state = AppState::open(ws.db_path.clone(), "whsec-gate1".to_owned(), FiscalMode::DevSandbox, false)
        .expect("app state");
    let app = build_router(state);

    // 1. Unauthenticated protected route => 401; deleted legacy routes => 404
    let (st, _, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &[], None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let (st_ui, _, _) = send_req(&app, Method::GET, "/ui/orders/1/girocode.svg", &[], None).await;
    assert_eq!(st_ui, StatusCode::NOT_FOUND);
    let (st_leg, _, _) = send_req(&app, Method::GET, "/legacy", &[], None).await;
    assert_eq!(st_leg, StatusCode::NOT_FOUND);

    // 2. Waiter session + spoofed X-Statera-Role/Passkey headers => 403 on EditCrm & SEPA
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter@demo.local", Some(1)).await;
    let spoof_hdrs = [
        ("cookie", waiter_ck.as_str()),
        ("x-statera-role", "owner"),
        ("x-statera-passkey", "verified"),
    ];
    let (st_crm, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/contacts",
        &spoof_hdrs,
        Some(json!({ "name": "Spoofed", "email": "s@e.test" })),
    )
    .await;
    assert_eq!(st_crm, StatusCode::FORBIDDEN);

    let (st_sepa_w, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/bank/sepa-batch",
        &spoof_hdrs,
        Some(json!({
            "msg_id": "PAIN-W1",
            "creditor_name": "Evil",
            "creditor_iban": "DE44500105175407324931",
            "amount_minor": 200_000,
            "passkey_cosigned": true
        })),
    )
    .await;
    assert_eq!(st_sepa_w, StatusCode::FORBIDDEN);

    // 3. Owner session: deleted /ui/* still 404 even authenticated; client passkey_cosigned: true is ignored => 403
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@demo.local", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];
    let (st_ui_auth, _, _) = send_req(&app, Method::GET, "/ui/orders/1/girocode.svg", &owner_hdr, None).await;
    assert_eq!(st_ui_auth, StatusCode::NOT_FOUND);
    let msg_id = "PAIN-STEPUP-01";
    let iban = "DE44500105175407324931";
    let amount = 150_000_u64;
    let (st_no_tok, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/bank/sepa-batch",
        &owner_hdr,
        Some(json!({
            "msg_id": msg_id,
            "creditor_name": "Supplier GmbH",
            "creditor_iban": iban,
            "amount_minor": amount,
            "passkey_cosigned": true
        })),
    )
    .await;
    assert_eq!(st_no_tok, StatusCode::FORBIDDEN);

    // 4. Real WebAuthn challenge + Ed25519 assertion (sign_count = 1) => stepup_token
    let phash = sepa_batch_payload_hash(1, msg_id, iban, amount);
    let (st_ch, first_challenge_json, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/webauthn/challenge",
        &owner_hdr,
        Some(json!({ "action": "approve_sepa", "payload_hash": phash })),
    )
    .await;
    assert_eq!(st_ch, StatusCode::OK, "{first_challenge_json}");
    let ch_val: Value = serde_json::from_str(&first_challenge_json).expect("challenge json");
    let ch1 = ch_val["challenge_b64url"].as_str().expect("challenge").to_owned();
    let (ad1, cd1, sig1) = sign_ed25519_assertion(&keypair, &ch1, "http://localhost", "localhost", 1);
    let (st_ver, ver_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/webauthn/verify",
        &owner_hdr,
        Some(json!({
            "challenge_b64url": ch1,
            "credential_id": "cred-owner-1",
            "origin": "http://localhost",
            "rp_id": "localhost",
            "authenticator_data_hex": ad1,
            "client_data_json_utf8": cd1,
            "signature_hex": sig1
        })),
    )
    .await;
    assert_eq!(st_ver, StatusCode::OK, "{ver_body}");
    let ver_val: Value = serde_json::from_str(&ver_body).expect("verify json");
    let stepup_tok = ver_val["stepup_token"].as_str().expect("stepup_token").to_owned();

    // Replaying sign_count = 1 on a fresh challenge MUST fail with 403 (keeping authenticated session intact)
    let (_, replay_challenge_json, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/webauthn/challenge",
        &owner_hdr,
        Some(json!({ "action": "approve_sepa", "payload_hash": phash })),
    )
    .await;
    let ch_replay = serde_json::from_str::<Value>(&replay_challenge_json).expect("ch2")["challenge_b64url"]
        .as_str()
        .expect("ch2 str")
        .to_owned();
    let (ad_rep, cd_rep, sig_rep) = sign_ed25519_assertion(&keypair, &ch_replay, "http://localhost", "localhost", 1);
    let (st_rep, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/auth/webauthn/verify",
        &owner_hdr,
        Some(json!({
            "challenge_b64url": ch_replay,
            "credential_id": "cred-owner-1",
            "origin": "http://localhost",
            "rp_id": "localhost",
            "authenticator_data_hex": ad_rep,
            "client_data_json_utf8": cd_rep,
            "signature_hex": sig_rep
        })),
    )
    .await;
    assert_eq!(st_rep, StatusCode::FORBIDDEN);

    // Submit valid one-time stepup_token with explicit VoP Match + EPC structured <PstlAdr> => 200 OK; reuse => 403 Forbidden
    let sepa_body = json!({
        "msg_id": msg_id,
        "creditor_name": "Supplier GmbH",
        "creditor_iban": iban,
        "creditor_address": { "town_name": "Berlin", "country": "DE" },
        "amount_minor": amount,
        "vop_status": "match",
        "stepup_token": stepup_tok
    });
    let (st_ok, ok_body, _) = send_req(&app, Method::POST, "/api/v2/bank/sepa-batch", &owner_hdr, Some(sepa_body.clone())).await;
    assert_eq!(st_ok, StatusCode::OK, "{ok_body}");
    let (st_reuse, _, _) = send_req(&app, Method::POST, "/api/v2/bank/sepa-batch", &owner_hdr, Some(sepa_body)).await;
    assert_eq!(st_reuse, StatusCode::FORBIDDEN);

    // 5. Cross-company /json/2/sale.order/action_confirm => 403 Forbidden
    let (st_idor, _, _) = send_req(
        &app,
        Method::POST,
        "/json/2/sale.order/action_confirm",
        &[("authorization", "Bearer bearer-co1-token")],
        Some(json!({ "ids": [co2_order_id] })),
    )
    .await;
    assert_eq!(st_idor, StatusCode::FORBIDDEN);

    // 6. MCP co-sign enforcement & cross-company opportunity isolation
    let mut db = StateraDb::open(&ws.db_path).expect("reopen db");
    let cap = AgentCapability {
        agent_id: "test-agent".to_owned(),
        revoked: false,
        allowed_companies: vec![1],
        allowed_models: vec!["ledger.move".to_owned()],
        max_auto_commit_minor: 50_000,
        allow_live_commit: true,
        effective_role: None,
    };
    let mcp_idor = dispatch_mcp_tool_call(&mut db, &cap, "statera_convert_deal_to_order", &json!({ "opportunity_id": co2_opp_id }));
    assert_eq!(mcp_idor["isError"], Value::Bool(true));

    let period = current_period_id();
    let move_lines = json!([
        { "account_id": 1200, "debit": 200_000, "credit": 0, "label": "Bank" },
        { "account_id": 8400, "debit": 0, "credit": 200_000, "label": "Revenue" }
    ]);
    let fake_cosign = dispatch_mcp_tool_call(
        &mut db,
        &cap,
        "statera_post_move",
        &json!({
            "idempotency_key": "mcp-cosign-01",
            "company_id": 1,
            "period_id": period,
            "reference": "MCP-BIG-01",
            "simulate_only": false,
            "lines": move_lines,
            "human_cosigned": true
        }),
    );
    assert_eq!(fake_cosign["isError"], Value::Bool(true));
    assert!(
        fake_cosign["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("mcp_post_move"),
        "expected step-up denial, got: {fake_cosign}"
    );

    let expected_lines = vec![
        statera_core::ledger::JournalLine { company_id: 1, account_id: 1200, debit: 200_000, credit: 0, label: "Bank".to_owned() },
        statera_core::ledger::JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 200_000, label: "Revenue".to_owned() },
    ];
    let mcp_hash = mcp_post_move_payload_hash(1, period, "mcp-cosign-02", "MCP-BIG-02", &expected_lines);
    let ch_mcp = db.mint_webauthn_challenge("owner@demo.local", "stepup", "mcp_post_move", &mcp_hash).expect("ch_mcp");
    let (ad_m, cd_m, sig_m) = sign_ed25519_assertion(&keypair, &ch_mcp, "https://statera.local", "statera.local", 2);
    let (mcp_tok, sc_m) = db
        .verify_webauthn_and_mint_stepup(&statera_store::auth::WebAuthnStepupProof {
            challenge_b64url: ch_mcp,
            credential_id: "cred-owner-1".to_owned(),
            origin: "https://statera.local".to_owned(),
            rp_id: "statera.local".to_owned(),
            authenticator_data_hex: ad_m,
            client_data_json_utf8: cd_m,
            signature_hex: sig_m,
        })
        .expect("verify mcp stepup");
    assert_eq!(sc_m, 2);

    let real_cosign = dispatch_mcp_tool_call(
        &mut db,
        &cap,
        "statera_post_move",
        &json!({
            "idempotency_key": "mcp-cosign-02",
            "company_id": 1,
            "period_id": period,
            "reference": "MCP-BIG-02",
            "simulate_only": false,
            "lines": move_lines,
            "stepup_token": mcp_tok
        }),
    );
    assert!(real_cosign.get("isError").is_none(), "expected commit: {real_cosign}");
}

#[tokio::test]
async fn gate2_multi_entity_hgb_consolidation_and_shared_room_conflict() {
    let ws = TempWorkspace::new("gate2");
    let (banquet_co, minority_co) = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.init_company("OpCo-A GmbH", "DE", "de_skr03", "DE100000001").expect("co1");
        let co2 = db
            .upsert_company_entity("Banquet-B GmbH", "GmbH", "DE100000002", "DE02", "Berlin", ConsolidationMode::ControlledFull, 10_000)
            .expect("co2");
        let co3 = db
            .upsert_company_entity("Minority-C GmbH", "GmbH", "DE100000003", "DE03", "Berlin", ConsolidationMode::EquityExcluded, 2900)
            .expect("co3");

        let p = current_period_id();
        for (cid, amt, key) in [(1, 100_000_u64, "k1"), (co2.id, 250_000_u64, "k2"), (co3.id, 999_900_u64, "k3")] {
            db.post_journal_move(
                key,
                &JournalMove {
                    id: 0,
                    company_id: cid,
                    period_id: p,
                    state: MoveState::Draft,
                    reference: format!("REV-{cid}"),
                    lines: vec![
                        JournalLine { company_id: cid, account_id: 1200, debit: amt, credit: 0, label: "Bank".to_owned() },
                        JournalLine { company_id: cid, account_id: 8400, debit: 0, credit: amt, label: "Rev".to_owned() },
                    ],
                },
            )
            .expect("post move");
        }
        db.set_company_module(1, "compliance-estate", true, true).expect("enable compliance-estate on co1");
        db.set_company_module(1, "banquet-events", true, true).expect("enable banquet on co1");
        db.set_company_module(co2.id, "banquet-events", true, true).expect("enable banquet on co2");
        db.upsert_auth_user("ceo@group.local", "CEO", Role::Owner, Some("GroupPass!2026"), &[1, co2.id, co3.id])
            .expect("ceo");
        (co2.id, co3.id)
    };

    let state = AppState::open(ws.db_path.clone(), "whsec-gate2".to_owned(), FiscalMode::DevSandbox, false)
        .expect("app state");
    let app = build_router(state);

    let ck_a = passkey_login_cookie(&app, &ws.db_path, "ceo@group.local", Some(1)).await;
    let (st_tb, tb_body, _) = send_req(&app, Method::GET, "/api/v3/consolidated/trial-balance", &[("cookie", ck_a.as_str())], None).await;
    assert_eq!(st_tb, StatusCode::OK, "{tb_body}");
    let tb: Value = serde_json::from_str(&tb_body).expect("tb json");
    let included = tb["included_company_ids"].as_array().expect("included array");
    assert_eq!(included.len(), 2);
    assert!(!included.iter().any(|v| v.as_u64() == Some(minority_co)));
    let rows = tb["rows"].as_array().expect("rows");
    let rev8400 = rows.iter().find(|r| r["code"].as_u64() == Some(8400)).expect("8400");
    assert_eq!(rev8400["credit_minor"].as_u64(), Some(350_000));

    let (st_b1, b1_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/banquet/bookings",
        &[("cookie", ck_a.as_str())],
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "room_name": "Seesaal",
            "title": "OpCo-A Wedding",
            "contact_name": "Anna",
            "event_type": "Hochzeit",
            "guests": 120,
            "occ_from": "2027-05-15T14:00",
            "occ_until": "2027-05-15T18:00",
            "state": "bestaetigt"
        })),
    )
    .await;
    assert_eq!(st_b1, StatusCode::OK, "{b1_body}");

    let ck_b = passkey_login_cookie(&app, &ws.db_path, "ceo@group.local", Some(banquet_co)).await;
    let (st_b2, b2_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/banquet/bookings",
        &[("cookie", ck_b.as_str())],
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "room_name": "Seesaal",
            "title": "Banquet-B Overlap",
            "contact_name": "Bernd",
            "event_type": "Firmenfeier",
            "guests": 90,
            "occ_from": "2027-05-15T16:00",
            "occ_until": "2027-05-15T20:00",
            "state": "option"
        })),
    )
    .await;
    assert_eq!(st_b2, StatusCode::CONFLICT, "expected 409 conflict: {b2_body}");
}

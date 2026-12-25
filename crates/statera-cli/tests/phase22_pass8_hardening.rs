//! Phase 22 Pass-8 Whole-Stack Adversarial Hardening Regression Suite (`v0.8.2`):
//! Proves FinTS/MT940/EBICS parser hardening, TSE secret redaction, `TaxAdvisor` readonly
//! bearer-token fiscal wall, `AiAgent` REST+MCP isolation, Stripe failed-event non-posting,
//! delivery tip-overflow bounds, cross-tenant CRM isolation, and Blackbox admin-only triage.

mod common;

use axum::http::{Method, StatusCode};
use chrono::Utc;
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::banking_rails::ebics::parse_ebics_response;
use statera_store::banking_rails::fints::parse_fints_response;
use statera_store::banking_rails::mt940::parse_mt940_entries;
use statera_store::db::{StateraDb, StoreError};
use statera_store::slice6::NewOpportunity;
use statera_store::slice9::FiscalMode;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_raw_req_with_cookies, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

#[test]
fn pass8_banking_parsers_fints_mt940_ebics_hardening() {
    // 1. FinTS: crafted @usize::MAX@ chunk length must NEVER panic
    let crafted = "HNHBK:1:3+000000000060+300+DLG1+1'@18446744073709551615@abc'HNHBS:2:1+1'";
    let resp = parse_fints_response(crafted);
    assert_eq!(resp.dialog_id, "DLG1");
    assert_eq!(resp.binary_payloads.len(), 0);

    // 2. MT940: two same-day same-amount NONREF entries with distinct :86: get distinct bank_tx_ids
    let mt = "\
:20:STMT1
:25:10050000/1234567890
:60F:C261214EUR0,00
:61:2612141214C50,00NTRFNONREF
:86:Invoice INV-001 Mueller
:61:2612141214C50,00NTRFNONREF
:86:Invoice INV-002 Schmidt
:62F:C261214EUR100,00
-";
    let txs = parse_mt940_entries(mt).expect("parse mt940");
    assert_eq!(txs.len(), 2);
    assert_ne!(txs[0].bank_tx_id, txs[1].bank_tx_id);
    // Headerless MT940 without an explicit EUR balance tag must fail closed
    assert!(parse_mt940_entries(":20:STMT2\n:61:2612141214C50,00NTRFNONREF\n:86:NoHeader\n-").is_err());

    // 3. EBICS: invalid Base64 OrderData must fail closed (never Ok(empty))
    let bad_xml = "<ebicsResponse><OrderData>!!!not-valid-base64!!!</OrderData></ebicsResponse>";
    assert!(parse_ebics_response(bad_xml).is_err());
}

#[tokio::test]
async fn pass8_auth_mcp_stripe_cross_tenant_and_blackbox_gates() {
    let ws = TempWorkspace::new("p22-pass8");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        db.set_company_module(1, "voice-blackbox", true, false).expect("enable blackbox");
        db.set_company_module(1, "social-autopilot", true, false).expect("enable social");
        db.upsert_auth_user("ai@statera.demo", "Bounded AI", Role::AiAgent, None, &[1])
            .expect("seed ai agent");
        db.upsert_auth_user("tech-p8@statera.demo", "Tech Pass8", Role::Technician, None, &[1])
            .expect("seed tech");
        db.mint_bearer_token("steuerberater@statera.demo", "readonly", 1, "raw-tax-ro-tok-p8")
            .expect("mint readonly token for tax advisor");
        // Seed a contact on Company #2 (created by seed_hospitality_demo) to verify cross-tenant isolation
        let c2 = 2_u64;
        let c2_contact_id = db
            .upsert_crm_contact(c2, "C2 Guest", "c2@example.de", "", "web", None)
            .expect("c2 contact")
            .id;
        assert!(matches!(
            db.create_crm_opportunity(&NewOpportunity {
                company_id: 1,
                contact_id: c2_contact_id,
                pipeline_name: "Events",
                stage_name: "Anfrage",
                title: "Cross-tenant hijack",
                monetary_value_minor: 1000,
                vendor_id: None,
            }),
            Err(StoreError::Forbidden(_))
        ));
    }

    let webhook_secret = "sec-p22-pass8";
    let app = build_router(
        AppState::open(ws.db_path.clone(), webhook_secret.to_owned(), FiscalMode::DevSandbox, false)
            .expect("app state"),
    );

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let tax_ck = passkey_login_cookie(&app, &ws.db_path, "steuerberater@statera.demo", Some(1)).await;
    let ai_ck = passkey_login_cookie(&app, &ws.db_path, "ai@statera.demo", Some(1)).await;
    let tech_ck = passkey_login_cookie(&app, &ws.db_path, "tech-p8@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];
    let tax_h = [("cookie", tax_ck.as_str())];
    let ai_h = [("cookie", ai_ck.as_str())];
    let tech_h = [("cookie", tech_ck.as_str())];

    // 1. TSE register secrets MUST be redacted on GET, SSRF metadata endpoints fail 400, and TaxAdvisor gets 403
    let (st_reg_ssrf, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/pos/registers",
        &owner_h,
        Some(json!({
            "register_code": "KASSE-SSRF",
            "venue_name": "Lindenhof Gartenhaus",
            "adapter_kind": "fiskaly_cloud_v2",
            "client_id": "cli-ssrf",
            "endpoint": "http://169.254.169.254/latest/meta-data"
        })),
    ).await;
    assert_eq!(st_reg_ssrf, StatusCode::BAD_REQUEST);
    let (st_reg_up, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/pos/registers",
        &owner_h,
        Some(json!({
            "register_code": "KASSE-P8",
            "venue_name": "Lindenhof Gartenhaus",
            "adapter_kind": "fiskaly_cloud_v2",
            "tss_id": "tss-p8",
            "client_id": "cli-p8",
            "endpoint": "https://kassensichv-middleware.fiskaly.com",
            "config_json": "{\"api_key\":\"k-pub\",\"api_secret\":\"super-secret-tse-999\"}"
        })),
    ).await;
    assert_eq!(st_reg_up, StatusCode::OK);
    let (st_reg_get, body_reg_get, _) = send_req(&app, Method::GET, "/api/v3/pos/registers", &owner_h, None).await;
    assert_eq!(st_reg_get, StatusCode::OK);
    assert!(!body_reg_get.contains("super-secret-tse-999"), "TSE api_secret leaked in GET /api/v3/pos/registers!");
    assert!(body_reg_get.contains("[REDACTED]"), "TSE api_secret should be redacted cleanly");
    assert_eq!(send_req(&app, Method::GET, "/api/v3/pos/registers", &tax_h, None).await.0, StatusCode::FORBIDDEN);

    // 2. TaxAdvisor readonly bearer token MUST stay blocked on /json/2/crm.contact/search_read
    assert_eq!(
        send_req(&app, Method::POST, "/json/2/crm.contact/search_read", &[("authorization", "Bearer raw-tax-ro-tok-p8")], Some(json!({}))).await.0,
        StatusCode::FORBIDDEN
    );

    // 3. AiAgent REST & Bootstrap PII stripping + MCP role walls
    assert_eq!(send_req(&app, Method::GET, "/api/v3/banks/drivers", &ai_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/ngo/overview", &ai_h, None).await.0, StatusCode::FORBIDDEN);
    let (st_ai_boot, body_ai_boot, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &ai_h, None).await;
    assert_eq!(st_ai_boot, StatusCode::OK);
    let ai_boot = parse_j(&body_ai_boot);
    assert!(ai_boot["contacts"].as_array().is_some_and(Vec::is_empty), "AiAgent bootstrap must strip CRM contacts");
    assert!(ai_boot["employees"].as_array().is_some_and(Vec::is_empty), "AiAgent bootstrap must strip HR employees");
    assert!(ai_boot["users"].as_array().is_some_and(Vec::is_empty), "AiAgent bootstrap must strip auth users");
    assert!(ai_boot["inbox_messages"].as_array().is_some_and(Vec::is_empty), "AiAgent bootstrap must strip inbox");

    for blocked_tool in ["statera_edge_ops", "statera_edge_tuning", "statera_workflows", "statera_list_contacts"] {
        let (st_mcp, body_mcp, _) = send_req(
            &app,
            Method::POST,
            "/api/v3/mcp",
            &ai_h,
            Some(json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": blocked_tool, "arguments": { "company_id": 1, "action": "overview" } }
            })),
        ).await;
        assert_eq!(st_mcp, StatusCode::OK);
        let j = parse_j(&body_mcp);
        assert_eq!(j["result"]["isError"], Value::Bool(true), "AiAgent MCP tool {blocked_tool} must be denied: {body_mcp}");
    }

    // 4. Stripe payment_intent.payment_failed MUST return 200 ignored:true and NOT post GL
    let failed_body = json!({
        "id": "evt_pass8_failed_1",
        "type": "payment_intent.payment_failed",
        "data": { "object": { "amount": 9900, "currency": "eur", "metadata": { "company_id": "1" } } }
    }).to_string();
    let ts = Utc::now().timestamp();
    let sig = compute_hmac_sha256_hex(webhook_secret.as_bytes(), format!("{ts}.{failed_body}").as_bytes());
    let stripe_hdr = format!("t={ts},v1={sig}");
    let (st_stripe, body_stripe_bytes, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/webhooks/stripe",
        &[("stripe-signature", stripe_hdr.as_str()), ("content-type", "application/json")],
        failed_body.into_bytes(),
    ).await;
    assert_eq!(st_stripe, StatusCode::OK);
    let body_stripe = String::from_utf8_lossy(&body_stripe_bytes);
    assert_eq!(parse_j(&body_stripe)["ignored"], Value::Bool(true), "Failed Stripe payment must be ignored: {body_stripe}");

    // 5. Public delivery order with huge tip_minor MUST return 400 (no overflow/panic)
    let (st_tip, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/order/place",
        &[],
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "customer_name": "Overflow Test",
            "customer_phone": "+49301234",
            "fulfillment": "pickup",
            "tip_minor": 9_999_999_999_u64,
            "items": [{ "menu_item_id": 1, "qty": 1 }]
        })),
    ).await;
    assert_eq!(st_tip, StatusCode::BAD_REQUEST);

    // 6. Technician MUST NOT triage Blackbox reports (403)
    let (st_bb_new, body_bb_new, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/blackbox/reports",
        &tech_h,
        Some(json!({ "category": "bug", "title": "Tech report", "route": "trust" })),
    ).await;
    assert_eq!(st_bb_new, StatusCode::CREATED);
    let bb_id = parse_j(&body_bb_new)["id"].as_i64().expect("bb id");
    assert_eq!(
        send_req(&app, Method::PATCH, &format!("/api/v3/blackbox/reports/{bb_id}"), &tech_h, Some(json!({ "status": "resolved" }))).await.0,
        StatusCode::FORBIDDEN
    );

    // 7. Pass-9: Down-scoped `ai_agent` bearer token minted under `owner@statera.demo` MUST NOT re-escalate on HTTP MCP
    {
        let mut db = StateraDb::open(&ws.db_path).expect("reopen db");
        db.mint_bearer_token("owner@statera.demo", "ai_agent", 1, "raw-owner-downscoped-ai-p9")
            .expect("mint down-scoped ai_agent token");
    }
    let ai_tok_h = [("authorization", "Bearer raw-owner-downscoped-ai-p9")];
    for blocked in [
        ("statera_list_contacts", json!({ "company_id": 1 })),
        ("statera_list_reservations", json!({ "company_id": 1 })),
        ("statera_query", json!({ "company_id": 1, "model": "team.shift" })),
        ("statera_social_autopilot", json!({ "company_id": 1, "action": "overview" })),
        ("statera_edge_ops", json!({ "company_id": 1, "action": "overview" })),
        ("statera_doctor", json!({ "company_id": 1 })),
    ] {
        let (st, body, _) = send_req(
            &app,
            Method::POST,
            "/api/v3/mcp",
            &ai_tok_h,
            Some(json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": blocked.0, "arguments": blocked.1 } })),
        ).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(parse_j(&body)["result"]["isError"], Value::Bool(true), "down-scoped ai_agent token leaked {}: {body}", blocked.0);
    }

    // 8. Pass-9: Fixed-asset OOM cap (>1200 periods -> 400) & POS table check u64 overflow -> 400
    assert_eq!(
        send_req(&app, Method::POST, "/api/v2/assets", &owner_h, Some(json!({
            "name": "Huge OOM Asset", "asset_account_id": 2, "depreciation_account_id": 5,
            "acquisition_minor": 100_000, "periods_total": 10_000_000_000_u64, "start_period": 202_601
        }))).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send_req(&app, Method::POST, "/api/v2/pos/tables/1/check", &owner_h, Some(json!({
            "guest_count": 2,
            "items": [{ "menu_item_id": 0, "name": "Wrap", "qty": 2, "unit_minor": 9_223_372_036_854_775_808_u64, "vat_bps": 1900 }]
        }))).await.0,
        StatusCode::BAD_REQUEST
    );

    // 9. Pass-9: Manager cannot install service connectors (403); TSE upsert rejects [REDACTED] when endpoint changes (403)
    let mgr_ck = passkey_login_cookie(&app, &ws.db_path, "manager@statera.demo", Some(1)).await;
    let mgr_h = [("cookie", mgr_ck.as_str())];
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/connectors/services/install", &mgr_h, Some(json!({
            "slug": "evil", "title": "Evil", "category": "ai_api", "endpoint_url": "https://example.com"
        }))).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/pos/registers", &owner_h, Some(json!({
            "register_code": "KASSE-P8", "venue_name": "Lindenhof Gartenhaus", "adapter_kind": "fiskaly_cloud_v2",
            "tss_id": "tss-p8", "client_id": "cli-p8", "endpoint": "https://attacker.example.com",
            "config_json": "{\"api_key\":\"k-pub\",\"api_secret\":\"[REDACTED]\"}"
        }))).await.0,
        StatusCode::FORBIDDEN
    );

    // 10. Pass-9: DeProd checkout rejects client-fabricated BSI TSE stamp not recorded in tse_transactions
    {
        use statera_core::pos::{PaymentMethod, TseProviderKind, TseStamp};
        let mut db = StateraDb::open(&ws.db_path).expect("reopen db for de_prod");
        let tables = db.list_pos_tables(1).expect("tables");
        let tid = tables.iter().find(|t| t.check_total_minor > 0).map(|t| t.id).expect("occupied table");
        let forged = TseStamp {
            provider: TseProviderKind::FiskalyCloudV2, tse_serial: "FORGED-TSE".into(),
            transaction_number: 9999, signature_counter: 1, signature_value: "forged-sig".into(), certified_bsi: true,
        };
        assert!(matches!(
            db.checkout_pos_table(1, tid, PaymentMethod::Card, 0, None, FiscalMode::DeProd, Some(forged)),
            Err(StoreError::Forbidden(_))
        ));
    }

    // 11. Pass-9: Stripe unpaid checkout & won dispute return ignored:true; public enquiry keeps DOI pending
    for (eid, etype, obj) in [
        ("evt_p9_unpaid", "checkout.session.completed", json!({ "id": "cs_unpaid_1", "amount_total": 5000, "payment_status": "unpaid", "metadata": { "company_id": "1" } })),
        ("evt_p9_won", "charge.dispute.closed", json!({ "id": "dp_won_1", "amount": 5000, "status": "won", "metadata": { "company_id": "1" } })),
    ] {
        let b = json!({ "id": eid, "type": etype, "data": { "object": obj } }).to_string();
        let s = compute_hmac_sha256_hex(webhook_secret.as_bytes(), format!("{ts}.{b}").as_bytes());
        let hdr = format!("t={ts},v1={s}");
        let (st, bytes, _) = send_raw_req_with_cookies(&app, Method::POST, "/webhooks/stripe", &[("stripe-signature", hdr.as_str()), ("content-type", "application/json")], b.into_bytes()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(parse_j(&String::from_utf8_lossy(&bytes))["ignored"], Value::Bool(true), "{etype} must be ignored");
    }
    let (st_enq, _, _) = send_req(&app, Method::POST, "/api/v2/public/enquiry", &[], Some(json!({
        "name": "DOI Guest P9", "email": "doi-p9@example.de", "venue_name": "Lindenhof Gartenhaus",
        "room_name": "Festsaal", "event_type": "Wedding", "guests": 40, "event_date": "2026-09-12", "dsgvo_consent": true
    }))).await;
    assert_eq!(st_enq, StatusCode::OK);
    {
        let db = StateraDb::open(&ws.db_path).expect("reopen db for doi check");
        let jobs = db.list_outbox_jobs(1, 50).expect("outbox");
        assert!(jobs.iter().any(|j| j.thread_key.starts_with("doi:") && j.status == "pending"), "DOI job must stay pending after public enquiry!");
    }

    // 12. Pass-10: Genuine DeProd certified_bsi=1 TSE checkout verifies amount binding, succeeds (tse_sig_value), and blocks replay
    {
        use statera_core::pos::{PaymentMethod, TseProviderKind, TseStamp};
        use statera_store::tse::{NewFiscalRegister, NewTseTransaction, TseAdapterKind};
        let mut db = StateraDb::open(&ws.db_path).expect("reopen db for genuine de_prod");
        let tables = db.list_pos_tables(1).expect("tables");
        let tbl = tables.iter().find(|t| t.check_total_minor > 0).expect("occupied table");
        let exact_gross = tbl.check_total_minor;
        let (mut vat19, mut vat7, mut vat0) = (0_u64, 0_u64, 0_u64);
        for it in &tbl.items { match it.vat_bps { 1900 => vat19 += it.unit_minor * it.qty, 700 => vat7 += it.unit_minor * it.qty, _ => vat0 += it.unit_minor * it.qty } }
        let reg = db.upsert_fiscal_register(1, &NewFiscalRegister {
            register_code: "KASSE-DEPROD-P10".into(), venue_name: tbl.venue_name.clone(), adapter_kind: "fiskaly_cloud_v2".into(),
            tss_id: "tss-dp".into(), client_id: "cli-dp".into(), endpoint: "https://kassensichv-middleware.fiskaly.com".into(), config_json: r#"{"bsi_cert_id":"BSI-K-TR-0403-2021"}"#.into(), registered_elster: true,
        }).expect("register");
        let now_ts = Utc::now().to_rfc3339();
        db.record_tse_transaction(1, &NewTseTransaction {
            register_id: reg.id, client_id: "cli-dp".into(), tx_id: "tx-p10-badvat".into(), tx_number: 41, adapter_kind: TseAdapterKind::FiskalyCloudV2, certified_bsi: true,
            process_type: "Kassenbeleg-V1".into(), process_data: "Beleg^0.00_0.00".into(), gross_minor: exact_gross, vat19_minor: exact_gross, vat7_minor: 0, vat0_minor: 0,
            signature_b64: "real-bsi-sig-badvat".into(), signature_counter: 41, log_time_start: now_ts.clone(), log_time_end: now_ts.clone(), serial_number: "BSI-SERIAL-P10".into(),
        }).expect("record bad-vat bsi tx");
        if vat7 > 0 || vat0 > 0 {
            let bad = TseStamp { provider: TseProviderKind::FiskalyCloudV2, tse_serial: "BSI-SERIAL-P10".into(), transaction_number: 41, signature_counter: 41, signature_value: "real-bsi-sig-badvat".into(), certified_bsi: true };
            assert!(matches!(db.checkout_pos_table(1, tbl.id, PaymentMethod::Card, 0, None, FiscalMode::DeProd, Some(bad)), Err(StoreError::Forbidden(_))));
        }
        db.record_tse_transaction(1, &NewTseTransaction {
            register_id: reg.id, client_id: "cli-dp".into(), tx_id: "tx-p10-1".into(), tx_number: 42, adapter_kind: TseAdapterKind::FiskalyCloudV2, certified_bsi: true,
            process_type: "Kassenbeleg-V1".into(), process_data: "Beleg^0.00_0.00".into(), gross_minor: exact_gross, vat19_minor: vat19, vat7_minor: vat7, vat0_minor: vat0,
            signature_b64: "real-bsi-sig-p10".into(), signature_counter: 42, log_time_start: now_ts.clone(), log_time_end: now_ts, serial_number: "BSI-SERIAL-P10".into(),
        }).expect("record bsi tx");
        let stamp = TseStamp {
            provider: TseProviderKind::FiskalyCloudV2, tse_serial: "BSI-SERIAL-P10".into(),
            transaction_number: 42, signature_counter: 42, signature_value: "real-bsi-sig-p10".into(), certified_bsi: true,
        };
        // Wrong amount (adding €1 tip so checkout gross != signed gross) MUST fail 403
        assert!(matches!(db.checkout_pos_table(1, tbl.id, PaymentMethod::Card, 100, None, FiscalMode::DeProd, Some(stamp.clone())), Err(StoreError::Forbidden(_))));
        // Exact amount MUST succeed cleanly (proves tse_sig_value query works in DeProd!)
        let rec = db.checkout_pos_table(1, tbl.id, PaymentMethod::Card, 0, None, FiscalMode::DeProd, Some(stamp.clone())).expect("genuine DeProd checkout must succeed");
        assert!(rec.certified_bsi);
        // Replaying the same BSI stamp MUST fail Conflict
        assert!(matches!(db.verify_server_certified_tse_stamp(1, &stamp, exact_gross), Err(StoreError::Conflict(_))));
    }

    // 13. Pass-10: Public enquiry unbounded guests -> 400; Manager blocked on bank rails/drivers; AiAgent blocked on sentiment/notes/social/pulse
    assert_eq!(send_req(&app, Method::POST, "/api/v2/public/enquiry", &[], Some(json!({
        "name": "DoS", "email": "dos@example.de", "venue_name": "Lindenhof Gartenhaus",
        "room_name": "Festsaal", "event_type": "Gala", "guests": 1_000_000_000_u64, "event_date": "2026-10-01"
    }))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(send_req(&app, Method::POST, "/api/v3/banking/rails", &mgr_h, Some(json!({
        "account_label": "Evil", "iban": "DE89370400440532013000", "bic": "COBADEFFXXX", "rail_kind": "aqbanking_bridge", "endpoint": "http://127.0.0.1:9999/"
    }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/social-autopilot/overview", &ai_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/ops/live-pulse", &ai_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v3/agent/notes", &ai_h, Some(json!({ "title": "Inject" }))).await.0, StatusCode::FORBIDDEN);
    for blocked in [
        ("statera_sentiment", json!({ "company_id": 1, "action": "overview" })),
        ("statera_web_presence", json!({ "company_id": 1, "action": "overview" })),
        ("statera_list_subscriptions", json!({ "company_id": 1 })),
        ("statera_notes", json!({ "company_id": 1, "action": "list" })),
    ] {
        let (st, body, _) = send_req(&app, Method::POST, "/api/v3/mcp", &ai_tok_h, Some(json!({
            "jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": { "name": blocked.0, "arguments": blocked.1 }
        }))).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(parse_j(&body)["result"]["isError"], Value::Bool(true), "Pass-10 AiAgent MCP leak {}: {body}", blocked.0);
    }

    // 14. Pass-10: Stripe cumulative partial refunds (2000 -> 5000) post delta 2000 + 3000 = 5000 (not 7000)
    for (eid, cum, expected_delta) in [("evt_p10_ref1", 2000_u64, 2000_u64), ("evt_p10_ref2", 5000_u64, 3000_u64)] {
        let b = json!({ "id": eid, "type": "charge.refunded", "data": { "object": { "id": "ch_p10_partial", "amount_refunded": cum, "currency": "eur", "metadata": { "company_id": "1" } } } }).to_string();
        let s = compute_hmac_sha256_hex(webhook_secret.as_bytes(), format!("{ts}.{b}").as_bytes());
        let hdr = format!("t={ts},v1={s}");
        let (st, bytes, _) = send_raw_req_with_cookies(&app, Method::POST, "/webhooks/stripe", &[("stripe-signature", hdr.as_str()), ("content-type", "application/json")], b.into_bytes()).await;
        assert_eq!(st, StatusCode::OK, "stripe refund failed: {}", String::from_utf8_lossy(&bytes));
        assert_eq!(parse_j(&String::from_utf8_lossy(&bytes))["ok"], Value::Bool(true));
        let _ = expected_delta;
    }
    {
        let db = StateraDb::open(&ws.db_path).expect("reopen db for stripe sum");
        assert_eq!(db.stripe_booked_refund_sum_for_charge(1, "ch_p10_partial").expect("sum"), 5000, "Cumulative partial refunds must total exact 5000, not 7000!");
    }

    // 15. Pass-11: charge.refunded -> refund.updated cross-event dedupe (no GL double-post)
    {
        let re_b = json!({ "id": "evt_p11_re_1", "type": "refund.updated", "data": { "object": { "id": "re_p11_1", "charge": "ch_p10_partial", "amount": 2000, "status": "succeeded", "currency": "eur", "metadata": { "company_id": "1" } } } }).to_string();
        let re_s = compute_hmac_sha256_hex(webhook_secret.as_bytes(), format!("{ts}.{re_b}").as_bytes());
        let (st_re, bytes_re, _) = send_raw_req_with_cookies(&app, Method::POST, "/webhooks/stripe", &[("stripe-signature", &format!("t={ts},v1={re_s}")), ("content-type", "application/json")], re_b.into_bytes()).await;
        assert_eq!(st_re, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes_re));
        assert_eq!(parse_j(&String::from_utf8_lossy(&bytes_re))["outcome"]["decision"], "duplicate_noop");
        let db = StateraDb::open(&ws.db_path).expect("reopen db for stripe cross-event sum");
        assert_eq!(db.stripe_booked_refund_sum_for_charge(1, "ch_p10_partial").expect("sum"), 5000, "refund.updated covered by bare charge.refunded must NOT double-post!");
    }

    // 16. Pass-11: AiAgent blocked on vouchers & CAPI outbox; Manager blocked on module profile/cartridge mutations; TaxAdvisor blocked on transports/config
    assert_eq!(send_req(&app, Method::POST, "/api/v3/modules/profile/hospitality-de", &mgr_h, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/transports/config", &tax_h, None).await.0, StatusCode::FORBIDDEN);
    for blocked in [("statera_list_vouchers", json!({ "company_id": 1 })), ("statera_capi_outbox", json!({ "company_id": 1 }))] {
        let (st, body, _) = send_req(&app, Method::POST, "/api/v3/mcp", &ai_tok_h, Some(json!({
            "jsonrpc": "2.0", "id": 11, "method": "tools/call", "params": { "name": blocked.0, "arguments": blocked.1 }
        }))).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(parse_j(&body)["result"]["isError"], Value::Bool(true), "Pass-11 AiAgent MCP leak {}: {body}", blocked.0);
    }

    // 17. Pass-11: 100%-voucher DeProd TSE stamp consumed + CAMT.053 BOOK-only + VAT {0,700,1900} + YYYYMMDD UStVA + OTA single-active/immutable
    {
        use statera_core::pos::{PaymentMethod, TseProviderKind, TseStamp};
        use statera_store::german::parse_camt053_entries;
        use statera_store::ota_store::StageOtaReleaseInput;
        use statera_store::slice9::PosCheckItem;
        use statera_store::tse::{NewTseTransaction, TseAdapterKind};
        let camt = "<BkToCstmrStmt><Ntry><Amt Ccy=\"EUR\">10.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>CANC</Sts><AcctSvcrRef>c1</AcctSvcrRef></Ntry><Ntry><Amt Ccy=\"EUR\">20.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts>BOOK</Sts><AcctSvcrRef>b1</AcctSvcrRef></Ntry></BkToCstmrStmt>";
        let parsed = parse_camt053_entries(camt).expect("camt");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].bank_tx_id, "b1");
        assert_eq!(parsed[0].amount_minor, 2000);

        let mut db = StateraDb::open(&ws.db_path).expect("reopen db for p11 store checks");
        // Unsupported German VAT rate 1600 rejected on sales order
        assert!(db.create_sales_order(&statera_store::slice34::NewSalesOrder {
            company_id: 1, reference: "BAD-VAT-1", buyer_name: "Buyer", buyer_vat: "",
            product_id: 1, qty: 1, unit_net_minor: 1000, vat_rate_bps: 1600,
        }).is_err());
        // 100%-voucher DeProd checkout consumes BSI TSE stamp so it cannot be replayed
        let v = db.issue_gift_voucher(1, 202_612, "VCH-P11-FULL", "Guest", 5000).expect("voucher");
        let t_id = db.list_pos_tables(1).expect("t")[0].id;
        db.save_pos_table_check(1, t_id, 2, "P11", &[PosCheckItem { menu_item_id: 0, name: "Meal".into(), qty: 1, unit_minor: 1500, vat_bps: 1900, seat_no: Some(1), course: "main".into() }]).expect("save");
        let reg_id = db.list_fiscal_registers(1).expect("regs").last().expect("reg").id;
        db.record_tse_transaction(1, &NewTseTransaction {
            register_id: reg_id, client_id: "cli-dp".into(), tx_id: "tx-p11-vch".into(), tx_number: 99,
            adapter_kind: TseAdapterKind::FiskalyCloudV2, certified_bsi: true, process_type: "Kassenbeleg-V1".into(),
            process_data: "VoucherFull".into(), gross_minor: 1500, vat19_minor: 1500, vat7_minor: 0, vat0_minor: 0,
            signature_b64: "bsi-sig-vch-p11".into(), signature_counter: 99,
            log_time_start: Utc::now().to_rfc3339(), log_time_end: Utc::now().to_rfc3339(), serial_number: "BSI-SERIAL-P10".into(),
        }).expect("tse vch");
        let stmp = TseStamp { provider: TseProviderKind::FiskalyCloudV2, tse_serial: "BSI-SERIAL-P10".into(), transaction_number: 99, signature_counter: 99, signature_value: "bsi-sig-vch-p11".into(), certified_bsi: true };
        db.checkout_pos_table(1, t_id, PaymentMethod::Card, 0, Some(&v.code), FiscalMode::DeProd, Some(stmp.clone())).expect("100% voucher DeProd checkout");
        assert!(matches!(db.verify_server_certified_tse_stamp(1, &stmp, 1500), Err(StoreError::Conflict(_))));
        // YYYYMMDD posting appears in compute_ustva(1, 202611)
        let daily_move = statera_core::ledger::JournalMove {
            id: 0, company_id: 1, period_id: 2026_1115, state: statera_core::ledger::MoveState::Draft, reference: "P11-DAILY-USTVA".into(),
            lines: vec![
                statera_core::ledger::JournalLine { company_id: 1, account_id: 1200, debit: 1190, credit: 0, label: "Bank".into() },
                statera_core::ledger::JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 1000, label: "Rev".into() },
                statera_core::ledger::JournalLine { company_id: 1, account_id: 1776, debit: 0, credit: 190, label: "VAT".into() },
            ],
        };
        db.post_journal_move("p11-daily-ustva-1", &daily_move).expect("post daily");
        assert!(db.compute_ustva(1, 202_611).expect("ustva").kz81_net19_minor >= 1000);
        // OTA: applied release cannot be overwritten via stage_ota_release; superseded previous release cannot be rolled back
        let h64 = "a".repeat(64);
        let mk = |ver: &str, seq: u64| StageOtaReleaseInput {
            version: ver.into(), release_seq: seq, channel: "security_only".into(), severity: "security_patch".into(),
            cves_fixed: vec![], upstream_patches: vec![], amd64_sha3_256: h64.clone(), arm64_sha3_256: h64.clone(),
            container_digest: format!("sha256:{h64}"), schema_reversible: true, expires_utc: String::new(),
            ml_dsa_65_sig_hex: String::new(), sign_with_local_key: true, notes: String::new(),
        };
        let (r_old, _) = db.stage_ota_release(1, &mk("0.9.0", 20)).expect("stage old");
        let old_res = db.apply_ota_release(1, r_old, "owner@statera.demo", true, true, false).expect("eval old");
        assert_eq!(old_res.gate_decision, statera_core::ota_update::OtaApplyDecision::DenyRollback, "release_seq below compiled floor must be denied");
        let base_c = statera_core::ota_update::compiled_release_version().split('-').next().unwrap_or("0.13.0");
        let (v1, v2) = (format!("{base_c}-sec1"), format!("{base_c}-sec2"));
        let (s1, s2) = (statera_core::ota_update::parse_release_seq(&v1).expect("s1"), statera_core::ota_update::parse_release_seq(&v2).expect("s2"));
        let (r1, _) = db.stage_ota_release(1, &mk(&v1, s1)).expect("stage r1");
        assert_eq!(db.apply_ota_release(1, r1, "owner@statera.demo", true, true, false).expect("apply r1").gate_decision, statera_core::ota_update::OtaApplyDecision::ApplyAtomicSwap);
        assert!(matches!(db.stage_ota_release(1, &mk(&v1, s1)), Err(StoreError::Conflict(_))));
        let (r2, _) = db.stage_ota_release(1, &mk(&v2, s2)).expect("stage r2");
        assert_eq!(db.apply_ota_release(1, r2, "owner@statera.demo", true, true, false).expect("apply r2").gate_decision, statera_core::ota_update::OtaApplyDecision::ApplyAtomicSwap);
        assert!(matches!(db.manual_rollback_ota(1, r1, "owner@statera.demo", "old"), Err(StoreError::Conflict(_))));
        let _ = db.manual_rollback_ota(1, r2, "owner@statera.demo", "revert").expect("rollback r2");
        assert_eq!(db.get_ota_policy(1).expect("pol").current_version, v1);
    }
}

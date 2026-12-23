//! Phase 23 Pass-12 Whole-Stack Adversarial Hardening Regression Suite (`v0.8.2`):
//! Verifies every Pass-12 fix across Domains A (CAMT/DATEV/TSE/SKR04/venue wall),
//! B (Mollie/Stripe/Delivery webhooks, `/t/collect`, PII role walls), and
//! C (`i64::MAX` saturating overview sums, ZPP `u128`, HTTP-MCP role gates).

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::ngo::{ZppPacketOutcome, eval_zpp_packet};
use statera_core::transports::{PaymentEventKind, PaymentProvider, PaymentWebhookDecision};
use statera_store::db::StateraDb;
use statera_store::edge_ops_store::UpsertWifiNodeInput;
use statera_store::german::{parse_camt053_entries, render_datev_extf_csv};
use statera_store::reputation_store::UpsertListingInput;
use statera_store::slice9::FiscalMode;
use statera_store::slice10::NewVendorBill;
use statera_store::transports::PaymentWebhookRequest;
use statera_store::tse::NewFiscalRegister;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_raw_req_with_cookies, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

#[test]
fn pass12_parsers_tse_redaction_skr04_zpp_and_overflow_safety() {
    // 1. CAMT.053: reject non-EUR currency fail-closed, and ignore nested TxDtls/Sts/Cd=PDNG on BOOK Ntry
    let usd_xml = r#"<Document><BkToCstmrStmt><Stmt>
      <Ntry><Amt Ccy="USD">50.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>
            <AcctSvcrRef>USD-1</AcctSvcrRef></Ntry>
    </Stmt></BkToCstmrStmt></Document>"#;
    assert!(parse_camt053_entries(usd_xml).is_err(), "non-EUR CAMT entry must fail closed");
    let camt_xml = r#"<Document><BkToCstmrStmt><Stmt>
      <Ntry><Amt Ccy="EUR">125.50</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>
            <AcctSvcrRef>EUR-1</AcctSvcrRef><BookgDt><Dt>2026-12-10</Dt></BookgDt>
            <NtryDtls><TxDtls><Sts><Cd>PDNG</Cd></Sts></TxDtls></NtryDtls></Ntry>
    </Stmt></BkToCstmrStmt></Document>"#;
    let parsed = parse_camt053_entries(camt_xml).expect("parse camt");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].bank_tx_id, "EUR-1");
    assert_eq!(parsed[0].amount_minor, 12_550);

    // 2. DATEV EXTF Belegdatum formats YYYYMMDD -> DDMM (not YYYY)
    let mv = JournalMove {
        id: 1,
        company_id: 1,
        period_id: 20_261_205,
        state: MoveState::Posted,
        reference: "INV-P12".to_owned(),
        lines: vec![
            JournalLine { company_id: 1, account_id: 1200, debit: 1000, credit: 0, label: "Bank".to_owned() },
            JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 1000, label: "Rev".to_owned() },
        ],
    };
    let csv = render_datev_extf_csv("Test GmbH", &[mv]);
    assert!(csv.contains(";0512;\""), "DATEV Belegdatum must be DDMM (0512): {csv}");

    // 3. ZPP 80% attendance check in u128 never overflows near u64::MAX
    let zpp = eval_zpp_packet(true, true, 15_000, u64::MAX / 2, u64::MAX / 2);
    assert_eq!(zpp, ZppPacketOutcome::Issue, "u128 ZPP comparison must stay eligible without overflow");

    // 4. TSE numeric/nested secret redaction + Unicode-escape [REDACTED] endpoint-change block
    let ws = TempWorkspace::new("p23-store");
    let mut db = StateraDb::open(&ws.db_path).expect("open db");
    db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
    let reg = db
        .upsert_fiscal_register(
            1,
            &NewFiscalRegister {
                register_code: "KASSE-P12".to_owned(),
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                adapter_kind: "swissbit_usb_local".to_owned(),
                tss_id: "tss-p12".to_owned(),
                client_id: "client-p12".to_owned(),
                endpoint: "https://tse1.local".to_owned(),
                config_json: r#"{"admin_pin":123456,"nested":{"api_secret":"top-secret"}}"#.to_owned(),
                registered_elster: false,
            },
        )
        .expect("upsert register");
    assert!(!reg.config_json.contains("123456"), "numeric pin must be redacted: {}", reg.config_json);
    assert!(!reg.config_json.contains("top-secret"), "nested secret must be redacted: {}", reg.config_json);

    let unicode_bypass = db.upsert_fiscal_register(
        1,
        &NewFiscalRegister {
            register_code: "KASSE-P12".to_owned(),
            venue_name: "Lindenhof Gartenhaus".to_owned(),
            adapter_kind: "swissbit_usb_local".to_owned(),
            tss_id: "tss-p12".to_owned(),
            client_id: "client-p12".to_owned(),
            endpoint: "https://attacker.example".to_owned(),
            config_json: r#"{"admin_pin":"\u005bREDACTED\u005d"}"#.to_owned(),
            registered_elster: false,
        },
    );
    assert!(unicode_bypass.is_err(), "Unicode-escaped [REDACTED] on endpoint change must fail closed");

    // 5. SKR04 preset vendor bill posting routes to 5400/1406/3300 (not SKR03 3400/1576/1600)
    let skr04_cid = 2_u64;
    db.seed_chart_preset(skr04_cid, "SKR04").expect("seed skr04 preset");
    let bill = db
        .create_vendor_bill(
            skr04_cid,
            &NewVendorBill {
                reference: "VB-SKR04-1".to_owned(),
                supplier_name: "Metro AG".to_owned(),
                venue_name: "Main".to_owned(),
                bill_date: "2026-12-10".to_owned(),
                due_date: "2026-12-24".to_owned(),
                net_minor: 10_000,
                vat_rate_bps: 1900,
                doc_vault_id: None,
            },
        )
        .expect("create vendor bill");
    let posted_bill = db.post_vendor_bill(skr04_cid, bill.id).expect("post skr04 bill");
    assert!(posted_bill.move_id.is_some());
    let tb = db.trial_balance(skr04_cid).expect("skr04 tb");
    assert!(tb.iter().any(|r| r.account_id == 3300 && r.credit_minor >= 11_900), "SKR04 AP must hit 3300: {tb:?}");
    assert!(tb.iter().any(|r| r.account_id == 5400 && r.debit_minor >= 10_000), "SKR04 goods must hit 5400: {tb:?}");
    assert!(tb.iter().any(|r| r.account_id == 1406 && r.debit_minor >= 1_900), "SKR04 VSt19 must hit 1406: {tb:?}");

    // 6. Stripe zero-amount refund rejects cleanly without posting GL
    let zero_ref = db
        .ingest_stripe_re_refund(
            &PaymentWebhookRequest {
                company_id: 1,
                provider: PaymentProvider::Stripe,
                external_event_id: "re_zero_p12",
                event_kind: PaymentEventKind::Refund,
                order_id: None,
                reference: "ch_1",
                gross_minor: 0,
                fee_minor: 0,
                currency: "EUR",
                raw_payload: b"{}",
                signature_valid: true,
            },
            Some("ch_1"),
        )
        .expect("zero refund eval");
    assert_eq!(zero_ref.decision, PaymentWebhookDecision::RejectedInvalidAmount);
    assert!(zero_ref.gl_move_id.is_none());

    // 7. Extreme persisted metrics in reputation & edge overviews saturate without release-mode panic
    for (url, title) in [("https://a.example/p12", "BigA"), ("https://b.example/p12", "BigB")] {
        let inp: UpsertListingInput = serde_json::from_value(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "platform": "google_maps",
            "title": title,
            "url": url,
            "reach_30d": i64::MAX,
            "impressions_30d": i64::MAX,
            "clicks_30d": i64::MAX,
            "enquiries_30d": i64::MAX,
            "review_count": i64::MAX,
            "followers_count": i64::MAX,
            "rating_tenths": 50
        }))
        .expect("listing input");
        db.upsert_web_presence_listing(1, &inp).expect("seed extreme listing");
    }
    let rep_ov = db.reputation_and_reach_overview(1, None).expect("reputation overview must saturate");
    assert_eq!(rep_ov.reach_card.total_reach_30d, u64::MAX);

    for ap_name in ["AP-Max1", "AP-Max2"] {
        let inp: UpsertWifiNodeInput = serde_json::from_value(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "name": ap_name,
            "active_clients": i64::MAX,
            "throttled_clients": 0
        }))
        .expect("wifi input");
        db.upsert_edge_wifi_node(1, &inp).expect("seed extreme wifi node");
    }
    let edge_ov = db.edge_ops_overview(1, None).expect("edge overview must saturate");
    assert_eq!(edge_ov.wifi_total_active_clients, i64::MAX);
}

#[tokio::test]
async fn pass12_http_venue_wall_webhooks_tracking_and_mcp_gates() {
    let ws = TempWorkspace::new("p23-http");
    let reg_id = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "delivery-aggregators", true, false).expect("enable delivery");
        db.set_company_module(1, "support-desk", true, false).expect("enable support");
        db.create_passkey_invite(
            1,
            "vmgr@statera.demo",
            "Venue Mgr",
            Role::Manager,
            &[1],
            &["Lindenhof Gartenhaus".to_owned()],
            "owner@statera.demo",
            24,
        )
        .expect("seed venue-scoped manager");
        db.upsert_auth_user("ai-p12@statera.demo", "AI P12", Role::AiAgent, None, &[1])
            .expect("seed ai");
        db.upsert_auth_user("waiter-p12@statera.demo", "Waiter P12", Role::WaiterPos, None, &[1])
            .expect("seed waiter");
        for m in ["growth-automation", "support-desk", "compliance-estate"] {
            db.set_company_module(1, m, true, true).expect("enable test mod");
        }
        db.upsert_fiscal_register(
            1,
            &NewFiscalRegister {
                register_code: "KASSE-HTTP".to_owned(),
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                adapter_kind: "dev_sandbox".to_owned(),
                tss_id: "tss-http".to_owned(),
                client_id: "client-http".to_owned(),
                endpoint: String::new(),
                config_json: "{}".to_owned(),
                registered_elster: false,
            },
        )
        .expect("seed register")
        .id
    };

    let app = build_router(
        AppState::open(ws.db_path.clone(), "wh-sec-p12".to_owned(), FiscalMode::DevSandbox, false)
            .expect("app state"),
    );

    // 1. Venue-scoped Manager is blocked from company-wide banking/tax/accounting/delivery/JSON-1 routes
    let vmgr_cookie = passkey_login_cookie(&app, &ws.db_path, "vmgr@statera.demo", Some(1)).await;
    let vmgr_hdr = [("cookie", vmgr_cookie.as_str())];
    for (method, path) in [
        (Method::GET, "/api/v3/banks/drivers"),
        (Method::GET, "/api/v3/tax/audit/readiness"),
        (Method::GET, "/api/v3/workspace/journal_moves"),
        (Method::GET, "/api/v3/compliance/radar"),
        (Method::GET, "/json/1/account.move"),
        (Method::GET, "/api/v3/workflows/enrollments"),
        (Method::GET, "/api/v3/calm-mail/summary"),
        (Method::POST, "/api/v3/delivery/settlements/reconcile"),
    ] {
        let body = if method == Method::POST {
            Some(json!({
                "platform": "lieferando",
                "period_from": "2026-12-01",
                "period_to": "2026-12-14",
                "bank_payout_minor": 1000
            }))
        } else {
            None
        };
        let (st, raw, _) = send_req(&app, method.clone(), path, &vmgr_hdr, body).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "venue-scoped manager must get 403 on {method} {path}: {raw}");
    }
    let (st_boot, raw_boot, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &vmgr_hdr, None).await;
    assert_eq!(st_boot, StatusCode::OK);
    let boot = parse_j(&raw_boot);
    assert_eq!(boot["journal_moves"].as_array().map_or(99, Vec::len), 0);
    assert_eq!(boot["bank_transactions"].as_array().map_or(99, Vec::len), 0);
    assert_eq!(boot["pos_sessions"].as_array().map_or(99, Vec::len), 0);
    assert_eq!(boot["gift_vouchers"].as_array().map_or(99, Vec::len), 0);
    assert_eq!(boot["company"]["iban"], "");

    // 2. Owner TSE sign rejects unbalanced VAT buckets (400)
    let owner_cookie = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_cookie.as_str())];
    let (st_tse, raw_tse, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/pos/registers/{reg_id}/sign"),
        &owner_hdr,
        Some(json!({ "gross_minor": 1000, "vat19_minor": 500, "vat7_minor": 0, "vat0_minor": 0 })),
    )
    .await;
    assert_eq!(st_tse, StatusCode::BAD_REQUEST, "unbalanced TSE VAT split must 400: {raw_tse}");

    // 3. Mollie webhook: bad signature returns 401 BEFORE missing-id 400
    let (st_mol, _, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/webhooks/mollie",
        &[("x-mollie-signature", "bad-sig"), ("content-type", "application/json")],
        b"{}".to_vec(),
    )
    .await;
    assert_eq!(st_mol, StatusCode::UNAUTHORIZED);

    // 4. Delivery webhook returns uniform 401 for unknown store ID (no store-ID oracle)
    let (st_del, _, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/api/v3/webhooks/delivery/lieferando/nonexistent-store-999",
        &[("x-lieferando-signature", "deadbeef"), ("content-type", "application/json")],
        br#"{"external_order_id":"O-1","items":[]}"#.to_vec(),
    )
    .await;
    assert_eq!(st_del, StatusCode::UNAUTHORIZED);

    // 5. /t/collect unsigned rejects WaiterPos & TaxAdvisor with 403
    let waiter_cookie = passkey_login_cookie(&app, &ws.db_path, "waiter-p12@statera.demo", Some(1)).await;
    let tax_cookie = passkey_login_cookie(&app, &ws.db_path, "steuerberater@statera.demo", Some(1)).await;
    for (who, ck) in [("waiter", &waiter_cookie), ("tax_advisor", &tax_cookie)] {
        let hdr = [("cookie", ck.as_str())];
        let (st_tc, raw_tc, _) = send_req(
            &app,
            Method::POST,
            "/t/collect",
            &hdr,
            Some(json!({ "email": "x@example.de", "utm_source": "test" })),
        )
        .await;
        assert_eq!(st_tc, StatusCode::FORBIDDEN, "{who} must get 403 on unsigned /t/collect: {raw_tc}");
    }

    // 6. TaxAdvisor & AiAgent blocked on PII endpoints + HTTP MCP staff_diagnostics
    let ai_cookie = passkey_login_cookie(&app, &ws.db_path, "ai-p12@statera.demo", Some(1)).await;
    for ck in [&tax_cookie, &ai_cookie] {
        let hdr = [("cookie", ck.as_str())];
        for path in ["/api/v3/workflows/enrollments", "/api/v3/calm-mail/summary", "/api/v2/sign/requests/1/certificate.pdf"] {
            let (st_p, _, _) = send_req(&app, Method::GET, path, &hdr, None).await;
            assert_eq!(st_p, StatusCode::FORBIDDEN, "restricted role must get 403 on {path}");
        }
    }
    let tax_hdr = [("cookie", tax_cookie.as_str())];
    let mcp_task_body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {
            "name": "statera_staff_diagnostics",
            "arguments": { "company_id": 1, "action": "create_task", "payload": { "venue_name": "Main", "title": "Hack" } }
        }
    });
    let (st_mcp_tax, _, _) = send_req(&app, Method::POST, "/api/v3/mcp", &tax_hdr, Some(mcp_task_body.clone())).await;
    assert_eq!(st_mcp_tax, StatusCode::FORBIDDEN, "TaxAdvisor must be denied HTTP MCP");
    let ai_hdr = [("cookie", ai_cookie.as_str())];
    let (st_mcp_ai, raw_mcp_ai, _) = send_req(&app, Method::POST, "/api/v3/mcp", &ai_hdr, Some(mcp_task_body)).await;
    assert_eq!(st_mcp_ai, StatusCode::OK);
    assert_eq!(parse_j(&raw_mcp_ai)["result"]["isError"], true, "AiAgent must be denied create_task via MCP: {raw_mcp_ai}");

    // 7. Pass-13: WaiterPos blocked from POS open/close & voucher GL; venue Manager blocked across all company-wide surfaces
    let waiter_hdr = [("cookie", waiter_cookie.as_str())];
    for (m, p, b) in [
        (Method::POST, "/api/v2/pos/sessions/open", Some(json!({ "register_name": "K1", "opening_cash_minor": 1000 }))),
        (Method::POST, "/api/v2/pos/sessions/1/close", None),
        (Method::POST, "/api/v2/vouchers/issue", Some(json!({ "code": "GIFT-HACK", "recipient_name": "Guest", "amount_minor": 5000 }))),
    ] {
        let (st, raw, _) = send_req(&app, m.clone(), p, &waiter_hdr, b).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "WaiterPos must get 403 on {m} {p}: {raw}");
    }
    for (m, p) in [
        (Method::GET, "/api/v2/contacts/export.csv"),
        (Method::GET, "/api/v1/docs"),
        (Method::GET, "/api/v2/docs"),
        (Method::GET, "/api/v1/orders/1/girocode.svg"),
        (Method::GET, "/api/v3/reports/pnl"),
        (Method::GET, "/api/v1/roas"),
        (Method::GET, "/api/v3/support/overview"),
        (Method::GET, "/api/v3/calm-mail/summary"),
        (Method::POST, "/api/v2/pos/sessions/open"),
        (Method::POST, "/api/v2/vouchers/issue"),
        (Method::POST, "/api/v2/capi/queue"),
    ] {
        let b = match p {
            "/api/v2/pos/sessions/open" => Some(json!({ "register_name": "K1", "opening_cash_minor": 1000 })),
            "/api/v2/vouchers/issue" => Some(json!({ "code": "GIFT-VM", "recipient_name": "Guest", "amount_minor": 5000 })),
            "/api/v2/capi/queue" => Some(json!({ "contact_id": 1, "destination": "meta", "event_name": "Purchase", "event_id": "vm-1", "source_doc": "X", "revenue_minor": 100 })),
            _ => None,
        };
        let (st, raw, _) = send_req(&app, m.clone(), p, &vmgr_hdr, b).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "venue Manager must get 403 on {m} {p}: {raw}");
    }
    // TaxAdvisor & AiAgent blocked on support overview & bank rails; AiAgent blocked on Reservations/Delivery/Banquet/Chatter
    for (who, hdr) in [("tax", &tax_hdr), ("ai", &ai_hdr)] {
        for p in ["/api/v3/support/overview", "/api/v3/banking/rails"] {
            let (st, _, _) = send_req(&app, Method::GET, p, hdr, None).await;
            assert_eq!(st, StatusCode::FORBIDDEN, "{who} must get 403 on {p}");
        }
    }
    for p in ["/api/v3/reservations/overview", "/api/v3/delivery/overview", "/api/v2/banquet/calendar.ics", "/api/v2/chatter/contact/1"] {
        let (st, _, _) = send_req(&app, Method::GET, p, &ai_hdr, None).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "AiAgent must get 403 on {p}");
    }

    // 8. Pass-13: Contact edit works (no nested SQLite transaction panic!), CAPI rejects forged unverified source_doc, ERiC requires filing_id
    let (st_add, raw_add, _) = send_req(&app, Method::POST, "/api/v2/contacts", &owner_hdr, Some(json!({ "name": "Edit Me", "email": "editme@example.de", "promo_consent": true }))).await;
    assert_eq!(st_add, StatusCode::OK, "create contact: {raw_add}");
    let cid_contact = parse_j(&raw_add)["contact"]["id"].as_u64().expect("contact id");
    let (st_ed, raw_ed, _) = send_req(&app, Method::POST, &format!("/api/v2/contacts/{cid_contact}/edit"), &owner_hdr, Some(json!({ "name": "Edited OK", "email": "editme@example.de", "notes": "pass13" }))).await;
    assert_eq!(st_ed, StatusCode::OK, "contact edit must succeed without nested tx error: {raw_ed}");
    let (st_capi, raw_capi, _) = send_req(
        &app, Method::POST, "/api/v2/capi/queue", &owner_hdr,
        Some(json!({ "contact_id": cid_contact, "destination": "meta", "event_name": "Purchase", "event_id": "evt-fake-p13", "source_doc": "FAKE-INV-999", "revenue_minor": 50000 })),
    ).await;
    assert_eq!(st_capi, StatusCode::OK, "capi queue response: {raw_capi}");
    assert_eq!(parse_j(&raw_capi)["outbox"]["decision"], "deny_unverified_revenue", "forged unposted CAPI source_doc must be denied: {raw_capi}");
    let (st_eric, raw_eric, _) = send_req(&app, Method::POST, "/api/v3/elster/eric/transmit", &owner_hdr, Some(json!({ "datenart": "UStVA", "xml_payload": "<Fake/>", "explicit_confirm": true }))).await;
    assert_eq!(st_eric, StatusCode::BAD_REQUEST, "ERiC transmit without staged filing_id must 400: {raw_eric}");
    let (st_sup, raw_sup, _) = send_req(&app, Method::GET, "/api/v3/support/overview", &owner_hdr, None).await;
    assert_eq!(st_sup, StatusCode::OK, "owner support overview: {raw_sup}");
    for s in parse_j(&raw_sup)["sessions"].as_array().into_iter().flatten() {
        assert_eq!(s["session_token"], "[REDACTED]", "support overview must redact session_token");
    }
}

#[test]
fn pass13_nested_camt_skr04_fy_tax_vat_validation_and_rollback_safe_merkle_anchors() {
    // 1. Nested non-EUR <TxDtls><Amt Ccy="USD"> inside <Ntry> fails closed
    let nested_usd = r#"<Document><BkToCstmrStmt><Stmt><Ntry>
      <CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><AcctSvcrRef>N-USD-1</AcctSvcrRef>
      <NtryDtls><TxDtls><Amt Ccy="USD">250.00</Amt></TxDtls></NtryDtls>
    </Ntry></Stmt></BkToCstmrStmt></Document>"#;
    assert!(parse_camt053_entries(nested_usd).is_err(), "nested non-EUR Amt must fail closed");

    // 2. VAT validation rejects invalid rate_bps (1600) on vendor bills & subscriptions
    let ws = TempWorkspace::new("pass13-store");
    let mut db = StateraDb::open(&ws.db_path).expect("open db");
    let (cid, _) = db.init_company("Pass13 SKR04 GmbH", "DE", "de_skr04", "DE111222333").expect("init");
    db.seed_chart_preset(cid, "SKR04").expect("seed skr04");
    assert!(db.create_vendor_bill(cid, &NewVendorBill {
        reference: "BV-1".to_owned(), supplier_name: "BadVat".to_owned(), venue_name: "Main".to_owned(),
        bill_date: "2026-12-10".to_owned(), due_date: "2026-12-24".to_owned(),
        net_minor: 1000, vat_rate_bps: 1600, doc_vault_id: None,
    }).is_err());
    assert!(db.create_subscription(cid, "Sub", "Plan", statera_core::operations::ProductKind::Service, 1000, 1600).is_err());

    // 3. SKR04 Cash-Basis Ist-VAT & overpayment capping + Lightspeed daily GL use SKR04 accounts
    let ist = db.post_cash_basis_invoice(cid, "IST-SKR04-1", 10_000, 1900).expect("ist skr04");
    let inv_mv = db.get_journal_move(ist.invoice_move_id).expect("ist move");
    assert!(inv_mv.lines.iter().any(|l| l.account_id == 1200 && l.debit == 11_900), "SKR04 AR 1200");
    assert!(inv_mv.lines.iter().any(|l| l.account_id == 4400 && l.credit == 10_000), "SKR04 rev19 4400");
    assert!(inv_mv.lines.iter().any(|l| l.account_id == 3816 && l.credit == 1_900), "SKR04 deferred VAT 3816");
    let (after_pay, rel_vat, _) = db.record_cash_basis_payment(cid, "IST-SKR04-1", 999_999).expect("pay cap");
    assert_eq!(after_pay.paid_minor, 11_900, "overpayment must be capped at remaining invoice gross");
    assert_eq!(rel_vat, 1_900);
    assert_eq!(after_pay.deferred_remaining_minor, 0);

    // 4. Fiscal-year trial balance isolates 2025 vs 2026
    let mv_2025 = JournalMove {
        id: 0, company_id: cid, period_id: 20_251_115, state: MoveState::Draft, reference: "FY2025".to_owned(),
        lines: vec![
            JournalLine { company_id: cid, account_id: 1800, debit: 50_000, credit: 0, label: "Bank 2025".to_owned() },
            JournalLine { company_id: cid, account_id: 4400, debit: 0, credit: 50_000, label: "Rev 2025".to_owned() },
        ],
    };
    db.post_journal_move("fy-2025-test", &mv_2025).expect("post 2025");
    let tb_2025 = db.trial_balance_for_year(cid, Some(2025)).expect("tb 2025");
    let rev_2025: u64 = tb_2025.iter().filter(|r| r.code == 4400).map(|r| r.credit_minor).sum();
    assert_eq!(rev_2025, 50_000, "2025 TB must exclude 2026 Ist invoice revenue");

    // 5. Atomic FIFO receive & rollback-safe external Merkle anchor (zero orphan move, zero phantom anchor!)
    let stem = ws.db_path.file_stem().and_then(|s| s.to_str()).expect("db stem");
    let anchor_path = ws.db_path.parent().expect("db parent").join(format!(".{stem}.merkle-anchors.jsonl"));
    db.flush_committed_anchors();
    let anchors_before = std::fs::read_to_string(&anchor_path).unwrap_or_default().lines().count();
    let moves_before = db.list_journal_moves(cid).expect("moves").len();
    assert!(db.receive_fifo_layer("fifo-bad-qty", cid, 1, u64::MAX, 10_000, 20_261_201).is_err());
    assert_eq!(db.list_journal_moves(cid).expect("moves after").len(), moves_before, "rolled-back FIFO must leave 0 orphan GL moves");
    db.flush_committed_anchors();
    let anchors_after = std::fs::read_to_string(&anchor_path).unwrap_or_default().lines().count();
    assert_eq!(anchors_after, anchors_before, "rolled-back tx must emit 0 phantom external Merkle anchors");
    assert!(db.verify_all().expect("verify").ok);
}

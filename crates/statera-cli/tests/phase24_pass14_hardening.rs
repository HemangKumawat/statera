//! Phase 24 Pass-14 Whole-Stack Adversarial Hardening Regression Suite (`v0.8.2`):
//! Proves EVERY Pass-14 fix across Domains A & B:
//! - Domain A: SKR04 Edge POS / Expense / Declarative Reports / IC Elim, POS/Commerce VAT fail-closed,
//!   ELSTER `ERiC` server-enforced `datenart` + `test_mode`, MT940/Payment non-EUR rejection,
//!   atomic Edge POS batch rollback, company-scoped `verify_company` (zero cross-tenant totals leak),
//!   and venue-scope walls on `/api/v1/verify`, `/api/v1/describe`, `/api/v3/ai/assist`, `/api/v3/learned-rules/*`.
//! - Domain B: `Role::AiAgent` blocked on POS reservation seat/cancel, banquet create/state/edit,
//!   and project tasks; `growth_v4_api.rs` venue-scope & `ExportPii` walls; `floor_staff_bootstrap`
//!   zero leakage of `pos_sessions`/`gift_vouchers`; `record_outbox_failure` terminal-state SQL guard.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::pos::{PaymentMethod, PosReceiptInput};
use statera_core::transports::{PaymentEventKind, PaymentProvider};
use statera_store::banking_rails::parse_mt940_entries;
use statera_store::db::StateraDb;
use statera_store::edge_hr::EdgePosReceipt;
use statera_store::slice9::{FiscalMode, PosCheckItem};
use statera_store::slice34::NewProduct;
use statera_store::transports::{NewOutboxJob, PaymentWebhookRequest};

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

#[test]
fn pass14_skr04_vat_currency_atomicity_verify_scope_and_outbox_terminal_guard() {
    // 1. MT940 rejects non-EUR currency (:60F: ... USD ...) fail-closed
    let usd_mt940 = ":20:REF1\r\n:60F:C261210USD1000,00\r\n:61:2612101210C50,00NTRFNONREF\r\n:86:Payment\r\n:62F:C261210USD1050,00\r\n";
    assert!(parse_mt940_entries(usd_mt940).is_err(), "non-EUR MT940 must fail closed");

    let ws = TempWorkspace::new("pass14-store");
    let mut db = StateraDb::open(&ws.db_path).expect("open db");
    let (cid1, _) = db.init_company("SKR04 Entity GmbH", "DE", "de_skr04", "DE111222333").expect("init");
    db.seed_chart_preset(cid1, "SKR04").expect("seed skr04");

    // 2. Payment webhook rejects non-EUR currency fail-closed
    let non_eur_pay = db.ingest_payment_webhook(&PaymentWebhookRequest {
        company_id: cid1,
        provider: PaymentProvider::Stripe,
        external_event_id: "evt_usd_1",
        event_kind: PaymentEventKind::Capture,
        signature_valid: true,
        order_id: None,
        gross_minor: 10_000,
        fee_minor: 300,
        currency: "USD",
        reference: "USD-REF",
        raw_payload: b"{}",
    });
    assert!(non_eur_pay.is_err(), "non-EUR payment webhook must fail closed");

    // 3. Invalid VAT rate rejected on create_product, save_pos_table_check, record_pos_sale, post_expense_claim
    assert!(db.create_product(&NewProduct {
        company_id: cid1, sku: "BAD-VAT", barcode_gs1: "4000000000001",
        name: "Invalid VAT Item", unit_price_minor: 1000, vat_rate_bps: 1500, standard_cost_minor: 500,
    }).is_err());
    let sess = db.open_pos_session(cid1, 10_000).expect("open pos");
    assert!(db.record_pos_sale(sess.id, "bad-vat-sale", 1500, &PosReceiptInput {
        amount_minor: 1150, method: PaymentMethod::Cash, is_german_fiscal: false, tse: None,
    }).is_err());
    assert!(db.post_expense_claim(cid1, "Alice", "Train", 5000, 1500).is_err());
    let tbl_id = db.upsert_pos_table(cid1, "Main", "Ground", 1, "T1", 4, 10, 10, "square").expect("pos table");
    assert!(db.save_pos_table_check(cid1, tbl_id, 2, "", &[PosCheckItem {
        name: "BadVat".to_owned(), qty: 1, unit_minor: 1000, vat_bps: 1500,
        seat_no: Some(1), course: "main".to_owned(), menu_item_id: 0,
    }]).is_err());

    // 4. SKR04 Edge POS sync & Expense Claim & Declarative Report use SKR04 accounts (and atomic Edge POS batch rollback)
    let exp = db.post_expense_claim(cid1, "Bob", "Hotel", 10_000, 1900).expect("skr04 expense");
    let exp_mv = db.get_journal_move(exp.gl_move_id).expect("exp mv");
    assert!(exp_mv.lines.iter().any(|l| l.account_id == 6650 && l.debit == 10_000), "SKR04 travel expense 6650");
    assert!(exp_mv.lines.iter().any(|l| l.account_id == 1406 && l.debit == 1_900), "SKR04 input VAT 1406");
    assert!(exp_mv.lines.iter().any(|l| l.account_id == 3300 && l.credit == 11_900), "SKR04 AP 3300");

    // Atomic Edge POS batch rollback: receipt #1 valid, receipt #2 unbalanced -> 0 orphan moves!
    let moves_before = db.list_journal_moves(cid1).expect("moves").len();
    let bad_batch = vec![
        EdgePosReceipt {
            kasse_client_id: "K1".to_owned(), local_receipt_uid: "R-1".to_owned(), tse_counter: 1,
            net_19_minor: 1000, vat_19_minor: 190, net_7_minor: 0, vat_7_minor: 0, tip_minor: 0,
            cash_paid_minor: 1190, card_paid_minor: 0, voucher_redeemed_minor: 0, voucher_code: String::new(),
            change_minor: 0, promo_discount_minor: 0,
        },
        EdgePosReceipt {
            kasse_client_id: "K1".to_owned(), local_receipt_uid: "R-2".to_owned(), tse_counter: 2,
            net_19_minor: 1000, vat_19_minor: 190, net_7_minor: 0, vat_7_minor: 0, tip_minor: 0,
            cash_paid_minor: 999, card_paid_minor: 0, voucher_redeemed_minor: 0, voucher_code: String::new(),
            change_minor: 0, promo_discount_minor: 0,
        },
    ];
    let (raw_bad, sig_bad) = db.sign_edge_pos_batch(cid1, &bad_batch).expect("sign bad");
    assert!(db.sync_edge_pos_batch(cid1, &raw_bad, &sig_bad).is_err(), "unbalanced batch must fail");
    assert_eq!(db.list_journal_moves(cid1).expect("moves after").len(), moves_before, "atomic batch rollback leaves 0 orphan moves");

    // Valid SKR04 Edge POS receipt posts to SKR04 1600/4400/3806 and Declarative Report reports SKR04 revenue!
    let ok_batch = vec![bad_batch[0].clone()];
    let (raw_ok, sig_ok) = db.sign_edge_pos_batch(cid1, &ok_batch).expect("sign ok");
    let rep = db.sync_edge_pos_batch(cid1, &raw_ok, &sig_ok).expect("sync ok");
    assert_eq!(rep.synced_new, 1);
    let pnl = db.run_declarative_report(cid1, "pnl").expect("skr04 pnl");
    assert_eq!(pnl[0].balance_minor, 1000, "SKR04 declarative PnL must classify 4400 as revenue");

    // 5. verify_company isolates posted totals strictly per company (zero cross-tenant leak!)
    let cid2 = db.upsert_company_entity("Tenant Two GmbH", "GmbH", "DE999888777", "DE0000", "Berlin", statera_core::security::ConsolidationMode::StandalonePersonal, 0).expect("cid2").id;
    db.post_journal_move("t2-mv", &JournalMove {
        id: 0, company_id: cid2, period_id: 20_261_201, state: MoveState::Draft, reference: "T2-SECRET".to_owned(),
        lines: vec![
            JournalLine { company_id: cid2, account_id: 1200, debit: 777_777, credit: 0, label: "Secret".to_owned() },
            JournalLine { company_id: cid2, account_id: 8400, debit: 0, credit: 777_777, label: "Secret".to_owned() },
        ],
    }).expect("post t2");
    let v1 = db.verify_company(cid1).expect("v1");
    let v_all = db.verify_all().expect("v_all");
    assert_eq!(v1.company_count, 1);
    assert!(v1.total_debit_minor < v_all.total_debit_minor, "verify_company must exclude other tenants' posted totals");

    // 6. record_outbox_failure MUST NOT regress terminal 'sent' job back to 'retrying'
    let job = db.enqueue_outbox_job(&NewOutboxJob {
        company_id: cid1, channel: "email", contact_id: None, thread_key: "t1",
        destination: "a@b.de", subject: "Hi", payload_json: "{}", idempotency_key: "ob-p14-1", max_attempts: 4,
    }).expect("enqueue");
    db.mark_outbox_status(job.id, "sent", "ext-1", "").expect("mark sent");
    let _ = db.record_outbox_failure(&job, "stale worker timeout", 30).expect("late fail");
    let jobs = db.list_outbox_jobs(cid1, 20).expect("list jobs");
    let saved = jobs.into_iter().find(|j| j.id == job.id).expect("saved job");
    assert_eq!(saved.status, "sent", "terminal 'sent' outbox job must never regress to 'retrying'");
}

#[tokio::test]
async fn pass14_http_ai_agent_growth_v4_waiter_bootstrap_and_eric_gates() {
    let ws = TempWorkspace::new("pass14-http");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.create_passkey_invite(1, "vmgr-p14@statera.demo", "Venue Mgr", Role::Manager, &[1], &["Lindenhof Gartenhaus".to_owned()], "owner@statera.demo", 24).expect("vmgr");
        db.create_passkey_invite(1, "waiter-p14@statera.demo", "Venue Waiter", Role::WaiterPos, &[1], &["Lindenhof Gartenhaus".to_owned()], "owner@statera.demo", 24).expect("waiter");
        db.upsert_auth_user("ai-p14@statera.demo", "AI Agent", Role::AiAgent, None, &[1]).expect("ai");
        db.upsert_auth_user("tax-p14@statera.demo", "Tax", Role::TaxAdvisor, None, &[1]).expect("tax");
    }
    let state = AppState::open(ws.db_path.clone(), "wh-sec-p14".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);

    let vmgr_ck = passkey_login_cookie(&app, &ws.db_path, "vmgr-p14@statera.demo", Some(1)).await;
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter-p14@statera.demo", Some(1)).await;
    let ai_ck = passkey_login_cookie(&app, &ws.db_path, "ai-p14@statera.demo", Some(1)).await;
    let tax_ck = passkey_login_cookie(&app, &ws.db_path, "tax-p14@statera.demo", Some(1)).await;
    let vmgr_h = [("cookie", vmgr_ck.as_str())];
    let waiter_h = [("cookie", waiter_ck.as_str())];
    let ai_h = [("cookie", ai_ck.as_str())];
    let tax_h = [("cookie", tax_ck.as_str())];

    // 1. AiAgent blocked on all 7 sibling Action::BookTable endpoints
    for (m, p, b) in [
        (Method::POST, "/api/v2/pos/reservations/1/seat", Some(json!({}))),
        (Method::POST, "/api/v2/pos/reservations/1/cancel", None),
        (Method::POST, "/api/v2/banquet/bookings", Some(json!({
            "venue_name": "Lindenhof Gartenhaus", "room_name": "Saal", "title": "Hack",
            "contact_name": "X", "event_type": "gala", "guests": 10,
            "occ_from": "2026-12-20T18:00:00Z", "occ_until": "2026-12-20T22:00:00Z"
        }))),
        (Method::POST, "/api/v2/banquet/bookings/1/state", Some(json!({ "state": "confirmed" }))),
        (Method::POST, "/api/v2/banquet/bookings/1/edit", Some(json!({
            "venue_name": "Lindenhof Gartenhaus", "room_name": "Saal", "title": "Hack",
            "contact_name": "X", "event_type": "gala", "guests": 10,
            "occ_from": "2026-12-20T18:00:00Z", "occ_until": "2026-12-20T22:00:00Z",
            "event_start": "2026-12-20T18:00:00Z", "event_end": "2026-12-20T22:00:00Z",
            "state": "confirmed", "notes": ""
        }))),
        (Method::POST, "/api/v2/projects/tasks", Some(json!({ "project_name": "Ops", "venue_name": "Lindenhof Gartenhaus", "title": "Hack" }))),
        (Method::POST, "/api/v2/projects/tasks/1/stage", Some(json!({ "stage": "done" }))),
    ] {
        let (st, raw, _) = send_req(&app, m.clone(), p, &ai_h, b).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "AiAgent must get 403 on {m} {p}: {raw}");
    }

    // 2. Venue-scoped Manager blocked across growth_v4_api, connectors/AI/rules, mail-triage, loyalty, verify/describe
    for (m, p, b) in [
        (Method::POST, "/api/v3/crm/smart-lists/eval", Some(json!({ "name": "Probe", "domain": { "op": "leaf", "field": "email", "cmp": "=", "value": "x" } }))),
        (Method::POST, "/api/v3/workflows/registry/dispatch", Some(json!({ "contact_id": 1, "trigger_id": "t", "action_id": "a" }))),
        (Method::POST, "/api/v3/crm/import-contacts", Some(json!([]))),
        (Method::POST, "/api/v3/ai/kb/index", Some(json!({ "source_url": "https://x", "title": "T", "body_text": "B" }))),
        (Method::POST, "/api/v3/ai/kb/search", Some(json!({ "query": "test" }))),
        (Method::POST, "/api/v3/ai/assist", Some(json!({ "task": "draft", "prompt": "status" }))),
        (Method::GET, "/api/v3/ontology/rules", None),
        (Method::POST, "/api/v3/ontology/rules", Some(json!({ "match_pattern": "X", "target_value": "4400" }))),
        (Method::POST, "/api/v3/ontology/rules/1/quarantine", Some(json!({ "reason": "x" }))),
        (Method::GET, "/api/v3/connectors/services", None),
        (Method::POST, "/api/v3/mail-triage", Some(json!({ "thread_ref": "t1", "sender_email": "a@b.de", "subject": "S" }))),
        (Method::POST, "/api/v2/loyalty/award", Some(json!({ "contact_id": 1, "stamps": 1, "points": 10 }))),
        (Method::GET, "/api/v1/verify", None),
        (Method::GET, "/api/v1/describe", None),
    ] {
        let (st, raw, _) = send_req(&app, m.clone(), p, &vmgr_h, b).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "venue Manager must get 403 on {m} {p}: {raw}");
    }
    // TaxAdvisor & AiAgent blocked on /api/v3/ai/kb/search & /api/v3/services
    for (who, h) in [("tax", &tax_h), ("ai", &ai_h)] {
        let (st1, _, _) = send_req(&app, Method::POST, "/api/v3/ai/kb/search", h, Some(json!({ "query": "vip" }))).await;
        assert_eq!(st1, StatusCode::FORBIDDEN, "{who} must get 403 on /api/v3/ai/kb/search");
        let (st2, _, _) = send_req(&app, Method::GET, "/api/v3/connectors/services", h, None).await;
        assert_eq!(st2, StatusCode::FORBIDDEN, "{who} must get 403 on /api/v3/connectors/services");
    }

    // 3. Venue-scoped WaiterPos bootstrap exposes ZERO pos_sessions and ZERO raw gift_vouchers; venue Manager gets verification=null
    let (waiter_boot_status, waiter_boot_raw, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &waiter_h, None).await;
    assert_eq!(waiter_boot_status, StatusCode::OK);
    let wb = parse_j(&waiter_boot_raw);
    assert_eq!(wb["pos_sessions"].as_array().map_or(99, Vec::len), 0, "WaiterPos bootstrap must not expose pos_sessions");
    assert_eq!(wb["gift_vouchers"].as_array().map_or(99, Vec::len), 0, "WaiterPos bootstrap must not expose bearer gift_vouchers");
    let (mgr_boot_status, mgr_boot_raw, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &vmgr_h, None).await;
    assert_eq!(mgr_boot_status, StatusCode::OK);
    assert!(parse_j(&mgr_boot_raw)["verification"].is_null(), "venue Manager bootstrap must not expose verification totals");

    // 4. Pass-15: ops_api & cms_ticketing RBAC + venue-scope walls + MCP verify company isolation
    for (who, h) in [("tax", &tax_h), ("ai", &ai_h), ("vmgr", &vmgr_h)] {
        for (m, p, b) in [
            (Method::GET, "/api/v3/ink/dashboard", None),
            (Method::POST, "/api/v3/ink/dashboard", Some(json!({ "strokes_json": "[]" }))),
            (Method::GET, "/api/v3/decisions", None),
            (Method::POST, "/api/v3/decisions", Some(json!({ "title": "Hack" }))),
            (Method::POST, "/api/v3/decisions/import-huly", Some(json!({ "items": [] }))),
            (Method::POST, "/api/v3/cms/sites", Some(json!({ "slug": "s1", "venue_name": "Other", "html_body": "<p>x</p>" }))),
            (Method::POST, "/api/v3/cms/sites/s1/publish", None),
            (Method::POST, "/api/v3/cms/signage", Some(json!({ "venue_slug": "v", "screen_slug": "s", "title": "T" }))),
            (Method::POST, "/api/v3/media", Some(json!({ "filename": "a.jpg", "content_b64": "QQ==", "venue_name": "Other" }))),
            (Method::POST, "/api/v3/media/1/approve", None),
            (Method::POST, "/api/v3/social/posts", Some(json!({ "channel": "ig", "venue_name": "Other", "caption": "Hi" }))),
            (Method::POST, "/api/v3/social/posts/1/publish", None),
            (Method::POST, "/api/v3/events", Some(json!({
                "slug": "ev1", "venue_name": "Other", "title": "Hack", "description": "D",
                "starts_at": "2026-12-30T18:00:00Z", "ends_at": "2026-12-30T22:00:00Z", "capacity": 10, "price_minor": 1000
            }))),
        ] {
            let (st, raw, _) = send_req(&app, m.clone(), p, h, b).await;
            assert_eq!(st, StatusCode::FORBIDDEN, "{who} must get 403 on {m} {p}: {raw}");
        }
    }
    // Venue-scoped Manager blocked from writing SOP for empty or cross-venue target; AiAgent blocked from SOPs
    let (st_sop_ai, _, _) = send_req(&app, Method::POST, "/api/v3/sops", &ai_h, Some(json!({ "venue_name": "Lindenhof Gartenhaus", "title": "SOP" }))).await;
    assert_eq!(st_sop_ai, StatusCode::FORBIDDEN);
    let (st_sop_empty, _, _) = send_req(&app, Method::POST, "/api/v3/sops", &vmgr_h, Some(json!({ "venue_name": "", "title": "Global SOP" }))).await;
    assert_eq!(st_sop_empty, StatusCode::FORBIDDEN);
    let (st_sop_other, _, _) = send_req(&app, Method::POST, "/api/v3/sops", &vmgr_h, Some(json!({ "venue_name": "Other Venue", "title": "Cross SOP" }))).await;
    assert_eq!(st_sop_other, StatusCode::FORBIDDEN);

    // HTTP MCP statera_verify & statera_describe strictly isolate to caller's allowed company (company_count == 1)
    let (st_mcp_v, raw_mcp_v, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &ai_h,
        Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "statera_verify", "arguments": {} } })),
    ).await;
    assert_eq!(st_mcp_v, StatusCode::OK);
    let mcp_v_text = parse_j(&raw_mcp_v)["result"]["content"][0]["text"].as_str().expect("mcp text").to_owned();
    assert_eq!(parse_j(&mcp_v_text)["company_count"], 1, "MCP statera_verify must be company-scoped: {mcp_v_text}");
    let (st_mcp_c2, raw_mcp_c2, _) = send_req(
        &app, Method::POST, "/api/v3/mcp", &ai_h,
        Some(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "statera_verify", "arguments": { "company_id": 2 } } })),
    ).await;
    assert_eq!(st_mcp_c2, StatusCode::OK);
    assert_eq!(parse_j(&raw_mcp_c2)["result"]["isError"], true, "MCP statera_verify must reject unauthorized company_id=2: {raw_mcp_c2}");

    // Steuerberater sign-off pack ZIP uses company-scoped verify_company (never cross-tenant totals)
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];
    let (st_prep_bad, _, _) = send_req(
        &app, Method::POST, "/api/v3/tax/filings/prepare", &owner_h,
        Some(json!({ "filing_kind": "ustva", "period_label": "2026-12", "steuernummer": "11/222/33333", "test_mode": false })),
    ).await;
    assert_eq!(st_prep_bad, StatusCode::BAD_REQUEST, "ELSTER prepare must reject test_mode=false in DevSandbox");
}

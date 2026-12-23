//! Phase 31 Whole-Stack Adversarial Regression Suite (`v0.12.0`):
//! Locks all Pass 30 audit findings permanently:
//! 1. `Role::AiAgent` + `"readonly"` bearer token resolves to `"ai_agent"`, denies `pos.session`,
//!    and redacts `account.move`, `sale.order`, `bank.transaction`, and `doc.file` on `/json/2/`.
//! 2. `GET /api/v2/events` strips `summary` (no IBAN or NGO/ZPP participant PII leakage).
//! 3. PEPPOL BIS 3.0 enforces `BR-IC-02` (`K`), `BR-AE-02` (`AE`), and `§ 19 UStG` Kleinunternehmer guards.
//! 4. Shared `Pfand` / `Mehrweg` classification (`vat_bps = 0`, `pfand_liability`) across POS & Delivery.
//! 5. HGB § 290/§ 311 `entity_consolidation_links` authoritative in `controlled_company_ids` & TB.
//! 6. ISO 20022 `camt.053` `<BookgDt><DtTm>` converts UTC instants to `Europe/Berlin` local date.
//! 7. MCP `resources/list` + `resources/read` symmetry for `AiAgent` and disabled `meeting-crm`.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::hospitality::DiningMode;
use statera_core::security::ConsolidationMode;
use statera_store::db::StateraDb;
use statera_store::enterprise_acct::peppol_reports::{
    PeppolInvoiceInput, build_peppol_bis3_ubl, validate_peppol_bis3_rules,
};
use statera_store::german::parse_camt053_entries;
use statera_store::slice8::NewMenuItem;
use statera_store::slice9::FiscalMode;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

#[test]
fn pass31_peppol_hgb_consolidation_and_camt_berlin_date() {
    // 1. PEPPOL BIS 3.0 BR-IC-02 / BR-AE-02 / Kleinunternehmer contradiction
    let bad_ku = PeppolInvoiceInput {
        invoice_id: "RE-P31-1".to_owned(),
        issue_date: "2026-07-01".to_owned(),
        due_date: "2026-07-15".to_owned(),
        buyer_reference: "LEIT-01".to_owned(),
        seller_name: "Test GmbH".to_owned(),
        seller_endpoint_id: "9930:DE123456789".to_owned(),
        seller_vat_id: "DE123456789".to_owned(),
        seller_country: "DE".to_owned(),
        seller_tax_number: "12/345/67890".to_owned(),
        seller_legal_id: "HRB 1001".to_owned(),
        seller_id: "S-1".to_owned(),
        is_kleinunternehmer: true,
        exemption_reason: String::new(),
        buyer_name: "Buyer SAS".to_owned(),
        buyer_endpoint_id: "0002:123456789".to_owned(),
        buyer_country: "FR".to_owned(),
        line_description: "Consulting".to_owned(),
        net_minor: 10_000,
        vat_rate_bps: 1900,
    };
    assert!(build_peppol_bis3_ubl(&bad_ku).is_err(), "KU with positive VAT must fail");

    let mut good_0 = bad_ku;
    good_0.is_kleinunternehmer = false;
    good_0.vat_rate_bps = 0;
    let xml_e = build_peppol_bis3_ubl(&good_0).expect("valid 0% xml");
    assert!(validate_peppol_bis3_rules(&xml_e).is_ok());

    let xml_k_no_buyer_vat = xml_e.replace("<cbc:ID>E</cbc:ID>", "<cbc:ID>K</cbc:ID>");
    let errs_k = validate_peppol_bis3_rules(&xml_k_no_buyer_vat).expect_err("BR-IC-02 must reject K without BT-48");
    assert!(errs_k.iter().any(|e| e.contains("BR-IC-02")), "expected BR-IC-02: {errs_k:?}");

    let xml_ae_no_buyer_id = xml_e.replace("<cbc:ID>E</cbc:ID>", "<cbc:ID>AE</cbc:ID>");
    let errs_ae = validate_peppol_bis3_rules(&xml_ae_no_buyer_id).expect_err("BR-AE-02 must reject AE without BT-48/BT-47");
    assert!(errs_ae.iter().any(|e| e.contains("BR-AE-02")), "expected BR-AE-02: {errs_ae:?}");

    // 2. HGB § 290/§ 311 consolidation links authoritative in controlled_company_ids()
    let mut db = StateraDb::open_in_memory().expect("mem db");
    let (c1, _) = db.init_company("Parent AG", "DE", "de_skr03", "DE100000001").expect("c1");
    let c2 = db.upsert_company_entity("Beherrscht GmbH", "GmbH", "DE100000002", "", "Berlin", ConsolidationMode::ControlledFull, 4_000).expect("c2").id;
    let c3 = db.upsert_company_entity("Associate GmbH", "GmbH", "DE100000003", "", "Berlin", ConsolidationMode::ControlledFull, 10_000).expect("c3").id;
    db.upsert_consolidation_link(c1, c2, 4_000, true).expect("control agreement");
    db.upsert_consolidation_link(c1, c3, 2_900, false).expect("29% associate");
    let controlled = db.controlled_company_ids().expect("controlled ids");
    assert!(controlled.contains(&c1), "parent included");
    assert!(controlled.contains(&c2), "Beherrschungsvertrag (40% + ctrl) must be included: {controlled:?}");
    assert!(!controlled.contains(&c3), "§ 311 29% associate must be excluded: {controlled:?}");

    // 3. Pfand / Mehrweg menu item gets 0% VAT
    let pfand_item = db.add_menu_item(c1, &NewMenuItem {
        venue_name: "Main".to_owned(), category: "Getraenke".to_owned(), name: "Mehrwegbox Pfand".to_owned(),
        price_minor: 500, dining_mode: DiningMode::DineIn, allergens: String::new(),
    }).expect("add pfand");
    assert_eq!(pfand_item.vat_bps, 0, "Pfand/Mehrweg menu item must store 0% VAT");

    // 4. CAMT.053 <BookgDt><DtTm> converts UTC instant to Europe/Berlin date
    let camt = r#"<?xml version="1.0" encoding="UTF-8"?>
<Document><BkToCstmrStmt><Stmt><Ntry>
  <Amt Ccy="EUR">25.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts>
  <BookgDt><DtTm>2026-06-30T22:30:00Z</DtTm></BookgDt>
  <AcctSvcrRef>REF-BERLIN-01</AcctSvcrRef>
</Ntry></Stmt></BkToCstmrStmt></Document>"#;
    let entries = parse_camt053_entries(camt).expect("parse camt");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].booking_date, "2026-07-01", "22:30 UTC in CEST must book on 2026-07-01 Berlin");
}

#[tokio::test]
async fn pass31_ai_readonly_token_events_peppol_api_and_mcp_resources() {
    let ws = TempWorkspace::new("p31-regressions");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        db.upsert_auth_user("ai-p31@statera.demo", "Bounded AI P31", Role::AiAgent, None, &[1])
            .expect("seed ai");
        db.mint_bearer_token("ai-p31@statera.demo", "readonly", 1, "raw-ai-ro-tok-p31")
            .expect("mint readonly token for ai_agent");
        db.set_company_module(1, "ngo-courses-zpp", true, false).expect("enable ngo courses");
        db.set_company_module(1, "meeting-crm", false, false).expect("disable meeting-crm");
    }

    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p31".to_owned(), FiscalMode::DevSandbox, false).expect("state"),
    );
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];
    let ai_ro_h = [("authorization", "Bearer raw-ai-ro-tok-p31")];

    // 1. AiAgent + "readonly" token MUST be denied pos.session and redact /json/2/ rows
    let (st_pos, _, _) = send_req(&app, Method::POST, "/json/2/pos.session/search_read", &ai_ro_h, Some(json!({}))).await;
    assert_eq!(st_pos, StatusCode::FORBIDDEN, "AiAgent readonly token must be blocked on pos.session");

    let (st_mv, mv_raw, _) = send_req(&app, Method::POST, "/json/2/account.move/search_read", &ai_ro_h, Some(json!({}))).await;
    assert_eq!(st_mv, StatusCode::OK, "AiAgent readonly token may read redacted account.move: {mv_raw}");
    assert!(mv_raw.contains("[redacted]"), "account.move lines must be redacted for AiAgent readonly token: {mv_raw}");

    let (st_doc, doc_raw, _) = send_req(&app, Method::POST, "/json/2/doc.file/search_read", &ai_ro_h, Some(json!({}))).await;
    assert_eq!(st_doc, StatusCode::OK, "AiAgent readonly token may read redacted doc.file: {doc_raw}");
    assert!(!doc_raw.contains("canonical_rel_path\":\"vault/"), "doc.file paths must be redacted: {doc_raw}");

    // 2. GET /api/v2/events strips summary (zero IBAN / zero ZPP participant name leakage)
    let _ = send_req(&app, Method::POST, "/api/v3/ngo/zpp-packets", &owner_h, Some(json!({
        "course_id": 1, "participant_name": "Erika Mustermann SecretZPP", "insurer_name": "TK",
        "attendance_pct": 90, "amount_paid_cents": 15000, "zpp_course_id": "KU-ST-123456"
    }))).await;
    let (events_status, ev_raw, _) = send_req(&app, Method::GET, "/api/v2/events?since=0", &owner_h, None).await;
    assert_eq!(events_status, StatusCode::OK);
    assert!(!ev_raw.contains("Erika Mustermann SecretZPP"), "ZPP participant name leaked to /api/v2/events: {ev_raw}");
    assert!(!ev_raw.contains("\"summary\""), "summary field must be stripped from /api/v2/events: {ev_raw}");

    // 3. Non-KU entity calling PEPPOL BIS 3.0 with is_kleinunternehmer: true MUST get 422
    let (st_pep, pep_raw, _) = send_req(&app, Method::POST, "/api/v3/peppol/bis3", &owner_h, Some(json!({
        "invoice_id": "RE-SPOOF-KU", "issue_date": "2026-07-01", "due_date": "2026-07-15",
        "buyer_reference": "LEIT-1", "seller_name": "Lindenhof GmbH", "seller_endpoint_id": "9930:DE123456789",
        "seller_vat_id": "DE123456789", "seller_country": "DE", "is_kleinunternehmer": true,
        "buyer_name": "Buyer GmbH", "buyer_endpoint_id": "9930:DE987654321", "buyer_country": "DE",
        "line_description": "Catering", "net_minor": 10000, "vat_rate_bps": 0
    }))).await;
    assert_eq!(st_pep, StatusCode::UNPROCESSABLE_ENTITY, "non-KU spoofed is_kleinunternehmer must fail 422: {pep_raw}");

    // 4. MCP resources/list + resources/read symmetry for disabled meeting-crm & AiAgent
    let (_, res_list_o, _) = send_req(&app, Method::POST, "/api/v3/mcp", &owner_h, Some(json!({
        "jsonrpc": "2.0", "id": 1, "method": "resources/list"
    }))).await;
    assert!(!res_list_o.contains("statera://skills/meeting-crm"), "disabled meeting-crm must not appear in resources/list");
    let (_, res_read_m, _) = send_req(&app, Method::POST, "/api/v3/mcp", &owner_h, Some(json!({
        "jsonrpc": "2.0", "id": 2, "method": "resources/read", "params": { "uri": "statera://skills/meeting-crm" }
    }))).await;
    assert_eq!(parse_j(&res_read_m)["result"]["isError"], json!(true), "disabled meeting-crm resource read must fail closed");

    let ai_ck = passkey_login_cookie(&app, &ws.db_path, "ai-p31@statera.demo", Some(1)).await;
    let ai_h = [("cookie", ai_ck.as_str())];
    let (_, res_read_n, _) = send_req(&app, Method::POST, "/api/v3/mcp", &ai_h, Some(json!({
        "jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": { "uri": "statera://notes" }
    }))).await;
    assert_eq!(parse_j(&res_read_n)["result"]["isError"], json!(true), "AiAgent must be denied statera://notes resource read");

    // 5. Pass 32 A4-P1-1: AiAgent denied GET /api/v3/ui/surfaces/* & MCP statera_adaptive_surface(get),
    //    and bootstrap clears order_lines[] (A4-P2-1)
    let (st_surf, _, _) = send_req(&app, Method::GET, "/api/v3/ui/surfaces/overview", &ai_h, None).await;
    assert_eq!(st_surf, StatusCode::FORBIDDEN, "AiAgent must not read /api/v3/ui/surfaces/{{route}}");
    let (_, mcp_surf_get, _) = send_req(&app, Method::POST, "/api/v3/mcp", &ai_h, Some(json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": { "name": "statera_adaptive_surface", "arguments": { "action": "get", "route": "overview" } }
    }))).await;
    assert_eq!(parse_j(&mcp_surf_get)["result"]["isError"], json!(true), "AiAgent must be denied statera_adaptive_surface(get)");
    let (st_boot, boot_raw, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &ai_h, None).await;
    assert_eq!(st_boot, StatusCode::OK);
    let boot_j = parse_j(&boot_raw);
    assert_eq!(boot_j["order_lines"], json!([]), "bootstrap must clear order_lines for AiAgent");
    if let Some(mvs) = boot_j["journal_moves"].as_array() {
        for mv in mvs {
            let r = mv["reference"].as_str().unwrap_or("");
            assert!(r.starts_with("MOVE-"), "bootstrap journal_moves.reference must be redacted for AiAgent: {r}");
        }
    }

    // 6. Pass 33 A4-P1-1 & A4-P1-2: journal_moves.reference redacted on /api/v3/workspace/journal_moves & /json/2/
    //    AND unlinked readonly bearer token blocked from pos.session + redacted on account.move & bank.transaction
    let (st_wm, wm_raw, _) = send_req(&app, Method::GET, "/api/v3/workspace/journal_moves", &ai_h, None).await;
    assert_eq!(st_wm, StatusCode::OK);
    assert!(!wm_raw.contains("VOUCHER-"), "workspace/journal_moves leaked voucher ref to AiAgent: {wm_raw}");

    StateraDb::open(&ws.db_path)
        .expect("open db")
        .mint_bearer_token("unlinked-ro@local", "readonly", 1, "raw-unlinked-ro-p33")
        .expect("mint unlinked readonly");
    let unlinked_h = [("authorization", "Bearer raw-unlinked-ro-p33")];
    let (orphan_pos_code, _, _) = send_req(&app, Method::POST, "/json/2/pos.session/search_read", &unlinked_h, Some(json!({}))).await;
    assert_eq!(orphan_pos_code, StatusCode::FORBIDDEN, "unlinked readonly token must be blocked on pos.session");
    let (orphan_move_code, orphan_move_body, _) = send_req(&app, Method::POST, "/json/2/account.move/search_read", &unlinked_h, Some(json!({}))).await;
    assert_eq!(orphan_move_code, StatusCode::OK);
    assert!(orphan_move_body.contains("MOVE-") && orphan_move_body.contains("[redacted]"), "unlinked readonly token must see redacted moves: {orphan_move_body}");

    // 7. Pass 33 A3-P1-2/3/4: MCP statera_staff_diagnostics create_task requires venue-edge-ops,
    //    case-insensitive system_key allowlist blocks TSE_FISCAL when hospitality-pos disabled
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.set_company_module(1, "team-hr-de", true, false).expect("enable hr");
        db.set_company_module(1, "venue-edge-ops", false, false).expect("disable edge");
        db.set_company_module(1, "hospitality-pos", false, false).expect("disable pos");
    }
    let (_, mcp_task, _) = send_req(&app, Method::POST, "/api/v3/mcp", &owner_h, Some(json!({
        "jsonrpc": "2.0", "id": 10, "method": "tools/call",
        "params": { "name": "statera_staff_diagnostics", "arguments": { "action": "create_task", "payload": { "venue_name": "Main", "zone_name": "Hall", "task_kind": "cleaning", "title": "Sweep", "assigned_role": "cleaner" } } }
    }))).await;
    assert_eq!(parse_j(&mcp_task)["result"]["isError"], json!(true), "create_task must fail when venue-edge-ops is disabled");
    let (_, mcp_outage, _) = send_req(&app, Method::POST, "/api/v3/mcp", &owner_h, Some(json!({
        "jsonrpc": "2.0", "id": 11, "method": "tools/call",
        "params": { "name": "statera_staff_diagnostics", "arguments": { "action": "report_outage", "payload": { "system_key": "TSE_FISCAL", "venue_name": "Main", "severity": "degraded", "summary": "test" } } }
    }))).await;
    assert_eq!(parse_j(&mcp_outage)["result"]["isError"], json!(true), "uppercased TSE_FISCAL must fail when hospitality-pos is disabled");

    // 8. Pass 34 A4-P1-1 & A4-P1-2: bank_transactions.matched_ref redacted & TaxAdvisor/Betriebspruefer denied /api/v3/ui/surfaces
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.upsert_auth_user("tax-p34@statera.demo", "Tax P34", Role::TaxAdvisor, None, &[1]).expect("tax user");
        db.mint_bearer_token("tax-p34@statera.demo", "readonly", 1, "raw-tax-ro-p34").expect("tax ro");
    }
    let tax_ro_h = [("authorization", "Bearer raw-tax-ro-p34")];
    let (tax_surf_get_code, _, _) = send_req(&app, Method::GET, "/api/v3/ui/surfaces/overview", &tax_ro_h, None).await;
    assert_eq!(tax_surf_get_code, StatusCode::FORBIDDEN, "TaxAdvisor readonly token must be denied GET /api/v3/ui/surfaces/*");
    let (tax_surf_put_code, _, _) = send_req(&app, Method::PUT, "/api/v3/ui/surfaces/overview", &tax_ro_h, Some(json!({"scope":"user","surface":{}}))).await;
    assert_eq!(tax_surf_put_code, StatusCode::FORBIDDEN, "TaxAdvisor readonly token must be denied PUT /api/v3/ui/surfaces/*");
    let (bank_tx_code, bank_tx_body, _) = send_req(&app, Method::POST, "/json/2/bank.transaction/search_read", &unlinked_h, Some(json!({}))).await;
    assert_eq!(bank_tx_code, StatusCode::OK);
    assert!(!bank_tx_body.contains("VOUCHER-"), "matched_ref must not leak VOUCHER-* codes to readonly/AiAgent: {bank_tx_body}");
}

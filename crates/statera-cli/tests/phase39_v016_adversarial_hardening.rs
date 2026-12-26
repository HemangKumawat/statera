//! Phase 39 (`v0.16.0`): Adversarial Security Hardening (`SEC-01`..`SEC-06`), CIDR Proxy & Docker
//! Bridge Localhost Passkey, Bank/Booking CSV Importers, NGO DIN 5008 PDFs & SKR42 GL Wiring,
//! Mahnung Monotonicity/GL, `UStVA` `KZ41`/`KZ43`, HGB Mixed-Chart Guard, POS Equal-Split Checkout,
//! Hero Core Revenue KPI, OpenUI/PWA Profile Isolation, Plugin Store & MCP Regression Suite.

mod common;

use std::io::Write as _;
use std::net::{IpAddr, SocketAddr};

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::cli::container_cli::resolve_or_create_container_webhook_secret;
use statera_cli::cli::plugin_store_url::{
    github_cartridges_registry_fallback, resolve_registry_entry_manifest_url,
};
use statera_cli::mcp::{default_agent_capability, dispatch_mcp_tool_call, handle_mcp_jsonrpc};
use statera_cli::v3_api::xlsx_api::validate_xlsx_zip_bounds;
use statera_cli::web::origin_security::{
    ip_matches_cidr_spec, is_loopback_or_private_bridge_ip, validate_plain_http_bind_policy,
};
use statera_cli::web::{AppState, build_router};
use statera_core::agent_manifest::HTTP_SURFACE_CATALOG;
use statera_core::banking::Role;
use statera_core::cartridge_registry::{
    parse_and_validate_cartridge_manifest, validate_unsigned_community_manifest,
};
use statera_core::hospitality::DiningMode;
use statera_core::idempotency::InvoiceLine;
use statera_core::security::ConsolidationMode;
use statera_core::sentiment::analyze_review_sentiment;
use statera_store::db::{StateraDb, StoreError};
use statera_store::delivery_store::DeliveryUpsertChannelReq;
use statera_store::german::{DeInvoiceSpec, render_elster_ustva_xml};
use statera_store::ngo_store::{
    CreateCourseInput, CreateGrantInput, IssueZppPacketInput, RecordDonationInput,
    RecordStipendInput, SpendGrantInput,
};
use statera_store::slice8::NewMenuItem;
use statera_store::slice9::{FiscalMode, NewBanquetBooking, PosCheckItem};
use statera_store::slice10::NewOrderLine;

use common::{
    TempWorkspace, passkey_login_cookie, send_raw_req_with_cookies, send_req, send_req_with_peer,
};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw }))
}

#[tokio::test]
async fn phase39_security_hardening_cidr_docker_vault_and_importers() {
    let ws = TempWorkspace::new("phase39_sec");
    let webhook_secret_plain = "whsec_live_phase39_never_plaintext_998877";
    let totp_secret_hex_owned = "aabbccdd".repeat(5);
    let totp_secret_hex = totp_secret_hex_owned.as_str();
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "support-desk", true, false).expect("enable support");
        db.set_company_module(1, "social-autopilot", true, false).expect("enable social");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1]).expect("owner");
        db.upsert_auth_user("host@statera.demo", "Host", Role::HostDesk, None, &[1]).expect("host");
        db.upsert_auth_user("tech@statera.demo", "Tech", Role::Technician, None, &[1]).expect("tech");
        db.upsert_auth_user("waiter@statera.demo", "Waiter", Role::WaiterPos, None, &[1]).expect("waiter");
        db.upsert_auth_user("kds@statera.demo", "KDS", Role::KitchenKds, None, &[1]).expect("kds");
        db.upsert_auth_user("tax@statera.demo", "Tax", Role::TaxAdvisor, None, &[1]).expect("tax");
        db.upsert_auth_user("ai@statera.demo", "AI", Role::AiAgent, None, &[1]).expect("ai");
        db.upsert_auth_user("totponly@statera.demo", "TotpOnly", Role::Owner, None, &[1]).expect("totponly");

        // SEC-01 fixtures: banquet event + support KB article
        db.create_banquet_booking(1, &NewBanquetBooking {
            venue_name: "North Hall".to_owned(), room_name: "Seesaal".to_owned(),
            title: "Secret Gala Alpha2026".to_owned(), contact_id: None, opportunity_id: None,
            contact_name: "Clara Lind".to_owned(), event_type: "Gala".to_owned(), guests: 90,
            occ_from: "2027-03-10T18:00".to_owned(), occ_until: "2027-03-10T23:00".to_owned(),
            event_start: String::new(), event_end: String::new(), state: "bestaetigt".to_owned(),
            option_expires_at: String::new(), notes: String::new(),
        }).expect("banquet");
        db.upsert_support_kb_doc(
            1, "kb://internal/router-reset", "Router Reset AlphaKB2026",
            "Restart main bridge switch and verify DHCP lease.", "network", "runbook", None, None,
        ).expect("kb");

        // SEC-05: delivery channel webhook_secret + user TOTP secret sealed in encrypted vault
        db.upsert_delivery_channel(1, &DeliveryUpsertChannelReq {
            platform: "wolt".to_owned(), display_name: "Wolt Main".to_owned(),
            venue_name: "North Hall".to_owned(), external_store_id: "store-99".to_owned(),
            webhook_secret: webhook_secret_plain.to_owned(), api_base_url: String::new(),
            enabled: true, auto_accept: false, default_prep_mins: 20,
            commission_bps: Some(1500), commission_tax_regime: None, menu_markup_bps: None,
        }).expect("delivery channel");
        db.set_user_totp_secret("totponly@statera.demo", totp_secret_hex).expect("totp set");
        let now_u64 = u64::try_from(chrono::Utc::now().timestamp().max(0)).unwrap_or(0);
        let code = statera_pqc::compute_totp_sha1(&hex::decode(totp_secret_hex).expect("hex"), now_u64);
        let tok = db.verify_totp_and_mint_stepup("totponly@statera.demo", &code, "export_test", "abc123").expect("totp verify");
        assert!(!tok.is_empty(), "vaulted TOTP secret must still verify live RFC 6238 step-up codes");
    }
    // Verify neither SQLite file nor WAL holds plaintext webhook_secret or TOTP secret hex
    let db_bytes = std::fs::read(&ws.db_path).expect("read db");
    let wal_bytes = std::fs::read(ws.db_path.with_extension("db-wal")).unwrap_or_default();
    let combined = format!("{}{}", String::from_utf8_lossy(&db_bytes), String::from_utf8_lossy(&wal_bytes));
    assert!(!combined.contains(webhook_secret_plain), "SEC-05: delivery webhook_secret must be vaulted");
    assert!(!combined.contains(totp_secret_hex), "SEC-05: user TOTP secret must be vaulted");

    // SEC-03: Streaming ZIP-bomb bound check rejects >16 MiB decompressed worksheet even if tiny compressed
    let mut zip_buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut zip_buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("xl/worksheets/sheet1.xml", opts).expect("start");
        let chunk = vec![b'A'; 1024 * 1024];
        for _ in 0..17 {
            zw.write_all(&chunk).expect("write bomb");
        }
        zw.finish().expect("finish zip");
    }
    let bomb_err = validate_xlsx_zip_bounds(&zip_buf.into_inner()).expect_err("17 MiB entry must fail");
    assert!(bomb_err.contains("16 MiB"), "unexpected SEC-03 err: {bomb_err}");

    // SEC-04: Verify no predictable statera-<tss> admin PIN + vault escrow & redaction for admin_pin/admin_puk
    let fp_src = include_str!("../src/v3_api/fiskaly_provision.rs");
    assert!(!fp_src.contains("format!(\"statera-{}\""), "SEC-04: predictable Fiskaly admin PIN must be gone");
    statera_store::vault_pq::save_connector_secret_pq(&ws.vault_dir, 1, "fiscal_reg:42", r#"{"admin_pin":"abcd1234","admin_puk":"puk987654"}"#).expect("save fiscal vault");
    let read_back = statera_store::vault_pq::try_read_connector_secret_pq(&ws.vault_dir, 1, "fiscal_reg:42").expect("read").expect("present");
    assert!(read_back.contains("puk987654"));
    let redacted = statera_store::vault_pq::redact_config_json_secrets(&read_back);
    assert!(!redacted.contains("abcd1234") && !redacted.contains("puk987654"), "admin_pin/admin_puk must redact");

    // SEC-06 + CIDR Proxy + Docker Bridge Localhost Passkey + Auto Webhook Secret
    assert!(validate_plain_http_bind_policy("0.0.0.0", FiscalMode::DeProd, false, false, false).is_err());
    assert!(validate_plain_http_bind_policy("127.0.0.1", FiscalMode::DeProd, false, false, false).is_ok());
    assert!(validate_plain_http_bind_policy("0.0.0.0", FiscalMode::DeProd, false, false, true).is_ok());
    assert!(validate_plain_http_bind_policy("0.0.0.0", FiscalMode::DeProd, false, true, false).is_ok());

    let ip_docker: IpAddr = "172.17.0.5".parse().expect("ip");
    let ip_lan: IpAddr = "192.168.1.5".parse().expect("ip");
    let ip_ula: IpAddr = "fd12::1".parse().expect("ip6");
    assert_eq!(ip_matches_cidr_spec(ip_docker, "172.16.0.0/12"), Ok(true));
    assert_eq!(ip_matches_cidr_spec(ip_lan, "172.16.0.0/12"), Ok(false));
    assert_eq!(ip_matches_cidr_spec(ip_ula, "fc00::/7"), Ok(true));
    assert!(ip_matches_cidr_spec(ip_docker, "not-an-ip/99").is_err());
    assert!(is_loopback_or_private_bridge_ip(ip_docker) && is_loopback_or_private_bridge_ip(ip_ula));

    let sec1 = resolve_or_create_container_webhook_secret(&ws.db_path, None).expect("gen secret");
    let sec2 = resolve_or_create_container_webhook_secret(&ws.db_path, None).expect("reuse secret");
    assert_eq!(sec1.len(), 64);
    assert_eq!(sec1, sec2, "persisted container webhook secret must be reused across boots");

    // Boot DeProd router to verify Docker bridge localhost Passkey + SEC-01 + SEC-02 + CSV importers
    let state = AppState::open(ws.db_path.clone(), sec1, FiscalMode::DeProd, false).expect("state");
    let app = build_router(state);

    let docker_peer = Some(SocketAddr::from(([172, 17, 0, 1], 49200)));
    let (pk_ok, pk_body, _) = send_req_with_peer(
        &app, Method::POST, "/api/v3/auth/passkey/login/options",
        &[("host", "localhost:8432"), ("origin", "http://localhost:8432")],
        Some(json!({ "email": "owner@statera.demo" })), docker_peer,
    ).await;
    assert_eq!(pk_ok, StatusCode::OK, "Docker bridge localhost Passkey must succeed in DeProd: {pk_body}");
    let (pk_bad, _, _) = send_req_with_peer(
        &app, Method::POST, "/api/v3/auth/passkey/login/options",
        &[("host", "evil.example"), ("origin", "http://evil.example")],
        Some(json!({ "email": "owner@statera.demo" })), docker_peer,
    ).await;
    assert_eq!(pk_bad, StatusCode::FORBIDDEN, "non-localhost plain HTTP must stay forbidden in DeProd");

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let host_ck = passkey_login_cookie(&app, &ws.db_path, "host@statera.demo", Some(1)).await;
    let tech_ck = passkey_login_cookie(&app, &ws.db_path, "tech@statera.demo", Some(1)).await;
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter@statera.demo", Some(1)).await;
    let kds_ck = passkey_login_cookie(&app, &ws.db_path, "kds@statera.demo", Some(1)).await;
    let tax_ck = passkey_login_cookie(&app, &ws.db_path, "tax@statera.demo", Some(1)).await;
    let ai_ck = passkey_login_cookie(&app, &ws.db_path, "ai@statera.demo", Some(1)).await;

    // SEC-01 assertions on /api/v3/search
    for (label, ck, expect_hit) in [
        ("owner", &owner_ck, true), ("host", &host_ck, true),
        ("ai", &ai_ck, false), ("tech", &tech_ck, false), ("waiter", &waiter_ck, false),
    ] {
        let (st, body, _) = send_req(&app, Method::GET, "/api/v3/search?q=Alpha2026", &[("cookie", ck.as_str())], None).await;
        assert_eq!(st, StatusCode::OK);
        let has_hit = body.contains("Secret Gala Alpha2026");
        assert_eq!(has_hit, expect_hit, "SEC-01 banquet search mismatch for {label}: {body}");
    }
    for (label, ck, expect_hit) in [
        ("owner", &owner_ck, true), ("tech", &tech_ck, true),
        ("waiter", &waiter_ck, false), ("kds", &kds_ck, false),
    ] {
        let (st, body, _) = send_req(&app, Method::GET, "/api/v3/search?q=AlphaKB2026", &[("cookie", ck.as_str())], None).await;
        assert_eq!(st, StatusCode::OK);
        let has_hit = body.contains("Router Reset AlphaKB2026");
        assert_eq!(has_hit, expect_hit, "SEC-01 support KB search mismatch for {label}: {body}");
    }

    // SEC-02 assertions on /api/v3/social-autopilot/media/{filename}
    let media_id = "0123456789abcdef0123456789abcdef.png";
    let (w_soc, _, _) = send_req(&app, Method::GET, &format!("/api/v3/social-autopilot/media/{media_id}"), &[("cookie", waiter_ck.as_str())], None).await;
    let (t_soc, _, _) = send_req(&app, Method::GET, &format!("/api/v3/social-autopilot/media/{media_id}"), &[("cookie", tax_ck.as_str())], None).await;
    let (o_soc, _, _) = send_req(&app, Method::GET, &format!("/api/v3/social-autopilot/media/{media_id}"), &[("cookie", owner_ck.as_str())], None).await;
    assert_eq!(w_soc, StatusCode::FORBIDDEN, "SEC-02: waiter must be denied social media");
    assert_eq!(t_soc, StatusCode::FORBIDDEN, "SEC-02: tax advisor must be denied social media");
    assert_eq!(o_soc, StatusCode::NOT_FOUND, "SEC-02: owner passes RBAC to file lookup");

    // Bank CSV Importer (German Sparkasse ';' + DD.MM.YYYY + '1.234,56' + idempotency)
    let owner_hdr = [("cookie", owner_ck.as_str()), ("host", "localhost:8432")];
    let sparkasse_csv = "Buchungstag;Beguenstigter;Verwendungszweck;Betrag\n18.12.2026;Gala Kunde GmbH;RE-2026-100;1.234,56\n19.12.2026;Bio Lieferant;Einkauf Gemuese;-89,50\n";
    let (b1_st, b1_body, _) = send_req(&app, Method::POST, "/api/v2/bank/import-csv", &owner_hdr, Some(json!({ "csv_text": sparkasse_csv }))).await;
    assert_eq!(b1_st, StatusCode::OK, "bank CSV failed: {b1_body}");
    assert_eq!(parse_j(&b1_body)["report"]["imported"], 2);
    let (b2_st, b2_body, _) = send_req(&app, Method::POST, "/api/v2/bank/import-csv", &owner_hdr, Some(json!({ "csv_text": sparkasse_csv }))).await;
    assert_eq!(b2_st, StatusCode::OK);
    assert_eq!(parse_j(&b2_body)["report"]["imported"], 0, "bank CSV re-import must be idempotent");

    // Booking CSV Importer + dedup
    let bookings_csv = "guest_name,date,time,party_size,email,phone,notes\nLena Sommer,2027-04-12,19:00,4,lena@example.de,+491701112233,Window\nMax Winter,2027-04-12,20:00,2,max@example.de,,Allergy\n";
    let (r1_st, r1_body, _) = send_req(&app, Method::POST, "/api/v3/reservations/import-csv", &owner_hdr, Some(json!({ "csv_text": bookings_csv }))).await;
    assert_eq!(r1_st, StatusCode::OK, "booking CSV failed: {r1_body}");
    assert_eq!(parse_j(&r1_body)["imported"], 2);
    let (r2_st, r2_body, _) = send_req(&app, Method::POST, "/api/v3/reservations/import-csv", &owner_hdr, Some(json!({ "csv_text": bookings_csv }))).await;
    assert_eq!(r2_st, StatusCode::OK);
    assert_eq!(parse_j(&r2_body)["skipped"], 2, "duplicate booking CSV rows must skip cleanly");
}

#[tokio::test]
async fn phase39_fiscal_mahnung_ustva_hgb_pos_split_and_hero_kpi() {
    let ws = TempWorkspace::new("phase39_fiscal");
    let order_id: u64;
    let table_id: u64;
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1]).expect("owner");
        // Disable growth-automation to prove Hero core_posted_revenue_minor works unconditionally!
        db.set_company_module(1, "growth-automation", false, false).expect("disable growth");

        let (ord, _) = db.create_multiline_order(
            1, "RE-2026-880", "B2B Kunde GmbH", "DE998877665",
            &[NewOrderLine { description: "Catering".to_owned(), qty: 1, unit_net_minor: 100_000, vat_rate_bps: 1900, discount_bps: 0 }],
        ).expect("order");
        db.set_sales_order_buyer_email(1, ord.id, "ap@b2b-kunde.example").expect("email");
        db.confirm_sales_order(ord.id).expect("confirm");
        db.invoice_sales_order(ord.id, 202_612).expect("invoice");
        order_id = ord.id;

        // Intra-EU B2B (KZ 41 -> 8125) and Third-Country Export (KZ 43 -> 8120)
        db.post_de_invoice("eu-b2b-1", 1, 202_612, &DeInvoiceSpec {
            invoice_number: "EU-2026-01".to_owned(), issue_date: "2026-12-10".to_owned(),
            seller_name: "Demo Gastro GmbH".to_owned(), seller_vat_id: "DE299112233".to_owned(),
            buyer_name: "Paris Bistro SARL".to_owned(), buyer_vat_id: "FR12345678901".to_owned(),
            buyer_reference: "EU-ORDER".to_owned(),
            lines: vec![InvoiceLine { description: "EU B2B Catering".to_owned(), net_minor: 50_000, rate_bps: 0 }],
        }).expect("eu b2b");
        db.post_de_invoice("export-us-1", 1, 202_612, &DeInvoiceSpec {
            invoice_number: "EX-2026-01".to_owned(), issue_date: "2026-12-11".to_owned(),
            seller_name: "Demo Gastro GmbH".to_owned(), seller_vat_id: "DE299112233".to_owned(),
            buyer_name: "Zurich Events AG".to_owned(), buyer_vat_id: "CH123456789".to_owned(),
            buyer_reference: "EXPORT-CH".to_owned(),
            lines: vec![InvoiceLine { description: "Export Goods".to_owned(), net_minor: 30_000, rate_bps: 0 }],
        }).expect("export");
        let ustva = db.compute_ustva(1, 202_612).expect("ustva");
        assert_eq!(ustva.kz41_eu_b2b_minor, 50_000);
        assert_eq!(ustva.kz43_export_minor, 30_000);
        let elster_xml = render_elster_ustva_xml("1121081508150", "Demo Gastro GmbH", &ustva, true);
        assert!(elster_xml.contains("<Kz41>500</Kz41>"), "missing Kz41: {elster_xml}");
        assert!(elster_xml.contains("<Kz43>300</Kz43>"), "missing Kz43: {elster_xml}");

        // HGB mixed-chart consolidation guard (SKR03 parent + SKR04 subsidiary -> Conflict on 1200)
        let co2 = db.upsert_company_entity(
            "Sub SKR04 GmbH", "GmbH", "DE299112299", "DE89370400440532013002", "Berlin",
            ConsolidationMode::ControlledFull, 10_000,
        ).expect("co2");
        db.seed_chart_preset(co2.id, "de_skr04").expect("seed skr04");
        let hgb_err = db.consolidated_trial_balance(&[1, co2.id]).expect_err("mixed chart must fail");
        assert!(matches!(hgb_err, StoreError::Conflict(ref m) if m.contains("1200")), "unexpected HGB err: {hgb_err:?}");

        // POS table with 6000c check for equal-split checkout test
        let item = db.add_menu_item(1, &NewMenuItem {
            venue_name: "North Hall".to_owned(), category: "Mains".to_owned(), name: "Pasta".to_owned(),
            price_minor: 3_000, dining_mode: DiningMode::DineIn, allergens: String::new(),
        }).expect("item");
        table_id = db.upsert_pos_table(1, "North Hall", "Main", 9, "Tisch 9", 4, 30, 30, "rect").expect("tbl");
        db.save_pos_table_check(1, table_id, 2, "", &[PosCheckItem {
            menu_item_id: item.id, name: item.name, qty: 2, unit_minor: 3_000, vat_bps: 1900, course: "Main".to_owned(), seat_no: None,
        }]).expect("save check");
    }

    let state = AppState::open(ws.db_path.clone(), "phase39-fiscal-secret-long-123456".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let hdr = [("cookie", owner_ck.as_str()), ("host", "localhost")];

    // Mahnung monotonicity + § 288 BGB B2B interest + GL move + attachment_doc_id
    let (jump_st, _, _) = send_req(&app, Method::POST, &format!("/api/v3/accounting/orders/{order_id}/mahnung"), &hdr, Some(json!({ "stage": 2 }))).await;
    assert_eq!(jump_st, StatusCode::CONFLICT, "jumping straight to Mahnung stage 2 must conflict");
    let (s1_st, _, _) = send_req(&app, Method::POST, &format!("/api/v3/accounting/orders/{order_id}/mahnung"), &hdr, Some(json!({ "stage": 1 }))).await;
    assert_eq!(s1_st, StatusCode::OK);
    let (s2_st, s2_body, _) = send_req(&app, Method::POST, &format!("/api/v3/accounting/orders/{order_id}/mahnung"), &hdr, Some(json!({ "stage": 2, "fee_minor": 500, "overdue_days": 30, "is_b2b": true }))).await;
    assert_eq!(s2_st, StatusCode::OK, "stage 2 failed: {s2_body}");
    let s2_j = parse_j(&s2_body);
    let interest = s2_j["result"]["mahnung"]["interest_minor"].as_u64().unwrap_or(0);
    assert!(interest > 900, "B2B § 288 interest (1027 bps on 119000c for 30d ~ 1004c) expected > 900, got {interest}");
    {
        let db = StateraDb::open(&ws.db_path).expect("reopen");
        let tb = db.trial_balance(1).expect("tb");
        assert!(tb.iter().any(|r| r.code == 2740 && r.credit_minor == 500 + interest), "Mahnung stage 2 must post GL move to 2740");
        let jobs = db.list_outbox_jobs(1, 20).expect("outbox");
        let m2_job = jobs.iter().find(|j| j.idempotency_key == format!("mahnung:{order_id}:stage:2")).expect("deterministic mahnung outbox job");
        assert!(m2_job.payload_json.contains("\"attachment_doc_id\""), "Mahnung outbox payload must include attachment_doc_id");
    }

    // POS Equal-Split Partial Checkout (÷2 on 6000c)
    let (p1_st, p1_body, _) = send_req(&app, Method::POST, &format!("/api/v2/pos/tables/{table_id}/checkout"), &hdr, Some(json!({
        "method": "card", "partial_amount_minor": 3000, "split_label": "Split 1/2"
    }))).await;
    assert_eq!(p1_st, StatusCode::OK, "partial 1/2 failed: {p1_body}");
    let p1 = parse_j(&p1_body);
    assert_eq!(p1["table_closed"], false);
    assert_eq!(p1["paid_minor"], 3000);
    assert_eq!(p1["remaining_minor"], 3000);
    assert_eq!(p1["receipt"]["amount_minor"], 3000);

    // P0-05 & P1-11: full checkout must reject paid_minor > 0; partial checkout rejects voucher_code
    let (dbl_st, _, _) = send_req(&app, Method::POST, &format!("/api/v2/pos/tables/{table_id}/checkout"), &hdr, Some(json!({
        "method": "card"
    }))).await;
    assert_eq!(dbl_st, StatusCode::BAD_REQUEST, "full checkout must reject table with partial paid_minor > 0");
    let (vch_st, _, _) = send_req(&app, Method::POST, &format!("/api/v2/pos/tables/{table_id}/checkout"), &hdr, Some(json!({
        "method": "card", "partial_amount_minor": 3000, "voucher_code": "GIFT-2026-100"
    }))).await;
    assert_eq!(vch_st, StatusCode::BAD_REQUEST, "partial split must reject voucher_code instead of dropping it");

    let (p2_st, p2_body, _) = send_req(&app, Method::POST, &format!("/api/v2/pos/tables/{table_id}/checkout"), &hdr, Some(json!({
        "method": "card", "partial_amount_minor": 3000, "split_label": "Split 2/2"
    }))).await;
    assert_eq!(p2_st, StatusCode::OK, "partial 2/2 failed: {p2_body}");
    let p2 = parse_j(&p2_body);
    assert_eq!(p2["table_closed"], true);
    assert_eq!(p2["check_closed"], true);
    assert_eq!(p2["remaining_minor"], 0);

    // Hero core_posted_revenue_minor in /api/v2/bootstrap works with growth-automation DISABLED
    let (bs_st, bs_body, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &hdr, None).await;
    assert_eq!(bs_st, StatusCode::OK);
    let bs = parse_j(&bs_body);
    let rev = bs["core_posted_revenue_minor"].as_u64().unwrap_or(0);
    assert!(rev >= 180_000, "Hero core_posted_revenue_minor must reflect posted ledger revenue without growth-automation, got {rev}");
}

#[tokio::test]
async fn phase39_ngo_pdfs_openui_isolation_plugins_mcp_and_docs() {
    let ws = TempWorkspace::new("phase39_ngo");
    let donation_id: u64;
    let zpp_id: u64;
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.init_company("Frieden Bildung e.V.", "DE", "ngo", "DE311000111").expect("init");
        db.apply_vertical_profile(1, "ngo-verein-de").expect("apply ngo profile");
        db.set_company_module(1, "omarchy-workflows", true, false).expect("enable wf");
        db.upsert_auth_user("board@verein.de", "Vorstand", Role::Owner, None, &[1]).expect("owner");

        let don = db.ngo_record_donation(1, &RecordDonationInput {
            donor_name: "Dr. Hannah Stern".to_owned(), donor_email: "hannah@stern.de".to_owned(),
            sphere: "ideell".to_owned(), amount_cents: 45_000,
            purpose: "Jugendbildung".to_owned(), paid_at: "2026-12-05".to_owned(),
        }).expect("donation");
        donation_id = don.id;

        let grant = db.ngo_create_grant(1, &CreateGrantInput {
            title: "Land Berlin Foerderung".to_owned(), funder: "Senat".to_owned(),
            sphere: "zweckbetrieb".to_owned(), restricted: true, budget_cents: 500_000,
            cofunding_cents: 0, deadline_date: "2027-06-30".to_owned(), prerequisites: String::new(),
        }).expect("grant");
        db.ngo_spend_grant(1, grant.id, &SpendGrantInput {
            spend_sphere: "zweckbetrieb".to_owned(), amount_cents: 12_000, description: "Kursmaterial".to_owned(),
        }).expect("spend grant");
        db.ngo_record_stipend(1, &RecordStipendInput {
            volunteer_name: "Lukas Meyer".to_owned(), kind: "ehrenamt_26a".to_owned(),
            tax_year: 2026, amount_cents: 30_000, note: "Vorstandsarbeit".to_owned(),
        }).expect("stipend");

        let course = db.ngo_create_course(1, &CreateCourseInput {
            title: "Atemkurs ZPP".to_owned(), track_level: "basis".to_owned(),
            zpp_course_id: "KU-ST-771122".to_owned(), zpp_certified: true,
            primary_teacher: "Anja Richter".to_owned(), fallback_teacher: String::new(),
            total_units: 8, fee_cents: 18_000, starts_at: "2026-10-01".to_owned(),
        }).expect("course");
        let zpp = db.ngo_issue_zpp_packet(1, &IssueZppPacketInput {
            course_id: course.id, participant_name: "Maria Blum".to_owned(),
            participant_dob: "1988-05-14".to_owned(), participant_address: "Hauptstr 1, Berlin".to_owned(),
            insurer_name: "Techniker Krankenkasse".to_owned(), paid_fee_cents: 18_000,
            paid_receipt_ref: "REC-2026-44".to_owned(), attended_units: 8, total_units: 8,
        }).expect("zpp");
        zpp_id = zpp.id;

        // Verify SKR42 GL wiring for spend_grant (5410) & Ehrenamt stipend (6040) + balanced ledger
        let tb = db.trial_balance(1).expect("tb");
        assert!(tb.iter().any(|r| r.code == 5410 && r.debit_minor == 12_000), "grant spend must post to SKR42 5410");
        assert!(tb.iter().any(|r| r.code == 6040 && r.debit_minor == 30_000), "ehrenamt stipend must post to SKR42 6040");
        assert!(db.verify_all().expect("verify").ok, "NGO ledger + audit chain must verify cleanly");

        // MCP: unsigned declarative community pack + workflow create + 12+ resources
        let cap = default_agent_capability(50_000, true);
        let comm_toml = "id = \"x-donor-notes\"\nname = \"Donor Notes\"\nring = 2\nprovides_model = \"x_donor_notes.entry\"\nfields = [\"title\", \"status\"]\n";
        let up_res = dispatch_mcp_tool_call(&mut db, &cap, "statera_modules", &json!({
            "action": "upload_toml", "manifest_toml": comm_toml, "allow_unsigned": true
        }));
        assert!(up_res.get("isError").is_none(), "MCP unsigned community pack must install: {up_res}");
        let wf_toml = "slug = \"ngo-thankyou\"\nname = \"NGO Thank You\"\nrequired_module = \"ngo-funds-grants\"\ntrigger = \"ngo.donation.recorded\"\n\n[[actions]]\nkind = \"notify_staff\"\nmessage = \"Recorded\"\n";
        let wf_res = dispatch_mcp_tool_call(&mut db, &cap, "statera_workflows", &json!({
            "action": "create", "toml_source": wf_toml
        }));
        assert!(wf_res.get("isError").is_none(), "MCP workflow create must succeed: {wf_res}");
        let res_list = handle_mcp_jsonrpc(&mut db, &cap, &json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }));
        let uris: Vec<&str> = res_list["result"]["resources"].as_array().expect("arr")
            .iter().filter_map(|r| r["uri"].as_str()).collect();
        assert!(uris.contains(&"statera://skills/accounting-tax") && uris.contains(&"statera://skills/hospitality-pos"));
    }

    let state = AppState::open(ws.db_path.clone(), "phase39-ngo-secret-long-12345678".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "board@verein.de", Some(1)).await;
    let hdr = [("cookie", owner_ck.as_str()), ("host", "localhost")];

    // NGO § 10b EStG & § 20 SGB V PDF endpoints
    let (d_st, d_pdf, _) = send_raw_req_with_cookies(&app, Method::GET, &format!("/api/v3/ngo/donations/{donation_id}/receipt.pdf"), &hdr, Vec::new()).await;
    assert_eq!(d_st, StatusCode::OK);
    assert!(d_pdf.starts_with(b"%PDF-") && d_pdf.len() > 4000, "§ 10b receipt must be valid PDF");
    let (z_st, z_pdf, _) = send_raw_req_with_cookies(&app, Method::GET, &format!("/api/v3/ngo/enrollments/{zpp_id}/zpp.pdf"), &hdr, Vec::new()).await;
    assert_eq!(z_st, StatusCode::OK);
    assert!(z_pdf.starts_with(b"%PDF-") && z_pdf.len() > 4000, "§ 20 ZPP cert must be valid PDF");

    // PWA Manifest & OpenUI Profile Isolation on NGO workspace
    let (man_st, man_body, _) = send_req(&app, Method::GET, "/manifest.webmanifest", &[], None).await;
    assert_eq!(man_st, StatusCode::OK);
    assert!(man_body.contains("Nonprofit Hub") && !man_body.contains("POS & Floor"), "NGO manifest must never show POS: {man_body}");
    for prompt in ["Help me set up this workspace", "How is my workspace doing today?", "Build a shift tip-pool splitter"] {
        let (ui_st, ui_body, _) = send_req(&app, Method::POST, "/api/v3/ai/generative-ui", &hdr, Some(json!({
            "prompt": prompt, "prefer_instant": true
        }))).await;
        assert_eq!(ui_st, StatusCode::OK);
        assert!(
            !ui_body.contains("Fiskaly") && !ui_body.contains("Tip-Pool") && !ui_body.contains("Kitchen Share") && !ui_body.contains("navigate:pos") && !ui_body.contains("\"pos\""),
            "NGO OpenUI leaked POS for '{prompt}': {ui_body}"
        );
    }

    // Plugin Store URL rewrite + GitHub cartridges/ fallback + OpenUI mini-app re-import + anti-shadowing
    let rewritten = resolve_registry_entry_manifest_url(
        "https://raw.githubusercontent.com/HemangKumawat/statera/main/cartridges/registry.toml",
        "https://registry.statera-os.org/cartridges/hotel-pms/manifest.toml",
    ).expect("rewrite");
    assert_eq!(rewritten, "https://raw.githubusercontent.com/HemangKumawat/statera/main/cartridges/hotel-pms/manifest.toml");
    assert_eq!(
        github_cartridges_registry_fallback("https://raw.githubusercontent.com/HemangKumawat/statera/main/registry.toml").as_deref(),
        Some("https://raw.githubusercontent.com/HemangKumawat/statera/main/cartridges/registry.toml")
    );
    let miniapp_toml = "kind = \"openui_miniapp\"\n[cartridge]\nslug = \"ngo-event-check\"\nname = \"NGO Event Check\"\n[openui]\ncode = \"root = Surface(\\\"Check\\\", \\\"Sub\\\", \\\"Tool\\\", [])\"\n";
    let parsed_mini = parse_and_validate_cartridge_manifest(miniapp_toml).expect("openui miniapp parse");
    assert!(validate_unsigned_community_manifest(miniapp_toml, &parsed_mini).is_ok());
    let evil_wasm = "id = \"x-bad\"\nname = \"Bad\"\nring = 2\nprovides_model = \"x_bad.item\"\n[nested]\nWASM = \"evil.wasm\"\n";
    let parsed_bad = parse_and_validate_cartridge_manifest(evil_wasm).expect("parse");
    assert!(validate_unsigned_community_manifest(evil_wasm, &parsed_bad).is_err(), "nested case-insensitive executable key must be blocked");

    // Word-boundary sentiment + route/doc consistency
    let froh = analyze_review_sentiment("Wir sind sehr froh ueber den Service!", 50, "hospitality");
    assert!(froh.urgent_flags.is_empty(), "froh must not false-match roh");
    assert!(HTTP_SURFACE_CATALOG.iter().any(|s| s.path == "/api/v2/bank/import-csv"));
    assert!(HTTP_SURFACE_CATALOG.iter().any(|s| s.path == "/api/v3/ngo/donations/{id}/receipt.pdf"));
    let agents_md = include_str!("../../../AGENTS.md");
    assert!(!agents_md.contains("gutschein-shop"), "AGENTS.md must not mention phantom gutschein-shop");
    let raw_intake_md = include_str!("../../../skills/statera/raw-data-intake.md");
    assert!(raw_intake_md.contains("/api/v2/bank/import-camt") && !raw_intake_md.contains("/api/v2/bank/import-camt053"));
    assert!(raw_intake_md.contains("/api/v2/bank/import-csv") && raw_intake_md.contains("doc ingest") && !raw_intake_md.contains("docs ingest") && !raw_intake_md.contains("import-camt053"));
}

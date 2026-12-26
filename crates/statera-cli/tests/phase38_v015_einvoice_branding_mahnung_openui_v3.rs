//! Phase 38 (`v0.15.0`): Zero-Touch Inbound E-Rechnung Auto-Draft (`XRechnung` + `ZUGFeRD PDF/A-3`),
//! 3-Stage German DIN 5008 `Mahnung` Engine, Custom Organization Branding + Dynamic PWA Manifest,
//! `OpenUI` Studio v3 SSE Streaming & `.toml` Cartridge Export, and `AiAgent` IBAN Redaction.

mod common;

use axum::http::{Method, StatusCode};
use base64::Engine as _;
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_core::idempotency::InvoiceLine;
use statera_store::db::StateraDb;
use statera_store::german::{
    DeInvoiceExtended, DeInvoiceSpec, QuoteDisplayMode, render_din5008_zugferd_pdfa3,
    render_xrechnung_ubl_extended,
};
use statera_store::slice9::FiscalMode;
use statera_store::slice10::NewOrderLine;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw }))
}

fn sample_einvoice_ext(inv_no: &str, seller: &str, iban: &str) -> DeInvoiceExtended {
    let mut ext = DeInvoiceExtended::from_base(DeInvoiceSpec {
        invoice_number: inv_no.to_owned(),
        issue_date: "2026-12-18".to_owned(),
        seller_name: seller.to_owned(),
        seller_vat_id: "DE123456789".to_owned(),
        buyer_name: "Demo Gastro GmbH".to_owned(),
        buyer_vat_id: "DE299112233".to_owned(),
        buyer_reference: "LEITWEG-01".to_owned(),
        lines: vec![InvoiceLine {
            description: "Frische Ware Lieferung".to_owned(),
            net_minor: 50_000,
            rate_bps: 1900,
        }],
    });
    iban.clone_into(&mut ext.seller_iban);
    "COBADEFFXXX".clone_into(&mut ext.seller_bic);
    "Marktstraße 12".clone_into(&mut ext.seller_street);
    "Berlin".clone_into(&mut ext.seller_city);
    "10115".clone_into(&mut ext.seller_postal_code);
    "Seestraße 4".clone_into(&mut ext.buyer_street);
    "Berlin".clone_into(&mut ext.buyer_city);
    "13353".clone_into(&mut ext.buyer_postal_code);
    ext
}

#[tokio::test]
async fn phase38_v015_einvoice_autodraft_mahnung_branding_pwa_and_openui_v3() {
    let ws = TempWorkspace::new("phase38_v015");
    let order_id: u64;
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1]).expect("owner");
        db.upsert_auth_user("waiter@statera.demo", "Waiter", Role::WaiterPos, None, &[1]).expect("waiter");
        db.upsert_auth_user("ai@statera.demo", "AI", Role::AiAgent, None, &[1]).expect("ai");
        let (ord, _) = db.create_multiline_order(
            1,
            "RE-2026-777",
            "Gala Kunde GmbH",
            "DE998877665",
            &[NewOrderLine {
                description: "Bankett Komplettpaket".to_owned(),
                qty: 1,
                unit_net_minor: 100_000,
                vat_rate_bps: 1900,
                discount_bps: 0,
            }],
        ).expect("create order");
        db.set_sales_order_buyer_email(1, ord.id, "buchhaltung@gala-kunde.example").expect("email");
        db.confirm_sales_order(ord.id).expect("confirm");
        db.invoice_sales_order(ord.id, 202_612).expect("invoice");
        order_id = ord.id;
    }

    let state = AppState::open(ws.db_path.clone(), "phase38-secret".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter@statera.demo", Some(1)).await;
    let ai_ck = passkey_login_cookie(&app, &ws.db_path, "ai@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str()), ("host", "127.0.0.1:8080")];
    let waiter_hdr = [("cookie", waiter_ck.as_str()), ("host", "127.0.0.1:8080")];
    let ai_hdr = [("cookie", ai_ck.as_str()), ("host", "127.0.0.1:8080")];

    // 1. E-Rechnung XRechnung XML import -> GoBD archive + Auto-Draft Vendor Bill + Deduplication
    let ubl_xml = render_xrechnung_ubl_extended(&sample_einvoice_ext(
        "XR-2026-901",
        "Bio Lieferant Nord GmbH",
        "DE89370400440532013000",
    ));
    let req_xml = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v3/accounting/einvoice-import?filename=lieferant-901.xml")
        .header("cookie", owner_ck.as_str())
        .header("origin", "http://127.0.0.1:8080")
        .header("host", "127.0.0.1:8080")
        .body(axum::body::Body::from(ubl_xml.clone()))
        .expect("xml req");
    let resp_xml = tower::ServiceExt::oneshot(app.clone(), req_xml).await.expect("xml resp");
    assert_eq!(resp_xml.status(), StatusCode::OK);
    let xml_j = parse_j(&String::from_utf8_lossy(&axum::body::to_bytes(resp_xml.into_body(), 128 * 1024).await.expect("b")));
    assert_eq!(xml_j["created_new"], true, "first E-Rechnung must auto-draft new bill: {xml_j}");
    assert_eq!(xml_j["bill"]["reference"], "XR-2026-901");
    assert_eq!(xml_j["bill"]["supplier_iban"], "DE89370400440532013000");
    assert_eq!(xml_j["bill"]["gross_minor"], 59_500);

    // Re-importing same E-Rechnung MUST deduplicate cleanly
    let req_dup = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v3/accounting/einvoice-import?filename=lieferant-901-dup.xml")
        .header("cookie", owner_ck.as_str())
        .header("origin", "http://127.0.0.1:8080")
        .header("host", "127.0.0.1:8080")
        .body(axum::body::Body::from(ubl_xml))
        .expect("dup req");
    let resp_dup = tower::ServiceExt::oneshot(app.clone(), req_dup).await.expect("dup resp");
    assert_eq!(resp_dup.status(), StatusCode::OK);
    let dup_j = parse_j(&String::from_utf8_lossy(&axum::body::to_bytes(resp_dup.into_body(), 128 * 1024).await.expect("b")));
    assert_eq!(dup_j["created_new"], false, "duplicate E-Rechnung must not double-create bill: {dup_j}");

    // Hybrid ZUGFeRD PDF/A-3 uploaded via regular /api/v2/docs/upload ALSO auto-drafts vendor bill!
    let zugferd_pdf = render_din5008_zugferd_pdfa3(
        &sample_einvoice_ext("ZF-2026-902", "Weinhaus Rhein KG", "DE44500105175407324931"),
        QuoteDisplayMode::Itemized,
    );
    let req_zf = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v2/docs/upload?filename=weinhaus-zugferd.pdf")
        .header("cookie", owner_ck.as_str())
        .header("origin", "http://127.0.0.1:8080")
        .header("host", "127.0.0.1:8080")
        .body(axum::body::Body::from(zugferd_pdf))
        .expect("zf req");
    let resp_zf = tower::ServiceExt::oneshot(app.clone(), req_zf).await.expect("zf resp");
    assert_eq!(resp_zf.status(), StatusCode::OK);
    let zf_j = parse_j(&String::from_utf8_lossy(&axum::body::to_bytes(resp_zf.into_body(), 256 * 1024).await.expect("b")));
    assert_eq!(zf_j["einvoice_created"], true, "ZUGFeRD PDF upload must auto-draft vendor bill: {zf_j}");
    assert_eq!(zf_j["einvoice_bill"]["supplier_iban"], "DE44500105175407324931");

    // AiAgent MUST NEVER see supplier_iban in vendor_bills workspace section
    let (ai_st, ai_body, _) = send_req(&app, Method::GET, "/api/v3/workspace/vendor_bills", &ai_hdr, None).await;
    assert_eq!(ai_st, StatusCode::OK);
    assert!(!ai_body.contains("DE89370400440532013000"), "AiAgent must never receive supplier IBAN");

    // 2. 3-Stage German Mahnung (DIN 5008 PDF + GoBD Archive + Safe Outbox Draft + RBAC check)
    let (m_deny, _, _) = send_req(
        &app, Method::POST, &format!("/api/v3/accounting/orders/{order_id}/mahnung"),
        &waiter_hdr, Some(json!({ "stage": 1 })),
    ).await;
    assert_eq!(m_deny, StatusCode::FORBIDDEN, "waiter must not issue Mahnungen");

    let (first_stage_status, first_stage_body, _) = send_req(
        &app, Method::POST, &format!("/api/v3/accounting/orders/{order_id}/mahnung"),
        &owner_hdr, Some(json!({ "stage": 1 })),
    ).await;
    assert_eq!(first_stage_status, StatusCode::OK, "Mahnung stage 1 failed: {first_stage_body}");

    let (m_st, m_body, _) = send_req(
        &app, Method::POST, &format!("/api/v3/accounting/orders/{order_id}/mahnung"),
        &owner_hdr, Some(json!({ "stage": 2, "fee_minor": 500, "overdue_days": 30, "interest_bps": 900 })),
    ).await;
    assert_eq!(m_st, StatusCode::OK, "Mahnung failed: {m_body}");
    let mj = parse_j(&m_body);
    assert_eq!(mj["result"]["mahnung"]["stage"], 2);
    assert_eq!(mj["result"]["mahnung"]["fee_minor"], 500);
    assert!(mj["result"]["mahnung"]["interest_minor"].as_u64().unwrap_or(0) > 0);
    assert!(mj["result"]["pdf_bytes_len"].as_u64().unwrap_or(0) > 4000);
    assert_eq!(mj["result"]["outbox_recipient"], "buchhaltung@gala-kunde.example");

    let (list_status, list_payload, _) = send_req(
        &app, Method::GET, &format!("/api/v3/accounting/orders/{order_id}/mahnungen"), &owner_hdr, None,
    ).await;
    assert_eq!(list_status, StatusCode::OK);
    assert_eq!(parse_j(&list_payload)["mahnungen"].as_array().map_or(0, Vec::len), 2);

    // 3. Organization Branding Validation (XSS SVG incl. namespace bypass + https:// rejected; clean SVG accepted -> public branding + dynamic PWA manifest)
    let xss_svg_b64 = base64::engine::general_purpose::STANDARD.encode(b"<svg><script>alert(1)</script></svg>");
    let (xss_st, _, _) = send_req(
        &app, Method::POST, "/api/v3/company/branding", &owner_hdr,
        Some(json!({ "brand_logo_url": format!("data:image/svg+xml;base64,{xss_svg_b64}") })),
    ).await;
    assert_eq!(xss_st, StatusCode::BAD_REQUEST, "SVG XSS payload must be rejected");
    let ns_xss_b64 = base64::engine::general_purpose::STANDARD.encode(b"<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:s=\"http://www.w3.org/2000/svg\"><s:script>alert(1)</s:script></svg>");
    let (ns_st, _, _) = send_req(
        &app, Method::POST, "/api/v3/company/branding", &owner_hdr,
        Some(json!({ "brand_logo_url": format!("data:image/svg+xml;base64,{ns_xss_b64}") })),
    ).await;
    assert_eq!(ns_st, StatusCode::BAD_REQUEST, "Namespace-prefixed SVG XSS must be rejected");
    let (https_st, _, _) = send_req(
        &app, Method::POST, "/api/v3/company/branding", &owner_hdr,
        Some(json!({ "brand_logo_url": "https://evil.example/pixel.png" })),
    ).await;
    assert_eq!(https_st, StatusCode::BAD_REQUEST, "External https:// logo blocked by strict CSP");

    let clean_svg_b64 = base64::engine::general_purpose::STANDARD.encode(b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><circle cx=\"12\" cy=\"12\" r=\"10\" fill=\"#2D6A4F\"/></svg>");
    let (br_st, br_body, _) = send_req(
        &app, Method::POST, "/api/v3/company/branding", &owner_hdr,
        Some(json!({
            "brand_color": "#2d6a4f",
            "brand_logo_url": format!("data:image/svg+xml;base64,{clean_svg_b64}"),
            "mark_setup_completed": true
        })),
    ).await;
    assert_eq!(br_st, StatusCode::OK, "valid branding update failed: {br_body}");
    assert_eq!(parse_j(&br_body)["branding"]["brand_color"], "#2D6A4F");

    let (pub_st, pub_body, _) = send_req(&app, Method::GET, "/api/v2/public/branding", &[], None).await;
    assert_eq!(pub_st, StatusCode::OK);
    assert_eq!(parse_j(&pub_body)["branding"]["brand_color"], "#2D6A4F");

    let (man_st, man_body, _) = send_req(&app, Method::GET, "/manifest.webmanifest", &[], None).await;
    assert_eq!(man_st, StatusCode::OK);
    let man_j = parse_j(&man_body);
    assert_eq!(man_j["theme_color"], "#2D6A4F");
    assert!(man_j["shortcuts"].as_array().is_some_and(|a| a.len() >= 4));

    // 4. OpenUI Studio v3 SSE Streaming + Shareable .toml Cartridge Export
    let (sse_st, sse_body, _) = send_req(
        &app, Method::POST, "/api/v3/ai/generative-ui/stream", &owner_hdr,
        Some(json!({ "prompt": "How is business today?", "prefer_instant": true })),
    ).await;
    assert_eq!(sse_st, StatusCode::OK);
    assert!(sse_body.contains("event: meta") && sse_body.contains("event: chunk") && sse_body.contains("event: done"));
    assert!(sse_body.contains("LiveMetricStrip"), "pulse OpenUI should include LiveMetricStrip");

    let tricky_code = "root = Surface(\"Shift Tip Split\", \"Team '''''\\n[injected]\", \"Tool\", [])";
    let (sv_st, sv_body, _) = send_req(
        &app, Method::POST, "/api/v3/ai/generative-ui/saved", &owner_hdr,
        Some(json!({
            "title": "Shift Tip Split",
            "prompt": "tip splitter",
            "openui_code": tricky_code,
            "pin_overview": true,
            "pin_sidebar": true
        })),
    ).await;
    assert_eq!(sv_st, StatusCode::OK);
    let sid = parse_j(&sv_body)["surface"]["id"].as_str().expect("surface id").to_owned();

    let (toml_st, toml_body, _) = send_req(
        &app, Method::GET, &format!("/api/v3/ai/generative-ui/saved/{sid}/cartridge.toml"), &owner_hdr, None,
    ).await;
    assert_eq!(toml_st, StatusCode::OK);
    assert!(toml_body.contains("kind = \"openui_miniapp\""));
    let parsed_toml: toml::Value = toml::from_str(&toml_body).expect("exported cartridge must be valid TOML even with 5 quotes");
    assert_eq!(parsed_toml["cartridge"]["pin_overview"].as_bool(), Some(true));
    assert!(parsed_toml.get("injected").is_none(), "TOML injection breakout must be impossible");
    assert_eq!(parsed_toml["openui"]["code"].as_str(), Some(tricky_code));

    // 5. Goldfish Regressions: CreditNote 381 never drafts payable AP, Mixed 7%/19% E-Rechnung splits Vorsteuer, & GoBD Mahnung doc category/immutability
    let mut mixed_ext = sample_einvoice_ext("MIX-2026-903", "Metro Gastro AG", "DE89370400440532013000");
    mixed_ext.base.lines = vec![
        InvoiceLine { description: "Gemuese 7%".to_owned(), net_minor: 10_000, rate_bps: 700 },
        InvoiceLine { description: "Wein 19%".to_owned(), net_minor: 20_000, rate_bps: 1900 },
    ];
    let mixed_xml = render_xrechnung_ubl_extended(&mixed_ext);
    let req_mix = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v3/accounting/einvoice-import?filename=mixed.xml")
        .header("cookie", owner_ck.as_str())
        .header("origin", "http://127.0.0.1:8080")
        .header("host", "127.0.0.1:8080")
        .body(axum::body::Body::from(mixed_xml))
        .expect("mix req");
    let resp_mix = tower::ServiceExt::oneshot(app.clone(), req_mix).await.expect("mix resp");
    assert_eq!(resp_mix.status(), StatusCode::OK);
    let mix_j = parse_j(&String::from_utf8_lossy(&axum::body::to_bytes(resp_mix.into_body(), 128 * 1024).await.expect("b")));
    assert_eq!(mix_j["document"]["category"], "incoming_invoice", "E-Rechnung must file as incoming_invoice (8-yr GoBD)");
    let mix_bill_id = mix_j["bill"]["id"].as_u64().expect("mix bill id");
    let (post_st, _, _) = send_req(&app, Method::POST, &format!("/api/v2/vendor-bills/{mix_bill_id}/post"), &owner_hdr, None).await;
    assert_eq!(post_st, StatusCode::OK);
    let mut cn_ext = sample_einvoice_ext("CN-2026-904", "Metro Gastro AG", "DE89370400440532013000");
    cn_ext.invoice_type_code = 381;
    let cn_xml = render_xrechnung_ubl_extended(&cn_ext);
    {
        let mut db = StateraDb::open(&ws.db_path).expect("reopen db");
        assert!(db.try_autocreate_einvoice_vendor_bill(1, None, cn_xml.as_bytes(), "").expect("cn parse").is_none(), "CreditNote 381 must never auto-draft payable AP bill");
        let tb = db.trial_balance(1).expect("tb");
        assert!(tb.iter().any(|r| r.code == 1571 && r.debit_minor == 700), "mixed E-Rechnung must post exact 7% Vorsteuer (1571 = 700)");
        assert!(tb.iter().any(|r| r.code == 1576 && r.debit_minor >= 3_800), "mixed E-Rechnung must post exact 19% Vorsteuer (1576 >= 3800)");
        let mahn_doc_id = mj["result"]["mahnung"]["doc_vault_id"].as_u64().expect("mahn doc id");
        let (doc_row, _) = db.get_doc_with_text(1, mahn_doc_id).expect("get doc").expect("doc exists");
        assert_eq!(doc_row.category.as_str(), "outgoing_invoice", "Mahnung PDF must archive as outgoing_invoice (8-yr GoBD)");
        assert!(db.verify_all().expect("verify").ok, "GoBD audit chain & balanced ledger must pass");
    }
}

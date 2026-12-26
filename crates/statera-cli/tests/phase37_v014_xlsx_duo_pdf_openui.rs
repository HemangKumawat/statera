//! Phase 37 (`v0.14.0`): Native Pure-Rust Excel (`.xlsx`) Export/Import, 38-Col DATEV DUO
//! (`Beleglink` + `KOST1`), Configurable `Mehrzweckgutschein` GL (`1796`), Magazine-Grade DIN 5008
//! PDFs (`pades`, `gutschein`, `zugferd`, `render_simple_pdf`), and Upgraded `OpenUI` Studio Pinning.

mod common;

use std::io::Cursor;

use axum::http::{Method, StatusCode};
use calamine::{Reader, Xlsx};
use rust_xlsxwriter::Workbook;
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::german::{
    BrandedGutscheinPdfSpec, PadesSignSpec, lint_datev_extf_csv, render_branded_gutschein_pdf,
    render_pades_signed_pdf,
};
use statera_store::slice8::DocIngestRequest;
use statera_store::slice9::FiscalMode;
use statera_store::slice10::{NewVendorBill, render_simple_pdf};

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw }))
}

#[tokio::test]
async fn phase37_v014_xlsx_datev_duo_voucher_gl_pdfs_and_openui_pinning() {
    let ws = TempWorkspace::new("phase37_v014");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1]).expect("owner");
        db.upsert_auth_user("tax@statera.demo", "Steuerberater", Role::TaxAdvisor, None, &[1]).expect("tax");
        db.upsert_auth_user("cleaner@statera.demo", "Cleaner", Role::Cleaner, None, &[1]).expect("cleaner");
        let _ = db.set_company_module(1, "inventory-mrp", true, true);
        let _ = db.set_company_module(1, "banquet-events", true, true);
        let doc = db.ingest_and_autosort_document(1, Some(&ws.vault_dir), &DocIngestRequest {
            original_filename: "Getraenke-Rechnung-2026.pdf".to_owned(),
            raw_bytes: b"%PDF-1.4 Rechnung Getraenke".to_vec(),
            text_override: Some("Rechnung Getränke Großhandel 19% MwSt".to_owned()),
            hint: None,
            classifier_source: "phase37".to_owned(),
        }).expect("doc ingest");
        let bill = db.create_vendor_bill(1, &NewVendorBill {
            reference: "VB-DUO-1".to_owned(),
            supplier_name: "Getränke Spree GmbH".to_owned(),
            venue_name: "Hafenterrasse".to_owned(),
            bill_date: "2026-12-10".to_owned(),
            due_date: "2026-12-24".to_owned(),
            net_minor: 100_000,
            vat_rate_bps: 1900,
            doc_vault_id: Some(doc.document.id),
        }).expect("vendor bill");
        let _ = db.post_vendor_bill(1, bill.id).expect("post vendor bill");
    }

    let state = AppState::open(ws.db_path.clone(), "phase37-secret".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_cookie = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let tax_cookie = passkey_login_cookie(&app, &ws.db_path, "tax@statera.demo", Some(1)).await;
    let cleaner_cookie = passkey_login_cookie(&app, &ws.db_path, "cleaner@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_cookie.as_str()), ("host", "127.0.0.1:8080")];
    let tax_hdr = [("cookie", tax_cookie.as_str()), ("host", "127.0.0.1:8080")];
    let cleaner_hdr = [("cookie", cleaner_cookie.as_str())];

    // 1. Native Excel (.xlsx) Import -> Export round-trip + formula injection neutralization + 3-sheet Accounting workbook
    let mut wb = Workbook::new();
    let ws1 = wb.add_worksheet();
    ws1.write_string(0, 0, "Name").expect("hdr0");
    ws1.write_string(0, 1, "E-Mail").expect("hdr1");
    ws1.write_string(0, 2, "Telefon").expect("hdr2");
    ws1.write_string(1, 0, "=CMD('calc') Müller").expect("row1a");
    ws1.write_string(1, 1, "mueller@example.de").expect("row1b");
    ws1.write_string(1, 2, "+49301234567").expect("row1c");
    let upload_bytes = wb.save_to_buffer().expect("xlsx buf");

    let req_imp = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v3/import/contacts.xlsx")
        .header("cookie", owner_cookie.as_str())
        .header("origin", "http://127.0.0.1:8080")
        .header("host", "127.0.0.1:8080")
        .body(axum::body::Body::from(upload_bytes))
        .expect("imp req");
    let resp_imp = tower::ServiceExt::oneshot(app.clone(), req_imp).await.expect("imp resp");
    assert_eq!(resp_imp.status(), StatusCode::OK);
    let imp_body = axum::body::to_bytes(resp_imp.into_body(), 64 * 1024).await.expect("bytes");
    let imp_j = parse_j(&String::from_utf8_lossy(&imp_body));
    assert_eq!(imp_j["imported"].as_u64(), Some(1), "expected 1 imported contact: {imp_j}");

    // Export contacts.xlsx & verify formula-neutralized cell starts with single quote
    let req_exp_c = axum::http::Request::builder()
        .method(Method::GET)
        .uri("/api/v3/export/contacts.xlsx")
        .header("cookie", owner_cookie.as_str())
        .body(axum::body::Body::empty())
        .expect("exp c");
    let resp_exp_c = tower::ServiceExt::oneshot(app.clone(), req_exp_c).await.expect("exp c resp");
    assert_eq!(resp_exp_c.status(), StatusCode::OK);
    let exp_c_bytes = axum::body::to_bytes(resp_exp_c.into_body(), 1024 * 1024).await.expect("c bytes");
    let mut c_wb = Xlsx::new(Cursor::new(exp_c_bytes.as_ref())).expect("parse exported contacts xlsx");
    let c_range = c_wb.worksheet_range("Kontakte").expect("Kontakte sheet");
    let mut found_safe_mueller = false;
    for row in c_range.rows().skip(1) {
        if row.get(2).map(ToString::to_string).as_deref() == Some("mueller@example.de") {
            let name_cell = row.get(1).map(ToString::to_string).unwrap_or_default();
            assert!(name_cell.starts_with('\''), "Excel formula injection must be neutralized: {name_cell}");
            found_safe_mueller = true;
        }
    }
    assert!(found_safe_mueller, "imported contact must appear in contacts.xlsx");

    // Export 3-sheet accounting.xlsx + banquet.xlsx + inventory.xlsx
    for (uri, sheet_names) in [
        ("/api/v3/export/accounting.xlsx", &["Journal", "SuSa", "Rechnungen & Belege"][..]),
        ("/api/v3/export/banquet.xlsx", &["Veranstaltungen"][..]),
        ("/api/v3/export/inventory.xlsx", &["Lagerbestand"][..]),
    ] {
        let req = axum::http::Request::builder().method(Method::GET).uri(uri).header("cookie", owner_cookie.as_str()).body(axum::body::Body::empty()).expect("req");
        let resp = tower::ServiceExt::oneshot(app.clone(), req).await.expect("resp");
        assert_eq!(resp.status(), StatusCode::OK, "export {uri} failed");
        let bytes = axum::body::to_bytes(resp.into_body(), 2 * 1024 * 1024).await.expect("bytes");
        let wb_out = Xlsx::new(Cursor::new(bytes.as_ref())).expect("valid xlsx");
        for sn in sheet_names {
            assert!(wb_out.sheet_names().iter().any(|s| s == sn), "missing sheet {sn} in {uri}");
        }
    }
    // Cleaner denied Excel exports
    let (st_cln_x, _, _) = send_req(&app, Method::GET, "/api/v3/export/accounting.xlsx", &cleaner_hdr, None).await;
    assert_eq!(st_cln_x, StatusCode::FORBIDDEN);

    // 2. Configurable Mehrzweckgutschein GL (SKR-safe: rejects 3272 on SKR03, accepts 1796) + 38-col DATEV EXTF DUO
    let (st_bad_gl, _, _) = send_req(&app, Method::POST, "/api/v3/company/letterhead", &owner_hdr, Some(json!({
        "voucher_liability_account": 3272
    }))).await;
    assert_eq!(st_bad_gl, StatusCode::BAD_REQUEST, "SKR03 company must reject SKR04 voucher account 3272");

    let (st_lh, body_lh, _) = send_req(&app, Method::POST, "/api/v3/company/letterhead", &owner_hdr, Some(json!({
        "voucher_liability_account": 1796,
        "beraternummer": "12345",
        "mandantennummer": "67890"
    }))).await;
    assert_eq!(st_lh, StatusCode::OK, "{body_lh}");
    {
        let db = StateraDb::open(&ws.db_path).expect("reopen");
        assert_eq!(db.chart_accounts(1).expect("ca").voucher_liability, 1796);
        let csv = db.export_datev_extf_csv(1).expect("datev csv");
        let row_cnt = lint_datev_extf_csv(&csv).expect("38-col DATEV EXTF lint must pass");
        assert!(row_cnt > 0);
        let col_hdr = csv.lines().nth(1).expect("col header");
        assert_eq!(col_hdr.split(';').count(), 38, "expected 38-col DATEV EXTF v700 v13 header");
        assert!(col_hdr.contains("Beleglink") && col_hdr.contains("KOST1 - Kostenstelle"));
        assert!(csv.contains("BEDI \"\"") && csv.contains("\"Statera-Archiv\"") && csv.contains("\"HAFENTER\""), "expected Col-20 BEDI UUID, Col-21 Statera-Archiv & Col-37 KOST1 in DATEV CSV: {csv}");
    }

    // 3. Magazine-Grade German DIN 5008 PDFs (WinAnsi umlauts/Euro in pades & gutschein + wrap in render_simple_pdf)
    let pades_bytes = render_pades_signed_pdf(&PadesSignSpec {
        title: "Bankettvertrag Café Müller — 1.200 €".to_owned(),
        company_name: "Lindenhof Gastro GmbH".to_owned(),
        body_markdown: "Gemäß § 3 Abs. 15 UStG vereinbaren beide Parteien eine verbindliche Menü-Pauschale für 85 Gäste mit Getränken.".to_owned(),
        signer_name: "Jürgen Groß".to_owned(),
        signer_email: "juergen@example.de".to_owned(),
        signed_at_utc: "2026-12-26T10:00:00Z".to_owned(),
        signature_text: "Jürgen Groß".to_owned(),
        countersigner_name: None,
        document_sha3_hex: "a".repeat(64),
        ml_dsa_65_sig_hex: "b".repeat(128),
        tsa_timestamp_utc: None,
    });
    let pades_s = String::from_utf8_lossy(&pades_bytes);
    assert!(pades_s.contains("/Encoding /WinAnsiEncoding"), "PAdES PDF must declare WinAnsiEncoding for German umlauts/Euro");

    let gut_bytes = render_branded_gutschein_pdf(&BrandedGutscheinPdfSpec {
        company_name: "Lindenhof Gastro GmbH", venue_name: "Main Hall", code: "GUT-2026-V14",
        title: "Genuss-Gutschein für 2 Personen", amount_minor: 15_000, remaining_minor: 15_000,
        buyer_name: "Anna", recipient_name: "Jürgen Müller", greeting_message: "Herzlichen Glückwunsch zum Jubiläum!",
        issued_date: "2026-12-26", expires_on: "2029-12-31", verify_url: "https://example.de/gutschein",
        is_single_purpose: false,
    });
    let gut_s = String::from_utf8_lossy(&gut_bytes);
    assert!(gut_s.contains("\\200") && gut_s.contains("\\247") && !gut_s.contains("FUER") && !gut_s.contains("Gueltig"), "Gutschein PDF must use real WinAnsi German + Euro");

    let long_beo = render_simple_pdf("Bankett BEO", &[format!("Küchenhinweis: {}", "Allergiefreies Menü ohne Nüsse und Laktose ".repeat(6))]);
    assert!(long_beo.starts_with(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n"));

    // 4. OpenUI Generative Studio: SplitCalculator + Pin to Overview/Sidebar + PATCH + TaxAdvisor scoping
    let (st_tip, body_tip, _) = send_req(&app, Method::POST, "/api/v3/ai/generative-ui", &owner_hdr, Some(json!({
        "prompt": "Build a shift tip-pool splitter",
        "prefer_instant": true
    }))).await;
    assert_eq!(st_tip, StatusCode::OK, "{body_tip}");
    let tip_code = parse_j(&body_tip)["openui_code"].as_str().expect("openui_code").to_owned();
    assert!(tip_code.contains("SplitCalculator("), "expected SplitCalculator in {tip_code}");

    let (st_pin, body_pin, _) = send_req(&app, Method::POST, "/api/v3/ai/generative-ui/saved", &owner_hdr, Some(json!({
        "title": "Evening Tip Pool",
        "prompt": "Build a shift tip-pool splitter",
        "openui_code": tip_code,
        "pin_overview": true,
        "pin_sidebar": true
    }))).await;
    assert_eq!(st_pin, StatusCode::OK, "{body_pin}");
    let pin_j = parse_j(&body_pin);
    assert_eq!(pin_j["surface"]["pin_overview"], true);
    assert_eq!(pin_j["surface"]["pin_sidebar"], true);
    let sid = pin_j["surface"]["id"].as_str().expect("id").to_owned();

    let (st_pat, body_pat, _) = send_req(&app, Method::PATCH, &format!("/api/v3/ai/generative-ui/saved/{sid}"), &owner_hdr, Some(json!({
        "pin_overview": false
    }))).await;
    assert_eq!(st_pat, StatusCode::OK, "{body_pat}");
    assert_eq!(parse_j(&body_pat)["surface"]["pin_overview"], false);

    // TaxAdvisor pulse must NOT leak inbox/contacts/bookings counts
    let (st_tax, body_tax, _) = send_req(&app, Method::POST, "/api/v3/ai/generative-ui", &tax_hdr, Some(json!({
        "prompt": "How is business today?",
        "prefer_instant": true
    }))).await;
    assert_eq!(st_tax, StatusCode::OK, "{body_tax}");
    assert!(!body_tax.contains("Upcoming Events & Bookings"), "TaxAdvisor must not see banquet bookings");
}

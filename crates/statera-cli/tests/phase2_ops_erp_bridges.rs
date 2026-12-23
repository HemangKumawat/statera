//! Phase 2 Exit Gates 1, 2 & 3:
//! - Gate 1: Scoped lossless Legacy ERP dry-run (`core-books`) with 100% count, SHA-256 filestore,
//!   €0.00 trial-balance parity, O9 hazard report, and 0-duplicate idempotent re-run.
//! - Gate 2: Server-persisted `ink.js` strokes, non-zeroing `merge_facts`, strict `L7`/`L8`/`L9`
//!   venue CMS + signage linter (rejecting `§ 5 TMG`, missing `LMIV` allergens, price mismatch,
//!   BFSG violations), and 0%-fee event ticketing balanced GL + QR SVG.
//! - Gate 3: Huly decision roundtrip, media vault `published_approved = false` gate, Lightspeed &
//!   Bluepos balanced GL, portal payout reconciler, PMS archive, SHA3-256 OCR batch parity,
//!   Compliance Radar (`L1–L14`), Contract Register (`L12`), & Property/Lease Register (`L13`).

mod common;

use std::fs;

use aws_lc_rs::digest::{SHA256, digest};
use axum::http::{Method, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::migrate_erp::{
    ErpAttachmentDump, ErpBankLineDump, ErpChatterDump, ErpCompanyDump, ErpCoreBooksBundle,
    ErpHazardsDump, ErpMoveDump, ErpMoveLineDump, ErpOppDump, ErpPartnerDump, ErpProductDump,
    ErpQuoteTemplateDump,
};
use statera_store::slice9::FiscalMode;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_raw_req_with_cookies, send_req};

#[tokio::test]
async fn phase2_gate1_lossless_erp_core_books_migration_and_idempotency() {
    let ws = TempWorkspace::new("p2-gate1");
    let fs_dir = ws.dir.join("erp-filestore");
    fs::create_dir_all(&fs_dir).expect("filestore dir");
    let att1_bytes = b"%PDF-1.7 Legacy ERP Invoice Attachment Alpha";
    let att2_bytes = b"Signed Event Contract Scan Beta";
    fs::write(fs_dir.join("att1.pdf"), att1_bytes).expect("write att1");
    fs::write(fs_dir.join("att2.txt"), att2_bytes).expect("write att2");
    let sha1 = hex::encode(digest(&SHA256, att1_bytes).as_ref());
    let sha2 = hex::encode(digest(&SHA256, att2_bytes).as_ref());

    let bundle = ErpCoreBooksBundle {
        companies: vec![
            ErpCompanyDump { source_id: "c1".to_owned(), name: "Example OpCo A GmbH".to_owned(), country: "DE".to_owned(), vat_id: "DE100100101".to_owned(), iban: "DE89370400440532013001".to_owned(), city: "Berlin".to_owned() },
            ErpCompanyDump { source_id: "c2".to_owned(), name: "Example Banquet B GmbH".to_owned(), country: "DE".to_owned(), vat_id: "DE100100102".to_owned(), iban: "DE89370400440532013002".to_owned(), city: "Munich".to_owned() },
        ],
        partners: vec![
            ErpPartnerDump { source_id: "p1".to_owned(), company_source_id: "c1".to_owned(), name: "Kunde Eins GmbH".to_owned(), email: "eins@kunde.de".to_owned(), phone: "+49301111".to_owned(), vat_id: "DE200200201".to_owned() },
            ErpPartnerDump { source_id: "p2".to_owned(), company_source_id: "c2".to_owned(), name: "Hochzeit Zwei".to_owned(), email: "zwei@kunde.de".to_owned(), phone: "+49892222".to_owned(), vat_id: String::new() },
        ],
        products: vec![
            ErpProductDump { source_id: "pr1".to_owned(), company_source_id: "c1".to_owned(), sku: "MENU-01".to_owned(), name: "Gala Menu".to_owned(), price_minor: 8500, vat_rate_bps: 1900 },
        ],
        opportunities: vec![
            ErpOppDump { source_id: "opp1".to_owned(), company_source_id: "c1".to_owned(), partner_source_id: "p1".to_owned(), title: "Jahresfeier 2026".to_owned(), stage_name: "Proposal".to_owned(), expected_minor: 450_000 },
        ],
        chatter: vec![
            ErpChatterDump { source_id: "msg1".to_owned(), company_source_id: "c1".to_owned(), record_type: "opportunity".to_owned(), record_id: 1, author: "Sales".to_owned(), body: "Sent initial quote".to_owned() },
        ],
        journal_moves: vec![
            ErpMoveDump {
                source_id: "mv1".to_owned(),
                company_source_id: "c1".to_owned(),
                period_id: 202_612,
                reference: "ERP-INV-001".to_owned(),
                lines: vec![
                    ErpMoveLineDump { account_code: 1400, debit_minor: 119_000, credit_minor: 0, label: "AR".to_owned() },
                    ErpMoveLineDump { account_code: 8400, debit_minor: 0, credit_minor: 100_000, label: "Rev 19%".to_owned() },
                    ErpMoveLineDump { account_code: 1776, debit_minor: 0, credit_minor: 19_000, label: "USt 19%".to_owned() },
                ],
            },
            ErpMoveDump {
                source_id: "mv2".to_owned(),
                company_source_id: "c2".to_owned(),
                period_id: 202_612,
                reference: "ERP-INV-002".to_owned(),
                lines: vec![
                    ErpMoveLineDump { account_code: 1400, debit_minor: 53_500, credit_minor: 0, label: "AR".to_owned() },
                    ErpMoveLineDump { account_code: 8300, debit_minor: 0, credit_minor: 50_000, label: "Rev 7%".to_owned() },
                    ErpMoveLineDump { account_code: 1771, debit_minor: 0, credit_minor: 3_500, label: "USt 7%".to_owned() },
                ],
            },
        ],
        bank_lines: vec![
            ErpBankLineDump { source_id: "bk1".to_owned(), company_source_id: "c1".to_owned(), bank_account: "DE89370400440532013001".to_owned(), booking_date: "2026-12-09".to_owned(), amount_minor: 119_000, is_credit: true, remittance: "ERP-INV-001".to_owned() },
        ],
        quote_templates: vec![
            ErpQuoteTemplateDump { source_id: "qt1".to_owned(), company_source_id: "c2".to_owned(), name: "Bankett Pauschal".to_owned(), display_mode: "lump_sum".to_owned(), lines_json: r#"[{"desc":"Saalmiete","minor":150000}]"#.to_owned() },
        ],
        attachments: vec![
            ErpAttachmentDump { source_id: "att1".to_owned(), company_source_id: "c1".to_owned(), filename: "invoice_001.pdf".to_owned(), rel_path: "att1.pdf".to_owned(), sha256_hex: sha1 },
            ErpAttachmentDump { source_id: "att2".to_owned(), company_source_id: "c2".to_owned(), filename: "contract_002.txt".to_owned(), rel_path: "att2.txt".to_owned(), sha256_hex: sha2 },
        ],
        hazards: ErpHazardsDump {
            ir_rules: vec!["account.move company multi-rule".to_owned()],
            studio_fields: vec!["x_studio_event_tier".to_owned()],
            qweb_mail_templates: vec!["sale.email_template_edi_sale".to_owned()],
            psp_payment_tokens: vec!["stripe:pm_12345_non_portable".to_owned()],
        },
    };

    let mut db = StateraDb::open(&ws.db_path).expect("open db");
    let _ = db.init_company("Bootstrap Host", "DE", "de_skr03", "DE999999999").expect("init");
    let rep1 = db
        .migrate_erp_core_books(&bundle, Some(&fs_dir), Some(&ws.vault_dir))
        .expect("migrate 1");
    assert_eq!(rep1.companies_imported, 2);
    assert_eq!(rep1.partners_imported, 2);
    assert_eq!(rep1.products_imported, 1);
    assert_eq!(rep1.opportunities_imported, 1);
    assert_eq!(rep1.chatter_imported, 1);
    assert_eq!(rep1.moves_imported, 2);
    assert_eq!(rep1.bank_lines_imported, 1);
    assert_eq!(rep1.quote_templates_imported, 1);
    assert_eq!(rep1.filestore_verified, 2);
    assert_eq!(rep1.filestore_sha256_mismatches.len(), 0);
    assert_eq!(rep1.trial_balance_diff_minor, 0);
    assert_eq!(rep1.hazard_cedar_diffs.len(), 1);
    assert_eq!(rep1.hazard_studio_extensions.len(), 1);
    assert_eq!(rep1.hazard_qweb_templates.len(), 1);
    assert_eq!(rep1.hazard_non_portable_psp_tokens.len(), 1);

    // Idempotent re-run inserts 0 duplicates!
    let rep2 = db
        .migrate_erp_core_books(&bundle, Some(&fs_dir), Some(&ws.vault_dir))
        .expect("migrate 2");
    assert_eq!(rep2.companies_imported, 0);
    assert_eq!(rep2.partners_imported, 0);
    assert_eq!(rep2.products_imported, 0);
    assert_eq!(rep2.opportunities_imported, 0);
    assert_eq!(rep2.chatter_imported, 0);
    assert_eq!(rep2.moves_imported, 0);
    assert_eq!(rep2.moves_skipped_duplicate, 2);
    assert_eq!(rep2.bank_lines_imported, 0);
    assert_eq!(rep2.quote_templates_imported, 0);

    let ver = db.verify_all().expect("verify");
    assert!(ver.ok, "verify failed: {:?}", ver.issues);
    assert_eq!(ver.total_debit_minor, ver.total_credit_minor);
}

#[tokio::test]
async fn phase2_gate2_and_gate3_ink_cms_linter_ticketing_and_consolidation_bridges() {
    let ws = TempWorkspace::new("p2-gate23");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        for m in ["projects-field", "compliance-estate", "inventory-mrp", "decision-inbox", "social-autopilot"] {
            db.set_company_module(1, m, true, true).expect("enable test mod");
        }
        db.upsert_auth_user("owner@demo.local", "Owner", Role::Owner, Some("OwnerPass!2026"), &[1])
            .expect("owner");
    }

    let state = AppState::open(ws.db_path.clone(), "sec-p2".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state.clone());
    let cookie = passkey_login_cookie(&app, &ws.db_path, "owner@demo.local", Some(1)).await;

    // 1. Server-persisted ink.js canvas strokes (`D23`)
    let strokes = r##"[{"tool":"pen","color":"#1d4ed8","width":3,"points":[{"x":10,"y":20},{"x":40,"y":55}]}]"##;
    let (s, b, _) = send_req(&app, Method::POST, "/api/v3/ink/workspace:overview:ALL", &[("cookie", &cookie)], Some(json!({ "strokes_json": strokes }))).await;
    assert_eq!(s, StatusCode::OK, "save ink: {b}");
    let (s, b, _) = send_req(&app, Method::GET, "/api/v3/ink/workspace:overview:ALL", &[("cookie", &cookie)], None).await;
    assert_eq!(s, StatusCode::OK);
    let ink_v: Value = serde_json::from_str(&b).expect("ink json");
    assert_eq!(ink_v["annotation"]["strokes_json"], strokes);

    // 2. Mail Triage non-zeroing merge_facts
    let _ = send_req(&app, Method::POST, "/api/v3/mail-triage", &[("cookie", &cookie)], Some(json!({
        "thread_ref": "thr-001", "sender_email": "bride@example.de", "subject": "Wedding",
        "facts": { "guests": 120, "venue": "Grand Hall", "date": "2026-08-20" }
    }))).await;
    let (s, b, _) = send_req(&app, Method::POST, "/api/v3/mail-triage", &[("cookie", &cookie)], Some(json!({
        "thread_ref": "thr-001", "facts": { "guests": 0, "venue": "", "budget_minor": 450_000 }
    }))).await;
    assert_eq!(s, StatusCode::OK);
    let facts: Value = serde_json::from_str(serde_json::from_str::<Value>(&b).expect("j")["item"]["facts_json"].as_str().expect("s")).expect("f");
    assert_eq!(facts["guests"], 120);
    assert_eq!(facts["venue"], "Grand Hall");
    assert_eq!(facts["budget_minor"], 450_000);

    // 3. Venue CMS + Signage strict L7/L8/L9 linter: reject TMG, missing LMIV, price mismatch; accept clean!
    let _ = send_req(&app, Method::POST, "/api/v3/cms/signage", &[("cookie", &cookie)], Some(json!({
        "venue_slug": "alpine-main", "screen_slug": "bar", "title": "Bar Karte",
        "items_json": r#"[{"sku":"B1","name":"Pils 0,4l","price_minor":590,"allergens":["Gluten"]}]"#,
        "allergen_legend": ""
    }))).await;
    let _ = send_req(&app, Method::POST, "/api/v3/cms/sites", &[("cookie", &cookie)], Some(json!({
        "slug": "alpine-main", "venue_name": "Alpine Main",
        "html_body": "<div><h1>Willkommen</h1><img src=\"x.jpg\"></div>",
        "impressum_html": "<p>Angaben gemaess § 5 TMG</p>",
        "menu_json": r#"[{"sku":"B1","name":"Pils 0,4l","price_minor":490,"allergens":["Gluten"],"additives":["1"]}]"#
    }))).await;
    let (s_bad, b_bad, _) = send_req(&app, Method::POST, "/api/v3/cms/sites/alpine-main/publish", &[("cookie", &cookie)], None).await;
    assert_eq!(s_bad, StatusCode::UNPROCESSABLE_ENTITY, "bad site must be rejected: {b_bad}");
    assert!(b_bad.contains("5 TMG") && b_bad.contains("LMIV") && b_bad.contains("price mismatch") && b_bad.contains("BFSG"));

    // Fix all L7/L8/L9 issues & align signage price -> publish succeeds + public signage renders!
    let _ = send_req(&app, Method::POST, "/api/v3/cms/signage", &[("cookie", &cookie)], Some(json!({
        "venue_slug": "alpine-main", "screen_slug": "bar", "title": "Bar Karte",
        "items_json": r#"[{"sku":"B1","name":"Pils 0,4l","price_minor":490,"allergens":["Gluten"]}]"#,
        "allergen_legend": "A = Gluten (LMIV / § 4 LMIDV)"
    }))).await;
    let _ = send_req(&app, Method::POST, "/api/v3/cms/sites", &[("cookie", &cookie)], Some(json!({
        "slug": "alpine-main", "venue_name": "Alpine Main",
        "html_body": "<main><h1>Willkommen</h1><p>Alle Preise inkl. MwSt.</p><p>Allergene (LMIV/LMIDV) & Zusatzstoffe (ZZulV)</p></main>",
        "impressum_html": "<p>Angaben gemaess § 5 DDG | USt-IdNr: DE123456789 | <a href=\"/datenschutz\">Datenschutz (DSGVO)</a> | <a href=\"/bfsg\">Barrierefreiheit (BFSG)</a> | <a href=\"/widerruf\">Vertrag widerrufen (§ 356a BGB)</a></p>",
        "menu_json": r#"[{"sku":"B1","name":"Pils 0,4l","price_minor":490,"allergens":["Gluten"],"additives":["1"]}]"#,
        "events_json": r#"[{"title":"Sommerfest","start":"20260715T180000"}]"#
    }))).await;
    let (s_ok, b_ok, _) = send_req(&app, Method::POST, "/api/v3/cms/sites/alpine-main/publish", &[("cookie", &cookie)], None).await;
    assert_eq!(s_ok, StatusCode::OK, "clean site should publish: {b_ok}");
    let (s_sig, sig_html, _) = send_raw_req_with_cookies(&app, Method::GET, "/signage/alpine-main/bar", &[], vec![]).await;
    assert_eq!(s_sig, StatusCode::OK);
    assert!(String::from_utf8_lossy(&sig_html).contains("inkl. MwSt."));

    // 4. 0%-Fee Event Ticketing (`/events/:slug`, balanced GL + QR SVG)
    let (s, _, _) = send_req(&app, Method::POST, "/api/v3/events", &[("cookie", &cookie)], Some(json!({
        "slug": "gala-2026", "venue_name": "Grand Hall", "title": "Winter Gala 2026",
        "starts_at": "2026-12-20T19:00:00Z", "ends_at": "2026-12-20T23:59:00Z",
        "capacity": 200, "price_minor": 5000, "vat_rate_bps": 1900
    }))).await;
    assert_eq!(s, StatusCode::OK);
    let (s_tkt, b_tkt, _) = send_req(&app, Method::POST, "/api/v3/public/events/gala-2026/checkout", &[], Some(json!({
        "buyer_name": "Clara Guest", "buyer_email": "clara@example.de", "qty": 2, "payment_method": "stripe", "payment_ref": "pi_gala_1"
    }))).await;
    assert_eq!(s_tkt, StatusCode::OK, "ticket checkout: {b_tkt}");
    let qr_url = serde_json::from_str::<Value>(&b_tkt).expect("j")["qr_url"].as_str().expect("qr").to_owned();
    let (s_qr, qr_bytes, _) = send_raw_req_with_cookies(&app, Method::GET, &qr_url, &[], vec![]).await;
    assert_eq!(s_qr, StatusCode::OK);
    assert!(String::from_utf8_lossy(&qr_bytes).starts_with("<svg"));

    // 5. Gate 3: Huly decision import, Media approval gate, Lightspeed + Bluepos + Portal + PMS + OCR SHA3 parity + Compliance Radar
    let huly = json!({ "items": [{ "source_id": "HULY-101", "project_name": "Renovation", "title": "Kitchen Hood Upgrade", "status": "decided", "decision_text": "Approved model X" }] });
    let (s, _, _) = send_req(&app, Method::POST, "/api/v3/decisions/import-huly", &[("cookie", &cookie)], Some(huly.clone())).await;
    assert_eq!(s, StatusCode::OK);
    let _ = send_req(&app, Method::POST, "/api/v3/decisions/import-huly", &[("cookie", &cookie)], Some(huly)).await;
    let (_, dec_b, _) = send_req(&app, Method::GET, "/api/v3/decisions", &[("cookie", &cookie)], None).await;
    assert_eq!(serde_json::from_str::<Value>(&dec_b).expect("j")["decisions"].as_array().expect("a").len(), 1);

    let media_b64 = STANDARD.encode(b"FAKE-JPEG-PHOTO-BYTES-2026");
    let (_, m1_b, _) = send_req(&app, Method::POST, "/api/v3/media", &[("cookie", &cookie)], Some(json!({
        "filename": "hall.jpg", "content_b64": media_b64, "venue_name": "Grand Hall"
    }))).await;
    let m1: Value = serde_json::from_str(&m1_b).expect("m1");
    assert_eq!(m1["inserted"], true);
    assert_eq!(m1["asset"]["published_approved"], false);
    let mid = m1["asset"]["id"].as_u64().expect("mid");
    let (_, m2_b, _) = send_req(&app, Method::POST, "/api/v3/media", &[("cookie", &cookie)], Some(json!({
        "filename": "hall-dup.jpg", "content_b64": media_b64
    }))).await;
    assert_eq!(serde_json::from_str::<Value>(&m2_b).expect("m2")["inserted"], false);

    let (_, sp_b, _) = send_req(&app, Method::POST, "/api/v3/social/posts", &[("cookie", &cookie)], Some(json!({
        "channel": "instagram", "caption": "New season!", "media_asset_id": mid
    }))).await;
    let pid = serde_json::from_str::<Value>(&sp_b).expect("sp")["post"]["id"].as_u64().expect("pid");
    let (s_unapp, _, _) = send_req(&app, Method::POST, &format!("/api/v3/social/posts/{pid}/publish"), &[("cookie", &cookie)], None).await;
    assert_eq!(s_unapp, StatusCode::FORBIDDEN);
    let _ = send_req(&app, Method::POST, &format!("/api/v3/media/{mid}/approve"), &[("cookie", &cookie)], None).await;
    let (s_app, _, _) = send_req(&app, Method::POST, &format!("/api/v3/social/posts/{pid}/publish"), &[("cookie", &cookie)], None).await;
    assert_eq!(s_app, StatusCode::OK);

    // Bridges: Lightspeed + Bluepos + Portal Payout + Legacy PMS + OCR SHA3 parity
    for (uri, body) in [
        ("/api/v3/bridges/lightspeed", json!({ "business_date": "2026-12-09", "venue_name": "Main", "net_19_minor": 100_000, "net_7_minor": 50_000, "cash_minor": 40_000, "card_minor": 132_500 })),
        ("/api/v3/bridges/bluepos", json!({ "z_bon_number": "Z-2026-099", "business_date": "2026-12-09", "venue_name": "Biergarten", "net_19_minor": 80000, "net_7_minor": 20000, "tax_free_tip_minor": 3500 })),
        ("/api/v3/bridges/portal-payout", json!({ "portal_name": "lieferando", "payout_ref": "LP-99", "gross_minor": 20000, "commission_minor": 2800, "net_payout_minor": 17200 })),
        ("/api/v3/bridges/pms", json!({ "bookings": [{ "legacy_id": "HOG-1", "venue_name": "Main", "room_name": "Salon", "title": "Legacy Gala", "contact_name": "Dr. Meyer", "guests": 80, "occ_from": "2027-01-10T16:00:00Z", "occ_until": "2027-01-10T23:00:00Z" }] })),
    ] {
        let (s, b, _) = send_req(&app, Method::POST, uri, &[("cookie", &cookie)], Some(body)).await;
        assert_eq!(s, StatusCode::OK, "bridge {uri}: {b}");
    }

    let (_, ocr_b, _) = send_req(&app, Method::POST, "/api/v3/bridges/ocr-batch", &[("cookie", &cookie)], Some(json!({
        "batch_name": "smb1-scan-2026",
        "offsite_backup_verified": false,
        "files": [{ "filename": "scan_invoice_01.pdf", "content_b64": STANDARD.encode(b"LEGACY-SCAN-BYTES-1"), "ocr_text": "Rechnung Lieferant 19%" }]
    }))).await;
    let ocr_v: Value = serde_json::from_str(&ocr_b).expect("ocr");
    assert_eq!(ocr_v["report"]["parity_verified"], true);
    assert_eq!(ocr_v["report"]["source_safe_to_delete"], false);

    // Compliance Radar + L12 Contract Traps + L13 Entity vs Personal Leases
    let (_, c_b, _) = send_req(&app, Method::POST, "/api/v3/compliance/contracts", &[("cookie", &cookie)], Some(json!({
        "vendor_name": "Portal AG", "contract_title": "Listing", "category": "portal",
        "auto_renew": true, "notice_days": 90, "has_avv": false, "clauses_text": "Exklusivitaet und Vertragsstrafe bei Kuendigung"
    }))).await;
    let flags = serde_json::from_str::<Value>(&c_b).expect("c")["contract"]["trap_flags"].as_array().expect("f").len();
    assert!(flags >= 3, "expected >=3 L12 traps: {c_b}");

    let _ = send_req(&app, Method::POST, "/api/v3/compliance/leases", &[("cookie", &cookie)], Some(json!({
        "owner_scope": "personal_sole_trader", "property_name": "Private Holding Loft", "landlord_name": "Vermieter A", "monthly_rent_minor": 180_000
    }))).await;
    let (_, radar_b, _) = send_req(&app, Method::GET, "/api/v3/compliance/radar", &[("cookie", &cookie)], None).await;
    assert!(radar_b.contains("L10-L11") && radar_b.contains("L12") && radar_b.contains("L13"));

    let ver = state.pool.read(StateraDb::verify_all).expect("verify");
    assert!(ver.ok, "final Phase 2 verify failed: {:?}", ver.issues);
    assert_eq!(ver.total_debit_minor, ver.total_credit_minor);
}

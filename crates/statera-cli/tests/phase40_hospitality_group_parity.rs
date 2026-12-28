//! Phase 40 (`v0.17.0`) Multi-Venue Hospitality Group Parity End-to-End Integration Tests:
//! Verifies all 13 hospitality-group capabilities across a 4-entity German group
//! (Co.1 100% Venue Ops, Co.2 100% Catering & Bistro, Co.3 29% Minority Associate walled off,
//! Co.4 Sole-Trader Property Estate) through real `SQLite` WAL + Axum HTTP endpoints.

mod common;

use std::collections::BTreeMap;

use axum::Router;
use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_core::security::ConsolidationMode;
use statera_store::db::StateraDb;
use statera_store::slice8::BulkVenueSpaceSpec;
use statera_store::slice9::{ContactMetaRow, FiscalMode, NewBanquetBooking};

use common::{TempWorkspace, passkey_login_cookie, send_raw_req_with_cookies, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw }))
}

async fn boot_group_app(tag: &str) -> (Router, AppState, String, TempWorkspace, (u64, u64, u64)) {
    let ws = TempWorkspace::new(tag);
    let ids = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@nordsee.example", "Group Owner", Role::Owner, None, &[1])
            .expect("owner");
        seed_4_entity_group(&mut db)
    };
    let st = AppState::open(
        ws.db_path.clone(),
        "phase40-test-webhook-secret-0123456789abcdef".to_owned(),
        FiscalMode::DeProd,
        false,
    )
    .expect("open state");
    let app = build_router(st.clone());
    let owner_cookie = passkey_login_cookie(&app, &ws.db_path, "owner@nordsee.example", Some(1)).await;
    (app, st, owner_cookie, ws, ids)
}

fn seed_4_entity_group(db: &mut StateraDb) -> (u64, u64, u64) {
    db.set_company_module(1, "banquet-events", true, false).expect("mod bq");
    db.set_company_module(1, "hospitality-pos", true, false).expect("mod pos");
    db.set_company_module(1, "reservations-host", true, false).expect("mod res");
    db.set_company_module(1, "delivery-aggregators", true, false).expect("mod del");
    db.set_company_module(1, "projects-field", true, false).expect("mod prj");
    let _ = db.update_company_letterhead(
        1, "Seepromenade 10", "13507", "+49 30 5550100", "events@nordsee-gastro.example",
        "HRB 90001 B", "Erika Beispiel", "Amtsgericht Charlottenburg",
    );
    let _ = db.update_company_profile(
        1, "Nordsee Event GmbH", "GmbH", "DE299111222", "DE89370400440532013001", "Berlin",
    );
    let _ = db.update_company_tax_ids(1, "12345", "40311", "30/111/22222");

    let co2 = db.upsert_company_entity(
        "Nordsee Catering GmbH", "GmbH", "DE299111333", "DE89370400440532013002",
        "Berlin", ConsolidationMode::ControlledFull, 10_000,
    ).expect("co2");
    db.set_company_module(co2.id, "banquet-events", true, false).expect("co2 bq");
    let _ = db.update_company_letterhead(
        co2.id, "Alt-Moabit 10", "10559", "+49 30 5550200", "catering@nordsee-gastro.example",
        "HRB 90002 B", "Erika Beispiel", "Amtsgericht Charlottenburg",
    );

    let co3 = db.upsert_company_entity(
        "South Kitchen Associate GmbH", "GmbH", "DE299111444", "DE89370400440532013003",
        "Berlin", ConsolidationMode::EquityExcluded, 2_900,
    ).expect("co3");
    let co4 = db.upsert_company_entity(
        "Erika Beispiel Einzelunternehmen", "Einzelunternehmen", "DE299111555", "DE89370400440532013004",
        "Berlin", ConsolidationMode::StandalonePersonal, 10_000,
    ).expect("co4");
    (co2.id, co3.id, co4.id)
}

#[tokio::test]
async fn phase40_banquet_pms_migration_subfunctions_beo_audiences_clone_and_archive_e2e() {
    let (app, st, owner_ck, _ws, (co2_id, _co3_id, _co4_id)) = boot_group_app("p40_bq").await;
    let owner_hdr = [("cookie", owner_ck.as_str())];

    // Gap #6 & #9: Bulk room master seeding with m², seating capacity matrix & explicit combo blocks
    let bulk_body = json!({
        "spaces": [
            {
                "venue_name": "Lakeside House",
                "room_name": "Grand Ballroom",
                "capacity_seated": 500,
                "capacity_standing": 750,
                "area_sqm": 620.5,
                "capacity_by_seating": { "bankett": 450, "parlament": 260, "u_form": 90, "theater": 600, "stehempfang": 750 },
                "blocks_rooms": []
            },
            {
                "venue_name": "Lakeside House",
                "room_name": "Gallery Wing",
                "capacity_seated": 180,
                "capacity_standing": 240,
                "area_sqm": 210.0,
                "capacity_by_seating": { "bankett": 160, "parlament": 110, "stehempfang": 240 },
                "blocks_rooms": []
            },
            {
                "venue_name": "Lakeside House",
                "room_name": "Full Upper Deck",
                "capacity_seated": 680,
                "capacity_standing": 950,
                "area_sqm": 830.5,
                "capacity_by_seating": { "bankett": 610, "stehempfang": 950 },
                "blocks_rooms": ["Grand Ballroom", "Gallery Wing"]
            },
            {
                "venue_name": "Lakeside House",
                "room_name": "Garden Cafe",
                "capacity_seated": 60,
                "capacity_standing": 90,
                "area_sqm": 95.0,
                "capacity_by_seating": { "bankett": 50, "u_form": 30, "stehempfang": 90 },
                "blocks_rooms": []
            }
        ]
    });
    let (st_bulk, bulk_raw, _) = send_req(&app, Method::POST, "/api/v3/venues/spaces/bulk", &owner_hdr, Some(bulk_body)).await;
    assert_eq!(st_bulk, StatusCode::OK, "bulk spaces failed: {bulk_raw}");

    // Gap #1: Lossless idempotent PMS banquet JSON migration (historical + active + real contact link)
    let pms_json = json!([
        {
            "va_number": "VA-2025-100", "venue_name": "Lakeside House", "room_name": "Grand Ballroom",
            "title": "Annual Winter Gala 2025", "contact_name": "Dr. Clara Lindner",
            "contact_email": "clara@lindner-berlin.example", "guests": 220,
            "occ_from": "2025-11-15T12:00", "occ_until": "2025-11-15T23:30",
            "event_start": "2025-11-15T18:00", "event_end": "2025-11-15T23:00",
            "state": "abgeschlossen", "seating_style": "bankett", "notes": "Completed historical gala"
        },
        {
            "va_number": "VA-2027-500", "venue_name": "Lakeside House", "room_name": "Grand Ballroom",
            "title": "Summer Summit 2027", "contact_name": "Jonas Weber", "contact_email": "weber@summit.example",
            "guests": 300, "occ_from": "2027-06-20T12:00", "occ_until": "2027-06-20T23:00",
            "event_start": "2027-06-20T16:00", "event_end": "2027-06-20T22:30",
            "state": "bestaetigt", "seating_style": "parlament",
            "deposit_minor": 450_000, "deposit_due_date": "2027-05-01",
            "deposit_payment_method": "ueberweisung", "lead_portal_source": "event_inc",
            "run_of_show_json": "[{\"time\":\"14:00\",\"room\":\"Garden Cafe\",\"activity\":\"Sektempfang\",\"department\":\"service\"},{\"time\":\"18:30\",\"room\":\"Grand Ballroom\",\"activity\":\"3-Gang Dinner\",\"department\":\"küche\"},{\"time\":\"16:00\",\"room\":\"Grand Ballroom\",\"activity\":\"Line-Array Soundcheck\",\"department\":\"technik\"}]",
            "menu_spec_json": "{\"courses\":[{\"name\":\"Spargelcremesuppe\",\"portions\":300},{\"name\":\"Zanderfilet\",\"portions\":260}],\"dietary\":{\"vegan\":25,\"vegetarian\":15,\"halal\":10,\"gluten_free\":5,\"allergens_note\":\"2x Nussallergie\"},\"beverages\":\"Getränkepauschale Klassik\"}",
            "av_equipment_json": "[{\"item\":\"Funkmikrofon\",\"qty\":2,\"notes\":\"Bühne\"}]",
            "notes": "Keynote + dinner"
        }
    ]);
    let (st_imp1, raw_imp1, _) = send_raw_req_with_cookies(
        &app, Method::POST, "/api/v3/banquet/import?format=json&source_model=pms_banquet",
        &owner_hdr, pms_json.to_string().into_bytes(),
    ).await;
    let imp1_s = String::from_utf8_lossy(&raw_imp1);
    assert_eq!(st_imp1, StatusCode::OK, "pms import failed: {imp1_s}");
    let imp1_j = parse_j(&imp1_s);
    assert_eq!(imp1_j["report"]["created"].as_u64(), Some(2));
    assert_eq!(imp1_j["report"]["contacts_linked"].as_u64(), Some(2));

    // Re-running exact same migration MUST be 100% idempotent (0 created, 2 updated)!
    let (st_imp2, raw_imp2, _) = send_raw_req_with_cookies(
        &app, Method::POST, "/api/v3/banquet/import?format=json&source_model=pms_banquet",
        &owner_hdr, pms_json.to_string().into_bytes(),
    ).await;
    assert_eq!(st_imp2, StatusCode::OK);
    let imp2_j = parse_j(&String::from_utf8_lossy(&raw_imp2));
    assert_eq!(imp2_j["report"]["created"].as_u64(), Some(0));
    assert_eq!(imp2_j["report"]["updated"].as_u64(), Some(2));

    // Verify combo-room explicit blocks_rooms guard across entities (Co.2 booking Full Upper Deck clashes with Co.1 Grand Ballroom!)
    let combo_clash = st.pool.write(|db| {
        db.upsert_venue_spaces_bulk(co2_id, &[BulkVenueSpaceSpec {
            venue_name: "Lakeside House".to_owned(), room_name: "Full Upper Deck".to_owned(),
            capacity_seated: 680, capacity_standing: 950, notes: String::new(),
            area_sqm: 830.5, capacity_by_seating: BTreeMap::new(),
            blocks_rooms: vec!["Grand Ballroom".to_owned(), "Gallery Wing".to_owned()],
        }])?;
        db.create_banquet_booking(co2_id, &NewBanquetBooking {
            venue_name: "Lakeside House".to_owned(), room_name: "Full Upper Deck".to_owned(),
            title: "Cross-Entity Combo Clash".to_owned(), contact_id: None, opportunity_id: None,
            contact_name: "Other".to_owned(), event_type: "Gala".to_owned(), guests: 400,
            occ_from: "2027-06-20T14:00".to_owned(), occ_until: "2027-06-20T20:00".to_owned(),
            event_start: String::new(), event_end: String::new(), state: "bestaetigt".to_owned(),
            option_expires_at: String::new(), notes: String::new(),
        })
    });
    assert!(combo_clash.is_err(), "explicit blocks_rooms combo must block cross-entity overlap");

    // Locate VA-2027-500 booking ID & verify auto-deadlines + portal clawback warning
    let (st_srch, raw_srch, _) = send_req(&app, Method::GET, "/api/v3/banquet/search?include_inactive=true", &owner_hdr, None).await;
    assert_eq!(st_srch, StatusCode::OK, "search failed: {raw_srch}");
    let search_all = parse_j(&raw_srch);
    let bookings = search_all["bookings"].as_array().expect("arr");
    let active_bk = bookings.iter().find(|b| b["va_number"] == "VA-2027-500").expect("va500");
    let bk_id = active_bk["id"].as_u64().expect("id");
    assert_eq!(active_bk["cancel_free_until"].as_str(), Some("2027-05-20"));
    assert_eq!(active_bk["headcount_deadline"].as_str(), Some("2027-06-06"));
    assert_ne!(active_bk["portal_clawback_warning"].as_str().unwrap_or(""), "");

    // Gap #2: Add multi-room sub-function (`Unterveranstaltung`) in Garden Cafe (80 > u_form 30 triggers warning)
    let (st_sf, raw_sf, _) = send_req(
        &app, Method::POST, &format!("/api/v3/banquet/bookings/{bk_id}/sub-functions"), &owner_hdr,
        Some(json!({
            "venue_name": "Lakeside House",
            "room_name": "Garden Cafe",
            "title": "Sektempfang",
            "guests": 80,
            "seating_style": "u_form",
            "occ_from": "2027-06-20T13:30",
            "occ_until": "2027-06-20T16:00",
            "state": "bestaetigt"
        })),
    ).await;
    assert_eq!(st_sf, StatusCode::OK, "sub-function failed: {raw_sf}");
    let sf_j = parse_j(&raw_sf);
    assert_eq!(sf_j["booking"]["parent_event_id"].as_u64(), Some(bk_id));
    assert_eq!(sf_j["booking"]["va_number"].as_str(), Some("VA-2027-500"));
    assert!(
        sf_j["capacity_warning"].as_str().is_some_and(|w| w.contains("80") && w.contains("30")),
        "expected u_form over-capacity warning: {raw_sf}"
    );

    // Gap #4: Attach a venue-scoped sales order so Customer BEO shows EUR while Kitchen BEO strips EUR
    let (st_ord, raw_ord, _) = send_req(
        &app, Method::POST, "/api/v2/orders/multiline", &owner_hdr,
        Some(json!({
            "reference": "BQ-500-2027",
            "buyer_name": "Jonas Weber",
            "buyer_vat": "",
            "venue_name": "Lakeside House",
            "lines": [{ "description": "Summit Dinner Paket", "qty": 300, "unit_net_minor": 6500, "vat_rate_bps": 700, "discount_bps": 0 }]
        })),
    ).await;
    assert_eq!(st_ord, StatusCode::OK, "order failed: {raw_ord}");
    let oid = parse_j(&raw_ord)["order"]["id"].as_u64().expect("oid");
    let (st_ext, raw_ext, _) = send_req(
        &app, Method::POST, &format!("/api/v3/banquet/bookings/{bk_id}/extended"), &owner_hdr,
        Some(json!({ "sales_order_id": oid })),
    ).await;
    assert_eq!(st_ext, StatusCode::OK, "ext failed: {raw_ext}");

    // Gap #3 & #8: Role-Specific DIN 5008 BEO PDFs (Customer shows EUR; Kitchen strips EUR!)
    let (cust_beo_st, beo_cust, _) = send_raw_req_with_cookies(
        &app, Method::GET, &format!("/api/v2/banquet/bookings/{bk_id}/beo.pdf?audience=customer"), &owner_hdr, Vec::new(),
    ).await;
    let (kit_beo_st, beo_kit, _) = send_raw_req_with_cookies(
        &app, Method::GET, &format!("/api/v2/banquet/bookings/{bk_id}/beo.pdf?audience=kitchen"), &owner_hdr, Vec::new(),
    ).await;
    assert_eq!(cust_beo_st, StatusCode::OK);
    assert_eq!(kit_beo_st, StatusCode::OK);
    assert!(beo_cust.starts_with(b"%PDF-1.7"));
    assert!(beo_kit.starts_with(b"%PDF-1.7"));
    assert_ne!(beo_cust, beo_kit, "customer and kitchen BEO PDFs must differ (prices stripped for kitchen)");

    // Gap #8: Kitchen Prep Sheet JSON + PDF (`Küchen-Sammelliste`)
    let (st_kp, raw_kp, _) = send_req(&app, Method::GET, "/api/v3/banquet/kitchen-prep?from=2027-06-20&to=2027-06-20", &owner_hdr, None).await;
    assert_eq!(st_kp, StatusCode::OK, "kp failed: {raw_kp}");
    let kp_j = parse_j(&raw_kp);
    assert_eq!(kp_j["report"]["total_vegan"].as_u64(), Some(25));
    assert_eq!(kp_j["report"]["dish_totals"]["Spargelcremesuppe"].as_u64(), Some(300));
    let (st_kpp, kp_pdf, _) = send_raw_req_with_cookies(
        &app, Method::GET, "/api/v3/banquet/kitchen-prep.pdf?from=2027-06-20&to=2027-06-20", &owner_hdr, Vec::new(),
    ).await;
    assert_eq!(st_kpp, StatusCode::OK);
    assert!(kp_pdf.starts_with(b"%PDF-1.7"));

    // Gap #7: 1-Click Clone Event (clones parent + sub-function to next year!)
    let (st_cl, raw_cl, _) = send_req(
        &app, Method::POST, &format!("/api/v3/banquet/bookings/{bk_id}/clone"), &owner_hdr,
        Some(json!({ "target_date": "2028-06-20", "title": "Summer Summit 2028", "include_sub_functions": true, "state": "option" })),
    ).await;
    assert_eq!(st_cl, StatusCode::OK, "clone failed: {raw_cl}");
    let clone_j = parse_j(&raw_cl);
    assert_eq!(clone_j["count"].as_u64(), Some(2));
    assert_eq!(clone_j["booking"]["cancel_free_until"].as_str(), Some("2028-05-20"));

    // Gap #5: Past-Events Archive filter & Filtered Excel + CSV exports
    let (st_past, raw_past, _) = send_req(
        &app, Method::GET, "/api/v3/banquet/search?from=2025-01-01&to=2025-12-31&include_inactive=true&state=abgeschlossen",
        &owner_hdr, None,
    ).await;
    assert_eq!(st_past, StatusCode::OK);
    assert_eq!(parse_j(&raw_past)["count"].as_u64(), Some(1));

    let (st_csv, csv_bytes, _) = send_raw_req_with_cookies(
        &app, Method::GET, "/api/v3/export/banquet.csv?from=2025-01-01&to=2025-12-31&include_inactive=true", &owner_hdr, Vec::new(),
    ).await;
    assert_eq!(st_csv, StatusCode::OK);
    let csv_s = String::from_utf8_lossy(&csv_bytes);
    assert!(csv_s.contains("VA-2025-100") && !csv_s.contains("VA-2027-500"));

    let (st_xlsx, xlsx_bytes, _) = send_raw_req_with_cookies(
        &app, Method::GET, "/api/v3/export/banquet.xlsx?from=2027-06-01&to=2027-06-30", &owner_hdr, Vec::new(),
    ).await;
    assert_eq!(st_xlsx, StatusCode::OK);
    assert!(xlsx_bytes.starts_with(b"PK"));
}

#[tokio::test]
async fn phase40_catering_sammelrechnung_leitweg_doclinks_venue_substitute_bridges_and_menu_e2e() {
    let (app, st, owner_ck, ws, (_co2_id, co3_id, _co4_id)) = boot_group_app("p40_ops").await;
    let owner_hdr = [("cookie", owner_ck.as_str())];

    // Gap #7: B2G Leitweg-ID (BT-10) on CRM contact + Recurring Catering Series + Monthly Sammelrechnung
    let c_id = st.pool.write(|db| {
        let c = db.upsert_crm_contact(1, "Federal Press Office", "billing@press-office.example", "+4930111", "direct", None)?;
        db.upsert_contact_meta(&ContactMetaRow {
            contact_id: c.id, lead_score: 90, segment: "b2g".to_owned(),
            company_name: "Federal Press Office".to_owned(), preferred_venue: "Lakeside House".to_owned(),
            notes: String::new(),
            custom_fields_json: r#"{"street":"Dorotheenstr. 84","city":"Berlin","postal_code":"10117"}"#.to_owned(),
        })?;
        Ok(c.id)
    }).expect("contact");
    let (st_lw, raw_lw, _) = send_req(
        &app, Method::POST, &format!("/api/v3/crm/contacts/{c_id}/leitweg"), &owner_hdr,
        Some(json!({ "leitweg_id": "991-01234-56" })),
    ).await;
    assert_eq!(st_lw, StatusCode::OK, "leitweg failed: {raw_lw}");

    let (series_st, series_raw, _) = send_req(
        &app, Method::POST, "/api/v3/catering/series", &owner_hdr,
        Some(json!({
            "contact_id": c_id, "buyer_name": "Federal Press Office", "venue_name": "Lakeside House",
            "title": "Visitor Group Lunch", "default_unit_net_minor": 1850, "vat_rate_bps": 700
        })),
    ).await;
    assert_eq!(series_st, StatusCode::OK, "series failed: {series_raw}");
    let sid = parse_j(&series_raw)["series"]["id"].as_u64().expect("sid");
    for (dt, hc, status) in [("2027-02-04", 42, "completed"), ("2027-02-11", 55, "completed"), ("2027-02-18", 30, "cancelled")] {
        let (del_st, del_raw, _) = send_req(
            &app, Method::POST, &format!("/api/v3/catering/series/{sid}/deliveries"), &owner_hdr,
            Some(json!({ "delivery_date": dt, "headcount": hc, "status": status })),
        ).await;
        assert_eq!(del_st, StatusCode::OK, "delivery failed: {del_raw}");
    }
    let (sammel_st, sammel_raw, _) = send_req(
        &app, Method::POST, &format!("/api/v3/catering/series/{sid}/sammelrechnung"), &owner_hdr,
        Some(json!({ "period_from": "2027-02-01", "period_to": "2027-02-28", "reference": "SR-2027-02" })),
    ).await;
    assert_eq!(sammel_st, StatusCode::OK, "sammelrechnung failed: {sammel_raw}");
    let sammel_j = parse_j(&sammel_raw);
    assert_eq!(sammel_j["result"]["deliveries_invoiced"].as_u64(), Some(2), "cancelled delivery MUST NOT be billed");
    assert_eq!(sammel_j["result"]["total_headcount"].as_u64(), Some(97));
    let sr_oid = sammel_j["result"]["order"]["id"].as_u64().expect("oid");
    let xrech_xml = st.pool.read(|db| {
        let ext = statera_cli::fiscal_api::build_order_invoice_extended(db, 1, sr_oid)?.expect("ext");
        Ok(statera_store::german::render_xrechnung_ubl_extended(&ext))
    }).expect("xr");
    assert!(xrech_xml.contains("<cbc:BuyerReference>991-01234-56</cbc:BuyerReference>"), "XRechnung BT-10 must carry Leitweg-ID");

    // Gap #10 & #11: Venue-scoped temporary 2-month substitute Manager — quotes own venue order, uses InkOverlay,
    // downloads booking-linked doc, and automatically locks out when access_expires_at elapses!
    let bk_id = st.pool.write(|db| {
        Ok(db.create_banquet_booking(1, &NewBanquetBooking {
            venue_name: "Lakeside House".to_owned(), room_name: "Garden Cafe".to_owned(),
            title: "Substitute Managed Event".to_owned(), contact_id: Some(c_id), opportunity_id: None,
            contact_name: "Anna".to_owned(), event_type: "Dinner".to_owned(), guests: 40,
            occ_from: "2027-07-01T17:00".to_owned(), occ_until: "2027-07-01T22:00".to_owned(),
            event_start: String::new(), event_end: String::new(), state: "option".to_owned(),
            option_expires_at: String::new(), notes: String::new(),
        })?.id)
    }).expect("bk");

    let (st_up, raw_up, _) = send_raw_req_with_cookies(
        &app, Method::POST,
        &format!("/api/v2/docs/upload?filename=signed-contract.txt&linked_booking_id={bk_id}&linked_contact_id={c_id}"),
        &owner_hdr, b"Signed banquet contract Lakeside House".to_vec(),
    ).await;
    let up_s = String::from_utf8_lossy(&raw_up);
    assert_eq!(st_up, StatusCode::OK, "upload failed: {up_s}");
    let up_j = parse_j(&up_s);
    let doc_id = up_j["result"]["document"]["id"].as_u64().expect("doc_id");
    assert_eq!(up_j["result"]["document"]["linked_booking_id"].as_u64(), Some(bk_id));
    assert_eq!(up_j["result"]["document"]["linked_contact_id"].as_u64(), Some(c_id));

    st.pool.write(|db| {
        let venues = vec!["Lakeside House".to_owned()];
        db.create_passkey_invite(1, "sub.mgr@nordsee.example", "Substitute Manager", Role::Manager, &[1], &venues, "owner@nordsee.example", 48)?;
        let future = (Utc::now() + Duration::days(60)).to_rfc3339();
        db.set_user_access_expires_at("sub.mgr@nordsee.example", &future)?;
        Ok(())
    }).expect("sub invite");
    let sub_ck = passkey_login_cookie(&app, &ws.db_path, "sub.mgr@nordsee.example", Some(1)).await;
    let sub_hdr = [("cookie", sub_ck.as_str())];

    let (st_qt, _, _) = send_raw_req_with_cookies(
        &app, Method::GET, &format!("/api/v2/banquet/bookings/{bk_id}/quote.pdf?order_id={sr_oid}"), &sub_hdr, Vec::new(),
    ).await;
    assert_eq!(st_qt, StatusCode::OK, "venue-scoped substitute must render quote.pdf for own venue order");

    let (st_ink_ok, raw_ink_ok, _) = send_req(
        &app, Method::POST, "/api/v3/ink/venue:Lakeside%20House:banquet", &sub_hdr,
        Some(json!({ "strokes_json": "[]" })),
    ).await;
    assert_eq!(st_ink_ok, StatusCode::OK, "venue-scoped ink failed: {raw_ink_ok}");

    let (st_ink_deny, _, _) = send_req(
        &app, Method::POST, "/api/v3/ink/venue:Other%20Venue:banquet", &sub_hdr,
        Some(json!({ "strokes_json": "[]" })),
    ).await;
    assert_eq!(st_ink_deny, StatusCode::FORBIDDEN);

    let (st_bd, raw_bd, _) = send_req(&app, Method::GET, &format!("/api/v3/banquet/bookings/{bk_id}/documents"), &sub_hdr, None).await;
    assert_eq!(st_bd, StatusCode::OK, "booking docs failed: {raw_bd}");
    assert_eq!(parse_j(&raw_bd)["documents"].as_array().map(Vec::len), Some(1));

    let (st_df, _, _) = send_raw_req_with_cookies(&app, Method::GET, &format!("/api/v2/docs/{doc_id}/file"), &sub_hdr, Vec::new()).await;
    assert_eq!(st_df, StatusCode::OK);

    // Expiring access_expires_at immediately revokes access for the temporary substitute!
    let past = (Utc::now() - Duration::minutes(5)).to_rfc3339();
    let (st_exp, raw_exp, _) = send_req(
        &app, Method::POST, "/api/v3/auth/staff/expiry", &owner_hdr,
        Some(json!({ "email": "sub.mgr@nordsee.example", "access_expires_at": past })),
    ).await;
    assert_eq!(st_exp, StatusCode::OK, "expiry failed: {raw_exp}");
    let (st_locked, _, _) = send_req(&app, Method::GET, &format!("/api/v3/banquet/bookings/{bk_id}/documents"), &sub_hdr, None).await;
    assert_eq!(st_locked, StatusCode::UNAUTHORIZED);

    // Gap #12: Native till/POS/portal file parsers (Lightspeed CSV on 29% Co.3, Portal payout CSV, Reservation email)
    let ls_csv = "Date;Location;Net 19%;Net 7%;Cash;Card\n2027-02-15;Mitte Kitchen;100,00;200,00;133,00;200,00\n";
    let ls_items = statera_store::bridges::parse_lightspeed_daily_csv(ls_csv, "Mitte Kitchen").expect("ls");
    st.pool.write(|db| { db.import_lightspeed_daily_gl(co3_id, &ls_items[0])?; Ok(()) }).expect("co3_gl");

    let (st_po, raw_po, _) = send_raw_req_with_cookies(
        &app, Method::POST, "/api/v3/bridges/import/portal-payout?portal=wolt",
        &owner_hdr, b"Payout Ref;Gross;Commission;Net\nWLT-2027-02;500,00;100,00;400,00\n".to_vec(),
    ).await;
    assert_eq!(st_po, StatusCode::OK, "portal payout failed: {}", String::from_utf8_lossy(&raw_po));

    let (st_rem, raw_rem, _) = send_req(
        &app, Method::POST, "/api/v3/bridges/import/reservation-email", &owner_hdr,
        Some(json!({
            "raw_email": "From: leads@event-inc.de\nSubject: Neue Event-Inc Anfrage 2027-08-12\nName: Max Mustermann\nE-Mail: max@example.de\nPersonen: 65\nUhrzeit: 18:00\nHinweis: Provision & Exklusiv clause",
            "default_venue": "Lakeside House",
            "default_room": "Garden Cafe"
        })),
    ).await;
    assert_eq!(st_rem, StatusCode::OK, "res email failed: {raw_rem}");
    let res_em = parse_j(&raw_rem);
    assert_eq!(res_em["kind"].as_str(), Some("banquet_enquiry"));
    assert_ne!(res_em["booking"]["portal_clawback_warning"].as_str().unwrap_or(""), "");

    // Gap #13: Single-source bilingual menu (DE/EN) + 14 EU Allergens (A-N) + 15 German LMZDV Additives (1-15) + Public JSON/HTML/PDF
    let (menu_add_st, menu_add_raw, _) = send_req(
        &app, Method::POST, "/api/v3/menu/items/extended", &owner_hdr,
        Some(json!({
            "venue_name": "Lakeside House", "category": "Hauptgerichte",
            "name": "Wiener Schnitzel", "name_de": "Wiener Schnitzel vom Kalb", "name_en": "Viennese Veal Schnitzel",
            "desc_de": "Mit Kartoffel-Gurkensalat", "desc_en": "Served with warm potato-cucumber salad",
            "price_minor": 2690, "dining_mode": "dine_in",
            "allergen_codes": ["A", "C", "G"], "additive_codes": ["2", "3"], "dietary_tags": ["classic"]
        })),
    ).await;
    assert_eq!(menu_add_st, StatusCode::OK, "menu add failed: {menu_add_raw}");

    let (json_menu_st, json_menu_raw, _) = send_req(&app, Method::GET, "/api/public/menu/Lakeside%20House?lang=en&format=json", &[], None).await;
    assert_eq!(json_menu_st, StatusCode::OK, "menu json failed: {json_menu_raw}");
    let pub_json = parse_j(&json_menu_raw);
    assert_eq!(pub_json["items"][0]["display_name"].as_str(), Some("Viennese Veal Schnitzel"));
    assert_eq!(pub_json["allergen_legend"].as_array().map(Vec::len), Some(14));
    assert_eq!(pub_json["additive_legend"].as_array().map(Vec::len), Some(15));

    let (html_menu_st, html_menu_raw, _) = send_req(&app, Method::GET, "/api/public/menu/Lakeside%20House?lang=de&format=html", &[], None).await;
    assert_eq!(html_menu_st, StatusCode::OK);
    assert!(html_menu_raw.contains("Wiener Schnitzel vom Kalb") && html_menu_raw.contains("Zusatzstoffe"));

    let (pdf_menu_st, pub_pdf, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/public/menu/Lakeside%20House?lang=de&format=pdf", &[], Vec::new()).await;
    assert_eq!(pdf_menu_st, StatusCode::OK);
    assert!(pub_pdf.starts_with(b"%PDF-1.7"));

    // Final GoBD & Ledger verification across all 4 entities
    let v = st.pool.read(StateraDb::verify_all).expect("verify");
    assert!(v.ok, "verify_all issues: {:?}", v.issues);
}

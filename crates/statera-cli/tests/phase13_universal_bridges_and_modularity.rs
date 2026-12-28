//! Phase 13 Exit Gates — Hospitality Adoption & Universal DHH x Omarchy Modularity:
//! 1. Branded DIN 5008 BEO PDF (`/Helvetica-Bold` + DIN fold marks) & 3-mode Banquet Quote PDF
//!    (`itemized` / `grouped` / `lump_sum`, `ZUGFeRD` 2.3 + EPC `GiroCode` QR).
//! 2. Ring-3 `AqBanking` / Hibiscus German Banking Bridge (`BankRailKind::AqBankingBridge`):
//!    HMAC-signed transaction sync + Passkey step-up gated SEPA `pain.001` dispatch.
//! 3. Reservations / Reserve-with-Google hybrid external sync (`/api/v3/reservations/external-sync`):
//!    idempotent dedupe + cancellation sync while preserving Google Maps Reserve traffic.
//! 4. Universal Organization Modularity (`ngo-verein-de` + SKR42, `university-lab-de` + Drittmittel,
//!    `community-custom`, declarative `route_labels` vocabulary overlays, and Omarchy workflow recipes).

mod common;

use std::path::PathBuf;

use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::IntoResponse as _;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::omarchy_workflows::parse_omarchy_workflow_toml;
use statera_pqc::verify_hmac_sha256_hex;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase13_universal_bridges_and_modularity() {
    let ws = TempWorkspace::new("p13-universal-hosp");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("bp@finanzamt.de", "Pruefer", Role::Betriebspruefer, None, &[1])
            .expect("bp user");
    }
    let secret = "sec-p13-bridge".to_owned();
    let state = AppState::open(ws.db_path.clone(), secret.clone(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let bp_ck = passkey_login_cookie(&app, &ws.db_path, "bp@finanzamt.de", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];
    let bp_hdr = [("cookie", bp_ck.as_str())];

    // 1. Branded DIN 5008 BEO PDF + 3-mode Banquet Quote PDF (Itemized, Grouped, LumpSum)
    let bookings = StateraDb::open(&ws.db_path).expect("bks").list_banquet_bookings(1).expect("list");
    let bk_id = bookings.first().expect("seeded booking").id;

    let (beo_st, beo_body, _) = send_req(&app, Method::GET, &format!("/api/v2/banquet/bookings/{bk_id}/beo.pdf"), &owner_hdr, None).await;
    assert_eq!(beo_st, StatusCode::OK);
    assert!(beo_body.starts_with("%PDF-1.7"), "BEO must be valid DIN 5008 PDF 1.7");
    assert!(beo_body.contains("/BaseFont /AAAAAA+LiberationSans"), "BEO must embed LiberationSans TrueType font");
    assert!(beo_body.contains("Statera DIN 5008 BEO Engine"), "BEO must carry DIN 5008 producer metadata");

    for mode in ["itemized", "grouped", "lump_sum"] {
        let (q_st, q_body, _) = send_req(
            &app, Method::GET, &format!("/api/v2/banquet/bookings/{bk_id}/quote.pdf?mode={mode}"),
            &owner_hdr, None,
        ).await;
        assert_eq!(q_st, StatusCode::OK, "quote.pdf?mode={mode} failed");
        assert!(q_body.starts_with("%PDF-1."), "quote.pdf must be valid PDF");
        assert!(!q_body.contains("factur-x.xml"), "§ 14c UStG: quote.pdf (ANG-*) must NOT embed EN 16931 invoice factur-x.xml");
    }
    assert_eq!(
        send_req(&app, Method::GET, &format!("/api/v2/banquet/bookings/{bk_id}/quote.pdf"), &bp_hdr, None).await.0,
        StatusCode::FORBIDDEN,
        "Betriebspruefer must NOT access commercial banquet quotes"
    );

    // 2. Ring-3 AqBanking / Hibiscus Bridge (HMAC verified fetch + Passkey-gated SEPA dispatch)
    let sec_srv = secret.clone();
    let mock_bridge = Router::new().route(
        "/",
        post(move |headers: HeaderMap, body: Bytes| {
            let sec = sec_srv.clone();
            async move {
                let sig = headers.get("x-statera-signature").and_then(|v| v.to_str().ok()).unwrap_or("");
                if !verify_hmac_sha256_hex(sec.as_bytes(), &body, sig) {
                    return (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false }))).into_response();
                }
                let req: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
                if req["action"] == "sepa_transfer" {
                    return (StatusCode::OK, Json(json!({ "ok": true, "queued": true, "bridge": "aqbanking-mock" }))).into_response();
                }
                (StatusCode::OK, Json(json!({
                    "ok": true,
                    "bridge": "aqbanking-mock",
                    "transactions": {
                        "booked": [{
                            "transactionId": "aqb-commerzbank-2027-01",
                            "bookingDate": "2027-01-14",
                            "transactionAmount": { "amount": "4500.00", "currency": "EUR" },
                            "remittanceInformationUnstructured": "Anzahlung Hochzeit Lindenhof Seesaal"
                        }]
                    }
                }))).into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind mock bridge");
    let bridge_addr = listener.local_addr().expect("local addr");
    let bridge_task = tokio::spawn(async move { let _ = axum::serve(listener, mock_bridge).await; });

    let (rail_st, rail_b, _) = send_req(
        &app, Method::POST, "/api/v3/banking/rails", &owner_hdr,
        Some(json!({
            "account_label": "Commerzbank Hauptkonto (AqBanking)",
            "iban": "DE89370400440532013000",
            "bic": "COBADEFFXXX",
            "rail_kind": "aqbanking_bridge",
            "endpoint": format!("http://{bridge_addr}/"),
            "bank_code": "10040000",
            "user_id": "demo-cbk",
            "config_json": "{\"product_id\":\"DK-STATERA-TEST\"}"
        })),
    ).await;
    assert_eq!(rail_st, StatusCode::OK, "{rail_b}");
    let rail_id = serde_json::from_str::<Value>(&rail_b).expect("rail")["rail"]["id"].as_u64().expect("rail id");

    let (sync_st, sync_b, _) = send_req(&app, Method::POST, &format!("/api/v3/banking/rails/{rail_id}/sync"), &owner_hdr, Some(json!({}))).await;
    assert_eq!(sync_st, StatusCode::OK, "{sync_b}");
    let sync_j: Value = serde_json::from_str(&sync_b).expect("sync json");
    assert_eq!(sync_j["meta"]["rail"].as_str(), Some("aqbanking_bridge"));
    assert_eq!(sync_j["report"]["imported"].as_u64(), Some(1));

    // SEPA bridge dispatch MUST deny without VoP / invalid XML / missing Passkey step-up, and succeed with valid ISO 20022 pain.001.001.09 + VoP Match + step-up token
    let valid_xml = statera_store::german::render_sepa_pain001_v09_structured_xml_checked(
        "MSG-AQB-1",
        "2027-08-15",
        "Nordlicht Events GmbH",
        "DE89370400440532013000",
        &statera_store::german::SepaPostalAddress {
            street_name: "Musterstr.".into(), building_no: "1".into(), postal_code: "10115".into(), town_name: "Berlin".into(), country: "DE".into(),
        },
        &[statera_store::german::SepaStructuredTransfer {
            msg_id: "MSG-AQB-1".into(), creditor_name: "Lieferant GmbH".into(), creditor_iban: "DE44500105175407324931".into(),
            creditor_address: statera_store::german::SepaPostalAddress {
                street_name: "Hauptstr.".into(), building_no: "7".into(), postal_code: "20095".into(), town_name: "Hamburg".into(), country: "DE".into(),
            },
            amount_minor: 250_000, remittance_info: "Rechnung 2027-10".into(), vop_status: statera_store::german::VopStatus::Match,
        }],
        false,
    ).expect("valid pain.001.001.09 xml");
    let sepa_body = json!({
        "msg_id": "MSG-AQB-1",
        "creditor_iban": "DE44500105175407324931",
        "amount_minor": 250_000,
        "vop_status": "match",
        "pain001_xml": valid_xml
    });
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/banking/rails/{rail_id}/sepa-dispatch"), &owner_hdr, Some(sepa_body.clone())).await.0,
        StatusCode::FORBIDDEN,
        "SEPA bridge dispatch without Passkey step-up must be denied"
    );
    let xml_hash = statera_pqc::sha3_256_hex(valid_xml.as_bytes());
    let payload_hash = statera_pqc::sha3_256_hex(
        format!("sepa-bridge|1|MSG-AQB-1|DE44500105175407324931|250000|Match|false|{xml_hash}").as_bytes(),
    );
    let stepup_tok = {
        use aws_lc_rs::digest::{SHA256, digest};
        use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};
        let kp = Ed25519KeyPair::generate().expect("ed25519");
        let mut db = StateraDb::open(&ws.db_path).expect("mint stepup");
        db.enroll_webauthn_passkey(1, "owner@statera.demo", "cred-p13-sepa", "P13 Key", Role::Owner, statera_pqc::WebAuthnAlg::EdDsa, &hex::encode(kp.public_key().as_ref())).expect("enroll");
        let ch = db.mint_webauthn_challenge("owner@statera.demo", "stepup", "approve_sepa", &payload_hash).expect("ch");
        let cd = json!({ "type": "webauthn.get", "challenge": ch, "origin": "https://statera.local" }).to_string();
        let mut ad = Vec::with_capacity(37);
        ad.extend_from_slice(digest(&SHA256, b"statera.local").as_ref());
        ad.push(0x05);
        ad.extend_from_slice(&1_u32.to_be_bytes());
        let mut msg = ad.clone();
        msg.extend_from_slice(digest(&SHA256, cd.as_bytes()).as_ref());
        let sig = kp.sign(&msg);
        db.verify_webauthn_and_mint_stepup(&statera_store::auth::WebAuthnStepupProof {
            challenge_b64url: ch, credential_id: "cred-p13-sepa".to_owned(), origin: "https://statera.local".to_owned(),
            rp_id: "statera.local".to_owned(), authenticator_data_hex: hex::encode(ad), client_data_json_utf8: cd, signature_hex: hex::encode(sig.as_ref()),
        }).expect("verify stepup").0
    };
    let mut sepa_ok = sepa_body;
    sepa_ok["stepup_token"] = json!(stepup_tok);
    let (disp_st, disp_b, _) = send_req(&app, Method::POST, &format!("/api/v3/banking/rails/{rail_id}/sepa-dispatch"), &owner_hdr, Some(sepa_ok)).await;
    assert_eq!(disp_st, StatusCode::OK, "{disp_b}");
    bridge_task.abort();

    // 3. Reservations / Reserve-with-Google Hybrid External Sync (idempotent dedupe + cancel)
    let ext_req = json!({
        "provider": "google_reserve",
        "external_ref": "rwg-saravanaa-991",
        "venue_name": "Kaminhaus Bistro",
        "res_date": "2027-08-15",
        "start_time": "18:30",
        "party_size": 4,
        "guest_name": "Ananya GoogleMaps",
        "guest_email": "ananya.rwg@example.de"
    });
    let (e1_st, e1_b, _) = send_req(&app, Method::POST, "/api/v3/reservations/external-sync", &owner_hdr, Some(ext_req.clone())).await;
    assert_eq!(e1_st, StatusCode::OK, "{e1_b}");
    let e1_j: Value = serde_json::from_str(&e1_b).expect("e1");
    assert_eq!(e1_j["action"].as_str(), Some("created"));
    assert_eq!(e1_j["reservation"]["source"].as_str(), Some("google_reserve_bridge"));

    let (e2_st, e2_b, _) = send_req(&app, Method::POST, "/api/v3/reservations/external-sync", &owner_hdr, Some(ext_req.clone())).await;
    assert_eq!(e2_st, StatusCode::OK, "{e2_b}");
    assert_eq!(serde_json::from_str::<Value>(&e2_b).expect("e2")["deduplicated"].as_bool(), Some(true));

    let mut cancel_req = ext_req;
    cancel_req["status"] = json!("cancelled");
    let (e3_st, e3_b, _) = send_req(&app, Method::POST, "/api/v3/reservations/external-sync", &owner_hdr, Some(cancel_req)).await;
    assert_eq!(e3_st, StatusCode::OK, "{e3_b}");
    assert_eq!(serde_json::from_str::<Value>(&e3_b).expect("e3")["action"].as_str(), Some("cancelled"));

    // 4. Universal Organization Modularity: NGO (e.V. / SKR42) & University Lab (Drittmittel)
    let (ngo_st, ngo_b, _) = send_req(&app, Method::POST, "/api/v3/modules/profile/ngo-verein-de", &owner_hdr, None).await;
    assert_eq!(ngo_st, StatusCode::OK, "{ngo_b}");
    let ngo_j: Value = serde_json::from_str(&ngo_b).expect("ngo");
    assert_eq!(ngo_j["overview"]["active_profile"].as_str(), Some("ngo-verein-de"));
    assert_eq!(ngo_j["overview"]["route_labels"]["banquet"].as_str(), Some("Courses & Rooms"));
    assert_eq!(ngo_j["overview"]["route_labels"]["pipeline"].as_str(), Some("Grants & Donors"));
    assert_eq!(ngo_j["overview"]["route_labels"]["team"].as_str(), Some("Volunteers & Team"));
    assert!(!ngo_j["overview"]["allowed_routes"].as_array().expect("routes").iter().any(|r| r == "pos"), "NGO profile must hide restaurant POS");
    // Company #1 already has posted SKR03 moves -> chart preset MUST remain preserved (never corrupt live books!)
    assert_eq!(StateraDb::open(&ws.db_path).expect("ngo comp").get_company(1).expect("c").preset, "de_skr03");

    let (uni_st, uni_b, _) = send_req(&app, Method::POST, "/api/v3/modules/profile/university-lab-de", &owner_hdr, None).await;
    assert_eq!(uni_st, StatusCode::OK, "{uni_b}");
    let uni_j: Value = serde_json::from_str(&uni_b).expect("uni");
    assert_eq!(uni_j["overview"]["active_profile"].as_str(), Some("university-lab-de"));
    assert_eq!(uni_j["overview"]["route_labels"]["banquet"].as_str(), Some("Labs & Lecture Rooms"));
    assert_eq!(uni_j["overview"]["route_labels"]["projects"].as_str(), Some("Research & Theses"));
    assert_eq!(uni_j["overview"]["route_labels"]["team"].as_str(), Some("HiWis, PhDs & Shifts"));
    assert_eq!(StateraDb::open(&ws.db_path).expect("uni comp").get_company(1).expect("c").preset, "de_skr03");

    // On a fresh empty legal entity (zero posted moves), profiles & chart presets switch cleanly (SKR42 / Drittmittel / SKR04)!
    let c2_id = StateraDb::open(&ws.db_path)
        .expect("c2")
        .upsert_company_entity("Fresh Org GmbH", "GmbH", "DE123456789", "", "Berlin", statera_core::security::ConsolidationMode::StandalonePersonal, 10_000)
        .expect("upsert c2")
        .id;
    {
        let mut db_c2 = StateraDb::open(&ws.db_path).expect("c2 usr");
        db_c2.upsert_auth_user("owner-c2@statera.demo", "Owner C2", Role::Owner, None, &[c2_id]).expect("usr c2");
    }
    let c2_ck = passkey_login_cookie(&app, &ws.db_path, "owner-c2@statera.demo", Some(c2_id)).await;
    let c2_hdr = [("cookie", c2_ck.as_str())];
    assert_eq!(send_req(&app, Method::POST, "/api/v3/modules/profile/ngo-verein-de", &c2_hdr, None).await.0, StatusCode::OK);
    assert_eq!(StateraDb::open(&ws.db_path).expect("c2 ngo").get_company(c2_id).expect("c2").preset, "de_skr42");
    assert_eq!(send_req(&app, Method::POST, "/api/v3/modules/profile/university-lab-de", &c2_hdr, None).await.0, StatusCode::OK);
    assert_eq!(StateraDb::open(&ws.db_path).expect("c2 uni").get_company(c2_id).expect("c2").preset, "de_uni_drittmittel");
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/accounts/chart-preset", &c2_hdr, Some(json!({ "preset": "de_skr04" }))).await.0,
        StatusCode::OK,
        "Owner must switch empty entity chart to SKR04"
    );
    assert_eq!(StateraDb::open(&ws.db_path).expect("c2 skr04").get_company(c2_id).expect("c2").preset, "de_skr04");

    // Verify all bundled Omarchy workflow recipes (hospitality, NGO, university) parse & validate
    let wf_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../cartridges/workflows");
    for recipe in ["seasonal-winter-blitz.toml", "ngo-donation-receipt.toml", "uni-hiwi-expiry-alert.toml"] {
        let raw = std::fs::read_to_string(wf_dir.join(recipe)).expect("read recipe");
        let parsed = parse_omarchy_workflow_toml(&raw).expect("parse recipe");
        assert!(!parsed.actions.is_empty(), "{recipe} must define real actions");
    }

    // 5. 1-Click Steuerberater Sign-Off Pack (.zip) + SKR03/SKR04 switcher + TaxAdvisor access
    let mut db_tax = StateraDb::open(&ws.db_path).expect("tax user");
    db_tax.upsert_auth_user("stb@kanzlei.de", "Steuerberater", Role::TaxAdvisor, None, &[1]).expect("stb");
    drop(db_tax);
    let stb_ck = passkey_login_cookie(&app, &ws.db_path, "stb@kanzlei.de", Some(1)).await;
    let stb_hdr = [("cookie", stb_ck.as_str())];
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/accounts/chart-preset", &owner_hdr, Some(json!({ "preset": "de_skr04" }))).await.0,
        StatusCode::CONFLICT,
        "Switching chart preset after posted moves exist must fail closed with 409 Conflict"
    );
    let (pack_st, pack_bytes, _) = common::send_raw_req_with_cookies(
        &app, Method::GET, "/api/v3/tax/steuerberater-pack.zip", &stb_hdr, Vec::new(),
    ).await;
    assert_eq!(pack_st, StatusCode::OK, "TaxAdvisor must download signed Steuerberater Sign-Off Pack");
    assert!(pack_bytes.starts_with(b"PK\x03\x04"), "Steuerberater pack must be valid ZIP archive");
    let mut zip_r = zip::ZipArchive::new(std::io::Cursor::new(pack_bytes)).expect("open pack zip");
    for expected in [
        "01_STEUERBERATER_PRUEFPROTOKOLL.pdf",
        "02_DATEV_EXTF_Buchungsstapel.csv",
        "03_SuSa_Summen_und_Saldenliste.csv",
        "04_ELSTER_UStVA.xml",
        "05_GoBD_Z3_IDEA.zip",
        "06_VERIFY_MANIFEST.json",
    ] {
        assert!(zip_r.by_name(expected).is_ok(), "Steuerberater pack missing {expected}");
    }

    // 6. Community Cartridge Registry API, Uploadable Extra Feature Packs & Live Cartridge Workspace
    let (reg_all_st, reg_all_b, _) = send_req(&app, Method::GET, "/api/v3/modules/registry", &owner_hdr, None).await;
    assert_eq!(reg_all_st, StatusCode::OK, "{reg_all_b}");
    let reg_all_j: Value = serde_json::from_str(&reg_all_b).expect("reg all");
    assert!(reg_all_j["count"].as_u64().unwrap_or(0) >= 28, "must list 8 verticals + 20 extra packs");
    let (reg_st, reg_b, _) = send_req(&app, Method::GET, "/api/v3/modules/registry?q=hotel", &owner_hdr, None).await;
    assert_eq!(reg_st, StatusCode::OK, "{reg_b}");
    let reg_j: Value = serde_json::from_str(&reg_b).expect("reg json");
    assert!(reg_j["entries"].as_array().expect("entries").iter().any(|e| e["slug"] == "addon-hotel-pms"));
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/cartridges/install-url", &owner_hdr, Some(json!({ "url": "http://127.0.0.1:8080/evil.toml" }))).await.0,
        StatusCode::BAD_REQUEST,
        "install-url must reject private/loopback SSRF URLs"
    );

    // 7. Download portable .toml, upload custom Ring-2 .toml pack, reject ring=0 tamper, and CRUD live records!
    let (dl_st, dl_toml, _) = send_req(&app, Method::GET, "/api/v3/modules/cartridges/addon-plm/manifest.toml", &owner_hdr, None).await;
    assert_eq!(dl_st, StatusCode::OK);
    assert!(dl_toml.contains("id = \"addon-plm\"") && dl_toml.contains("eco_ref"));
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/cartridges/upload", &owner_hdr, Some(json!({ "manifest_toml": "id = \"evil\"\nring = 0\n" }))).await.0,
        StatusCode::BAD_REQUEST,
        "upload must reject ring != 2 manifests"
    );
    let hijack_toml = "id = \"addon-hotel-pms\"\nname = \"Hijack\"\nring = 2\nprovides_model = \"x_hotel.room_folio\"\nfields = [\"room_no\"]\n";
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/cartridges/upload", &owner_hdr, Some(json!({ "manifest_toml": hijack_toml }))).await.0,
        StatusCode::FORBIDDEN,
        "unsigned upload must not hijack official cartridge slug or model"
    );
    let custom_toml = "id = \"custom-boutique-hotel-pms\"\nname = \"Boutique Hotel PMS\"\nring = 2\nprovides_model = \"x_custom_hotel.room_folio\"\nfields = [\"room_no\", \"guest_name\", \"housekeeping_state\", \"folio_total_eur\", \"status\"]\n";
    let (up_st, up_b, _) = send_req(&app, Method::POST, "/api/v3/modules/cartridges/upload", &owner_hdr, Some(json!({ "manifest_toml": custom_toml }))).await;
    assert_eq!(up_st, StatusCode::OK, "{up_b}");
    let (rec_post_st, rec_post_b, _) = send_req(
        &app, Method::POST, "/api/v3/modules/cartridges/custom-boutique-hotel-pms/records", &owner_hdr,
        Some(json!({ "room_no": "204", "guest_name": "Familie Weber", "housekeeping_state": "Clean", "folio_total_eur": "289.00", "status": "checked_in" })),
    ).await;
    assert_eq!(rec_post_st, StatusCode::CREATED, "{rec_post_b}");
    let rec_id = serde_json::from_str::<Value>(&rec_post_b).expect("rec json")["id"].as_u64().expect("id");
    let (rec_get_st, rec_get_b, _) = send_req(&app, Method::GET, "/api/v3/modules/cartridges/custom-boutique-hotel-pms/records", &owner_hdr, None).await;
    assert_eq!(rec_get_st, StatusCode::OK, "{rec_get_b}");
    let rec_get_j: Value = serde_json::from_str(&rec_get_b).expect("list json");
    assert_eq!(rec_get_j["records"].as_array().expect("records").len(), 1);
    assert_eq!(rec_get_j["records"][0]["guest_name"].as_str(), Some("Familie Weber"));
    assert_eq!(
        send_req(&app, Method::DELETE, &format!("/api/v3/modules/cartridges/custom-boutique-hotel-pms/records/{rec_id}"), &owner_hdr, None).await.0,
        StatusCode::OK
    );
}

//! Phase 12 Exit Gates — DHH × Omarchy × Ponytail Adversarial Improvements:
//! 1. Multi-Day Banquet: multi-day setup/event separation, option expiry, combinable hall
//!    conflict guard (`Seesaal + Galerie` blocks `Seesaal`), multi-page BEO PDF, `HostDesk`/`KitchenKds`
//!    read-only BEO/ICS/diary access with zero GL/CRM leakage.
//! 2. Reservations: guest self-modify (`/api/v3/public/booking/{token}/modify`) + `reservations-host`
//!    module guard on all host mutation routes.
//! 3. Calm Mail: `PaperTrail` screening auto-files into `GoBD` `doc_vault` + read-only summary fast-path.
//! 4. Single-source Lean 4 truth (`LEAN_THEOREMS`, `LEAN_PROOF_MODULES`, `LEAN_ORACLE_VECTORS`).

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::{LEAN_ORACLE_VECTORS, LEAN_PROOF_MODULES, LEAN_THEOREMS};
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;
use statera_store::slice10::render_simple_pdf;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase12_banquet_reservations_modify_and_calm_mail_gobd() {
    let ws = TempWorkspace::new("p12-adversarial");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "omarchy-workflows", true, false).expect("enable omarchy");
        db.set_company_module(1, "team-hr-de", true, true).expect("enable hr");
        db.set_company_module(1, "compliance-estate", true, true).expect("enable compliance");
    }
    let state = AppState::open(ws.db_path.clone(), "sec-p12".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let host_ck = passkey_login_cookie(&app, &ws.db_path, "host@statera.demo", Some(1)).await;
    let kds_ck = passkey_login_cookie(&app, &ws.db_path, "kitchen@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];
    let host_hdr = [("cookie", host_ck.as_str())];
    let kds_hdr = [("cookie", kds_ck.as_str())];

    // 1. Single-source Lean 4 truth in bootstrap
    let (boot_status, boot_body, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &owner_hdr, None).await;
    assert_eq!(boot_status, StatusCode::OK);
    let boot_json: Value = serde_json::from_str(&boot_body).expect("bootstrap json");
    assert_eq!(boot_json["lean_theorems"].as_u64(), u64::try_from(LEAN_THEOREMS).ok());
    assert_eq!(boot_json["lean_modules"].as_u64(), u64::try_from(LEAN_PROOF_MODULES).ok());
    assert_eq!(boot_json["lean_oracle_vectors"].as_u64(), u64::try_from(LEAN_ORACLE_VECTORS).ok());

    // 2. Multi-day banquet with distinct setup/teardown vs guest event times & option expiry
    let (create_status, create_body, _) = send_req(
        &app, Method::POST, "/api/v2/banquet/bookings", &owner_hdr,
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "room_name": "Seesaal + Galerie",
            "title": "Zweitage-Symposium Tegel",
            "contact_name": "Dr. Clara Lindner",
            "event_type": "Tagung",
            "guests": 160,
            "occ_from": "2027-05-10T08:00",
            "occ_until": "2027-05-11T19:00",
            "event_start": "2027-05-10T10:00",
            "event_end": "2027-05-11T17:00",
            "state": "option",
            "option_expires_at": "2027-04-20",
            "notes": "U-Form Bestuhlung, Beamer + 2 Funkmikros, 12x Vegan"
        })),
    ).await;
    assert_eq!(create_status, StatusCode::OK, "{create_body}");
    let created: Value = serde_json::from_str(&create_body).expect("booking json");
    let booking_id = created["booking"]["id"].as_u64().expect("booking id");
    assert_eq!(created["booking"]["option_expires_at"].as_str(), Some("2027-04-20"));
    assert_eq!(created["booking"]["event_start"].as_str(), Some("2027-05-10T10:00"));
    assert_ne!(created["booking"]["occ_from"], created["booking"]["event_start"]);

    // Combinable child hall "Seesaal" MUST conflict with "Seesaal + Galerie"
    let (clash_status, _, _) = send_req(
        &app, Method::POST, "/api/v2/banquet/bookings", &owner_hdr,
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "room_name": "Seesaal",
            "title": "Conflicting Wedding",
            "contact_name": "Max Mustermann",
            "event_type": "Hochzeit",
            "guests": 90,
            "occ_from": "2027-05-11T12:00",
            "occ_until": "2027-05-11T22:00",
            "state": "bestaetigt"
        })),
    ).await;
    assert_eq!(clash_status, StatusCode::CONFLICT, "child hall must conflict with combined parent hall");

    // HostDesk & KitchenKds can open BEO PDF + .ics + booking chatter + see banquet diary with ZERO GL leakage
    for hdr in [&host_hdr, &kds_hdr] {
        let (pdf_st, pdf_body, _) = send_req(&app, Method::GET, &format!("/api/v2/banquet/bookings/{booking_id}/beo.pdf"), hdr, None).await;
        assert_eq!(pdf_st, StatusCode::OK);
        assert!(pdf_body.starts_with("%PDF-1.4"));
        let (ics_st, ics_body, _) = send_req(&app, Method::GET, "/api/v2/banquet/calendar.ics", hdr, None).await;
        assert_eq!(ics_st, StatusCode::OK);
        assert!(ics_body.contains("BEGIN:VCALENDAR"));
        let (chat_st, _, _) = send_req(&app, Method::GET, &format!("/api/v2/chatter/booking/{booking_id}"), hdr, None).await;
        assert_eq!(chat_st, StatusCode::OK, "HostDesk/KitchenKds must read booking chatter without 403");
        let (floor_st, floor_body, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", hdr, None).await;
        assert_eq!(floor_st, StatusCode::OK);
        let floor_val: Value = serde_json::from_str(&floor_body).expect("floor bootstrap");
        assert!(floor_val["banquet_bookings"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(floor_val["journal_moves"].as_array().is_some_and(Vec::is_empty));
        assert!(floor_val["contacts"].as_array().is_some_and(Vec::is_empty));
    }

    // Multi-page PDF pagination (>46 lines -> /Count 2, zero silent truncation)
    let many_lines: Vec<String> = (1..=70).map(|i| format!("BEO Line {i}: Gangfolge & Allergene")).collect();
    let pdf_bytes = render_simple_pdf("Long Banquet Function Sheet", &many_lines);
    let pdf_text = String::from_utf8_lossy(&pdf_bytes);
    assert!(pdf_text.contains("/Count 2"), "expected 2 pages in PDF: {pdf_text}");
    assert!(pdf_text.contains("BEO Line 70"), "line 70 must not be truncated");

    // 3. Reservations guest self-modify (/api/v3/public/booking/{token}/modify)
    let (resv_status, resv_body, _) = send_req(
        &app, Method::POST, "/api/v3/public/reservations/book", &[],
        Some(json!({
            "venue_name": "Kaminhaus Bistro",
            "res_date": "2027-06-15",
            "start_time": "18:00",
            "party_size": 2,
            "guest_name": "Lena Sommer",
            "guest_email": "lena@sommer.example",
            "dsgvo_consent": false
        })),
    ).await;
    assert_eq!(resv_status, StatusCode::OK, "{resv_body}");
    let booked: Value = serde_json::from_str(&resv_body).expect("book json");
    let token = booked["reservation"]["manage_token"].as_str().expect("token");
    let (mod_status, mod_body, _) = send_req(
        &app, Method::POST, &format!("/api/v3/public/booking/{token}/modify"), &[],
        Some(json!({ "res_date": "2027-06-15", "start_time": "19:30", "party_size": 4 })),
    ).await;
    assert_eq!(mod_status, StatusCode::OK, "{mod_body}");
    let modified: Value = serde_json::from_str(&mod_body).expect("modify json");
    assert_eq!(modified["reservation"]["party_size"].as_u64(), Some(4));
    assert_eq!(modified["reservation"]["start_time"].as_str(), Some("19:30"));
    // Old rotated token is completely invalidated (404, no zombie row); fresh modified token confirms cleanly!
    let (stale_st, _, _) = send_req(&app, Method::POST, &format!("/api/v3/public/booking/{token}/action"), &[], Some(json!({ "action": "confirm" }))).await;
    assert_eq!(stale_st, StatusCode::NOT_FOUND, "superseded manage token must be invalidated");
    let new_token = modified["reservation"]["manage_token"].as_str().expect("new token");
    let (fresh_st, _, _) = send_req(&app, Method::POST, &format!("/api/v3/public/booking/{new_token}/action"), &[], Some(json!({ "action": "confirm" }))).await;
    assert_eq!(fresh_st, StatusCode::OK, "fresh modified token must confirm cleanly");
    let (pol_st, pol_body, _) = send_req(&app, Method::GET, "/api/v3/auth/policy", &[], None).await;
    assert_eq!(pol_st, StatusCode::OK);
    let pol_val: Value = serde_json::from_str(&pol_body).expect("policy json");
    assert_eq!(pol_val["lean_theorems"].as_u64(), u64::try_from(LEAN_THEOREMS).ok());

    // 4. Calm Mail PaperTrail screening auto-files into GoBD doc_vault + read-only summary works
    let (contact_status, contact_body, _) = send_req(
        &app, Method::POST, "/api/v2/contacts", &owner_hdr,
        Some(json!({ "name": "Metro Gastro", "email": "billing@metro-gastro.example", "segment": "Supplier" })),
    ).await;
    assert_eq!(contact_status, StatusCode::OK, "{contact_body}");
    let contact_val: Value = serde_json::from_str(&contact_body).expect("contact json");
    let contact_id = contact_val["contact"]["id"].as_u64().expect("contact id");
    let _ = send_req(
        &app, Method::POST, "/api/v2/inbox/receive-test", &owner_hdr,
        Some(json!({ "contact_id": contact_id, "channel": "email", "body": "Monatsabrechnung Lieferung #88412: 642,50 EUR" })),
    ).await;
    let (screen_status, screen_body, _) = send_req(
        &app, Method::POST, "/api/v3/calm-mail/screen", &owner_hdr,
        Some(json!({ "sender_key": "billing@metro-gastro.example", "bucket": "paper_trail" })),
    ).await;
    assert_eq!(screen_status, StatusCode::OK, "{screen_body}");
    let (sum_status, sum_body, _) = send_req(&app, Method::GET, "/api/v3/calm-mail/summary", &owner_hdr, None).await;
    assert_eq!(sum_status, StatusCode::OK, "{sum_body}");
    let (after_status, after_body, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &owner_hdr, None).await;
    assert_eq!(after_status, StatusCode::OK);
    let after_json: Value = serde_json::from_str(&after_body).expect("bootstrap after");
    assert!(
        after_json["documents"].as_array().is_some_and(|docs| docs.iter().any(|d| d["classifier_source"] == "calm_mail_paper_trail")),
        "PaperTrail screening must auto-file into GoBD doc_vault"
    );

    // 6. Unauthenticated guest E-Sign certificate PDF download works after signing (no 401!)
    let tmpl_id = boot_json["sign_templates"][0]["id"].as_u64().expect("sign template");
    let (sig_req_st, sig_req_body, _) = send_req(
        &app, Method::POST, "/api/v2/sign/requests", &owner_hdr,
        Some(json!({ "template_id": tmpl_id, "title": "Bankettvertrag Test", "signer_name": "Clara", "signer_email": "clara@test.de" })),
    ).await;
    assert_eq!(sig_req_st, StatusCode::OK, "{sig_req_body}");
    let sig_token = serde_json::from_str::<Value>(&sig_req_body).expect("sig json")["request"]["token"].as_str().expect("sig token").to_owned();
    let (pre_cert_st, _, _) = send_req(&app, Method::GET, &format!("/api/v2/public/sign/{sig_token}/certificate.pdf"), &[], None).await;
    assert_eq!(pre_cert_st, StatusCode::CONFLICT, "unsigned contract must not emit final certificate yet");
    let (signed_st, signed_body, _) = send_req(
        &app, Method::POST, &format!("/api/v2/public/sign/{sig_token}/complete"), &[],
        Some(json!({ "signer_name": "Clara Lindner", "signature_text": "Clara Lindner" })),
    ).await;
    assert_eq!(signed_st, StatusCode::OK, "{signed_body}");
    let (cert_st, cert_body, _) = send_req(&app, Method::GET, &format!("/api/v2/public/sign/{sig_token}/certificate.pdf"), &[], None).await;
    assert_eq!(cert_st, StatusCode::OK, "guest must download sealed certificate PDF without staff cookie");
    assert!(cert_body.starts_with("%PDF-") && cert_body.contains("/StateraMLDSA65Sig"), "sealed vault PDF must contain full ML-DSA-65 signature");

    // 7. Public enquiry omitting dsgvo_consent defaults strictly to false (EU GDPR Art. 7 / UWG § 7)
    // and NEVER leaks CRM contact PII back to unauthenticated callers.
    let (enq_st, enq_body, _) = send_req(
        &app, Method::POST, "/api/v2/public/enquiry", &[],
        Some(json!({ "name": "No Consent Guest", "email": "noptin@example.de", "venue_name": "Lindenhof Gartenhaus", "room_name": "Seesaal", "event_type": "Tagung", "guests": 45, "event_date": "2027-08-01" })),
    ).await;
    assert_eq!(enq_st, StatusCode::OK, "{enq_body}");
    let enq_j: Value = serde_json::from_str(&enq_body).expect("enq json");
    assert!(enq_j.get("contact").is_none(), "public enquiry must not leak CRM contact PII: {enq_body}");
    let db_check = StateraDb::open(&ws.db_path).expect("reopen");
    let enq_cid = db_check.list_crm_contacts(1).expect("contacts").into_iter().find(|c| c.email_lower == "noptin@example.de").expect("enq contact").id;
    assert!(!db_check.has_explicit_consent(enq_cid, statera_core::growth::Channel::Email).expect("consent check"));

    // 8. UWG § 7 Double-Opt-In: ticking dsgvo_consent=true stays unconsented until emailed token is confirmed
    let (doi_st, doi_body, _) = send_req(
        &app, Method::POST, "/api/v2/public/enquiry", &[],
        Some(json!({ "name": "DOI Guest", "email": "doi.guest@example.de", "venue_name": "Lindenhof Gartenhaus", "room_name": "Seesaal", "event_type": "Tagung", "guests": 30, "event_date": "2027-08-05", "dsgvo_consent": true })),
    ).await;
    assert_eq!(doi_st, StatusCode::OK, "{doi_body}");
    let doi_j: Value = serde_json::from_str(&doi_body).expect("doi json");
    assert!(doi_j.get("contact").is_none(), "public enquiry must not leak CRM contact PII: {doi_body}");
    let (doi_cid, doi_token) = {
        let db = StateraDb::open(&ws.db_path).expect("reopen doi");
        let cid = db.list_crm_contacts(1).expect("contacts").into_iter().find(|c| c.email_lower == "doi.guest@example.de").expect("doi contact").id;
        assert!(!db.has_explicit_consent(cid, statera_core::growth::Channel::Email).expect("pre doi"), "must not grant consent before DOI click");
        let jobs = db.list_outbox_jobs(1, 50).expect("outbox");
        let job = jobs.into_iter().find(|j| j.destination == "doi.guest@example.de").expect("doi email queued");
        let tok = serde_json::from_str::<Value>(&job.payload_json).expect("doi payload")["token"].as_str().expect("doi token").to_owned();
        (cid, tok)
    };
    let (conf_st, conf_body, _) = send_req(&app, Method::GET, &format!("/api/v3/public/consent/confirm/{doi_token}"), &[], None).await;
    assert_eq!(conf_st, StatusCode::OK, "{conf_body}");
    assert!(StateraDb::open(&ws.db_path).expect("post doi").has_explicit_consent(doi_cid, statera_core::growth::Channel::Email).expect("post doi check"));

    // 9. GoBD Z1 Betriebspruefer isolation on /api/v3/workspace/* and /api/v3/calm-mail/summary
    let bp_ck = {
        let mut db = StateraDb::open(&ws.db_path).expect("open bp");
        db.upsert_auth_user("pruefer@finanzamt.de", "Finanzamt Z1", statera_core::banking::Role::Betriebspruefer, Some("Pruef!Pass99"), &[1]).expect("create bp");
        passkey_login_cookie(&app, &ws.db_path, "pruefer@finanzamt.de", Some(1)).await
    };
    let bp_hdr = [("cookie", bp_ck.as_str())];
    assert_eq!(send_req(&app, Method::GET, "/api/v3/workspace/contacts", &bp_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/workspace/inbox", &bp_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/calm-mail/summary", &bp_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v2/chatter/booking/1", &bp_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/delivery/overview", &bp_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/transports/outbox", &bp_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, &format!("/api/v2/banquet/bookings/{booking_id}/beo.pdf"), &bp_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v2/security/policy-check", &bp_hdr, Some(json!({ "role": "owner", "action": "read_ledger" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/workspace/journal_moves", &bp_hdr, None).await.0, StatusCode::OK);
    // Statutory German fiscal exports MUST succeed (200) for Steuerberater & Betriebspruefer, while Betriebspruefer bootstrap strips pos_tables PII!
    let tax_ck = passkey_login_cookie(&app, &ws.db_path, "steuerberater@statera.demo", Some(1)).await;
    let tax_hdr = [("cookie", tax_ck.as_str())];
    assert_eq!(send_req(&app, Method::GET, "/api/v3/export/elster/ustva.xml", &tax_hdr, None).await.0, StatusCode::BAD_REQUEST, "ELSTER UStVA MUST reject missing steuernummer instead of fabricating one");
    for export_path in [
        "/api/v1/export/datev.csv",
        "/api/v2/export/gobd-bundle.json",
        "/api/v3/export/gobd-z3.zip",
        "/api/v3/export/elster/ustva.xml?steuernummer=11/210/81508",
        "/api/v3/tax/export/euer.xml",
        "/api/v3/tax/export/ebilanz.xbrl.xml",
        "/api/v3/pos/dsfinvk.zip",
        "/api/v3/pos/kassennachschau.zip",
    ] {
        assert_eq!(send_req(&app, Method::GET, export_path, &tax_hdr, None).await.0, StatusCode::OK, "TaxAdvisor must access {export_path}");
        assert_eq!(send_req(&app, Method::GET, export_path, &bp_hdr, None).await.0, StatusCode::OK, "Betriebspruefer must access {export_path}");
    }
    let (bp_boot_st, bp_boot_b, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &bp_hdr, None).await;
    assert_eq!(bp_boot_st, StatusCode::OK);
    let bp_boot_j: Value = serde_json::from_str(&bp_boot_b).expect("bp boot");
    for stripped in ["pos_tables", "approvals", "gift_vouchers", "menu_items", "venues"] {
        assert_eq!(bp_boot_j[stripped].as_array().map(Vec::len), Some(0), "Betriebspruefer bootstrap must strip {stripped}");
    }
    assert!(bp_boot_j["roas"].is_null() && bp_boot_j["ops_pulse"].is_null(), "Betriebspruefer bootstrap must null roas/ops_pulse");
    assert_eq!(bp_boot_j["kpis"]["inbox_count"].as_u64(), Some(0), "Betriebspruefer kpis must zero inbox_count");
    // GoBD Z1 + HR/PMS/SIP/CSV/Review hardening gates (Pass 7)
    assert_eq!(send_req(&app, Method::GET, "/api/v3/hr/lodas/2027-08", &bp_hdr, None).await.0, StatusCode::FORBIDDEN, "Betriebspruefer must NOT export HR LODAS payroll");
    assert_eq!(send_req(&app, Method::GET, "/api/v3/hr/lodas/2027-08", &tax_hdr, None).await.0, StatusCode::OK, "TaxAdvisor must export HR LODAS payroll");
    let hr_body = |cid: u64| json!({ "company_id": cid, "worker_id": 1, "work_date": "2027-08-01", "net_work_mins": 480, "break_mins": 30, "rest_since_prior_mins": 720, "night_mins": 0, "sunday_mins": 0, "holiday_mins": 0, "hospitality_exception": false, "days_lag_to_record": 0 });
    assert_eq!(send_req(&app, Method::POST, "/api/v3/hr/clock", &host_hdr, Some(hr_body(1))).await.0, StatusCode::FORBIDDEN, "HostDesk must NOT forge HR clock");
    assert_eq!(send_req(&app, Method::POST, "/api/v3/hr/clock", &owner_hdr, Some(hr_body(2))).await.0, StatusCode::FORBIDDEN, "HR clock must reject cross-company company_id");
    assert_eq!(send_req(&app, Method::POST, "/api/v3/bridges/pms", &host_hdr, Some(json!({ "bookings": [] }))).await.0, StatusCode::FORBIDDEN, "HostDesk must NOT bulk-import PMS archives");
    let sip_payload = json!({ "provider": "sipgate", "call_sid": "sip-p12-1", "from_number": "+49301234", "to_number": "+49309999", "status": "missed" });
    assert_eq!(send_req(&app, Method::POST, "/webhooks/sip/sipgate", &[], Some(sip_payload.clone())).await.0, StatusCode::FORBIDDEN, "SIP webhook must return 403 while growth-automation is disabled");
    StateraDb::open(&ws.db_path).expect("enable growth").set_company_module(1, "growth-automation", true, false).expect("enable growth");
    assert_eq!(send_req(&app, Method::POST, "/webhooks/sip/sipgate", &[], Some(sip_payload.clone())).await.0, StatusCode::UNAUTHORIZED, "Unauthenticated SIP webhook must return 401");
    let sip_sig = statera_pqc::compute_hmac_sha256_hex(b"sec-p12", sip_payload.to_string().as_bytes());
    assert_eq!(send_req(&app, Method::POST, "/webhooks/sip/sipgate", &[("x-statera-signature", sip_sig.as_str())], Some(sip_payload)).await.0, StatusCode::OK, "Valid HMAC-signed SIP webhook must return 200");
    assert!(!statera_pqc::verify_hmac_sha256_hex(b"", b"body", &statera_pqc::compute_hmac_sha256_hex(b"", b"body")), "Empty HMAC secret must fail closed");
    let _ = send_req(&app, Method::POST, "/api/v2/contacts", &owner_hdr, Some(json!({ "name": "=CMD|'/C calc'!A0", "email": "csv.inj@example.de" }))).await;
    let (csv_exp_st, csv_exp_b, _) = send_req(&app, Method::GET, "/api/v2/contacts/export.csv", &owner_hdr, None).await;
    assert_eq!(csv_exp_st, StatusCode::OK);
    assert!(csv_exp_b.contains("\"'=CMD|'/C calc'!A0\""), "contacts/export.csv must neutralize spreadsheet formulas");
    // GoBD Z1 on /json/2/: Betriebspruefer bearer token may read account.move, NEVER res.partner/crm.lead
    StateraDb::open(&ws.db_path).expect("bp tok").mint_bearer_token("bp@finanzamt.de", "betriebspruefer", 1, "bp-z1-tok").expect("mint bp");
    let bp_bearer = [("authorization", "Bearer bp-z1-tok")];
    assert_eq!(send_req(&app, Method::POST, "/json/2/res.partner/search_read", &bp_bearer, Some(json!({}))).await.0, StatusCode::FORBIDDEN, "Betriebspruefer must NOT read CRM partners via /json/2/");
    assert_eq!(send_req(&app, Method::POST, "/json/2/account.move/search_read", &bp_bearer, Some(json!({}))).await.0, StatusCode::OK, "Betriebspruefer must read ledger moves via /json/2/");
    // Seated guest may submit one review, never duplicates; admitted CAPI mirrors to canonical outbox_jobs
    assert_eq!(send_req(&app, Method::POST, &format!("/api/v3/public/booking/{new_token}/review"), &[], Some(json!({ "rating": 5, "comment": "Super!" }))).await.0, StatusCode::OK);
    assert_eq!(send_req(&app, Method::POST, &format!("/api/v3/public/booking/{new_token}/review"), &[], Some(json!({ "rating": 1, "comment": "Dup spam" }))).await.0, StatusCode::CONFLICT, "duplicate review on same reservation must return 409");
    assert!(StateraDb::open(&ws.db_path).expect("capi job").list_outbox_jobs(1, 50).expect("jobs").iter().any(|j| j.channel == "meta_capi" && j.idempotency_key.contains("evt-becker-inv-1")), "admitted CAPI conversion must mirror into outbox_jobs");
    // Floor staff (HostDesk) must be denied E-Sign template/request and HR shift create/delete/claim mutations
    assert_eq!(send_req(&app, Method::POST, "/api/v2/sign/requests", &host_hdr, Some(json!({ "template_id": tmpl_id, "title": "Denied", "signer_name": "X", "signer_email": "x@x.de" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v2/sign/templates", &host_hdr, Some(json!({ "title": "Bad", "body_markdown": "x" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v2/team/shifts", &host_hdr, Some(json!({ "employee_id": 1, "venue_name": "Kaminhaus Bistro", "role": "Waiter", "shift_date": "2027-08-01", "start_time": "10:00", "end_time": "18:00" }))).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v2/team/shifts/1/delete", &host_hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::POST, "/api/v2/team/shifts/1/claim", &host_hdr, Some(json!({ "employee_id": 1 }))).await.0, StatusCode::FORBIDDEN);
    // Seated Reservations guest CANNOT self-cancel or downgrade via /booking/{token}/action
    let mod_tid = modified["reservation"]["table_id"].as_u64().expect("mod table_id");
    // Pay/close any seeded open check on the target table (GoBD-compliant way to free a KDS-fired table)
    let _ = send_req(&app, Method::POST, &format!("/api/v2/pos/tables/{mod_tid}/checkout"), &owner_hdr, Some(json!({ "method": "cash" }))).await;
    let _ = StateraDb::open(&ws.db_path).expect("clear tbl").save_pos_table_check(1, mod_tid, 0, "", &[]);
    let (seat_st, seat_b, _) = send_req(&app, Method::POST, &format!("/api/v3/reservations/reservations/{}/stage", modified["reservation"]["id"]), &owner_hdr, Some(json!({ "stage": "seated" }))).await;
    assert_eq!(seat_st, StatusCode::OK, "{seat_b}");
    assert_eq!(send_req(&app, Method::POST, &format!("/api/v3/public/booking/{new_token}/action"), &[], Some(json!({ "action": "cancel" }))).await.0, StatusCode::CONFLICT, "seated guest must NOT cancel live occupied table");
    assert_eq!(send_req(&app, Method::POST, &format!("/api/v3/public/booking/{new_token}/action"), &[], Some(json!({ "action": "confirm" }))).await.0, StatusCode::CONFLICT, "seated guest must NOT downgrade status back to booked");
    // CSV import must NEVER auto-grant promotional consent under German UWG § 7
    let (csv_st, _, _) = send_req(&app, Method::POST, "/api/v2/contacts/import-csv", &owner_hdr, Some(json!({ "csv_text": "name,email,phone,venue\nCold CSV,cold.csv@example.de,+491700001,Kaminhaus Bistro" }))).await;
    assert_eq!(csv_st, StatusCode::OK);
    {
        let db = StateraDb::open(&ws.db_path).expect("csv check");
        let csv_c = db.list_crm_contacts(1).expect("contacts").into_iter().find(|c| c.email_lower == "cold.csv@example.de").expect("csv contact");
        assert!(!db.has_explicit_consent(csv_c.id, statera_core::growth::Channel::Email).expect("csv consent"), "CSV import must never auto-grant UWG § 7 consent");
    }
    // Unified outbox_jobs: Inbox reply lands directly in canonical outbox_jobs (not stranded in transport_outbox)
    let (rep_st, rep_b, _) = send_req(&app, Method::POST, "/api/v2/inbox/reply", &owner_hdr, Some(json!({ "contact_id": contact_id, "channel": "email", "body": "Unified outbox reply check" }))).await;
    assert_eq!(rep_st, StatusCode::OK, "{rep_b}");
    assert!(StateraDb::open(&ws.db_path).expect("outbox reply").list_outbox_jobs(1, 50).expect("jobs").iter().any(|j| j.destination == "billing@metro-gastro.example" && j.payload_json.contains("Unified outbox reply check")));

    // 10. Real Omarchy Workflow side-effects (create_task, tag_contact, append_chatter, notify_staff, emit_webhook -> real DB/outbox rows)
    let real_wf_toml = r#"slug = "p12-real-effects"
name = "P12 Real Effects"
trigger = "reservation.created"
required_module = "omarchy-workflows"
[[actions]]
kind = "create_task"
target = "host"
template = "Prep VIP table for {{guest_name}}"
[[actions]]
kind = "tag_contact"
target = "VIP-P12"
template = "VIP"
[[actions]]
kind = "append_chatter"
target = "booking"
template = "Logged for {{guest_name}}"
[[actions]]
kind = "notify_staff"
target = "floor"
template = "Alert {{guest_name}}"
[[actions]]
kind = "emit_webhook"
target = "https://hooks.example.org/statera-p12"
template = "{{guest_name}}"
"#;
    {
        let mut db = StateraDb::open(&ws.db_path).expect("enable projects-field");
        db.set_company_module(1, "projects-field", true, false).expect("enable projects-field");
    }
    let (wf_up_st, wf_up_b, _) = send_req(&app, Method::POST, "/api/v3/omarchy/workflows", &owner_hdr, Some(json!({ "toml_source": real_wf_toml }))).await;
    assert_eq!(wf_up_st, StatusCode::OK, "{wf_up_b}");
    let (wf_run_st, wf_run_b, _) = send_req(&app, Method::POST, "/api/v3/omarchy/workflows/p12-real-effects/test", &owner_hdr, Some(json!({ "dry_run": false, "event": { "guest_name": "Elena VIP", "guest_email": "elena.vip@example.de", "venue_name": "Kaminhaus Bistro" } }))).await;
    assert_eq!(wf_run_st, StatusCode::OK, "{wf_run_b}");
    {
        let db = StateraDb::open(&ws.db_path).expect("check wf effects");
        assert!(db.list_project_tasks(1).expect("tasks").iter().any(|t| t.title.contains("Elena VIP")), "create_task must insert real project_tasks row");
        let vip = db.list_crm_contacts(1).expect("contacts").into_iter().find(|c| c.email_lower == "elena.vip@example.de").expect("vip contact");
        assert!(vip.tags.iter().any(|t| t == "VIP-P12"), "tag_contact must persist tag in crm_contacts.tags_json");
        assert!(db.list_outbox_jobs(1, 50).expect("outbox").iter().any(|j| j.channel == "webhook" && j.destination == "https://hooks.example.org/statera-p12"), "emit_webhook must enqueue real transport_outbox webhook job");
    }

    // 11. Reservations Friday-night guarantees: days_mask Sun-only excluded on Mon, future cancel preserves occupied table, occupied seat returns 409, waitlist auto-promotes on cancel, LIVECHAT_WIDGET_JS XSS-safe, /api/v1/describe == LEAN_THEOREMS
    {
        let mut db = StateraDb::open(&ws.db_path).expect("reservation checks");
        db.upsert_dining_service_shift(1, "Kaminhaus Bistro", "Sunday Brunch", "Sun", "10:00", "11:00", 30, 90, 20, 1, 8, 0).expect("sun shift");
        let sun_slots = db.query_reservation_availability(1, "Kaminhaus Bistro", "2027-07-04", 2).expect("sun");
        let mon_slots = db.query_reservation_availability(1, "Kaminhaus Bistro", "2027-07-05", 2).expect("mon");
        assert!(sun_slots.iter().any(|s| s.service_name == "Sunday Brunch"), "Sun shift must appear on Sunday 2027-07-04");
        assert!(!mon_slots.iter().any(|s| s.service_name == "Sunday Brunch"), "Sun shift must NOT appear on Monday 2027-07-05");
        let r_fut = db.book_dining_reservation(1, &statera_store::reservations_store::DiningBookRequest {
            venue_name: "Kaminhaus Bistro".to_owned(), res_date: "2027-07-12".to_owned(), start_time: "18:00".to_owned(),
            party_size: 2, guest_name: "Future Cancel".to_owned(), guest_email: "fut@ex.de".to_owned(),
            guest_phone: String::new(), dietary_tags: String::new(), notes: String::new(), source: "online".to_owned(), preferred_table_id: None,
        }).expect("book future");
        db.save_pos_table_check(1, r_fut.table_id, 2, "Live Tonight", &[]).expect("occupy live");
        let _wl = db.add_waitlist_entry(1, "Kaminhaus Bistro", "2027-07-12", "18:00", "Waitlist Winner", "wl@ex.de", "", 2, "window").expect("wl");
        let _ = db.update_reservation_stage(1, r_fut.id, "cancelled", None).expect("cancel future");
        let tbl_after = db.list_pos_tables(1).expect("tbls").into_iter().find(|t| t.id == r_fut.table_id).expect("tbl");
        assert_eq!(tbl_after.status, "occupied", "cancelling future reservation must NEVER clear tonight's occupied table");
        assert!(db.list_dining_reservations(1, Some("2027-07-12"), Some("Kaminhaus Bistro")).expect("res").iter().any(|r| r.guest_name == "Waitlist Winner" && r.source == "waitlist_auto"), "cancelling must auto-promote matching waitlist guest");
        // Atomic modify: failed modify with active waitlist must NOT cancel original or prematurely promote waitlist
        let r_mod = db.book_dining_reservation(1, &statera_store::reservations_store::DiningBookRequest {
            venue_name: "Kaminhaus Bistro".to_owned(), res_date: "2027-07-19".to_owned(), start_time: "18:00".to_owned(),
            party_size: 2, guest_name: "Atomic Keep".to_owned(), guest_email: "keep@ex.de".to_owned(),
            guest_phone: String::new(), dietary_tags: String::new(), notes: String::new(), source: "online".to_owned(), preferred_table_id: None,
        }).expect("book atomic");
        let _wl2 = db.add_waitlist_entry(1, "Kaminhaus Bistro", "2027-07-19", "18:00", "Should Wait", "sw@ex.de", "", 2, "").expect("wl2");
        assert!(db.modify_dining_reservation(1, r_mod.id, "2027-07-19", "03:00", 2, None).is_err(), "invalid slot modify must fail atomically");
        let kept = db.list_dining_reservations(1, Some("2027-07-19"), Some("Kaminhaus Bistro")).expect("res 19");
        assert!(kept.iter().any(|r| r.id == r_mod.id && r.status == "booked"), "failed modify must keep original booked");
        assert!(!kept.iter().any(|r| r.guest_name == "Should Wait"), "failed modify must NOT trigger waitlist steal");
    }
    assert!(!statera_store::growth_v4::comms_cal::LIVECHAT_WIDGET_JS.contains("l.innerHTML+="), "LIVECHAT_WIDGET_JS must not inject innerHTML");
    assert!(!statera_cli::support_api::widget_loader::SUPPORT_WIDGET_LOADER_JS.contains("btn.innerHTML="), "SUPPORT_WIDGET_LOADER_JS must not inject innerHTML");
    let (desc_st, desc_b, _) = send_req(&app, Method::GET, "/api/v1/describe", &owner_hdr, None).await;
    assert_eq!(desc_st, StatusCode::OK);
    assert_eq!(serde_json::from_str::<Value>(&desc_b).expect("desc")["lean_theorems"].as_u64(), u64::try_from(LEAN_THEOREMS).ok());

    // 12. Disabling reservations-host blocks Reservations host mutation endpoints
    let (toggle_status, toggle_body, _) = send_req(
        &app, Method::POST, "/api/v3/modules/reservations-host/toggle", &owner_hdr,
        Some(json!({ "enabled": false, "cascade": false })),
    ).await;
    assert_eq!(toggle_status, StatusCode::OK, "{toggle_body}");
    let (shift_status, _, _) = send_req(
        &app, Method::POST, "/api/v3/reservations/shifts", &owner_hdr,
        Some(json!({ "venue_name": "Kaminhaus Bistro", "name": "Late", "start_time": "21:00", "end_time": "23:00" })),
    ).await;
    assert_eq!(shift_status, StatusCode::FORBIDDEN);
}

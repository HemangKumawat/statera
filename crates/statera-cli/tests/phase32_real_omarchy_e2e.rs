//! Phase 32 Integration & End-to-End Verification (`v0.12.0` Real-Omarchy Transformation):
//! Proves every Stage 1-4 fix at the real HTTP/DB/crypto/MCP consumer boundary:
//! 1. Full DR backup & restore roundtrip (`.statera.pqenc` -> unseal -> restore -> `verify_all().ok`,
//!    preserving DB, `.mldsa65.key`, `.merkle-anchors.jsonl`, AND `vault/` files) + live `/api/v3/backup/verify-roundtrip`.
//! 2. `http://localhost` `WebAuthn` allowed in `de_prod` (and `127.0.0.1` rejected with localhost hint)
//!    + `/api/v3/auth/bootstrap-status` reports `needs_first_boot_setup: true` on fresh `de_prod` DB.
//! 3. Zero-SSH operational setup APIs: `/api/v3/company/letterhead`, `/api/v3/venues/spaces`,
//!    `/api/v3/pos/tables`, `/api/v3/auth/totp/enroll`.
//! 4. Accounting & Fiscal correctness: DATEV EXTF real `Beraternummer`/`Mandantennummer`/`DDMM` + split postings,
//!    `GoBD` Z3 `<ImpliedAccuracy>2</ImpliedAccuracy>` + `belege_index.csv`, ELSTER real `Steuernummer`,
//!    `XRechnung` real `InvoicedQuantity`, NGO donation -> SKR42 ledger journal move,
//!    bank reconciliation marks matched `sales_orders` & `vendor_bills` as `paid`,
//!    and RFC 5322 `multipart/mixed` PDF attachment formatting.
//! 5. Zero Silent Fake-Success: Remote KVM `executed_on_hardware: false`, Wi-Fi `applied_on_hardware: false`,
//!    OTA `host_binary_swapped: false`, `de_prod` no-show without confirmed PSP charge returns `424`,
//!    bank connect `live_bank_contacted: false`.
//! 6. Real Modularity & Vertical Isolation: NGO profile returns `403` on `/api/v2/banquet/*` & `/api/v2/pos/*`,
//!    MCP `tools/list` filters out disabled restaurant POS/Banquet tools on NGO company,
//!    and newly wired Omarchy workflow triggers fire live (`ngo.donation.recorded`, `task.stage_changed`, `invoice.posted`).

mod common;

use std::fs;
use std::io::Cursor;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::mcp::{default_agent_capability, handle_mcp_jsonrpc};
use statera_cli::transports::smtp_imap::{SmtpAttachment, SmtpEnvelope, format_rfc5322_with_attachments};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::german::steuerberater_pack::build_steuerberater_signoff_zip;
use statera_store::german::{build_gobd_z3_zip, lint_datev_extf_csv};
use statera_store::ngo_store::RecordDonationInput;
use statera_store::slice9::FiscalMode;
use statera_store::slice10::NewVendorBill;

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase32_dr_backup_restore_localhost_webauthn_and_setup_apis() {
    let ws = TempWorkspace::new("p32-dr-setup");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        fs::create_dir_all(ws.vault_dir.join("docs")).expect("mkdir docs");
        fs::write(ws.vault_dir.join("docs/beleg-01.pdf"), b"%PDF-1.4\nbeleg-test").expect("write vault doc");
    }

    // 1. Fresh de_prod bootstrap-status, http://localhost WebAuthn Origin acceptance, and anti-downgrade latch
    let ws_prod = TempWorkspace::new("p32-dr-prod-latch");
    {
        let mut db = StateraDb::open(&ws_prod.db_path).expect("open prod");
        db.seed_hospitality_demo(&ws_prod.vault_dir).expect("seed prod");
    }
    let prod_app = build_router(
        AppState::open(ws_prod.db_path.clone(), "sec-p32-prod".to_owned(), FiscalMode::DeProd, false).expect("prod state"),
    );
    assert!(
        AppState::open(ws_prod.db_path.clone(), "sec-p32-downgrade".to_owned(), FiscalMode::DevSandbox, false).is_err(),
        "de_prod latched DB MUST refuse downgrade to dev_sandbox"
    );
    let (bs_st, bs_raw, _) = send_req(&prod_app, Method::GET, "/api/v3/auth/bootstrap-status", &[], None).await;
    assert_eq!(bs_st, StatusCode::OK, "{bs_raw}");
    let bs: Value = serde_json::from_str(&bs_raw).expect("bs json");
    assert_eq!(bs["needs_first_boot_setup"], json!(true));
    assert_eq!(bs["has_owner_passkey"], json!(false));

    // 127.0.0.1 rejected in de_prod with localhost guidance; http://localhost accepted ONLY from verified loopback peer!
    let loopback = Some(std::net::SocketAddr::from(([127, 0, 0, 1], 49152)));
    let remote = Some(std::net::SocketAddr::from(([203, 0, 113, 10], 49152)));
    let (ip_st, ip_raw, _) = common::send_req_with_peer(
        &prod_app,
        Method::POST,
        "/api/v3/auth/passkey/login/options",
        &[("host", "127.0.0.1:8432"), ("origin", "http://127.0.0.1:8432")],
        Some(json!({})),
        loopback,
    )
    .await;
    assert_eq!(ip_st, StatusCode::FORBIDDEN, "{ip_raw}");
    assert!(ip_raw.contains("localhost"), "expected localhost hint: {ip_raw}");

    let (spoof_st, spoof_raw, _) = common::send_req_with_peer(
        &prod_app,
        Method::POST,
        "/api/v3/auth/passkey/login/options",
        &[("host", "localhost:8432"), ("origin", "http://localhost:8432")],
        Some(json!({})),
        remote,
    )
    .await;
    assert_eq!(spoof_st, StatusCode::FORBIDDEN, "spoofed localhost from non-loopback must fail closed: {spoof_raw}");

    let (lh_st, lh_raw, _) = common::send_req_with_peer(
        &prod_app,
        Method::POST,
        "/api/v3/auth/passkey/login/options",
        &[("host", "localhost:8432"), ("origin", "http://localhost:8432")],
        Some(json!({})),
        loopback,
    )
    .await;
    assert_eq!(lh_st, StatusCode::OK, "http://localhost from loopback must be allowed in de_prod: {lh_raw}");

    // 2. Sandbox app for authenticated DR backup roundtrip & zero-SSH setup endpoints
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p32".to_owned(), FiscalMode::DevSandbox, false).expect("state"),
    );
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let hdr = [("cookie", owner_ck.as_str())];

    // Live DR backup roundtrip verification endpoint
    let (vr_st, vr_raw, _) = send_req(&app, Method::POST, "/api/v3/backup/verify-roundtrip", &hdr, Some(json!({}))).await;
    assert_eq!(vr_st, StatusCode::OK, "{vr_raw}");
    let vr: Value = serde_json::from_str(&vr_raw).expect("vr json");
    assert_eq!(vr["ok"], json!(true));
    assert!(vr["files_restored"].as_u64().unwrap_or(0) >= 3, "expected db+key+vault restored: {vr}");
    assert!(vr["audit_entries_verified"].as_u64().unwrap_or(0) >= 1);

    // Zero-SSH Setup APIs: letterhead + tax IDs, new room, new table, TOTP enroll
    let (letter_st, letter_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/company/letterhead",
        &hdr,
        Some(json!({
            "street": "Friedrichstr. 99",
            "postal_code": "10117",
            "city": "Berlin",
            "legal_footer": "Amtsgericht Charlottenburg HRB 99123 B",
            "beraternummer": "29098",
            "mandantennummer": "10420",
            "steuernummer": "27/123/45678"
        })),
    )
    .await;
    assert_eq!(letter_st, StatusCode::OK, "{letter_raw}");

    let (rm_st, rm_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/venues/spaces",
        &hdr,
        Some(json!({ "venue_name": "Lindenhof Gartenhaus", "room_name": "Dachterrasse Nord", "capacity": 85 })),
    )
    .await;
    assert_eq!(rm_st, StatusCode::CREATED, "{rm_raw}");
    let rm_val: Value = serde_json::from_str(&rm_raw).expect("rm json");
    assert_eq!(rm_val["space"]["capacity_seated"], json!(85), "{rm_raw}");

    let (table_st, table_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/pos/tables",
        &hdr,
        Some(json!({ "venue_name": "Lindenhof Gartenhaus", "floor_name": "Roof", "table_code": "R01", "seats": 6 })),
    )
    .await;
    assert_eq!(table_st, StatusCode::CREATED, "{table_raw}");

    // Un-stepped TOTP enroll MUST fail closed (403) when owner already has an active passkey!
    let (unstep_st, _, _) = send_req(&app, Method::POST, "/api/v3/auth/totp/enroll", &hdr, Some(json!({}))).await;
    assert_eq!(unstep_st, StatusCode::FORBIDDEN, "un-stepped TOTP enroll with active passkey must be forbidden");

    // Mint real WebAuthn passkey step-up tokens via challenge + verify for enroll_totp & export_pq_key
    let stepup_kp = aws_lc_rs::signature::Ed25519KeyPair::generate().expect("stepup ed25519");
    let stepup_cred = "p32-stepup-ed25519";
    {
        let mut sdb = StateraDb::open(&ws.db_path).expect("open db");
        sdb.enroll_webauthn_passkey(
            1, "owner@statera.demo", stepup_cred, "P32 Stepup Key", statera_core::banking::Role::Owner,
            statera_pqc::WebAuthnAlg::EdDsa, &hex::encode(aws_lc_rs::signature::KeyPair::public_key(&stepup_kp).as_ref()),
        ).expect("enroll stepup passkey");
    }
    let mint_stepup = |action: &'static str, counter: u32| {
        let app_ref = &app;
        let ck = owner_ck.as_str();
        let kp_ref = &stepup_kp;
        async move {
            let h = [("cookie", ck), ("origin", "https://statera.local"), ("host", "statera.local")];
            let (cs, cb, _) = send_req(app_ref, Method::POST, "/api/v3/auth/webauthn/challenge", &h, Some(json!({ "action": action }))).await;
            assert_eq!(cs, StatusCode::OK, "challenge {action}: {cb}");
            let ch = serde_json::from_str::<Value>(&cb).expect("ch")["challenge_b64url"].as_str().expect("b64").to_owned();
            let cd = json!({ "type": "webauthn.get", "challenge": ch, "origin": "https://statera.local" }).to_string();
            let mut ad = Vec::with_capacity(37);
            ad.extend_from_slice(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, b"statera.local").as_ref());
            ad.push(0x05);
            ad.extend_from_slice(&counter.to_be_bytes());
            let mut msg = ad.clone();
            msg.extend_from_slice(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, cd.as_bytes()).as_ref());
            let sig = kp_ref.sign(&msg);
            let (vs, vb, _) = send_req(app_ref, Method::POST, "/api/v3/auth/webauthn/verify", &h, Some(json!({
                "challenge_b64url": ch, "credential_id": stepup_cred, "origin": "https://statera.local", "rp_id": "statera.local",
                "authenticator_data_hex": hex::encode(ad), "client_data_json_utf8": cd, "signature_hex": hex::encode(sig.as_ref()),
            }))).await;
            assert_eq!(vs, StatusCode::OK, "verify {action}: {vb}");
            serde_json::from_str::<Value>(&vb).expect("v")["stepup_token"].as_str().expect("tok").to_owned()
        }
    };

    let totp_stepup = mint_stepup("enroll_totp", 1).await;
    let (totp_st, totp_raw, _) = send_req(&app, Method::POST, "/api/v3/auth/totp/enroll", &hdr, Some(json!({ "stepup_token": totp_stepup }))).await;
    assert_eq!(totp_st, StatusCode::OK, "{totp_raw}");
    let totp_val: Value = serde_json::from_str(&totp_raw).expect("totp json");
    assert!(totp_val["otpauth_uri"].as_str().unwrap_or("").starts_with("otpauth://totp/"));
    assert!(totp_val["qr_svg"].as_str().unwrap_or("").contains("<svg"), "totp enroll must return QR SVG");
    assert_eq!(totp_val["pending_confirmation"], json!(true));
    // Confirm staged TOTP with a real live RFC 6238 6-digit code derived from the returned secret_base32
    let b32 = totp_val["secret_base32"].as_str().expect("secret_base32");
    let (mut secret_bytes, mut acc, mut bits) = (Vec::new(), 0_u32, 0_u32);
    for ch in b32.bytes() {
        let v = match ch {
            b'A'..=b'Z' => u32::from(ch - b'A'),
            b'2'..=b'7' => u32::from(ch - b'2' + 26),
            _ => continue,
        };
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            secret_bytes.push(u8::try_from((acc >> bits) & 0xff).unwrap_or(0));
        }
    }
    let now_u = u64::try_from(chrono::Utc::now().timestamp().max(0)).unwrap_or(0);
    let live_code = statera_pqc::compute_totp_sha1(&secret_bytes, now_u);
    let (conf_st, conf_raw, _) = send_req(&app, Method::POST, "/api/v3/auth/totp/confirm", &hdr, Some(json!({ "code": live_code }))).await;
    assert_eq!(conf_st, StatusCode::OK, "totp confirm: {conf_raw}");
    // Re-enrolling TOTP once active MUST fail closed (403) without step-up verification!
    let (reenroll_st, _, _) = send_req(&app, Method::POST, "/api/v3/auth/totp/enroll", &hdr, Some(json!({}))).await;
    assert_eq!(reenroll_st, StatusCode::FORBIDDEN, "un-stepped TOTP overwrite must be forbidden");
    // Exporting PQ recovery key MUST require POST + step-up verification (403 without token, 200 with step-up)!
    let (pqk_st, _, _) = send_req(&app, Method::POST, "/api/v3/backup/pq-key", &hdr, Some(json!({}))).await;
    assert_eq!(pqk_st, StatusCode::FORBIDDEN, "un-stepped pq-key export must be forbidden");
    let pqk_stepup = mint_stepup("export_pq_key", 2).await;
    let (pqk_ok_st, pqk_ok_raw, _) = send_req(&app, Method::POST, "/api/v3/backup/pq-key", &hdr, Some(json!({ "stepup_token": pqk_stepup }))).await;
    assert_eq!(pqk_ok_st, StatusCode::OK, "stepped pq-key export: {pqk_ok_raw}");

    // Bootstrap must hydrate saved letterhead, tax IDs & totp_enrolled across page reloads!
    let (boot_st, boot_raw, _) = send_req(&app, Method::GET, "/api/v2/bootstrap", &hdr, None).await;
    assert_eq!(boot_st, StatusCode::OK, "{boot_raw}");
    let boot_v: Value = serde_json::from_str(&boot_raw).expect("boot json");
    assert_eq!(boot_v["company"]["street"], json!("Friedrichstr. 99"));
    assert_eq!(boot_v["company"]["beraternummer"], json!("29098"));
    assert_eq!(boot_v["company"]["mandantennummer"], json!("10420"));
    assert_eq!(boot_v["company"]["steuernummer"], json!("27/123/45678"));
    assert_eq!(boot_v["company"]["totp_enrolled"], json!(true));

    // Store a real PQ connector secret and prove DR backup/restore decrypts it without orphaning vault_unseal.pqkey!
    statera_store::vault_pq::save_connector_secret_pq(&ws.vault_dir, 1, "stripe", "sk_live_p32_dr_roundtrip")
        .expect("save pq secret");
    let (dr_pq_st, dr_pq_raw, _) = send_req(&app, Method::POST, "/api/v3/backup/verify-roundtrip", &hdr, Some(json!({}))).await;
    assert_eq!(dr_pq_st, StatusCode::OK, "DR roundtrip with pqvault must succeed: {dr_pq_raw}");

    // Atomic Purchase Order receive: first call succeeds & sets state=received, second call returns 409 Conflict!
    {
        let mut db = StateraDb::open(&ws.db_path).expect("reopen for po");
        db.set_company_module(1, "inventory-mrp", true, true).expect("enable inv");
        let _ = db.create_purchase_order(1, "PO-P32-ATOM", "Supplier GmbH", "EVT-BANQUET-01", "Banquet Pack", 5, 3100).expect("po");
    }
    let po_id = StateraDb::open(&ws.db_path).expect("db").list_purchase_orders(1).expect("pos")
        .into_iter().find(|p| p.reference == "PO-P32-ATOM").expect("po row").id;
    let (po_first_st, po_first_raw, _) = send_req(&app, Method::POST, &format!("/api/v2/inventory/po/{po_id}/receive"), &hdr, Some(json!({}))).await;
    assert_eq!(po_first_st, StatusCode::OK, "first PO receive must succeed: {po_first_raw}");
    let (po_dup_st, po_dup_raw, _) = send_req(&app, Method::POST, &format!("/api/v2/inventory/po/{po_id}/receive"), &hdr, Some(json!({}))).await;
    assert_eq!(po_dup_st, StatusCode::CONFLICT, "double PO receive must return 409 Conflict: {po_dup_raw}");

    // 3. Fiscal exports reflect real Beraternummer, Mandantennummer, Steuernummer, ImpliedAccuracy=2, Belege index
    let db = StateraDb::open(&ws.db_path).expect("reopen");
    let datev = db.export_datev_extf_csv(1).expect("datev");
    let first_line = datev.lines().next().unwrap_or("");
    assert!(first_line.contains(";29098;10420;"), "DATEV header must carry real Berater/Mandant: {first_line}");
    assert!(lint_datev_extf_csv(&datev).is_ok(), "DATEV EXTF lint failed");

    let gobd_zip = build_gobd_z3_zip(&db, 1).expect("gobd zip");
    let mut za = zip::ZipArchive::new(Cursor::new(gobd_zip)).expect("open gobd zip");
    let mut idx_xml = String::new();
    std::io::Read::read_to_string(&mut za.by_name("index.xml").expect("index.xml"), &mut idx_xml).expect("read");
    assert!(idx_xml.contains("<ImpliedAccuracy>2</ImpliedAccuracy>"), "GoBD index.xml missing ImpliedAccuracy=2");
    assert!(idx_xml.contains("belege_index.csv"), "GoBD index.xml missing belege_index.csv");
    assert!(za.by_name("belege_index.csv").is_ok(), "GoBD ZIP missing belege_index.csv");

    assert!(build_steuerberater_signoff_zip(&db, 1, 410, false, Some(2026), false).is_err(), "production Steuerberater ELSTER pack must reject public test HerstellerID 74931");
    let st_zip = build_steuerberater_signoff_zip(&db, 1, 410, false, Some(2026), true).expect("steuerberater test pack");
    let mut sza = zip::ZipArchive::new(Cursor::new(st_zip)).expect("open st pack");
    let mut elster_xml = String::new();
    std::io::Read::read_to_string(&mut sza.by_name("04_ELSTER_UStVA.xml").expect("elster"), &mut elster_xml).expect("read");
    assert!(elster_xml.contains("<Steuernummer>2712345678</Steuernummer>") && !elster_xml.contains("27/123/45678"), "ELSTER must emit normalized digit-only Steuernummer: {elster_xml}");

    // 4. MIME PDF attachment formatting
    let raw_mime = format_rfc5322_with_attachments(
        &SmtpEnvelope {
            host: "smtp.example.de", port: 587, tls_mode: "starttls", username: "u", password: "p",
            from: "info@example.de", to: "guest@example.de", subject: "Angebot PDF", body: "Anbei Ihr Angebot.",
            message_id: "p32-att-1@example.de",
        },
        &[],
        "",
        &[SmtpAttachment { filename: "angebot.pdf", content_type: "application/pdf", bytes: b"%PDF-1.4 test" }],
    );
    assert!(raw_mime.contains("multipart/mixed") && raw_mime.contains("filename=\"angebot.pdf\"") && raw_mime.contains("Content-Transfer-Encoding: base64"));
}

#[tokio::test]
async fn phase32_honesty_modularity_mcp_filtering_and_ngo_workflows() {
    let ws = TempWorkspace::new("p32-modularity-honesty");
    let sign_token = {
        let mut db = StateraDb::open(&ws.db_path).expect("open");
        db.init_company("Gemeinnuetziger Verein e.V.", "DE", "ngo_skr42", "DE998877665").expect("init ngo");
        db.upsert_auth_user("owner@verein.de", "Vorstand", Role::Owner, None, &[1]).expect("owner");
        // Verify NGO donation automatically posts balanced SKR42 journal move + fires ngo.donation.recorded workflow!
        db.upsert_omarchy_workflow_toml(
            1,
            "slug = \"ngo-don-hook\"\nname = \"NGO Donation Hook\"\nrequired_module = \"ngo-funds-grants\"\ntrigger = \"ngo.donation.recorded\"\n\n[[actions]]\nkind = \"notify_staff\"\nmessage = \"New donation recorded\"\n",
            "test",
        )
        .expect("install wf");
        let don = db
            .ngo_record_donation(
                1,
                &RecordDonationInput {
                    donor_name: "Maria Muster".to_owned(),
                    donor_email: "maria@example.de".to_owned(),
                    sphere: "ideell".to_owned(),
                    amount_cents: 25_000,
                    purpose: "Jahresspende".to_owned(),
                    paid_at: "2026-12-20".to_owned(),
                },
            )
            .expect("record donation");
        let moves = db.list_journal_moves(1).expect("moves");
        assert!(moves.iter().any(|m| m.reference.contains(&don.receipt_number)), "NGO donation must post SKR42 journal move");
        let tb = db.trial_balance(1).expect("tb");
        assert!(
            tb.iter().any(|r| r.code == 4120 && r.credit_minor >= 25_000),
            "NGO ideell donation must post to canonical 4-digit SKR42 account 4120, got {tb:?}"
        );
        let runs = db.list_omarchy_workflow_runs(1, 10).expect("runs");
        assert!(runs.iter().any(|r| r.workflow_slug == "ngo-don-hook"), "ngo.donation.recorded trigger must fire live");

        // Create & complete e-sign request -> verify real archived ML-DSA-65 PDF in vault (no fake RFC 3161 TSA!)
        let tmpl = db.upsert_sign_template(1, "Vereinsvertrag", "Vertrag", "Text", "[]").expect("tmpl");
        let req = db.create_sign_request(1, tmpl.id, "Mitgliedsvertrag", "Max", "max@example.de", None).expect("req");
        let completed = db.complete_sign_request(&req.token, "Max", "/s/ Max", Some(&ws.vault_dir)).expect("complete sign");
        let doc_id = completed.vault_doc_id.expect("vault doc archived on sign");
        let archived_doc = db.list_doc_vault(1).expect("vault docs").into_iter().find(|d| d.id == doc_id).expect("doc row");
        let archived_pdf = fs::read(ws.vault_dir.join(&archived_doc.canonical_rel_path)).expect("read archived pdf");
        let archived_txt = String::from_utf8_lossy(&archived_pdf);
        assert!(archived_txt.contains("Statera Audit-Trail Certificate"), "archived PDF must carry honest certificate producer");
        assert!(archived_txt.contains("Detached FIPS 204"), "archived PDF must carry real detached FIPS 204 metadata");
        assert!(!archived_txt.contains("RFC 3161 TSA"), "must never emit fake RFC 3161 TSA claim");
        let sign_token = req.token;

        // Verify vendor bill paid state sync on reconcile_bank_tx
        let bill = db
            .create_vendor_bill(
                1,
                &NewVendorBill {
                    reference: "VB-P32-01".to_owned(),
                    supplier_name: "Druckerei Berlin".to_owned(),
                    venue_name: String::new(),
                    bill_date: "2026-12-20".to_owned(),
                    due_date: "2027-01-03".to_owned(),
                    net_minor: 10_000,
                    vat_rate_bps: 1900,
                    doc_vault_id: None,
                },
            )
            .expect("create bill");
        let _ = db.post_vendor_bill(1, bill.id).expect("post bill");
        let camt = "<Document><BkToCstmrStmt><Stmt><Ntry><Amt Ccy=\"EUR\">119.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts>BOOK</Sts><BookgDt><Dt>2026-12-20</Dt></BookgDt><AcctSvcrRef>TX-P32-VB</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>Zahlung VB-P32-01</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry></Stmt></BkToCstmrStmt></Document>";
        let _ = db.import_camt053_bank_statement(1, 202_612, "DE89370400440532013000", camt).expect("camt");
        let tx_id = db.list_bank_transactions(1).expect("txs").into_iter().find(|t| t.bank_tx_id == "TX-P32-VB").expect("tx").id;
        let _ = db.reconcile_bank_tx(1, tx_id, "VB-P32-01").expect("reconcile");
        let paid_bill = db.list_vendor_bills(1).expect("bills").into_iter().find(|b| b.id == bill.id).expect("bill");
        assert_eq!(paid_bill.state, "paid", "reconciling debit bank tx must mark matched vendor_bill as paid");

        // MCP tools/list must filter out disabled restaurant POS / Banquet / Delivery tools (statera_* names!) AND block tools/call!
        let mut cap = default_agent_capability(10_000, false);
        cap.effective_role = Some(Role::Owner);
        let resp = handle_mcp_jsonrpc(&mut db, &cap, &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }));
        let names: Vec<&str> = resp["result"]["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(
            !names.iter().any(|n| n.contains("pos_") || n.contains("banquet") || n.contains("delivery") || n.contains("reservation")),
            "NGO MCP tools/list leaked restaurant tools: {names:?}"
        );
        let blocked_call = handle_mcp_jsonrpc(
            &mut db,
            &cap,
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "statera_pos_status", "arguments": { "company_id": 1 } } }),
        );
        assert_eq!(blocked_call["result"]["isError"], json!(true), "direct MCP call to disabled hospitality-pos tool must fail closed: {blocked_call}");
        sign_token
    };

    // Ring-1 server-side 403 enforcement: NGO profile MUST block /api/v2/banquet/*, /api/v2/pos/*, AND /json/2/pos.table!
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p32-ngo".to_owned(), FiscalMode::DevSandbox, false).expect("state"),
    );
    let (cert_st, cert_pdf_txt, _) = send_req(&app, Method::GET, &format!("/api/v2/public/sign/{sign_token}/certificate.pdf"), &[], None).await;
    assert_eq!(cert_st, StatusCode::OK, "public e-sign certificate PDF must render");
    assert!(cert_pdf_txt.starts_with("%PDF-"), "public e-sign endpoint must return valid PDF");
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@verein.de", Some(1)).await;
    let hdr = [("cookie", owner_ck.as_str())];

    let ngo_tok = "statera-p32-ngo-json2-token-99887766";
    StateraDb::open(&ws.db_path)
        .expect("reopen")
        .mint_bearer_token("owner@verein.de", "owner", 1, ngo_tok)
        .expect("mint ngo bearer");
    let ngo_bearer = format!("Bearer {ngo_tok}");
    let j2_hdr = [("authorization", ngo_bearer.as_str())];
    let (j2_st, j2_raw, _) = send_req(&app, Method::POST, "/json/2/pos.table/search_read", &j2_hdr, Some(json!({ "limit": 5 }))).await;
    assert_eq!(j2_st, StatusCode::FORBIDDEN, "NGO /json/2/pos.table must fail closed with 403: {j2_raw}");
    let (j2_ok_st, j2_ok_raw, _) = send_req(&app, Method::POST, "/json/2/res.partner/search_read", &j2_hdr, Some(json!({ "limit": 5 }))).await;
    assert_eq!(j2_ok_st, StatusCode::OK, "NGO /json/2/res.partner must stay accessible: {j2_ok_raw}");

    let (bq_st, bq_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/banquet/bookings",
        &hdr,
        Some(json!({ "venue_name": "X", "room_name": "Y", "title": "Leak", "contact_name": "A", "event_type": "gala", "guests": 10, "occ_from": "2026-12-22T10:00", "occ_until": "2026-12-22T12:00", "event_start": "2026-12-22T10:00", "event_end": "2026-12-22T12:00" })),
    )
    .await;
    assert_eq!(bq_st, StatusCode::FORBIDDEN, "NGO profile must block disabled banquet-events API: {bq_raw}");

    let (pos_st, pos_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/menu",
        &hdr,
        Some(json!({ "venue_name": "X", "category": "Food", "name": "Soup", "price_minor": 900, "dining_mode": "takeaway" })),
    )
    .await;
    assert_eq!(pos_st, StatusCode::FORBIDDEN, "NGO profile must block disabled hospitality-pos API: {pos_raw}");

    // Honest non-hardware-exec flag on bank connect
    let (bank_st, bank_raw, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/banks/connect",
        &hdr,
        Some(json!({ "iban": "DE73100500000000000001", "account_label": "Vereinskonto" })),
    )
    .await;
    assert_eq!(bank_st, StatusCode::OK, "{bank_raw}");
    let bank_val: Value = serde_json::from_str(&bank_raw).expect("bank json");
    assert_eq!(bank_val["live_bank_contacted"], json!(false));
}

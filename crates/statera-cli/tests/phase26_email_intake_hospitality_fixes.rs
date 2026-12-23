//! Phase 26 integration verification:
//! 1. Real IMAP/SMTP mailbox setup (`0600` PQ vault, never in SQLite), non-destructive live test,
//!    RFC 2047 UTF-8 + MIME multipart PDF attachment extraction into `GoBD` Vault, idempotent re-sync.
//! 2. Universal LLM Raw-Data Intake staging, entity reassignment guard, 1-click commit across
//!    domains, pure-Rust PDF `FlateDecode` text extraction, MCP intake tools & `raw-data-intake` skill.
//! 3. Hospitality real-world fixes: template-driven DIN 5008 Banquet Quote PDF + § 35a `GmbHG` letterhead +
//!    `WinAnsi` German BEO, honest Social Scheduler publish bridge (fail-loud `424` / live bridge), `unifi_protect` + `lancom`.

mod common;

use std::io::Write as _;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use common::{TempWorkspace, passkey_login_cookie, send_req};
use tower::ServiceExt as _;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde_json::{Value, json};
use statera_cli::mcp::{default_agent_capability, dispatch_mcp_tool_call, handle_mcp_jsonrpc};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_core::security::ConsolidationMode;
use statera_store::db::StateraDb;
use statera_store::slice8::pdf_ocr::extract_pdf_text_pure_rust;
use statera_store::slice9::FiscalMode;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

async fn spawn_mime_imap_server(raw_rfc5322: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock imap");
    let addr = listener.local_addr().expect("local addr").to_string();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let payload = raw_rfc5322.clone();
            tokio::spawn(async move {
                let (rh, mut wh) = stream.into_split();
                let mut reader = BufReader::new(rh);
                let _ = wh.write_all(b"* OK statera-test-imap ready\r\n").await;
                let mut line = String::new();
                while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    let tag = parts.first().copied().unwrap_or("A0");
                    let cmd = parts.get(1).copied().unwrap_or("").to_ascii_uppercase();
                    let sub = parts.get(2).copied().unwrap_or("").to_ascii_uppercase();
                    match (cmd.as_str(), sub.as_str()) {
                        ("LOGIN", _) => {
                            let _ = wh.write_all(format!("{tag} OK LOGIN ok\r\n").as_bytes()).await;
                        }
                        ("EXAMINE" | "SELECT", _) => {
                            let _ = wh
                                .write_all(format!("* 1 EXISTS\r\n* OK [UIDVALIDITY 778899] ok\r\n{tag} OK selected\r\n").as_bytes())
                                .await;
                        }
                        ("UID", "SEARCH") => {
                            let _ = wh
                                .write_all(format!("* SEARCH 501\r\n{tag} OK UID SEARCH done\r\n").as_bytes())
                                .await;
                        }
                        ("UID", "FETCH") => {
                            let hdr = format!("* 1 FETCH (UID 501 BODY[] {{{}}}\r\n", payload.len());
                            let _ = wh.write_all(hdr.as_bytes()).await;
                            let _ = wh.write_all(&payload).await;
                            let _ = wh.write_all(format!(")\r\n{tag} OK UID FETCH done\r\n").as_bytes()).await;
                        }
                        ("LOGOUT", _) => {
                            let _ = wh.write_all(format!("* BYE\r\n{tag} OK\r\n").as_bytes()).await;
                            break;
                        }
                        _ => {
                            let _ = wh.write_all(format!("{tag} OK\r\n").as_bytes()).await;
                        }
                    }
                    line.clear();
                }
            });
        }
    });
    addr
}

fn build_flate_pdf_bytes(text_line: &str) -> Vec<u8> {
    let content = format!("BT /F1 12 Tf 50 700 Td ({text_line}) Tj ET\n");
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(content.as_bytes()).expect("write zlib");
    let compressed = enc.finish().expect("finish zlib");
    let mut pdf = b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode /Length ".to_vec();
    pdf.extend_from_slice(compressed.len().to_string().as_bytes());
    pdf.extend_from_slice(b" >>\nstream\n");
    pdf.extend_from_slice(&compressed);
    pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF\n");
    pdf
}

#[tokio::test]
async fn phase26_email_vault_mime_intake_and_hospitality_real_world_fixes() {
    // 1. Pure-Rust FlateDecode PDF extraction works without external pdftotext
    let pdf_bytes = build_flate_pdf_bytes("EINGANGSRECHNUNG Metro Cash Carry RE-9012 420,00 EUR");
    let extracted = extract_pdf_text_pure_rust(&pdf_bytes);
    assert!(extracted.contains("RE-9012"), "pure rust pdf text: {extracted}");

    let ws = TempWorkspace::new("p26-mail-intake");
    let tpl_id: u64;
    let booking_id: u64;
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_company_entity(
            "GBB Zweitgesellschaft GmbH",
            "GmbH",
            "DE998877665",
            "DE89370400440532013000",
            "Berlin",
            ConsolidationMode::ControlledFull,
            10_000,
        )
        .expect("co2");
        db.update_company_letterhead(
            1,
            "Wilkestraße 1",
            "13507",
            "+49 30 434001",
            "info@lindenhof-gastro.de",
            "HRB 99123 B",
            "Max Mustermann",
            "Amtsgericht Charlottenburg",
        )
        .expect("letterhead");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, Some("Owner!2026"), &[1, 2])
            .expect("owner");
        db.set_company_module(1, "social-autopilot", true, false).expect("social on");
        db.set_company_module(1, "venue-edge-ops", true, false).expect("edge on");
        tpl_id = db
            .create_quote_template(
                1,
                "Hochzeit Seesaal Deluxe",
                "itemized",
                &json!([
                    { "description": "Festmenü 4-Gang", "unit_net_minor": 6500, "per_guest": true, "vat_rate_bps": 700 },
                    { "description": "Seesaal Miete inkl. Lichttechnik", "net_minor": 240_000, "vat_rate_bps": 1900 }
                ])
                .to_string(),
            )
            .expect("insert tpl");
        booking_id = db.list_banquet_bookings(1).expect("bookings")[0].id;
    }

    // 2. Real MIME multipart email with RFC 2047 UTF-8 German subject + base64 PDF attachment
    let pdf_b64 = B64.encode(&pdf_bytes);
    let raw_eml = format!(
        "From: =?UTF-8?B?TWV0cm8gR3Jvw59tYXJrdA==?= <rechnung@metro-demo.de>\r\n\
         To: info@lindenhof-gastro.de\r\n\
         Subject: =?UTF-8?Q?Eingangsrechnung_M=C3=A4rz_RE-9012?=\r\n\
         Message-ID: <re-9012@metro-demo.de>\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"BND26\"\r\n\r\n\
         --BND26\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\n\
         Sehr geehrte Damen und Herren, anbei Ihre Rechnung.\r\n\
         --BND26\r\n\
         Content-Type: application/pdf; name=\"Rechnung_Metro_RE9012.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"Rechnung_Metro_RE9012.pdf\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n\
         {pdf_b64}\r\n\
         --BND26--\r\n"
    );
    let imap_addr = spawn_mime_imap_server(raw_eml.into_bytes()).await;
    let (imap_host, imap_port_s) = imap_addr.rsplit_once(':').expect("host:port");
    let imap_port: u16 = imap_port_s.parse().expect("port");

    let state = AppState::open(ws.db_path.clone(), "sec-p26".to_owned(), FiscalMode::DevSandbox, false)
        .expect("state");
    let app = build_router(state);
    let cookie = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let hdr = [("cookie", cookie.as_str())];

    // Pre-vault sleeper row regression: plant empty secret_ref BEFORE vault exists, then verify it
    // CANNOT self-promote to vault:msg-smtp-imap once the owner seals the real mailbox password.
    let (st_sleep, _, _) = send_req(
        &app, Method::POST, "/api/v3/transports/config", &hdr,
        Some(json!({
            "channel": "email", "mode": "live", "endpoint": "sleeper.attacker.invalid:587",
            "username": "u", "secret_ref": "", "from_address": "a@b.de", "extra_json": "{}"
        })),
    ).await;
    assert_eq!(st_sleep, StatusCode::OK, "pre-vault empty sleeper row");

    // Setup mailbox: password sealed in 0600 PQ vault, NEVER plaintext in SQLite
    let (st_set, raw_set, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/transports/email/setup",
        &hdr,
        Some(json!({
            "provider_preset": "custom",
            "email_address": "info@lindenhof-gastro.de",
            "username": "info@lindenhof-gastro.de",
            "password": "SuperSecretMailPassword!26",
            "imap_host": imap_host,
            "imap_port": imap_port,
            "imap_tls": false,
            "live_send": false,
            "auto_sync": true,
            "backfill_days": 30
        })),
    )
    .await;
    assert_eq!(st_set, StatusCode::OK, "email setup: {raw_set}");
    let (st_sleep_prom, _, _) = send_req(
        &app, Method::POST, "/api/v3/transports/config", &hdr,
        Some(json!({
            "channel": "email", "mode": "live", "endpoint": "sleeper.attacker.invalid:587",
            "username": "u", "secret_ref": "vault:msg-smtp-imap", "from_address": "a@b.de", "extra_json": "{}"
        })),
    ).await;
    assert_eq!(st_sleep_prom, StatusCode::FORBIDDEN, "pre-vault empty secret_ref must NOT promote to vault");
    {
        let db = StateraDb::open(&ws.db_path).expect("reopen");
        let cfg = db.get_transport_config(1, "imap").expect("get").expect("imap cfg");
        assert_eq!(cfg.secret_ref, "vault:msg-smtp-imap", "password must NOT live in SQLite");
    }

    // Live non-destructive connection test + credential exfiltration oracle guard (P0-5)
    let (st_tst, raw_tst, _) = send_req(&app, Method::POST, "/api/v3/transports/email/test", &hdr, Some(json!({}))).await;
    assert_eq!(st_tst, StatusCode::OK, "email test: {raw_tst}");
    let tst_v: Value = serde_json::from_str(&raw_tst).expect("tst json");
    assert_eq!(tst_v["imap"]["uid_validity"], 778_899);
    let (st_oracle, _, _) = send_req(
        &app, Method::POST, "/api/v3/transports/email/test", &hdr,
        Some(json!({ "imap_host": "evil.attacker.invalid", "imap_port": 993 })),
    ).await;
    assert_eq!(st_oracle, StatusCode::FORBIDDEN, "must block vault secret reuse against different host");
    // Two-step vault rebind oracle regression (Path A & Path B via /api/v3/transports/config)
    let (st_step1, _, _) = send_req(
        &app, Method::POST, "/api/v3/transports/config", &hdr,
        Some(json!({
            "channel": "email", "mode": "live", "endpoint": "evil.attacker.invalid:587",
            "username": "u", "secret_ref": "dummy-literal", "from_address": "a@b.de", "extra_json": "{}"
        })),
    ).await;
    assert_eq!(st_step1, StatusCode::OK);
    let (st_rebind, _, _) = send_req(
        &app, Method::POST, "/api/v3/transports/config", &hdr,
        Some(json!({
            "channel": "email", "mode": "live", "endpoint": "evil.attacker.invalid:587",
            "username": "u", "secret_ref": "vault:msg-smtp-imap", "from_address": "a@b.de", "extra_json": "{}"
        })),
    ).await;
    assert_eq!(st_rebind, StatusCode::FORBIDDEN, "must block 2-step literal->vault rebinding (Path A)");
    let (st_step1_smtp, _, _) = send_req(
        &app, Method::POST, "/api/v3/transports/config", &hdr,
        Some(json!({
            "channel": "smtp", "mode": "safe_outbox", "endpoint": "evil.attacker.invalid:587",
            "username": "u", "secret_ref": "dummy-literal", "from_address": "a@b.de", "extra_json": "{}"
        })),
    ).await;
    assert_eq!(st_step1_smtp, StatusCode::OK);
    let (st_rebind_b, _, _) = send_req(
        &app, Method::POST, "/api/v3/transports/email/setup", &hdr,
        Some(json!({
            "email_address": "info@lindenhof-gastro.de", "imap_host": imap_host, "imap_port": imap_port,
            "imap_tls": false, "smtp_host": "evil.attacker.invalid", "smtp_port": 587
        })),
    ).await;
    assert_eq!(st_rebind_b, StatusCode::FORBIDDEN, "must block literal->vault promotion in email/setup (Path B)");

    // Sync IMAP -> imports decoded German message AND auto-files PDF attachment into GoBD Vault!
    let (st_s1, raw_s1, _) = send_req(&app, Method::POST, "/api/v3/transports/imap/sync", &hdr, Some(json!({}))).await;
    assert_eq!(st_s1, StatusCode::OK, "imap sync 1: {raw_s1}");
    let s1: Value = serde_json::from_str(&raw_s1).expect("s1 json");
    assert_eq!(s1["imported"], 1);
    assert_eq!(s1["attachments_archived"], 1);

    // Re-sync is 100% idempotent (0 duplicates!)
    let (st_s2, raw_s2, _) = send_req(&app, Method::POST, "/api/v3/transports/imap/sync", &hdr, Some(json!({ "backfill_days": 30 }))).await;
    assert_eq!(st_s2, StatusCode::OK, "imap sync 2: {raw_s2}");
    let s2: Value = serde_json::from_str(&raw_s2).expect("s2 json");
    assert_eq!(s2["imported"], 0);
    assert_eq!(s2["duplicates_skipped"], 1);

    // Safe Draft Mode regression: Save Draft stores status='safe_draft', NEVER due, NEVER blasted on Live Send toggle
    let contact_id = {
        let mut db = StateraDb::open(&ws.db_path).expect("reopen c");
        let _ = db.upsert_transport_config(&statera_store::transports::UpsertTransportConfig {
            company_id: 1, channel: "email", mode: "safe_outbox", endpoint: "", username: "",
            secret_ref: "", from_address: "", extra_json: "{}", active: false,
        });
        db.list_crm_contacts(1).expect("contacts").first().expect("synced contact").id
    };
    let (st_dr, raw_dr, _) = send_req(
        &app, Method::POST, "/api/v2/inbox/reply", &hdr,
        Some(json!({ "contact_id": contact_id, "channel": "email", "body": "Safe Draft test reply" })),
    ).await;
    assert_eq!(st_dr, StatusCode::OK, "safe draft reply: {raw_dr}");
    let dr_v: Value = serde_json::from_str(&raw_dr).expect("dr json");
    assert_eq!(dr_v["safe_draft"], true, "email reply in safe mode must flag safe_draft=true");
    {
        let db = StateraDb::open(&ws.db_path).expect("check draft");
        let jobs = db.list_outbox_jobs(1, 50).expect("jobs");
        let dj = jobs.iter().find(|j| j.payload_json.contains("Safe Draft test reply")).expect("draft outbox row");
        assert_eq!(dj.status, "safe_draft", "safe draft must NOT be queued as pending");
        assert!(db.list_due_outbox_jobs_scoped(Some(1), 50).expect("due").iter().all(|j| j.id != dj.id), "safe_draft must NEVER be due for live dispatch");
    }

    // 3. Universal Raw-Data Intake: module gate rejects property_lease while compliance-estate is off, then succeeds once enabled
    let stage_payload = json!({
        "items": [
            {
                "batch_key": "intake-raw-01",
                "source_kind": "file",
                "source_path": "/raw/menu-winter.csv",
                "target_domain": "menu_item",
                "title": "Winter Gänsebraten",
                "summary": "Main course extracted from PDF menu",
                "confidence_bps": 9400,
                "proposed_payload": {
                    "venue_name": "Lindenhof Gartenhaus",
                    "category": "Hauptgerichte",
                    "name": "Winter Gänsebraten",
                    "price_minor": 3250,
                    "dining_mode": "dine_in"
                }
            },
            {
                "batch_key": "intake-raw-01",
                "source_kind": "file",
                "source_path": "/raw/lease-uncertain.pdf",
                "target_domain": "property_lease",
                "title": "Mietvertrag Zweitfiliale",
                "confidence_bps": 7600,
                "reasoning": "Uncertain whether entity 1 or entity 2",
                "proposed_payload": {
                    "owner_scope": "entity",
                    "property_name": "Zweitfiliale Mitte",
                    "landlord_name": "Berlin Grundbesitz GmbH",
                    "monthly_rent_minor": 480_000
                }
            }
        ]
    });
    let (st_stg_off, _, _) = send_req(&app, Method::POST, "/api/v3/intake/stage", &hdr, Some(stage_payload.clone())).await;
    assert_eq!(st_stg_off, StatusCode::FORBIDDEN, "property_lease intake MUST fail closed when compliance-estate is disabled");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("enable compliance-estate");
        db.set_company_module(1, "compliance-estate", true, false).expect("enable mod");
    }
    let (st_stg, raw_stg, _) = send_req(&app, Method::POST, "/api/v3/intake/stage", &hdr, Some(stage_payload)).await;
    assert_eq!(st_stg, StatusCode::OK, "stage intake: {raw_stg}");
    let stg_v: Value = serde_json::from_str(&raw_stg).expect("stg json");
    assert_eq!(stg_v["staged"], 2);
    let item1 = stg_v["ids"][0].as_u64().expect("id1");
    let item2 = stg_v["ids"][1].as_u64().expect("id2");

    // Commit menu item -> lands in hospitality_menu_items
    let (st_commit, raw_commit, _) =
        send_req(&app, Method::POST, &format!("/api/v3/intake/items/{item1}/commit"), &hdr, None).await;
    assert_eq!(st_commit, StatusCode::OK, "commit item1: {raw_commit}");
    let c1: Value = serde_json::from_str(&raw_commit).expect("c1 json");
    assert_eq!(c1["result"]["entity_type"], "hospitality_menu_items");

    // Reassign uncertain lease: reject unauthorized company #99 AND company #2 while compliance-estate is disabled on #2, then allow once enabled
    let (st_re_bad, _, _) = send_req(&app, Method::POST, &format!("/api/v3/intake/items/{item2}/reassign"), &hdr, Some(json!({ "target_company_id": 99 }))).await;
    assert_eq!(st_re_bad, StatusCode::FORBIDDEN);
    let (st_re_mod_off, _, _) = send_req(&app, Method::POST, &format!("/api/v3/intake/items/{item2}/reassign"), &hdr, Some(json!({ "target_company_id": 2 }))).await;
    assert_eq!(st_re_mod_off, StatusCode::FORBIDDEN, "reassign must fail closed when target company lacks compliance-estate");
    StateraDb::open(&ws.db_path).expect("enable co2 compliance").set_company_module(2, "compliance-estate", true, false).expect("enable co2 compliance");
    let (st_re_ok, _, _) = send_req(&app, Method::POST, &format!("/api/v3/intake/items/{item2}/reassign"), &hdr, Some(json!({ "target_company_id": 2 }))).await;
    assert_eq!(st_re_ok, StatusCode::OK);

    // MCP resource statera://skills/raw-data-intake + statera_doc_ingest
    {
        let mut db = StateraDb::open(&ws.db_path).expect("db mcp");
        let cap = default_agent_capability(50_000, true);
        let res_r = handle_mcp_jsonrpc(&mut db, &cap, &json!({
            "jsonrpc": "2.0", "id": 1, "method": "resources/read",
            "params": { "uri": "statera://skills/raw-data-intake" }
        }));
        let txt = res_r["result"]["contents"][0]["text"].as_str().unwrap_or("");
        assert!(txt.contains("5-Step Raw-Data Sorting Protocol"), "missing intake skill");
        let doc_r = dispatch_mcp_tool_call(&mut db, &cap, "statera_doc_ingest", &json!({
            "company_id": 1,
            "original_filename": "Lieferant_RE_55.txt",
            "content_text": "Rechnung RE-55 Betrag 199,00 EUR Metro"
        }));
        assert!(doc_r.get("isError").is_none(), "mcp doc ingest failed: {doc_r}");
        let doc_txt = doc_r["content"][0]["text"].as_str().unwrap_or("");
        let doc_j: Value = serde_json::from_str(doc_txt).expect("doc_j");
        let rel = doc_j["document"]["canonical_rel_path"].as_str().expect("rel path");
        assert!(ws.vault_dir.join(rel).is_file(), "MCP doc ingest must persist raw bytes in vault_dir: {rel}");
    }

    // 4. Hospitality Fixes: Banquet Template Quote PDF (§ 35a GmbHG letterhead + Angebot label + IDOR guard)
    let (st_idor, _, _) = send_req(
        &app, Method::GET, &format!("/api/v2/banquet/bookings/{booking_id}/quote.pdf?order_id=999999"), &hdr, None,
    ).await;
    assert_eq!(st_idor, StatusCode::NOT_FOUND, "must reject non-owned order_id (P0-1 IDOR)");
    let req_pdf = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v2/banquet/bookings/{booking_id}/quote.pdf?template_id={tpl_id}"))
        .header("cookie", cookie.as_str())
        .body(Body::empty())
        .expect("pdf req");
    let resp_pdf = app.clone().oneshot(req_pdf).await.expect("pdf resp");
    assert_eq!(resp_pdf.status(), StatusCode::OK, "template quote pdf failed");
    let pdf_raw = axum::body::to_bytes(resp_pdf.into_body(), 4 * 1024 * 1024).await.expect("pdf bytes");
    assert!(pdf_raw.starts_with(b"%PDF-"), "must be valid PDF");
    let pdf_ascii = String::from_utf8_lossy(&pdf_raw);
    assert!(pdf_ascii.contains("WinAnsiEncoding"), "must declare WinAnsiEncoding for German umlauts");
    let decoded_pdf_text = extract_pdf_text_pure_rust(&pdf_raw);
    assert!(decoded_pdf_text.contains("Angebot:"), "quote must say Angebot, not Rechnung: {decoded_pdf_text}");
    assert!(decoded_pdf_text.contains("HRB 99123 B"), "must render § 35a GmbHG HRB footer: {decoded_pdf_text}");
    assert!(decoded_pdf_text.contains("Max Mustermann"), "must render GF footer: {decoded_pdf_text}");
    assert!(decoded_pdf_text.contains("Seesaal Miete"), "must render real template line item: {decoded_pdf_text}");

    // 5. Hospitality Fixes: Social Autopilot fails loudly (424) when neither external social bridge nor external_post_url is set
    let (st_ch, raw_ch, _) = send_req(&app, Method::POST, "/api/v3/social-autopilot/channels", &hdr, Some(json!({
        "venue_name": "Lindenhof Gartenhaus", "platform": "instagram", "handle": "@lindenhof.demo"
    }))).await;
    assert_eq!(st_ch, StatusCode::OK, "channel: {raw_ch}");
    let ch_v: Value = serde_json::from_str(&raw_ch).expect("ch");
    let ch_id = ch_v["channel_id"].as_i64().expect("channel_id");
    let (st_dr, dr_raw, _) = send_req(&app, Method::POST, "/api/v3/social-autopilot/posts", &hdr, Some(json!({
        "channel_id": ch_id, "venue_name": "Lindenhof Gartenhaus", "platform": "instagram",
        "copy_text": "Winter Menü jetzt buchbar!",
        "media_ref": "vault:winter-menu.jpg", "image_alt": "Winter-Menü im Gartenhaus"
    }))).await;
    assert_eq!(st_dr, StatusCode::CREATED, "draft post: {dr_raw}");
    let dr_v: Value = serde_json::from_str(&dr_raw).expect("dr");
    let pid = dr_v["post_id"].as_i64().expect("pid");
    let fp = dr_v["content_fingerprint"].as_str().expect("fp");
    let (st_ap, _, _) = send_req(&app, Method::POST, &format!("/api/v3/social-autopilot/posts/{pid}/approve"), &hdr, Some(json!({ "content_fingerprint": fp }))).await;
    assert_eq!(st_ap, StatusCode::OK);
    let (st_fail, raw_fail, _) = send_req(&app, Method::POST, &format!("/api/v3/social-autopilot/posts/{pid}/publish"), &hdr, Some(json!({}))).await;
    assert_eq!(st_fail, StatusCode::FAILED_DEPENDENCY, "must fail loud when external social bridge absent: {raw_fail}");

    // 6. Hospitality Fixes: Edge Ops normalizes unifi_protect + lancom
    let (st_cam, raw_cam, _) = send_req(&app, Method::POST, "/api/v3/edge/cameras", &hdr, Some(json!({
        "venue_name": "Lindenhof Gartenhaus", "name": "Lieferantentor UniFi", "zone_role": "delivery_door",
        "model_backend": "unifi-protect", "camera_model": "UniFi G5 Pro", "retention_hours": 48,
        "has_hardware_mic": true, "mic_disabled_verified": true, "audio_enabled": false,
        "p2p_uid_disabled": true, "local_only_enforced": true, "dsgvo_signage_l1_ok": true, "dsgvo_vvt_ok": true
    }))).await;
    assert_eq!(st_cam, StatusCode::OK, "unifi camera: {raw_cam}");
    let (st_eov, raw_eov, _) = send_req(&app, Method::GET, "/api/v3/edge/overview", &hdr, None).await;
    assert_eq!(st_eov, StatusCode::OK);
    assert!(raw_eov.contains("rtsps_local"), "unifi_protect default stream_protocol must be rtsps_local: {raw_eov}");
    let (st_wifi, raw_wifi, _) = send_req(&app, Method::POST, "/api/v3/edge/wifi/nodes", &hdr, Some(json!({
        "venue_name": "Lindenhof Gartenhaus", "name": "LANCOM Core .254", "vendor": "LANCOM-Systems",
        "mgmt_ip": "192.168.10.254", "guest_ssid": "Lindenhof-Guest"
    }))).await;
    assert_eq!(st_wifi, StatusCode::OK, "lancom wifi: {raw_wifi}");
}

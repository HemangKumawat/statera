//! Phase 30 integration tests: Real-World Email UX, History-Bootstrapped Calm Mail,
//! DE/EN Phishing Filtering, Sandboxed HTML + Inline `cid:` + Privacy Image Proxy,
//! Zero-Touch Onboarding MCP Tools, `GoBD` Classifier + Reclassify, Sandbox Passkey Reuse,
//! and Reverse-Proxy Port-Stripping CSRF Verification.

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use statera_cli::mcp::{default_agent_capability, handle_mcp_jsonrpc};
use statera_cli::web::{AppState, build_router};
use statera_core::attribution::SixChannel;
use statera_core::banking::Role;
use statera_core::calm_mail::{MailBucket, is_same_org_colleague};
use statera_store::db::StateraDb;
use statera_store::slice7::InboundEmailMeta;
use statera_store::slice9::FiscalMode;
use tower::ServiceExt as _;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

fn mcp_call(db: &mut StateraDb, name: &str, args: &Value) -> Value {
    let mut cap = default_agent_capability(500_000, true);
    cap.effective_role = Some(Role::Owner);
    let resp = handle_mcp_jsonrpc(
        db,
        &cap,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        }),
    );
    let txt = resp
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("unexpected MCP response for {name}: {resp}"));
    parse_j(txt)
}

#[tokio::test]
async fn phase30_calm_mail_history_spam_html_cid_proxy_and_reply() {
    let ws = TempWorkspace::new("p30-mail");
    let html_msg_id = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        // Configure business mailbox on a real custom domain
        db.upsert_transport_config(&statera_store::transports::UpsertTransportConfig {
            company_id: 1,
            channel: "imap",
            mode: "live",
            endpoint: "imap.ionos.de:993",
            username: "info@venue-alpha.de",
            secret_ref: "",
            from_address: "info@venue-alpha.de",
            extra_json: "{}",
            active: true,
        })
        .expect("imap cfg");

        // 1. Same-domain colleague -> Imbox automatically (NOT trapped in Screener)
        let (colleague, _) = db
            .find_or_create_public_crm_contact(1, "Colleague", "ops.lead@venue-alpha.de", "", "imap")
            .expect("colleague");
        let _ = db
            .ingest_inbox_email_rich(
                1,
                colleague.id,
                SixChannel::Email,
                "email_inbound",
                "[Dienstplan] Schichtplan aktualisiert",
                "msg:colleague-1",
                &InboundEmailMeta {
                    subject: "Dienstplan".to_owned(),
                    own_mailbox_email: "info@venue-alpha.de".to_owned(),
                    ..InboundEmailMeta::default()
                },
            )
            .expect("colleague msg");

        // 2. Active Re: guest reply with HTML, inline cid: image, 1x1 tracker & remote image -> Imbox!
        let (guest, _) = db
            .find_or_create_public_crm_contact(1, "Annika Guest", "annika@guest-mail.example", "", "imap")
            .expect("guest");
        let row = db
            .ingest_inbox_email_rich(
                1,
                guest.id,
                SixChannel::Email,
                "email_inbound",
                "[Re: Privatfeier 40 Personen] Wir freuen uns auf Samstag!",
                "msg:guest-reply-1",
                &InboundEmailMeta {
                    subject: "Re: Privatfeier 40 Personen".to_owned(),
                    body_html: "<p onclick=\"alert(1)\">Hallo!</p><script>evil()</script><img src=\"cid:menu-logo@venue\"><img src=\"https://cdn.example.org/photo.jpg\" alt=\"Menu\"><img src=\"https://track.example.org/open.gif\" width=\"1\" height=\"1\">".to_owned(),
                    cc_addresses: "events@venue-alpha.de".to_owned(),
                    in_reply_to: "<orig-1@venue-alpha.de>".to_owned(),
                    own_mailbox_email: "info@venue-alpha.de".to_owned(),
                    ..InboundEmailMeta::default()
                },
            )
            .expect("guest html msg");
        let html_msg_id = row.id;
        db.save_inbox_inline_media(1, row.id, "menu-logo@venue", "image/png", b"\x89PNG\r\n\x1a\nTEST")
            .expect("save cid");

        // 3. Booking platform (noreply@dish.co) -> Imbox automatically
        let (dish, _) = db
            .find_or_create_public_crm_contact(1, "DISH", "noreply@dish.co", "", "imap")
            .expect("dish");
        let _ = db
            .ingest_inbox_email_rich(
                1,
                dish.id,
                SixChannel::Email,
                "email_inbound",
                "[Neue Reservierung] 4 Personen heute 19:00",
                "msg:dish-1",
                &InboundEmailMeta {
                    subject: "Neue Reservierung".to_owned(),
                    ..InboundEmailMeta::default()
                },
            )
            .expect("dish msg");

        // 4. German phishing -> auto-filtered to visible ProbableSpam (NEVER silent drop or Spam)
        let (phish, _) = db
            .find_or_create_public_crm_contact(1, "Alert", "alert@suspicious-domain.example", "", "imap")
            .expect("phish");
        let _ = db
            .ingest_inbox_email_rich(
                1,
                phish.id,
                SixChannel::Email,
                "email_inbound",
                "[Hohe Warnstufe: Ihr Abonnement ist gefährdet!] Sofort verifizieren",
                "msg:phish-1",
                &InboundEmailMeta {
                    subject: "Hohe Warnstufe: Ihr Abonnement ist gefährdet!".to_owned(),
                    ..InboundEmailMeta::default()
                },
            )
            .expect("phish msg");

        // Consumer webmail domain safety: @online.de must NOT auto-trust arbitrary @online.de strangers
        assert!(!is_same_org_colleague("stranger@online.de", "restaurant@online.de"));
        assert!(is_same_org_colleague("ops.lead@venue-alpha.de", "info@venue-alpha.de"));
        html_msg_id
    };

    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p30".to_owned(), FiscalMode::DevSandbox, false)
            .expect("app state"),
    );
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];

    // Verify Calm Mail counts: Imbox >= 3, ProbableSpam >= 1
    let (st, summary_body, _) = send_req(&app, Method::GET, "/api/v3/calm-mail/summary", &owner_h, None).await;
    assert_eq!(st, StatusCode::OK, "summary failed: {summary_body}");
    let sum = parse_j(&summary_body);
    assert!(sum["counts"]["imbox"].as_u64().unwrap_or(0) >= 3, "expected imbox >= 3: {sum}");
    assert!(sum["counts"]["probable_spam"].as_u64().unwrap_or(0) >= 1, "expected probable_spam >= 1: {sum}");
    let states = sum["states"].as_array().expect("states");
    let phish_state = states.iter().find(|s| s["sender_key"] == "alert@suspicious-domain.example").expect("phish row");
    assert_eq!(phish_state["bucket"], MailBucket::ProbableSpam.as_str());

    // Verify HTML renderer strips XSS/trackers, rewrites cid:, pauses remote images until load_remote=1
    let (render_st, render_body, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/inbox/messages/{html_msg_id}/render"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(render_st, StatusCode::OK, "render failed: {render_body}");
    let rj = parse_j(&render_body);
    let html_paused = rj["html"].as_str().unwrap_or("");
    assert!(!html_paused.contains("script"));
    assert!(!html_paused.contains("onclick"));
    assert!(html_paused.contains(&format!("/api/v3/inbox/messages/{html_msg_id}/cid/menu-logo%40venue")));
    assert_eq!(rj["has_remote_images"], true);
    assert_eq!(rj["remote_loaded"], false);
    assert_eq!(rj["stripped_trackers"], 1);

    let (remote_st, remote_body, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/inbox/messages/{html_msg_id}/render?load_remote=1"),
        &owner_h,
        None,
    )
    .await;
    assert_eq!(remote_st, StatusCode::OK);
    let rj2 = parse_j(&remote_body);
    assert!(rj2["html"].as_str().unwrap_or("").contains("/api/v3/inbox/image-proxy?url="));

    // Verify inline cid: serves PNG directly via 'self'
    let cid_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v3/inbox/messages/{html_msg_id}/cid/menu-logo%40venue"))
        .header("cookie", owner_ck.as_str())
        .body(Body::empty())
        .expect("cid req");
    let cid_resp = app.clone().oneshot(cid_req).await.expect("cid resp");
    assert_eq!(cid_resp.status(), StatusCode::OK);
    assert_eq!(
        cid_resp.headers().get("content-type").expect("content-type"),
        "image/png"
    );

    // Image proxy refuses forged signature & loopback SSRF target
    let (proxy_st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/inbox/image-proxy?url=http%3A%2F%2F127.0.0.1%2Fx.png&sig=deadbeef",
        &owner_h,
        None,
    )
    .await;
    assert_eq!(proxy_st, StatusCode::FORBIDDEN);

    // Reply with Subject + Cc + In-Reply-To persists cleanly
    let (rep_st, rep_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/inbox/reply",
        &owner_h,
        Some(json!({
            "contact_id": 1,
            "channel": "email",
            "body": "Sehr gerne, wir bestätigen Samstag 18 Uhr.",
            "subject": "Re: Privatfeier 40 Personen",
            "cc": "events@venue-alpha.de",
            "in_reply_to": "<orig-1@venue-alpha.de>"
        })),
    )
    .await;
    assert_eq!(rep_st, StatusCode::OK, "reply failed: {rep_body}");
    assert_eq!(parse_j(&rep_body)["ok"], true);
}

#[tokio::test]
async fn phase30_mcp_onboarding_gobd_passkey_reuse_and_proxy_csrf() {
    let ws = TempWorkspace::new("p30-onboard");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");

        // Zero-touch MCP onboarding tools end-to-end
        let mail = mcp_call(&mut db, "statera_email_setup", &json!({
            "company_id": 1, "provider_preset": "ionos", "email_address": "info@venue.de", "password": "app-pw-test"
        }));
        assert_eq!(mail["ok"], true, "email setup: {mail}");
        assert_eq!(mail["imap"], "imap.ionos.de:993");

        let lh = mcp_call(&mut db, "statera_company_letterhead_update", &json!({
            "company_id": 1, "hrb_ref": "HRB 99999 B", "managing_director": "Max Muster", "registry_court": "Amtsgericht Charlottenburg"
        }));
        assert_eq!(lh["ok"], true, "letterhead: {lh}");
        assert_eq!(lh["company"]["hrb_ref"], "HRB 99999 B");

        let ai = mcp_call(&mut db, "statera_ai_provider_configure", &json!({
            "company_id": 1, "slug": "ai-ollama-local", "model": "qwen2.5:7b"
        }));
        assert_eq!(ai["ok"], true, "ai provider: {ai}");

        let doc = db.run_statera_doctor(1).expect("doctor");
        assert!(doc.active_ai_provider.is_some());

        let task = mcp_call(&mut db, "statera_project_task_create", &json!({
            "company_id": 1, "project_name": "Launch", "title": "Wire POS printer"
        }));
        assert_eq!(task["ok"], true);

        let snip = mcp_call(&mut db, "statera_inbox_snippet_create", &json!({
            "company_id": 1, "title": "Banquet Welcome", "body": "Herzlichen Dank für Ihre Anfrage!"
        }));
        assert_eq!(snip["ok"], true);

        let bill = mcp_call(&mut db, "statera_vendor_bill_create", &json!({
            "company_id": 1, "reference": "RE-2026-42", "supplier_name": "Metro AG",
            "bill_date": "2026-12-19", "net_minor": 10_000, "vat_rate_bps": 1900
        }));
        assert_eq!(bill["ok"], true);

        let bank = mcp_call(&mut db, "statera_bank_rail_connect", &json!({
            "company_id": 1, "driver_slug": "commerzbank", "account_label": "Main Giro", "iban": "DE89370400440532013000"
        }));
        assert_eq!(bank["ok"], true);

        let owa = mcp_call(&mut db, "statera_openwa_connect", &json!({
            "company_id": 1, "endpoint_url": "http://127.0.0.1:2785/api", "session_name": "business"
        }));
        assert_eq!(owa["ok"], true);

        let wa_msg = mcp_call(&mut db, "statera_openwa_ingest", &json!({
            "company_id": 1, "sender_name": "Guest WA", "sender_phone": "+491701234567", "body": "Tisch für 4 bitte?"
        }));
        assert_eq!(wa_msg["ok"], true);
        assert_eq!(wa_msg["deduplicated"], false);

        // Sandbox passkey login called 4 times MUST reuse ONE credential row (zero duplicate leak)
        for _ in 0..4 {
            let _ = db
                .sandbox_webauthn_login_for_email("owner@statera.demo", Some(1))
                .expect("sandbox login");
        }
        let staff = db.list_staff_accounts_with_passkeys(1).expect("staff");
        let owner = staff
            .iter()
            .find(|s| s.email.eq_ignore_ascii_case("owner@statera.demo"))
            .expect("owner row");
        assert_eq!(owner.passkey_count, 1, "sandbox passkey login leaked duplicate rows!");
    }

    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p30b".to_owned(), FiscalMode::DevSandbox, false)
            .expect("app state"),
    );
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;

    // Reverse-proxy CSRF: Tailscale Serve port-stripped Host / X-Forwarded-Host allowed; evil origin rejected!
    let ok_proxy_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v2/docs/reclassify")
        .header("cookie", owner_ck.as_str())
        .header("origin", "https://statera-node.example.ts.net:8456")
        .header("host", "127.0.0.1:8080")
        .header("x-forwarded-host", "statera-node.example.ts.net")
        .body(Body::empty())
        .expect("ok proxy req");
    let ok_resp = app.clone().oneshot(ok_proxy_req).await.expect("ok proxy resp");
    assert_eq!(ok_resp.status(), StatusCode::OK, "port-stripped reverse proxy CSRF should succeed");

    let evil_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v2/docs/reclassify")
        .header("cookie", owner_ck.as_str())
        .header("origin", "https://evil.example")
        .header("host", "statera-node.example.ts.net")
        .body(Body::empty())
        .expect("evil req");
    let evil_resp = app.clone().oneshot(evil_req).await.expect("evil resp");
    assert_eq!(evil_resp.status(), StatusCode::FORBIDDEN, "cross-origin CSRF must be rejected");

    // Upload with explicit category hint
    let up_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v2/docs/upload?filename=scan_untitled.txt&category=contract_lease")
        .header("cookie", owner_ck.as_str())
        .body(Body::from("Vertragsanhang ohne klare Schlagworte"))
        .expect("upload req");
    let up_resp = app.clone().oneshot(up_req).await.expect("upload resp");
    assert_eq!(up_resp.status(), StatusCode::OK);
    let up_bytes = axum::body::to_bytes(up_resp.into_body(), 1024 * 1024)
        .await
        .expect("upload bytes");
    let up_json = parse_j(&String::from_utf8_lossy(&up_bytes));
    assert_eq!(up_json["result"]["document"]["category"], "contract_lease");
}

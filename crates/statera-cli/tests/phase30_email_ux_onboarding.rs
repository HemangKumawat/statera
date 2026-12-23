//! Phase 30 integration tests: Real-World Email UX, History-Bootstrapped Calm Mail,
//! DE/EN Phishing Filtering, Sandboxed HTML + Inline `cid:` + Privacy Image Proxy,
//! Zero-Touch Onboarding MCP Tools, `GoBD` Classifier + Reclassify, Sandbox Passkey Reuse,
//! and Reverse-Proxy Port-Stripping CSRF Verification.

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use statera_cli::egress::{EgressPolicy, validate_egress_url};
use statera_cli::mcp::{default_agent_capability, handle_mcp_jsonrpc};
use statera_cli::web::{AppState, build_router};
use statera_core::attribution::SixChannel;
use statera_core::banking::Role;
use statera_core::calm_mail::{MailBucket, is_same_org_colleague};
use statera_core::growth::DndStatus;
use statera_store::db::StateraDb;
use statera_store::slice7::InboundEmailMeta;
use statera_store::slice9::FiscalMode;
use tower::ServiceExt as _;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn parse_j(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("invalid JSON ({e}): {raw}"))
}

fn mcp_call_raw(db: &mut StateraDb, name: &str, args: &Value, allow_commit: bool) -> Value {
    let mut cap = default_agent_capability(500_000, allow_commit);
    cap.effective_role = Some(Role::Owner);
    handle_mcp_jsonrpc(
        db,
        &cap,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        }),
    )
}

fn mcp_call(db: &mut StateraDb, name: &str, args: &Value) -> Value {
    let resp = mcp_call_raw(db, name, args, true);
    let txt = resp
        .pointer("/result/content/0/text")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("unexpected MCP response for {name}: {resp}"));
    parse_j(txt)
}

#[tokio::test]
async fn phase30_calm_mail_history_spam_html_cid_proxy_and_reply() {
    let ws = TempWorkspace::new("p30-mail");
    let (html_msg_id, dnd_stranger_id) = {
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

        // 2. Corroborated Re: guest reply (after outbound history) -> Imbox!
        let (guest, _) = db
            .find_or_create_public_crm_contact(1, "Annika Guest", "annika@guest-mail.example", "", "imap")
            .expect("guest");
        let _ = db
            .send_inbox_reply_rich(
                1,
                guest.id,
                SixChannel::Email,
                "email_reply",
                "Angebot für Ihre Privatfeier im Anhang.",
                &statera_store::slice7::OutboundReplyMeta {
                    subject: "Privatfeier 40 Personen".to_owned(),
                    ..statera_store::slice7::OutboundReplyMeta::default()
                },
            )
            .expect("outbound seed");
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
                    body_html: "<p onclick=\"alert(1)\">Hallo!</p><script>evil()</script><img src=\"cid:menu-logo@venue\"><img src=\"https://cdn.example.org/photo.jpg?a=1&amp;b=2\" alt=\"Menu\"><img src=\"https://track.example.org/open.gif\" width=\"1\" height=\"1\">".to_owned(),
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

        // 2b. Uncorroborated spoofed Re: cold-email (NO outbound history) MUST stay in Screener!
        let (spoof, _) = db
            .find_or_create_public_crm_contact(1, "Cold Spoof", "spoof@cold-outreach.example", "", "imap")
            .expect("spoof");
        let _ = db
            .ingest_inbox_email_rich(
                1,
                spoof.id,
                SixChannel::Email,
                "email_inbound",
                "[Re: Quick question about your website] Can we chat next week?",
                "msg:spoof-re-1",
                &InboundEmailMeta {
                    subject: "Re: Quick question about your website".to_owned(),
                    in_reply_to: "<forged-999@evil.example>".to_owned(),
                    own_mailbox_email: "info@venue-alpha.de".to_owned(),
                    ..InboundEmailMeta::default()
                },
            )
            .expect("spoof msg");
        let _ = db
            .set_contact_dnd(spoof.id, true, DndStatus::Active, DndStatus::Inactive, DndStatus::Inactive)
            .expect("set dnd");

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
        (html_msg_id, spoof.id)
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
    let spoof_state = states.iter().find(|s| s["sender_key"] == "spoof@cold-outreach.example").expect("spoof row");
    assert_eq!(spoof_state["bucket"], MailBucket::Screener.as_str(), "uncorroborated Re: must stay in Screener");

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
    let rhtml = rj2["html"].as_str().unwrap_or("");
    assert!(rhtml.contains("/api/v3/inbox/image-proxy?url="));
    assert!(!rhtml.contains("amp%3B"), "entity-encoded query &amp; must be decoded before signing: {rhtml}");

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

    // Image proxy refuses forged signature & egress policy blocks IPv6-mapped loopback / userinfo SSRF
    let (proxy_st, _, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/inbox/image-proxy?url=http%3A%2F%2F127.0.0.1%2Fx.png&sig=deadbeef",
        &owner_h,
        None,
    )
    .await;
    assert_eq!(proxy_st, StatusCode::FORBIDDEN);
    assert!(validate_egress_url("http://[::ffff:127.0.0.1]/x.png", EgressPolicy::PublicHttpOrHttps).is_err());
    assert!(validate_egress_url("http://127.0.0.1@169.254.169.254/latest", EgressPolicy::PublicHttpOrHttps).is_err());

    // Safe Draft reply persists explicit message_type=safe_draft & imap_folder=Drafts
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
    let rep_j = parse_j(&rep_body);
    assert_eq!(rep_j["ok"], true);
    assert_eq!(rep_j["safe_draft"], true);
    let rep_mid = rep_j["result"]["message_id"].as_u64().expect("reply message_id");
    let saved_msg = StateraDb::open(&ws.db_path).expect("db").get_inbox_message(1, rep_mid).expect("q").expect("row");
    assert_eq!((saved_msg.message_type.as_str(), saved_msg.imap_folder.as_str()), ("safe_draft", "Drafts"));

    // Forward on a global_dnd sender to an internal colleague succeeds WITHOUT promoting the sender into Imbox
    let (fwd_st, fwd_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v2/inbox/reply",
        &owner_h,
        Some(json!({
            "contact_id": dnd_stranger_id,
            "channel": "email",
            "body": "FYI — Spam-Muster zur Prüfung.",
            "subject": "Fwd: Re: Invoice Follow-up",
            "to_override": "ops.lead@venue-alpha.de"
        })),
    )
    .await;
    assert_eq!(fwd_st, StatusCode::OK, "forward to colleague should ignore original sender DND: {fwd_body}");
    let (_, sum2_body, _) = send_req(&app, Method::GET, "/api/v3/calm-mail/summary", &owner_h, None).await;
    let sum2 = parse_j(&sum2_body);
    let spoof_after = sum2["states"]
        .as_array()
        .expect("states")
        .iter()
        .find(|s| s["sender_key"] == "spoof@cold-outreach.example")
        .expect("spoof after");
    assert_eq!(spoof_after["bucket"], MailBucket::Screener.as_str(), "forward must not promote original sender");
}

#[tokio::test]
async fn phase30_mcp_onboarding_gobd_passkey_reuse_and_proxy_csrf() {
    let ws = TempWorkspace::new("p30-onboard");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        for m in ["projects-field", "team-hr-de", "inventory-mrp", "growth-automation", "support-desk"] {
            db.set_company_module(1, m, true, true).expect("enable onboarding test mod");
        }

        // Security regressions: read-only agent denied on write tools; non-AI slug & canonical endpoint override blocked
        let ro_deny = mcp_call_raw(
            &mut db,
            "statera_email_setup",
            &json!({ "company_id": 1, "provider_preset": "ionos", "email_address": "ro@venue.de", "password": "x" }),
            false,
        );
        assert_eq!(ro_deny.pointer("/result/isError"), Some(&json!(true)), "read-only agent must be denied: {ro_deny}");
        let ro_txt = ro_deny.pointer("/result/content/0/text").and_then(Value::as_str).unwrap_or("");
        assert!(ro_txt.contains("deny_commit_disabled"), "expected deny_commit_disabled: {ro_txt}");
        let bad_slug = mcp_call_raw(&mut db, "statera_ai_provider_configure", &json!({
            "company_id": 1, "slug": "pay-stripe", "model": "gpt-4o"
        }), true);
        assert_eq!(bad_slug.pointer("/result/isError"), Some(&json!(true)), "non-AI slug must be rejected: {bad_slug}");
        let bad_ep = mcp_call_raw(&mut db, "statera_ai_provider_configure", &json!({
            "company_id": 1, "slug": "ai-anthropic-api", "endpoint_url": "https://evil.example/steal"
        }), true);
        assert_eq!(bad_ep.pointer("/result/isError"), Some(&json!(true)), "canonical cloud endpoint override must be blocked: {bad_ep}");
        let unseen_cancel = mcp_call(&mut db, "statera_reservations_sync", &json!({
            "company_id": 1, "provider": "google_reserve", "external_ref": "gr-unseen-99", "guest_name": "Ghost",
            "res_date": "2026-12-28", "party_size": 2, "status": "cancelled"
        }));
        assert_eq!(unseen_cancel["action"], "already_absent", "unseen cancel must not insert active booking");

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

    // Reverse-proxy CSRF: untrusted loopback Host + X-Forwarded-Host MUST fail closed (403);
    // explicit proxy_trusted requires matching port (via X-Forwarded-Host:port or X-Forwarded-Port)
    // while rejecting cross-port spoofing, leftmost spoofing & proto downgrade.
    let spoof_req = Request::builder().method(Method::POST).uri("/api/v2/docs/reclassify")
        .header("cookie", owner_ck.as_str()).header("origin", "https://statera-node.example.ts.net:8456")
        .header("host", "127.0.0.1:8080").header("x-forwarded-host", "statera-node.example.ts.net")
        .body(Body::empty()).expect("spoof req");
    assert_eq!(app.clone().oneshot(spoof_req).await.expect("r").status(), StatusCode::FORBIDDEN);
    let mut proxy_h = axum::http::HeaderMap::new();
    proxy_h.insert("origin", "https://statera-node.example.ts.net:8456".parse().expect("h"));
    proxy_h.insert("host", "127.0.0.1:8080".parse().expect("h"));
    proxy_h.insert("x-forwarded-host", "statera-node.example.ts.net".parse().expect("h"));
    assert!(!statera_cli::web::auth::csrf_origin_matches_host_with_proxy(&proxy_h, true));
    proxy_h.insert("x-forwarded-port", "8456".parse().expect("h"));
    assert!(statera_cli::web::auth::csrf_origin_matches_host_with_proxy(&proxy_h, true));
    assert!(!statera_cli::web::auth::csrf_origin_matches_host_with_proxy(&proxy_h, false));
    proxy_h.remove("x-forwarded-port");
    proxy_h.insert("origin", "https://evil.example".parse().expect("h"));
    proxy_h.insert("x-forwarded-host", "evil.example, statera-node.example.ts.net".parse().expect("h"));
    assert!(!statera_cli::web::auth::csrf_origin_matches_host_with_proxy(&proxy_h, true));
    proxy_h.insert("origin", "http://statera-node.example.ts.net".parse().expect("h"));
    proxy_h.insert("x-forwarded-host", "statera-node.example.ts.net".parse().expect("h"));
    proxy_h.insert("x-forwarded-proto", "https".parse().expect("h"));
    assert!(!statera_cli::web::auth::csrf_origin_matches_host_with_proxy(&proxy_h, true));
    let evil_req = Request::builder().method(Method::POST).uri("/api/v2/docs/reclassify")
        .header("cookie", owner_ck.as_str()).header("origin", "https://evil.example")
        .header("host", "statera-node.example.ts.net").body(Body::empty()).expect("evil req");
    assert_eq!(app.clone().oneshot(evil_req).await.expect("evil resp").status(), StatusCode::FORBIDDEN);

    // Upload with explicit category hint + German umlaut filename folding + GoBD verify_all intact after reclassify
    let up_req = Request::builder()
        .method(Method::POST)
        .uri("/api/v2/docs/upload?filename=M%C3%BCller_Vertrag.txt&category=contract_lease")
        .header("cookie", owner_ck.as_str())
        .header("sec-fetch-site", "same-origin")
        .header("origin", "http://localhost")
        .header("host", "localhost")
        .body(Body::from("Vertragsanhang ohne klare Schlagworte"))
        .expect("upload req");
    let up_resp = app.clone().oneshot(up_req).await.expect("upload resp");
    assert_eq!(up_resp.status(), StatusCode::OK);
    let up_bytes = axum::body::to_bytes(up_resp.into_body(), 1024 * 1024)
        .await
        .expect("upload bytes");
    let up_json = parse_j(&String::from_utf8_lossy(&up_bytes));
    assert_eq!(up_json["result"]["document"]["category"], "contract_lease");
    assert_eq!(up_json["result"]["document"]["original_name"], "Mueller_Vertrag.txt");
    let verify = StateraDb::open(&ws.db_path).expect("reopen").verify_all().expect("verify");
    assert!(verify.ok, "GoBD ML-DSA-65 chain must stay valid after reclassify: {verify:?}");
}

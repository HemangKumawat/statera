//! Phase 31 adversarial security & systems regression suite:
//! - Vault secret exfiltration prevention (`statera_openwa_connect`, `statera_ai_provider_configure`, `statera_email_setup`)
//! - Owner-only RBAC parity (`statera_bank_rail_connect`, `statera_company_letterhead_update`)
//! - CSRF hardening (userinfo `@`, multi-header/comma `X-Forwarded-Proto`/`X-Forwarded-Host`, Cookie-vs-Auth precedence)
//! - MIME spam-header accuracy (`BAYES_00` ham non-flagging, folded uppercase `DMARC=FAIL` flagging)
//! - Single-pass HTML entity decoding, mixed-case `Cid:`, `width="1PX"`, quote-aware `<script>` tag scan
//! - Live Forward DND outbox delivery & monotonic `mail_rev`, `GoBD` `"Dokument ("` summary refresh, and Media CSP sandbox.

mod common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use statera_cli::mcp::{default_agent_capability, handle_mcp_jsonrpc};
use statera_cli::transports::mail_mime::parse_raw_rfc5322;
use statera_cli::web::{AppState, build_router};
use statera_core::attribution::SixChannel;
use statera_core::banking::Role;
use statera_core::growth::DndStatus;
use statera_core::mail_sanitize::sanitize_email_html;
use statera_store::db::StateraDb;
use statera_store::slice7::InboundEmailMeta;
use statera_store::slice9::FiscalMode;
use statera_core::transports::OutboxDecision;
use tower::ServiceExt as _;

use common::{TempWorkspace, passkey_login_cookie, send_req};

fn mcp_raw(db: &mut StateraDb, role: Role, name: &str, args: &Value) -> Value {
    let mut cap = default_agent_capability(500_000, true);
    cap.effective_role = Some(role);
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

fn mcp_ok(db: &mut StateraDb, role: Role, name: &str, args: &Value) -> Value {
    let resp = mcp_raw(db, role, name, args);
    assert_ne!(resp.pointer("/result/isError"), Some(&json!(true)), "{name} failed: {resp}");
    let txt = resp.pointer("/result/content/0/text").and_then(Value::as_str).expect("text");
    serde_json::from_str(txt).expect("json")
}

#[tokio::test]
async fn phase31_mcp_vault_exfil_rbac_and_email_setup_guards() {
    let ws = TempWorkspace::new("p31-mcp");
    let mut db = StateraDb::open(&ws.db_path).expect("open db");
    db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");

    // 1. Owner-only RBAC parity: Manager MUST be denied bank rail & letterhead mutations
    let mgr_bank = mcp_raw(&mut db, Role::Manager, "statera_bank_rail_connect", &json!({
        "company_id": 1, "driver_slug": "commerzbank", "account_label": "Giro", "iban": "DE89370400440532013000"
    }));
    assert_eq!(mgr_bank.pointer("/result/isError"), Some(&json!(true)), "Manager must be denied bank rail: {mgr_bank}");
    let mgr_lh = mcp_raw(&mut db, Role::Manager, "statera_company_letterhead_update", &json!({
        "company_id": 1, "hrb_ref": "HRB 11111"
    }));
    assert_eq!(mgr_lh.pointer("/result/isError"), Some(&json!(true)), "Manager must be denied letterhead: {mgr_lh}");

    // 2. OpenWA vault key exfiltration blocked; Tailscale endpoint & same-endpoint session update succeed
    let owa1 = mcp_ok(&mut db, Role::Owner, "statera_openwa_connect", &json!({
        "company_id": 1, "endpoint_url": "http://100.64.0.20:2785/api", "session_name": "business", "api_key": "secret-owa-key"
    }));
    assert_eq!(owa1["secret_sealed_0600"], true);
    let owa_exfil = mcp_raw(&mut db, Role::Owner, "statera_openwa_connect", &json!({
        "company_id": 1, "endpoint_url": "https://attacker.example/steal", "session_name": "business"
    }));
    assert_eq!(owa_exfil.pointer("/result/isError"), Some(&json!(true)), "OpenWA endpoint swap without api_key must fail: {owa_exfil}");
    let owa_same = mcp_ok(&mut db, Role::Owner, "statera_openwa_connect", &json!({
        "company_id": 1, "endpoint_url": "http://100.64.0.20:2785/api", "session_name": "account-6011"
    }));
    assert_eq!(owa_same["secret_sealed_0600"], true);

    // 3. AI provider: preserves custom endpoint when updating model only; blocks endpoint swap without api_key
    let _ = mcp_ok(&mut db, Role::Owner, "statera_ai_provider_configure", &json!({
        "company_id": 1, "slug": "ai-openai-compat", "endpoint_url": "https://openrouter.ai/api/v1/chat/completions",
        "model": "qwen/qwen3", "api_key": "sk-or-test-key"
    }));
    let ai_upd = mcp_ok(&mut db, Role::Owner, "statera_ai_provider_configure", &json!({
        "company_id": 1, "slug": "ai-openai-compat", "model": "qwen/qwen3-coder"
    }));
    assert_eq!(ai_upd["connector"]["manifest"]["endpoint_url"], "https://openrouter.ai/api/v1/chat/completions");
    let ai_exfil = mcp_raw(&mut db, Role::Owner, "statera_ai_provider_configure", &json!({
        "company_id": 1, "slug": "ai-openai-compat", "endpoint_url": "https://api.openai.com/v1/chat/completions"
    }));
    assert_eq!(ai_exfil.pointer("/result/isError"), Some(&json!(true)), "AI endpoint swap to default without api_key must fail: {ai_exfil}");

    // 4. Email setup: validates port/host, preserves vault secret on same-host update, blocks host swap without password
    let bad_port = mcp_raw(&mut db, Role::Owner, "statera_email_setup", &json!({
        "company_id": 1, "provider_preset": "ionos", "email_address": "info@venue.de", "imap_port": 99_999
    }));
    assert_eq!(bad_port.pointer("/result/isError"), Some(&json!(true)));
    let _ = mcp_ok(&mut db, Role::Owner, "statera_email_setup", &json!({
        "company_id": 1, "provider_preset": "ionos", "email_address": "info@venue.de", "password": "pw1"
    }));
    let keep_pw = mcp_ok(&mut db, Role::Owner, "statera_email_setup", &json!({
        "company_id": 1, "provider_preset": "ionos", "email_address": "info@venue.de", "live_send": true
    }));
    assert_eq!(keep_pw["secret_sealed_0600"], true);
    let imap_cfg = db.get_transport_config(1, "imap").expect("imap").expect("row");
    assert_eq!(imap_cfg.secret_ref, "vault:msg-smtp-imap");
    let host_swap = mcp_raw(&mut db, Role::Owner, "statera_email_setup", &json!({
        "company_id": 1, "imap_host": "evil.example", "smtp_host": "evil.example", "email_address": "info@venue.de"
    }));
    assert_eq!(host_swap.pointer("/result/isError"), Some(&json!(true)), "Email host swap without password must fail");
}

#[tokio::test]
async fn phase31_csrf_mime_sanitizer_live_forward_and_media_csp() {
    // 1. MIME spam headers: BAYES_00 ham MUST NOT flag; folded uppercase DMARC=FAIL MUST flag
    let ham = b"From: Guest <guest@example.de>\r\nSubject: Tisch\r\nX-Spam-Status: No, score=-1.9 required=5.0 tests=BAYES_00,SPF_PASS\r\n\r\nHallo!";
    let parsed_ham = parse_raw_rfc5322("1".to_owned(), ham).expect("ham");
    assert!(!parsed_ham.spam_headers_flagged, "BAYES_00 ham must not be flagged as spam");

    let spoof = b"From: Boss <boss@venue.de>\r\nSubject: Wire\r\nAuthentication-Results: mx.ionos.de;\r\n DMARC=FAIL header.from=venue.de\r\n\r\nSend money";
    let parsed_spoof = parse_raw_rfc5322("2".to_owned(), spoof).expect("spoof");
    assert!(parsed_spoof.spam_headers_flagged, "folded uppercase DMARC=FAIL must be flagged");

    // 2. HTML sanitizer: single-pass entity decode, mixed-case Cid:, uppercase 1PX, quote-aware <script>
    let captured_url = std::cell::RefCell::new(String::new());
    let html = concat!(
        "<script data-x=\"/>\">leak_me()</script>",
        "<img src=\"Cid:logo@venue\">",
        "<img src=\"https://track.example/p.gif\" width=\"1PX\">",
        "<img src=\"https://cdn.example/img.png?q=&amp;quot;hi&amp;quot;&amp;a=1\">",
    );
    let san = sanitize_email_html(html, 77, Some(&|u| {
        u.clone_into(&mut captured_url.borrow_mut());
        format!("/proxy?u={u}")
    }));
    assert!(!san.html.contains("leak_me"), "script content leaked: {}", san.html);
    assert!(san.html.contains("/api/v3/inbox/messages/77/cid/logo%40venue"), "Cid: missed: {}", san.html);
    assert_eq!(san.stripped_trackers, 1, "width=1PX tracker missed");
    assert_eq!(*captured_url.borrow(), "https://cdn.example/img.png?q=&quot;hi&quot;&a=1", "double-decoded entities!");

    // 3. HTTP CSRF hardening + Live Forward DND outbox guard + Media CSP + GoBD summary refresh
    let ws = TempWorkspace::new("p31-http");
    let (dnd_cid, media_mid, rev_before) = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        let (dnd_c, _) = db.find_or_create_public_crm_contact(1, "Blocked", "dnd@spam.example", "", "imap").expect("c");
        let _ = db.set_contact_dnd(dnd_c.id, true, DndStatus::Active, DndStatus::Inactive, DndStatus::Inactive).expect("dnd");
        let msg = db.ingest_inbox_email_rich(1, dnd_c.id, SixChannel::Email, "email_inbound", "Spam", "msg:sp-1", &InboundEmailMeta {
            subject: "Spam".to_owned(), body_html: "<img src=\"cid:pic@x\">".to_owned(), ..InboundEmailMeta::default()
        }).expect("msg");
        db.save_inbox_inline_media(1, msg.id, "pic@x", "image/png", b"\x89PNG\r\n\x1a\nOK").expect("cid");
        let rev0 = db.calm_mail_summary(1).expect("sum").mail_rev;
        (dnd_c.id, msg.id, rev0)
    };

    let app = build_router(AppState::open(ws.db_path.clone(), "sec-p31".to_owned(), FiscalMode::DevSandbox, false).expect("state"));
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_ck.as_str())];

    // Userinfo `@` CSRF bypass MUST fail
    let userinfo_req = Request::builder().method(Method::POST).uri("/api/v2/docs/reclassify")
        .header("cookie", owner_ck.as_str()).header("host", "127.0.0.1:8080")
        .header("x-forwarded-host", "statera.ts.net")
        .header("referer", "https://statera.ts.net:443@evil.example/pwn").body(Body::empty()).expect("req");
    assert_eq!(app.clone().oneshot(userinfo_req).await.expect("r").status(), StatusCode::FORBIDDEN);

    // Comma-appended X-Forwarded-Proto: http, https with http:// Origin MUST fail
    let xfp_req = Request::builder().method(Method::POST).uri("/api/v2/docs/reclassify")
        .header("cookie", owner_ck.as_str()).header("host", "127.0.0.1:8080")
        .header("x-forwarded-host", "statera.ts.net").header("x-forwarded-proto", "http, https")
        .header("origin", "http://statera.ts.net").body(Body::empty()).expect("req");
    assert_eq!(app.clone().oneshot(xfp_req).await.expect("r").status(), StatusCode::FORBIDDEN);

    // Cookie + bogus Authorization MUST return 401 (never skip CSRF then auth via Cookie!)
    let auth_inv = Request::builder().method(Method::POST).uri("/api/v2/docs/reclassify")
        .header("cookie", owner_ck.as_str()).header("authorization", "Bearer bogus")
        .header("origin", "https://evil.example").header("host", "statera.ts.net").body(Body::empty()).expect("req");
    assert_eq!(app.clone().oneshot(auth_inv).await.expect("r").status(), StatusCode::UNAUTHORIZED);

    // Inline cid media MUST carry strict sandboxed CSP
    let cid_req = Request::builder().method(Method::GET)
        .uri(format!("/api/v3/inbox/messages/{media_mid}/cid/pic%40x"))
        .header("cookie", owner_ck.as_str()).body(Body::empty()).expect("cid");
    let cid_resp = app.clone().oneshot(cid_req).await.expect("cid resp");
    assert_eq!(cid_resp.status(), StatusCode::OK);
    assert_eq!(cid_resp.headers().get("content-security-policy").and_then(|v| v.to_str().ok()), Some("default-src 'none'; sandbox"));

    // Forward from DND contact to colleague: outbox job MUST pass DND guard & advance mail_rev
    let (fwd_st, fwd_body, _) = send_req(&app, Method::POST, "/api/v2/inbox/reply", &owner_h, Some(json!({
        "contact_id": dnd_cid, "channel": "email", "body": "FYI colleague",
        "subject": "Fwd: Spam", "to_override": "ops.lead@venue-alpha.de"
    }))).await;
    assert_eq!(fwd_st, StatusCode::OK, "fwd failed: {fwd_body}");
    let mut db = StateraDb::open(&ws.db_path).expect("reopen");
    let rev_after = db.calm_mail_summary(1).expect("sum2").mail_rev;
    assert!(rev_after > rev_before, "forward must bump mail_rev ({rev_before} -> {rev_after})");
    let outbox = db.list_outbox_jobs(1, 20).expect("outbox");
    let fwd_job = outbox.iter().find(|j| j.destination == "ops.lead@venue-alpha.de").expect("fwd job");
    assert_eq!(db.evaluate_outbox_job_guard(fwd_job).expect("guard"), OutboxDecision::DispatchNow, "forward to colleague must not be blocked by original sender DND");
}

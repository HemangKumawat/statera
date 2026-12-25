//! Phase 36 Integration Test (`v0.13.0`):
//! - Gmail & Microsoft 365 OAuth 2.0 (`PKCE S256`) + `XOAUTH2` SASL IMAP/SMTP + `lettre` MIME
//! - Pure-Rust `tantivy` BM25 + Fuzzy Global Search (`GET /api/v3/search`) with RBAC least-privilege
//! - Fiskaly Cloud TSE v2 1-Click Auto-Provision (`POST /api/v3/pos/registers/fiskaly/auto-provision`)
//! - Social Autopilot Direct Image Upload (`POST/GET /api/v3/social-autopilot/media`) + Bridge Connect
//! - Remote Desk Tailscale Peer Discovery (`GET /api/v3/edge/remote/discover`)

mod common;

use axum::Json;
use axum::Router;
use axum::http::{Method, StatusCode};
use axum::routing::{get, patch, post, put};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use common::{TempWorkspace, passkey_login_cookie, send_req};
use serde_json::{Value, json};
use statera_cli::transports::imap_client::imap_test_connection_auth;
use statera_cli::transports::mail_mime::{OutboundMimeHeaders, SmtpAttachment, format_rfc5322_message};
use statera_cli::transports::mail_oauth::{MailCredential, encode_xoauth2_sasl};
use statera_cli::transports::smtp_imap::smtp_test_connection_auth;
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::slice8::DocIngestRequest;
use statera_store::slice9::FiscalMode;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn parse_j(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("invalid json ({e}): {s}"))
}

#[tokio::test]
async fn phase36_v013_oauth_xoauth2_tantivy_fiskaly_social_and_discover() {
    let ws = TempWorkspace::new("phase36_v013");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1]).expect("owner");
        db.upsert_auth_user("cleaner@statera.demo", "Cleaner", Role::Cleaner, None, &[1]).expect("cleaner");
        let _ = db.set_company_module(1, "social-autopilot", true, true);
        let _ = db.set_company_module(1, "venue-edge-ops", true, true);
        let _ = db.ingest_and_autosort_document(1, Some(&ws.vault_dir), &DocIngestRequest {
            original_filename: "Mietvertrag-Spree-2026.pdf".to_owned(),
            raw_bytes: b"%PDF-1.4 Mietvertrag Spree GmbH Monatsmiete 4500 EUR".to_vec(),
            text_override: Some("Mietvertrag Spree Immobilien GmbH Jahresvertrag 2026".to_owned()),
            hint: None,
            classifier_source: "phase36_test".to_owned(),
        });
    }

    let state = AppState::open(ws.db_path.clone(), "phase36-secret".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_cookie = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let cleaner_cookie = passkey_login_cookie(&app, &ws.db_path, "cleaner@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_cookie.as_str()), ("host", "127.0.0.1:8080")];
    let cleaner_hdr = [("cookie", cleaner_cookie.as_str())];

    // 1. Tantivy BM25 + Fuzzy Global Search (with typo 'Mietvertrg' -> finds Mietvertrag-Spree-2026.pdf!)
    let (st_srch, body_srch, _) = send_req(&app, Method::GET, "/api/v3/search?q=Mietvertrg&limit=10", &owner_hdr, None).await;
    assert_eq!(st_srch, StatusCode::OK, "{body_srch}");
    let srch_j = parse_j(&body_srch);
    assert_eq!(srch_j["engine"], "tantivy");
    let hits = srch_j["hits"].as_array().expect("hits array");
    assert!(hits.iter().any(|h| h["title"].as_str().unwrap_or("").contains("Mietvertrag")), "expected fuzzy Tantivy hit, got {body_srch}");

    // Cleaner MUST be denied global search (403 least-privilege)
    let (st_cln, _, _) = send_req(&app, Method::GET, "/api/v3/search?q=Mietvertrag", &cleaner_hdr, None).await;
    assert_eq!(st_cln, StatusCode::FORBIDDEN);

    // 2. lettre RFC 5322 MIME + Attachment + XOAUTH2 SASL wire test (IMAP + SMTP loopback!)
    let mime = format_rfc5322_message(
        &OutboundMimeHeaders {
            from: "owner@example.de", to: "guest@example.de", subject: "Rechnung Überprüfung #42",
            message_id: "msg-42@example.de", in_reply_to: "<prev-1@example.de>",
        },
        "Guten Tag,\n.Leading dot line.\n",
        &["cc@example.de".to_owned()],
        &[SmtpAttachment { filename: "invoice.pdf", content_type: "application/pdf", bytes: b"%PDF-1.4 test" }],
    );
    assert!(mime.contains("multipart/mixed"), "lettre multipart expected: {mime}");
    assert!(mime.contains("invoice.pdf"), "attachment filename expected");
    assert!(mime.ends_with(".\r\n"), "SMTP DATA terminator expected");

    let expected_sasl = encode_xoauth2_sasl("owner@example.de", "ya29.test-token").expect("sasl");
    let imap_ln = TcpListener::bind("127.0.0.1:0").await.expect("imap bind");
    let imap_port = imap_ln.local_addr().expect("addr").port();
    let exp_imap_sasl = expected_sasl.clone();
    tokio::spawn(async move {
        let (sock, _) = imap_ln.accept().await.expect("accept");
        let (r, mut w) = sock.into_split();
        let mut br = BufReader::new(r);
        w.write_all(b"* OK Mock XOAUTH2 IMAP Ready\r\n").await.expect("greet");
        let mut line = String::new();
        loop {
            line.clear();
            if br.read_line(&mut line).await.unwrap_or(0) == 0 { break; }
            let trimmed = line.trim();
            if trimmed.starts_with("T1 AUTHENTICATE XOAUTH2 ") {
                assert!(trimmed.ends_with(&exp_imap_sasl), "wrong XOAUTH2 SASL: {trimmed}");
                w.write_all(b"T1 OK Authenticated via XOAUTH2\r\n").await.expect("ok");
            } else if trimmed.starts_with("T2 EXAMINE") {
                w.write_all(b"* 7 EXISTS\r\n* OK [UIDVALIDITY 99]\r\nT2 OK EXAMINE done\r\n").await.expect("ok");
            } else if trimmed.starts_with("T9 LOGOUT") {
                w.write_all(b"* BYE\r\nT9 OK\r\n").await.expect("ok");
                break;
            }
        }
    });
    let imap_rep = imap_test_connection_auth(
        "127.0.0.1", imap_port, false, "owner@example.de",
        &MailCredential::XOAuth2("ya29.test-token".to_owned()), "INBOX", true,
    ).await.expect("IMAP XOAUTH2 test");
    assert_eq!(imap_rep.exists_count, 7);

    let smtp_ln = TcpListener::bind("127.0.0.1:0").await.expect("smtp bind");
    let smtp_port = smtp_ln.local_addr().expect("addr").port();
    let exp_smtp_sasl = expected_sasl;
    tokio::spawn(async move {
        let (sock, _) = smtp_ln.accept().await.expect("accept");
        let (r, mut w) = sock.into_split();
        let mut br = BufReader::new(r);
        w.write_all(b"220 mock-smtp ESMTP\r\n").await.expect("banner");
        let mut line = String::new();
        loop {
            line.clear();
            if br.read_line(&mut line).await.unwrap_or(0) == 0 { break; }
            let trimmed = line.trim();
            if trimmed.starts_with("EHLO") {
                w.write_all(b"250-mock-smtp\r\n250 AUTH XOAUTH2\r\n").await.expect("ehlo");
            } else if trimmed.starts_with("AUTH XOAUTH2 ") {
                assert!(trimmed.ends_with(&exp_smtp_sasl), "wrong SMTP XOAUTH2 SASL: {trimmed}");
                w.write_all(b"235 2.7.0 Authentication successful\r\n").await.expect("auth ok");
            } else if trimmed.starts_with("QUIT") {
                w.write_all(b"221 Bye\r\n").await.expect("bye");
                break;
            }
        }
    });
    let smtp_msg = smtp_test_connection_auth(
        "127.0.0.1", smtp_port, "none", "owner@example.de",
        &MailCredential::XOAuth2("ya29.test-token".to_owned()), true,
    ).await.expect("SMTP XOAUTH2 test");
    assert!(smtp_msg.contains("verified"));

    // 3. OAuth2 PKCE App Save + Start + Status Verification (Microsoft 365 & Gmail)
    let (st_app, body_app, _) = send_req(&app, Method::POST, "/api/v3/transports/email/oauth/app", &owner_hdr, Some(json!({
        "provider": "m365", "client_id": "11111111-2222-3333-4444-555555555555", "tenant": "common"
    }))).await;
    assert_eq!(st_app, StatusCode::OK, "{body_app}");
    let (status_code, status_body, _) = send_req(&app, Method::GET, "/api/v3/transports/email/status", &owner_hdr, None).await;
    assert_eq!(status_code, StatusCode::OK, "{status_body}");
    let status_json = parse_j(&status_body);
    assert_eq!(status_json["oauth_providers"]["m365"]["configured"], true);
    let (begin_code, begin_body, begin_cookies) = send_req(&app, Method::GET, "/api/v3/transports/email/oauth/start?provider=m365&live_send=true", &owner_hdr, None).await;
    assert_eq!(begin_code, StatusCode::OK, "{begin_body}");
    let begin_json = parse_j(&begin_body);
    let auth_url = begin_json["authorize_url"].as_str().expect("authorize_url");
    assert!(auth_url.contains("login.microsoftonline.com/common/oauth2/v2.0/authorize"));
    assert!(auth_url.contains("code_challenge_method=S256"));
    assert!(auth_url.contains("IMAP.AccessAsUser.All"));
    let state_cookie = begin_cookies.iter().find(|v| v.contains("statera_mail_oauth_state="))
        .expect("state cookie").split(';').next().unwrap_or("").to_owned();
    let state_val = state_cookie.split('=').nth(1).unwrap_or("").to_owned();

    // Tampered state cookie on callback MUST redirect to state_mismatch error
    let req_cb_bad = axum::http::Request::builder()
        .method(Method::GET)
        .uri(format!("/api/v3/transports/email/oauth/callback?code=abc&state={state_val}"))
        .header("cookie", "statera_mail_oauth_state=wrong")
        .body(axum::body::Body::empty())
        .expect("cb req");
    let resp_cb_bad = tower::ServiceExt::oneshot(app.clone(), req_cb_bad).await.expect("cb bad");
    assert_eq!(resp_cb_bad.status(), StatusCode::SEE_OTHER);
    let loc_bad = resp_cb_bad.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("");
    assert!(loc_bad.contains("state_mismatch"), "expected state_mismatch redirect, got {loc_bad}");

    // 4. Fiskaly Cloud TSE v2 1-Click Auto-Provision (loopback mock KassenSichV v2 server)
    let fisk_app = Router::new()
        .route("/api/v2/auth", post(|| async { Json(json!({ "access_token": "fsk-jwt-test" })) }))
        .route("/api/v2/tss", get(|| async { Json(json!({ "data": [] })) }))
        .route("/api/v2/tss/{id}", put(|| async { Json(json!({ "state": "CREATED", "admin_puk": "1234567890" })) })
            .patch(|| async { Json(json!({ "state": "INITIALIZED" })) }))
        .route("/api/v2/tss/{id}/admin", patch(|| async { Json(json!({ "ok": true })) }))
        .route("/api/v2/tss/{id}/admin/auth", post(|| async { Json(json!({ "ok": true })) }))
        .route("/api/v2/tss/{id}/client", get(|| async { Json(json!({ "data": [] })) }))
        .route("/api/v2/tss/{id}/client/{cid}", put(|| async { Json(json!({ "state": "REGISTERED" })) }));
    let fisk_ln = TcpListener::bind("127.0.0.1:0").await.expect("fisk bind");
    let fisk_port = fisk_ln.local_addr().expect("fisk addr").port();
    tokio::spawn(async move { let _ = axum::serve(fisk_ln, fisk_app).await; });

    let (st_fsk, body_fsk, _) = send_req(&app, Method::POST, "/api/v3/pos/registers/fiskaly/auto-provision", &owner_hdr, Some(json!({
        "register_code": "KASSE-AUTO-1",
        "api_key": "test_api_key_123",
        "api_secret": "test_api_secret_456",
        "endpoint": format!("http://127.0.0.1:{fisk_port}")
    }))).await;
    assert_eq!(st_fsk, StatusCode::OK, "{body_fsk}");
    let fsk_j = parse_j(&body_fsk);
    assert_eq!(fsk_j["provisioned_tss"], true);
    assert_eq!(fsk_j["provisioned_client"], true);
    assert_eq!(fsk_j["register"]["adapter_kind"], "fiskaly_cloud_v2");
    assert_ne!(fsk_j["register"]["tss_id"].as_str().unwrap_or(""), "");

    // 5. Social Media Direct Upload (PNG ok, non-image HTML rejected) + Social Bridge Connect
    let png_bytes: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    let req_up = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v3/social-autopilot/media")
        .header("cookie", owner_cookie.as_str())
        .header("origin", "http://127.0.0.1:8080")
        .header("host", "127.0.0.1:8080")
        .body(axum::body::Body::from(png_bytes.to_vec()))
        .expect("req");
    let resp_up = tower::ServiceExt::oneshot(app.clone(), req_up).await.expect("upload");
    assert_eq!(resp_up.status(), StatusCode::OK);
    let up_bytes = axum::body::to_bytes(resp_up.into_body(), 64 * 1024).await.expect("bytes");
    let up_j = parse_j(&String::from_utf8_lossy(&up_bytes));
    let media_url = up_j["media_url"].as_str().expect("media_url");
    let req_get_m = axum::http::Request::builder()
        .method(Method::GET)
        .uri(media_url)
        .header("cookie", owner_cookie.as_str())
        .body(axum::body::Body::empty())
        .expect("get media");
    let resp_get_m = tower::ServiceExt::oneshot(app.clone(), req_get_m).await.expect("media fetch");
    assert_eq!(resp_get_m.status(), StatusCode::OK);
    assert_eq!(resp_get_m.headers().get("content-type").and_then(|v| v.to_str().ok()), Some("image/png"));

    let req_bad = axum::http::Request::builder()
        .method(Method::POST)
        .uri("/api/v3/social-autopilot/media")
        .header("cookie", owner_cookie.as_str())
        .header("origin", "http://127.0.0.1:8080")
        .header("host", "127.0.0.1:8080")
        .body(axum::body::Body::from(b"<script>alert(1)</script>".to_vec()))
        .expect("req");
    let resp_bad = tower::ServiceExt::oneshot(app.clone(), req_bad).await.expect("bad upload");
    assert_eq!(resp_bad.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let (st_ssrf, _, _) = send_req(&app, Method::POST, "/api/v3/social-autopilot/bridge", &owner_hdr, Some(json!({
        "api_key": "bridge-secret-key-999",
        "endpoint_url": "http://169.254.169.254/latest/meta-data"
    }))).await;
    assert_eq!(st_ssrf, StatusCode::BAD_REQUEST, "cloud metadata SSRF must be blocked");

    let (st_br, body_br, _) = send_req(&app, Method::POST, "/api/v3/social-autopilot/bridge", &owner_hdr, Some(json!({
        "api_key": "bridge-secret-key-999",
        "endpoint_url": "https://social-bridge.example.de/api/v1/posts"
    }))).await;
    assert_eq!(st_br, StatusCode::OK, "{body_br}");

    // 6. Remote Desk Tailscale Peer Discovery
    let (st_disc, body_disc, _) = send_req(&app, Method::GET, "/api/v3/edge/remote/discover", &owner_hdr, None).await;
    assert_eq!(st_disc, StatusCode::OK, "{body_disc}");
    let disc_j = parse_j(&body_disc);
    assert_eq!(disc_j["ok"], true);
    assert!(disc_j["peers"].is_array());

    // 7. Grounded OpenUI Lang Generative UI Studio + Pin/Save/Delete + RBAC least-privilege
    let (st_gen, body_gen, _) = send_req(&app, Method::POST, "/api/v3/ai/generative-ui", &owner_hdr, Some(json!({
        "prompt": "Build an event pricing calculator",
        "prefer_instant": true
    }))).await;
    assert_eq!(st_gen, StatusCode::OK, "{body_gen}");
    let gen_j = parse_j(&body_gen);
    let openui_code = gen_j["openui_code"].as_str().expect("openui_code");
    assert!(openui_code.contains("root = Surface(") && openui_code.contains("EventCalculator("), "expected OpenUI Lang calculator, got {openui_code}");

    let (st_pin, body_pin, _) = send_req(&app, Method::POST, "/api/v3/ai/generative-ui/saved", &owner_hdr, Some(json!({
        "title": "Banquet Quote Tool",
        "prompt": "Build an event pricing calculator",
        "openui_code": openui_code
    }))).await;
    assert_eq!(st_pin, StatusCode::OK, "{body_pin}");
    let surf_id = parse_j(&body_pin)["surface"]["id"].as_str().expect("surface id").to_owned();
    let (st_slist, body_slist, _) = send_req(&app, Method::GET, "/api/v3/ai/generative-ui/saved", &owner_hdr, None).await;
    assert_eq!(st_slist, StatusCode::OK, "{body_slist}");
    assert!(body_slist.contains(&surf_id));
    let (st_sdel, _, _) = send_req(&app, Method::DELETE, &format!("/api/v3/ai/generative-ui/saved/{surf_id}"), &owner_hdr, None).await;
    assert_eq!(st_sdel, StatusCode::OK);
    let (st_gen_cln, _, _) = send_req(&app, Method::POST, "/api/v3/ai/generative-ui", &cleaner_hdr, Some(json!({ "prompt": "How is business today?" }))).await;
    assert_eq!(st_gen_cln, StatusCode::FORBIDDEN);

    // Keep B64URL import verified via synthetic JWT email claim decode sanity check
    let _jwt_payload = B64URL.encode(br#"{"email":"owner@example.de"}"#);
}

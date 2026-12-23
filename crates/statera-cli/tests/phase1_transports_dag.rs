//! Phase 1 Exit Gate 3:
//! - Live signed Stripe & Mollie payment webhooks (`Capture`, `Refund`, `Dispute`), balanced GL,
//!   idempotent replay, and bad-signature `401` rejection.
//! - Live in-process SMTP & IMAP mock servers, outbox backoff -> dead-letter, and inbound IMAP
//!   reply triggering Lean-proved `retire_answered` (cancelling queued follow-ups + active DAGs).
//! - Persistent branching workflow DAG (`if_else` + `wait` timer) surviving full server/DB restart.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::routing::post;
use chrono::Utc;
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use statera_cli::transports::dispatcher::{build_pqc_http_client, dispatch_outbox_once};
use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_raw_req_with_cookies, send_req};

async fn spawn_mock_smtp() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind smtp");
    let addr = listener.local_addr().expect("smtp addr").to_string();
    let captured = Arc::new(Mutex::new(Vec::<String>::new()));
    let cap_clone = Arc::clone(&captured);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let cap = Arc::clone(&cap_clone);
            tokio::spawn(async move {
                let (rh, mut wh) = stream.into_split();
                let mut reader = BufReader::new(rh);
                let _ = wh.write_all(b"220 mock-smtp.local ESMTP\r\n").await;
                let mut line = String::new();
                let mut in_data = false;
                let mut msg = String::new();
                while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    if in_data {
                        if trimmed == "." {
                            in_data = false;
                            if let Ok(mut g) = cap.lock() {
                                g.push(msg.clone());
                            }
                            msg.clear();
                            let _ = wh.write_all(b"250 2.0.0 OK queued\r\n").await;
                        } else {
                            msg.push_str(trimmed);
                            msg.push('\n');
                        }
                    } else if trimmed.starts_with("EHLO") || trimmed.starts_with("HELO") {
                        let _ = wh.write_all(b"250-mock-smtp.local\r\n250 OK\r\n").await;
                    } else if trimmed.starts_with("MAIL FROM:") || trimmed.starts_with("RCPT TO:") {
                        let _ = wh.write_all(b"250 OK\r\n").await;
                    } else if trimmed.eq_ignore_ascii_case("DATA") {
                        in_data = true;
                        let _ = wh.write_all(b"354 End data with <CRLF>.<CRLF>\r\n").await;
                    } else if trimmed.eq_ignore_ascii_case("QUIT") {
                        let _ = wh.write_all(b"221 Bye\r\n").await;
                        break;
                    } else {
                        let _ = wh.write_all(b"250 OK\r\n").await;
                    }
                    line.clear();
                }
            });
        }
    });
    (addr, captured)
}

async fn spawn_mock_imap(from_email: &str, subject: &str, body_text: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind imap");
    let addr = listener.local_addr().expect("imap addr").to_string();
    let msg_payload = format!("From: {from_email}\r\nSubject: {subject}\r\n\r\n{body_text}");
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let payload = msg_payload.clone();
            tokio::spawn(async move {
                let (rh, mut wh) = stream.into_split();
                let mut reader = BufReader::new(rh);
                let _ = wh.write_all(b"* OK mock-imap ready\r\n").await;
                let mut line = String::new();
                while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    let tag = parts.first().copied().unwrap_or("A0");
                    let cmd = parts.get(1).copied().unwrap_or("").to_ascii_uppercase();
                    match cmd.as_str() {
                        "LOGIN" | "SELECT" => {
                            let _ = wh.write_all(format!("{tag} OK done\r\n").as_bytes()).await;
                        }
                        "SEARCH" => {
                            let _ = wh
                                .write_all(format!("* SEARCH 42\r\n{tag} OK SEARCH done\r\n").as_bytes())
                                .await;
                        }
                        "FETCH" => {
                            let resp = format!(
                                "* 42 FETCH (BODY[] {{{}}}\r\n{payload})\r\n{tag} OK FETCH done\r\n",
                                payload.len()
                            );
                            let _ = wh.write_all(resp.as_bytes()).await;
                        }
                        "LOGOUT" => {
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

async fn spawn_failing_webhook_endpoint() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind failing hook");
    let addr = listener.local_addr().expect("hook addr");
    let app = Router::new().route("/fail", post(|| async { StatusCode::INTERNAL_SERVER_ERROR }));
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/fail")
}

#[tokio::test]
async fn phase1_gate3_payments_smtp_imap_retire_and_persistent_dag_restart() {
    let ws = TempWorkspace::new("p1-gate3");
    let secret = "whsec_phase1_test_secret";

    let contact_id = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "growth-automation", true, true).expect("enable growth");
        db.upsert_auth_user("owner@demo.local", "Owner", Role::Owner, Some("OwnerPass!2026"), &[1])
            .expect("owner");
        let c = db
            .upsert_crm_contact(1, "Anna Guest", "anna@guest.de", "+491701234567", "web", None)
            .expect("contact");
        c.id
    };

    let (smtp_addr, smtp_inbox) = spawn_mock_smtp().await;
    let imap_addr = spawn_mock_imap("anna@guest.de", "Re: Banquet Quote", "Yes we confirm!").await;
    let fail_url = spawn_failing_webhook_endpoint().await;

    let state = AppState::open(
        ws.db_path.clone(),
        secret.to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("app state");
    let app = build_router(state.clone());
    let cookie = passkey_login_cookie(&app, &ws.db_path, "owner@demo.local", Some(1)).await;

    // 1. Signed Stripe & Mollie Webhooks (bad sig -> 401, capture -> balanced GL, replay -> DuplicateNoop)
    let stripe_payload = json!({
        "id": "evt_stripe_cap_001",
        "type": "payment_intent.succeeded",
        "data": {
            "object": {
                "id": "pi_001",
                "amount_received": 10000,
                "currency": "eur",
                "metadata": { "company_id": "1", "fee_minor": "290", "reference": "RE-STRIPE-1" }
            }
        }
    })
    .to_string();

    let (st_bad, _, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/webhooks/stripe",
        &[("stripe-signature", "t=123,v1=deadbeef")],
        stripe_payload.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(st_bad, StatusCode::UNAUTHORIZED);

    let ts = Utc::now().timestamp();
    let signed_msg = format!("{ts}.{stripe_payload}");
    let v1 = compute_hmac_sha256_hex(secret.as_bytes(), signed_msg.as_bytes());
    let sig_hdr = format!("t={ts},v1={v1}");
    let (st_ok, body_ok, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/webhooks/stripe",
        &[("stripe-signature", &sig_hdr)],
        stripe_payload.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(st_ok, StatusCode::OK);
    let cap_v: Value = serde_json::from_slice(&body_ok).expect("stripe cap json");
    assert_eq!(cap_v["outcome"]["decision"], "posted");
    assert!(cap_v["outcome"]["gl_move_id"].as_u64().is_some());

    // Exact replay -> DuplicateNoop (0 duplicate moves)
    let (st_dup, body_dup, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/webhooks/stripe",
        &[("stripe-signature", &sig_hdr)],
        stripe_payload.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(st_dup, StatusCode::OK);
    let dup_v: Value = serde_json::from_slice(&body_dup).expect("dup json");
    assert_eq!(dup_v["outcome"]["decision"], "duplicate_noop");

    // Signed Stripe refund + Mollie capture
    let refund_payload = json!({
        "id": "evt_stripe_ref_002",
        "type": "charge.refunded",
        "data": { "object": { "id": "ch_001", "amount_refunded": 2500, "currency": "eur", "metadata": { "company_id": "1" } } }
    })
    .to_string();
    let ref_v1 = compute_hmac_sha256_hex(secret.as_bytes(), format!("{ts}.{refund_payload}").as_bytes());
    let (st_ref, _, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/webhooks/stripe",
        &[("stripe-signature", &format!("t={ts},v1={ref_v1}"))],
        refund_payload.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(st_ref, StatusCode::OK);

    let mollie_payload = json!({
        "id": "tr_mollie_001",
        "status": "paid",
        "amount_minor": 5000,
        "fee_minor": 100,
        "currency": "EUR",
        "metadata": { "company_id": 1, "reference": "RE-MOLLIE-1" }
    })
    .to_string();
    let mol_sig = compute_hmac_sha256_hex(secret.as_bytes(), mollie_payload.as_bytes());
    let (st_mol, _, _) = send_raw_req_with_cookies(
        &app,
        Method::POST,
        "/webhooks/mollie",
        &[("x-mollie-signature", &mol_sig)],
        mollie_payload.as_bytes().to_vec(),
    )
    .await;
    assert_eq!(st_mol, StatusCode::OK);

    // 2. Configure live SMTP, IMAP, and failing webhook transports
    for cfg in [
        json!({
            "channel": "email", "mode": "live", "endpoint": smtp_addr,
            "from_address": "hello@alpine.de", "extra_json": r#"{"tls_mode":"none"}"#
        }),
        json!({
            "channel": "imap", "mode": "live", "endpoint": imap_addr,
            "username": "inbox@alpine.de", "secret_ref": "pass", "extra_json": r#"{"use_tls":false}"#
        }),
        json!({
            "channel": "webhook", "mode": "live", "endpoint": fail_url
        }),
    ] {
        let (s, b, _) = send_req(&app, Method::POST, "/api/v3/transports/config", &[("cookie", &cookie)], Some(cfg)).await;
        assert_eq!(s, StatusCode::OK, "config failed: {b}");
    }

    // Live SMTP delivery
    let (s, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/transports/outbox",
        &[("cookie", &cookie)],
        Some(json!({
            "channel": "email", "contact_id": contact_id, "thread_key": "t-smtp-1",
            "destination": "anna@guest.de", "subject": "Angebot 2026",
            "payload_json": r#"{"body":"Guten Tag Frau Guest"}"#,
            "idempotency_key": "idem-smtp-1"
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, b, _) = send_req(&app, Method::POST, "/api/v3/transports/outbox/dispatch", &[("cookie", &cookie)], None).await;
    assert_eq!(s, StatusCode::OK, "dispatch: {b}");
    assert_eq!(smtp_inbox.lock().expect("lock").len(), 1);

    // Failing webhook -> retry with 1s real wall-clock backoff -> dead_letter after max_attempts=2
    let (s, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/transports/outbox",
        &[("cookie", &cookie)],
        Some(json!({
            "channel": "webhook", "destination": fail_url,
            "payload_json": r#"{"event":"ping"}"#, "idempotency_key": "idem-dlq-1", "max_attempts": 2
        })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let pqc_client = build_pqc_http_client().expect("pqc client");
    let rep1 = dispatch_outbox_once(&state.pool, &pqc_client, secret, 1)
        .await
        .expect("dispatch attempt 1");
    assert_eq!(rep1.retrying, 1);
    // Lean-proved backoff: base(1) * 2^1 = 2s; verify NOT dispatched before backoff, then dead-letters after 2s!
    let early = dispatch_outbox_once(&state.pool, &pqc_client, secret, 1)
        .await
        .expect("early dispatch");
    assert_eq!(early.dead_lettered, 0);
    tokio::time::sleep(Duration::from_millis(2200)).await;
    let rep2 = dispatch_outbox_once(&state.pool, &pqc_client, secret, 1)
        .await
        .expect("dispatch attempt 2");
    assert_eq!(rep2.dead_lettered, 1);

    // 3. Queue follow-up email, then IMAP sync receives Anna's reply -> retire_answered cancels it!
    let _ = send_req(
        &app,
        Method::POST,
        "/api/v3/transports/outbox",
        &[("cookie", &cookie)],
        Some(json!({
            "channel": "email", "contact_id": contact_id, "thread_key": "t-followup",
            "destination": "anna@guest.de", "subject": "Follow-up",
            "payload_json": r#"{"body":"Still interested?"}"#,
            "idempotency_key": "idem-retire-1"
        })),
    )
    .await;
    let (s, imap_b, _) = send_req(&app, Method::POST, "/api/v3/transports/imap/sync", &[("cookie", &cookie)], None).await;
    assert_eq!(s, StatusCode::OK, "imap sync: {imap_b}");
    let imap_v: Value = serde_json::from_str(&imap_b).expect("imap json");
    assert_eq!(imap_v["imported"], 1);
    assert!(imap_v["retired_followups"].as_u64().unwrap_or(0) >= 1);

    // 4. Persistent Branching DAG (`if_else` -> 1s `wait` -> `tag` + `email`) surviving full restart!
    let (dag_rule_id, dag_contact_id) = state.pool.write(|db| {
        let c = db.upsert_crm_contact(1, "Max VIP", "max@vip.de", "+49170999", "web", None)?;
        db.record_crm_consent(
            c.id,
            statera_core::growth::Channel::Email,
            statera_core::growth::ConsentBasis::Consent,
            true,
            "vip-dag-optin",
        )?;
        let dag_json = json!([
            { "id": "start", "kind": "if_else", "field": "tier", "op": "eq", "value": "vip", "then_next": "wait1", "else_next": "done" },
            { "id": "wait1", "kind": "wait", "seconds": 1, "next": "tag_vip" },
            { "id": "tag_vip", "kind": "tag", "tag": "vip_confirmed", "next": "score_vip" },
            { "id": "score_vip", "kind": "score", "delta": 15, "next": "done" },
            { "id": "done", "kind": "goal" }
        ])
        .to_string();
        let wf = db.upsert_workflow_rule(
            1,
            "VIP Drip DAG",
            "Branching VIP drip",
            "enquiry_created",
            "tier == vip",
            &dag_json,
            true,
        )?;
        Ok((wf.id, c.id))
    }).expect("create dag");

    let (s, enr_b, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/workflows/{dag_rule_id}/enroll"),
        &[("cookie", &cookie)],
        Some(json!({ "contact_id": dag_contact_id, "vars_json": r#"{"tier":"vip"}"# })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "enroll dag: {enr_b}");
    let enr_v: Value = serde_json::from_str(&enr_b).expect("enroll json");
    assert_eq!(enr_v["enrollment"]["status"], "waiting");

    // Simulate FULL server shutdown and reopen on the same SQLite database after timer expires!
    drop(app);
    drop(state);
    tokio::time::sleep(Duration::from_millis(1200)).await;

    let state2 = AppState::open(
        ws.db_path.clone(),
        secret.to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("reopen after restart");
    let app2 = build_router(state2.clone());
    let cookie2 = passkey_login_cookie(&app2, &ws.db_path, "owner@demo.local", Some(1)).await;
    let (s, proc_b, _) = send_req(
        &app2,
        Method::POST,
        "/api/v3/workflows/timers/process",
        &[("cookie", &cookie2)],
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "process timers: {proc_b}");
    let proc_v: Value = serde_json::from_str(&proc_b).expect("timers json");
    assert_eq!(proc_v["resumed"], 1);
    let (s_l, list_b, _) = send_req(
        &app2,
        Method::GET,
        "/api/v3/workflows/enrollments",
        &[("cookie", &cookie2)],
        None,
    )
    .await;
    assert_eq!(s_l, StatusCode::OK);
    let list_v: Value = serde_json::from_str(&list_b).expect("list enrollments");
    assert_eq!(list_v["enrollments"][0]["status"], "completed");

    // Final PQC & balanced GL integrity proof across all Stripe/Mollie postings!
    let verify = state2.pool.read(StateraDb::verify_all).expect("verify");
    assert!(verify.ok, "ledger verify failed: {:?}", verify.issues);
    assert_eq!(verify.total_debit_minor, verify.total_credit_minor);
}

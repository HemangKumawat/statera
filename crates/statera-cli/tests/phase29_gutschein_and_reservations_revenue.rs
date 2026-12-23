//! Phase 29 integration test: Online Gutschein Shop, Branded Printable Vector-QR PDF Vouchers,
//! Stripe/Mollie Outbound Checkout & Webhook Fulfillment, Reservations No-Show Card Guarantee Capture,
//! Prepaid Direct Ordering, and Automatic Reservation Lifecycle Messages (`.ics`, 24h, 2h, waitlist).

mod common;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use common::{TempWorkspace, passkey_login_cookie, send_req};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

fn parse_j(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("invalid json ({e}): {s}"))
}

#[tokio::test]
async fn phase29_online_gutschein_shop_pdf_qr_and_reservations_revenue_bundle() {
    let ws = TempWorkspace::new("phase29_gutschein_revenue");
    let (venue_name, menu_item_id) = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1]).expect("owner");
        let venue = db.list_pos_tables(1).expect("tables")[0].venue_name.clone();
        db.upsert_dining_service_shift(
            1, &venue, "Dinner Prime", "mon,tue,wed,thu,fri,sat,sun",
            "17:00", "23:00", 30, 120, 40, 1, 12, 5_000,
        )
        .expect("shift with €50 no-show fee");
        let menu = db.list_menu_items(1).expect("menu");
        let m_id = menu
            .iter()
            .find(|m| m.venue_name.is_empty() || m.venue_name.eq_ignore_ascii_case("Lindenhof Gartenhaus"))
            .map_or(menu[0].id, |m| m.id);
        (venue, m_id)
    };

    let webhook_secret = "whsec_phase29_test_secret_32bytes_ok".to_owned();
    let state = AppState::open(ws.db_path.clone(), webhook_secret.clone(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_c = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_c.as_str())];

    // 1. Public /gutschein.js embed & catalog auto-seeded with Value + Experience Gutscheine
    let (st_js, body_js, _) = send_req(&app, Method::GET, "/gutschein.js", &[], None).await;
    assert_eq!(st_js, StatusCode::OK);
    assert!(body_js.contains("/gutschein?embed=1"));

    let (st_cat, body_cat, _) = send_req(&app, Method::GET, "/api/v3/public/gutschein/catalog", &[], None).await;
    assert_eq!(st_cat, StatusCode::OK, "{body_cat}");
    let cat = parse_j(&body_cat);
    let products = cat["products"].as_array().expect("products");
    assert!(products.len() >= 4, "default value + experience vouchers seeded");
    let exp_prod = products.iter().find(|p| p["slug"] == "candlelight-dinner-2").expect("experience voucher");
    let exp_id = exp_prod["id"].as_u64().expect("id");

    // 2. Public Online Gutschein Checkout -> Stripe webhook fulfillment (idempotent!) -> Printable PDF + QR
    let (st_ck, body_ck, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/gutschein/checkout",
        &[],
        Some(json!({
            "product_id": exp_id,
            "buyer_name": "Clara Schenker",
            "buyer_email": "clara@example.de",
            "recipient_name": "Jonas Jubilar",
            "recipient_email": "jonas@example.de",
            "greeting_message": "Alles Gute zum Geburtstag!",
            "send_at_date": "2027-02-14"
        })),
    )
    .await;
    assert_eq!(st_ck, StatusCode::OK, "{body_ck}");
    let ck = parse_j(&body_ck);
    let order_ref = ck["order"]["order_ref"].as_str().expect("order_ref").to_owned();
    assert_eq!(ck["order"]["amount_minor"], 12_900);

    // Trigger signed Stripe checkout.session.completed webhook to fulfill the Gutschein order
    let stripe_payload = json!({
        "id": "evt_gutschein_001",
        "type": "checkout.session.completed",
        "data": {
            "object": {
                "id": "cs_test_gutschein_1",
                "payment_status": "paid",
                "amount_total": 12_900,
                "currency": "eur",
                "metadata": {
                    "company_id": "1",
                    "kind": "voucher_order",
                    "reference": order_ref
                }
            }
        }
    });
    let ts = Utc::now().timestamp();
    let raw_body = serde_json::to_vec(&stripe_payload).expect("bytes");
    let mut signed = format!("{ts}.").into_bytes();
    signed.extend_from_slice(&raw_body);
    let sig_hex = compute_hmac_sha256_hex(webhook_secret.as_bytes(), &signed);
    let sig_hdr = format!("t={ts},v1={sig_hex}");

    let (st_wh1, body_wh1, _) = send_req(
        &app,
        Method::POST,
        "/webhooks/stripe",
        &[("stripe-signature", sig_hdr.as_str())],
        Some(stripe_payload.clone()),
    )
    .await;
    assert_eq!(st_wh1, StatusCode::OK, "{body_wh1}");
    let wh1 = parse_j(&body_wh1);
    assert_eq!(wh1["voucher_decision"], "fulfill_and_issue");
    let voucher_code = wh1["voucher_code"].as_str().expect("voucher_code").to_owned();
    assert!(voucher_code.starts_with("GUT-"));

    // Replay same webhook -> idempotent noop (never mints duplicate voucher!)
    let (st_wh2, body_wh2, _) = send_req(
        &app,
        Method::POST,
        "/webhooks/stripe",
        &[("stripe-signature", sig_hdr.as_str())],
        Some(stripe_payload),
    )
    .await;
    assert_eq!(st_wh2, StatusCode::OK, "{body_wh2}");
    assert_eq!(parse_j(&body_wh2)["voucher_decision"], "noop_already_fulfilled");

    // 3. Public Balance Check (zero buyer PII!) + Printable Branded PDF with Vector QR
    let (st_bal, body_bal, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/public/gutschein/check/{voucher_code}"),
        &[],
        None,
    )
    .await;
    assert_eq!(st_bal, StatusCode::OK, "{body_bal}");
    let bal = parse_j(&body_bal);
    assert_eq!(bal["voucher"]["balance_minor"], 12_900);
    assert!(bal["voucher"]["expires_on"].as_str().unwrap_or("").ends_with("-12-31"));
    assert!(!body_bal.contains("clara@example.de"), "public check must never leak buyer PII");

    let (st_pdf, body_pdf, _) = send_req(
        &app,
        Method::GET,
        &format!("/api/v3/public/gutschein/{voucher_code}/voucher.pdf"),
        &[],
        None,
    )
    .await;
    assert_eq!(st_pdf, StatusCode::OK);
    assert!(body_pdf.starts_with("%PDF-1.4"), "must emit valid PDF header");
    assert!(body_pdf.contains(&voucher_code), "PDF must contain voucher code");

    // 4. POS Mixed 7% Food + 19% Drink Split Redemption (€79.00 food + €50.00 drinks = €129.00)
    let (st_red, body_red, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/gutschein/redeem-split",
        &owner_h,
        Some(json!({
            "code": voucher_code,
            "food_7_minor": 7_900,
            "drink_19_minor": 5_000,
            "venue_name": venue_name
        })),
    )
    .await;
    assert_eq!(st_red, StatusCode::OK, "{body_red}");
    assert_eq!(parse_j(&body_red)["result"]["remaining_minor"], 0);

    // 5. Public Reservation -> Instant .ics + No-Show Card Guarantee (deny before no_show, allow on no_show, deny double capture!)
    let tomorrow = (Utc::now() + Duration::days(1)).format("%Y-%m-%d").to_string();
    let (book_status, book_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/reservations/book",
        &[],
        Some(json!({
            "venue_name": venue_name,
            "res_date": tomorrow,
            "start_time": "19:00",
            "party_size": 2,
            "guest_name": "Lukas Gast",
            "guest_email": "lukas@example.de"
        })),
    )
    .await;
    assert_eq!(book_status, StatusCode::OK, "{book_body}");
    let bk = parse_j(&book_body);
    let res_id = bk["reservation"]["id"].as_u64().expect("res id");
    let ics_path = bk["ics_path"].as_str().expect("ics_path");

    let (st_ics, body_ics, _) = send_req(&app, Method::GET, ics_path, &[], None).await;
    assert_eq!(st_ics, StatusCode::OK);
    assert!(body_ics.contains("BEGIN:VCALENDAR") && body_ics.contains("TZID=Europe/Berlin"));

    // Guarantee capture BEFORE guest is marked no_show MUST be denied (Lean proof!)
    let (st_cap_early, body_cap_early, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/reservations/{res_id}/guarantee/capture"),
        &owner_h,
        Some(json!({ "capture_minor": 5_000 })),
    )
    .await;
    assert_eq!(st_cap_early, StatusCode::CONFLICT, "{body_cap_early}");
    assert_eq!(parse_j(&body_cap_early)["decision"], "deny_not_no_show");

    // Trigger 24h lifecycle sweep (queues reminder idempotently; second sweep queues 0!)
    let (st_sw1, body_sw1, _) = send_req(&app, Method::POST, "/api/v3/reservations/lifecycle/sweep", &owner_h, None).await;
    assert_eq!(st_sw1, StatusCode::OK, "{body_sw1}");
    assert!(parse_j(&body_sw1)["summary"]["reminders_24h_queued"].as_u64().unwrap_or(0) >= 1);
    let (st_sw2, body_sw2, _) = send_req(&app, Method::POST, "/api/v3/reservations/lifecycle/sweep", &owner_h, None).await;
    assert_eq!(st_sw2, StatusCode::OK);
    assert_eq!(parse_j(&body_sw2)["summary"]["reminders_24h_queued"], 0);

    // Mark reservation as no_show -> capture €50 allowed ONCE -> second capture denied!
    let (noshow_status, noshow_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/reservations/reservations/{res_id}/stage"),
        &owner_h,
        Some(json!({ "stage": "no_show" })),
    )
    .await;
    assert_eq!(noshow_status, StatusCode::OK, "{noshow_body}");

    let (st_cap_ok, body_cap_ok, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/reservations/{res_id}/guarantee/capture"),
        &owner_h,
        Some(json!({ "capture_minor": 5_000 })),
    )
    .await;
    assert_eq!(st_cap_ok, StatusCode::OK, "{body_cap_ok}");
    assert_eq!(parse_j(&body_cap_ok)["decision"], "capture_allowed");

    let (st_cap_dup, body_cap_dup, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/reservations/{res_id}/guarantee/capture"),
        &owner_h,
        Some(json!({ "capture_minor": 5_000 })),
    )
    .await;
    assert_eq!(st_cap_dup, StatusCode::CONFLICT);
    assert_eq!(parse_j(&body_cap_dup)["decision"], "deny_already_captured");

    // 6. Prepaid Direct Order Checkout (`/api/v3/public/order/checkout`)
    let (st_ord, body_ord, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/order/place",
        &[],
        Some(json!({
            "venue_name": "",
            "fulfillment": "pickup",
            "customer_name": "Mia Direct",
            "items": [{ "menu_item_id": menu_item_id, "qty": 1 }]
        })),
    )
    .await;
    assert_eq!(st_ord, StatusCode::OK, "{body_ord}");
    let ord_json = parse_j(&body_ord);
    let ord_id = ord_json["order"]["id"].as_u64().expect("ord id");
    let ord_tok = ord_json["checkout_token"].as_str().expect("checkout_token");
    // Missing/forged checkout_token MUST fail closed (403) to block sequential order_id IDOR
    let (idor_st, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/order/checkout",
        &[],
        Some(json!({ "order_id": ord_id, "customer_email": "evil@example.de" })),
    )
    .await;
    assert_eq!(idor_st, StatusCode::FORBIDDEN);
    let (prepaid_status, prepaid_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/order/checkout",
        &[],
        Some(json!({ "order_id": ord_id, "checkout_token": ord_tok, "customer_email": "mia@example.de" })),
    )
    .await;
    assert_eq!(prepaid_status, StatusCode::OK, "{prepaid_body}");
    assert!(parse_j(&prepaid_body)["checkout"]["checkout_url"].as_str().unwrap_or("").contains("/order?sandbox_pay="));

    // Verify full double-entry GL + ML-DSA-65 audit chain integrity
    let db = StateraDb::open(&ws.db_path).expect("db");
    assert!(db.verify_all().expect("verify").ok);
}

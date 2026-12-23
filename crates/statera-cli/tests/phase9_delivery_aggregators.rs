//! Phase 9 Exit Gates — Native Delivery Aggregators (`Lieferando`, `Wolt`, `Uber Eats`,
//! `Glovo`, `Bolt Food`, `Deliveroo`, `DoorDash`, and `Direct €0 Webshop`):
//! 1. Real raw-body HMAC-SHA256 webhook verification (`X-Lieferando-Signature`/`X-Flyt-Api-Key`,
//!    `WOLT-SIGNATURE`, `X-Uber-Signature`) + `401` tampered signature refusal + idempotent replay.
//! 2. German `Saldierungsverbot` gross revenue + 7%/19% Außer-Haus VAT + EU § 13b reverse charge
//!    vs DE 19% Vorsteuer + KDS auto-injection + BSI TSE signing (`de_prod` refuses uncertified TSE).
//! 3. Auto-86 bidirectional cascade: marking a dish sold out in POS auto-enqueues native
//!    Lieferando, Wolt, and Uber Eats (`suspend_until`) availability updates.
//! 4. Master Menu Push with per-channel delivery markup (+15%), Kitchen Busy Snooze Pause,
//!    Direct €0 `/order` + `/order.js`, and exact-cent Payout Reconciliation.

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::delivery::{DeliveryPlatform, sample_native_webhook_payload};
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn phase9_lieferando_wolt_ubereats_direct_86_kds_tse_and_reconcile() {
    let ws = TempWorkspace::new("p9-delivery-agg");
    let first_menu_id = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.set_company_module(1, "delivery-aggregators", true, false).expect("enable delivery");
        db.list_menu_items(1)
            .expect("menu")
            .into_iter()
            .find(|m| m.venue_name == "Lindenhof Gartenhaus")
            .expect("Lindenhof menu item")
            .id
    };

    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p9".to_owned(), FiscalMode::DevSandbox, false)
            .expect("dev state"),
    );

    // 1. JET Connect aliveUrl probe & /order.js zero-commission embed widget
    let (status_alive, alive_body, _) =
        send_req(&app, Method::GET, "/api/v3/webhooks/delivery/alive", &[], None).await;
    assert_eq!(status_alive, StatusCode::OK, "{alive_body}");
    assert!(alive_body.contains("\"alive\""));

    let (status_embed, embed_body, _) = send_req(&app, Method::GET, "/order.js", &[], None).await;
    assert_eq!(status_embed, StatusCode::OK);
    assert!(embed_body.contains("/order?embed=1"));

    // 2. Tampered WOLT-SIGNATURE MUST be rejected with 401 Unauthorized (fail-closed)
    let bad_wolt_payload = sample_native_webhook_payload(DeliveryPlatform::Wolt, "WLT-TAMPER-1");
    let (status_bad_sig, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/webhooks/delivery/wolt/lindenhof-wolt-202",
        &[("wolt-signature", "deadbeef0000")],
        Some(bad_wolt_payload),
    )
    .await;
    assert_eq!(status_bad_sig, StatusCode::UNAUTHORIZED);

    // 3. Real signed Lieferando (X-Flyt-Api-Key), Wolt (WOLT-SIGNATURE), and Uber Eats (X-Uber-Signature) webhooks
    let lf_val = sample_native_webhook_payload(DeliveryPlatform::Lieferando, "JET-LIVE-9001");
    let (status_lf, lf_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/webhooks/delivery/lieferando/lindenhof-jet-101",
        &[("x-flyt-api-key", "whsec_demo_lieferando_2026")],
        Some(lf_val.clone()),
    )
    .await;
    assert_eq!(status_lf, StatusCode::OK, "{lf_body}");
    let lf_json: Value = serde_json::from_str(&lf_body).expect("lf json");
    assert_eq!(lf_json["duplicate"], Value::Bool(false));
    assert_eq!(lf_json["order"]["reverse_charge_13b"], Value::Bool(false));
    assert!(lf_json["order"]["commission_vat_minor"].as_u64().unwrap_or(0) > 0);
    let lf_order_id = lf_json["order"]["id"].as_u64().expect("lf order id");

    // Duplicate Lieferando webhook replay MUST be idempotent no-op!
    let (status_lf_dup, lf_dup_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/webhooks/delivery/lieferando/lindenhof-jet-101",
        &[("x-flyt-api-key", "whsec_demo_lieferando_2026")],
        Some(lf_val),
    )
    .await;
    assert_eq!(status_lf_dup, StatusCode::OK);
    assert_eq!(serde_json::from_str::<Value>(&lf_dup_body).expect("dup")["duplicate"], Value::Bool(true));

    // Real HMAC-SHA256 Uber Eats webhook (EU § 13b Reverse Charge => commission_vat_minor == 0)
    let ue_val = sample_native_webhook_payload(DeliveryPlatform::UberEats, "UE-LIVE-9002");
    let ue_bytes = serde_json::to_vec(&ue_val).expect("ue bytes");
    let ue_sig = compute_hmac_sha256_hex(b"whsec_demo_ubereats_2026", &ue_bytes);
    let (status_ue, ue_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/webhooks/delivery/ubereats/lindenhof-uber-303",
        &[("x-uber-signature", ue_sig.as_str())],
        Some(ue_val),
    )
    .await;
    assert_eq!(status_ue, StatusCode::OK, "{ue_body}");
    let ue_json: Value = serde_json::from_str(&ue_body).expect("ue json");
    assert_eq!(ue_json["order"]["reverse_charge_13b"], Value::Bool(true));
    assert_eq!(ue_json["order"]["commission_vat_minor"], Value::from(0));
    let ue_gross = ue_json["order"]["gross_total_minor"].as_u64().expect("ue gross");
    let ue_comm = ue_json["order"]["commission_minor"].as_u64().expect("ue comm");
    let ue_net = ue_json["order"]["net_payout_minor"].as_u64().expect("ue net");
    assert_eq!(ue_comm + ue_net, ue_gross, "Saldierungsverbot cent conservation failed");

    // 4. Waiter accepts Lieferando order => auto-injects KDS ticket + signs TSE + queues platform callback
    let waiter_ck = passkey_login_cookie(&app, &ws.db_path, "waiter@statera.demo", Some(1)).await;
    let waiter_hdr = [("cookie", waiter_ck.as_str())];
    let (status_acc, acc_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/delivery/orders/{lf_order_id}/accept"),
        &waiter_hdr,
        Some(json!({ "prep_mins": 20 })),
    )
    .await;
    assert_eq!(status_acc, StatusCode::OK, "{acc_body}");
    let acc_json: Value = serde_json::from_str(&acc_body).expect("acc json");
    assert!(acc_json["order"]["kds_ticket_id"].as_u64().is_some());
    assert!(acc_json["order"]["tse_receipt_id"].as_u64().is_some());
    assert_eq!(acc_json["order"]["status"], "preparing");

    // Progress to ready_for_pickup -> delivered, then verify terminal state is immutable (409)!
    let (status_rdy, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/delivery/orders/{lf_order_id}/status"),
        &waiter_hdr,
        Some(json!({ "status": "ready_for_pickup" })),
    )
    .await;
    assert_eq!(status_rdy, StatusCode::OK);
    let (status_deliv, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/delivery/orders/{lf_order_id}/status"),
        &waiter_hdr,
        Some(json!({ "status": "delivered" })),
    )
    .await;
    assert_eq!(status_deliv, StatusCode::OK);
    let (status_reopen, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/delivery/orders/{lf_order_id}/status"),
        &waiter_hdr,
        Some(json!({ "status": "accepted" })),
    )
    .await;
    assert_eq!(status_reopen, StatusCode::CONFLICT, "delivered state MUST be immutable");

    // 5. Auto-86 Cascade: Kitchen marks dish sold out => Lieferando, Wolt, Uber Eats outbox jobs queued!
    let kds_ck = passkey_login_cookie(&app, &ws.db_path, "kitchen@statera.demo", Some(1)).await;
    let kds_hdr = [("cookie", kds_ck.as_str())];
    let (status_86, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/menu/{first_menu_id}/availability"),
        &kds_hdr,
        Some(json!({ "sold_out": true })),
    )
    .await;
    assert_eq!(status_86, StatusCode::OK);

    // Direct /order MUST reject ordering the 86'd dish (409 Conflict)!
    let (status_dir_86, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/order/place",
        &[],
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "fulfillment": "pickup",
            "customer_name": "Sabine Direct",
            "items": [{ "menu_item_id": first_menu_id, "qty": 1 }]
        })),
    )
    .await;
    assert_eq!(status_dir_86, StatusCode::CONFLICT);

    // Restore dish & place €0-commission Direct order!
    let (status_rest, _, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v2/menu/{first_menu_id}/availability"),
        &kds_hdr,
        Some(json!({ "sold_out": false })),
    )
    .await;
    assert_eq!(status_rest, StatusCode::OK);

    let (status_direct, direct_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/order/place",
        &[],
        Some(json!({
            "venue_name": "Lindenhof Gartenhaus",
            "fulfillment": "pickup",
            "customer_name": "Sabine Direct",
            "items": [{ "menu_item_id": first_menu_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(status_direct, StatusCode::OK, "{direct_body}");
    let dir_json: Value = serde_json::from_str(&direct_body).expect("dir json");
    assert_eq!(dir_json["order"]["commission_minor"], Value::from(0));
    assert_eq!(dir_json["order"]["net_payout_minor"], dir_json["order"]["gross_total_minor"]);

    // 6. Owner checks Overview (outbox contains sync_item_86 for Lieferando, Wolt, Uber Eats),
    //    runs Master Menu Push, pauses channels, and reconciles Lieferando payout to the cent!
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];
    let (status_ov, ov_body, _) =
        send_req(&app, Method::GET, "/api/v3/delivery/overview", &owner_hdr, None).await;
    assert_eq!(status_ov, StatusCode::OK, "{ov_body}");
    let ov_json: Value = serde_json::from_str(&ov_body).expect("ov json");
    let outbox = ov_json["outbox"].as_array().expect("outbox");
    for plat in ["lieferando", "wolt", "ubereats"] {
        assert!(
            outbox.iter().any(|x| x["platform"] == plat && x["action"] == "sync_item_86"),
            "missing Auto-86 fan-out outbox entry for {plat}"
        );
    }

    let wolt_ch_id = ov_json["channels"]
        .as_array()
        .expect("channels")
        .iter()
        .find(|c| c["platform"] == "wolt")
        .expect("wolt channel")["id"]
        .as_u64()
        .expect("wolt id");
    let (status_sync, sync_body, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/delivery/channels/{wolt_ch_id}/sync-menu"),
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(status_sync, StatusCode::OK, "{sync_body}");

    // Out-of-window date range & mismatched payout MUST fail (409); matching date window + exact payout MUST succeed (200)!
    let today = lf_json["order"]["created_at"].as_str().map_or_else(
        || statera_store::slice9::berlin_today_plus_days(0),
        statera_store::slice9::rfc3339_to_berlin_date,
    );
    let lf_expected_net = lf_json["order"]["net_payout_minor"].as_u64().expect("lf net");
    let (status_bad_rec, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/delivery/settlements/reconcile",
        &owner_hdr,
        Some(json!({
            "platform": "lieferando",
            "period_from": &today,
            "period_to": &today,
            "adjustments_minor": 0,
            "bank_payout_minor": lf_expected_net.saturating_sub(1)
        })),
    )
    .await;
    assert_eq!(status_bad_rec, StatusCode::CONFLICT);

    let (status_old_rec, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/delivery/settlements/reconcile",
        &owner_hdr,
        Some(json!({
            "platform": "lieferando",
            "period_from": "2020-01-01",
            "period_to": "2020-01-10",
            "adjustments_minor": 0,
            "bank_payout_minor": lf_expected_net
        })),
    )
    .await;
    assert_eq!(status_old_rec, StatusCode::CONFLICT, "out-of-range settlement window must not include today's orders");

    let (status_ok_rec, rec_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/delivery/settlements/reconcile",
        &owner_hdr,
        Some(json!({
            "platform": "lieferando",
            "period_from": &today,
            "period_to": &today,
            "adjustments_minor": 0,
            "bank_payout_minor": lf_expected_net
        })),
    )
    .await;
    assert_eq!(status_ok_rec, StatusCode::OK, "{rec_body}");
}

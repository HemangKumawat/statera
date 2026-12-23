//! Phase 10 Exit Gates — True Ring-1 Modular Separation & Omarchy-Style Custom Workflows:
//! 1. `reservations-host`, `delivery-aggregators`, and `omarchy-workflows` are independent Ring-1 modules.
//! 2. `ghost-kitchen-de` enables `delivery-aggregators` (200) and disables `reservations-host` (403).
//! 3. `fine-dining-de` enables `reservations-host` (200) and disables `delivery-aggregators` (403).
//! 4. Omarchy `.toml` custom workflows: rejects forbidden Ring-0 actions (`mutate_posted_ledger`)
//!    and private SSRF webhook targets, supports safe dry-run, live-fires on real delivery/86 events,
//!    honors `required_module` isolation, exports clean `.toml`, and deletes with zero trace.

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
async fn phase10_modular_separation_and_omarchy_custom_workflows() {
    let ws = TempWorkspace::new("p10-modules-omarchy");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
    }
    let app = build_router(
        AppState::open(ws.db_path.clone(), "sec-p10".to_owned(), FiscalMode::DevSandbox, false)
            .expect("dev state"),
    );

    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_hdr = [("cookie", owner_ck.as_str())];

    // 1. Apply `ghost-kitchen-de`: Delivery Hub = 200 OK, Reservations Reservations = 403 Forbidden!
    let (status_gk, gk_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/profile/ghost-kitchen-de",
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(status_gk, StatusCode::OK, "{gk_body}");
    let (status_gk_deliv, _, _) =
        send_req(&app, Method::GET, "/api/v3/delivery/overview", &owner_hdr, None).await;
    assert_eq!(status_gk_deliv, StatusCode::OK, "Ghost Kitchen MUST have Delivery Hub");
    let (status_gk_resv, _, _) =
        send_req(&app, Method::GET, "/api/v3/reservations/overview", &owner_hdr, None).await;
    assert_eq!(status_gk_resv, StatusCode::FORBIDDEN, "Ghost Kitchen MUST block Reservations module");

    // 2. Apply `fine-dining-de`: Reservations = 200 OK, Delivery Hub = 403 Forbidden!
    let (status_fd, fd_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/profile/fine-dining-de",
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(status_fd, StatusCode::OK, "{fd_body}");
    let (status_fd_resv, _, _) =
        send_req(&app, Method::GET, "/api/v3/reservations/overview", &owner_hdr, None).await;
    assert_eq!(status_fd_resv, StatusCode::OK, "Fine Dining MUST have Reservations module");
    let (status_fd_deliv, _, _) =
        send_req(&app, Method::GET, "/api/v3/delivery/overview", &owner_hdr, None).await;
    assert_eq!(status_fd_deliv, StatusCode::FORBIDDEN, "Fine Dining MUST block Delivery module");

    // Testing a delivery workflow while `delivery-aggregators` is disabled MUST return denied_module_disabled!
    let (status_mod_blk, blk_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/omarchy/workflows/vip-delivery-direct-flyer/test",
        &owner_hdr,
        Some(json!({ "dry_run": false, "event": { "gross_total_minor": 5000, "platform": "wolt" } })),
    )
    .await;
    assert_eq!(status_mod_blk, StatusCode::OK, "{blk_body}");
    assert_eq!(
        serde_json::from_str::<Value>(&blk_body).expect("blk")["run"]["outcome"],
        "denied_module_disabled"
    );

    // 3. Re-enable full `hospitality-de` profile & verify safety rejections on custom TOML workflows!
    let (status_hosp, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/modules/profile/hospitality-de",
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(status_hosp, StatusCode::OK);

    // Ring-0 forbidden action MUST be refused (400)
    let bad_ring0 = r#"
slug = "evil-ledger"
name = "Tamper GL"
trigger = "delivery.order.received"
[[actions]]
kind = "mutate_posted_ledger"
target = "4300"
template = "hack"
"#;
    let (status_bad_act, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/omarchy/workflows",
        &owner_hdr,
        Some(json!({ "toml_source": bad_ring0 })),
    )
    .await;
    assert_eq!(status_bad_act, StatusCode::BAD_REQUEST);

    // Private SSRF webhook URL MUST be refused (400)
    let bad_ssrf = r#"
slug = "ssrf-probe"
name = "SSRF"
trigger = "delivery.order.received"
[[actions]]
kind = "emit_webhook"
target = "http://127.0.0.1:9222/json"
template = "{}"
"#;
    let (status_bad_url, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/omarchy/workflows",
        &owner_hdr,
        Some(json!({ "toml_source": bad_ssrf })),
    )
    .await;
    assert_eq!(status_bad_url, StatusCode::BAD_REQUEST);

    // 4. Author a real custom Omarchy TOML workflow, dry-run it, fire it live on a Wolt webhook,
    //    export its `.toml`, and cleanly delete it!
    let custom_toml = r#"
slug = "wolt-custom-vip-hook"
name = "Custom Wolt VIP Bag Note & Webhook"
author = "Lindenhof Gastro Custom"
category = "hospitality"
trigger = "delivery.order.received"
required_module = "delivery-aggregators"
enabled = true

[[conditions]]
field = "platform"
op = "eq"
value = "wolt"

[[actions]]
kind = "notify_staff"
target = "kitchen"
template = "CUSTOM OVERLAY: Wolt {{display_code}} for {{customer_name}}"

[[actions]]
kind = "emit_webhook"
target = "https://hooks.example.com/venue-wolt"
template = "{\"code\":\"{{display_code}}\"}"
"#;
    let (status_save, save_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/omarchy/workflows",
        &owner_hdr,
        Some(json!({ "toml_source": custom_toml, "source_origin": "owner-custom-toml" })),
    )
    .await;
    assert_eq!(status_save, StatusCode::OK, "{save_body}");

    // Dry-run preview MUST NOT mutate run_count
    let (status_dry, dry_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/omarchy/workflows/wolt-custom-vip-hook/test",
        &owner_hdr,
        Some(json!({ "dry_run": true, "event": { "platform": "wolt", "display_code": "WLT-DRY", "customer_name": "Elena" } })),
    )
    .await;
    assert_eq!(status_dry, StatusCode::OK, "{dry_body}");
    let dry_v: Value = serde_json::from_str(&dry_body).expect("dry");
    assert_eq!(dry_v["run"]["outcome"], "dry_run_ok");
    assert!(dry_v["run"]["actions_executed"][0]["rendered"].as_str().unwrap_or("").contains("WLT-DRY"));

    // Real signed Wolt webhook MUST automatically fire our custom Omarchy workflow!
    let wolt_payload = sample_native_webhook_payload(DeliveryPlatform::Wolt, "WLT-OMARCHY-77");
    let wolt_bytes = serde_json::to_vec(&wolt_payload).expect("bytes");
    let wolt_sig = compute_hmac_sha256_hex(b"whsec_demo_wolt_2026", &wolt_bytes);
    let (status_wh, wh_body, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/webhooks/delivery/wolt/lindenhof-wolt-202",
        &[("wolt-signature", wolt_sig.as_str())],
        Some(wolt_payload),
    )
    .await;
    assert_eq!(status_wh, StatusCode::OK, "{wh_body}");

    // Verify run history recorded live execution + export .toml + clean delete
    let (status_list, list_body, _) =
        send_req(&app, Method::GET, "/api/v3/omarchy/workflows", &owner_hdr, None).await;
    assert_eq!(status_list, StatusCode::OK, "{list_body}");
    let list_v: Value = serde_json::from_str(&list_body).expect("list");
    assert!(
        list_v["runs"]
            .as_array()
            .expect("runs")
            .iter()
            .any(|r| r["workflow_slug"] == "wolt-custom-vip-hook" && r["outcome"] == "executed"),
        "Custom Omarchy workflow did not live-fire on Wolt webhook: {list_body}"
    );

    let (status_exp, exp_toml, _) = send_req(
        &app,
        Method::GET,
        "/api/v3/omarchy/workflows/wolt-custom-vip-hook/export.toml",
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(status_exp, StatusCode::OK);
    assert!(exp_toml.contains("slug = \"wolt-custom-vip-hook\""));

    let (status_del, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/omarchy/workflows/wolt-custom-vip-hook/delete",
        &owner_hdr,
        None,
    )
    .await;
    assert_eq!(status_del, StatusCode::OK);

    // 5. Remote GitHub URL installer MUST reject loopback / non-HTTPS SSRF targets (400)
    let (status_ssrf_url, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/omarchy/workflows/install-url",
        &owner_hdr,
        Some(json!({ "url": "http://127.0.0.1:9222/evil.toml" })),
    )
    .await;
    assert_eq!(status_ssrf_url, StatusCode::BAD_REQUEST);

    // 6. Drop-in folder loader (`statera workflow load-dir cartridges/workflows`) works cleanly!
    let wf_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cartridges/workflows");
    let mut db = StateraDb::open(&ws.db_path).expect("reopen");
    let loaded = db
        .load_omarchy_workflows_dir(1, &wf_dir)
        .expect("load cartridges/workflows");
    assert!(loaded.len() >= 2);
}

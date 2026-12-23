//! Phase 5 Automated Exit Gates (`D21`, `O4`, `O9`):
//! 1. WASM & Extension Sandbox Suite (adversarial FS/socket/raw-SQL/namespace-shadow/non-empty-drop
//!    refused with 0 side effects; valid signed WebAssembly binary executes cleanly under `--features wasm`;
//!    Pons Tier-2 transpiler & Tier-3 sidecar registration; Declarative Views; Fleet/Repairs cartridges).
//! 2. 50-Worker Concurrent Write-Skew & `SERIALIZABLE` Retry Suite (`0` write-skew anomalies across
//!    journal posts, stock moves, and overlapping bookings; `statera verify = ok`; Postgres `40001` retry).
//! 3. Complete Legacy ERP `/json/2/` Parity Suite (`create`, `write`, `unlink`, `search_read` with
//!    `domain`/`fields`/`order`/`limit`/`offset`, and `read_group` aggregation).

use std::sync::{Arc, Barrier};
use std::thread;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::wasm_ext::{
    SUPPORTED_DECLARATIVE_VIEWS, WasmHostCap, WasmPluginManifest, transpile_pons_tier2_python,
};
use statera_store::db::StateraDb;
use statera_store::pg_serializable::{
    PG_SERIALIZATION_FAILURE, POSTGRES_16_CORE_DDL, SerializableRetryPolicy,
    execute_serializable_with_retry,
};
use statera_store::pool::DbPool;
use statera_store::slice9::FiscalMode;
use tower::ServiceExt as _;

/// Minimal valid WebAssembly 1.0 binary exporting `add(i32, i32) -> i32` (41 bytes, zero imports).
const VALID_WASM_ADD: &[u8] = &[
    0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, // magic + version 1
    0x01, 0x07, 0x01, 0x60, 0x02, 0x7F, 0x7F, 0x01, 0x7F, // type section: (i32,i32)->i32
    0x03, 0x02, 0x01, 0x00, // func section: 1 func of type 0
    0x07, 0x07, 0x01, 0x03, b'a', b'd', b'd', 0x00, 0x00, // export "add" -> func 0
    0x0A, 0x09, 0x01, 0x07, 0x00, 0x20, 0x00, 0x20, 0x01, 0x6A, 0x0B, // code: local.get 0, local.get 1, i32.add
];

#[test]
fn phase5_exit_gate_1_wasm_sandbox_extensions_pons_and_cartridges() {
    let mut db = StateraDb::open_in_memory().expect("open mem db");
    let (cid, _) = db.init_company("Ext Sandbox GmbH", "DE", "de_skr03", "DE700000001").expect("init");

    // 1. Custom Object (`statera.extension/1`): reject protected namespace shadow & non-empty column drop
    assert!(
        db.upsert_custom_object(cid, "ledger", "ledger_shadow", "Bad", &["a".to_owned()]).is_err(),
        "ledger namespace shadow must fail"
    );
    let _ = db
        .upsert_custom_object(cid, "x_hosp", "x_banquet_addon", "Banquet Addon", &["name".to_owned(), "price".to_owned()])
        .expect("create x_banquet_addon");
    let rec_id = db
        .create_custom_record(cid, "x_banquet_addon", &json!({"name": "DJ Booth", "price": 45000}))
        .expect("rec");
    assert!(rec_id > 0);
    assert!(
        db.upsert_custom_object(cid, "x_hosp", "x_banquet_addon", "Banquet Addon", &["name".to_owned()]).is_err(),
        "dropping 'price' on non-empty custom object must be refused"
    );

    // 2. All 7 declarative view archetypes admitted
    for kind in SUPPORTED_DECLARATIVE_VIEWS {
        db.upsert_declarative_view(cid, "x_banquet_addon", kind, "{\"columns\":[\"name\",\"price\"]}")
            .expect("view");
    }

    // 3. Adversarial WASM plugins attempting FS, socket, raw SQL, PQC downgrade, or ledger shadow
    for (bad_id, bad_ns, bad_cap) in [
        ("evil_fs", "x_ext", WasmHostCap::FilesystemIo),
        ("evil_sock", "x_ext", WasmHostCap::RawSocket),
        ("evil_sql", "x_ext", WasmHostCap::RawSql),
        ("evil_pqc", "x_ext", WasmHostCap::PqcDowngrade),
        ("evil_ns", "ledger", WasmHostCap::ReadModelScoped),
    ] {
        let m = WasmPluginManifest {
            plugin_id: bad_id.to_owned(),
            namespace_prefix: bad_ns.to_owned(),
            caps: vec![bad_cap],
            drops_non_empty_column: false,
            signed_ml_dsa_65: true,
            fuel_limit: 50_000,
        };
        let sig = db.sign_wasm_plugin(&m, VALID_WASM_ADD).expect("sig");
        assert!(
            db.admit_and_run_wasm_plugin(cid, &m, VALID_WASM_ADD, &sig, "add", 19, 23).is_err(),
            "adversarial plugin {bad_id} must be rejected"
        );
    }

    // Adversarial bytecode declaring forbidden WASI filesystem import
    let mut evil_bytes = b"\0asm\x01\x00\x00\x00".to_vec();
    evil_bytes.extend_from_slice(b"wasi_snapshot_preview1_path_open");
    let m_ok_meta = WasmPluginManifest {
        plugin_id: "sneaky_wasi".to_owned(),
        namespace_prefix: "x_ext".to_owned(),
        caps: vec![WasmHostCap::ReadModelScoped],
        drops_non_empty_column: false,
        signed_ml_dsa_65: true,
        fuel_limit: 50_000,
    };
    let sig_evil = db.sign_wasm_plugin(&m_ok_meta, &evil_bytes).expect("sig");
    assert!(
        db.admit_and_run_wasm_plugin(cid, &m_ok_meta, &evil_bytes, &sig_evil, "add", 1, 2).is_err(),
        "WASI FS import inside bytecode must be rejected"
    );

    // Genuine ML-DSA-65 signed pure WASM plugin admitted (& executes add(19,23)==42 under --features wasm!)
    let good_m = WasmPluginManifest {
        plugin_id: "price_adder".to_owned(),
        namespace_prefix: "x_ext".to_owned(),
        caps: vec![WasmHostCap::ReadModelScoped, WasmHostCap::WriteCustomField],
        drops_non_empty_column: false,
        signed_ml_dsa_65: true,
        fuel_limit: 50_000,
    };
    let good_sig = db.sign_wasm_plugin(&good_m, VALID_WASM_ADD).expect("sig");
    let exec_res = db
        .admit_and_run_wasm_plugin(cid, &good_m, VALID_WASM_ADD, &good_sig, "add", 19, 23)
        .expect("admit valid wasm");
    assert_eq!(exec_res.plugin_id, "price_adder");
    #[cfg(feature = "wasm")]
    {
        assert!(exec_res.executed_runtime);
        assert_eq!(exec_res.output_i32, Some(42));
    }

    // 4. Pons Tier-2 transpiler & Tier-3 sidecar registration + Ring-2 fleet/repairs cartridges
    let t2 = transpile_pons_tier2_python("margin", "for rec in self:\n    rec.m = rec.qty * rec.unit_minor");
    assert_eq!(t2.tier, "tier2_rust_wasm");
    assert!(db.register_pons_sidecar(cid, "oca_account_reconcile", "tier3_sidecar", "st_tok_", "oca_sidecar", &["account.move"]).expect("sidecar") > 0);
    assert!(db.upsert_fleet_vehicle(cid, "B-ST-2026", "Mercedes Sprinter Catering", 42_500, "Tom").expect("fleet").id > 0);
    assert!(db.upsert_repair_order(cid, "REP-2026-01", "Combi Oven #2", "Door seal", 8_500, 12_000, false).expect("repair").id > 0);
    assert!(db.verify_all().expect("verify").ok);
}

#[test]
fn phase5_exit_gate_2_50_worker_concurrency_and_serializable_retry() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "statera-p5-conc-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&tmp_dir).expect("mkdir");
    let db_path = tmp_dir.join("conc.sqlite");
    {
        let mut db = StateraDb::open(&db_path).expect("open");
        let (cid, _) = db.init_company("Concurrency GmbH", "DE", "de_skr03", "DE700000002").expect("init");
        // Seed initial stock so 15 concurrent stock issues have ample balance
        db.seed_stock_quant(cid, 1, 100, 1_000).expect("seed stock");
    }

    let pool = Arc::new(DbPool::open(&db_path, 8).expect("pool"));
    let barrier = Arc::new(Barrier::new(50));
    let mut handles = Vec::with_capacity(50);

    for w in 0..50_u64 {
        let p = Arc::clone(&pool);
        let b = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            b.wait();
            if w < 20 {
                // 20 concurrent balanced journal posts
                let res = p.write(|db| {
                    db.post_journal_move(
                        &format!("CONC-MV-{w}"),
                        &JournalMove {
                            id: 0,
                            company_id: 1,
                            period_id: 202_612,
                            state: MoveState::Draft,
                            reference: format!("CONC-MV-{w}"),
                            lines: vec![
                                JournalLine { company_id: 1, account_id: 1200, debit: 1_000 + w, credit: 0, label: "D".to_owned() },
                                JournalLine { company_id: 1, account_id: 8400, debit: 0, credit: 1_000 + w, label: "C".to_owned() },
                            ],
                        },
                    )
                });
                (0_u8, res.is_ok())
            } else if w < 35 {
                // 15 concurrent overlapping reservations for exact same physical hall [10_000, 20_000)
                let res = p.write(|db| {
                    db.book_reservation(1, 77, "Seesaal", &format!("Worker {w}"), 10_000, 20_000)
                });
                (1_u8, matches!(res, Ok(r) if r.outcome == statera_core::operations::BookOutcome::Confirmed))
            } else {
                // 15 concurrent stock moves (10 units each)
                let res = p.write(|db| db.execute_stock_move(&format!("CONC-STK-{w}"), 1, 1, 100, 200, 10));
                (2_u8, res.is_ok())
            }
        }));
    }

    let (mut moves_ok, mut bookings_won, mut stock_ok) = (0_u64, 0_u64, 0_u64);
    for h in handles {
        let (kind, ok) = h.join().expect("thread join");
        if ok {
            match kind {
                0 => moves_ok += 1,
                1 => bookings_won += 1,
                _ => stock_ok += 1,
            }
        }
    }
    assert_eq!(moves_ok, 20, "all 20 concurrent journal moves must commit cleanly");
    assert_eq!(bookings_won, 1, "EXACTLY 1 of 15 concurrent overlapping reservations may win (0 write-skew!)");
    assert_eq!(stock_ok, 15, "all 15 concurrent stock moves must succeed");

    let ver = pool.read(StateraDb::verify_all).expect("verify");
    assert!(ver.ok, "verify_all after 50-worker concurrency failed: {:?}", ver.issues);

    // Also test Postgres SERIALIZABLE SQLSTATE 40001 automatic idempotent retry + DDL presence
    assert!(POSTGRES_16_CORE_DDL.contains("CREATE TABLE IF NOT EXISTS journal_moves"));
    let mut tries = 0_u32;
    let (val, attempts) = execute_serializable_with_retry(&SerializableRetryPolicy::default(), |a| {
        tries = a;
        if a < 3 { Err(PG_SERIALIZATION_FAILURE.to_owned()) } else { Ok("committed_serializable") }
    })
    .expect("retry succeeds on 3rd attempt");
    assert_eq!(val, "committed_serializable");
    assert_eq!(attempts, 3);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn phase5_exit_gate_3_json2_crud_domain_and_read_group_parity() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "statera-p5-json2-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&tmp_dir).expect("mkdir");
    let db_path = tmp_dir.join("json2.sqlite");

    let token = {
        let mut db = StateraDb::open(&db_path).expect("open");
        let (cid, _) = db.init_company("JSON2 Parity GmbH", "DE", "de_skr03", "DE700000003").expect("init");
        let _ = db.set_company_module(cid, "projects-field", true, true).expect("projects-field");
        let _ = db.upsert_custom_object(cid, "x_ext", "x_catering_pack", "Catering Pack", &["tier".to_owned(), "price".to_owned()]).expect("obj");
        let raw_tok = "statera-json2-test-token-2026";
        let _ = db.mint_bearer_token("api@json2.test", "owner", cid, raw_tok).expect("tok");
        raw_tok.to_owned()
    };

    let state = AppState::open(db_path.clone(), "sec".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);

    let call = |app: axum::Router, path: &str, body: Value| {
        let auth = format!("Bearer {token}");
        let uri = path.to_owned();
        async move {
            let req = Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .header("authorization", auth)
                .body(Body::from(body.to_string()))
                .expect("req");
            let resp = app.oneshot(req).await.expect("resp");
            let status = resp.status();
            let bytes = axum::body::to_bytes(resp.into_body(), 1_048_576).await.expect("bytes");
            let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            (status, v)
        }
    };

    // 1. Create custom records via `/json/2/x_catering_pack/create`
    let (st1, id1) = call(app.clone(), "/json/2/x_catering_pack/create", json!({"vals": {"tier": "gold", "price": 5000}})).await;
    assert_eq!(st1, StatusCode::OK);
    let (st2, id2) = call(app.clone(), "/json/2/x_catering_pack/create", json!({"vals": {"tier": "gold", "price": 7500}})).await;
    assert_eq!(st2, StatusCode::OK);
    let (st3, _id3) = call(app.clone(), "/json/2/x_catering_pack/create", json!({"vals": {"tier": "silver", "price": 2500}})).await;
    assert_eq!(st3, StatusCode::OK);

    // 2. `search_read` with Domain + fields + order + limit
    let (st_sr, rows) = call(
        app.clone(),
        "/json/2/x_catering_pack/search_read",
        json!({
            "domain": [["tier", "=", "gold"]],
            "fields": ["tier", "price"],
            "order": "price desc",
            "limit": 1
        }),
    )
    .await;
    assert_eq!(st_sr, StatusCode::OK);
    let arr = rows.as_array().expect("arr");
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["price"], 7500);

    // 3. `read_group` aggregation summing `price` by `tier`
    let (st_rg, groups) = call(
        app.clone(),
        "/json/2/x_catering_pack/read_group",
        json!({
            "groupby": ["tier"],
            "fields": ["price"]
        }),
    )
    .await;
    assert_eq!(st_rg, StatusCode::OK);
    let g_arr = groups.as_array().expect("groups");
    let gold = g_arr.iter().find(|g| g["tier"] == "gold").expect("gold group");
    assert_eq!(gold["__count"], 2);
    assert_eq!(gold["price"], 12_500);

    // 4. `write` + `unlink`
    let (st_w, w_res) = call(app.clone(), "/json/2/x_catering_pack/write", json!({"ids": [id1], "vals": {"price": 6000}})).await;
    assert_eq!(st_w, StatusCode::OK);
    assert_eq!(w_res["updated"], 1);

    let (st_u, u_res) = call(app.clone(), "/json/2/x_catering_pack/unlink", json!({"ids": [id2]})).await;
    assert_eq!(st_u, StatusCode::OK);
    assert_eq!(u_res["deleted"], 1);

    // 5. Ring-2 `fleet.vehicle` create & `search_read` via `/json/2/`
    let (st_fl, _) = call(app.clone(), "/json/2/fleet.vehicle/create", json!({"vals": {"plate": "B-EV-99", "model_name": "eSprinter", "odometer_km": 1200, "driver_name": "Kai"}})).await;
    assert_eq!(st_fl, StatusCode::OK);
    let (st_fl_r, fl_rows) = call(app, "/json/2/fleet.vehicle/search_read", json!({"domain": [["plate", "=", "B-EV-99"]]})).await;
    assert_eq!(st_fl_r, StatusCode::OK);
    assert_eq!(fl_rows.as_array().expect("fl").len(), 1);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

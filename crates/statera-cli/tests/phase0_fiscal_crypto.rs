//! Phase 0 Exit Gates 3 & 4:
//! - External `0600` `ML-DSA-65` key separation & backup same-directory refusal (`D4`, `D8`).
//! - 100 randomized mixed-VAT (`19%`, `7%`, `0%`) orders + full credit-note storno netting to exact `0`.
//! - `DeProd` vs `DevSandbox` fiscal TSE gate (`D3`), DND workflow block (`D9`),
//!   § 25 TDDDG `/t.js` & signed `/t/collect` (`D15`, `D19`), `Europe/Berlin` `.ics` (`D18`),
//!   and attendance-derived payroll CSV (`D20`).

mod common;

use std::collections::BTreeMap;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::growth::DndStatus;
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::db::StateraDb;
use statera_store::slice2::current_period_id;
use statera_store::slice9::{FiscalMode, PosCheckItem};
use statera_store::slice10::NewOrderLine;

use statera_cli::cli::execute_backup;
use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_req};

#[tokio::test]
async fn gate3_and_gate4_crypto_mixed_vat_fiscal_consent_tracking_ics_payroll() {
    let ws = TempWorkspace::new("gate34");
    let (dnd_contact_id, wf_id, table_id) = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
        db.set_company_module(1, "team-hr-de", true, true).expect("enable hr");
        db.set_company_module(1, "growth-automation", true, true).expect("enable growth");
        assert!(db.audit_private_key_is_external().expect("ext key check"));

        // Gate 4a: 100 randomized mixed-VAT (19%, 7%, 0%) orders + confirm + invoice + full credit-note storno => net 0
        let mut tb_before = BTreeMap::<u64, i128>::new();
        for r in db.trial_balance(1).expect("tb before") {
            let bal = i128::from(r.debit_minor) - i128::from(r.credit_minor);
            tb_before.insert(r.code, bal);
        }
        let mut rng = 0x5EED_CAFE_1234_5678_u64;
        let rates = [1900_u64, 700, 0];
        for i in 0..100_u64 {
            rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let lines: Vec<NewOrderLine> = (0..3)
                .map(|j| {
                    rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    let qty = (rng % 5) + 1;
                    let unit = ((rng >> 8) % 9500) + 500;
                    let disc = ((rng >> 20) % 4) * 500;
                    NewOrderLine {
                        description: format!("Line {i}-{j}"),
                        qty,
                        unit_net_minor: unit,
                        vat_rate_bps: rates[usize::try_from(j).expect("idx")],
                        discount_bps: disc,
                    }
                })
                .collect();
            let (ord, _) = db
                .create_multiline_order(1, &format!("MIX-{i:03}"), "Mixed Buyer", "", &lines)
                .expect("multiline order");
            db.confirm_sales_order_for_company(1, ord.id).expect("confirm");
            db.invoice_sales_order_for_company(1, ord.id, current_period_id()).expect("invoice");
            db.issue_credit_note(1, ord.id, "full storno").expect("credit note");
        }
        for r in db.trial_balance(1).expect("tb after") {
            let after = i128::from(r.debit_minor) - i128::from(r.credit_minor);
            let before = tb_before.get(&r.code).copied().unwrap_or(0);
            assert_eq!(after, before, "account {} did not net to zero after 100 stornos", r.code);
        }

        // Gate 4c: DND contact workflow blocks at step 0
        let dnd_c = db
            .upsert_crm_contact(1, "No Consent Guest", "noconsent@example.test", "+491711111111", "web", None)
            .expect("contact");
        db.set_contact_dnd(
            dnd_c.id,
            true,
            DndStatus::Permanent,
            DndStatus::Permanent,
            DndStatus::Permanent,
        )
        .expect("set dnd");
        let wfs = db.list_workflow_rules(1).expect("wfs");
        let wf_id = wfs[0].id;
        let run = db
            .execute_workflow_rule_with_quiet(1, wf_id, Some(dnd_c.id), Some(false))
            .expect("run wf");
        assert!(run.outcome.starts_with("blocked:"), "expected blocked, got {}", run.outcome);

        // Gate 4f: Clock in & out real attendance for payroll CSV
        let emps = db.list_staff_employees(1).expect("emps");
        let emp_id = emps[0].id;
        db.clock_staff_attendance(1, emp_id).expect("clock in");
        db.clock_staff_attendance(1, emp_id).expect("clock out");

        db.upsert_auth_user("owner@demo.local", "Owner", Role::Owner, Some("OwnerPass!2026"), &[1])
            .expect("owner");
        let tables = db.list_pos_tables(1).expect("tables");
        let tid = tables[0].id;
        let t_venue = tables[0].venue_name.clone();
        let mid = db
            .list_menu_items(1)
            .expect("menu")
            .into_iter()
            .find(|m| m.venue_name.is_empty() || m.venue_name.eq_ignore_ascii_case("ALL") || m.venue_name.eq_ignore_ascii_case(&t_venue))
            .map_or(0, |m| m.id);
        db.save_pos_table_check(
            1,
            tid,
            2,
            "",
            &[PosCheckItem {
                menu_item_id: mid,
                name: "Test Dish".to_owned(),
                qty: 1,
                unit_minor: 1900,
                vat_bps: 1900,
                course: "Hauptgang".to_owned(),
                seat_no: Some(1),
            }],
        )
        .expect("save check");
        (dnd_c.id, wf_id, tid)
    };
    assert!(wf_id > 0);

    // Gate 3: Backup refuses --key-out in same directory as --out
    let bad_backup = execute_backup(
        &ws.db_path,
        &ws.dir.join("out.age"),
        None,
        Some(&ws.dir.join("same-dir.agekey")),
        false,
        None,
    );
    assert!(bad_backup.is_err(), "same-dir key_out MUST fail");

    // Gate 4b: DeProd POS checkout without certified BSI TSE => 403 Forbidden (and DB latches against DevSandbox downgrade)
    let ws_prod = TempWorkspace::new("gate4-deprod");
    let prod_table_id = {
        let mut pdb = StateraDb::open(&ws_prod.db_path).expect("open prod db");
        pdb.seed_hospitality_demo(&ws_prod.vault_dir).expect("seed prod");
        pdb.upsert_auth_user("owner@demo.local", "Owner", Role::Owner, Some("OwnerPass!2026"), &[1]).expect("owner prod");
        let tid = pdb.list_pos_tables(1).expect("tables").into_iter().next().expect("t1").id;
        let mid = pdb.list_menu_items(1).expect("menu").into_iter().next().map_or(0, |m| m.id);
        pdb.save_pos_table_check(1, tid, 2, "", &[PosCheckItem {
            menu_item_id: mid, name: "Test Dish".to_owned(), qty: 1, unit_minor: 1900,
            vat_bps: 1900, course: "Hauptgang".to_owned(), seat_no: Some(1),
        }]).expect("save prod check");
        tid
    };
    let prod_state = AppState::open(ws_prod.db_path.clone(), "whsec-gate4".to_owned(), FiscalMode::DeProd, false)
        .expect("prod state");
    assert!(
        AppState::open(ws_prod.db_path.clone(), "whsec-gate4".to_owned(), FiscalMode::DevSandbox, false).is_err(),
        "DB latched in de_prod MUST refuse downgrade to dev_sandbox"
    );
    let prod_app = build_router(prod_state);
    let ck_prod = passkey_login_cookie(&prod_app, &ws_prod.db_path, "owner@demo.local", Some(1)).await;
    let (st_prod_pos, prod_pos_body, _) = send_req(
        &prod_app,
        Method::POST,
        &format!("/api/v2/pos/tables/{prod_table_id}/checkout"),
        &[("cookie", ck_prod.as_str())],
        Some(json!({ "method": "card", "tip_minor": 0 })),
    )
    .await;
    assert_eq!(st_prod_pos, StatusCode::FORBIDDEN, "DeProd MUST block uncertified TSE: {prod_pos_body}");

    // DevSandbox POS checkout => 200 OK with certified_bsi == false
    let dev_state = AppState::open(ws.db_path.clone(), "whsec-gate4".to_owned(), FiscalMode::DevSandbox, false)
        .expect("dev state");
    let dev_app = build_router(dev_state);
    let ck_dev = passkey_login_cookie(&dev_app, &ws.db_path, "owner@demo.local", Some(1)).await;
    let (st_dev_pos, dev_pos_body, _) = send_req(
        &dev_app,
        Method::POST,
        &format!("/api/v2/pos/tables/{table_id}/checkout"),
        &[("cookie", ck_dev.as_str())],
        Some(json!({ "method": "card", "tip_minor": 0 })),
    )
    .await;
    assert_eq!(st_dev_pos, StatusCode::OK, "{dev_pos_body}");
    let dev_pos_json: Value = serde_json::from_str(&dev_pos_body).expect("pos json");
    assert_eq!(dev_pos_json["receipt"]["certified_bsi"], Value::Bool(false));

    // Gate 4d: /t.js consent-gated + /t/collect requires HMAC or session
    let (st_tjs, tjs_body, _) = send_req(&dev_app, Method::GET, "/t.js", &[], None).await;
    assert_eq!(st_tjs, StatusCode::OK);
    let grant_idx = tjs_body.find("StateraGrantConsent").expect("consent fn");
    let ls_idx = tjs_body.find("localStorage.setItem").expect("ls write");
    assert!(ls_idx > grant_idx, "localStorage write MUST live inside StateraGrantConsent");

    let collect_payload = json!({ "contact_id": dnd_contact_id, "utm_source": "meta", "campaign": "spring" });
    let (st_anon, _, _) = send_req(&dev_app, Method::POST, "/t/collect", &[], Some(collect_payload.clone())).await;
    assert_eq!(st_anon, StatusCode::UNAUTHORIZED);

    let raw_collect = collect_payload.to_string();
    let hmac = compute_hmac_sha256_hex(b"whsec-gate4", raw_collect.as_bytes());
    let (st_signed, sig_body, _) = send_req(
        &dev_app,
        Method::POST,
        "/t/collect",
        &[("x-statera-track-sig", hmac.as_str())],
        Some(collect_payload),
    )
    .await;
    assert_eq!(st_signed, StatusCode::OK, "{sig_body}");

    // Gate 4e: Berlin TZID .ics + Gate 4f: Attendance payroll CSV
    let (st_ics, ics_body, _) = send_req(&dev_app, Method::GET, "/api/v2/banquet/calendar.ics", &[("cookie", ck_dev.as_str())], None).await;
    assert_eq!(st_ics, StatusCode::OK);
    assert!(ics_body.contains("TZID=Europe/Berlin"), "missing Berlin TZID in .ics");
    assert!(ics_body.contains("BEGIN:VTIMEZONE"), "missing VTIMEZONE in .ics");

    let (st_pay, pay_body, _) = send_req(&dev_app, Method::GET, "/api/v2/team/payroll.csv", &[("cookie", ck_dev.as_str())], None).await;
    assert_eq!(st_pay, StatusCode::OK);
    assert!(pay_body.contains("employee_id"), "unexpected payroll CSV: {pay_body}");
}

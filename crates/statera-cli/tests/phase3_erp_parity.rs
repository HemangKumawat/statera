//! Phase 3 Automated Exit Gates (`O1–O8`, `L10–L11`, `D20`):
//! 1. Accounting, Fiscal & Valuation Suite (HGB § 290/§ 311 consolidation, Cash-Basis VAT,
//!    FX reval+reversal, Skonto reconcile model, Down Payments, Budgets, Approvals, Dunning,
//!    ARAP/PRAP, Declining `AfA`, PEPPOL BIS 3.0, 1,000-move AVCO/FIFO == GL Stock property test,
//!    Legacy ERP valuation migration, GS1-128 FEFO, Recipes/WorkOrders, HACCP, Maintenance).
//! 2. Offline Edge POS Partition Test (25 mixed-VAT+voucher+promo+split+Trinkgeld checks,
//!    ML-DSA-65 signature check, idempotent replay, monotonic per-Kasse TSE counter, balanced GL).
//! 3. Operations, Subscriptions & HR Suite (Service vs Goods proration, Timesheet-to-Invoice,
//!    Expenses, Helpdesk SLA pause/breach, ArbZG/MiLoG/Cross-Entity Minijob over parameterized
//!    cap, DATEV LODAS, Leave/eAU shift block, 3-Way Match over-billing block).

use statera_core::enterprise_math::{
    ArbzgVerdict, AvcoPool, MinijobVerdict, avco_add_landed_cost, avco_issue, avco_receive,
    declining_balance_schedule, encode_escpos_receipt, encode_zvt_authorization,
};
use statera_core::operations::ProductKind;
use statera_core::valuation::{
    ValOutcome, ValuationState, issue_from_head_layer, receive_layer, sum_layer_val,
};
use statera_core::security::ConsolidationMode;
use statera_store::db::StateraDb;
use statera_store::edge_hr::{EdgePosReceipt, PayrollSettingsRow, StaffClockInput};
use statera_store::enterprise_acct::peppol_reports::{
    PeppolInvoiceInput, build_intrastat_csv, build_peppol_bis3_ubl, validate_peppol_bis3_rules,
};
use statera_store::wms_mrp::ErpValuationLayerImport;
use statera_store::wms_mrp::recipes_quality::RecipeComponent;

#[test]
fn phase3_exit_gate_1_accounting_fiscal_and_valuation_1000_moves() {
    let mut db = StateraDb::open_in_memory().expect("open mem db");
    let (c1, _) = db.init_company("Parent Holding GmbH", "DE", "de_skr03", "DE100000001").expect("c1");
    let c2 = db.upsert_company_entity("Controlled Venue GmbH", "GmbH", "DE111", "DE890001", "Berlin", ConsolidationMode::ControlledFull, 10_000).expect("c2").id;
    let c3 = db.upsert_company_entity("Associate Bistro GmbH", "GmbH", "DE222", "DE890002", "Berlin", ConsolidationMode::EquityExcluded, 2_900).expect("c3").id;

    // 1. HGB § 290 vs § 311 Consolidation Control Gate
    let l_ctrl = db.upsert_consolidation_link(c1, c2, 10_000, false).expect("ctrl link");
    assert_eq!(l_ctrl.hgb_relation, "controlled_subsidiary");
    let l_assoc = db.upsert_consolidation_link(c1, c3, 2_900, false).expect("assoc link");
    assert_eq!(l_assoc.hgb_relation, "associate_equity_only");

    let elim_ctrl = db
        .post_intercompany_elimination("2026-Q4", c1, c1, c2, 120_000)
        .expect("elim ctrl");
    assert_eq!(elim_ctrl.status, "eliminated");
    assert_eq!(elim_ctrl.eliminated_minor, 120_000);
    assert!(elim_ctrl.move_id.is_some());

    let elim_assoc = db
        .post_intercompany_elimination("2026-Q4", c1, c1, c3, 80_000)
        .expect("elim assoc");
    assert_eq!(elim_assoc.status, "excluded_hgb311_associate");
    assert_eq!(elim_assoc.eliminated_minor, 0);
    assert!(elim_assoc.move_id.is_none());

    // 2. Cash-Basis (`Ist`) VAT conservation across partial + final settlement
    let cb0 = db.post_cash_basis_invoice(c1, "RE-2026-IST-1", 100_000, 1900).expect("ist inv");
    assert_eq!(cb0.total_vat_minor, 19_000);
    assert_eq!(cb0.deferred_remaining_minor, 19_000);
    let (cb1, d1, _) = db.record_cash_basis_payment(c1, "RE-2026-IST-1", 59_500).expect("pay 1");
    let (cb2, d2, _) = db.record_cash_basis_payment(c1, "RE-2026-IST-1", 59_500).expect("pay 2");
    assert_eq!(d1 + d2, 19_000);
    assert_eq!(cb1.released_vat_minor + d2, 19_000);
    assert_eq!(cb2.deferred_remaining_minor, 0);

    // 3. FX Revaluation + period-open reversal
    let fx = db
        .revalue_fx_open_item(c1, "FX-USD-01", "USD", 100_000, 920_000, 950_000, true)
        .expect("fx reval");
    assert_eq!(fx.home_booked_minor, 92_000);
    assert_eq!(fx.home_closing_minor, 95_000);
    assert!(fx.reval_move_id.is_some());
    assert!(fx.reversed_move_id.is_some());

    // 4. Bank Reconciliation Model (2% Skonto), Down Payments, Budgets, Approvals, 3-Level Dunning, ARAP/PRAP, Declining AfA, Promotions
    let (_, skonto_diff) = db
        .apply_bank_reconcile_model(c1, "Skonto 2%", "RE-SK-1", 100_000, 98_000, 200, 50)
        .expect("skonto ok");
    assert_eq!(skonto_diff, 2_000);
    assert!(
        db.apply_bank_reconcile_model(c1, "Skonto 2%", "RE-SK-2", 100_000, 90_000, 200, 50)
            .is_err(),
        "shortfall beyond Skonto+tolerance must fail"
    );
    let dp_id = db.post_down_payment(c1, "SO-DP-1", 3000, 30_000).expect("down payment");
    assert!(dp_id > 0);
    let bvar = db.upsert_budget_and_variance(c1, "2026-12", 8400, 150_000).expect("budget");
    assert_eq!(bvar.planned_minor, 150_000);
    let a1 = db.advance_approval_chain(c1, "purchase_order", "PO-99", 2, "mgr@demo.test").expect("a1");
    assert_eq!(a1.status, "pending");
    let a2 = db.advance_approval_chain(c1, "purchase_order", "PO-99", 2, "owner@demo.test").expect("a2");
    assert_eq!(a2.status, "approved");

    assert!(db.post_dunning_level(c1, "RE-DUN-1", 1, 0).expect("d1").is_none());
    assert!(db.post_dunning_level(c1, "RE-DUN-1", 2, 500).expect("d2").is_some());
    assert!(db.post_dunning_level(c1, "RE-DUN-1", 3, 1000).expect("d3").is_some());

    let arap = db.post_deferral_schedule(c1, "INS-2026", "arap", 100_000, 3, 4360).expect("arap");
    assert_eq!(arap.slices_minor.iter().sum::<u64>(), 100_000);
    assert_eq!(arap.slices_minor, vec![33_333, 33_333, 33_334]);
    let prap = db.post_deferral_schedule(c1, "ANNUAL-SUB", "prap", 10_000, 3, 8400).expect("prap");
    assert_eq!(prap.slices_minor.iter().sum::<u64>(), 10_000);

    let afa_decl = declining_balance_schedule(250_000, 5, 2500);
    assert_eq!(afa_decl.iter().sum::<u64>(), 250_000);

    let disc = db.upsert_and_apply_promotion(c1, "WINTER10", 1000, 0, 25_000).expect("promo");
    assert_eq!(disc, 2_500);

    // 5. PEPPOL BIS 3.0 UBL 2.1 + Intrastat + Declarative BWA/Bilanz Report Engine
    let ubl = build_peppol_bis3_ubl(&PeppolInvoiceInput {
        invoice_id: "INV-PEPPOL-2026-01".to_owned(),
        issue_date: "2026-12-09".to_owned(),
        due_date: "2026-12-23".to_owned(),
        buyer_reference: "LEITWEG-991-12345-67".to_owned(),
        seller_name: "Lindenhof Gastro Group GmbH".to_owned(),
        seller_endpoint_id: "9930:DE123456789".to_owned(),
        seller_vat_id: "DE123456789".to_owned(),
        seller_country: "DE".to_owned(),
        seller_tax_number: "17/410/01234".to_owned(),
        seller_legal_id: String::new(),
        seller_id: String::new(),
        is_kleinunternehmer: false,
        exemption_reason: String::new(),
        buyer_name: "Nordic Catering AB".to_owned(),
        buyer_endpoint_id: "0007:5560123456".to_owned(),
        buyer_country: "SE".to_owned(),
        line_description: "Event Catering Service".to_owned(),
        net_minor: 100_000,
        vat_rate_bps: 1900,
    })
    .expect("peppol xml");
    validate_peppol_bis3_rules(&ubl).expect("peppol rules valid");
    assert!(ubl.contains("<cbc:PayableAmount currencyID=\"EUR\">1190.00</cbc:PayableAmount>"));
    let intra = build_intrastat_csv("202612", &[("FR", "22042106", 120, 45_000)]);
    assert!(intra.contains("202612;FR;22042106;120;450.00"));
    assert_eq!(db.run_declarative_report(c1, "bwa").expect("bwa").len(), 3);
    assert_eq!(db.run_declarative_report(c1, "bilanz").expect("bilanz").len(), 3);

    // 6. 1,000 randomized receive/issue/return/landed-cost moves across BOTH AVCO & FIFO
    let mut seed: u64 = 0x57A7_E2A3_2026_1209;
    let mut next_rand = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        seed >> 16
    };
    let mut avco = AvcoPool { qty: 0, total_val_minor: 0, gl_stock_minor: 0 };
    let mut fifo = ValuationState { layers: Vec::new(), gl_stock_val_minor: 0 };
    let mut layer_seq = 1_u64;
    for step in 0..1_000_u64 {
        let r = next_rand();
        match r % 4 {
            0 | 3 => {
                // Receive (or customer return in)
                let q = (r % 25) + 1;
                let v = q * (((r / 31) % 400) + 50);
                avco = avco_receive(avco, q, v);
                let (f_next, fo) = receive_layer(&fifo, layer_seq, 1, q, v);
                assert_eq!(fo, ValOutcome::Applied);
                fifo = f_next;
                layer_seq += 1;
            }
            1 => {
                // Landed cost capitalization on AVCO
                let lc = (r % 500) + 10;
                avco = avco_add_landed_cost(avco, lc);
            }
            _ => {
                // Issue from AVCO & FIFO head layer
                if avco.qty > 0 {
                    let take = ((r % avco.qty) + 1).min(avco.qty);
                    let (a_next, _) = avco_issue(avco, take);
                    avco = a_next;
                }
                if let Some(head) = fifo.layers.first() {
                    let take = ((r % head.rem_qty) + 1).min(head.rem_qty);
                    let (f_next, _, fo) = issue_from_head_layer(&fifo, 1, take);
                    assert_eq!(fo, ValOutcome::Applied);
                    fifo = f_next;
                }
            }
        }
        assert_eq!(avco.total_val_minor, avco.gl_stock_minor, "AVCO drift at step {step}");
        assert_eq!(sum_layer_val(&fifo.layers), fifo.gl_stock_val_minor, "FIFO drift at step {step}");
    }

    // Also verify DB-backed AVCO + Landed Cost + Legacy ERP Valuation migration == GL Stock 3980
    let mut db_val = StateraDb::open_in_memory().expect("open val db");
    let (vc, _) = db_val.init_company("Val Test GmbH", "DE", "de_skr03", "DE200000001").expect("vc");
    let r1 = db_val.avco_receive_stock(vc, 101, 20, 40_000, "PO-1").expect("rcv");
    assert_eq!(r1.total_val_minor, u64::try_from(r1.gl_stock_minor).unwrap_or(0));
    let r2 = db_val.avco_apply_landed_cost(vc, 101, 4_000, "FREIGHT-1").expect("lc");
    assert_eq!(r2.total_val_minor, 44_000);
    assert_eq!(r2.gl_stock_minor, 44_000);
    let (r3, cogs) = db_val.avco_issue_stock(vc, 101, 5, "SO-1").expect("iss");
    assert_eq!(cogs, 11_000);
    assert_eq!(r3.total_val_minor, 33_000);
    assert_eq!(r3.gl_stock_minor, 33_000);

    let erp_layers = vec![
        ErpValuationLayerImport { source_id: 7001, product_id: 201, costing_method: "avco".to_owned(), qty: 10, value_minor: 25_000 },
        ErpValuationLayerImport { source_id: 7002, product_id: 202, costing_method: "fifo".to_owned(), qty: 5, value_minor: 15_000 },
    ];
    let m1 = db_val.migrate_erp_valuation_layers(vc, &erp_layers).expect("mig val 1");
    assert_eq!(m1.imported_layers, 2);
    assert_eq!(m1.diff_minor, 0);
    let m2 = db_val.migrate_erp_valuation_layers(vc, &erp_layers).expect("mig val 2");
    assert_eq!(m2.imported_layers, 0);
    assert_eq!(m2.skipped_duplicates, 2);
    assert_eq!(m2.diff_minor, 0);

    // GS1-128 WMS + FEFO picking + Recipe Wareneinsatzquote + Work Order + HACCP + Maintenance
    let (_, bin_id) = db_val.upsert_warehouse_bin(vc, "WH-KITCHEN", "Central Kitchen", "COLD-A1").expect("bin");
    let _ = db_val.intake_gs1_lot(vc, 501, Some(bin_id), "(01)04012345678901(17)270115(10)LOT-LATE", 10).expect("lot1");
    let _ = db_val.intake_gs1_lot(vc, 501, Some(bin_id), "(01)04012345678901(17)261220(10)LOT-EARLY", 6).expect("lot2");
    let picked = db_val.pick_lot_fefo(vc, 501, 8).expect("fefo pick");
    assert_eq!(picked, vec![("LOT-EARLY".to_owned(), 6), ("LOT-LATE".to_owned(), 2)]);

    let rec = db_val
        .upsert_recipe_bom(
            vc,
            601,
            "Zanderfilet am See",
            10,
            2_800,
            &[
                RecipeComponent { ingredient_name: "Zander".to_owned(), qty_grams: 2000, unit_cost_minor: 6_000 },
                RecipeComponent { ingredient_name: "Gemuese & Butter".to_owned(), qty_grams: 1500, unit_cost_minor: 2_400 },
            ],
            1_000,
            "[{\"step\":\"prep\",\"mins\":25}]",
            "",
        )
        .expect("recipe");
    assert_eq!(rec.cost_per_portion_minor, 840);
    assert_eq!(rec.wareneinsatz_bps, 3_000); // 30.00% food cost
    let wo = db_val.execute_work_order(vc, rec.recipe_id, 2).expect("wo");
    assert_eq!(wo.finished_cost_minor + wo.byproduct_cost_minor, 16_800);
    let haccp_ok = db_val.record_haccp_check(vc, "Lindenhof", "Kuehlhaus 1", 38, 0, 40, "chef").expect("haccp");
    assert!(haccp_ok.passed);
    let haccp_fail = db_val.record_haccp_check(vc, "Lindenhof", "Kuehlhaus 1", 85, 0, 40, "chef").expect("haccp fail");
    assert!(!haccp_fail.passed);
    let maint = db_val.schedule_maintenance(vc, "Rational Combi Steamer", "preventive", "2027-01-10").expect("maint");
    assert_eq!(maint.state, "scheduled");

    assert!(db.verify_all().expect("verify c1").ok);
    assert!(db_val.verify_all().expect("verify val").ok);
}

#[test]
fn phase3_exit_gate_2_offline_edge_pos_25_checks_partition_and_replay() {
    let mut db = StateraDb::open_in_memory().expect("open db");
    let (cid, _) = db.init_company("Edge POS Venue GmbH", "DE", "de_skr03", "DE300000001").expect("cid");
    db.issue_gift_voucher(cid, statera_store::slice2::current_period_id(), "GV-EDGE-01", "Edge Guest", 5_000).expect("voucher");

    // Build 25 realistic offline checks: mixed 19%+7% VAT, voucher, promo, split cash+card, Trinkgeld, Wechselgeld
    let mut receipts = Vec::with_capacity(25);
    for i in 1..=25_u64 {
        let net_19 = 2_000 + i * 100;
        let vat_19 = (net_19 * 19) / 100;
        let net_7 = 1_000;
        let vat_7 = 70;
        let tip = if i % 2 == 0 { 250 } else { 0 };
        let gross_plus_tip = net_19 + vat_19 + net_7 + vat_7 + tip;
        let voucher = if i % 5 == 0 { 500 } else { 0 };
        let cash = (gross_plus_tip - voucher) / 2;
        let card = gross_plus_tip - voucher - cash;
        receipts.push(EdgePosReceipt {
            local_receipt_uid: format!("KASSE-BAR1-OFFLINE-{i:04}"),
            kasse_client_id: "KASSE-BAR1-SWISSBIT".to_owned(),
            tse_counter: i,
            net_19_minor: net_19,
            vat_19_minor: vat_19,
            net_7_minor: net_7,
            vat_7_minor: vat_7,
            tip_minor: tip,
            change_minor: if i % 3 == 0 { 150 } else { 0 },
            voucher_redeemed_minor: voucher,
            voucher_code: if voucher > 0 { "GV-EDGE-01".to_owned() } else { String::new() },
            promo_discount_minor: if i % 4 == 0 { 200 } else { 0 },
            cash_paid_minor: cash,
            card_paid_minor: card,
        });
    }

    let (payload, sig_hex) = db.sign_edge_pos_batch(cid, &receipts).expect("ml-dsa-65 sign");
    // Tampered signature must be rejected with 0 rows committed
    assert!(db.sync_edge_pos_batch(cid, &payload, "deadbeef").is_err());

    // First reconnect sync: all 25 committed with monotonic TSE counter 1..=25
    let s1 = db.sync_edge_pos_batch(cid, &payload, &sig_hex).expect("sync 1");
    assert_eq!(s1.synced_new, 25);
    assert_eq!(s1.skipped_duplicates, 0);
    assert_eq!(s1.highest_tse_counter, 25);
    assert!(s1.signature_verified);

    // Replay exact same batch after network hiccup: 0 duplicates posted!
    let s2 = db.sync_edge_pos_batch(cid, &payload, &sig_hex).expect("sync 2 replay");
    assert_eq!(s2.synced_new, 0);
    assert_eq!(s2.skipped_duplicates, 25);
    assert_eq!(s2.highest_tse_counter, 25);

    // Verify ESC/POS & ZVT hardware framing builders
    assert!(encode_escpos_receipt(&["KASSE-BAR1", "TSE #25 OK"]).starts_with(&[0x1B, 0x40]));
    assert_eq!(encode_zvt_authorization(4_590)[0..2], [0x06, 0x01]);

    // Primary GL trial balance + ML-DSA-65 chain must remain 100% balanced & verified!
    let ver = db.verify_all().expect("verify edge pos");
    assert!(ver.ok, "issues: {:?}", ver.issues);
}

#[test]
fn phase3_exit_gate_3_ops_subscriptions_hr_lodas_leave_and_3way_match() {
    let mut db = StateraDb::open_in_memory().expect("open db");
    let (c1, _) = db.init_company("Venue Alpha GmbH", "DE", "de_skr03", "DE400000001").expect("c1");
    let c2 = db.upsert_company_entity("Venue Beta GmbH", "GmbH", "DE333", "DE890003", "Berlin", ConsolidationMode::ControlledFull, 10_000).expect("c2").id;

    // 1. Service vs Goods Subscription Proration
    let sub_svc = db.bill_subscription_prorated(c1, "SUB-SVC-1", ProductKind::Service, 9_000, 10, 30).expect("sub svc");
    assert_eq!(sub_svc.billed_minor, 3_000);
    let sub_goods = db.bill_subscription_prorated(c1, "SUB-GDS-1", ProductKind::Goods, 9_000, 10, 30).expect("sub goods");
    assert_eq!(sub_goods.billed_minor, 9_000);

    // 2. Field Service Timesheet-to-Invoice & Expenses balanced GL
    let ws = db.invoice_field_worksheet(c1, "Sound System Install", "Event Haus", "Max Tech", 150, 12_000).expect("ws");
    assert_eq!(ws.net_minor, 30_000);
    assert_eq!(ws.vat_minor, 5_700);
    assert_eq!(ws.gross_minor, 35_700);
    let exp = db.post_expense_claim(c1, "Anna Service", "Hotel & Bahn", 10_000, 1900).expect("exp");
    assert_eq!(exp.gross_minor, 11_900);

    // 3. Helpdesk SLA deterministic pause/resume/breach clock
    let t0 = db.create_helpdesk_ticket(c1, "Kasse Bar 2 Drucker", "high", 60).expect("ticket");
    let t1 = db.advance_helpdesk_sla(c1, t0.id, 40, Some(true)).expect("t1");
    assert_eq!(t1.elapsed_mins, 40);
    assert!(t1.paused);
    assert!(!t1.breached);
    let t2 = db.advance_helpdesk_sla(c1, t0.id, 999, Some(false)).expect("t2 paused");
    assert_eq!(t2.elapsed_mins, 40, "elapsed must stay frozen while paused");
    assert!(!t2.breached);
    let t3 = db.advance_helpdesk_sla(c1, t0.id, 25, None).expect("t3 breach");
    assert_eq!(t3.elapsed_mins, 65);
    assert!(t3.breached);

    // 4. Staff Kiosk Timeclock: L10 ArbZG/MiLoG + L11 Cross-Entity Minijob over parameterized cap + LODAS + Leave block
    db.upsert_payroll_settings(&PayrollSettingsRow {
        minijob_cap_minor: 60_300,
        warn_margin_minor: 5_000,
        night_surcharge_bps: 2_500,
        sunday_surcharge_bps: 5_000,
        holiday_surcharge_bps: 12_500,
    })
    .expect("settings");
    let worker_id = db.register_staff_worker("Lukas Service", "4829", true, 1_500, "PNR-0042").expect("worker");

    // Approved eAU sick leave blocks overlapping shift
    let _ = db.record_staff_leave(c1, worker_id, "eau_sick", "2026-12-10", "2026-12-12", "eAU-2026-881").expect("leave");
    assert!(
        db.record_staff_shift(&StaffClockInput {
            company_id: c1, worker_id, work_date: "2026-12-11".to_owned(),
            net_work_mins: 480, break_mins: 30, rest_since_prior_mins: 720,
            night_mins: 0, sunday_mins: 0, holiday_mins: 0, hospitality_exception: true, days_lag_to_record: 0,
        })
        .is_err(),
        "approved leave/eAU must block overlapping shift"
    );

    // ArbZG violation check (>10h)
    let sh_bad = db
        .record_staff_shift(&StaffClockInput {
            company_id: c1, worker_id, work_date: "2026-12-01".to_owned(),
            net_work_mins: 615, break_mins: 45, rest_since_prior_mins: 720,
            night_mins: 0, sunday_mins: 0, holiday_mins: 0, hospitality_exception: false, days_lag_to_record: 1,
        })
        .expect("bad shift recorded with violation");
    assert_eq!(sh_bad.arbzg_verdict, ArbzgVerdict::ViolationDailyMax10h);

    // Cross-entity Minijob test: Entity 1 = 300 EUR (within 603 EUR), Entity 2 = 360 EUR (within 603 EUR), SUM > 603 EUR!
    let sh_c1 = db
        .record_staff_shift(&StaffClockInput {
            company_id: c1, worker_id, work_date: "2026-12-03".to_owned(),
            net_work_mins: 600, break_mins: 45, rest_since_prior_mins: 720,
            night_mins: 120, sunday_mins: 0, holiday_mins: 0, hospitality_exception: true, days_lag_to_record: 1,
        })
        .expect("sh_c1");
    assert_eq!(sh_c1.arbzg_verdict, ArbzgVerdict::Compliant);
    assert!(sh_c1.tax_free_surcharge_minor > 0);
    let _ = db
        .record_staff_shift(&StaffClockInput {
            company_id: c2, worker_id, work_date: "2026-12-05".to_owned(),
            net_work_mins: 600, break_mins: 45, rest_since_prior_mins: 720,
            night_mins: 0, sunday_mins: 180, holiday_mins: 0, hospitality_exception: true, days_lag_to_record: 1,
        })
        .expect("sh_c2_a");
    let sh_c2_b = db
        .record_staff_shift(&StaffClockInput {
            company_id: c2, worker_id, work_date: "2026-12-07".to_owned(),
            net_work_mins: 600, break_mins: 45, rest_since_prior_mins: 720,
            night_mins: 0, sunday_mins: 0, holiday_mins: 0, hospitality_exception: true, days_lag_to_record: 1,
        })
        .expect("sh_c2_b");
    assert!(matches!(sh_c2_b.minijob_verdict, MinijobVerdict::BreachCrossEntityCap(_)));

    let lodas = db.export_datev_lodas(c1, "2026-12").expect("lodas");
    assert!(lodas.contains("Ziel=LODAS"));
    assert!(lodas.contains("PNR-0042"));

    // 5. 3-Way Match blocks over-billed qty & price
    let _ = db.upsert_po_three_way(c1, "PO-3WAY-1", "Getraenke Grosshandel", 100, 1_200).expect("po");
    let _ = db.receive_po_three_way(c1, "PO-3WAY-1", 60).expect("rcv 60");
    assert!(db.bill_po_three_way(c1, "PO-3WAY-1", 70, 1_200).is_err(), "over-billed qty blocked");
    assert!(db.bill_po_three_way(c1, "PO-3WAY-1", 60, 1_350).is_err(), "over-billed price blocked");
    let ok_bill = db.bill_po_three_way(c1, "PO-3WAY-1", 60, 1_200).expect("valid bill");
    assert_eq!(ok_bill.billed_qty, 60);

    assert!(db.verify_all().expect("verify final").ok);
}

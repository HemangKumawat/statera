//! Phase 28 integration test: Signed Statutory Rulepack + Germany/EU 2026–2027 Compliance Pack.
//! Covers every active bug fix & statutory gate in PR 1:
//! 1. Signed `rules/de-statutory.toml` (`ML-DSA-65`, `SigDomain::StatutoryRulepack`) + OTA sync,
//!    unsigned tamper rejection, and anti-rollback rejection.
//! 2. Dynamic 2026 -> 2027 `Mindestlohn` (€13.90 -> €14.60) + `Minijob` (€603 -> €633) + below-floor rejection.
//! 3. Permanent 7% gastronomy food VAT (dine-in + takeaway, 2026+) + 19% drinks + mixed-VAT voucher redemption.
//! 4. Inbound `XRechnung` UBL 2.1 + `ZUGFeRD` CII + hybrid PDF embedded XML parser, outbound `381` `CreditNote`,
//!    and EN 16931 `0%` exemption codes (`E` Kleinunternehmer, `AE` Reverse Charge, `K` Intra-EU).
//! 5. `§ 146a Abs. 4 AO` ELSTER Bruttomethode `Kassenmeldung` JSON + XML export + mark-reported.
//! 6. SEPA `pain.001.001.09` structured `<PstlAdr>` + Verification of Payee (`VoP`).
//! 7. Mandatory 2-step electronic `Widerrufsbutton` (`/widerruf`, `POST /api/v3/public/withdrawal`),
//!    `§ 5 DDG` / `BFSG` public legal footer endpoint, `EU AI Act Art. 50` widget notice,
//!    `§ 201 StGB` recording consent gate on `meeting-crm`, `VerpackDG`/PPWR `packaging_mode`,
//!    and `BEG IV` 8-year *Buchungsbelege* retention.

mod common;

use axum::http::{Method, StatusCode};
use base64::Engine as _;
use common::{TempWorkspace, passkey_login_cookie, send_req};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::banking::Role;
use statera_core::docvault::{DocCategory, gobd_retention_years};
use statera_core::german_tax::estimate_est_single_minor_for_date;
use statera_core::hospitality::{DiningMode, MenuItemTaxKind, hospitality_vat_bps_effective};
use statera_core::idempotency::InvoiceLine;
use statera_core::statutory_rules::{
    EinvoiceMandateDecision, KleinunternehmerCliffDecision, RulepackSyncDecision,
    embedded_de_rulepack, eval_einvoice_mandate, eval_kleinunternehmer_cliff, resolve_mindestlohn,
};
use statera_pqc::{
    PINNED_RELEASE_PUBKEY_HEX, SigDomain, generate_ml_dsa_65_keypair, sign_detached_in,
    verify_detached_in,
};
use statera_store::db::StateraDb;
use statera_store::german::{
    DeInvoiceExtended, DeInvoiceSpec, QuoteDisplayMode, SepaPostalAddress, SepaStructuredTransfer,
    VopStatus, ZeroVatCategory, parse_inbound_einvoice_bytes, render_din5008_zugferd_pdfa3,
    render_facturx_cii_xml, render_sepa_pain001_v09_structured_xml, render_xrechnung_ubl_extended,
};
use statera_store::slice9::FiscalMode;

fn parse_j(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or_else(|e| panic!("invalid json ({e}): {s}"))
}

#[test]
fn phase28_statutory_rulepack_and_einvoice_sepa_core_gates() {
    // 1. Canonical checked-in rulepack + ML-DSA-65 signature (once signed with root key)
    let rp_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/de-statutory.toml");
    let sig_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/signature.hex");
    let raw_toml = std::fs::read_to_string(&rp_path).expect("read rules/de-statutory.toml");
    let raw_sig = std::fs::read_to_string(&sig_path).expect("read rules/signature.hex");
    assert!(
        verify_detached_in(
            SigDomain::StatutoryRulepack,
            PINNED_RELEASE_PUBKEY_HEX.trim(),
            raw_toml.as_bytes(),
            raw_sig.trim(),
        )
        .expect("verify"),
        "checked-in rules/de-statutory.toml MUST carry a valid ML-DSA-65 signature under PINNED_RELEASE_PUBKEY_HEX"
    );

    // 2. Date-sensitive 2026 vs 2027 Mindestlohn, Minijob, EStG Grundfreibetrag, Gastronomy VAT
    let rp = embedded_de_rulepack();
    let w26 = resolve_mindestlohn(&rp, "2026-12-31");
    assert_eq!((w26.hourly_minor, w26.minijob_cap_minor), (1390, 60_300));
    let w27 = resolve_mindestlohn(&rp, "2027-01-01");
    assert_eq!((w27.hourly_minor, w27.minijob_cap_minor), (1460, 63_300));

    assert_eq!(hospitality_vat_bps_effective("2025-12-31", MenuItemTaxKind::Food, DiningMode::DineIn), 1900);
    assert_eq!(hospitality_vat_bps_effective("2026-01-01", MenuItemTaxKind::Food, DiningMode::DineIn), 700);
    assert_eq!(hospitality_vat_bps_effective("2027-06-15", MenuItemTaxKind::Food, DiningMode::DineIn), 700);
    assert_eq!(hospitality_vat_bps_effective("2026-01-01", MenuItemTaxKind::Drink, DiningMode::DineIn), 1900);

    // EStG Grundfreibetrag rises 2026 (€12,348) -> 2027 (€12,564) -> 2028 (€12,900)
    assert_eq!(estimate_est_single_minor_for_date(1_256_400, "2027-03-01"), 0);
    assert!(estimate_est_single_minor_for_date(1_256_400, "2026-03-01") > 0);

    // E-Rechnung €800k 2027 cliff + § 19 UStG €25k/€100k hard mid-year cliff
    assert_eq!(
        eval_einvoice_mandate(&rp, "2027-01-15", true, 50_000, 90_000_000),
        EinvoiceMandateDecision::RequireEn16931
    );
    assert_eq!(
        eval_einvoice_mandate(&rp, "2027-01-15", true, 50_000, 50_000_000),
        EinvoiceMandateDecision::PdfAllowedWithConsent
    );
    assert_eq!(
        eval_einvoice_mandate(&rp, "2028-01-01", true, 50_000, 50_000_000),
        EinvoiceMandateDecision::RequireEn16931
    );
    assert_eq!(
        eval_kleinunternehmer_cliff(&rp, 2_000_000, 9_500_000, 600_000),
        KleinunternehmerCliffDecision::MustChargeVatImmediately
    );

    // BEG IV 8-year Buchungsbelege vs 10-year TaxNotice
    assert_eq!(gobd_retention_years(DocCategory::IncomingInvoice), 8);
    assert_eq!(gobd_retention_years(DocCategory::OutgoingInvoice), 8);
    assert_eq!(gobd_retention_years(DocCategory::BankStatement), 8);
    assert_eq!(gobd_retention_years(DocCategory::PosZReport), 8);
    assert_eq!(gobd_retention_years(DocCategory::TaxNotice), 10);

    // 3. Outbound 381 CreditNote + EN 16931 0% exemption codes + Inbound UBL/CII/PDF round-trip
    let mut ext = DeInvoiceExtended::from_base(DeInvoiceSpec {
        invoice_number: "GS-2027-001".to_owned(),
        issue_date: "2027-01-10".to_owned(),
        seller_name: "Lindenhof Gastronomie GmbH".to_owned(),
        seller_vat_id: "DE123456789".to_owned(),
        buyer_name: "Nordic Events GmbH".to_owned(),
        buyer_vat_id: "DE987654321".to_owned(),
        buyer_reference: "LEITWEG-991-00001-01".to_owned(),
        lines: vec![InvoiceLine {
            description: "Korrektur Bankett-Pauschale".to_owned(),
            net_minor: 50_000,
            rate_bps: 0,
        }],
    });
    ext.invoice_type_code = 381;
    ext.billing_reference_id = "RE-2027-001".to_owned();
    ext.zero_vat_category = ZeroVatCategory::ReverseChargeAe;
    let ubl = render_xrechnung_ubl_extended(&ext);
    assert!(ubl.contains("<CreditNote xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2\" "));
    assert!(ubl.contains("<cbc:CreditNoteTypeCode>381</cbc:CreditNoteTypeCode>"));
    assert!(ubl.contains("<cac:CreditNoteLine>"));
    assert!(ubl.contains("VATEX-EU-AE"));
    assert!(ubl.contains("<cbc:ID>RE-2027-001</cbc:ID>"));
    let parsed_ubl = parse_inbound_einvoice_bytes(ubl.as_bytes()).expect("parse UBL");
    assert_eq!(parsed_ubl.invoice_number, "GS-2027-001");
    assert_eq!(parsed_ubl.invoice_type_code, 381);
    assert_eq!(parsed_ubl.gross_total_minor, 50_000);

    let cii = render_facturx_cii_xml(&ext);
    assert!(cii.contains("VATEX-EU-AE"));
    let parsed_cii = parse_inbound_einvoice_bytes(cii.as_bytes()).expect("parse CII");
    assert_eq!(parsed_cii.invoice_number, "GS-2027-001");
    assert_eq!(parsed_cii.invoice_type_code, 381);

    let pdf = render_din5008_zugferd_pdfa3(&ext, QuoteDisplayMode::Itemized);
    let parsed_pdf = parse_inbound_einvoice_bytes(&pdf).expect("extract embedded XML from ZUGFeRD PDF");
    assert_eq!(parsed_pdf.invoice_number, "GS-2027-001");
    assert!(parsed_pdf.xml_precedence_applied);

    // 4. SEPA pain.001.001.09 structured <PstlAdr> + VoP
    let debtor_addr = SepaPostalAddress {
        street_name: "Seepromenade".to_owned(),
        building_no: "12".to_owned(),
        postal_code: "13507".to_owned(),
        town_name: "Berlin".to_owned(),
        country: "DE".to_owned(),
    };
    let tx = SepaStructuredTransfer {
        msg_id: "E2E-2027-01".to_owned(),
        creditor_name: "Metro Deutschland GmbH".to_owned(),
        creditor_iban: "DE44500105175407324931".to_owned(),
        creditor_address: SepaPostalAddress {
            street_name: "Metro-Straße".to_owned(),
            building_no: "1".to_owned(),
            postal_code: "40235".to_owned(),
            town_name: "Düsseldorf".to_owned(),
            country: "DE".to_owned(),
        },
        amount_minor: 42_500,
        remittance_info: "RE-2027-8812".to_owned(),
        vop_status: VopStatus::Match,
    };
    assert!(!tx.vop_status.requires_explicit_warning());
    assert!(VopStatus::CloseMatch.requires_explicit_warning());
    let sepa_xml = render_sepa_pain001_v09_structured_xml(
        "MSG-2027-01",
        "2027-01-12",
        "Lindenhof Gastronomie GmbH",
        "DE89370400440532013000",
        &debtor_addr,
        &[tx],
    );
    assert!(sepa_xml.contains("pain.001.001.09"));
    assert!(sepa_xml.contains("<PstlAdr><StrtNm>Seepromenade</StrtNm><BldgNb>12</BldgNb>"));
    assert!(sepa_xml.contains("<StrtNm>Metro-Straße</StrtNm>"));
}

#[tokio::test]
async fn phase28_http_and_store_2027_compliance_end_to_end() {
    let ws = TempWorkspace::new("phase28_de_2027");
    let first_menu_id: u64 = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        db.upsert_auth_user("owner@statera.demo", "Owner", Role::Owner, None, &[1]).expect("owner");
        let menu = db.list_menu_items(1).expect("menu");
        let menu_id = menu
            .iter()
            .find(|m| {
                (m.venue_name.is_empty() || m.venue_name.eq_ignore_ascii_case("Lindenhof Gartenhaus"))
                    && !m.category.to_ascii_lowercase().contains("getr")
            })
            .map_or(menu[0].id, |m| m.id);

        // Staff registration enforces Mindestlohn floor & dynamic Minijob cap
        assert!(
            db.register_staff_worker("Underpaid", "1234", true, 1_000, "P-BAD")
                .is_err(),
            "wage below statutory Mindestlohn must be rejected"
        );
        let worker_id = db
            .register_staff_worker("Compliant Staff", "5678", true, 1_500, "P-OK")
            .expect("compliant staff");
        assert!(worker_id > 0);
        assert!(db.get_payroll_settings().expect("payroll settings").minijob_cap_minor >= 60_300);

        // Mixed 7%/19% voucher split redemption (10000 food 7% + 5000 drinks 19% = 15000 total)
        let v = db
            .issue_gift_voucher(1, 202_701, "GV-MIXED-2027", "Guest", 15_000)
            .expect("issue voucher");
        let res = db
            .redeem_gift_voucher_split(1, 202_701, &v.code, 10_000, 5_000, "Lindenhof Gartenhaus")
            .expect("redeem split");
        assert_eq!(res.remaining_minor, 0);
        assert!(res.move_id.is_some());
        assert!(db.verify_all().expect("verify ledger").ok);

        // Signed OTA Rulepack sync: test acceptance + anti-rollback + tamper rejection with fresh key
        let kp = generate_ml_dsa_65_keypair().expect("kp");
        let rp_v2 = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/de-statutory.toml"),
        )
        .expect("read rulepack")
        .replace("rulepack_seq = 2026121801", "rulepack_seq = 2026121802");
        let bad_sig = "00".repeat(32);
        assert_eq!(
            db.apply_signed_statutory_rulepack(1, &rp_v2, &bad_sig, Some(&kp.public_key_hex))
                .expect("reject bad sig"),
            RulepackSyncDecision::DenyInvalidPqcSig
        );
        let good_sig = sign_detached_in(SigDomain::StatutoryRulepack, &kp, rp_v2.as_bytes()).expect("sign");
        assert_eq!(
            db.apply_signed_statutory_rulepack(1, &rp_v2, &good_sig, Some(&kp.public_key_hex))
                .expect("accept seq 2"),
            RulepackSyncDecision::AcceptNewRulepack
        );
        // Rollback back to seq 2 (not strictly higher) must fail
        assert_eq!(
            db.apply_signed_statutory_rulepack(1, &rp_v2, &good_sig, Some(&kp.public_key_hex))
                .expect("reject rollback"),
            RulepackSyncDecision::DenyRollback
        );
        menu_id
    };

    let state = AppState::open(ws.db_path.clone(), "sec-p28".to_owned(), FiscalMode::DevSandbox, false).expect("state");
    let app = build_router(state);
    let owner_c = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let owner_h = [("cookie", owner_c.as_str())];

    // 1. Overview shows 2027 statutory flip cleanly when queried for 2027-01-05
    let (st_ov, body_ov, _) = send_req(&app, Method::GET, "/api/v3/compliance/2027?as_of=2027-01-05", &owner_h, None).await;
    assert_eq!(st_ov, StatusCode::OK, "{body_ov}");
    let ov = parse_j(&body_ov);
    assert_eq!(ov["overview"]["active_mindestlohn_minor"], 1460);
    assert_eq!(ov["overview"]["active_minijob_cap_minor"], 63_300);
    assert_eq!(ov["overview"]["active_gastro_food_vat_bps"], 700);
    assert_eq!(ov["overview"]["beg4_buchungsbelege_years"], 8);

    // 2. Save legal profile & verify public legal endpoint
    let (st_lp, body_lp, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/compliance/legal-profile",
        &owner_h,
        Some(json!({
            "impressum_url": "https://lindenhof.example.de/impressum",
            "datenschutz_url": "https://lindenhof.example.de/datenschutz",
            "bfsg_statement_url": "https://lindenhof.example.de/barrierefreiheit",
            "legal_entity_line": "Lindenhof Gastronomie GmbH · Berlin",
            "prior_year_turnover_minor": 90_000_000,
            "kleinunternehmer_active": false
        })),
    )
    .await;
    assert_eq!(st_lp, StatusCode::OK, "{body_lp}");

    let (st_pub_l, body_pub_l, _) = send_req(&app, Method::GET, "/api/v3/public/legal", &[], None).await;
    assert_eq!(st_pub_l, StatusCode::OK);
    let pub_l = parse_j(&body_pub_l);
    assert_eq!(pub_l["impressum_url"], "https://lindenhof.example.de/impressum");
    assert_eq!(pub_l["withdrawal_url"], "/widerruf?company_id=1");

    // 3. Mandatory 2-step electronic Widerrufsbutton rejects confirmed=false, accepts confirmed=true + queues receipt
    let (st_w_bad, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/withdrawal",
        &[],
        Some(json!({
            "order_ref": "DIR-999",
            "contract_kind": "online_order",
            "consumer_name": "Erika Mustermann",
            "consumer_email": "erika@example.de",
            "confirmed": false
        })),
    )
    .await;
    assert_eq!(st_w_bad, StatusCode::BAD_REQUEST);

    let (st_w_ok, body_w_ok, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/withdrawal",
        &[],
        Some(json!({
            "order_ref": "DIR-999",
            "contract_kind": "gutschein",
            "consumer_name": "Erika Mustermann",
            "consumer_email": "erika@example.de",
            "confirmed": true
        })),
    )
    .await;
    assert_eq!(st_w_ok, StatusCode::OK, "{body_w_ok}");
    assert_eq!(parse_j(&body_w_ok)["durable_receipt_queued"], true);

    // 4. § 146a Abs. 4 AO Kassenmeldung JSON + ELSTER XML + tenant-checked mark-reported
    let (st_km_xml, body_km_xml, _) = send_req(&app, Method::GET, "/api/v3/pos/kassenmeldung?format=xml", &owner_h, None).await;
    assert_eq!(st_km_xml, StatusCode::OK);
    assert!(body_km_xml.contains("<Kassenmeldung146a methode=\"Bruttomethode\"") && body_km_xml.contains("<NutzdatenHeader"));
    let (st_reg, body_reg, _) = send_req(
        &app, Method::POST, "/api/v3/pos/registers", &owner_h,
        Some(json!({ "register_code": "KASSE-2027-01", "venue_name": "Lindenhof Gartenhaus", "adapter_kind": "dev_sandbox", "client_id": "client-2027-01" })),
    ).await;
    assert_eq!(st_reg, StatusCode::OK, "{body_reg}");
    let reg_id = parse_j(&body_reg)["register"]["id"].as_u64().expect("reg_id");
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/pos/kassenmeldung/mark-reported", &owner_h, Some(json!({ "register_id": 9999, "venue_name": "Lindenhof Gartenhaus", "elster_transfer_ticket": "ELSTER-BAD" }))).await.0,
        StatusCode::NOT_FOUND,
        "mark-reported must reject unknown/foreign fiscal register_id"
    );
    let (st_km_mark, body_km_mark, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/pos/kassenmeldung/mark-reported",
        &owner_h,
        Some(json!({
            "register_id": reg_id,
            "venue_name": "Lindenhof Gartenhaus",
            "elster_transfer_ticket": "ELSTER-2027-XYZ"
        })),
    )
    .await;
    assert_eq!(st_km_mark, StatusCode::OK, "{body_km_mark}");

    // 5. Inbound E-Invoice parse API (base64 ZUGFeRD PDF)
    let sample_pdf = render_din5008_zugferd_pdfa3(
        &DeInvoiceExtended::from_base(DeInvoiceSpec {
            invoice_number: "IN-2027-42".to_owned(),
            issue_date: "2027-01-14".to_owned(),
            seller_name: "Frischemarkt Berlin GmbH".to_owned(),
            seller_vat_id: "DE111222333".to_owned(),
            buyer_name: "Lindenhof GmbH".to_owned(),
            buyer_vat_id: "DE123456789".to_owned(),
            buyer_reference: "KITCHEN-01".to_owned(),
            lines: vec![InvoiceLine { description: "Gemüse".to_owned(), net_minor: 10_000, rate_bps: 700 }],
        }),
        QuoteDisplayMode::Itemized,
    );
    let b64 = base64::engine::general_purpose::STANDARD.encode(&sample_pdf);
    let (st_einv, body_einv, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/einvoice/parse",
        &owner_h,
        Some(json!({ "content_base64": b64 })),
    )
    .await;
    assert_eq!(st_einv, StatusCode::OK, "{body_einv}");
    let einv_j = parse_j(&body_einv);
    assert_eq!(einv_j["einvoice"]["invoice_number"], "IN-2027-42");
    assert_eq!(einv_j["einvoice"]["gross_total_minor"], 10_700);

    // 6. VerpackDG / EU PPWR packaging_mode on Direct Order (`/api/v3/public/order/place`)
    let (st_ord, body_ord, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/public/order/place",
        &[],
        Some(json!({
            "venue_name": "",
            "fulfillment": "pickup",
            "customer_name": "Max Mustermann",
            "packaging_mode": "reusable_pfand",
            "items": [{ "menu_item_id": first_menu_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(st_ord, StatusCode::OK, "{body_ord}");
    let ord_j = parse_j(&body_ord);
    assert_eq!(ord_j["order"]["packaging_mode"], "reusable_pfand");
    assert_eq!(ord_j["order"]["deposit_pfand_minor"], 200);

    // 7. § 201 StGB recording consent gate in meeting-crm (enable module first)
    let _ = send_req(&app, Method::POST, "/api/v3/modules/meeting-crm/toggle", &owner_h, Some(json!({ "enabled": true }))).await;
    let (st_meet_bad, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ingest",
        &owner_h,
        Some(json!({
            "title": "Unconsented Call",
            "external_source": "zoom",
            "has_audio_recording": true,
            "recording_consent_confirmed": false,
            "transcript": "Owner: Hello"
        })),
    )
    .await;
    assert_eq!(st_meet_bad, StatusCode::BAD_REQUEST);

    let (st_meet_ok, body_meet_ok, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/meetings/ingest",
        &owner_h,
        Some(json!({
            "title": "Consented Call",
            "external_source": "zoom",
            "has_audio_recording": true,
            "recording_consent_confirmed": true,
            "transcript": "Owner: Hello Anna"
        })),
    )
    .await;
    assert_eq!(st_meet_ok, StatusCode::OK, "{body_meet_ok}");
    assert_eq!(parse_j(&body_meet_ok)["outcome"]["detail"]["recording_consent_confirmed"], true);

    // 8. EU AI Act Art. 50 transparency notice in public support widget HTML (gated by support-desk module!)
    let widget_pk = {
        let db = StateraDb::open(&ws.db_path).expect("db");
        db.get_support_widget_config(1)
            .expect("widget cfg")
            .expect("seeded widget")
            .public_key
    };
    assert_eq!(
        send_req(&app, Method::GET, &format!("/widget/{widget_pk}"), &[], None).await.0,
        StatusCode::FORBIDDEN,
        "public support widget must fail closed (403) when support-desk module is disabled"
    );
    let _ = send_req(&app, Method::POST, "/api/v3/modules/support-desk/toggle", &owner_h, Some(json!({ "enabled": true }))).await;
    let (st_w, body_w, _) = send_req(&app, Method::GET, &format!("/widget/{widget_pk}"), &[], None).await;
    assert_eq!(st_w, StatusCode::OK);
    assert!(body_w.contains("EU AI Act Art. 50"), "widget must carry EU AI Act Art. 50 disclosure");
}

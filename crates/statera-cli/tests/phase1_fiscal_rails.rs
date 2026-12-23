//! Phase 1 Exit Gates 1 & 2:
//! - Multi-TSE live mock adapters (`Fiskaly Cloud v2` + `Swissbit USB Local`) in strict `DeProd`,
//!   refusal of `dev_sandbox` in `DeProd`, `DSFinV-K 2.3/3.0` ZIP, & `§ 146b AO` `Kassennachschau` Pack.
//! - Multi-Rail live mock banking (`FinTS 3.0`, `EBICS 3.0`, `PSD2 Open Banking`, `SWIFT MT940`),
//!   `CAMT.053` `PDNG` strict filtering, idempotent replay, `Organschaft` `UStVA`, `GoBD Z3 ZIP`,
//!   `ZUGFeRD 2.3 PDF/A-3b`, `XRechnung 3.0.2`, & HMAC-signed Ring-3 `ERiC` sidecar validation.

mod common;

use std::io::{Cursor, Write as _};

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::routing::{get, post, put};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde_json::{Value, json};
use statera_core::banking::Role;
use statera_core::security::ConsolidationMode;
use statera_pqc::compute_hmac_sha256_hex;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;
use tokio::net::TcpListener;
use zip::ZipArchive;

use statera_cli::web::{AppState, build_router};

use common::{TempWorkspace, passkey_login_cookie, send_raw_req_with_cookies, send_req};

const SAMPLE_CAMT053_NAMESPACED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<camt:Document xmlns:camt="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08">
  <camt:BkToCstmrStmt><camt:Stmt>
    <camt:Ntry>
      <camt:Amt Ccy="EUR">1250.00</camt:Amt>
      <camt:CdtDbtInd>CRDT</camt:CdtDbtInd>
      <camt:Sts><camt:Cd>BOOK</camt:Cd></camt:Sts>
      <camt:BookgDt><camt:Dt>2026-12-09</camt:Dt></camt:BookgDt>
      <camt:AcctSvcrRef>FINTS-BOOK-01</camt:AcctSvcrRef>
      <camt:NtryDtls><camt:TxDtls><camt:RmtInf><camt:Ustrd>RE-2026-100</camt:Ustrd></camt:RmtInf></camt:TxDtls></camt:NtryDtls>
    </camt:Ntry>
    <camt:Ntry>
      <camt:Amt Ccy="EUR">777.00</camt:Amt>
      <camt:CdtDbtInd>CRDT</camt:CdtDbtInd>
      <camt:Sts><camt:Cd>PDNG</camt:Cd></camt:Sts>
      <camt:AcctSvcrRef>FINTS-PDNG-SKIP</camt:AcctSvcrRef>
    </camt:Ntry>
  </camt:Stmt></camt:BkToCstmrStmt>
</camt:Document>"#;

async fn spawn_mock_adapters_server(eric_secret: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mocks");
    let addr = listener.local_addr().expect("mock addr");

    let app = Router::new()
        // Fiskaly Sign DE v2 mock
        .route(
            "/fiskaly/api/v2/auth",
            post(|| async { Json(json!({ "access_token": "tok_fiskaly_sandbox" })) }),
        )
        .route(
            "/fiskaly/api/v2/tss/{tss}/tx/{tx}",
            put(|| async {
                Json(json!({
                    "number": 101,
                    "tss_serial_number": "FISKALY-TSS-BSI-01",
                    "time_start": "2026-12-09T11:00:00Z",
                    "time_end": "2026-12-09T11:00:02Z",
                    "signature": { "counter": 501, "value": "MEUCIQDFiskalyBSISigBase64==" }
                }))
            }),
        )
        // Swissbit local USB worm-bridge mock
        .route(
            "/swissbit/worm/transaction/start",
            post(|| async { Json(json!({ "tx_number": 202 })) }),
        )
        .route(
            "/swissbit/worm/transaction/finish",
            post(|| async {
                Json(json!({
                    "serial_number": "SWISSBIT-USB-BSI-02",
                    "signature_counter": 602,
                    "signature_b64": "MEQCISwissbitUsbSigBase64=="
                }))
            }),
        )
        // FinTS 3.0 mock returning Base64 HICAZ with namespaced CAMT.053 (1 BOOK + 1 PDNG)
        .route(
            "/fints",
            post(|| async {
                let raw = format!(
                    "HNHBK:1:3+000000000900+300+DLG-42+2'\
                     HIRMG:2:2+0010::OK'\
                     HICAZ:3:1:3+@{}@{SAMPLE_CAMT053_NAMESPACED}'\
                     HNHBS:4:1+2'",
                    SAMPLE_CAMT053_NAMESPACED.len()
                );
                STANDARD.encode(raw.as_bytes())
            }),
        )
        // EBICS 3.0 mock returning zlib+Base64 OrderData CAMT.053
        .route(
            "/ebics",
            post(|| async {
                let camt = SAMPLE_CAMT053_NAMESPACED.replace("FINTS-BOOK-01", "EBICS-BOOK-01");
                let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
                let _ = enc.write_all(camt.as_bytes());
                let z = enc.finish().expect("zlib");
                let b64 = STANDARD.encode(z);
                format!(
                    "<?xml version=\"1.0\"?><ebicsResponse xmlns=\"urn:org:ebics:H005\">\
                     <header><static><TransactionID>TX-EBICS-9</TransactionID></static>\
                     <mutable><ReturnCode>000000</ReturnCode></mutable></header>\
                     <body><DataTransfer><OrderData>{b64}</OrderData></DataTransfer>\
                     <ReturnCode>000000</ReturnCode></body></ebicsResponse>"
                )
            }),
        )
        // PSD2 Open Banking AIS mock
        .route(
            "/psd2/transactions",
            get(|| async {
                Json(json!({
                    "transactions": {
                        "booked": [{
                            "transactionId": "PSD2-BOOK-01",
                            "bookingDate": "2026-12-09",
                            "transactionAmount": { "amount": "450.00", "currency": "EUR" },
                            "remittanceInformationUnstructured": "PSD2 Bankett Anzahlung"
                        }]
                    }
                }))
            }),
        )
        // Ring-3 ERiC companion sidecar mock verifying HMAC signature + Testmerker 700000004
        .route(
            "/eric/validate",
            post(move |headers: HeaderMap, body: Bytes| {
                let sec = eric_secret.clone();
                async move {
                    let sig = headers
                        .get("x-statera-signature")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    let expected = compute_hmac_sha256_hex(sec.as_bytes(), &body);
                    if sig != expected {
                        return (StatusCode::UNAUTHORIZED, Json(json!({ "ok": false, "err": "bad hmac" })));
                    }
                    let v: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let xml = v["xml_payload"].as_str().unwrap_or("");
                    let has_test = xml.contains("<Testmerker>700000004</Testmerker>");
                    (
                        StatusCode::OK,
                        Json(json!({ "eric_rc": 0, "valid": true, "test_case_700000004": has_test })),
                    )
                }
            }),
        );

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn phase1_gate1_and_gate2_multi_tse_multi_rail_banking_and_fiscal_standards() {
    let ws = TempWorkspace::new("p1-gate2");
    let secret = "whsec_eric_phase1";
    let mock_base = spawn_mock_adapters_server(secret.to_owned()).await;

    let sub_id = {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed");
        let sub = db
            .upsert_company_entity(
                "Tochter Event GmbH",
                "GmbH",
                "DE222333444",
                "DE40370400440532013009",
                "Berlin",
                ConsolidationMode::ControlledFull,
                10_000,
            )
            .expect("sub company");
        db.upsert_auth_user("owner@demo.local", "Owner", Role::Owner, Some("OwnerPass!2026"), &[1, sub.id])
            .expect("owner");
        sub.id
    };

    // Strict German DeProd mode!
    let mut state = AppState::open(ws.db_path.clone(), secret.to_owned(), FiscalMode::DeProd, false).expect("state");
    state.eric_sidecar_url = Some(std::sync::Arc::new(mock_base.clone()));
    state.mock_bank_loopback_port = reqwest::Url::parse(&mock_base).ok().and_then(|u| u.port());
    let app = build_router(state.clone());
    let cookie = passkey_login_cookie(&app, &ws.db_path, "owner@demo.local", Some(1)).await;

    // 1. Multi-TSE: Fiskaly Cloud v2 + Swissbit USB Local pass in DeProd; dev_sandbox REFUSED (403) at registration!
    let mut reg_ids = Vec::new();
    for reg in [
        json!({
            "register_code": "KASSE-MAIN-01", "venue_name": "Haupthaus",
            "adapter_kind": "fiskaly_cloud_v2", "tss_id": "tss-uuid-01",
            "client_id": "client-kasse-01", "endpoint": format!("{mock_base}/fiskaly"),
            "config_json": r#"{"api_key":"k","api_secret":"s","bsi_cert_id":"BSI-K-TR-0403-2021"}"#
        }),
        json!({
            "register_code": "KASSE-BAR-02", "venue_name": "Sonnenterrasse",
            "adapter_kind": "swissbit_usb_local", "tss_id": "usb-tse-02",
            "client_id": "client-kasse-02", "endpoint": format!("{mock_base}/swissbit"),
            "config_json": r#"{"bsi_cert_id":"BSI-K-TR-0374-2020"}"#
        }),
    ] {
        let (s, b, _) = send_req(&app, Method::POST, "/api/v3/pos/registers", &[("cookie", &cookie)], Some(reg)).await;
        assert_eq!(s, StatusCode::OK, "register: {b}");
        let v: Value = serde_json::from_str(&b).expect("reg json");
        reg_ids.push(v["register"]["id"].as_u64().expect("reg id"));
    }
    let (s_dev_reg, _, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/pos/registers",
        &[("cookie", &cookie)],
        Some(json!({
            "register_code": "KASSE-DEV-03", "venue_name": "Test",
            "adapter_kind": "dev_sandbox", "client_id": "client-kasse-03"
        })),
    )
    .await;
    assert_eq!(s_dev_reg, StatusCode::FORBIDDEN, "dev_sandbox registration must be forbidden in DeProd");

    let sign_body = json!({
        "process_type": "Kassenbeleg-V1", "process_data": "Beleg^Bar^50.00",
        "gross_minor": 5000, "vat19_minor": 3000, "vat7_minor": 2000, "payment_type": "CASH"
    });
    let (s_fisk, b_fisk, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/pos/registers/{}/sign", reg_ids[0]),
        &[("cookie", &cookie)],
        Some(sign_body.clone()),
    )
    .await;
    assert_eq!(s_fisk, StatusCode::OK, "fiskaly sign: {b_fisk}");
    assert_eq!(serde_json::from_str::<Value>(&b_fisk).expect("j")["result"]["stamp"]["certified_bsi"], true);

    let (s_sw, b_sw, _) = send_req(
        &app,
        Method::POST,
        &format!("/api/v3/pos/registers/{}/sign", reg_ids[1]),
        &[("cookie", &cookie)],
        Some(sign_body.clone()),
    )
    .await;
    assert_eq!(s_sw, StatusCode::OK, "swissbit sign: {b_sw}");
    assert_eq!(serde_json::from_str::<Value>(&b_sw).expect("j")["result"]["stamp"]["certified_bsi"], true);

    // Download DSFinV-K ZIP & 1-Click § 146b AO Kassennachschau Pack
    let (s_dsf, dsf_zip, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/v3/pos/dsfinvk.zip", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_dsf, StatusCode::OK);
    let mut z_dsf = ZipArchive::new(Cursor::new(dsf_zip)).expect("dsfinvk zip");
    for f in ["gdpdu-01-08-2002.dtd", "index.xml", "cashregister.csv", "tse.csv", "transactions.csv", "transactions_tse.csv", "transactions_vat.csv", "datapayment.csv", "lines.csv"] {
        assert!(z_dsf.by_name(f).is_ok(), "missing {f} in DSFinV-K ZIP");
    }

    // Fail-closed in DeProd when Steuernummer OR registered 5-digit ELSTER HerstellerID is unset;
    // succeeds once both Steuernummer and a non-test HerstellerID are configured.
    let (s_kn_missing, _, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/v3/pos/kassennachschau.zip", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_kn_missing, StatusCode::UNPROCESSABLE_ENTITY, "DeProd kassennachschau.zip must fail closed without Steuernummer");
    let (s_kn_no_hid, _, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/v3/pos/kassennachschau.zip?steuernummer=11%2F210%2F81508", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_kn_no_hid, StatusCode::CONFLICT, "DeProd kassennachschau.zip must fail closed without non-test ELSTER HerstellerID");
    let mut state_hid = state.clone();
    state_hid.elster_hersteller_id = Some(std::sync::Arc::new("54321".to_owned()));
    let app_hid = build_router(state_hid);
    let (s_kn_short, _, _) = send_raw_req_with_cookies(&app_hid, Method::GET, "/api/v3/pos/kassennachschau.zip?steuernummer=11%2F210%2F81508", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_kn_short, StatusCode::CONFLICT, "DeProd kassennachschau.zip must reject non-13-digit Bundesschema Steuernummer");
    let (s_kn, kn_zip, _) = send_raw_req_with_cookies(&app_hid, Method::GET, "/api/v3/pos/kassennachschau.zip?steuernummer=1121081508150", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_kn, StatusCode::OK);
    let mut z_kn = ZipArchive::new(Cursor::new(kn_zip)).expect("kassennachschau zip");
    assert!(z_kn.by_name("dsfinvk-export.zip").is_ok());
    assert!(z_kn.by_name("kassennachschau-manifest.md").is_ok());
    let mut km_xml = String::new();
    std::io::Read::read_to_string(&mut z_kn.by_name("elster-kassenmeldung-KASSE_MAIN_01.xml").expect("kasse xml"), &mut km_xml).expect("read xml");
    assert!(km_xml.contains("<HerstellerID>54321</HerstellerID>") && !km_xml.contains("74931"), "DeProd Kassenmeldung must emit configured HerstellerID: {km_xml}");

    // 2. Multi-Rail Banking (FinTS 3.0 + EBICS 3.0 + PSD2 + MT940) + strict PublicHttps SSRF rejection
    for bad_ep in ["http://127.0.0.1:9/fints", "http://100.64.0.1/fints", "https://169.254.169.254/latest"] {
        let (sb, _, _) = send_req(
            &app, Method::POST, "/api/v3/banking/rails", &[("cookie", &cookie)],
            Some(json!({ "account_label": "Blocked", "iban": "DE62370400440532013001", "bic": "BELADEBEXXX", "rail_kind": "fints_3_hbci", "endpoint": bad_ep })),
        ).await;
        assert_eq!(sb, StatusCode::BAD_REQUEST, "must reject private/non-HTTPS bank endpoint {bad_ep}");
    }
    // Direct FinTS 3.0 & EBICS 3.0 MUST fail closed in DeProd at creation (requiring AqBanking/Hibiscus bridge or PSD2/CAMT.053)
    for blocked_rail in [
        json!({ "account_label": "Sparkasse FinTS", "iban": "DE62370400440532013001", "bic": "BELADEBEXXX", "rail_kind": "fints_3_hbci", "endpoint": format!("{mock_base}/fints"), "bank_code": "10050000", "user_id": "u1" }),
        json!({ "account_label": "Commerzbank EBICS", "iban": "DE35370400440532013002", "bic": "COBADEFFXXX", "rail_kind": "ebics_3", "endpoint": format!("{mock_base}/ebics"), "bank_code": "HOSTDE", "customer_id": "P1", "user_id": "U1" }),
    ] {
        let (s, b, _) = send_req(&app, Method::POST, "/api/v3/banking/rails", &[("cookie", &cookie)], Some(blocked_rail)).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "direct FinTS/EBICS rail must fail closed in DeProd: {b}");
        assert!(b.contains("aqbanking_bridge"), "expected bridge guidance: {b}");
    }
    // PSD2 OpenBanking works live in DeProd and deduplicates on replay
    let (s_p_mk, b_p_mk, _) = send_req(
        &app, Method::POST, "/api/v3/banking/rails", &[("cookie", &cookie)],
        Some(json!({ "account_label": "PSD2 OpenBanking", "iban": "DE08370400440532013003", "bic": "N26BDEFFXXX", "rail_kind": "psd2_open_banking", "endpoint": format!("{mock_base}/psd2/transactions") })),
    ).await;
    assert_eq!(s_p_mk, StatusCode::OK, "psd2 rail: {b_p_mk}");
    let psd2_rid = serde_json::from_str::<Value>(&b_p_mk).expect("j")["rail"]["id"].as_u64().expect("psd2 rid");
    let (s_psd2, b_psd2, _) = send_req(&app, Method::POST, &format!("/api/v3/banking/rails/{psd2_rid}/sync"), &[("cookie", &cookie)], Some(json!({}))).await;
    assert_eq!(s_psd2, StatusCode::OK, "sync PSD2 rail: {b_psd2}");
    assert_eq!(serde_json::from_str::<Value>(&b_psd2).expect("sync json")["report"]["imported"], 1);
    let (_, b_rep, _) = send_req(&app, Method::POST, &format!("/api/v3/banking/rails/{psd2_rid}/sync"), &[("cookie", &cookie)], Some(json!({}))).await;
    assert_eq!(serde_json::from_str::<Value>(&b_rep).expect("j")["report"]["duplicates"], 1);

    // Separate DevSandbox DB exercises FinTS 3.0 & EBICS 3.0 wire parsers (strictly 1 BOOK entry; PDNG skipped)
    let ws_sb = TempWorkspace::new("p1-gate2-sb");
    {
        let mut sdb = StateraDb::open(&ws_sb.db_path).expect("open sb db");
        sdb.seed_hospitality_demo(&ws_sb.vault_dir).expect("seed sb");
        sdb.upsert_auth_user("owner@demo.local", "Owner", Role::Owner, Some("OwnerPass!2026"), &[1]).expect("owner sb");
    }
    let mut sb_state = AppState::open(ws_sb.db_path.clone(), secret.to_owned(), FiscalMode::DevSandbox, false).expect("sb state");
    sb_state.mock_bank_loopback_port = state.mock_bank_loopback_port;
    let sb_app = build_router(sb_state);
    let sb_cookie = passkey_login_cookie(&sb_app, &ws_sb.db_path, "owner@demo.local", Some(1)).await;
    for rail in [
        json!({ "account_label": "Sparkasse FinTS", "iban": "DE62370400440532013001", "bic": "BELADEBEXXX", "rail_kind": "fints_3_hbci", "endpoint": format!("{mock_base}/fints"), "bank_code": "10050000", "user_id": "u1" }),
        json!({ "account_label": "Commerzbank EBICS", "iban": "DE35370400440532013002", "bic": "COBADEFFXXX", "rail_kind": "ebics_3", "endpoint": format!("{mock_base}/ebics"), "bank_code": "HOSTDE", "customer_id": "P1", "user_id": "U1" }),
    ] {
        let (sr, br, _) = send_req(&sb_app, Method::POST, "/api/v3/banking/rails", &[("cookie", &sb_cookie)], Some(rail)).await;
        assert_eq!(sr, StatusCode::OK, "sb rail: {br}");
        let rid = serde_json::from_str::<Value>(&br).expect("j")["rail"]["id"].as_u64().expect("rid");
        let (s, b, _) = send_req(&sb_app, Method::POST, &format!("/api/v3/banking/rails/{rid}/sync"), &[("cookie", &sb_cookie)], Some(json!({}))).await;
        assert_eq!(s, StatusCode::OK, "sandbox sync rail {rid}: {b}");
        assert_eq!(serde_json::from_str::<Value>(&b).expect("sync json")["report"]["imported"], 1);
    }

    // Direct SWIFT MT940 import
    let (s_mt, b_mt, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/banking/import-mt940",
        &[("cookie", &cookie)],
        Some(json!({
            "bank_account": "DE78370400440532013004",
            "mt940_text": ":20:MT1\r\n:61:2612091209C300,00NTRFNONREF//MT940-TX-1\r\n:86:Kundenzahlung\r\n:62F:C261209EUR300,00\r\n"
        })),
    )
    .await;
    assert_eq!(s_mt, StatusCode::OK, "mt940: {b_mt}");
    assert_eq!(serde_json::from_str::<Value>(&b_mt).expect("j")["report"]["imported"], 1);

    // 3. Wave 1.3a Fiscal Standards + Organschaft + GoBD Z3 ZIP + ZUGFeRD 2.3 PDF/A-3b + Ring-3 ERiC
    let (s_tg, _, _) = send_req(&app, Method::POST, &format!("/api/v3/companies/{sub_id}/tax-group"), &[("cookie", &cookie)], Some(json!({ "organtraeger_id": 1 }))).await;
    assert_eq!(s_tg, StatusCode::OK);

    let (s_ust, ust_xml_bytes, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/v3/export/elster/ustva.xml?organschaft=true&test=true&steuernummer=11/210/81508", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_ust, StatusCode::OK);
    let ust_xml = String::from_utf8(ust_xml_bytes).expect("utf8");
    assert!(ust_xml.contains("<Testmerker>700000004</Testmerker>"));

    // Ring-3 ERiC companion validation over HMAC-signed JSON (server-configured URL only; caller URL ignored)
    let (s_eric, b_eric, _) = send_req(
        &app,
        Method::POST,
        "/api/v3/elster/eric/validate",
        &[("cookie", &cookie)],
        Some(json!({ "datenart": "UStVA", "xml_payload": ust_xml, "test_mode": true })),
    )
    .await;
    assert_eq!(s_eric, StatusCode::OK, "eric: {b_eric}");
    let eric_v: Value = serde_json::from_str(&b_eric).expect("eric json");
    assert_eq!(eric_v["eric"]["valid"], true);
    assert_eq!(eric_v["eric"]["test_case_700000004"], true);

    // GoBD Z3 ZIP + ZUGFeRD 2.3 PDF/A-3b + XRechnung 3.0.2
    let (s_gobd, gobd_zip, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/v3/export/gobd-z3.zip", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_gobd, StatusCode::OK);
    let mut z_gobd = ZipArchive::new(Cursor::new(gobd_zip)).expect("gobd zip");
    assert!(z_gobd.by_name("gdpdu-01-08-2002.dtd").is_ok());
    assert!(z_gobd.by_name("index.xml").is_ok());
    assert!(z_gobd.by_name("Verfahrensdokumentation.md").is_ok());

    let (s_zf, zf_pdf, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/v3/orders/1/zugferd.pdf?mode=grouped", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_zf, StatusCode::OK);
    assert!(zf_pdf.starts_with(b"%PDF-1.7"));
    assert!(String::from_utf8_lossy(&zf_pdf).contains("factur-x.xml"));

    let (s_xr, xr_xml, _) = send_raw_req_with_cookies(&app, Method::GET, "/api/v2/orders/1/xrechnung.xml", &[("cookie", &cookie)], vec![]).await;
    assert_eq!(s_xr, StatusCode::OK);
    assert!(String::from_utf8_lossy(&xr_xml).contains("xrechnung_3.0"));

    // Final balanced ledger & ML-DSA-65 chain integrity proof
    let verify = state.pool.read(StateraDb::verify_all).expect("verify");
    assert!(verify.ok, "verify failed: {:?}", verify.issues);
    assert_eq!(verify.total_debit_minor, verify.total_credit_minor);
}

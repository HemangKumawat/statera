//! German Tax Filing & Autopilot HTTP API (`de-elster`):
//! - Live Tax Cockpit (`GET /api/v3/tax/cockpit`): Tax Reserve, Safe-to-Spend Cash, `UStVA` Kennzahlen with Move Provenance, BWA Form 01, `SuSa`, EÜR, HGB Bilanz, Deadlines, Filings
//! - Statutory Deduction Checker (`POST /api/v3/tax/deduction-check`): Bewirtung 70/30, GWG €800, Geschenke €50 Freigrenze, § 13b Reverse Charge, Home-Office, Verpflegung
//! - Exports: `Anlage EÜR` XML, `E-Bilanz` XBRL (`de-gaap-ci`), `SuSa` CSV, `Fristenwächter` `.ics`
//! - 2-Step Lean-Proved ELSTER Filing Gate (`POST /api/v3/tax/filings/prepare` -> `POST /api/v3/tax/filings/{id}/submit` with `confirm: true`)

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::german_tax::{
    DeductionCheckInput, evaluate_de_deduction_with_rulepack, generate_de_tax_deadlines,
    render_tax_deadlines_ics,
};
use statera_store::german::tax_suite::render_susa_csv;

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::v3_api::tax_audit_api::signed_export_response;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct TaxCockpitQuery {
    #[serde(default = "default_hebesatz")]
    pub hebesatz: u64,
    #[serde(default)]
    pub dauerfrist: bool,
    #[serde(default)]
    pub year: Option<u32>,
}
const fn default_hebesatz() -> u64 {
    410 // Berlin default (configurable per municipality)
}

pub async fn api_v3_tax_cockpit(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<TaxCockpitQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company-wide tax cockpit") { return resp; }
    let cid = session.active_company_id;
    let hebesatz = q.hebesatz.clamp(200, 900);
    let fy = q.year.filter(|&y| (2000..=2100).contains(&y));
    match st
        .pool
        .read(|db| db.compute_tax_cockpit_for_year(cid, hebesatz, q.dauerfrist, fy))
    {
        Ok(mut cockpit) => {
            if session.role == Role::AiAgent {
                for f in &mut cockpit.filings { "[redacted]".clone_into(&mut f.prepared_by); }
            }
            (StatusCode::OK, Json(json!({ "ok": true, "cockpit": cockpit }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_deduction_check(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<DeductionCheckInput>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company-wide tax cockpit") { return resp; }
    let (rp, _) = match st.pool.read(|db| db.active_statutory_rulepack(session.active_company_id)) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    let result = evaluate_de_deduction_with_rulepack(&rp, &b);
    (StatusCode::OK, Json(json!({ "ok": true, "result": result }))).into_response()
}

pub async fn api_v3_tax_export_euer_xml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<TaxCockpitQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Some(y) = q.year && !(1990..=2100).contains(&y) {
        return json_err(StatusCode::BAD_REQUEST, "year must be between 1990 and 2100");
    }
    let year = q.year.unwrap_or_else(|| u32::try_from(statera_store::slice9::berlin_today_ymd().0).unwrap_or(2026));
    let heb = q.hebesatz.clamp(200, 900);
    let df = q.dauerfrist;
    let is_test = st.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox;
    let h_ovr = st.elster_hersteller_id.as_deref().map(String::as_str);
    match st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        let snap = db.compute_tax_cockpit_for_year(cid, heb, df, Some(year))?;
        statera_store::german::tax_exports::render_elster_euer_xml_checked_full(&snap, year, &comp.steuernummer, is_test, h_ovr)
    }) {
        Ok(xml) => signed_export_response(&st, "application/xml; charset=utf-8", "attachment; filename=\"statera-anlage-euer.xml\"", xml),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_export_ebilanz_xbrl(State(st): State<AppState>, AuthCtx(session): AuthCtx, Query(q): Query<TaxCockpitQuery>) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) { return resp; }
    let cid = session.active_company_id;
    if let Some(y) = q.year && !(1990..=2100).contains(&y) { return json_err(StatusCode::BAD_REQUEST, "year must be between 1990 and 2100"); }
    let year = q.year.unwrap_or_else(|| u32::try_from(statera_store::slice9::berlin_today_ymd().0).unwrap_or(2026));
    let is_test = st.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox;
    match st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        if !is_test { let _ = statera_store::german::datev_gobd_elster::validate_elster_steuernummer(&comp.steuernummer, false)?; }
        let snap = db.compute_tax_cockpit_for_year(cid, q.hebesatz.clamp(200, 900), q.dauerfrist, Some(year))?;
        Ok(statera_store::german::tax_exports::render_hgb_ebilanz_xbrl_with_stnr(&snap, year, &comp.steuernummer))
    }) {
        Ok(xml) => signed_export_response(&st, "application/xml; charset=utf-8", "attachment; filename=\"statera-ebilanz-xbrl.xml\"", xml),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_export_susa_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<TaxCockpitQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Some(y) = q.year && !(1990..=2100).contains(&y) {
        return json_err(StatusCode::BAD_REQUEST, "year must be between 1990 and 2100");
    }
    let heb = q.hebesatz.clamp(200, 900);
    let df = q.dauerfrist;
    let fy = q.year;
    match st.pool.read(|db| db.compute_tax_cockpit_for_year(cid, heb, df, fy)) {
        Ok(snap) => signed_export_response(
            &st,
            "text/csv; charset=utf-8",
            "attachment; filename=\"statera-susa.csv\"",
            render_susa_csv(&snap.susa_rows),
        ),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_deadlines_ics(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<TaxCockpitQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company-wide tax cockpit") { return resp; }
    let cid = session.active_company_id;
    let cname = match st.pool.read(|db| db.company_name(cid)) {
        Ok(name) => name,
        Err(e) => return store_err_response(&e),
    };
    let (by, bm, _) = statera_store::slice9::berlin_today_ymd();
    let items = generate_de_tax_deadlines(
        u32::try_from(by).unwrap_or(2026),
        bm,
        q.dauerfrist,
    );
    let ics = render_tax_deadlines_ics(&cname, &items);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"statera-de-tax-deadlines.ics\""),
        ],
        ics,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct PrepareFilingBody {
    pub filing_kind: String, // "ustva" | "euer" | "ebilanz"
    #[serde(default)]
    pub period_label: String,
    #[serde(default = "default_hebesatz")]
    pub hebesatz: u64,
    #[serde(default)]
    pub steuernummer: String,
    #[serde(default)]
    pub test_mode: Option<bool>,
}

/// Step 1 of Lean-proved 2-step ELSTER gate: generate XML/XBRL from balanced books, verify balance,
/// seal SHA3-256 into `ML-DSA-65`, and pause at `awaiting_confirm` (NEVER auto-submits!).
pub async fn api_v3_tax_prepare_filing(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PrepareFilingBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "ELSTER tax filing preparation") { return resp; }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let (by, cur_month, _) = statera_store::slice9::berlin_today_ymd();
    let cur_year = u32::try_from(by).unwrap_or(2026);
    let kind = b.filing_kind.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "ustva" | "euer" | "ebilanz") {
        return json_err(StatusCode::BAD_REQUEST, "filing_kind must be one of: ustva, euer, ebilanz");
    }
    let raw_label = b.period_label.trim();
    let (period_label, filing_year, ustva_months, elster_zeitraum): (String, u32, Vec<u32>, u32) = if raw_label.is_empty() {
        (format!("{cur_year}-{cur_month:02}"), cur_year, vec![cur_month], cur_month)
    } else if raw_label.len() == 7 && raw_label.as_bytes()[4] == b'-' {
        let Ok(y) = raw_label[..4].parse::<u32>() else {
            return json_err(StatusCode::BAD_REQUEST, "period_label year must be YYYY");
        };
        if !(2000..=2100).contains(&y) {
            return json_err(StatusCode::BAD_REQUEST, "period_label year out of range (2000..=2100)");
        }
        let suffix = &raw_label[5..];
        if suffix.len() == 2 && (suffix.starts_with('Q') || suffix.starts_with('q')) {
            let q = suffix.as_bytes()[1].wrapping_sub(b'0');
            if !(1..=4).contains(&q) {
                return json_err(StatusCode::BAD_REQUEST, "period_label quarter must be Q1..Q4");
            }
            let start_m = u32::from(q - 1) * 3 + 1;
            // Official ELSTER quarterly UStVA <Zeitraum> codes: 41=Q1, 42=Q2, 43=Q3, 44=Q4.
            (format!("{y}-Q{q}"), y, vec![start_m, start_m + 1, start_m + 2], 40 + u32::from(q))
        } else if suffix.bytes().all(|c| c.is_ascii_digit()) {
            let Ok(m) = suffix.parse::<u32>() else {
                return json_err(StatusCode::BAD_REQUEST, "period_label month must be 01..12");
            };
            if !(1..=12).contains(&m) {
                return json_err(StatusCode::BAD_REQUEST, "period_label month must be 01..12");
            }
            (format!("{y}-{m:02}"), y, vec![m], m)
        } else {
            return json_err(StatusCode::BAD_REQUEST, "period_label must be YYYY-MM, YYYY-Q1..Q4, or YYYY");
        }
    } else if raw_label.len() == 4 && raw_label.bytes().all(|c| c.is_ascii_digit()) {
        let Ok(y) = raw_label.parse::<u32>() else {
            return json_err(StatusCode::BAD_REQUEST, "period_label year must be YYYY");
        };
        if !(2000..=2100).contains(&y) {
            return json_err(StatusCode::BAD_REQUEST, "period_label year out of range (2000..=2100)");
        }
        if kind != "euer" && kind != "ebilanz" {
            return json_err(StatusCode::BAD_REQUEST, "UStVA filing requires YYYY-MM or YYYY-Q1..Q4 period_label");
        }
        (format!("{y}"), y, Vec::new(), 12)
    } else {
        return json_err(StatusCode::BAD_REQUEST, "period_label must be YYYY-MM, YYYY-Q1..Q4, or YYYY");
    };
    let is_test = st.fiscal_mode != statera_store::slice9::FiscalMode::DeProd;
    if let Some(req_test) = b.test_mode
        && req_test != is_test
    {
        return json_err(StatusCode::BAD_REQUEST, "ELSTER test_mode is strictly bound to server fiscal_mode");
    }
    let stored_stnr = match st.pool.read(|db| db.get_company(cid).map(|c| c.steuernummer)) {
        Ok(s) => s,
        Err(e) => return store_err_response(&e),
    };
    let stnr = if b.steuernummer.trim().is_empty() {
        stored_stnr.trim().to_owned()
    } else {
        b.steuernummer.trim().to_owned()
    };
    if kind != "euer" && kind != "ebilanz" && stnr.is_empty() {
        return json_err(
            StatusCode::BAD_REQUEST,
            "steuernummer is required to prepare an ELSTER UStVA XML filing (enter it or save under Settings -> Letterhead & Tax IDs)",
        );
    }

    let res = st.pool.write(|db| {
        let ver = db.verify_company(cid)?;
        if !ver.ok {
            return Err(statera_store::db::StoreError::Integrity(
                "Ledger verification failed — fix balance/audit chain before preparing tax filing".to_owned(),
            ));
        }
        let snap = db.compute_tax_cockpit_for_year(cid, b.hebesatz.clamp(200, 900), false, Some(filing_year))?;
        let h_ovr = st.elster_hersteller_id.as_deref().map(String::as_str);
        let (xml, tax_due) = match kind.as_str() {
            "euer" => (statera_store::german::tax_exports::render_elster_euer_xml_checked_full(&snap, filing_year, &stnr, is_test, h_ovr)?, snap.eur.profit_minor),
            "ebilanz" => {
                if !is_test { let _ = statera_store::german::datev_gobd_elster::validate_elster_steuernummer(&stnr, false)?; }
                (statera_store::german::tax_exports::render_hgb_ebilanz_xbrl_with_stnr(&snap, filing_year, &stnr), snap.bilanz.net_income_minor)
            }
            _ => {
                let comp = db.get_company(cid)?;
                let mut agg = statera_store::german::UstvaReturn {
                    period_id: u64::from(filing_year) * 100 + u64::from(elster_zeitraum),
                    kz81_net19_minor: 0, kz86_net7_minor: 0, kz41_eu_b2b_minor: 0, kz43_export_minor: 0,
                    output_vat_minor: 0, kz66_input_vat_minor: 0,
                    kz46_rc_base_minor: 0, kz47_rc_vat_minor: 0, kz84_rc_noneu_base_minor: 0, kz85_rc_noneu_vat_minor: 0,
                    kz67_rc_input_vat_minor: 0, zahllast_minor: 0,
                };
                for m in &ustva_months {
                    // Consolidated Organschaft (§ 2 Abs. 2 Nr. 2 UStG): includes subsidiaries when `cid` is Organträger.
                    let (ids, u) = db.compute_organschaft_ustva(cid, u64::from(filing_year) * 100 + u64::from(*m), true)?;
                    if ids.iter().any(|id| !session.allowed_companies.contains(id)) {
                        return Err(statera_store::db::StoreError::Forbidden(
                            "Organschaft UStVA includes a subsidiary company outside your allowed scope".to_owned(),
                        ));
                    }
                    agg.kz81_net19_minor += u.kz81_net19_minor; agg.kz86_net7_minor += u.kz86_net7_minor;
                    agg.kz41_eu_b2b_minor += u.kz41_eu_b2b_minor; agg.kz43_export_minor += u.kz43_export_minor;
                    agg.output_vat_minor += u.output_vat_minor; agg.kz66_input_vat_minor += u.kz66_input_vat_minor;
                    agg.kz46_rc_base_minor += u.kz46_rc_base_minor; agg.kz47_rc_vat_minor += u.kz47_rc_vat_minor;
                    agg.kz84_rc_noneu_base_minor += u.kz84_rc_noneu_base_minor; agg.kz85_rc_noneu_vat_minor += u.kz85_rc_noneu_vat_minor;
                    agg.kz67_rc_input_vat_minor += u.kz67_rc_input_vat_minor; agg.zahllast_minor += u.zahllast_minor;
                }
                let xml = statera_store::german::render_elster_ustva_xml_checked_opt(&stnr, &comp.name, &agg, is_test, h_ovr)?;
                (xml, i64::try_from(agg.zahllast_minor).unwrap_or(0))
            }
        };
        db.stage_tax_filing(cid, &kind, &period_label, tax_due, &xml, &actor)
    });

    match res {
        Ok(filing) => {
            st.emit_for(cid, "accounting", &format!("Staged {} tax filing #{} ({}) awaiting confirmation", filing.filing_kind, filing.id, filing.period_label));
            (StatusCode::OK, Json(json!({ "ok": true, "filing": filing }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SubmitFilingBody {
    pub confirm: bool,
    #[serde(default)]
    pub transfer_ticket_override: String,
    #[serde(default)]
    pub stepup_token: String,
}

/// Step 2 of Lean-proved 2-step ELSTER gate: requires explicit `confirm: true`, step-up proof, AND verified ledger.
pub async fn api_v3_tax_submit_filing(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>, Json(b): Json<SubmitFilingBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "ELSTER tax filing submission") { return resp; }
    if !b.confirm { return json_err(StatusCode::BAD_REQUEST, "Blocked by ELSTER 2-step safety gate: explicit confirm=true required before submission."); }
    let cid = session.active_company_id;
    let actor = session.user_email.clone();
    let ph = statera_pqc::sha3_256_hex(format!("elster_submit|{cid}|{id}").as_bytes());
    let is_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    let (kind, xml) = match st.pool.write(|db| {
        let ver = db.verify_company(cid)?;
        if !ver.ok {
            return Err(statera_store::db::StoreError::Integrity(format!(
                "ELSTER submission blocked: company #{cid} ledger verification failed ({})", ver.issues.join("; ")
            )));
        }
        if !db.consume_stepup_token_strict(&b.stepup_token, &actor, "elster_submit", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden("Valid step-up verification token required for ELSTER tax filing submission".to_owned()));
        }
        let preview = db.get_tax_filing_by_id(cid, id)?;
        if is_prod && matches!(preview.filing_kind.as_str(), "euer" | "ebilanz") {
            return Err(statera_store::db::StoreError::Conflict(format!(
                "'{}' generates an internal preview summary — export to DATEV/Steuerberater or official ERiC taxonomy mapping rather than direct live ERiC submission",
                preview.filing_kind
            )));
        }
        db.claim_tax_filing_for_submission(cid, id)
    }) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };

    let eric_url = st
        .eric_sidecar_url
        .as_deref()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let (mode, ticket) = if let Some(base_url) = eric_url {
        let transmit_url = format!("{}/eric/transmit", base_url.trim_end_matches('/'));
        let (client, parsed) = match pqc_client_for_url(
            &transmit_url,
            EgressPolicy::LoopbackOnly,
            std::time::Duration::from_secs(30),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, id, "awaiting_confirm")) {
                    eprintln!("[statera][tax] failed to reset filing #{id} claim status: {re}");
                }
                return json_err(StatusCode::BAD_GATEWAY, format!("ERiC sidecar URL rejected: {e}"));
            }
        };
        let payload = json!({
            "protocol": "statera.thread/1",
            "action": "transmit",
            "filing_id": id,
            "datenart": kind,
            "test_mode": st.fiscal_mode != statera_store::slice9::FiscalMode::DeProd,
            "xml_payload": xml,
        });
        let Ok(raw_body) = serde_json::to_vec(&payload) else {
            if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, id, "awaiting_confirm")) {
                eprintln!("[statera][tax] failed to reset filing #{id} claim status: {re}");
            }
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "ERiC payload serialize failed");
        };
        let sig = statera_pqc::compute_hmac_sha256_hex(st.webhook_secret.as_bytes(), &raw_body);
        let resp = match client
            .post(parsed)
            .header("Content-Type", "application/json")
            .header("X-Statera-Signature", sig)
            .body(raw_body)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, id, "submission_uncertain")) {
                    eprintln!("[statera][tax] failed to mark filing #{id} submission_uncertain: {re}");
                }
                return json_err(StatusCode::BAD_GATEWAY, format!("ERiC sidecar returned HTTP {} — filing flagged submission_uncertain for reconciliation", r.status().as_u16()));
            }
            Err(e) => {
                if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, id, "submission_uncertain")) {
                    eprintln!("[statera][tax] failed to mark filing #{id} submission_uncertain: {re}");
                }
                return json_err(StatusCode::BAD_GATEWAY, format!("ERiC sidecar unreachable ({e}) — filing flagged submission_uncertain for reconciliation"));
            }
        };
        let body: serde_json::Value = match crate::egress::read_response_json_capped(resp, 4 * 1024 * 1024, "ERiC response").await {
            Ok(v) => v,
            Err(e) => {
                if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, id, "submission_uncertain")) {
                    eprintln!("[statera][tax] failed to mark filing #{id} submission_uncertain: {re}");
                }
                return json_err(StatusCode::BAD_GATEWAY, format!("ERiC response read/parse failed ({e}) — filing flagged submission_uncertain"));
            }
        };
        let Some(tkt) = body.get("transfer_ticket").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned) else {
            if let Err(re) = st.pool.write(|db| db.set_tax_filing_claim_status(cid, id, "submission_uncertain")) {
                eprintln!("[statera][tax] failed to mark filing #{id} submission_uncertain: {re}");
            }
            return json_err(StatusCode::BAD_GATEWAY, "ERiC sidecar returned 200 without a TransferTicket — filing flagged submission_uncertain");
        };
        ("eric_sidecar", tkt)
    } else if !b.transfer_ticket_override.trim().is_empty() {
        ("mein_elster_ticket_recorded", b.transfer_ticket_override.trim().to_owned())
    } else {
        ("mein_elster_xml_sealed", format!("SEALED-MANUAL-{}-{id}", Utc::now().format("%Y%m%d%H%M%S")))
    };

    match st.pool.write(|db| db.mark_tax_filing_submitted(cid, id, mode, &ticket)) {
        Ok(filing) => {
            st.emit_for(cid, "accounting", &format!("Finalized tax filing #{} ({}) status={} ticket={}", filing.id, filing.filing_kind, filing.status, filing.transfer_ticket));
            (StatusCode::OK, Json(json!({ "ok": true, "filing": filing }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_download_filing_xml(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) { return resp; }
    match st.pool.read(|db| db.get_tax_filing_xml(session.active_company_id, id)) {
        Ok((kind, xml)) => {
            let safe_kind: String = kind.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect();
            let disp = format!("attachment; filename=\"statera-{}-filing-{id}.xml\"", if safe_kind.is_empty() { "tax" } else { &safe_kind });
            signed_export_response(&st, "application/xml; charset=utf-8", &disp, xml)
        }
        Err(e) => store_err_response(&e),
    }
}

/// 1-click cryptographically signed German Steuerberater Sign-Off Pack (`GET /api/v3/tax/steuerberater-pack.zip`).
pub async fn api_v3_tax_steuerberater_pack_zip(State(st): State<AppState>, AuthCtx(session): AuthCtx, Query(q): Query<TaxCockpitQuery>) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) { return resp; }
    let cid = session.active_company_id;
    let hebesatz = q.hebesatz.clamp(200, 900);
    if let Some(y) = q.year && !(1990..=2100).contains(&y) {
        return json_err(StatusCode::BAD_REQUEST, "year must be between 1990 and 2100");
    }
    let is_test = st.fiscal_mode != statera_store::slice9::FiscalMode::DeProd;
    let exclude_sensitive = matches!(session.role, Role::Betriebspruefer | Role::TaxAdvisor);
    match st.pool.read(|db| statera_store::german::steuerberater_pack::build_steuerberater_signoff_zip_scoped(db, cid, hebesatz, q.dauerfrist, q.year, is_test, st.elster_hersteller_id.as_deref().map(String::as_str), exclude_sensitive)) {
        Ok(zip_bytes) => signed_export_response(&st, "application/zip", "attachment; filename=\"statera-steuerberater-pack.zip\"", zip_bytes),
        Err(e) => store_err_response(&e),
    }
}

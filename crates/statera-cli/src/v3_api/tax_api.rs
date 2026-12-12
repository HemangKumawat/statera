//! German Tax Filing & Autopilot HTTP API (`de-elster`):
//! - Live Tax Cockpit (`GET /api/v3/tax/cockpit`): Tax Reserve, Safe-to-Spend Cash, `UStVA` Kennzahlen with Move Provenance, BWA Form 01, `SuSa`, EÜR, HGB Bilanz, Deadlines, Filings
//! - Statutory Deduction Checker (`POST /api/v3/tax/deduction-check`): Bewirtung 70/30, GWG €800, Geschenke €50 Freigrenze, § 13b Reverse Charge, Home-Office, Verpflegung
//! - Exports: `Anlage EÜR` XML, `E-Bilanz` XBRL (`de-gaap-ci`), `SuSa` CSV, `Fristenwächter` `.ics`
//! - 2-Step Lean-Proved ELSTER Filing Gate (`POST /api/v3/tax/filings/prepare` -> `POST /api/v3/tax/filings/{id}/submit` with `confirm: true`)

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use chrono::{Datelike as _, Utc};
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::german_tax::{
    DeductionCheckInput, evaluate_de_deduction, generate_de_tax_deadlines,
    render_tax_deadlines_ics,
};
use statera_store::german::UstvaReturn;
use statera_store::german::datev_gobd_elster::render_elster_ustva_xml;
use statera_store::german::tax_suite::{
    render_elster_euer_xml, render_hgb_ebilanz_xbrl, render_susa_csv,
};

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::v3_api::tax_audit_api::signed_export_response;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct TaxCockpitQuery {
    #[serde(default = "default_hebesatz")]
    pub hebesatz: u64,
    #[serde(default)]
    pub dauerfrist: bool,
}
const fn default_hebesatz() -> u64 {
    410 // Berlin default (configurable per municipality)
}

pub async fn api_v3_tax_cockpit(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<TaxCockpitQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let hebesatz = q.hebesatz.clamp(200, 900);
    match st
        .pool
        .read(|db| db.compute_tax_cockpit(cid, hebesatz, q.dauerfrist))
    {
        Ok(cockpit) => {
            (StatusCode::OK, Json(json!({ "ok": true, "cockpit": cockpit }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_deduction_check(
    AuthCtx(session): AuthCtx,
    Json(b): Json<DeductionCheckInput>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let result = evaluate_de_deduction(&b);
    (StatusCode::OK, Json(json!({ "ok": true, "result": result }))).into_response()
}

pub async fn api_v3_tax_export_euer_xml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let year = u32::try_from(Utc::now().year()).unwrap_or(2026);
    match st.pool.read(|db| db.compute_tax_cockpit(cid, 410, false)) {
        Ok(snap) => signed_export_response(
            &st,
            "application/xml; charset=utf-8",
            "attachment; filename=\"statera-anlage-euer.xml\"",
            render_elster_euer_xml(&snap, year),
        ),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_export_ebilanz_xbrl(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let year = u32::try_from(Utc::now().year()).unwrap_or(2026);
    match st.pool.read(|db| db.compute_tax_cockpit(cid, 410, false)) {
        Ok(snap) => signed_export_response(
            &st,
            "application/xml; charset=utf-8",
            "attachment; filename=\"statera-ebilanz-xbrl.xml\"",
            render_hgb_ebilanz_xbrl(&snap, year),
        ),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_export_susa_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.compute_tax_cockpit(cid, 410, false)) {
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
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let cname = st
        .pool
        .read(|db| db.company_name(cid))
        .unwrap_or_else(|_| "Statera Company".to_owned());
    let now = Utc::now();
    let items = generate_de_tax_deadlines(
        u32::try_from(now.year()).unwrap_or(2026),
        now.month(),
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
}

/// Step 1 of Lean-proved 2-step ELSTER gate: generate XML/XBRL from balanced books, verify balance,
/// seal SHA3-256 into `ML-DSA-65`, and pause at `awaiting_confirm` (NEVER auto-submits!).
pub async fn api_v3_tax_prepare_filing(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<PrepareFilingBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let actor = session.user_email;
    let now = Utc::now();
    let year = u32::try_from(now.year()).unwrap_or(2026);
    let month = now.month();
    let period_label = if b.period_label.trim().is_empty() {
        format!("{year}-{month:02}")
    } else {
        b.period_label.trim().to_owned()
    };
    let kind = b.filing_kind.trim().to_ascii_lowercase();

    let res = st.pool.write(|db| {
        let ver = db.verify_all()?;
        if !ver.ok {
            return Err(statera_store::db::StoreError::Integrity(
                "Ledger verification failed — fix balance/audit chain before preparing tax filing".to_owned(),
            ));
        }
        let snap = db.compute_tax_cockpit(cid, b.hebesatz.clamp(200, 900), false)?;
        let (xml, tax_due) = match kind.as_str() {
            "euer" => (render_elster_euer_xml(&snap, year), snap.eur.profit_minor),
            "ebilanz" => (render_hgb_ebilanz_xbrl(&snap, year), snap.eur.profit_minor),
            _ => {
                let comp = db.get_company(cid)?;
                let ustva = UstvaReturn {
                    period_id: u64::from(year) * 100 + u64::from(month),
                    kz81_net19_minor: i128::from(snap.eur.revenue_19_net_minor),
                    kz86_net7_minor: i128::from(snap.eur.revenue_7_net_minor),
                    output_vat_minor: i128::from(snap.eur.vat_collected_minor),
                    kz66_input_vat_minor: i128::from(snap.eur.vat_paid_vorsteuer_minor),
                    zahllast_minor: i128::from(snap.ustva_zahllast_minor),
                };
                let xml = render_elster_ustva_xml(&comp.vat_id, &comp.name, &ustva, true);
                (xml, snap.ustva_zahllast_minor)
            }
        };
        db.stage_tax_filing(cid, &kind, &period_label, tax_due, &xml, &actor)
    });

    match res {
        Ok(filing) => {
            st.emit_for(
                cid,
                "accounting",
                &format!(
                    "Staged {} tax filing #{} ({}) awaiting confirmation",
                    filing.filing_kind, filing.id, filing.period_label
                ),
            );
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
}

/// Step 2 of Lean-proved 2-step ELSTER gate: requires explicit `confirm: true` AND balanced ledger.
pub async fn api_v3_tax_submit_filing(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SubmitFilingBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    if !b.confirm {
        return json_err(
            StatusCode::BAD_REQUEST,
            "Blocked by Lean 4 ELSTER 2-step safety gate: explicit confirm=true required before submission.",
        );
    }
    let cid = session.active_company_id;
    // Lean 4 ELSTER 2-step gate BEFORE any external network transmission:
    // verify ledger integrity AND ensure filing is still in `awaiting_confirm`.
    let (kind, xml) = match st.pool.read(|db| {
        let ver = db.verify_all()?;
        if !ver.ok {
            return Err(statera_store::db::StoreError::Integrity(
                "Blocked by Lean 4 gate: ledger must verify ok before submission".to_owned(),
            ));
        }
        let f = db.get_tax_filing_by_id(cid, id)?;
        if f.status != "awaiting_confirm" {
            return Err(statera_store::db::StoreError::Conflict(format!(
                "tax filing #{id} is already finalized (status={})",
                f.status
            )));
        }
        db.get_tax_filing_xml(cid, id)
    }) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };

    let eric_url = std::env::var("STATERA_ERIC_SIDECAR_URL")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let (mode, ticket) = if let Some(url) = eric_url {
        let (client, parsed) = match pqc_client_for_url(
            &url,
            EgressPolicy::ConnectorOrLocal,
            std::time::Duration::from_secs(30),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("ERiC sidecar URL rejected: {e}")),
        };
        let resp = match client
            .post(parsed)
            .json(&json!({ "filing_id": id, "filing_kind": kind, "xml": xml }))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                return json_err(
                    StatusCode::BAD_GATEWAY,
                    format!("ERiC sidecar returned HTTP {}", r.status().as_u16()),
                );
            }
            Err(e) => {
                return json_err(
                    StatusCode::BAD_GATEWAY,
                    format!("ERiC sidecar unreachable: {e}"),
                );
            }
        };
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        let Some(tkt) = body
            .get("transfer_ticket")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        else {
            return json_err(
                StatusCode::BAD_GATEWAY,
                "ERiC sidecar returned 200 without a TransferTicket — filing NOT marked submitted",
            );
        };
        ("eric_sidecar", tkt)
    } else if !b.transfer_ticket_override.trim().is_empty() {
        (
            "mein_elster_ticket_recorded",
            b.transfer_ticket_override.trim().to_owned(),
        )
    } else {
        (
            "mein_elster_xml_sealed",
            format!("SEALED-MANUAL-{}-{id}", Utc::now().format("%Y%m%d%H%M%S")),
        )
    };

    match st.pool.write(|db| db.mark_tax_filing_submitted(cid, id, mode, &ticket)) {
        Ok(filing) => {
            st.emit_for(
                cid,
                "accounting",
                &format!(
                    "Finalized tax filing #{} ({}) status={} ticket={}",
                    filing.id, filing.filing_kind, filing.status, filing.transfer_ticket
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "filing": filing }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_tax_download_filing_xml(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    match st
        .pool
        .read(|db| db.get_tax_filing_xml(session.active_company_id, id))
    {
        Ok((kind, xml)) => {
            let disp = format!("attachment; filename=\"statera-{kind}-filing-{id}.xml\"");
            signed_export_response(&st, "application/xml; charset=utf-8", &disp, xml)
        }
        Err(e) => store_err_response(&e),
    }
}

/// 1-click cryptographically signed German Steuerberater Sign-Off Pack (`GET /api/v3/tax/steuerberater-pack.zip`).
pub async fn api_v3_tax_steuerberater_pack_zip(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<TaxCockpitQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let hebesatz = q.hebesatz.clamp(200, 900);
    match st.pool.read(|db| {
        statera_store::german::steuerberater_pack::build_steuerberater_signoff_zip(
            db,
            cid,
            hebesatz,
            q.dauerfrist,
        )
    }) {
        Ok(zip_bytes) => signed_export_response(
            &st,
            "application/zip",
            "attachment; filename=\"statera-steuerberater-pack.zip\"",
            zip_bytes,
        ),
        Err(e) => store_err_response(&e),
    }
}

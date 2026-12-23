//! REST v3 API for Germany & EU 2026–2027 Compliance Pack:
//! - Public: `/widerruf` (SPA), `GET /api/v3/public/legal`, `POST /api/v3/public/withdrawal`
//! - Protected: `GET /api/v3/compliance/2027`, `POST /api/v3/compliance/legal-profile`,
//!   `POST /api/v3/compliance/rulepack/sync`, `POST /api/v3/einvoice/parse`,
//!   `GET /api/v3/pos/kassenmeldung` (`?format=xml|json`), `POST /api/v3/pos/kassenmeldung/mark-reported`.

use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::statutory_rules::RulepackSyncDecision;
use statera_store::compliance_2027_store::{RecordWithdrawalInput, UpsertLegalProfileInput};
use statera_store::german::parse_inbound_einvoice_bytes;
use statera_store::tse::render_kassenmeldung_brutto_xml_checked;

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response,
};

pub fn attach_compliance_2027_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/widerruf", get(crate::v2_api::serve_embeddable_spa_index))
        .route("/api/v3/public/legal", get(api_public_legal).options(crate::growth_v4_api::public_cors_preflight))
        .route("/api/v3/public/withdrawal", post(api_public_withdrawal))
}

pub fn compliance_2027_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/compliance/2027", get(api_compliance_2027_overview))
        .route("/api/v3/compliance/legal-profile", post(api_save_legal_profile))
        .route("/api/v3/compliance/rulepack/sync", post(api_sync_rulepack))
        .route("/api/v3/einvoice/parse", post(api_parse_einvoice))
        .route("/api/v3/pos/kassenmeldung", get(api_get_kassenmeldung))
        .route("/api/v3/pos/kassenmeldung/mark-reported", post(api_mark_kassenmeldung_reported))
        .route("/api/v3/compliance/dsgvo/erase-contact", post(api_dsgvo_erase_contact))
        .route("/api/v3/compliance/dsgvo/legal-hold", post(api_dsgvo_set_legal_hold))
        .route("/api/v3/compliance/dsgvo/purge-applicants", post(api_dsgvo_purge_applicants))
}

#[derive(Debug, Default, Deserialize)]
struct PublicTenantQuery { #[serde(default)] company_id: Option<u64>, #[serde(default)] slug: Option<String> }

fn resolve_public_company_id(db: &statera_store::db::StateraDb, cid_opt: Option<u64>, slug_opt: Option<&str>) -> u64 {
    if let Some(cid) = cid_opt.filter(|&c| c > 0) && db.get_company(cid).is_ok() { return cid; }
    if let Some(slug) = slug_opt.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(comps) = db.list_companies()
        && let Some(c) = comps.into_iter().find(|c| {
            let norm: String = c.name.to_ascii_lowercase().chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' }).collect();
            norm == slug.to_ascii_lowercase() || c.name.eq_ignore_ascii_case(slug)
        })
    { return c.id; }
    1
}

async fn api_public_legal(State(st): State<AppState>, Query(q): Query<PublicTenantQuery>) -> impl IntoResponse {
    let mut resp = match st.pool.read(|db| {
        let cid = resolve_public_company_id(db, q.company_id, q.slug.as_deref());
        db.get_company_legal_profile(cid)
    }) {
        Ok(lp) => (StatusCode::OK, Json(json!({
            "ok": true, "company_id": lp.company_id, "legal_entity_line": lp.legal_entity_line,
            "impressum_url": lp.impressum_url, "datenschutz_url": lp.datenschutz_url,
            "bfsg_statement_url": lp.bfsg_statement_url, "withdrawal_url": format!("/widerruf?company_id={}", lp.company_id),
        }))).into_response(),
        Err(e) => store_err_response(&e),
    };
    resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, header::HeaderValue::from_static("*"));
    resp
}

#[derive(Debug, Deserialize)]
struct PublicWithdrawalBody {
    order_ref: String, #[serde(default)] contract_kind: String, consumer_name: String, consumer_email: String,
    #[serde(default)] reason: String, #[serde(default)] confirmed: bool,
    #[serde(default)] company_id: Option<u64>, #[serde(default)] slug: Option<String>,
}

async fn api_public_withdrawal(State(st): State<AppState>, Query(q): Query<PublicTenantQuery>, Json(b): Json<PublicWithdrawalBody>) -> impl IntoResponse {
    match st.pool.write(|db| {
        let cid = resolve_public_company_id(db, b.company_id.or(q.company_id), b.slug.as_deref().or(q.slug.as_deref()));
        let row = db.record_electronic_withdrawal(cid, &RecordWithdrawalInput {
            order_ref: &b.order_ref, contract_kind: &b.contract_kind, consumer_name: &b.consumer_name,
            consumer_email: &b.consumer_email, reason: &b.reason, confirmed: b.confirmed,
        })?;
        Ok((cid, row))
    }) {
        Ok((cid, row)) => {
            st.emit_for(cid, "compliance", &format!("Electronic Widerruf recorded for {}", row.order_ref));
            (StatusCode::OK, Json(json!({ "ok": true, "withdrawal": row, "durable_receipt_queued": row.receipt_outbox_id.is_some() }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct OverviewQuery {
    #[serde(default)]
    as_of: Option<String>,
}

async fn api_compliance_2027_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<OverviewQuery>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::TaxAdvisor | Role::Betriebspruefer) {
        return json_err(StatusCode::FORBIDDEN, "Compliance overview requires Owner, Manager, TaxAdvisor, or Auditor role");
    }
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "Germany/EU 2027 compliance overview") { return r; }
    let cid = session.active_company_id;
    let is_external_fiscal = matches!(session.role, Role::TaxAdvisor | Role::Betriebspruefer);
    match st.pool.read(|db| db.build_compliance_2027_overview(cid, q.as_of.as_deref())) {
        Ok(mut ov) => {
            if is_external_fiscal {
                for w in &mut ov.recent_withdrawals { "[REDACTED]".clone_into(&mut w.consumer_name); w.consumer_email.clear(); w.reason.clear(); }
            }
            (StatusCode::OK, Json(json!({ "ok": true, "overview": ov }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_save_legal_profile(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertLegalProfileInput>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Updating legal profile requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "company legal profile") {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_company_legal_profile(cid, &inp)) {
        Ok(lp) => (StatusCode::OK, Json(json!({ "ok": true, "legal_profile": lp }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct SyncRulepackBody {
    #[serde(default)]
    toml_raw: Option<String>,
    #[serde(default)]
    sig_hex: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    sig_url: Option<String>,
    #[serde(default)]
    stepup_token: String,
}

enum RulepackSource { Inline(String, String), Remote(String, String) }

async fn api_sync_rulepack(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SyncRulepackBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner {
        return json_err(StatusCode::FORBIDDEN, "Signed OTA rulepack sync requires Owner role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "signed OTA rulepack sync") {
        return r;
    }
    let cid = session.active_company_id;
    let actor = session.user_email.clone();
    let url_clean = b.url.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let has_inline = b.toml_raw.as_deref().is_some_and(|s| !s.is_empty())
        || b.sig_hex.as_deref().is_some_and(|s| !s.trim().is_empty());
    if url_clean.is_some() && has_inline {
        return json_err(StatusCode::BAD_REQUEST, "Provide either {toml_raw, sig_hex} OR {url, sig_url}, never both");
    }
    let (source, target_ref) = match (url_clean, b.toml_raw, b.sig_hex) {
        (None, Some(t), Some(s)) if !t.is_empty() && !s.trim().is_empty() => {
            let tref = format!("inline:{}:{}", statera_pqc::sha3_256_hex(t.as_bytes()), statera_pqc::sha3_256_hex(s.trim().as_bytes()));
            (RulepackSource::Inline(t, s), tref)
        }
        (Some(u), None, None) => {
            let su = b.sig_url.as_deref().map(str::trim).filter(|s| !s.is_empty()).map_or_else(
                || u.rsplit_once('/').map_or_else(|| format!("{u}.sig"), |(base, _)| format!("{base}/signature.hex")),
                ToOwned::to_owned,
            );
            let tref = format!("url:{u}|sig:{su}");
            (RulepackSource::Remote(u.to_owned(), su), tref)
        }
        _ => return json_err(StatusCode::BAD_REQUEST, "Provide either {toml_raw, sig_hex} or {url, sig_url}"),
    };
    let rp_ph = statera_pqc::sha3_256_hex(format!("rulepack_sync|{cid}|{target_ref}").as_bytes());
    match st.pool.write(|db| db.consume_stepup_token_strict(&b.stepup_token, &actor, "rulepack_sync", &rp_ph)) {
        Ok(true) => {}
        Ok(false) => return json_err(StatusCode::FORBIDDEN, "Valid step-up verification token required for statutory rulepack sync"),
        Err(e) => return store_err_response(&e),
    }
    let (raw, sig) = match source {
        RulepackSource::Inline(t, s) => (t, s),
        RulepackSource::Remote(u, su) => {
        let (c1, pu) = match pqc_client_for_url(&u, EgressPolicy::PublicHttps, Duration::from_secs(20)).await {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, e),
        };
        let t = match c1.get(pu).send().await {
            Ok(resp) => match resp.error_for_status() {
                Ok(ok_r) => match crate::egress::read_response_text_capped(ok_r, 256 * 1024, "rulepack").await {
                    Ok(s) => s,
                    Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("rulepack read failed: {e}")),
                },
                Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("rulepack fetch failed: {e}")),
            },
            Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("rulepack fetch failed: {e}")),
        };
        let (c2, ps) = match pqc_client_for_url(&su, EgressPolicy::PublicHttps, Duration::from_secs(20)).await {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, e),
        };
        let s = match c2.get(ps).send().await {
            Ok(resp) => match resp.error_for_status() {
                Ok(ok_r) => match crate::egress::read_response_text_capped(ok_r, 32 * 1024, "rulepack.sig").await {
                    Ok(s) => s,
                    Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("signature read failed: {e}")),
                },
                Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("signature fetch failed: {e}")),
            },
            Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("signature fetch failed: {e}")),
        };
        (t, s)
        }
    };
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.apply_signed_statutory_rulepack(cid, &raw, sig.trim(), None))
    {
        Ok(RulepackSyncDecision::AcceptNewRulepack) => {
            st.emit_for(cid, "compliance", "Applied signed statutory compliance rulepack");
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "decision": RulepackSyncDecision::AcceptNewRulepack })),
            )
                .into_response()
        }
        Ok(dec) => {
            let reason = match dec {
                RulepackSyncDecision::DenyInvalidPqcSig => "invalid cryptographic signature",
                RulepackSyncDecision::DenyRollback => "rulepack sequence is older than or equal to the active version",
                RulepackSyncDecision::DenyExpired => "rulepack has expired",
                RulepackSyncDecision::AcceptNewRulepack => "accepted",
            };
            (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "decision": dec, "error": format!("Statutory rulepack rejected: {reason}") })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ParseEinvoiceBody {
    #[serde(default)]
    xml: Option<String>,
    #[serde(default)]
    content_base64: Option<String>,
}

async fn api_parse_einvoice(
    AuthCtx(session): AuthCtx,
    Json(b): Json<ParseEinvoiceBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::TaxAdvisor) {
        return json_err(StatusCode::FORBIDDEN, "E-Invoice parsing requires Owner, Manager, or TaxAdvisor role");
    }
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) {
        return r;
    }
    let bytes = if let Some(b64) = b.content_base64 {
        if b64.len() > 16_000_000 {
            return json_err(StatusCode::PAYLOAD_TOO_LARGE, "E-Invoice payload exceeds 12 MB limit");
        }
        match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid base64: {e}")),
        }
    } else if let Some(xml) = b.xml {
        if xml.len() > 8_000_000 {
            return json_err(StatusCode::PAYLOAD_TOO_LARGE, "XML exceeds 8 MB limit");
        }
        xml.into_bytes()
    } else {
        return json_err(StatusCode::BAD_REQUEST, "Provide xml or content_base64 (XRechnung XML or ZUGFeRD PDF)");
    };
    match parse_inbound_einvoice_bytes(&bytes) {
        Ok(parsed) => (StatusCode::OK, Json(json!({ "ok": true, "einvoice": parsed }))).into_response(),
        Err(e) => json_err(StatusCode::UNPROCESSABLE_ENTITY, e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct KassenmeldungQuery {
    #[serde(default)]
    format: String,
}

async fn api_get_kassenmeldung(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<KassenmeldungQuery>,
) -> impl IntoResponse {
    if !matches!(
        session.role,
        Role::Owner | Role::Manager | Role::TaxAdvisor | Role::Betriebspruefer
    ) {
        return json_err(StatusCode::FORBIDDEN, "Kassenmeldung export requires Owner, Manager, TaxAdvisor, or Auditor role");
    }
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "ELSTER Kassenmeldung (§ 146a Abs. 4 AO)") {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.build_kassenmeldung_report(cid)) {
        Ok(rep) => {
            if q.format.eq_ignore_ascii_case("xml") {
                let is_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
                if is_prod && rep.steuernummer.trim().is_empty() {
                    return json_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Finanzamt Steuernummer is required in de_prod to export ELSTER Kassenmeldung XML (configure it under Settings -> Letterhead & Tax IDs)",
                    );
                }
                let h_ovr = st.elster_hersteller_id.as_deref().map(String::as_str);
                let hersteller_id = match statera_store::german::resolve_elster_hersteller_id_opt(h_ovr, !is_prod) {
                    Ok(h) => h,
                    Err(e) => return store_err_response(&e),
                };
                let xml = match render_kassenmeldung_brutto_xml_checked(&rep, &rep.company_name, &hersteller_id, !is_prod) {
                    Ok(x) => x,
                    Err(e) => return store_err_response(&e),
                };
                crate::v3_api::tax_audit_api::signed_export_response(&st, "application/xml; charset=utf-8", "attachment; filename=\"kassenmeldung-146a-ao.xml\"", xml)
            } else {
                (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response()
            }
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct MarkKassenmeldungBody {
    register_id: u64,
    #[serde(default)]
    venue_name: String,
    elster_transfer_ticket: String,
}

async fn api_mark_kassenmeldung_reported(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<MarkKassenmeldungBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Marking Kassenmeldung reported requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "ELSTER Kassenmeldung confirmation") {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.mark_kassenmeldung_reported(cid, b.register_id, &b.elster_transfer_ticket, &b.venue_name)
    }) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "filing_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct DsgvoEraseBody {
    contact_id: u64,
    #[serde(default)]
    hard_delete: bool,
    #[serde(default)]
    legal_hold: bool,
    stepup_token: String,
}

async fn api_dsgvo_erase_contact(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<DsgvoEraseBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "DSGVO Art. 17 erasure requires unscoped Owner role");
    }
    let cid = session.active_company_id;
    let ph = statera_pqc::sha3_256_hex(format!("dsgvo_erase|{cid}|{}|{}", b.contact_id, b.hard_delete).as_bytes());
    let actor = session.user_email;
    match st.pool.write(|db| {
        if !db.consume_stepup_token_strict(&b.stepup_token, &actor, "dsgvo_erase", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden("Valid step-up verification token required for DSGVO Art. 17 erasure".to_owned()));
        }
        db.execute_dsgvo_contact_erasure(cid, b.contact_id, b.hard_delete, b.legal_hold, &actor)
    }) {
        Ok((outcome, rows_redacted)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "contact_id": b.contact_id, "outcome": outcome.as_str(), "rows_redacted": rows_redacted })),
        ).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct DsgvoLegalHoldBody {
    contact_id: u64,
    legal_hold: bool,
    #[serde(default)]
    stepup_token: String,
}

async fn api_dsgvo_set_legal_hold(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<DsgvoLegalHoldBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "DSGVO legal hold requires unscoped Owner role");
    }
    let (cid, actor) = (session.active_company_id, session.user_email);
    let ph = statera_pqc::sha3_256_hex(format!("dsgvo_legal_hold|{cid}|{}|{}", b.contact_id, b.legal_hold).as_bytes());
    match st.pool.write(|db| {
        if !b.legal_hold && !db.consume_stepup_token_strict(&b.stepup_token, &actor, "dsgvo_legal_hold", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden(
                "Valid step-up verification token required to release an active statutory legal hold".to_owned(),
            ));
        }
        db.set_contact_legal_hold(cid, b.contact_id, b.legal_hold, &actor)
    }) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "contact_id": b.contact_id, "legal_hold": b.legal_hold }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct DsgvoPurgeApplicantsBody {
    #[serde(default)]
    as_of_date: String,
    stepup_token: String,
}

async fn api_dsgvo_purge_applicants(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<DsgvoPurgeApplicantsBody>) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "DSGVO applicant purge requires unscoped Owner role");
    }
    let (cid, actor) = (session.active_company_id, session.user_email);
    let cutoff = if b.as_of_date.trim().is_empty() { statera_store::slice9::berlin_today_and_hhmm().0 } else { b.as_of_date.trim().to_owned() };
    let ph = statera_pqc::sha3_256_hex(format!("dsgvo_purge_applicants|{cid}|{cutoff}").as_bytes());
    match st.pool.write(|db| {
        if !db.consume_stepup_token_strict(&b.stepup_token, &actor, "dsgvo_purge_applicants", &ph)? {
            return Err(statera_store::db::StoreError::Forbidden("Valid step-up verification token required for DSGVO applicant purge".to_owned()));
        }
        db.purge_expired_applicants(cid, &cutoff)
    }) {
        Ok(purged) => (StatusCode::OK, Json(json!({ "ok": true, "as_of_date": cutoff, "purged": purged }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

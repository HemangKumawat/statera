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
use statera_store::tse::render_kassenmeldung_brutto_xml;

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response,
};

pub fn attach_compliance_2027_public_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/widerruf", get(crate::v2_api::serve_spa_index))
        .route("/api/v3/public/legal", get(api_public_legal))
        .route("/api/v3/public/withdrawal", post(api_public_withdrawal))
}

pub fn compliance_2027_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/compliance/2027", get(api_compliance_2027_overview))
        .route("/api/v3/compliance/legal-profile", post(api_save_legal_profile))
        .route("/api/v3/compliance/rulepack/sync", post(api_sync_rulepack))
        .route("/api/v3/einvoice/parse", post(api_parse_einvoice))
        .route("/api/v3/pos/kassenmeldung", get(api_get_kassenmeldung))
        .route(
            "/api/v3/pos/kassenmeldung/mark-reported",
            post(api_mark_kassenmeldung_reported),
        )
}

async fn api_public_legal(State(st): State<AppState>) -> impl IntoResponse {
    match st.pool.read(|db| db.get_company_legal_profile(1)) {
        Ok(lp) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "legal_entity_line": lp.legal_entity_line,
                "impressum_url": lp.impressum_url,
                "datenschutz_url": lp.datenschutz_url,
                "bfsg_statement_url": lp.bfsg_statement_url,
                "withdrawal_url": "/widerruf",
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct PublicWithdrawalBody {
    order_ref: String,
    #[serde(default)]
    contract_kind: String,
    consumer_name: String,
    consumer_email: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    confirmed: bool,
}

async fn api_public_withdrawal(
    State(st): State<AppState>,
    Json(b): Json<PublicWithdrawalBody>,
) -> impl IntoResponse {
    match st.pool.write(|db| {
        db.record_electronic_withdrawal(
            1,
            &RecordWithdrawalInput {
                order_ref: &b.order_ref,
                contract_kind: &b.contract_kind,
                consumer_name: &b.consumer_name,
                consumer_email: &b.consumer_email,
                reason: &b.reason,
                confirmed: b.confirmed,
            },
        )
    }) {
        Ok(row) => {
            st.emit_for(
                1,
                "compliance",
                &format!("Electronic Widerruf recorded for {}", row.order_ref),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "withdrawal": row,
                    "durable_receipt_queued": row.receipt_outbox_id.is_some(),
                })),
            )
                .into_response()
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
    if !matches!(
        session.role,
        Role::Owner | Role::Manager | Role::TaxAdvisor | Role::Betriebspruefer
    ) {
        return json_err(StatusCode::FORBIDDEN, "Compliance overview requires Owner, Manager, TaxAdvisor, or Auditor role");
    }
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "Germany/EU 2027 compliance overview") {
        return r;
    }
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| db.build_compliance_2027_overview(cid, q.as_of.as_deref()))
    {
        Ok(ov) => (StatusCode::OK, Json(json!({ "ok": true, "overview": ov }))).into_response(),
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
}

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
    let (raw, sig) = if let (Some(t), Some(s)) = (b.toml_raw, b.sig_hex) {
        (t, s)
    } else if let Some(u) = b.url {
        let su = b.sig_url.unwrap_or_else(|| {
            u.rsplit_once('/')
                .map_or_else(|| format!("{u}.sig"), |(base, _)| format!("{base}/signature.hex"))
        });
        let (c1, pu) = match pqc_client_for_url(&u, EgressPolicy::PublicHttps, Duration::from_secs(20)).await {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, e),
        };
        let t = match c1.get(pu).send().await {
            Ok(resp) => match resp.error_for_status() {
                Ok(ok_r) => ok_r.text().await.unwrap_or_default(),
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
                Ok(ok_r) => ok_r.text().await.unwrap_or_default(),
                Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("signature fetch failed: {e}")),
            },
            Err(e) => return json_err(StatusCode::BAD_GATEWAY, format!("signature fetch failed: {e}")),
        };
        (t, s)
    } else {
        return json_err(
            StatusCode::BAD_REQUEST,
            "Provide either {toml_raw, sig_hex} or {url, sig_url}",
        );
    };
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.apply_signed_statutory_rulepack(cid, &raw, sig.trim(), None))
    {
        Ok(RulepackSyncDecision::AcceptNewRulepack) => {
            st.emit_for(cid, "compliance", "Applied ML-DSA-65 signed statutory rulepack");
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "decision": RulepackSyncDecision::AcceptNewRulepack })),
            )
                .into_response()
        }
        Ok(dec) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "decision": dec, "error": format!("rulepack rejected: {dec:?}") })),
        )
            .into_response(),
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
                let xml = render_kassenmeldung_brutto_xml(&rep, &rep.company_name);
                (
                    StatusCode::OK,
                    [
                        (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
                        (
                            header::CONTENT_DISPOSITION,
                            "attachment; filename=\"kassenmeldung-146a-ao.xml\"",
                        ),
                    ],
                    xml,
                )
                    .into_response()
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
        db.mark_kassenmeldung_reported(
            cid,
            b.register_id,
            &b.elster_transfer_ticket,
            &b.venue_name,
        )
    }) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "filing_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

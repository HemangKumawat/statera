//! v3 POS KDS, Table Transfer, Per-Item Split-Bill Checkout (`FiscalMode` `D3`),
//! Loyalty & E-Sign Templates / Countersign / Sealed Certificate PDF.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::pos::{PaymentMethod, TseStamp};
use statera_store::slice10::render_simple_pdf;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, enforce_venue_access, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct FireKdsBody {
    #[serde(default = "default_main_course")]
    pub course: String,
    #[serde(default)]
    pub kitchen_note: String,
    #[serde(default)]
    pub hold: bool,
}

fn default_main_course() -> String {
    "Hauptgang".to_owned()
}

pub async fn api_v3_fire_kds(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<FireKdsBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::TakeOrder, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if !session.allowed_venues.is_empty() {
        let tbls = match st.pool.read(|db| db.list_pos_tables(cid)) {
            Ok(t) => t,
            Err(e) => return store_err_response(&e),
        };
        if let Some(t) = tbls.into_iter().find(|x| x.id == id)
            && let Err(resp) = enforce_venue_access(&session, &t.venue_name)
        {
            return resp;
        }
    }
    match st.pool.write(|db| {
        db.fire_or_hold_kitchen_ticket(cid, id, b.course.trim(), b.kitchen_note.trim(), b.hold)
    }) {
        Ok(ticket) => {
            let verb = if b.hold { "Held" } else { "Fired" };
            st.emit_for(
                cid,
                "kds",
                &format!("{verb} KDS ticket #{} for {}", ticket.id, ticket.table_label),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "ticket": ticket }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct KdsStatusBody {
    pub status: String,
}

pub async fn api_v3_kds_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<KdsStatusBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ViewKds, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if !session.allowed_venues.is_empty() {
        let venue_opt = match st.pool.read(|db| db.get_kitchen_ticket_venue(cid, id)) {
            Ok(v) => v,
            Err(e) => return store_err_response(&e),
        };
        if let Some(v) = venue_opt
            && let Err(resp) = enforce_venue_access(&session, &v)
        {
            return resp;
        }
    }
    match st
        .pool
        .write(|db| db.advance_kitchen_ticket(cid, id, b.status.trim()))
    {
        Ok(()) => {
            st.emit_for(cid, "kds", &format!("KDS ticket #{id} -> {}", b.status.trim()));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TransferTableBody {
    pub to_table_id: u64,
}

pub async fn api_v3_transfer_table(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TransferTableBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::TakeOrder, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if !session.allowed_venues.is_empty() {
        let tbls = match st.pool.read(|db| db.list_pos_tables(cid)) {
            Ok(t) => t,
            Err(e) => return store_err_response(&e),
        };
        for tid in [id, b.to_table_id] {
            if let Some(t) = tbls.iter().find(|x| x.id == tid)
                && let Err(resp) = enforce_venue_access(&session, &t.venue_name)
            {
                return resp;
            }
        }
    }
    match st
        .pool
        .write(|db| db.transfer_pos_table(cid, id, b.to_table_id))
    {
        Ok(()) => {
            st.emit_for(cid, "pos", &format!("Transferred table #{id} -> #{}", b.to_table_id));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SplitCheckoutBody {
    pub selected_indices: Vec<usize>,
    #[serde(default = "default_card")]
    pub method: String,
    #[serde(default)]
    pub tip_minor: u64,
    #[serde(default)]
    pub voucher_code: Option<String>,
    #[serde(default)]
    pub certified_tse: Option<TseStamp>,
}

fn default_card() -> String {
    "card".to_owned()
}

pub async fn api_v3_checkout_table_items(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<SplitCheckoutBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::RingPos, false) { return resp; }
    let cid = session.active_company_id;
    let table_opt = match st.pool.read(|db| db.list_pos_tables(cid)) {
        Ok(t) => t.into_iter().find(|x| x.id == id),
        Err(e) => return store_err_response(&e),
    };
    if !session.allowed_venues.is_empty()
        && let Some(ref t) = table_opt
        && let Err(resp) = enforce_venue_access(&session, &t.venue_name)
    {
        return resp;
    }
    let method = if b.method.eq_ignore_ascii_case("cash") {
        PaymentMethod::Cash
    } else {
        PaymentMethod::Card
    };
    let tse_stamp = match b.certified_tse {
        Some(stamp) => Some(stamp),
        None => match table_opt.as_ref() {
            Some(tbl) => {
                let unique: std::collections::BTreeSet<usize> = b.selected_indices.iter().copied().collect();
                let sel: Vec<_> = unique.into_iter().filter_map(|idx| tbl.items.get(idx).cloned()).collect();
                match crate::v2_api::pos_sign::auto_sign_de_prod_tse(
                    &st, cid, Some(&tbl.venue_name), &sel, b.tip_minor, b.voucher_code.as_deref(), method,
                ).await {
                    Ok(s) => s,
                    Err(resp) => return resp,
                }
            }
            None => None,
        },
    };
    match st.pool.write(|db| {
        db.checkout_pos_table_items(
            cid,
            id,
            &b.selected_indices,
            method,
            b.tip_minor,
            b.voucher_code.as_deref(),
            st.fiscal_mode,
            tse_stamp,
        )
    }) {
        Ok(receipt) => {
            st.emit_for(cid, "pos", &format!("Split-bill checkout on table #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "receipt": receipt }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct LoyaltyAwardBody {
    pub contact_id: u64,
    #[serde(default = "default_one")]
    pub stamps: u64,
    #[serde(default = "default_fifty")]
    pub points: u64,
}

fn default_one() -> u64 {
    1
}
fn default_fifty() -> u64 {
    50
}

pub async fn api_v3_award_loyalty(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<LoyaltyAwardBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::RingPos, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company loyalty points") { return resp; }
    if b.stamps > 100 || b.points > 10_000 {
        return json_err(StatusCode::BAD_REQUEST, "loyalty award exceeds per-request limit (max 100 stamps / 10,000 points)");
    }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.award_loyalty_points(cid, b.contact_id, b.stamps, b.points))
    {
        Ok(acc) => {
            st.emit_for(cid, 
                "pos",
                &format!("Awarded +{} stamps to contact #{}", b.stamps, b.contact_id),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "account": acc }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SignTemplateBody {
    pub title: String,
    #[serde(default = "default_contract_cat")]
    pub category: String,
    pub body_markdown: String,
    #[serde(default = "default_fields")]
    pub fields_json: String,
}

fn default_contract_cat() -> String {
    "Vertrag".to_owned()
}
fn default_fields() -> String {
    "[\"Kundenname\",\"Datum\",\"Unterschrift\"]".to_owned()
}

pub async fn api_v3_upsert_sign_template(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SignTemplateBody>,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may edit legal E-Sign templates");
    }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company E-Sign templates") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_sign_template(
            cid,
            b.title.trim(),
            b.category.trim(),
            &b.body_markdown,
            &b.fields_json,
        )
    }) {
        Ok(t) => {
            st.emit_for(cid, "sign", &format!("Saved E-Sign template {}", t.title));
            (StatusCode::OK, Json(json!({ "ok": true, "template": t }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CountersignBody {
    pub countersigner_name: String,
}

pub async fn api_v3_countersign(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<CountersignBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company contract countersigning") { return resp; }
    let cid = session.active_company_id;
    let display_name = b.countersigner_name.trim();
    let attributed = if display_name.is_empty() {
        session.user_email
    } else {
        format!("{display_name} ({})", session.user_email)
    };
    match st.pool.write(|db| {
        db.store_sign_canvas_and_countersign_for_company(cid, id, "", Some(&attributed))
    }) {
        Ok(()) => {
            st.emit_for(
                cid,
                "sign",
                &format!("Countersigned contract #{id} by {attributed}"),
            );
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

fn render_sign_cert_pdf_response(
    req: &statera_store::slice9::SignRequestRow,
    extra: Option<&statera_store::slice10::SignExtraRow>,
) -> axum::response::Response {
    let has_canvas = extra.is_some_and(|e| !e.signature_image_b64.is_empty());
    let cs_name = extra.map_or("Pending", |e| {
        if e.countersigner_name.is_empty() {
            "Pending"
        } else {
            e.countersigner_name.as_str()
        }
    });
    let cs_at = extra.and_then(|e| e.countersigned_at.as_deref()).unwrap_or("-");
    let lines = vec![
        format!("Vertrag / Document: {} (#{})", req.title, req.id),
        format!("Status: {}", req.status.to_ascii_uppercase()),
        "------------------------------------------------------------------------".to_owned(),
        format!("Unterzeichner / Signer: {} <{}>", req.signer_name, req.signer_email),
        format!(
            "Signatur-Text:          {}",
            if req.signature_text.is_empty() { "-" } else { &req.signature_text }
        ),
        format!(
            "Handschrift-Canvas:     {}",
            if has_canvas { "CAPTURED (PNG Data URL stored)" } else { "Typed signature" }
        ),
        format!("Zeitstempel (UTC):      {}", req.signed_at.as_deref().unwrap_or("Pending")),
        "------------------------------------------------------------------------".to_owned(),
        format!("Gegengezeichnet durch:  {cs_name}"),
        format!("Gegenzeichnung (UTC):   {cs_at}"),
        "------------------------------------------------------------------------".to_owned(),
        format!(
            "SHA3-256 Digest: {}",
            if req.audit_hash_hex.is_empty() { "pending" } else { &req.audit_hash_hex }
        ),
        format!(
            "GoBD Vault Doc ID: {}",
            req.vault_doc_id
                .map_or_else(|| "pending".to_owned(), |d| format!("#{d}"))
        ),
        "Signiert & archiviert im ML-DSA-65 Post-Quantum Audit Log von Statera.".to_owned(),
    ];
    let pdf = render_simple_pdf(&format!("E-SIGN ABSCHLUSSZERTIFIKAT — #{}", req.id), &lines);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::CONTENT_DISPOSITION, "inline; filename=\"esign-certificate.pdf\""),
        ],
        pdf,
    )
        .into_response()
}

pub async fn api_v3_sign_certificate_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "e-signature certificates") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.read(|db| Ok((db.list_sign_requests(cid)?, db.list_sign_extras()?)));
    let Ok((sign_requests, extras)) = res else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let Some(req) = sign_requests.into_iter().find(|r| r.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    render_sign_cert_pdf_response(&req, extras.get(&id))
}

/// Token-scoped public certificate download for unauthenticated guests on `/sign/{token}`.
pub async fn api_v3_public_sign_certificate_pdf(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    let res = st.pool.read(|db| {
        let Some((req, _tmpl)) = db.get_sign_request_by_token(&token)? else {
            return Ok(None);
        };
        let extras = db.list_sign_extras()?;
        Ok(Some((req, extras)))
    });
    match res {
        Ok(Some((req, extras))) => {
            if req.status != "signed" {
                return json_err(StatusCode::CONFLICT, "certificate is available once signed");
            }
            render_sign_cert_pdf_response(&req, extras.get(&req.id))
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => store_err_response(&e),
    }
}

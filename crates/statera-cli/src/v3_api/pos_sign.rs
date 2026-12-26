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
    match st.pool.write(|db| {
        let t = db.list_pos_tables(cid)?.into_iter().find(|x| x.id == id);
        if !session.allowed_venues.is_empty() {
            let tbl = t.as_ref().ok_or_else(|| statera_store::db::StoreError::NotFound(format!("POS table #{id}")))?;
            crate::web::auth::check_venue_store(&session, &tbl.venue_name)?;
        }
        let venue = t.map(|x| x.venue_name).unwrap_or_default();
        Ok((db.fire_or_hold_kitchen_ticket(cid, id, b.course.trim(), b.kitchen_note.trim(), b.hold)?, venue))
    }) {
        Ok((ticket, venue)) => {
            let verb = if b.hold { "Held" } else { "Fired" };
            st.emit_for_venue(cid, &venue, "kds", &format!("{verb} KDS ticket #{} for {}", ticket.id, ticket.table_label));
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
    match st.pool.write(|db| {
        let venue = db.get_kitchen_ticket_venue(cid, id)?;
        if !session.allowed_venues.is_empty() {
            let v = venue.as_deref().ok_or_else(|| statera_store::db::StoreError::NotFound(format!("KDS ticket #{id}")))?;
            crate::web::auth::check_venue_store(&session, v)?;
        }
        db.advance_kitchen_ticket(cid, id, b.status.trim())?;
        Ok(venue.unwrap_or_default())
    }) {
        Ok(venue) => {
            st.emit_for_venue(cid, &venue, "kds", &format!("KDS ticket #{id} -> {}", b.status.trim()));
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
    match st.pool.write(|db| {
        let tbls = db.list_pos_tables(cid)?;
        if !session.allowed_venues.is_empty() {
            for tid in [id, b.to_table_id] {
                let t = tbls.iter().find(|x| x.id == tid)
                    .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("POS table #{tid}")))?;
                crate::web::auth::check_venue_store(&session, &t.venue_name)?;
            }
        }
        let venue = tbls.iter().find(|x| x.id == id).map(|t| t.venue_name.clone()).unwrap_or_default();
        db.transfer_pos_table(cid, id, b.to_table_id)?;
        Ok(venue)
    }) {
        Ok(venue) => {
            st.emit_for_venue(cid, &venue, "pos", &format!("Transferred table #{id} -> #{}", b.to_table_id));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SplitCheckoutBody {
    #[serde(default)]
    pub selected_indices: Vec<usize>,
    #[serde(default = "default_card")]
    pub method: String,
    #[serde(default)]
    pub tip_minor: u64,
    #[serde(default)]
    pub voucher_code: Option<String>,
    #[serde(default)]
    pub certified_tse: Option<TseStamp>,
    #[serde(default)]
    pub partial_amount_minor: Option<u64>,
    #[serde(default)]
    pub split_label: Option<String>,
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
    if let Err(resp) = crate::web::auth::enforce_module_enabled(&st, cid, "hospitality-pos") { return resp; }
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
    if let Some(partial_amt) = b.partial_amount_minor {
        return super::pos_partial_api::run_partial_table_checkout(
            &st, &session, id, table_opt.as_ref(), partial_amt, b.split_label.as_deref(), method, b.tip_minor, b.certified_tse,
        ).await;
    }
    let unique_idx: std::collections::BTreeSet<usize> = b.selected_indices.iter().copied().collect();
    let expected_sel_hash = table_opt.as_ref().and_then(|tbl| {
        let sel: Vec<_> = unique_idx.iter().filter_map(|&idx| tbl.items.get(idx).cloned()).collect();
        serde_json::to_vec(&sel).ok().map(|v| statera_pqc::sha3_256_hex(&v))
    });
    let auto_signed = b.certified_tse.is_none();
    let (tse_stamp, signed_reg) = match b.certified_tse {
        Some(stamp) => (Some(stamp), None),
        None => match table_opt.as_ref() {
            Some(tbl) => {
                let sel: Vec<_> = unique_idx.iter().filter_map(|&idx| tbl.items.get(idx).cloned()).collect();
                match crate::v2_api::pos_sign::auto_sign_de_prod_tse(
                    &st, cid, Some(&tbl.venue_name), &sel, b.tip_minor, b.voucher_code.as_deref(), method,
                ).await {
                    Ok(Some((s, r))) => (Some(s), Some(r)),
                    Ok(None) => (None, None),
                    Err(resp) => return resp,
                }
            }
            None => (None, None),
        },
    };
    let abort_ctx = if auto_signed { tse_stamp.clone().zip(signed_reg) } else { None };
    match st.pool.write(|db| {
        let cur_tbl = db.list_pos_tables(cid)?.into_iter().find(|x| x.id == id);
        if !session.allowed_venues.is_empty() {
            let t = cur_tbl.as_ref().ok_or_else(|| statera_store::db::StoreError::NotFound(format!("POS table #{id}")))?;
            crate::web::auth::check_venue_store(&session, &t.venue_name)?;
        }
        let venue = cur_tbl.as_ref().map(|t| t.venue_name.clone()).unwrap_or_default();
        if let Some(ref exp_h) = expected_sel_hash {
            let cur_h = cur_tbl.and_then(|t| {
                let cur_sel: Vec<_> = unique_idx.iter().filter_map(|&idx| t.items.get(idx).cloned()).collect();
                serde_json::to_vec(&cur_sel).ok().map(|v| statera_pqc::sha3_256_hex(&v))
            });
            if cur_h.as_deref() != Some(exp_h.as_str()) {
                return Err(statera_store::db::StoreError::Conflict("Split-bill selection shifted concurrently while signing TSE; retry checkout".to_owned()));
            }
        }
        Ok((db.checkout_pos_table_items(cid, id, &b.selected_indices, method, b.tip_minor, b.voucher_code.as_deref(), st.fiscal_mode, tse_stamp)?, venue))
    }) {
        Ok((receipt, venue)) => {
            st.emit_for_venue(cid, &venue, "pos", &format!("Split-bill checkout on table #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "receipt": receipt }))).into_response()
        }
        Err(e) => {
            if let Some((ref stmp, ref reg)) = abort_ctx {
                crate::v2_api::pos_sign::send_tse_abort_live(&st, cid, &format!("split table #{id}"), stmp, reg).await;
            }
            store_err_response(&e)
        }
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
    let vault_root = crate::v2_api::vault_dir_for_db(&st.db_path);
    match st.pool.write(|db| {
        db.run_atomic_tx("countersign_and_reseal", |db| {
            db.store_sign_canvas_and_countersign_for_company(cid, id, "", Some(&attributed))?;
            db.reseal_countersigned_sign_pdf(cid, id, &attributed, Some(&vault_root))
        })
    }) {
        Ok(()) => {
            st.emit_for(cid, "sign", &format!("Countersigned contract #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

fn serve_pdf_bytes(pdf: Vec<u8>) -> axum::response::Response {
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

fn load_sealed_sign_pdf(
    st: &AppState,
    db: &statera_store::db::StateraDb,
    req: &statera_store::slice9::SignRequestRow,
) -> Result<Vec<u8>, statera_store::db::StoreError> {
    let Some(doc_id) = req.vault_doc_id else {
        return Err(statera_store::db::StoreError::Integrity(format!(
            "signed contract #{} is missing its sealed GoBD vault PDF",
            req.id
        )));
    };
    let doc = db
        .get_doc_vault_row(req.company_id, doc_id)?
        .ok_or_else(|| {
            statera_store::db::StoreError::Integrity(format!("sealed vault document #{doc_id} missing"))
        })?;
    let vault_root = crate::v2_api::vault_dir_for_db(&st.db_path);
    let rel = doc.canonical_rel_path.trim_start_matches('/');
    if rel.is_empty() || rel.contains("..") {
        return Err(statera_store::db::StoreError::Integrity(format!(
            "invalid vault path for document #{doc_id}"
        )));
    }
    let bytes = statera_pqc::read_file_nofollow_0600(&vault_root.join(rel), false).map_err(|e| {
        eprintln!("[statera][sign] failed to read sealed vault PDF #{doc_id}: {e}");
        statera_store::db::StoreError::Integrity(format!(
            "sealed vault PDF #{doc_id} is unavailable"
        ))
    })?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(statera_store::db::StoreError::Integrity(format!(
            "vault document #{doc_id} is not a valid PDF"
        )));
    }
    let actual_sha3 = statera_pqc::sha3_256_hex(&bytes);
    if !actual_sha3.eq_ignore_ascii_case(&doc.sha3_256) {
        return Err(statera_store::db::StoreError::Integrity(format!(
            "sealed vault PDF #{doc_id} SHA3-256 digest mismatch (tampered on disk)"
        )));
    }
    Ok(bytes.to_vec())
}

pub async fn api_v3_sign_certificate_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "e-signature certificates") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.read(|db| {
        let Some(req) = db.list_sign_requests(cid)?.into_iter().find(|r| r.id == id) else {
            return Ok(None);
        };
        if req.status != "signed" {
            return Ok(Some((req, None)));
        }
        let sealed = load_sealed_sign_pdf(&st, db, &req)?;
        Ok(Some((req, Some(sealed))))
    });
    match res {
        Ok(Some((req, Some(pdf)))) if req.status == "signed" => serve_pdf_bytes(pdf),
        Ok(Some(_)) => json_err(StatusCode::CONFLICT, "certificate is available once signed"),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => store_err_response(&e),
    }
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
        if !db.is_module_enabled(req.company_id, "inbox-crm")? {
            return Err(statera_store::db::StoreError::Forbidden(
                "E-Signature module ('inbox-crm') is disabled for this workspace".to_owned(),
            ));
        }
        if req.status != "signed" {
            return Ok(Some((req, None)));
        }
        let sealed = load_sealed_sign_pdf(&st, db, &req)?;
        Ok(Some((req, Some(sealed))))
    });
    match res {
        Ok(Some((req, Some(pdf)))) if req.status == "signed" => serve_pdf_bytes(pdf),
        Ok(Some(_)) => json_err(StatusCode::CONFLICT, "certificate is available once signed"),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Sign a live BSI TSE transaction on the venue's active certified register (or company-wide fallback) in `DeProd`.
pub(crate) async fn sign_venue_tse_or_err(
    st: &AppState, cid: u64, venue: &str, req: &crate::tse_live::TseSignRequest, deny_msg: &str,
) -> Result<(statera_core::pos::TseStamp, statera_store::tse::FiscalRegisterRow), axum::response::Response> {
    use statera_store::tse::TseAdapterKind;
    let v = venue.trim();
    let reg = match st.pool.read(|db| {
        let regs = db.list_fiscal_registers(cid)?;
        let is_bsi = |r: &statera_store::tse::FiscalRegisterRow| {
            r.active && matches!(r.adapter_kind, TseAdapterKind::FiskalyCloudV2 | TseAdapterKind::SwissbitUsbLocal)
        };
        let cand = (!v.is_empty()).then(|| regs.iter().find(|r| is_bsi(r) && r.venue_name.eq_ignore_ascii_case(v))).flatten()
            .or_else(|| regs.iter().find(|r| is_bsi(r) && r.venue_name.trim().is_empty()));
        match cand { Some(c) => db.get_fiscal_register_raw(cid, c.id), None => Ok(None) }
    }) {
        Ok(Some(r)) => r,
        Ok(None) => return Err(json_err(StatusCode::FORBIDDEN, deny_msg)),
        Err(e) => return Err(store_err_response(&e)),
    };
    let tse_tx = crate::tse_live::sign_pos_transaction_live(&reg, st.fiscal_mode, st.mock_bank_loopback_port, req)
        .await.map_err(|(code, msg)| json_err(code, msg))?;
    let stamp = st.pool.write(|db| db.record_tse_transaction_with_mode(cid, &tse_tx, st.fiscal_mode))
        .map_err(|e| store_err_response(&e))?.to_stamp();
    Ok((stamp, reg))
}

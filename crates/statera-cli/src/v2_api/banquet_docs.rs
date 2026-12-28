//! v2 Cross-Entity Banquet Bookings (`D2`) & `GoBD` Document Vault handlers.

use std::fs;
use std::path::Path;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_store::slice34::NewSalesOrder;
use statera_store::slice8::DocIngestRequest;
use statera_store::slice9::NewBanquetBooking;

use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, enforce_module_enabled, enforce_venue_access, json_err, store_err_response};

pub async fn api_v2_create_banquet(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<NewBanquetBooking>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from banquet guest bookings");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "banquet-events") {
        return resp;
    }
    match st.pool.write(|db| {
        let row = db.create_banquet_booking(cid, &b)?;
        let warn = crate::v3_api::banquet_v17_api::compute_capacity_warning(db, cid, &row);
        Ok((row, warn))
    }) {
        Ok((row, capacity_warning)) => {
            st.emit_for_venue(cid, &row.venue_name, "banquet", &format!("Created booking #{}", row.id));
            (StatusCode::OK, Json(json!({ "ok": true, "booking": row, "capacity_warning": capacity_warning }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct BanquetStateBody {
    pub state: String,
}

pub async fn api_v2_transition_banquet(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<BanquetStateBody>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from banquet guest bookings");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "banquet-events") {
        return resp;
    }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let orig = db
                .list_banquet_bookings(cid)?
                .into_iter()
                .find(|x| x.id == id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("booking #{id}")))?;
            crate::web::auth::check_venue_store(&session, &orig.venue_name)?;
        }
        db.transition_banquet_booking(cid, id, &b.state)
    }) {
        Ok(row) => {
            st.emit_for_venue(cid, &row.venue_name, "banquet", &format!("Booking #{id} -> {}", row.state));
            (StatusCode::OK, Json(json!({ "ok": true, "booking": row }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct DocSearchQuery {
    #[serde(default)]
    pub q: String,
}

pub async fn api_v2_search_docs(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<DocSearchQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "GoBD Document Vault") { return resp; }
    if session.role == statera_core::banking::Role::AiAgent && !q.q.trim().is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Full-text GoBD document search requires a human ledger role");
    }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "Raw GoBD document text access requires a human ledger role");
    }
    let cid = session.active_company_id;
    let strip_non_fiscal_pii = matches!(
        session.role,
        statera_core::banking::Role::Betriebspruefer
            | statera_core::banking::Role::TaxAdvisor
            | statera_core::banking::Role::AiAgent
    );
    match st.pool.read(|db| db.search_doc_vault_filtered(cid, &q.q, strip_non_fiscal_pii)) {
        Ok(mut rows) => {
            if session.role == statera_core::banking::Role::AiAgent { for d in &mut rows { crate::json2::redact_ai_doc(d); } }
            (StatusCode::OK, Json(json!({ "ok": true, "documents": rows }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct DocUploadQuery {
    #[serde(default = "default_upload_name")]
    pub filename: String,
    #[serde(default)] pub category: Option<String>,
    #[serde(default)] pub folder: Option<String>,
    #[serde(default)] pub venue: Option<String>,
    #[serde(default)] pub counterparty: Option<String>,
    #[serde(default)] pub doc_date: Option<String>,
    #[serde(default)] pub doc_ref: Option<String>,
    #[serde(default)] pub summary: Option<String>,
    #[serde(default)] pub linked_booking_id: Option<u64>,
    #[serde(default)] pub linked_contact_id: Option<u64>,
}

fn default_upload_name() -> String {
    "document.txt".to_owned()
}

pub async fn api_v2_upload_doc(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<DocUploadQuery>,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    let venue_scoped_upload = !session.allowed_venues.is_empty();
    if venue_scoped_upload
        && (!matches!(session.role, Role::Owner | Role::Manager)
            || q.linked_booking_id.is_none()
            || q.linked_contact_id.is_some())
        && let Err(resp) = deny_venue_scoped(&session, "GoBD Document Vault upload")
    {
        return resp;
    }
    if body.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Uploaded file is empty");
    }
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    let folded = q
        .filename
        .replace('ä', "ae").replace('ö', "oe").replace('ü', "ue").replace('ß', "ss")
        .replace('Ä', "Ae").replace('Ö', "Oe").replace('Ü', "Ue");
    let safe_name: String = folded
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cat_hint = q.category.or(q.folder).filter(|s| !s.trim().is_empty());
    let has_hint = cat_hint.is_some()
        || q.venue.as_deref().is_some_and(|s| !s.trim().is_empty())
        || q.counterparty.as_deref().is_some_and(|s| !s.trim().is_empty())
        || q.doc_date.as_deref().is_some_and(|s| !s.trim().is_empty())
        || q.doc_ref.as_deref().is_some_and(|s| !s.trim().is_empty())
        || q.summary.as_deref().is_some_and(|s| !s.trim().is_empty());
    let hint = has_hint.then_some(statera_core::docvault::ClassifierHint {
        category: cat_hint,
        venue: q.venue.filter(|s| !s.trim().is_empty()),
        counterparty: q.counterparty.filter(|s| !s.trim().is_empty()),
        doc_date: q.doc_date.filter(|s| !s.trim().is_empty()),
        doc_ref: q.doc_ref.filter(|s| !s.trim().is_empty()),
        summary: q.summary.filter(|s| !s.trim().is_empty()),
    });
    let req = DocIngestRequest {
        original_filename: if safe_name.trim().is_empty() {
            "upload.bin".to_owned()
        } else {
            safe_name
        },
        raw_bytes: body.to_vec(),
        text_override: None,
        hint,
        classifier_source: "builtin-v2-upload".to_owned(),
    };
    let pre_parsed_einvoice = if venue_scoped_upload {
        None
    } else {
        statera_store::german::einvoice_parse::parse_inbound_einvoice_bytes(&req.raw_bytes).ok()
    };
    let booking_link = q.linked_booking_id;
    let contact_link = q.linked_contact_id;
    match st.pool.write(|db| {
        if venue_scoped_upload && let Some(bid) = booking_link {
            let bk = db
                .list_banquet_bookings(cid)?
                .into_iter()
                .find(|x| x.id == bid)
                .ok_or_else(|| statera_store::db::StoreError::Forbidden("Booking not in allowed venue scope".to_owned()))?;
            crate::web::auth::check_venue_store(&session, &bk.venue_name)?;
        }
        let mut res = db.ingest_and_autosort_document(cid, Some(&vault_root), &req)?;
        if booking_link.is_some() || contact_link.is_some() {
            res.document = db.link_doc_vault_relations(cid, res.document.id, booking_link, contact_link)?;
        }
        let einvoice_auto = match pre_parsed_einvoice.as_ref() {
            Some(p) => db.try_autocreate_einvoice_vendor_bill_parsed(cid, Some(res.document.id), p, &res.document.venue)?,
            None => None,
        };
        let _ = db.fire_event_workflows(cid, "document_ingested", None);
        Ok((res, einvoice_auto))
    }) {
        Ok((res, einvoice_auto)) => {
            st.emit_for(
                cid,
                "docs",
                &format!("Auto-sorted document {}", res.document.canonical_filename),
            );
            if let Some(ref auto) = einvoice_auto {
                st.emit_for(cid, "accounting", &format!("Auto-drafted E-Rechnung bill {} ({})", auto.bill.reference, auto.bill.supplier_name));
            }
            (StatusCode::OK, Json(json!({
                "ok": true,
                "result": res,
                "einvoice_bill": einvoice_auto.as_ref().map(|a| &a.bill),
                "einvoice_created": einvoice_auto.as_ref().is_some_and(|a| a.created_new),
            }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_reclassify_docs(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "GoBD Document Vault reclassification") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.reclassify_general_documents(cid)) {
        Ok((inspected, reclassified)) => {
            st.emit_for(cid, "docs", &format!("Reclassified {reclassified}/{inspected} documents"));
            (StatusCode::OK, Json(json!({ "ok": true, "inspected": inspected, "reclassified": reclassified }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_get_doc(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "GoBD Document Vault") { return resp; }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "Raw GoBD document text access requires a human ledger role");
    }
    let cid = session.active_company_id;
    let strip_non_fiscal_pii = matches!(
        session.role,
        statera_core::banking::Role::Betriebspruefer
            | statera_core::banking::Role::TaxAdvisor
            | statera_core::banking::Role::AiAgent
    );
    match st.pool.read(|db| db.get_doc_with_text(cid, id)) {
        Ok(Some((doc, extracted_text))) => {
            if strip_non_fiscal_pii && matches!(doc.category.as_str(), "payroll_hr" | "contract_lease" | "event_banquet" | "general") {
                return json_err(StatusCode::FORBIDDEN, "Document category excluded from external fiscal / AI agent scope");
            }
            let file_path = vault_dir_for_db(&st.db_path).join(&doc.canonical_rel_path);
            let has_binary = file_path.is_file();
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "document": doc,
                    "extracted_text": extracted_text,
                    "has_binary": has_binary,
                })),
            )
                .into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Document not found"),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_serve_doc_file(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "Raw GoBD document file download requires a human ledger role");
    }
    let cid = session.active_company_id;
    let lookup = st.pool.read(|db| {
        let Some((doc, _extracted_text)) = db.get_doc_with_text(cid, id)? else {
            return Ok(None);
        };
        let booking_venue = if let Some(bid) = doc.linked_booking_id {
            db.list_banquet_bookings(cid)?
                .into_iter()
                .find(|b| b.id == bid)
                .map(|b| b.venue_name)
        } else {
            None
        };
        Ok(Some((doc, booking_venue)))
    });
    let doc = match lookup {
        Ok(Some((doc, booking_venue))) => {
            if !session.allowed_venues.is_empty() {
                let allowed_mgr = matches!(session.role, Role::Owner | Role::Manager);
                let venue_ok = booking_venue
                    .as_deref()
                    .is_some_and(|vn| crate::web::auth::check_venue_store(&session, vn).is_ok());
                if !allowed_mgr || !venue_ok {
                    return json_err(
                        StatusCode::FORBIDDEN,
                        "Venue-scoped staff may only download documents linked to a booking in their allowed venue",
                    );
                }
            }
            doc
        }
        Ok(None) => {
            if !session.allowed_venues.is_empty() {
                return json_err(StatusCode::FORBIDDEN, "Venue-scoped staff cannot access company-wide GoBD Document Vault binaries");
            }
            return StatusCode::NOT_FOUND.into_response();
        }
        Err(e) => return store_err_response(&e),
    };
    if matches!(
        session.role,
        statera_core::banking::Role::Betriebspruefer
            | statera_core::banking::Role::TaxAdvisor
            | statera_core::banking::Role::AiAgent
    ) && matches!(doc.category.as_str(), "payroll_hr" | "contract_lease" | "event_banquet" | "general")
    {
        return json_err(StatusCode::FORBIDDEN, "Document category excluded from external fiscal / AI agent scope");
    }
    if !statera_core::docvault::is_canonical_rel_path_safe(&doc.canonical_rel_path) {
        return json_err(StatusCode::CONFLICT, "GoBD vaulted path failed safety verification");
    }
    let vault_root = vault_dir_for_db(&st.db_path);
    let file_path = vault_root.join(&doc.canonical_rel_path);
    let ext = Path::new(&doc.canonical_filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let content_type = match ext.as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("xml") => "application/xml; charset=utf-8",
        Some("csv") => "text/csv; charset=utf-8",
        _ => "text/plain; charset=utf-8",
    };
    if !file_path.is_file() {
        return json_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "GoBD vaulted file is missing on disk; unsealed fallback is refused",
        );
    }
    let Ok(bytes) = fs::read(&file_path) else {
        return json_err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "GoBD vaulted file could not be read from disk",
        );
    };
    let actual_sha3 = statera_pqc::sha3_256_hex(&bytes);
    if doc.sha3_256.trim().is_empty()
        || !statera_pqc::constant_time_eq(actual_sha3.as_bytes(), doc.sha3_256.as_bytes())
    {
        return json_err(
            StatusCode::CONFLICT,
            "GoBD document vault integrity check failed (missing or mismatched SHA3-256 digest)",
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, "sandbox"),
        ],
        bytes,
    )
        .into_response()
}

pub async fn api_v2_doc_to_order(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "document-to-order conversion") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        let Some((doc, _)) = db.get_doc_with_text(cid, id)? else {
            return Err(statera_store::db::StoreError::NotFound(format!("document #{id}")));
        };
        let ref_code = if doc.doc_ref.trim().is_empty() {
            format!("DOC-{id}")
        } else {
            format!("DOC-{}-{}", id, doc.doc_ref.trim())
        };
        let net_minor = if doc.amount_minor > 0 {
            doc.amount_minor.saturating_mul(100) / 119
        } else {
            10_000
        };
        db.create_sales_order(&NewSalesOrder {
            company_id: cid,
            reference: &ref_code,
            buyer_name: &doc.counterparty,
            buyer_vat: "",
            product_id: 1,
            qty: 1,
            unit_net_minor: net_minor.max(100),
            vat_rate_bps: 1900,
        })
    });
    match res {
        Ok(ord) => (StatusCode::OK, Json(json!({ "ok": true, "order": ord }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

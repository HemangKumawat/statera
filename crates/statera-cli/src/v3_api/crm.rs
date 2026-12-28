//! v3 CRM Deal/Contact Edits, Contact Merge, CRM/CSV Import & Contact CSV Export (`D15`).

use std::fmt::Write as _;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::growth::DndStatus;
use statera_store::slice6::CrmExportBundle;
use statera_store::slice9::ContactMetaRow;
use statera_store::slice10::UpdateDealFields;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

pub async fn api_v3_edit_opp(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<UpdateDealFields>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM opportunities") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.update_crm_opportunity_full(cid, id, &b)) {
        Ok(o) => {
            st.emit_for(cid, "pipeline", &format!("Edited deal #{id} ({})", o.title));
            (StatusCode::OK, Json(json!({ "ok": true, "opportunity": o }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ContactEditBody {
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub source_utm: String,
    #[serde(default)]
    pub lead_score: Option<u64>,
    #[serde(default)]
    pub segment: Option<String>,
    #[serde(default)]
    pub company_name: Option<String>,
    #[serde(default)]
    pub preferred_venue: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub global_dnd: Option<bool>,
}

pub async fn api_v3_edit_contact(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ContactEditBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM contacts") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        db.run_atomic_tx("update_contact_v3", |db| {
            let _ = db.update_crm_contact_full(cid, id, b.name.trim(), b.email.trim(), b.phone.trim(), b.source_utm.trim())?;
            if let Some(tags) = b.tags {
                db.update_contact_tags(cid, id, &tags)?;
            }
            if let Some(dnd) = b.global_dnd {
                let d = if dnd { DndStatus::Permanent } else { DndStatus::Inactive };
                db.set_contact_dnd(id, dnd, d, d, d)?;
            }
            let existing = db.list_contact_metas()?.into_iter().find(|m| m.contact_id == id);
            let merged = ContactMetaRow {
                contact_id: id,
                lead_score: b.lead_score.unwrap_or_else(|| existing.as_ref().map_or(60, |m| m.lead_score)),
                segment: b.segment.unwrap_or_else(|| existing.as_ref().map_or_else(|| "Lead".to_owned(), |m| m.segment.clone())),
                company_name: b.company_name.unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.company_name.clone())),
                preferred_venue: b.preferred_venue.unwrap_or_else(|| existing.as_ref().map_or_else(|| "Main Venue".to_owned(), |m| m.preferred_venue.clone())),
                notes: b.notes.unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.notes.clone())),
                custom_fields_json: existing.map_or_else(|| "{}".to_owned(), |m| m.custom_fields_json),
            };
            db.upsert_contact_meta(&merged)
        })
    });
    match res {
        Ok(()) => {
            st.emit_for(cid, "contacts", &format!("Edited contact #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "contact_id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ContactMergeBody {
    pub survivor_id: u64,
    pub loser_id: u64,
}

pub async fn api_v3_merge_contacts(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ContactMergeBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM contact merge") { return resp; }
    if b.survivor_id == b.loser_id {
        return json_err(StatusCode::BAD_REQUEST, "Cannot merge a contact into itself");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let s = db.get_crm_contact(b.survivor_id)?;
        let l = db.get_crm_contact(b.loser_id)?;
        if s.company_id != cid || l.company_id != cid {
            return Err(statera_store::db::StoreError::NotFound("contact not in active company".to_owned()));
        }
        db.merge_crm_contacts(b.survivor_id, b.loser_id)
    }) {
        Ok(survivor) => {
            st.emit_for(
                cid,
                "contacts",
                &format!("Merged contact #{} into #{}", b.loser_id, b.survivor_id),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "survivor": survivor }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_import_crm(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(bundle): Json<CrmExportBundle>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM import") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.import_crm_bundle(cid, &bundle)) {
        Ok(rep) => {
            st.emit_for(cid, 
                "contacts",
                &format!(
                    "Imported CRM bundle: {} contacts, {} deals",
                    rep.contacts_imported, rep.opportunities_imported
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "report": rep }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CsvImportBody {
    pub csv_text: String,
}

pub async fn api_v3_import_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CsvImportBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CSV contact import") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        let mut imported = 0_u64;
        for (idx, line) in b.csv_text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cols: Vec<&str> = trimmed.split([',', ';']).map(str::trim).collect();
            if idx == 0 && cols.first().is_some_and(|h| h.eq_ignore_ascii_case("name")) {
                continue;
            }
            let name = cols.first().copied().unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let email = cols.get(1).copied().unwrap_or("");
            let phone = cols.get(2).copied().unwrap_or("");
            let venue = cols.get(3).copied().unwrap_or("Main Venue");
            if let Ok(c) = db.upsert_crm_contact(cid, name, email, phone, "csv-import", None) {
                // UWG § 7 / DSGVO Art. 7: never auto-grant promotional consent on cold CSV import.
                let _ = db.upsert_contact_meta(&ContactMetaRow {
                    contact_id: c.id,
                    lead_score: 65,
                    segment: "CSV Import".to_owned(),
                    company_name: String::new(),
                    preferred_venue: venue.to_owned(),
                    notes: "Imported via Statera CSV".to_owned(),
                    custom_fields_json: "{}".to_owned(),
                });
                imported = imported.saturating_add(1);
            }
        }
        Ok(imported)
    });
    match res {
        Ok(imported) => {
            st.emit_for(cid, "contacts", &format!("Imported {imported} contacts from CSV"));
            (StatusCode::OK, Json(json!({ "ok": true, "imported": imported }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_export_contacts_csv(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM CSV export") { return resp; }
    let cid = session.active_company_id;
    let contacts = match st.pool.read(|db| db.list_crm_contacts(cid)) {
        Ok(c) => c,
        Err(e) => return store_err_response(&e),
    };
    let mut csv = String::from("id,name,email,phone,global_dnd,tags,source_utm\n");
    for c in contacts {
        let tags = c.tags.join("|");
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{}",
            c.id,
            crate::v3_api::team_admin::csv_text_cell(&c.name),
            crate::v3_api::team_admin::csv_text_cell(&c.email_lower),
            crate::v3_api::team_admin::csv_text_cell(&c.phone_e164),
            c.global_dnd,
            crate::v3_api::team_admin::csv_text_cell(&tags),
            crate::v3_api::team_admin::csv_text_cell(&c.source_utm)
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"statera-contacts.csv\"",
            ),
        ],
        csv,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct ContactLeitwegBody {
    #[serde(default)]
    pub leitweg_id: String,
}

/// `POST /api/v3/crm/contacts/{id}/leitweg` — set or clear German B2G `XRechnung` `Leitweg-ID` (`BT-10`).
pub async fn api_v3_set_contact_leitweg(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ContactLeitwegBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM contacts") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.set_crm_contact_leitweg_id(cid, id, &b.leitweg_id)?;
        db.get_crm_contact(id)
    }) {
        Ok(contact) => {
            st.emit_for(cid, "contacts", &format!("Updated Leitweg-ID for contact #{id}"));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "contact": contact, "leitweg_id": contact.leitweg_id })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

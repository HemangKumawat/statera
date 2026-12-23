//! v2 CRM, Omnichannel Inbox, Snippets, Opportunities & Universal Chatter handlers (`D15`).

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::SixChannel;
use statera_core::banking::Action;
use statera_core::growth::{Channel, ConsentBasis, DndStatus};
use statera_store::slice6::NewOpportunity;
use statera_store::slice9::ContactMetaRow;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct InboxReplyBody {
    pub contact_id: u64,
    pub channel: String,
    pub body: String,
    #[serde(default)] pub internal_note: bool,
    #[serde(default)] pub subject: String,
    #[serde(default)] pub cc: String,
    #[serde(default)] pub to_override: String,
    #[serde(default)] pub in_reply_to: String,
    #[serde(default)] pub thread_key: String,
}

pub async fn api_v2_inbox_reply(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<InboxReplyBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company omnichannel inbox") { return resp; }
    let cid = session.active_company_id;
    let author = session.user_email;
    if b.internal_note {
        return match st.pool.write(|db| {
            let ct = db.get_crm_contact(b.contact_id)?;
            if ct.company_id != cid {
                return Err(statera_store::db::StoreError::NotFound(format!("contact {}", b.contact_id)));
            }
            db.add_chatter(cid, "contact", b.contact_id, "note", &author, b.body.trim(), "")
        }) {
            Ok(c) => {
                st.emit_for(cid, "inbox", &format!("Internal note on contact #{}", b.contact_id));
                (StatusCode::OK, Json(json!({ "ok": true, "internal_note": true, "chatter": c }))).into_response()
            }
            Err(e) => store_err_response(&e),
        };
    }
    let ch = SixChannel::parse(&b.channel);
    let is_forward = ch == SixChannel::Email && !b.to_override.trim().is_empty();
    let clean_to_override = if is_forward {
        let Some(addr) = crate::transports::smtp_imap::extract_bare_email(b.to_override.trim()) else {
            return json_err(StatusCode::BAD_REQUEST, "invalid Forward To email address");
        };
        addr
    } else {
        String::new()
    };
    let clean_cc = if ch == SixChannel::Email && !b.cc.trim().is_empty() {
        let parsed = crate::transports::smtp_imap::extract_bare_email_list(b.cc.trim());
        if parsed.is_empty() {
            return json_err(StatusCode::BAD_REQUEST, "invalid Cc email address");
        }
        parsed.join(", ")
    } else {
        String::new()
    };
    let mtype = if ch == SixChannel::Gmb { "review_reply" } else if is_forward { "forward" } else { "reply" };
    let eff_subject = if b.subject.trim().is_empty() { mtype.to_owned() } else { b.subject.trim().to_owned() };
    match st.pool.write(|db| {
        db.run_atomic_tx("inbox_reply", |db| {
            let live_send_ok = match ch {
                SixChannel::Email => crate::transports::mail_sync_svc::is_email_live_send_enabled(db, cid),
                SixChannel::Whatsapp => crate::transports::mail_sync_svc::is_openwa_live_send_enabled(db, cid),
                _ => true,
            };
            let safe_draft = matches!(ch, SixChannel::Email | SixChannel::Whatsapp) && !live_send_ok;
            let reply_meta = statera_store::slice7::OutboundReplyMeta {
                subject: b.subject.trim().to_owned(),
                cc_addresses: clean_cc.clone(),
                in_reply_to: if is_forward { String::new() } else { b.in_reply_to.trim().to_owned() },
                thread_key: b.thread_key.trim().to_owned(),
                is_forward,
                is_safe_draft: safe_draft,
                forward_to_override: clean_to_override.clone(),
            };
            let r = db.send_inbox_reply_rich(cid, b.contact_id, ch, mtype, b.body.trim(), &reply_meta)?;
            let accepted = r.sent || (safe_draft && r.reason == "saved_as_draft");
            if accepted {
                let dest = if is_forward {
                    clean_to_override.clone()
                } else {
                    db.get_crm_contact(b.contact_id).ok().map_or_else(
                        || format!("contact#{}", b.contact_id),
                        |c| if matches!(ch, SixChannel::Whatsapp | SixChannel::Sms) && !c.phone_e164.is_empty() { c.phone_e164 } else if !c.email_lower.is_empty() { c.email_lower } else { format!("contact#{}", b.contact_id) },
                    )
                };
                let payload = json!({
                    "body": b.body.trim(), "channel": ch.as_str(), "type": mtype,
                    "subject": eff_subject, "cc": clean_cc, "in_reply_to": reply_meta.in_reply_to,
                });
                let outbox_contact_id = if is_forward {
                    db.find_crm_contact_id_by_email(cid, &clean_to_override)?
                } else {
                    Some(b.contact_id)
                };
                let outbox_thread_key = if is_forward {
                    format!("forward:{}:{}", b.contact_id, ch.as_str())
                } else {
                    format!("contact:{}:{}", b.contact_id, ch.as_str())
                };
                let idem = format!("inbox-reply:{}:{}:{}", b.contact_id, ch.as_str(), chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0));
                let init_status = if safe_draft { "safe_draft" } else { "pending" };
                let init_note = if safe_draft { "saved locally in Safe Draft mode" } else { "" };
                db.enqueue_outbox_job_with_status(&statera_store::transports::NewOutboxJob {
                    company_id: cid, channel: ch.as_str(), contact_id: outbox_contact_id,
                    thread_key: &outbox_thread_key,
                    destination: &dest, subject: &eff_subject, payload_json: &payload.to_string(),
                    idempotency_key: &idem, max_attempts: 4,
                }, init_status, init_note)?;
            }
            Ok((r, safe_draft, accepted))
        })
    }) {
        Ok((r, safe_draft, accepted)) => {
            let label = if safe_draft { "Safe draft saved" } else { "Reply" };
            st.emit_for(cid, "inbox", &format!("{label} on {} for contact #{}", ch.as_str(), b.contact_id));
            let err_msg = if accepted { "" } else { r.reason.as_str() };
            (StatusCode::OK, Json(json!({ "ok": accepted, "sent": r.sent, "safe_draft": safe_draft, "error": err_msg, "result": r }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SnippetBody {
    pub title: String,
    #[serde(default = "default_all")]
    pub channel: String,
    pub body: String,
}

fn default_all() -> String {
    "All".to_owned()
}

pub async fn api_v2_create_snippet(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SnippetBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company inbox snippets") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.upsert_inbox_snippet(cid, b.title.trim(), b.channel.trim(), b.body.trim()))
    {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "snippet": row }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ContactCreateBody {
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub source_utm: String,
    #[serde(default)]
    pub global_dnd: bool,
    #[serde(default)]
    pub promo_consent: bool,
    #[serde(default = "default_score")]
    pub lead_score: u64,
    #[serde(default = "default_segment")]
    pub segment: String,
    #[serde(default)]
    pub company_name: String,
    #[serde(default = "default_venue")]
    pub preferred_venue: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
}

fn default_score() -> u64 {
    60
}
fn default_segment() -> String {
    "Lead".to_owned()
}
fn default_venue() -> String {
    String::new()
}

pub async fn api_v2_create_contact(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ContactCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM contacts") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        db.run_atomic_tx("create_contact", |db| {
            let row = db.upsert_crm_contact(cid, b.name.trim(), b.email.trim(), b.phone.trim(), b.source_utm.trim(), None)?;
            if b.global_dnd {
                db.set_contact_dnd(row.id, true, DndStatus::Permanent, DndStatus::Permanent, DndStatus::Permanent)?;
            }
            if b.promo_consent && !b.global_dnd {
                db.record_crm_consent(row.id, Channel::Email, ConsentBasis::Consent, true, "v2-ui-opt-in")?;
                db.record_crm_consent(row.id, Channel::Whatsapp, ConsentBasis::Consent, true, "v2-ui-opt-in")?;
            }
            if !b.tags.is_empty() {
                db.update_contact_tags(cid, row.id, &b.tags)?;
            }
            db.upsert_contact_meta(&ContactMetaRow {
                contact_id: row.id, lead_score: b.lead_score, segment: b.segment,
                company_name: b.company_name, preferred_venue: b.preferred_venue,
                notes: b.notes, custom_fields_json: "{}".to_owned(),
            })?;
            Ok(row)
        })
    });
    match res {
        Ok(row) => {
            st.emit_for(cid, "contacts", &format!("Created contact #{}", row.id));
            (StatusCode::OK, Json(json!({ "ok": true, "contact": row }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ContactMetaBody {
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

pub async fn api_v2_update_contact_meta(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<ContactMetaBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM contact metadata") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        db.run_atomic_tx("update_contact_meta", |db| {
            if db.get_crm_contact(id)?.company_id != cid {
                return Err(statera_store::db::StoreError::NotFound(format!("contact #{id}")));
            }
            if let Some(tags) = b.tags {
                db.update_contact_tags(cid, id, &tags)?;
            }
            if let Some(dnd) = b.global_dnd {
                let st_dnd = if dnd { DndStatus::Permanent } else { DndStatus::Inactive };
                db.set_contact_dnd(id, dnd, st_dnd, st_dnd, st_dnd)?;
            }
            let existing = db.list_contact_metas()?.into_iter().find(|m| m.contact_id == id);
            let merged = ContactMetaRow {
                contact_id: id,
                lead_score: b.lead_score.unwrap_or_else(|| existing.as_ref().map_or(60, |m| m.lead_score)),
                segment: b.segment.unwrap_or_else(|| existing.as_ref().map_or_else(|| "Lead".to_owned(), |m| m.segment.clone())),
                company_name: b.company_name.unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.company_name.clone())),
                preferred_venue: b.preferred_venue.unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.preferred_venue.clone())),
                notes: b.notes.unwrap_or_else(|| existing.as_ref().map_or_else(String::new, |m| m.notes.clone())),
                custom_fields_json: existing.map_or_else(|| "{}".to_owned(), |m| m.custom_fields_json),
            };
            db.upsert_contact_meta(&merged)?;
            Ok(merged)
        })
    });
    match res {
        Ok(merged) => (StatusCode::OK, Json(json!({ "ok": true, "meta": merged }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct OppCreateBody {
    pub contact_id: u64,
    #[serde(default = "default_pipeline")]
    pub pipeline_name: String,
    #[serde(default = "default_stage")]
    pub stage_name: String,
    pub title: String,
    pub monetary_value_minor: u64,
}

fn default_pipeline() -> String {
    "Main Pipeline".to_owned()
}
fn default_stage() -> String {
    "New".to_owned()
}

pub async fn api_v2_create_opp(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<OppCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM opportunities") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        let o = db.create_crm_opportunity(&NewOpportunity {
            company_id: cid,
            contact_id: b.contact_id,
            pipeline_name: &b.pipeline_name,
            stage_name: &b.stage_name,
            title: b.title.trim(),
            monetary_value_minor: b.monetary_value_minor,
            vendor_id: None,
        })?;
        let _ = db.add_chatter(
            cid,
            "deal",
            o.id,
            "system",
            "Statera",
            &format!("Deal created in stage '{}'", o.stage_name),
            "",
        );
        Ok(o)
    });
    match res {
        Ok(o) => {
            st.emit_for(cid, "pipeline", &format!("Created deal {}", o.title));
            (StatusCode::OK, Json(json!({ "ok": true, "opportunity": o }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct OppStageBody {
    pub stage_name: String,
    #[serde(default)]
    pub status: Option<String>,
}

pub async fn api_v2_move_opp_stage(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<OppStageBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM opportunities") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        let o = db.update_crm_opportunity_stage(cid, id, b.stage_name.trim(), b.status.as_deref())?;
        let _ = db.fire_event_workflows(cid, "stage_changed", Some(o.contact_id));
        if b.status.as_deref() == Some("won") || b.stage_name.eq_ignore_ascii_case("gewonnen") {
            let _ = db.fire_event_workflows(cid, "deal_won", Some(o.contact_id));
            let _ = db.fire_omarchy_workflows_for_event(
                cid,
                "deal.stage.won",
                &json!({ "stage": "won", "opportunity_id": o.id, "contact_id": o.contact_id, "title": o.title, "value_minor": o.monetary_value_minor }),
            );
        }
        Ok(o)
    });
    match res {
        Ok(o) => {
            st.emit_for(cid, "pipeline", &format!("Moved deal #{id} -> {}", o.stage_name));
            (StatusCode::OK, Json(json!({ "ok": true, "opportunity": o }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_convert_opp(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "deal-to-order conversion") { return resp; }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        db.run_atomic_tx("convert_opportunity", |db| {
            let ord = db.convert_opportunity_to_order_for_company(cid, id, 1, 1, 1900)?;
            db.update_crm_opportunity_stage(cid, id, "Gewonnen", Some("won"))?;
            db.add_chatter(
                cid,
                "deal",
                id,
                "system",
                "Statera",
                &format!("Converted to Sales Order {}", ord.reference),
                "",
            )?;
            Ok(ord)
        })
    });
    match res {
        Ok(ord) => {
            st.emit_for(cid, "pipeline", &format!("Converted deal #{id} -> order {}", ord.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "order": ord }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_list_chatter(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath((record_type, record_id)): AxumPath<(String, u64)>) -> impl IntoResponse {
    let allow_booking_floor = record_type == "booking"
        && matches!(session.role, statera_core::banking::Role::HostDesk | statera_core::banking::Role::KitchenKds);
    if !allow_booking_floor && let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) {
        return resp;
    }
    let cid = session.active_company_id;
    if !session.allowed_venues.is_empty() && record_type != "booking"
        && let Err(resp) = deny_venue_scoped(&session, "company CRM chatter")
    {
        return resp;
    }
    match st.pool.read(|db| {
        if !session.allowed_venues.is_empty() {
            let bk = db
                .list_banquet_bookings(cid)?
                .into_iter()
                .find(|x| x.id == record_id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("booking #{record_id}")))?;
            crate::web::auth::check_venue_store(&session, &bk.venue_name)?;
        }
        db.list_chatter(cid, &record_type, record_id)
    }) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "items": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ChatterAddBody {
    #[serde(default = "default_note")] pub kind: String,
    pub body: String,
    #[serde(default)] pub due_date: String,
}

fn default_note() -> String { "note".to_owned() }

pub async fn api_v2_add_chatter(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath((record_type, record_id)): AxumPath<(String, u64)>, Json(b): Json<ChatterAddBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    let cid = session.active_company_id;
    if !session.allowed_venues.is_empty() && record_type != "booking"
        && let Err(resp) = deny_venue_scoped(&session, "company CRM chatter") { return resp; }
    let author = session.user_email.clone();
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let bk = db.list_banquet_bookings(cid)?.into_iter().find(|x| x.id == record_id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("booking #{record_id}")))?;
            crate::web::auth::check_venue_store(&session, &bk.venue_name)?;
        }
        db.add_chatter(cid, &record_type, record_id, &b.kind, &author, b.body.trim(), b.due_date.trim())
    }) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "item": row }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_toggle_chatter(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company chatter tasks") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.toggle_chatter_done(cid, id)) {
        Ok(done) => (StatusCode::OK, Json(json!({ "ok": true, "done": done }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

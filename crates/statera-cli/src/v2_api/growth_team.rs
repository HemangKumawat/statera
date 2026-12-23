//! v2 Workflows, Reputation, Trigger Links, Ad Spend, CAPI, Public Enquiry, Team & Snapshots.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::{AdDestination, SixChannel};
use statera_core::banking::{Action, Role};
use statera_core::growth::{Channel, hospitality_snapshot_preset};
use statera_store::slice6::NewOpportunity;
use statera_store::slice7::CapiDispatchRequest;
use statera_store::slice9::{ContactMetaRow, NewBanquetBooking};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, store_err_response};

#[derive(Debug, Deserialize)]
pub struct WorkflowCreateBody {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub trigger_event: String,
    #[serde(default)]
    pub condition_summary: String,
    #[serde(default = "default_steps")]
    pub steps_json: String,
}

fn default_steps() -> String {
    "[]".to_owned()
}

pub async fn api_v2_create_workflow(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<WorkflowCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM workflows") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_workflow_rule(
            cid,
            b.name.trim(),
            b.description.trim(),
            b.trigger_event.trim(),
            b.condition_summary.trim(),
            &b.steps_json,
            true,
        )
    }) {
        Ok(rule) => (StatusCode::OK, Json(json!({ "ok": true, "workflow": rule }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_toggle_workflow(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM workflows") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.toggle_workflow_rule(cid, id)) {
        Ok(active) => (StatusCode::OK, Json(json!({ "ok": true, "active": active }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct WorkflowRunBody {
    #[serde(default)]
    pub contact_id: Option<u64>,
}

pub async fn api_v2_run_workflow(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<WorkflowRunBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CRM workflows") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.execute_workflow_rule(cid, id, b.contact_id))
    {
        Ok(run) => (StatusCode::OK, Json(json!({ "ok": true, "run": run }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ReviewRequestBody {
    pub contact_id: u64,
    #[serde(default = "default_whatsapp")]
    pub channel: String,
    #[serde(default = "default_src_doc")]
    pub source_doc: String,
}

fn default_whatsapp() -> String {
    "whatsapp".to_owned()
}
fn default_src_doc() -> String {
    "manual-review-invite".to_owned()
}

pub async fn api_v2_request_review(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ReviewRequestBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company review requests") { return resp; }
    let ch = match b.channel.trim().to_ascii_lowercase().as_str() {
        "email" => Channel::Email,
        "sms" => Channel::Sms,
        _ => Channel::Whatsapp,
    };
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        if db.get_crm_contact(b.contact_id)?.company_id != cid {
            return Err(statera_store::db::StoreError::NotFound(format!("contact #{}", b.contact_id)));
        }
        db.request_review_for_source(b.contact_id, ch, &b.source_doc)
    }) {
        Ok(res) => {
            let err_msg = if res.created { String::new() } else if res.reason == "blocked_by_dnd" { "Cannot queue review invite: contact has Do-Not-Contact (DND) active".to_owned() } else if res.reason == "missing_explicit_consent" { "Cannot queue review invite: contact has no explicit § 7 UWG / DSGVO opt-in consent for this channel".to_owned() } else if res.reason == "duplicate_source_blocked" { "A review invite was already queued for this record".to_owned() } else { res.reason.replace('_', " ") };
            (StatusCode::OK, Json(json!({ "ok": res.created, "error": err_msg, "result": res }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct LinkCreateBody {
    pub slug: String,
    pub name: String,
    pub target_url: String,
}

pub async fn api_v2_create_link(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<LinkCreateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company trigger links") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.create_trigger_link(cid, b.slug.trim(), b.name.trim(), b.target_url.trim()))
    {
        Ok(l) => (StatusCode::OK, Json(json!({ "ok": true, "link": l }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct AdSpendBody {
    pub platform: String,
    pub campaign: String,
    pub spend_minor: u64,
    #[serde(default)]
    pub period_ym: String,
}

pub async fn api_v2_record_ad_spend(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AdSpendBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company ad spend") { return resp; }
    let cid = session.active_company_id;
    let ym = if b.period_ym.trim().is_empty() {
        let (y, m, _) = statera_store::slice9::berlin_today_ymd();
        format!("{y:04}-{m:02}")
    } else {
        b.period_ym
    };
    match st
        .pool
        .write(|db| db.record_ad_spend(cid, b.platform.trim(), b.campaign.trim(), b.spend_minor, &ym))
    {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CapiQueueBody {
    pub contact_id: u64,
    pub destination: String,
    pub event_name: String,
    pub event_id: String,
    pub source_doc: String,
    pub revenue_minor: u64,
}

pub async fn api_v2_queue_capi(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CapiQueueBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CAPI conversion queue") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let src = b.source_doc.trim();
        let source_posted = if b.revenue_minor == 0 || src.is_empty() {
            false
        } else {
            let inv_ok = db.list_sales_orders(cid)?.iter().any(|o| o.reference == src && o.invoiced && b.revenue_minor <= o.gross_total_minor);
            let is_skr04 = db.company_is_skr04(cid)?;
            let is_rev_acct = |aid: u64| if is_skr04 { (4000..=4999).contains(&aid) } else { (8000..=8999).contains(&aid) };
            let gl_ok = db.list_journal_moves(cid)?.iter().any(|m| {
                m.reference == src
                    && m.state == statera_core::ledger::MoveState::Posted
                    && m.lines.iter().any(|l| l.credit > 0 && is_rev_acct(l.account_id))
                    && b.revenue_minor <= m.lines.iter().map(|l| l.debit).fold(0_u64, u64::saturating_add)
            });
            inv_ok || gl_ok
        };
        db.queue_capi_conversion(&CapiDispatchRequest {
            company_id: cid,
            contact_id: b.contact_id,
            destination: AdDestination::parse(&b.destination),
            event_name: b.event_name,
            event_id: b.event_id,
            source_doc: b.source_doc,
            requires_posted_revenue: b.revenue_minor > 0,
            source_posted,
            revenue_minor: b.revenue_minor,
        })
    }) {
        Ok(row) => (StatusCode::OK, Json(json!({ "ok": true, "outbox": row }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PublicEnquiryBody {
    #[serde(default)]
    pub company_id: Option<u64>,
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub phone: String,
    pub venue_name: String,
    pub room_name: String,
    pub event_type: String,
    pub guests: u64,
    pub event_date: String,
    #[serde(default)]
    pub slot_start: String,
    #[serde(default)]
    pub slot_end: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub utm_source: String,
    #[serde(default)]
    pub dsgvo_consent: bool,
}

pub async fn api_v2_public_enquiry(
    State(st): State<AppState>,
    Json(b): Json<PublicEnquiryBody>,
) -> impl IntoResponse {
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, 1, &["inbox-crm", "banquet-events", "growth-automation"]) {
        return r;
    }
    if b.guests == 0 || b.guests > 50_000 {
        return crate::web::auth::json_err(StatusCode::BAD_REQUEST, "guests must be between 1 and 50,000");
    }
    // Public portal intake is pinned to primary tenant 1 (never trust attacker-supplied company_id).
    let cid = 1u64;
    let utm = if b.utm_source.trim().is_empty() {
        "website-banquet-form"
    } else {
        b.utm_source.trim()
    };
    let res = st.pool.write(|db| {
        let has_inbox = db.is_module_enabled(cid, "inbox-crm")?;
        let has_banquet = db.is_module_enabled(cid, "banquet-events")?;
        let has_growth = db.is_module_enabled(cid, "growth-automation")?;
        if !has_banquet && !has_inbox && !has_growth {
            return Err(statera_store::db::StoreError::Forbidden(
                "Banquet and CRM enquiry modules are disabled for this workspace.".to_owned(),
            ));
        }
        let contact_opt = if has_inbox || has_growth {
            let (contact, is_new) = db.find_or_create_public_crm_contact(cid, b.name.trim(), b.email.trim(), b.phone.trim(), utm)?;
            if is_new {
                db.upsert_contact_meta(&ContactMetaRow {
                    contact_id: contact.id,
                    lead_score: 78,
                    segment: b.event_type.clone(),
                    company_name: String::new(),
                    preferred_venue: b.venue_name.clone(),
                    notes: b.message.clone(),
                    custom_fields_json: json!({ "guests": b.guests, "requested_date": b.event_date }).to_string(),
                })?;
            }
            Some(contact)
        } else {
            None
        };
        let est_minor = b.guests.max(20).saturating_mul(8500);
        let title = format!("{} {} ({}p)", b.event_type, b.name.trim(), b.guests);
        let opp = if has_inbox && let Some(ref contact) = contact_opt {
            db.create_crm_opportunity(&NewOpportunity {
                company_id: cid,
                contact_id: contact.id,
                pipeline_name: "Events & Banquets",
                stage_name: "Anfrage",
                title: &title,
                monetary_value_minor: est_minor,
                vendor_id: None,
            })
            .ok()
        } else {
            None
        };
        let s_t = if b.slot_start.trim().is_empty() { "14:00" } else { b.slot_start.trim() };
        let e_t = if b.slot_end.trim().is_empty() { "22:00" } else { b.slot_end.trim() };
        let booking = if has_banquet {
            db.create_banquet_booking(
                cid,
                &NewBanquetBooking {
                    venue_name: b.venue_name.clone(), room_name: b.room_name.clone(), title: title.clone(),
                    contact_id: contact_opt.as_ref().map(|c| c.id), opportunity_id: opp.as_ref().map(|o| o.id),
                    contact_name: contact_opt.as_ref().map_or_else(|| b.name.trim().to_owned(), |c| c.name.clone()),
                    event_type: b.event_type.clone(), guests: b.guests,
                    occ_from: format!("{}T{s_t}", b.event_date.trim()), occ_until: format!("{}T{e_t}", b.event_date.trim()),
                    event_start: format!("{}T{s_t}", b.event_date.trim()), event_end: format!("{}T{e_t}", b.event_date.trim()),
                    state: "anfrage".to_owned(), option_expires_at: String::new(), notes: b.message.clone(),
                },
            )
            .ok()
        } else {
            None
        };
        if has_inbox && let Some(ref contact) = contact_opt {
            db.ingest_inbox_message(
                cid,
                contact.id,
                SixChannel::Email,
                "inbound",
                &format!(
                    "Neue Bankettanfrage ({}, {} · {} Gäste am {}): {}",
                    b.venue_name, b.room_name, b.guests, b.event_date, b.message
                ),
                "public-banquet-form",
            )?;
            if b.dsgvo_consent && !db.has_explicit_consent(contact.id, Channel::Email)? {
                // UWG § 7 Double-Opt-In: enqueue AFTER inbound message ingest so DOI is never retired.
                db.initiate_double_opt_in(contact.id, Channel::Email, "banquet-form-opt-in")?;
            }
        }
        let auto_runs = if has_growth {
            db.fire_event_workflows(cid, "banquet_enquiry", contact_opt.as_ref().map(|c| c.id))
        } else {
            Vec::new()
        };
        if has_banquet {
            let _ = db.fire_omarchy_workflows_for_event(
                cid,
                "banquet.enquiry.received",
                &json!({ "contact_id": contact_opt.as_ref().map(|c| c.id), "venue": b.venue_name, "room": b.room_name, "guests": b.guests, "event_date": b.event_date }),
            );
        }
        Ok((booking.is_some(), auto_runs.len(), has_banquet, has_inbox))
    });
    match res {
        Ok((booking_received, runs_count, has_banquet, has_inbox)) => {
            if has_banquet {
                st.emit_for_venue(cid, &b.venue_name, "banquet", &format!("New public banquet enquiry received ({runs_count} workflow runs)"));
            } else if has_inbox {
                st.emit_for_venue(cid, &b.venue_name, "inbox", &format!("New public enquiry received ({runs_count} workflow runs)"));
            }
            // Zero CRM PII returned to unauthenticated callers.
            (StatusCode::OK, Json(json!({ "ok": true, "submitted": true, "booking_received": booking_received }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct EmployeeBody {
    pub name: String,
    pub role: String,
    pub venue_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default = "default_rate")]
    pub hourly_rate_minor: u64,
}
fn default_rate() -> u64 { 1850 }

pub async fn api_v2_add_employee(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<EmployeeBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &b.venue_name) { return resp; }
    let (cid, allowed_venues) = (session.active_company_id, session.allowed_venues);
    match st.pool.write(|db| {
        if !allowed_venues.is_empty()
            && let Some(emp) = db.list_staff_employees(cid)?.into_iter().find(|e| e.name.eq_ignore_ascii_case(b.name.trim()))
            && !allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(emp.venue_name.trim()))
        {
            return Err(statera_store::db::StoreError::Forbidden(format!("Staff account is not permitted to modify employee in venue '{}'", emp.venue_name)));
        }
        db.upsert_staff_employee(cid, b.name.trim(), b.role.trim(), b.venue_name.trim(), b.email.trim(), b.hourly_rate_minor)
    }) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_clock_employee(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::RingPos, false) { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let venue = db.get_staff_employee_venue(cid, id)?;
            crate::web::auth::check_venue_store(&session, &venue)?;
        }
        db.clock_staff_attendance(cid, id)
    }) {
        Ok(checked_in) => (StatusCode::OK, Json(json!({ "ok": true, "checked_in": checked_in }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ShiftBody {
    #[serde(default)] pub employee_id: Option<u64>,
    pub venue_name: String, pub role: String, pub shift_date: String,
    pub start_time: String, pub end_time: String,
    #[serde(default)] pub notes: String,
}

pub async fn api_v2_create_shift(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<ShiftBody>) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return crate::web::auth::json_err(StatusCode::FORBIDDEN, "Only Owner or Manager may create HR shifts");
    }
    if let Err(resp) = crate::web::auth::enforce_venue_access(&session, &b.venue_name) { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() && let Some(eid) = b.employee_id {
            let venue = db.get_staff_employee_venue(cid, eid)?;
            crate::web::auth::check_venue_store(&session, &venue)?;
        }
        db.create_staff_shift(cid, b.employee_id, b.venue_name.trim(), b.role.trim(), b.shift_date.trim(), b.start_time.trim(), b.end_time.trim(), b.notes.trim())
    }) {
        Ok(id) => (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PolicyCheckBody {
    pub role: String,
    pub action: String,
    #[serde(default)]
    pub passkey_verified: bool,
}

pub async fn api_v2_policy_check(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<PolicyCheckBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_betriebspruefer(&session, "policy simulator audit writes") { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company policy audit logs") { return resp; }
    let cid = session.active_company_id;
    let role = Role::parse(&b.role).unwrap_or(Role::WaiterPos);
    let action = Action::parse(&b.action).unwrap_or(Action::ReadLedger);
    if !matches!(session.role, Role::Owner | Role::Manager) {
        let dec = statera_core::banking::eval_role_policy(role, action, b.passkey_verified);
        return (StatusCode::OK, Json(json!({ "ok": true, "result": { "role": role.as_str(), "action": action.as_str(), "decision": format!("{dec:?}").to_ascii_lowercase(), "logged": false } }))).into_response();
    }
    match st.pool.write(|db| db.evaluate_and_log_policy(cid, role, action, b.passkey_verified)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_apply_snapshot(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company vertical snapshots") { return resp; }
    let cid = session.active_company_id;
    let spec = hospitality_snapshot_preset();
    match st.pool.write(|db| db.apply_vertical_snapshot(cid, &spec, 0, true)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

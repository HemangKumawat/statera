//! v3 Workflow Step Editor, Project Tasks, DSGVO Campaigns (`D9`) & Hosted Custom Forms.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::SixChannel;
use statera_core::banking::{Action, Role};
use statera_store::slice6::NewOpportunity;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, enforce_venue_access, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct WorkflowStepsBody {
    #[serde(default)]
    pub description: String,
    pub trigger_event: String,
    #[serde(default)]
    pub condition_summary: String,
    pub steps_json: String,
}

pub async fn api_v3_update_workflow_steps(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<WorkflowStepsBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company workflow steps") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.update_workflow_rule_steps(
            cid,
            id,
            &b.description,
            &b.trigger_event,
            &b.condition_summary,
            &b.steps_json,
        )
    }) {
        Ok(rule) => {
            st.emit_for(cid, "workflows", &format!("Updated steps for workflow {}", rule.name));
            (StatusCode::OK, Json(json!({ "ok": true, "workflow": rule }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ProjectTaskBody {
    #[serde(default = "default_proj")]
    pub project_name: String,
    #[serde(default = "default_venue")]
    pub venue_name: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_assignee")]
    pub assignee: String,
    #[serde(default = "default_prio")]
    pub priority: String,
    #[serde(default)]
    pub due_date: String,
    #[serde(default)]
    pub linked_booking_id: Option<u64>,
}

fn default_proj() -> String {
    "Event Checklists".to_owned()
}
fn default_venue() -> String {
    "Main Venue".to_owned()
}
fn default_assignee() -> String {
    "Team".to_owned()
}
fn default_prio() -> String {
    "normal".to_owned()
}

pub async fn api_v3_create_project_task(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ProjectTaskBody>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from workspace project tasks");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) {
        return resp;
    }
    let cid = session.active_company_id;
    let due = if b.due_date.trim().is_empty() {
        Utc::now().format("%Y-%m-%d").to_string()
    } else {
        b.due_date
    };
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty()
            && let Some(bk_id) = b.linked_booking_id
        {
            let bk = db
                .list_banquet_bookings(cid)?
                .into_iter()
                .find(|x| x.id == bk_id)
                .ok_or_else(|| {
                    statera_store::db::StoreError::NotFound(format!("booking #{bk_id}"))
                })?;
            crate::web::auth::check_venue_store(&session, &bk.venue_name)?;
        }
        db.create_project_task(
            cid,
            &b.project_name,
            &b.venue_name,
            &b.title,
            &b.description,
            &b.assignee,
            &b.priority,
            &due,
            b.linked_booking_id,
        )
    }) {
        Ok(task) => {
            st.emit_for_venue(cid, &task.venue_name, "projects", &format!("Created task: {}", task.title));
            (StatusCode::OK, Json(json!({ "ok": true, "task": task }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TaskStageBody {
    pub stage: String,
}

pub async fn api_v3_move_project_task(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<TaskStageBody>,
) -> impl IntoResponse {
    if session.role == Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from workspace project tasks");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        let t = db
            .list_project_tasks(cid)?
            .into_iter()
            .find(|x| x.id == id)
            .ok_or_else(|| {
                statera_store::db::StoreError::NotFound(format!("project task #{id}"))
            })?;
        if !session.allowed_venues.is_empty() {
            crate::web::auth::check_venue_store(&session, &t.venue_name)?;
        }
        db.move_project_task(cid, id, b.stage.trim())?;
        let _ = db.fire_omarchy_workflows_for_event(
            cid,
            "task.stage_changed",
            &json!({ "task_id": id, "stage": b.stage.trim() }),
        );
        Ok(t.venue_name)
    }) {
        Ok(vname) => {
            st.emit_for_venue(cid, &vname, "projects", &format!("Moved task #{id} -> {}", b.stage.trim()));
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CampaignBody {
    pub name: String,
    #[serde(default = "default_email_ch")]
    pub channel: String,
    #[serde(default = "default_all_seg")]
    pub segment: String,
    pub subject: String,
    pub body: String,
}

fn default_email_ch() -> String {
    "email".to_owned()
}
fn default_all_seg() -> String {
    "all".to_owned()
}

pub async fn api_v3_create_campaign(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CampaignBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company marketing campaigns") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_and_send_campaign(cid, &b.name, &b.channel, &b.segment, &b.subject, &b.body)
    }) {
        Ok(camp) => {
            st.emit_for(cid, 
                "marketing",
                &format!(
                    "Campaign '{}': {} queued, {} blocked",
                    camp.name, camp.sent_count, camp.blocked_dnd_count
                ),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "campaign": camp }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CustomFormBody {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub fields_json: String,
}

pub async fn api_v3_upsert_form(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CustomFormBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company hosted forms") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_custom_form(cid, &b.slug, &b.title, &b.description, &b.fields_json)
    }) {
        Ok(form) => {
            st.emit_for(cid, "marketing", &format!("Saved hosted form /forms/{}", form.slug));
            (StatusCode::OK, Json(json!({ "ok": true, "company_id": form.company_id, "form": form }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_public_get_form(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    let Ok(Some(form)) = st.pool.read(|db| db.get_custom_form_by_slug(&slug)) else {
        return json_err(StatusCode::NOT_FOUND, "Form not found");
    };
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, form.company_id, "growth-automation") {
        return r;
    }
    (StatusCode::OK, Json(json!({ "ok": true, "company_id": form.company_id, "form": form }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct CustomFormSubmitBody {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub answers: serde_json::Value,
}

pub async fn api_v3_public_submit_form(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
    Json(b): Json<CustomFormSubmitBody>,
) -> impl IntoResponse {
    let name = if b.name.trim().is_empty() {
        "Form Visitor".to_owned()
    } else {
        b.name.trim().to_owned()
    };
    let res = st.pool.write(|db| {
        let form = db
            .get_custom_form_by_slug(&slug)?
            .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("form {slug}")))?;
        let form_cid = form.company_id;
        if !db.is_module_enabled(form_cid, "growth-automation")? {
            return Err(statera_store::db::StoreError::Forbidden(
                "Module 'growth-automation' is disabled for this workspace.".to_owned(),
            ));
        }
        db.increment_form_submissions(&slug)?;
        let contact = db.find_or_insert_public_crm_contact(form_cid, &name, b.email.trim(), b.phone.trim(), &format!("form:{slug}"), None)?;
        if db.is_module_enabled(form_cid, "inbox-crm")? {
            db.ingest_inbox_message(
                form_cid,
                contact.id,
                SixChannel::Email,
                "inbound",
                &format!("Form /{slug} submission: {}", b.answers),
                &format!("form-{slug}"),
            )?;
            db.create_crm_opportunity(&NewOpportunity {
                company_id: form_cid,
                contact_id: contact.id,
                pipeline_name: "Events & Banquets",
                stage_name: "Anfrage",
                title: &format!("Form [{slug}] — {name}"),
                monetary_value_minor: 250_000,
                vendor_id: None,
            })?;
        }
        let _ = db.fire_event_workflows(form_cid, "banquet_enquiry", Some(contact.id));
        Ok(form_cid)
    });
    match res {
        Ok(form_cid) => {
            st.emit_for(form_cid, "marketing", &format!("New submission on /forms/{slug}"));
            // Never return existing CRM contact PII on an unauthenticated public form submission.
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "slug": slug, "submitted": true })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct EnrollDagBody {
    pub contact_id: u64,
    #[serde(default = "default_vars")]
    pub vars_json: String,
}

fn default_vars() -> String {
    "{}".to_owned()
}

pub async fn api_v3_enroll_workflow_dag(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(rule_id): AxumPath<u64>,
    Json(b): Json<EnrollDagBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company workflow DAG enrollments") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.enroll_workflow_dag(cid, rule_id, b.contact_id, &b.vars_json, None)
    }) {
        Ok(enrollment) => {
            st.emit_for(cid, 
                "workflows",
                &format!("Enrolled contact #{} in DAG rule #{rule_id} -> {}", b.contact_id, enrollment.status),
            );
            (StatusCode::OK, Json(json!({ "ok": true, "enrollment": enrollment }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_workflow_enrollments(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "CRM workflow enrollments") { return resp; }
    match st
        .pool
        .read(|db| db.list_workflow_enrollments(session.active_company_id))
    {
        Ok(enrollments) => {
            (StatusCode::OK, Json(json!({ "ok": true, "enrollments": enrollments }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_process_workflow_timers(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company workflow timers") { return resp; }
    let cid = session.active_company_id;
    match st
        .pool
        .write(|db| db.process_due_workflow_timers_scoped(Some(cid), 100, None))
    {
        Ok(resumed) => {
            (StatusCode::OK, Json(json!({ "ok": true, "resumed": resumed }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

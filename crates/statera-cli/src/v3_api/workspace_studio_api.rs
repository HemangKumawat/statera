//! Module-gated REST v3 API for the optional Ring-1 `workspace-studio` plugin.
//!
//! Every route returns 403 when the module is off, and blocks `TaxAdvisor` / `Betriebspruefer`
//! through `deny_external_fiscal`. Admin-only mutations are refused again by `allow_studio_action`.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role};
use statera_store::auth::AuthenticatedSession;
use statera_store::db::StoreError;
use statera_store::workspace_studio_store::{
    WsAssignSteward, WsBaselineReaction, WsDecideSteward, WsEnrollSteward,
};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_external_fiscal, enforce_cedar, json_err, store_err_response,
};

pub fn workspace_studio_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v3/workspace-studio/overview", get(api_overview))
        .route("/api/v3/workspace-studio/drive-guide", get(api_drive_guide))
        .route("/api/v3/workspace-studio/baseline/react", post(api_react))
        .route("/api/v3/workspace-studio/stewards/enroll", post(api_enroll))
        .route("/api/v3/workspace-studio/stewards/decide", post(api_decide))
        .route("/api/v3/workspace-studio/stewards/assign", post(api_assign))
        .route("/api/v3/workspace-studio/snapshot/sync", post(api_sync))
}

fn require_workspace(
    st: &AppState,
    session: &AuthenticatedSession,
    write: bool,
) -> Result<(u64, bool), Response> {
    deny_external_fiscal(session, "Workspace Studio")?;
    crate::web::auth::deny_venue_scoped(session, "Workspace Studio")?;
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Workspace Studio requires an organization member (Owner or Manager)",
        ));
    }
    let action = if write {
        Action::EditCrm
    } else {
        Action::ExportPii
    };
    enforce_cedar(session, action, false)?;
    let cid = session.active_company_id;
    match st
        .pool
        .read(|db| db.is_module_enabled(cid, "workspace-studio"))
    {
        Ok(true) => Ok((cid, session.role == Role::Owner)),
        Ok(false) => Err(json_err(
            StatusCode::FORBIDDEN,
            "Module 'workspace-studio' is not installed for this company (install it in App Store)",
        )),
        Err(e) => Err(store_err_response(&e)),
    }
}

fn finish(res: Result<Value, StoreError>) -> Response {
    match res {
        Ok(mut body) => {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("ok".to_owned(), Value::Bool(true));
            }
            (StatusCode::OK, Json(body)).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct PrivacyQuery {
    #[serde(default)]
    privacy: u8,
}

async fn api_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<PrivacyQuery>,
) -> Response {
    let (cid, is_admin) = match require_workspace(&st, &session, false) {
        Ok(v) => v,
        Err(r) => return r,
    };
    finish(
        st.pool
            .read(|db| db.ws_get_overview(cid, is_admin, q.privacy != 0)),
    )
}

async fn api_drive_guide(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<PrivacyQuery>,
) -> Response {
    let (cid, _) = match require_workspace(&st, &session, false) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let privacy = q.privacy != 0;
    match st.pool.read(|db| db.ws_render_drive_guide(cid, privacy)) {
        Ok(markdown) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "markdown": markdown, "privacy": privacy })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct ReactBody {
    pillar_id: String,
    action: String,
    #[serde(default)]
    custom_practice: String,
    #[serde(default)]
    note: String,
}

async fn api_react(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ReactBody>,
) -> Response {
    let (cid, is_admin) = match require_workspace(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let email = session.user_email;
    let res = st.pool.write(|db| {
        db.ws_react_baseline(
            cid,
            is_admin,
            &WsBaselineReaction {
                pillar_id: &b.pillar_id,
                actor_email: &email,
                action: &b.action,
                custom_practice: &b.custom_practice,
                note: &b.note,
            },
        )
    });
    if res.is_ok() {
        st.emit_for(
            cid,
            "workspace",
            &format!("Baseline {} on {}", b.action, b.pillar_id),
        );
    }
    finish(res)
}

#[derive(Debug, Deserialize)]
struct EnrollBody {
    tool_id: String,
    #[serde(default)]
    applicant_name: String,
    #[serde(default)]
    applicant_email: String,
    #[serde(default)]
    role_title: String,
    #[serde(default)]
    note: String,
}

async fn api_enroll(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<EnrollBody>,
) -> Response {
    let (cid, is_admin) = match require_workspace(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let email = if b.applicant_email.trim().is_empty() {
        session.user_email
    } else {
        b.applicant_email
    };
    let name = if b.applicant_name.trim().is_empty() {
        email
            .split_once('@')
            .map_or("Volunteer", |(local, _)| local)
            .to_owned()
    } else {
        b.applicant_name
    };
    let res = st.pool.write(|db| {
        let out = db.ws_enroll_steward(
            cid,
            is_admin,
            &WsEnrollSteward {
                tool_id: &b.tool_id,
                applicant_name: &name,
                applicant_email: &email,
                role_title: &b.role_title,
                note: &b.note,
            },
        )?;
        if db.is_module_enabled(cid, "decision-inbox").unwrap_or(false) {
            let dedupe = format!("steward-enroll:{}:{}", b.tool_id, email.to_ascii_lowercase());
            let title = format!("Approve {} as steward for {}", name, b.tool_id);
            let why = if b.note.trim().is_empty() {
                format!("{name} ({email}) volunteered to steward {} in Workspace Studio.", b.tool_id)
            } else {
                format!("{name} ({email}) volunteered for {}: {}", b.tool_id, b.note.trim())
            };
            let consequence = format!(
                "Grants {} steward contact listing for {} in the Master Volunteer Drive Guide.",
                name, b.tool_id
            );
            let mut prop = statera_store::decision_inbox_store::ProposeDecisionInput::new(
                "steward_enroll",
                &dedupe,
                &title,
                &why,
                &consequence,
            );
            prop.undo_class = "local";
            prop.draft_verb = "set_role";
            prop.requester_key = &email;
            prop.topic_key = &b.tool_id;
            prop.rollback_text = "Admin can reassign or remove the steward anytime in Workspace Studio.";
            prop.org_shared = true;
            prop.marks.privilege = true;
            let _ = db.di_propose(cid, session.user_id, &prop);
        }
        Ok(out)
    });
    if res.is_ok() {
        st.emit_for(
            cid,
            "workspace",
            &format!("Steward enrollment for {}", b.tool_id),
        );
    }
    finish(res)
}

#[derive(Debug, Deserialize)]
struct DecideBody {
    tool_id: String,
    applicant_email: String,
    decision: String,
}

async fn api_decide(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<DecideBody>,
) -> Response {
    let (cid, is_admin) = match require_workspace(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let admin = session.user_email;
    let res = st.pool.write(|db| {
        db.ws_decide_steward(
            cid,
            is_admin,
            &WsDecideSteward {
                tool_id: &b.tool_id,
                applicant_email: &b.applicant_email,
                decision: &b.decision,
                admin_email: &admin,
            },
        )
    });
    if res.is_ok() {
        st.emit_for(
            cid,
            "workspace",
            &format!("Steward {} for {}", b.decision, b.tool_id),
        );
    }
    finish(res)
}

#[derive(Debug, Deserialize)]
struct AssignBody {
    tool_id: String,
    name: String,
    email: String,
    #[serde(default)]
    role_title: String,
    #[serde(default)]
    status_override: String,
}

async fn api_assign(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AssignBody>,
) -> Response {
    let (cid, is_admin) = match require_workspace(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let admin = session.user_email;
    let res = st.pool.write(|db| {
        db.ws_assign_steward(
            cid,
            is_admin,
            &WsAssignSteward {
                tool_id: &b.tool_id,
                name: &b.name,
                email: &b.email,
                role_title: &b.role_title,
                status_override: &b.status_override,
                admin_email: &admin,
            },
        )
    });
    if res.is_ok() {
        st.emit_for(
            cid,
            "workspace",
            &format!("Assigned steward on {}", b.tool_id),
        );
    }
    finish(res)
}

#[derive(Debug, Deserialize)]
struct SyncBody {
    snapshot: Value,
}

async fn api_sync(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SyncBody>,
) -> Response {
    let (cid, is_admin) = match require_workspace(&st, &session, true) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let admin = session.user_email;
    let res = st
        .pool
        .write(|db| db.ws_sync_snapshot(cid, &b.snapshot, &admin, is_admin));
    if res.is_ok() {
        st.emit_for(cid, "workspace", "Workspace Studio snapshot synced");
    }
    finish(res)
}

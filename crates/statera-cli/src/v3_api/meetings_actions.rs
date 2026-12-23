//! Action handlers for the `meeting-crm` plugin:
//! - Grounded FTS5 Ask-Your-Meetings (+ optional BYO-AI synthesis)
//! - Warmest Intro Path Dijkstra lookup
//! - Safe Call Recap Draft / Dispatch (Lean 4 `decide_recap_dispatch` + DND + Safe Draft Mode)
//! - BYO-AI Re-analysis (strictly blocked on private meetings so private transcripts stay local)
//! - Speaker -> CRM Contact linking & 1-click Deal creation

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::growth::DndStatus;
use statera_core::meeting_crm::{
    RecapDecision, RecapGateInput, decide_recap_dispatch, fill_recap_template,
};
use statera_store::transports::NewOutboxJob;

use crate::v2_api::vault_dir_for_db;
use crate::v3_api::ai_runner::run_byo_ai_draft;
use crate::v3_api::meetings_api::require_meeting_crm_access;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub(crate) struct AskMeetingsBody {
    question: String,
    #[serde(default = "def_ask_limit")]
    limit: usize,
}
const fn def_ask_limit() -> usize { 8 }

pub(crate) async fn api_ask_meetings(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AskMeetingsBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::ExportPii) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let q = b.question.trim();
    if q.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "question is required");
    }
    let loaded = st.pool.read(|db| {
        let hits = db.ask_meetings_fts(cid, q, b.limit)?;
        let svcs = db.list_service_connectors_status(cid)?;
        let pulse = db.compute_ops_live_pulse(cid)?;
        Ok((hits, svcs, pulse))
    });
    let (hits, svcs, pulse) = match loaded {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    if hits.is_empty() {
        return (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "mode": "local_search",
                "provider": "Local Search Index",
                "answer": "No matching notes were found across your non-private meetings. Private meetings are excluded by design.",
                "citations": [],
            })),
        )
            .into_response();
    }

    let active = svcs
        .iter()
        .find(|r| r.installed && r.is_active_default && r.manifest.category.starts_with("ai_"))
        .or_else(|| svcs.iter().find(|r| r.installed && r.manifest.category.starts_with("ai_")));

    let snippets: Vec<(String, String)> = hits
        .iter()
        .map(|h| (format!("Meeting #{} ({})", h.meeting_id, h.meeting_title), h.snippet.clone()))
        .collect();

    let (answer, mode, provider) = if let Some(svc) = active {
        let vault_dir = vault_dir_for_db(&st.db_path);
        let prof = st.pool.read(|db| db.list_company_modules(cid).map(|m| m.active_profile)).ok().flatten();
        let prompt = format!(
            "Answer this question strictly using the meeting excerpts above. Cite [Meeting #ID]. Question: {q}"
        );
        let out = run_byo_ai_draft(&vault_dir, cid, Some(svc), prof.as_deref(), "meeting_ask", &prompt, &pulse, &snippets).await;
        if out.mode == "local_deterministic_fallback" {
            (build_extractive_answer(q, &hits), "local_search".to_owned(), "Local Search Index".to_owned())
        } else {
            (out.draft, out.mode, out.provider)
        }
    } else {
        (build_extractive_answer(q, &hits), "local_search".to_owned(), "Local Search Index".to_owned())
    };

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "mode": mode,
            "provider": provider,
            "answer": answer,
            "citations": hits,
        })),
    )
        .into_response()
}

fn build_extractive_answer(question: &str, hits: &[statera_store::meetings_store::MeetingAskHit]) -> String {
    let mut lines = vec![format!("Grounded matches for \"{question}\" across non-private meetings:")];
    for h in hits.iter().take(4) {
        let excerpt: String = h.snippet.chars().take(200).collect();
        lines.push(format!("- [Meeting #{}: {}]: {}", h.meeting_id, h.meeting_title, excerpt.replace('\n', " ")));
    }
    lines.join("\n")
}

#[derive(Debug, Deserialize)]
pub(crate) struct IntroPathQuery {
    from_contact_id: u64,
    to_contact_id: u64,
}

pub(crate) async fn api_intro_path(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<IntroPathQuery>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::ExportPii) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.read(|db| db.find_intro_path_for_company(cid, q.from_contact_id, q.to_contact_id)) {
        Ok(path) => (StatusCode::OK, Json(json!({ "ok": true, "found": path.is_some(), "path": path }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub(crate) async fn api_analyze_meeting(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let loaded = st.pool.read(|db| {
        let detail = db.get_meeting_detail(cid, id, true)?;
        let svcs = db.list_service_connectors_status(cid)?;
        let pulse = db.compute_ops_live_pulse(cid)?;
        Ok((detail, svcs, pulse))
    });
    let (detail, svcs, pulse) = match loaded {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    if detail.is_private {
        return json_err(
            StatusCode::FORBIDDEN,
            "Private meetings stay strictly local and cannot be sent to external AI connectors",
        );
    }
    let active = svcs
        .iter()
        .find(|r| r.installed && r.is_active_default && r.manifest.category.starts_with("ai_"))
        .or_else(|| svcs.iter().find(|r| r.installed && r.manifest.category.starts_with("ai_")));
    let mut provider = "Local Rust Extractor".to_owned();
    let mut mode = "local_deterministic".to_owned();
    let mut next_summary = statera_core::meeting_crm::extract_meeting_intelligence(
        &detail.title,
        &detail.transcript,
        &session.user_email,
        &detail.tags,
    )
    .summary;

    if let Some(svc) = active {
        let vault_dir = vault_dir_for_db(&st.db_path);
        let prof = st.pool.read(|db| db.list_company_modules(cid).map(|m| m.active_profile)).ok().flatten();
        let excerpt: String = detail.transcript.chars().take(6000).collect();
        let prompt = format!("Summarize this meeting in 3 crisp sentences focusing on decisions, pricing, and next steps:\n{excerpt}");
        let out = run_byo_ai_draft(&vault_dir, cid, Some(svc), prof.as_deref(), "meeting_summary", &prompt, &pulse, &[]).await;
        if out.mode != "local_deterministic_fallback" && !out.draft.trim().is_empty() {
            next_summary = out.draft;
            provider = out.provider;
            mode = out.mode;
        }
    }

    match st.pool.write(|db| db.update_meeting_summary_and_coaching(cid, id, &next_summary, None)) {
        Ok(updated) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "mode": mode, "provider": provider, "meeting": updated })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct LinkParticipantBody {
    #[serde(default)]
    contact_id: Option<u64>,
    #[serde(default)]
    create_name: Option<String>,
    #[serde(default)]
    create_email: Option<String>,
}

pub(crate) async fn api_link_participant(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath((id, pid)): AxumPath<(u64, u64)>,
    Json(b): Json<LinkParticipantBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.link_participant_to_contact(
            cid,
            id,
            pid,
            b.contact_id,
            b.create_name.as_deref(),
            b.create_email.as_deref(),
        )
    }) {
        Ok(detail) => (StatusCode::OK, Json(json!({ "ok": true, "meeting": detail }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateDealBody {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    monetary_value_minor: u64,
    #[serde(default)]
    stage_name: Option<String>,
}

pub(crate) async fn api_create_deal_from_meeting(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<CreateDealBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match st.pool.write(|db| {
        db.create_deal_from_meeting(cid, id, b.title.as_deref(), b.monetary_value_minor, b.stage_name.as_deref())
    }) {
        Ok(deal) => {
            st.emit_for(cid, "meetings", &format!("Created CRM deal '{}' from meeting #{id}", deal.title));
            (StatusCode::OK, Json(json!({ "ok": true, "deal": deal }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct RecapDraftBody {
    #[serde(default)]
    recipient_email: Option<String>,
    #[serde(default)]
    recipient_name: Option<String>,
    #[serde(default)]
    subject: Option<String>,
    #[serde(default)]
    body_override: Option<String>,
    #[serde(default)]
    send_now: bool,
}

pub(crate) async fn api_recap_draft(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<RecapDraftBody>,
) -> impl IntoResponse {
    let cid = match require_meeting_crm_access(&st, &session, Action::EditCrm) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let res = st.pool.write(|db| {
        let detail = db.get_meeting_detail(cid, id, true)?;
        if detail.is_private {
            return Ok((RecapDecision::BlockedPrivate, None, String::new(), String::new(), String::new()));
        }
        if detail.archived {
            return Err(statera_store::db::StoreError::Conflict(
                "Archived meetings cannot be recapped by email; unarchive first".to_owned(),
            ));
        }
        let settings = db.get_recap_settings(cid)?;
        let primary = detail.participants.iter().find(|p| p.role != "self" && (!p.email_lower.is_empty() || p.contact_id.is_some()));
        let explicit_email = b
            .recipient_email
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let recipient_email = explicit_email
            .clone()
            .or_else(|| primary.and_then(|p| p.contact_email.clone().filter(|e| !e.is_empty()).or_else(|| (!p.email_lower.is_empty()).then(|| p.email_lower.clone()))))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let recipient_name = b
            .recipient_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| primary.map(|p| p.contact_name.clone().unwrap_or_else(|| p.display_name.clone())))
            .unwrap_or_else(|| "there".to_owned());

        // Collect ALL candidate CRM contacts for `recipient_email`:
        // 1. Every CRM contact whose `email_lower == recipient_email` (handles duplicate rows too).
        // 2. Any linked meeting participant whose `email_lower` or `contact_email` equals `recipient_email`
        //    (blocks DND even if the CRM contact's `email_lower` is blank or an alternate address!).
        // 3. `primary.contact_id` when no explicit email override was provided.
        let contacts = db.list_crm_contacts(cid)?;
        let mut candidate_contacts: Vec<&statera_store::slice6::CrmContactRow> = Vec::new();
        if !recipient_email.is_empty() {
            for c in &contacts {
                if c.email_lower == recipient_email {
                    candidate_contacts.push(c);
                }
            }
            for p in &detail.participants {
                let matches_part = p.email_lower == recipient_email
                    || p.contact_email.as_deref().is_some_and(|e| e == recipient_email);
                if matches_part
                    && let Some(pid_c) = p.contact_id
                    && let Some(c) = contacts.iter().find(|c| c.id == pid_c)
                    && !candidate_contacts.iter().any(|x| x.id == c.id)
                {
                    candidate_contacts.push(c);
                }
            }
        }
        if explicit_email.is_none()
            && let Some(pid_c) = primary.and_then(|p| p.contact_id)
            && let Some(c) = contacts.iter().find(|c| c.id == pid_c)
            && !candidate_contacts.iter().any(|x| x.id == c.id)
        {
            candidate_contacts.push(c);
        }

        let global_dnd = candidate_contacts.iter().any(|c| c.global_dnd);
        let email_dnd = candidate_contacts.iter().any(|c| c.email_dnd != DndStatus::Inactive);
        let resolved_contact_id = candidate_contacts.first().map(|c| c.id);
        let smtp_live = crate::transports::mail_sync_svc::is_email_live_send_enabled(db, cid);

        let decision = decide_recap_dispatch(RecapGateInput {
            is_private: detail.is_private,
            global_dnd,
            email_dnd,
            has_recipient: !recipient_email.is_empty(),
            client_sending_enabled: settings.client_sending,
            review_mode_on: settings.review_mode,
            send_now_requested: b.send_now,
            smtp_live,
        });
        if matches!(decision, RecapDecision::BlockedPrivate | RecapDecision::BlockedDnd | RecapDecision::BlockedNoRecipient) {
            return Ok((decision, None, String::new(), String::new(), recipient_email));
        }

        let my_tasks: Vec<String> = detail.promises.iter().filter(|p| p.direction == "i_owe" && p.status == "open").map(|p| p.text.clone()).collect();
        let their_tasks: Vec<String> = detail.promises.iter().filter(|p| p.direction == "they_owe" && p.status == "open").map(|p| p.text.clone()).collect();
        let subject = b
            .subject
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("Recap: {}", detail.title), ToOwned::to_owned);
        let body = b
            .body_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || fill_recap_template(&settings.template_text, &recipient_name, &detail.title, &detail.summary, &their_tasks, &my_tasks, &settings.sender_name),
                ToOwned::to_owned,
            );

        let idem = format!("meeting-recap-{id}-{}", chrono::Utc::now().timestamp_millis());
        let tkey = format!("meeting:{id}");
        let payload_str = json!({ "body": body, "meeting_id": id, "kind": "meeting_recap" }).to_string();
        let outbox_req = NewOutboxJob {
            company_id: cid,
            channel: "email",
            contact_id: resolved_contact_id,
            thread_key: &tkey,
            destination: &recipient_email,
            subject: &subject,
            payload_json: &payload_str,
            idempotency_key: &idem,
            max_attempts: 3,
        };
        let job_id = if decision == RecapDecision::SafeDraft {
            db.enqueue_meeting_recap_safe_draft(&outbox_req, "Meeting recap parked in Safe Draft Mode")?
        } else {
            let job = db.enqueue_outbox_job(&outbox_req)?;
            db.mark_meeting_recap_sent(cid, id)?;
            job.id
        };
        Ok((decision, Some(job_id), subject, body, recipient_email))
    });

    match res {
        Ok((RecapDecision::BlockedPrivate, _, _, _, _)) => {
            json_err(StatusCode::FORBIDDEN, "Private meetings cannot be recapped or emailed per private meeting policy")
        }
        Ok((RecapDecision::BlockedDnd, _, _, _, _)) => {
            json_err(StatusCode::CONFLICT, "Recipient contact has Do-Not-Disturb enabled; recap blocked")
        }
        Ok((RecapDecision::BlockedNoRecipient, _, _, _, _)) => {
            json_err(StatusCode::BAD_REQUEST, "Recipient email is required (link a contact or enter an email address)")
        }
        Ok((decision, job_id, subject, body, recipient_email)) => {
            let safe_draft = decision == RecapDecision::SafeDraft;
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "decision": decision,
                    "safe_draft": safe_draft,
                    "outbox_job_id": job_id,
                    "recipient_email": recipient_email,
                    "subject": subject,
                    "body": body,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

//! Statera v3 REST API: SSE, books, POS, CRM, modules, intake, meetings, and Workspace Studio.

pub mod agent_native_api;
pub mod ai_probe;
pub mod ai_runner;
pub mod backup_onboarding_api;
pub mod bank_drivers_api;
pub mod banquet_docs; pub mod banquet_v17_api; pub mod hospitality_v17_ops; pub mod menu_public_api;
pub(crate) mod banquet_quote_helper;
pub mod blackbox_api;
pub mod calm_mail_api;
pub mod campaigns_inv;
pub mod cartridge_pack_api;
pub mod compliance_2027_api;
pub mod connectors_api;
pub mod crm;
pub mod decision_inbox_api;
pub mod delivery_api;
pub mod delivery_ops_api;
pub mod forge_api; pub mod fiskaly_provision; pub mod generative_ui_api; mod generative_ui_composer; pub mod global_search; pub mod mahnung_einvoice_api; pub mod social_media_api; pub mod xlsx_api;
pub mod gutschein_api;
pub mod intake_api;
pub mod mail_media_api;
pub mod meetings_actions;
pub mod meetings_api;
pub mod workspace_studio_api;
pub mod modules_api;
pub mod omarchy_workflows_api;
pub mod ops_daily_api;
pub mod orders_bills;
pub mod phase17_api;
pub mod pos_booking;
pub mod pos_sign; pub(crate) mod pos_partial_api;
pub mod prompt_commons_api;
pub mod pwa_sync_api;
pub mod remote_kvm_api;
pub mod reputation_api;
pub mod setup_ops_api;
pub mod tax_api;
pub mod tax_audit_api;
pub mod team_admin;
pub mod upgrades_api;
pub mod reservations_api;
pub mod reservations_host_api;

use std::convert::Infallible;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::Router;
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use tokio::sync::broadcast::error::RecvError;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
struct EventsQuery { #[serde(default)] since: u64 }

fn event_allowed_for_session(role: Role, allowed_venues: &[String], enabled_modules: &[String], ev: &crate::web::LiveEvent) -> bool {
    let topic = ev.topic.as_str();
    if topic.starts_with("support_session:") { return false; }
    if let Some(reqs) = crate::web::module_gate::required_any_module_for_sse_topic(topic)
        && !reqs.iter().any(|m| enabled_modules.iter().any(|e| e == m))
    { return false; }
    if topic == "blackbox" { return matches!(role, Role::Owner | Role::Manager) && allowed_venues.is_empty(); }
    let role_ok = match role {
        Role::Owner => true,
        Role::Manager => !matches!(topic, "auth" | "security"),
        Role::Betriebspruefer | Role::TaxAdvisor | Role::AiAgent => matches!(topic, "accounting"),
        Role::HostDesk | Role::KitchenKds => matches!(topic, "pos" | "kds" | "tse_alert" | "delivery" | "banquet" | "ui_surface"),
        Role::WaiterPos | Role::OrderTaker => matches!(topic, "pos" | "kds" | "tse_alert" | "delivery" | "ui_surface"),
        Role::LabTechnician => allowed_venues.is_empty() && matches!(topic, "science" | "science_lab" | "ui_surface"),
        Role::Technician => matches!(topic, "facility" | "edge_ops" | "diagnostics" | "ui_surface"),
        Role::Cleaner | Role::TempWorker => matches!(topic, "facility" | "ui_surface"),
    };
    if !role_ok { return false; }
    if !allowed_venues.is_empty() && topic != "ui_surface" {
        return ev.venue_name.as_deref().map(str::trim).filter(|s| !s.is_empty())
            .is_some_and(|vn| allowed_venues.iter().any(|v| v.trim().eq_ignore_ascii_case(vn)));
    }
    true
}

async fn api_v3_events(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<EventsQuery>,
) -> impl IntoResponse {
    if let Err(resp) = pwa_sync_api::require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let role = session.role;
    let allow_global = backup_onboarding_api::require_full_instance_owner(&st, &session).is_ok();
    let allowed_venues = session.allowed_venues;
    let enabled = st.pool.read(|db| Ok(db.list_company_modules(cid)?.enabled_ids)).unwrap_or_default();
    let (seq, mut events) = st.events_since_for(q.since, cid, allow_global);
    events.retain(|ev| event_allowed_for_session(role, &allowed_venues, &enabled, ev));
    let safe_events: Vec<serde_json::Value> = events
        .into_iter()
        .map(|ev| json!({ "seq": ev.seq, "topic": ev.topic, "ts": ev.ts }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "seq": seq, "events": safe_events })),
    )
        .into_response()
}

async fn api_v3_stream(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> axum::response::Response {
    if let Err(resp) = pwa_sync_api::require_any_workspace_role(&session) {
        return resp;
    }
    let cid = session.active_company_id;
    let role = session.role;
    let allow_global = backup_onboarding_api::require_full_instance_owner(&st, &session).is_ok();
    let allowed_venues = session.allowed_venues;
    let peer_guard = st.blackbox_ring.register_peer(cid, session.user_email, format!("{role:?}"), "workspace".to_owned());
    let pool = std::sync::Arc::clone(&st.pool);
    let rx = st.tx_live.subscribe();
    let stream = stream::unfold((rx, peer_guard), move |(mut rx, guard)| {
        let allowed_venues = allowed_venues.clone();
        let pool = std::sync::Arc::clone(&pool);
        async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let allowed = match ev.company_id {
                            Some(c) => c == cid,
                            None => allow_global,
                        };
                        let enabled = pool
                            .read(|db| Ok(db.list_company_modules(cid)?.enabled_ids))
                            .unwrap_or_default();
                        if !allowed || !event_allowed_for_session(role, &allowed_venues, &enabled, &ev) {
                            continue;
                        }
                        let payload = json!({ "seq": ev.seq, "topic": ev.topic, "ts": ev.ts }).to_string();
                        let sse_ev = Event::default().event(ev.topic).data(payload);
                        return Some((Ok::<Event, Infallible>(sse_ev), (rx, guard)));
                    }
                    Err(RecvError::Lagged(skipped)) => {
                        let payload = json!({ "topic": "reconnect", "summary": format!("stream lagged ({skipped} skipped); resync") }).to_string();
                        let sse_ev = Event::default().event("reconnect").data(payload);
                        return Some((Ok::<Event, Infallible>(sse_ev), (rx, guard)));
                    }
                    Err(RecvError::Closed) => return None,
                }
            }
        }
    });
    Sse::new(stream).keep_alive(KeepAlive::default()).into_response()
}

#[derive(Debug, Deserialize)]
struct PageQuery {
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

const fn default_limit() -> usize {
    50
}

fn paginate<T: serde::Serialize>(rows: Vec<T>, offset: usize, limit: usize) -> serde_json::Value {
    let total = rows.len();
    let capped = limit.clamp(1, 200);
    let page: Vec<T> = rows.into_iter().skip(offset).take(capped).collect();
    json!({
        "ok": true,
        "total": total,
        "offset": offset,
        "limit": capped,
        "items": page,
    })
}

/// Paginated, company-scoped workspace reads (`GET /api/v3/workspace/{section}?limit=&offset=`, `D16`).
async fn api_v3_workspace(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(section): AxumPath<String>,
    Query(q): Query<PageQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let restricted_pii = matches!(
        session.role,
        Role::Betriebspruefer | Role::TaxAdvisor | Role::AiAgent
    );
    if restricted_pii
        && matches!(
            section.as_str(),
            "contacts" | "opportunities" | "banquet_bookings" | "inbox" | "pos_tables" | "stock_levels" | "employees" | "shifts" | "tasks"
        )
    {
        return json_err(StatusCode::FORBIDDEN, "External fiscal / AI agent scope excludes non-fiscal CRM/inbox/HR/floor PII records");
    }
    let cid = session.active_company_id;
    let req_section_mod = match section.as_str() {
        "pos_tables" => Some("hospitality-pos"),
        "banquet_bookings" => Some("banquet-events"),
        "contacts" | "opportunities" | "inbox" => Some("inbox-crm"),
        "stock_levels" => Some("inventory-mrp"),
        "employees" | "shifts" => Some("team-hr-de"),
        "tasks" => Some("projects-field"),
        _ => None,
    };
    if let Some(m) = req_section_mod
        && let Err(resp) = crate::web::auth::enforce_module_enabled(&st, cid, m)
    {
        return resp;
    }
    if !session.allowed_venues.is_empty()
        && !matches!(section.as_str(), "banquet_bookings" | "pos_tables" | "employees" | "shifts" | "tasks")
    {
        return json_err(StatusCode::FORBIDDEN, format!("Venue-scoped staff cannot query company-wide workspace section '{section}'"));
    }
    let allowed_venues = session.allowed_venues;
    let vok = |vn: &str| {
        allowed_venues.is_empty()
            || (!vn.trim().is_empty() && allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(vn.trim())))
    };
    let is_ai = session.role == Role::AiAgent;
    let res = st.pool.read(|db| match section.as_str() {
        "contacts" => Ok(Some(paginate(db.list_crm_contacts(cid)?, q.offset, q.limit))),
        "opportunities" => Ok(Some(paginate(db.list_crm_opportunities(cid)?, q.offset, q.limit))),
        "orders" => {
            let mut rows = db.list_sales_orders(cid)?;
            if is_ai { for o in &mut rows { crate::json2::redact_ai_order(o); } }
            Ok(Some(paginate(rows, q.offset, q.limit)))
        }
        "vendor_bills" => {
            let mut rows = db.list_vendor_bills(cid)?;
            if is_ai { rows.iter_mut().for_each(crate::json2::redact_ai_vendor_bill); }
            Ok(Some(paginate(rows, q.offset, q.limit)))
        }
        "banquet_bookings" => Ok(Some(paginate(db.list_banquet_bookings(cid)?.into_iter().filter(|b| vok(&b.venue_name)).collect::<Vec<_>>(), q.offset, q.limit))),
        "documents" => {
            let mut rows: Vec<_> = db.list_doc_vault(cid)?.into_iter()
                .filter(|d| !restricted_pii || !statera_core::docvault::is_non_fiscal_restricted_doc_category(d.category.as_str()))
                .collect();
            if is_ai { for d in &mut rows { crate::json2::redact_ai_doc(d); } }
            Ok(Some(paginate(rows, q.offset, q.limit)))
        }
        "bank_transactions" => {
            let mut rows = db.list_bank_transactions(cid)?;
            if is_ai { for t in &mut rows { crate::json2::redact_ai_bank_tx(t); } }
            Ok(Some(paginate(rows, q.offset, q.limit)))
        }
        "journal_moves" => {
            let mut rows = db.list_journal_moves_detailed(cid)?;
            if is_ai { for m in &mut rows { m.reference = format!("MOVE-{}", m.id); } }
            Ok(Some(paginate(rows, q.offset, q.limit)))
        }
        "inbox" => Ok(Some(paginate(db.list_inbox_messages(cid, 500)?, q.offset, q.limit))),
        "pos_tables" => Ok(Some(paginate(db.list_pos_tables(cid)?.into_iter().filter(|t| vok(&t.venue_name)).collect::<Vec<_>>(), q.offset, q.limit))),
        "stock_levels" => Ok(Some(paginate(db.list_stock_levels(cid)?, q.offset, q.limit))),
        "employees" => Ok(Some(paginate(db.list_staff_employees(cid)?.into_iter().filter(|e| vok(&e.venue_name)).collect::<Vec<_>>(), q.offset, q.limit))),
        "shifts" => Ok(Some(paginate(db.list_staff_shifts(cid)?.into_iter().filter(|s| vok(&s.venue_name)).collect::<Vec<_>>(), q.offset, q.limit))),
        "tasks" => Ok(Some(paginate(db.list_project_tasks(cid)?.into_iter().filter(|t| vok(&t.venue_name)).collect::<Vec<_>>(), q.offset, q.limit))),
        _ => Ok(None),
    });
    match res {
        Ok(Some(v)) => (StatusCode::OK, Json(v)).into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, format!("unknown workspace section '{section}'")),
        Err(e) => store_err_response(&e),
    }
}

/// HGB § 290 controlled-only consolidated trial balance (`GET /api/v3/consolidated/trial-balance`, `D2`).
async fn api_v3_consolidated_tb(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "HGB consolidated trial balance") {
        return resp;
    }
    let allowed = session.allowed_companies;
    match st.pool.read(|db| {
        let rows = db.consolidated_trial_balance(&allowed)?;
        let included_ids: Vec<u64> = db
            .controlled_company_ids()?
            .into_iter()
            .filter(|id| allowed.contains(id))
            .collect();
        Ok((included_ids, rows))
    }) {
        Ok((included_company_ids, rows)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "standard": "HGB § 290 Vollkonsolidierung (excludes <=50% / EquityExcluded / StandalonePersonal)",
                "included_company_ids": included_company_ids,
                "rows": rows,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_v3_public_routes(router: Router<AppState>) -> Router<AppState> {
    menu_public_api::attach_menu_public_routes(gutschein_api::attach_gutschein_public_routes(
        compliance_2027_api::attach_compliance_2027_public_routes(router),
    ))
        .route("/book", get(crate::v2_api::serve_embeddable_spa_index))
        .route(
            "/api/v2/public/slots",
            get(banquet_docs::api_v3_public_slots),
        )
        .route(
            "/api/v2/public/sign/{token}/certificate.pdf",
            get(pos_sign::api_v3_public_sign_certificate_pdf),
        )
        .route(
            "/api/v2/public/forms/{slug}",
            get(campaigns_inv::api_v3_public_get_form),
        )
        .route(
            "/api/v2/public/forms/{slug}/submit",
            post(campaigns_inv::api_v3_public_submit_form),
        )
}

pub fn attach_v3_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v2/events", get(api_v3_events))
        .route("/api/v3/stream", get(api_v3_stream))
        .route("/api/v3/workspace/{section}", get(api_v3_workspace))
        .route(
            "/api/v3/consolidated/trial-balance",
            get(api_v3_consolidated_tb),
        )
        .route("/api/v2/opportunities/{id}/edit", post(crm::api_v3_edit_opp))
        .route("/api/v2/contacts/{id}/edit", post(crm::api_v3_edit_contact))
        .route("/api/v2/contacts/merge", post(crm::api_v3_merge_contacts))
        .route("/api/v2/contacts/import-crm", post(crm::api_v3_import_crm))
        .route("/api/v2/contacts/import-csv", post(crm::api_v3_import_csv))
        .route(
            "/api/v2/contacts/export.csv",
            get(crm::api_v3_export_contacts_csv),
        )
        .route(
            "/api/v2/orders/multiline",
            post(orders_bills::api_v3_create_multiline_order),
        )
        .route(
            "/api/v2/orders/{id}/credit-note",
            post(orders_bills::api_v3_credit_note),
        )
        .route(
            "/api/v2/orders/{id}/invoice.pdf",
            get(orders_bills::api_v3_order_invoice_pdf),
        )
        .route(
            "/api/v2/vendor-bills",
            post(orders_bills::api_v3_create_vendor_bill),
        )
        .route(
            "/api/v2/vendor-bills/{id}/post",
            post(orders_bills::api_v3_post_vendor_bill),
        )
        .route("/api/v2/assets", post(orders_bills::api_v3_create_asset))
        .route(
            "/api/v2/assets/{id}/depreciate",
            post(orders_bills::api_v3_depreciate_asset),
        )
        .route(
            "/api/v2/subscriptions",
            post(orders_bills::api_v3_create_subscription),
        )
        .route(
            "/api/v2/subscriptions/{id}/bill",
            post(orders_bills::api_v3_bill_subscription),
        )
        .route(
            "/api/v2/approvals/{id}/approve",
            post(orders_bills::api_v3_approve_proposal),
        )
        .route(
            "/api/v2/banquet/bookings/{id}/edit",
            post(banquet_docs::api_v3_edit_banquet),
        )
        .route(
            "/api/v2/banquet/bookings/{id}/beo.pdf",
            get(banquet_docs::api_v3_banquet_beo_pdf),
        )
        .route("/api/v2/banquet/bookings/{id}/quote.pdf", get(banquet_docs::api_v3_banquet_quote_pdf))
        .route("/api/v2/banquet/calendar.ics", get(banquet_docs::api_v3_banquet_ics_all))
        .route("/api/v2/banquet/bookings/{id}/ics", get(banquet_docs::api_v3_banquet_ics_one))
        .route("/api/v2/docs/{id}/edit", post(banquet_docs::api_v3_edit_doc))
        .route("/api/v2/docs/{id}/to-vendor-bill", post(banquet_docs::api_v3_doc_to_vendor_bill))
        .route("/api/v2/export/gobd-bundle.json", get(banquet_docs::api_v3_gobd_bundle))
        .route("/api/v2/pos/tables/{id}/fire-kds", post(pos_sign::api_v3_fire_kds))
        .route("/api/v2/pos/kds/{id}/status", post(pos_sign::api_v3_kds_status))
        .route("/api/v2/pos/tables/{id}/transfer", post(pos_sign::api_v3_transfer_table))
        .route("/api/v2/pos/tables/{id}/checkout-items", post(pos_sign::api_v3_checkout_table_items))
        .route("/api/v2/pos/reservations/{id}/seat", post(pos_booking::api_v3_seat_table_reservation))
        .route("/api/v2/pos/reservations/{id}/cancel", post(pos_booking::api_v3_cancel_table_reservation))
        .route("/api/v2/menu/{id}/availability", post(modules_api::api_v3_menu_availability))
        .route("/api/v2/pos/tables/{id}/void-item", post(modules_api::api_v3_void_table_item))
        .route("/api/v3/ops/live-pulse", get(modules_api::api_v3_ops_live_pulse))
        .route("/api/v3/modules", get(modules_api::api_v3_list_modules))
        .route("/api/v3/modules/{id}/toggle", post(modules_api::api_v3_toggle_module))
        .route("/api/v3/modules/profile/{slug}", post(modules_api::api_v3_apply_profile))
        .route("/api/v3/modules/cartridges/install", post(modules_api::api_v3_install_cartridge))
        .route("/api/v3/modules/cartridges/install-url", post(modules_api::api_v3_install_cartridge_url))
        .route("/api/v3/modules/registry", get(modules_api::api_v3_cartridge_registry))
        .route("/api/v3/modules/cartridges/{slug}/remove", post(modules_api::api_v3_remove_cartridge))
        .route("/api/v3/banks/drivers", get(bank_drivers_api::api_v3_list_bank_drivers))
        .route("/api/v3/banks/detect-iban", get(bank_drivers_api::api_v3_detect_iban))
        .route("/api/v3/banks/drivers/install", post(bank_drivers_api::api_v3_install_bank_driver))
        .route("/api/v3/banks/drivers/{slug}/remove", post(bank_drivers_api::api_v3_remove_bank_driver))
        .route("/api/v3/banks/connect", post(bank_drivers_api::api_v3_connect_bank_account))
        .route("/api/v3/connectors/services", get(connectors_api::api_v3_list_services))
        .route("/api/v3/connectors/services/install", post(connectors_api::api_v3_install_service))
        .route("/api/v3/connectors/services/{slug}/remove", post(connectors_api::api_v3_remove_service))
        .route("/api/v3/ai/assist", post(connectors_api::api_v3_ai_assist))
        .route("/api/v3/agent/doctor", get(connectors_api::api_v3_agent_doctor))
        .route("/api/v3/agent/reference-notes", get(connectors_api::api_v3_list_reference_notes))
        .route("/api/v3/agent/notes", get(connectors_api::api_v3_list_agent_notes).post(connectors_api::api_v3_create_agent_note))
        .route("/api/v3/agent/notes/{id}/resolve", post(connectors_api::api_v3_resolve_agent_note))
        .route("/api/v2/loyalty/award", post(pos_sign::api_v3_award_loyalty))
        .route("/api/v2/sign/templates", post(pos_sign::api_v3_upsert_sign_template))
        .route("/api/v2/sign/requests/{id}/countersign", post(pos_sign::api_v3_countersign))
        .route("/api/v2/sign/requests/{id}/certificate.pdf", get(pos_sign::api_v3_sign_certificate_pdf))
        .route("/api/v2/workflows/{id}/steps", post(campaigns_inv::api_v3_update_workflow_steps))
        .route("/api/v3/workflows/{id}/enroll", post(campaigns_inv::api_v3_enroll_workflow_dag))
        .route("/api/v3/workflows/enrollments", get(campaigns_inv::api_v3_list_workflow_enrollments))
        .route("/api/v3/workflows/timers/process", post(campaigns_inv::api_v3_process_workflow_timers))
        .route("/api/v2/projects/tasks", post(campaigns_inv::api_v3_create_project_task))
        .route("/api/v2/projects/tasks/{id}/stage", post(campaigns_inv::api_v3_move_project_task))
        .route("/api/v2/campaigns", post(campaigns_inv::api_v3_create_campaign))
        .route("/api/v2/forms", post(campaigns_inv::api_v3_upsert_form))
        .route("/api/v2/inventory/products", post(team_admin::api_v3_create_product))
        .route("/api/v2/inventory/adjust", post(team_admin::api_v3_adjust_stock))
        .route("/api/v2/inventory/po", post(team_admin::api_v3_create_po))
        .route("/api/v2/inventory/po/{id}/receive", post(team_admin::api_v3_receive_po))
        .route("/api/v2/team/shifts/{id}/delete", post(team_admin::api_v3_delete_shift))
        .route("/api/v2/team/shifts/{id}/claim", post(team_admin::api_v3_claim_shift))
        .route("/api/v2/team/payroll.csv", get(team_admin::api_v3_payroll_csv))
        .route("/api/v2/users", post(team_admin::api_v3_upsert_user))
        .route("/api/v2/companies", post(team_admin::api_v3_upsert_company))
        .route("/api/v2/inbox/receive-test", post(team_admin::api_v3_receive_test_msg))
        .route("/api/v3/connectors/services/{slug}/test", post(connectors_api::api_v3_test_service))
        .route("/api/v3/pos/receipts", get(ops_daily_api::api_v3_list_pos_receipts))
        .route("/api/v3/pos/receipts/{id}/print.html", get(ops_daily_api::api_v3_print_pos_receipt))
        .route("/api/v3/pos/sessions/z-close", post(ops_daily_api::api_v3_pos_z_close))
        .route("/api/v3/pos/sessions/{id}/z-report.html", get(ops_daily_api::api_v3_print_z_report))
        .route("/api/v3/backup/download", get(backup_onboarding_api::api_v3_backup_download).post(backup_onboarding_api::api_v3_backup_download))
        .route("/api/v3/backup/verify-roundtrip", post(backup_onboarding_api::api_v3_backup_verify_roundtrip))
        .route("/api/v3/backup/pq-key", post(backup_onboarding_api::api_v3_backup_pq_key_download))
        .route("/api/v3/onboarding/apply", post(backup_onboarding_api::api_v3_onboarding_apply))
        .route(
            "/api/v3/ontology/rules",
            get(connectors_api::api_v3_list_learned_rules)
                .post(connectors_api::api_v3_promote_learned_rule),
        )
        .route(
            "/api/v3/ontology/rules/{id}/quarantine",
            post(connectors_api::api_v3_quarantine_learned_rule),
        )
        .merge(tax_audit_api::tax_routes())
        .merge(calm_mail_api::calm_mail_routes())
        .merge(mail_media_api::mail_media_routes())
        .merge(cartridge_pack_api::cartridge_pack_routes())
        .merge(agent_native_api::agent_native_routes())
        .merge(blackbox_api::blackbox_and_surface_routes())
        .merge(intake_api::intake_routes())
        .merge(meetings_api::meetings_routes())
        .merge(compliance_2027_api::compliance_2027_routes())
        .merge(gutschein_api::gutschein_protected_routes())
        .merge(forge_api::forge_routes())
        .merge(remote_kvm_api::remote_kvm_routes())
        .merge(workspace_studio_api::workspace_studio_routes())
        .merge(decision_inbox_api::decision_inbox_routes())
        .merge(prompt_commons_api::prompt_commons_routes())
        .merge(setup_ops_api::router())
        .merge(upgrades_api::upgrades_routes())
}

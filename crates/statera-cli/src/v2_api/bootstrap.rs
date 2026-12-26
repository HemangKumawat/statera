//! Company-scoped unified workspace bootstrap (`GET /api/v2/bootstrap`).

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde_json::json;
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_store::slice9::ContactMetaRow;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, store_err_response};

fn role_capabilities_json(role: Role) -> serde_json::Value {
    let allow = |a: Action| eval_role_policy(role, a, false) == PolicyDecision::Allow;
    json!({
        "read_ledger": allow(Action::ReadLedger),
        "take_order": allow(Action::TakeOrder),
        "ring_pos": allow(Action::RingPos),
        "void_pos_item": allow(Action::VoidPosItem),
        "view_kds": allow(Action::ViewKds),
        "manage_menu_86": allow(Action::ManageMenu86),
        "book_table": allow(Action::BookTable),
        "edit_crm": allow(Action::EditCrm),
        "export_pii": allow(Action::ExportPii),
        "mutate_ledger": allow(Action::MutateLedger),
        "manage_staff_passkeys": matches!(role, Role::Owner | Role::Manager),
    })
}

pub async fn api_v2_bootstrap(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if session.role.is_hospitality_floor_role() {
        return floor_staff_bootstrap(&st, session);
    }
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let allowed = session.allowed_companies.clone();
    let seq = st.current_seq();
    let fiscal_mode = st.fiscal_mode;
    let sess_clone = session;

    let payload = st.pool.read(move |db| {
        let comp = db.get_company(cid)?;
        let company_iban = if comp.iban.trim().is_empty() {
            std::env::var("STATERA_COMPANY_IBAN").ok().filter(|s| !s.trim().is_empty()).unwrap_or_default()
        } else {
            comp.iban.clone()
        };
        let totp_enrolled = db.has_totp_enrolled(&sess_clone.user_email);

        let venue_ok = |v: &str| -> bool {
            sess_clone.allowed_venues.is_empty()
                || (!v.trim().is_empty() && sess_clone.allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(v.trim())))
        };
        let menu_venue_ok = |v: &str| -> bool {
            let t = v.trim();
            sess_clone.allowed_venues.is_empty() || t.is_empty() || t.eq_ignore_ascii_case("ALL")
                || sess_clone.allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(t))
        };
        let verification = if sess_clone.allowed_venues.is_empty() {
            Some(db.verify_company(cid)?)
        } else {
            None
        };
        let mod_state = db.list_company_modules(cid)?;
        let has = |id: &str| mod_state.enabled_ids.iter().any(|m| m == id);
        let (has_pos, has_banquet, has_res) = (has("hospitality-pos"), has("banquet-events"), has("reservations-host"));
        let (has_inbox, has_growth, has_hr) = (has("inbox-crm"), has("growth-automation"), has("team-hr-de"));
        let (has_proj, has_inv, has_comp) = (has("projects-field"), has("inventory-mrp"), has("compliance-estate"));
        let venues: Vec<_> = if has_banquet || has_res { db.list_venue_spaces(cid)?.into_iter().filter(|v| venue_ok(&v.venue_name)).collect() } else { Vec::new() };
        let default_venue = venues.first().map_or_else(|| "Main Venue".to_owned(), |v| v.venue_name.clone());
        let menu_items: Vec<_> = if has_pos { db.list_menu_items(cid)?.into_iter().filter(|m| menu_venue_ok(&m.venue_name)).collect() } else { Vec::new() };
        let contacts_raw = if has_inbox { db.list_crm_contacts(cid)? } else { Vec::new() };
        let metas: HashMap<u64, ContactMetaRow> = if has_inbox { db.list_contact_metas()?.into_iter().map(|m| (m.contact_id, m)).collect() } else { HashMap::new() };
        let mut contacts: Vec<serde_json::Value> = Vec::with_capacity(contacts_raw.len());
        for c in contacts_raw {
            let meta = metas.get(&c.id);
            let attr = db.get_attribution(c.id)?;
            contacts.push(json!({
                "id": c.id, "name": c.name, "email_lower": c.email_lower, "phone_e164": c.phone_e164,
                "global_dnd": c.global_dnd, "email_dnd": c.email_dnd, "sms_dnd": c.sms_dnd, "whatsapp_dnd": c.whatsapp_dnd,
                "tags": c.tags, "source_utm": c.source_utm, "lead_score": meta.map_or(55, |m| m.lead_score),
                "segment": meta.map_or("Lead", |m| m.segment.as_str()), "company_name": meta.map_or("", |m| m.company_name.as_str()),
                "preferred_venue": meta.map_or(default_venue.as_str(), |m| m.preferred_venue.as_str()),
                "notes": meta.map_or("", |m| m.notes.as_str()), "attribution": attr,
            }));
        }
        let opp_extras = if has_inbox { db.list_opp_extras()? } else { HashMap::new() };
        let opportunities_raw = if has_inbox { db.list_crm_opportunities(cid)? } else { Vec::new() };
        let pipeline_open_minor: u64 = opportunities_raw.iter()
            .filter(|o| o.status == statera_core::growth::OppStatus::Open)
            .fold(0_u64, |acc, o| acc.saturating_add(o.monetary_value_minor));
        let opportunities: Vec<serde_json::Value> = opportunities_raw.into_iter().map(|o| {
            let ex = opp_extras.get(&o.id);
            let mut val = json!(o);
            if let Some(obj) = val.as_object_mut() {
                obj.insert("expected_close".to_owned(), json!(ex.map_or("", |e| e.0.as_str())));
                obj.insert("lost_reason".to_owned(), json!(ex.map_or("", |e| e.1.as_str())));
            }
            val
        }).collect();

        let inbox_messages = if has_inbox { db.list_inbox_messages(cid, 200)? } else { Vec::new() };
        let inbox_snippets = if has_inbox { db.list_inbox_snippets(cid)? } else { Vec::new() };
        let banquet_bookings: Vec<_> = if has_banquet { db.list_banquet_bookings(cid)?.into_iter().filter(|b| venue_ok(&b.venue_name)).collect() } else { Vec::new() };
        let orders = db.list_sales_orders(cid)?;
        let order_ids: HashSet<u64> = orders.iter().map(|o| o.id).collect();
        let order_lines: Vec<_> = db.list_all_order_lines()?.into_iter().filter(|l| order_ids.contains(&l.order_id)).collect();
        let vendor_bills = db.list_vendor_bills(cid)?;
        let pos_sessions = if has_pos { db.list_pos_sessions(cid)? } else { Vec::new() };
        let pos_tables: Vec<_> = if has_pos { db.list_pos_tables(cid)?.into_iter().filter(|t| venue_ok(&t.venue_name)).collect() } else { Vec::new() };
        let kitchen_tickets: Vec<_> = if has_pos { db.list_kitchen_tickets(cid)?.into_iter().filter(|k| venue_ok(&k.venue_name)).collect() } else { Vec::new() };
        let gift_vouchers = if has_pos { db.list_gift_vouchers(cid)? } else { Vec::new() };
        let bank_transactions = db.list_bank_transactions(cid)?;
        let sepa_batches = db.list_sepa_batches(cid)?;
        let trial_balance = db.trial_balance(cid)?;
        let core_posted_revenue_minor = if sess_clone.allowed_venues.is_empty() { db.core_posted_revenue_minor(cid)? } else { 0 };
        let journal_moves = db.list_journal_moves_detailed(cid)?;
        let documents = db.list_doc_vault(cid)?;
        let sign_templates = if has_inbox { db.list_sign_templates(cid)? } else { Vec::new() };
        let sign_extras = if has_inbox { db.list_sign_extras()? } else { HashMap::new() };
        let sign_requests_raw = if has_inbox { db.list_sign_requests(cid)? } else { Vec::new() };
        let pending_sign_count = sign_requests_raw.iter().filter(|s| s.status != "signed").count();
        let sign_requests: Vec<serde_json::Value> = sign_requests_raw.into_iter().map(|s| {
            let ex = sign_extras.get(&s.id);
            let mut val = json!(s);
            if let Some(obj) = val.as_object_mut() {
                obj.insert("signature_image_b64".to_owned(), json!(ex.map_or("", |e| e.signature_image_b64.as_str())));
                obj.insert("countersigner_name".to_owned(), json!(ex.map_or("", |e| e.countersigner_name.as_str())));
                obj.insert("countersigned_at".to_owned(), json!(ex.and_then(|e| e.countersigned_at.as_deref())));
            }
            val
        }).collect();
        let workflow_rules = if has_growth { db.list_workflow_rules(cid)? } else { Vec::new() };
        let trigger_links = if has_growth { db.list_trigger_links(cid)? } else { Vec::new() };
        let capi_outbox = if has_growth { db.list_capi_outbox(cid, 100)? } else { Vec::new() };
        let roas = if has_growth { Some(db.compute_cash_roas_summary(cid)?) } else { None };
        let employees: Vec<_> = if has_hr { db.list_staff_employees(cid)?.into_iter().filter(|e| venue_ok(&e.venue_name)).collect() } else { Vec::new() };
        let shifts: Vec<_> = if has_hr { db.list_staff_shifts(cid)?.into_iter().filter(|s| venue_ok(&s.venue_name)).collect() } else { Vec::new() };
        let approvals = db.list_proposals_for_company(cid)?;
        let project_tasks: Vec<_> = if has_proj { db.list_project_tasks(cid)?.into_iter().filter(|t| venue_ok(&t.venue_name)).collect() } else { Vec::new() };
        let campaigns = if has_growth { db.list_campaigns(cid)? } else { Vec::new() };
        let custom_forms = if has_growth { db.list_custom_forms(cid)? } else { Vec::new() };
        let stock_levels = if has_inv { db.list_stock_levels(cid)? } else { Vec::new() };
        let purchase_orders = if has_inv { db.list_purchase_orders(cid)? } else { Vec::new() };
        let fixed_assets = db.list_fixed_assets(cid)?;
        let subscriptions = if has_comp { db.list_subscriptions(cid)? } else { Vec::new() };
        let loyalty_accounts = if has_pos { db.list_loyalty_accounts(cid)? } else { Vec::new() };
        let mut users = Vec::new();
        for u in db.list_app_users()? {
            if !u.allowed_companies.contains(&cid) { continue; }
            if !sess_clone.allowed_venues.is_empty() {
                let Some(au) = db.get_auth_user_by_email(&u.email)? else { continue; };
                if au.allowed_venues.is_empty() || !au.allowed_venues.iter().all(|v| venue_ok(v)) { continue; }
            }
            users.push(u);
        }
        let company_entities: Vec<_> = db.list_company_entities()?.into_iter().filter(|c| allowed.contains(&c.id)).collect();
        let transport_outbox = if has_inbox { db.list_transport_outbox(cid)? } else { Vec::new() };
        let modules = Some(mod_state);
        let ops_pulse = if has_pos || has_hr { Some(db.compute_ops_live_pulse(cid)?) } else { None };
        let allowed_table_ids: HashSet<u64> = pos_tables.iter().map(|t| t.id).collect();
        let pos_voids: Vec<_> = if has_pos {
            db.list_pos_void_audit(cid)?.into_iter().filter(|v| sess_clone.allowed_venues.is_empty() || allowed_table_ids.contains(&v.table_id)).collect()
        } else { Vec::new() };
        let bank_drivers = db.list_bank_drivers_status(cid)?;
        let bank_rails = db.list_bank_rail_configs(cid)?;
        let service_connectors = db.list_service_connectors_status(cid)?;
        let agent_notes = db.list_agent_notes(cid)?;
        let learned_rules = db.list_learned_rules(cid)?;

        let unmatched_bank_count = bank_transactions.iter().filter(|t| t.matched_ref.trim().is_empty()).count();
        let active_bookings_count = banquet_bookings.iter().filter(|b| b.state == "option" || b.state == "bestaetigt").count();
        let open_kds_count = kitchen_tickets.iter().filter(|k| !matches!(k.status.as_str(), "served" | "closed")).count();
        let open_tasks_count = project_tasks.iter().filter(|t| t.stage != "done").count();

        let mut body = serde_json::Map::new();
        body.insert("ok".to_owned(), json!(true));
        body.insert("version".to_owned(), json!(statera_core::ota_update::compiled_release_version()));
        body.insert("lean_theorems".to_owned(), json!(statera_core::LEAN_THEOREMS));
        body.insert("lean_modules".to_owned(), json!(statera_core::LEAN_PROOF_MODULES));
        body.insert("lean_oracle_vectors".to_owned(), json!(statera_core::LEAN_ORACLE_VECTORS));
        body.insert("event_seq".to_owned(), json!(seq));
        body.insert("fiscal_mode".to_owned(), json!(fiscal_mode.as_str()));
        body.insert("session".to_owned(), json!(sess_clone));
        body.insert("capabilities".to_owned(), role_capabilities_json(sess_clone.role));
        let mut auth_policy = db.get_auth_policy(cid)?;
        let is_prod = fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
        auth_policy.passkey_only = statera_core::passkey_hospitality::effective_passkey_only(is_prod, is_prod || auth_policy.passkey_only, db.count_any_master_passkeys()?);
        body.insert("auth_policy".to_owned(), json!(auth_policy));
        body.insert(
            "transports".to_owned(),
            if has_inbox {
                crate::transports::mail_sync_svc::build_bootstrap_transports_json(db, cid)
            } else {
                json!({ "mode": "disabled", "module_enabled": false })
            },
        );
        body.insert(
            "intake_summary".to_owned(),
            if has_inbox { json!(db.intake_summary(cid)?) } else { json!(null) },
        );
        let branding = db.get_company_branding(cid)?;
        body.insert("company".to_owned(), json!({
            "id": cid, "name": comp.name, "legal_form": comp.legal_form, "vat_id": comp.vat_id,
            "country": comp.country, "preset": comp.preset, "iban": company_iban, "city": comp.city,
            "street": comp.street, "postal_code": comp.postal_code, "phone": comp.phone, "email": comp.email,
            "hrb_ref": comp.hrb_ref, "managing_director": comp.managing_director, "registry_court": comp.registry_court,
            "beraternummer": comp.beraternummer, "mandantennummer": comp.mandantennummer, "steuernummer": comp.steuernummer,
            "voucher_liability_account": comp.voucher_liability_account,
            "brand_color": branding.brand_color, "brand_logo_url": branding.brand_logo_url, "setup_completed_at": branding.setup_completed_at,
            "bic": std::env::var("STATERA_COMPANY_BIC").unwrap_or_default(),
            "totp_enrolled": totp_enrolled,
        }));
        body.insert("kpis".to_owned(), json!({
            "core_posted_revenue_minor": core_posted_revenue_minor,
            "pipeline_open_minor": pipeline_open_minor, "unmatched_bank_count": unmatched_bank_count,
            "pending_sign_count": pending_sign_count, "active_bookings_count": active_bookings_count,
            "documents_count": documents.len(), "inbox_count": inbox_messages.len(),
            "open_kds_count": open_kds_count, "open_tasks_count": open_tasks_count,
            "vendor_bills_count": vendor_bills.len(), "stock_skus_count": stock_levels.len(),
        }));
        body.insert("core_posted_revenue_minor".to_owned(), json!(core_posted_revenue_minor));
        body.insert("verification".to_owned(), json!(verification));
        body.insert("venues".to_owned(), json!(venues));
        body.insert("menu_items".to_owned(), json!(menu_items));
        body.insert("contacts".to_owned(), json!(contacts));
        body.insert("opportunities".to_owned(), json!(opportunities));
        body.insert("inbox_messages".to_owned(), json!(inbox_messages));
        body.insert("inbox_snippets".to_owned(), json!(inbox_snippets));
        body.insert("banquet_bookings".to_owned(), json!(banquet_bookings));
        body.insert("orders".to_owned(), json!(orders));
        body.insert("order_lines".to_owned(), json!(order_lines));
        body.insert("vendor_bills".to_owned(), json!(vendor_bills));
        body.insert("pos_sessions".to_owned(), json!(pos_sessions));
        body.insert("pos_tables".to_owned(), json!(pos_tables));
        body.insert("kitchen_tickets".to_owned(), json!(kitchen_tickets));
        body.insert("gift_vouchers".to_owned(), json!(gift_vouchers));
        body.insert("bank_transactions".to_owned(), json!(bank_transactions));
        body.insert("sepa_batches".to_owned(), json!(sepa_batches));
        body.insert("trial_balance".to_owned(), json!(trial_balance));
        body.insert("journal_moves".to_owned(), json!(journal_moves));
        body.insert("documents".to_owned(), json!(documents));
        body.insert("sign_templates".to_owned(), json!(sign_templates));
        body.insert("sign_requests".to_owned(), json!(sign_requests));
        body.insert("workflow_rules".to_owned(), json!(workflow_rules));
        body.insert("trigger_links".to_owned(), json!(trigger_links));
        body.insert("capi_outbox".to_owned(), json!(capi_outbox));
        body.insert("roas".to_owned(), json!(roas));
        body.insert("employees".to_owned(), json!(employees));
        body.insert("shifts".to_owned(), json!(shifts));
        body.insert("approvals".to_owned(), json!(approvals));
        body.insert("project_tasks".to_owned(), json!(project_tasks));
        body.insert("campaigns".to_owned(), json!(campaigns));
        body.insert("custom_forms".to_owned(), json!(custom_forms));
        body.insert("stock_levels".to_owned(), json!(stock_levels));
        body.insert("purchase_orders".to_owned(), json!(purchase_orders));
        body.insert("fixed_assets".to_owned(), json!(fixed_assets));
        body.insert("subscriptions".to_owned(), json!(subscriptions));
        body.insert("loyalty_accounts".to_owned(), json!(loyalty_accounts));
        body.insert("users".to_owned(), json!(users));
        body.insert("company_entities".to_owned(), json!(company_entities));
        body.insert("transport_outbox".to_owned(), json!(transport_outbox));
        body.insert("modules".to_owned(), json!(modules));
        body.insert("module_profiles".to_owned(), json!(statera_core::modules::VERTICAL_PROFILES));
        body.insert("ops_pulse".to_owned(), json!(ops_pulse));
        body.insert("pos_voids".to_owned(), json!(pos_voids));
        body.insert("bank_drivers".to_owned(), json!(bank_drivers));
        body.insert("bank_rails".to_owned(), json!(bank_rails));
        body.insert("service_connectors".to_owned(), json!(service_connectors));
        body.insert("agent_notes".to_owned(), json!(agent_notes));
        body.insert("learned_rules".to_owned(), json!(learned_rules));
        // External fiscal roles (Betriebsprüfer Z1, TaxAdvisor) & AiAgent (Cedar ExportPii=Deny):
        // restrict bootstrap strictly to fiscal/ledger/GoBD records & routes, excluding all CRM/HR/inbox/signature/payroll PII.
        if matches!(sess_clone.role, Role::Betriebspruefer | Role::TaxAdvisor | Role::AiAgent) {
            if let Some(mods) = body.get_mut("modules").and_then(serde_json::Value::as_object_mut) {
                if let Some(ids) = mods.get_mut("enabled_ids").and_then(serde_json::Value::as_array_mut) { ids.retain(|v| v.as_str() == Some("core-ledger")); }
                if let Some(arr) = mods.get_mut("modules").and_then(serde_json::Value::as_array_mut) { arr.retain(|m| m.get("id").and_then(serde_json::Value::as_str) == Some("core-ledger")); }
                mods.insert("cartridges".to_owned(), json!([]));
                mods.insert("active_profile".to_owned(), json!(null));
                mods.insert("route_labels".to_owned(), json!({}));
                mods.insert("allowed_routes".to_owned(), json!(["overview", "accounting", "documents", "trust"]));
            }
            body.insert("module_profiles".to_owned(), json!([]));
            let mut docs_len = 0_usize;
            if let Some(docs_arr) = body.get_mut("documents").and_then(serde_json::Value::as_array_mut) {
                docs_arr.retain(|d| !matches!(d.get("category").and_then(serde_json::Value::as_str), Some("payroll_hr" | "contract_lease" | "event_banquet" | "general")));
                docs_len = docs_arr.len();
            }
            for k in [
                "contacts", "opportunities", "inbox_messages", "inbox_snippets", "banquet_bookings",
                "pos_tables", "workflow_rules", "trigger_links", "capi_outbox", "employees",
                "shifts", "approvals", "project_tasks", "campaigns", "custom_forms", "gift_vouchers",
                "loyalty_accounts", "users", "transport_outbox", "agent_notes", "sign_templates", "sign_requests",
                "kitchen_tickets", "learned_rules", "bank_rails", "bank_drivers", "service_connectors", "sepa_batches",
                "menu_items", "venues", "subscriptions", "pos_voids", "stock_levels", "purchase_orders",
            ] {
                body.insert(k.to_owned(), json!([]));
            }
            body.insert("roas".to_owned(), json!(null));
            body.insert("ops_pulse".to_owned(), json!(null));
            body.insert("transports".to_owned(), json!(null));
            body.insert("intake_summary".to_owned(), json!(null));
            if sess_clone.role == Role::AiAgent {
                body.insert("pos_sessions".to_owned(), json!([]));
                body.insert("order_lines".to_owned(), json!([]));
                if let Some(co) = body.get_mut("company").and_then(serde_json::Value::as_object_mut) { crate::json2::redact_ai_company_json(co); }
                if let Some(ces) = body.get_mut("company_entities").and_then(serde_json::Value::as_array_mut) {
                    for c in ces { if let Some(o) = c.as_object_mut() { crate::json2::redact_ai_company_json(o); } }
                }
                if let Some(a) = body.get_mut("orders").and_then(serde_json::Value::as_array_mut) { crate::json2::redact_ai_json_rows("sale.order", a); }
                if let Some(a) = body.get_mut("vendor_bills").and_then(serde_json::Value::as_array_mut) { crate::json2::redact_ai_json_rows("vendor.bill", a); }
                if let Some(a) = body.get_mut("bank_transactions").and_then(serde_json::Value::as_array_mut) { crate::json2::redact_ai_json_rows("bank.transaction", a); }
                if let Some(a) = body.get_mut("documents").and_then(serde_json::Value::as_array_mut) { crate::json2::redact_ai_json_rows("doc.file", a); }
                if let Some(a) = body.get_mut("journal_moves").and_then(serde_json::Value::as_array_mut) { crate::json2::redact_ai_json_rows("account.move", a); }
            }
            if let Some(kpis) = body.get_mut("kpis").and_then(serde_json::Value::as_object_mut) {
                kpis.insert("documents_count".to_owned(), json!(docs_len));
                for f in ["pipeline_open_minor", "inbox_count", "active_bookings_count", "open_kds_count", "open_tasks_count", "pending_sign_count", "stock_skus_count"] {
                    kpis.insert(f.to_owned(), json!(0));
                }
            }
        }
        if !sess_clone.allowed_venues.is_empty() {
            for k in [
                "trial_balance", "journal_moves", "bank_transactions", "sepa_batches", "bank_rails",
                "bank_drivers", "service_connectors", "documents", "vendor_bills", "orders", "order_lines",
                "approvals", "contacts", "opportunities", "inbox_messages", "inbox_snippets", "campaigns",
                "custom_forms", "workflow_rules", "trigger_links", "capi_outbox", "sign_templates",
                "sign_requests", "stock_levels", "purchase_orders", "fixed_assets", "subscriptions",
                "loyalty_accounts", "transport_outbox", "agent_notes", "learned_rules",
                "pos_sessions", "gift_vouchers",
            ] {
                body.insert(k.to_owned(), json!([]));
            }
            body.insert("ops_pulse".to_owned(), json!(null));
            body.insert("roas".to_owned(), json!(null));
            body.insert("transports".to_owned(), json!(null));
            body.insert("intake_summary".to_owned(), json!(null));
            if let Some(comp_obj) = body.get_mut("company").and_then(serde_json::Value::as_object_mut) {
                comp_obj.insert("iban".to_owned(), json!(""));
                comp_obj.insert("bic".to_owned(), json!(""));
            }
            if let Some(mods) = body.get_mut("modules").and_then(serde_json::Value::as_object_mut)
                && let Some(routes) = mods.get_mut("allowed_routes").and_then(serde_json::Value::as_array_mut)
            {
                routes.retain(|v| !matches!(v.as_str(), Some("apps" | "science")));
            }
            if let Some(kpis) = body.get_mut("kpis").and_then(serde_json::Value::as_object_mut) {
                for f in ["core_posted_revenue_minor", "pipeline_open_minor", "unmatched_bank_count", "pending_sign_count", "documents_count", "inbox_count", "vendor_bills_count", "stock_skus_count"] { kpis.insert(f.to_owned(), json!(0)); }
            }
            body.insert("core_posted_revenue_minor".to_owned(), json!(0));
        }
        Ok(serde_json::Value::Object(body))
    });
    match payload { Ok(val) => (StatusCode::OK, Json(val)).into_response(), Err(e) => store_err_response(&e) }
}

/// Strictly zero-leakage workspace bootstrap for hospitality floor roles
/// (`WaiterPos`, `OrderTaker`, `KitchenKds`, `HostDesk`): NEVER exposes accounting,
/// bank balances, IBANs, vendor bills, payroll/HR, CRM PII, or legal documents.
fn floor_staff_bootstrap(
    st: &AppState,
    session: statera_store::auth::AuthenticatedSession,
) -> axum::response::Response {
    let cid = session.active_company_id;
    let role = session.role;
    let allowed_venues = session.allowed_venues.clone();
    let seq = st.current_seq();
    let fiscal_mode = st.fiscal_mode;
    let can_ring_pos = eval_role_policy(role, Action::RingPos, false) == PolicyDecision::Allow;
    let can_kds = eval_role_policy(role, Action::ViewKds, false) == PolicyDecision::Allow;

    let payload = st.pool.read(move |db| {
        let comp = db.get_company(cid)?;
        let company_name = comp.name;
        let company_country = comp.country;
        let venue_ok = |vn: &str| {
            allowed_venues.is_empty()
                || allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(vn))
        };
        let mod_state = db.list_company_modules(cid)?;
        let has = |id: &str| mod_state.enabled_ids.iter().any(|m| m == id);
        let (has_pos, has_banquet, has_res) = (has("hospitality-pos"), has("banquet-events"), has("reservations-host"));
        let venues: Vec<_> = if has_banquet || has_res { db.list_venue_spaces(cid)?.into_iter().filter(|v| venue_ok(&v.venue_name)).collect() } else { Vec::new() };
        let menu_items: Vec<_> = if has_pos { db.list_menu_items(cid)?.into_iter().filter(|m| venue_ok(&m.venue_name)).collect() } else { Vec::new() };
        let pos_tables: Vec<_> = if has_pos { db.list_pos_tables(cid)?.into_iter().filter(|t| venue_ok(&t.venue_name)).collect() } else { Vec::new() };
        let kitchen_tickets: Vec<_> = if can_kds && has_pos { db.list_kitchen_tickets(cid)?.into_iter().filter(|k| venue_ok(&k.venue_name)).collect() } else { Vec::new() };
        // Venue-scoped or floor staff never receive company-wide POS session totals or raw bearer gift voucher codes.
        let pos_sessions: Vec<statera_core::pos::PosSession> = Vec::new();
        let gift_vouchers: Vec<statera_store::slice8::GiftVoucherRow> = Vec::new();
        let allowed_table_ids: HashSet<u64> = pos_tables.iter().map(|t| t.id).collect();
        let pos_voids = if can_ring_pos && has_pos {
            db.list_pos_void_audit(cid)?.into_iter().filter(|v| allowed_venues.is_empty() || allowed_table_ids.contains(&v.table_id)).collect()
        } else { Vec::new() };
        let can_banquet_diary = matches!(role, statera_core::banking::Role::HostDesk | statera_core::banking::Role::KitchenKds);
        let banquet_bookings: Vec<_> = if can_banquet_diary && has_banquet {
            db.list_banquet_bookings(cid)?.into_iter().filter(|b| venue_ok(&b.venue_name)).collect()
        } else { Vec::new() };
        let active_bookings_count = banquet_bookings
            .iter()
            .filter(|b| b.state == "option" || b.state == "bestaetigt")
            .count();
        let open_kds_count = kitchen_tickets.iter().filter(|k| !matches!(k.status.as_str(), "served" | "closed")).count();
        let mut auth_policy = db.get_auth_policy(cid)?;
        let is_prod = fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
        auth_policy.passkey_only = statera_core::passkey_hospitality::effective_passkey_only(is_prod, is_prod || auth_policy.passkey_only, db.count_any_master_passkeys()?);

        let mut body = serde_json::Map::new();
        body.insert("ok".to_owned(), json!(true));
        body.insert("version".to_owned(), json!(statera_core::ota_update::compiled_release_version()));
        body.insert("lean_theorems".to_owned(), json!(statera_core::LEAN_THEOREMS));
        body.insert("lean_modules".to_owned(), json!(statera_core::LEAN_PROOF_MODULES));
        body.insert("lean_oracle_vectors".to_owned(), json!(statera_core::LEAN_ORACLE_VECTORS));
        body.insert("event_seq".to_owned(), json!(seq));
        body.insert("fiscal_mode".to_owned(), json!(fiscal_mode.as_str()));
        body.insert("session".to_owned(), json!(session));
        body.insert("capabilities".to_owned(), role_capabilities_json(role));
        body.insert("auth_policy".to_owned(), json!(auth_policy));
        let floor_brand = db.get_company_branding(cid).ok();
        body.insert(
            "company".to_owned(),
            json!({
                "id": cid, "name": company_name, "country": company_country, "iban": "", "bic": "",
                "brand_color": floor_brand.as_ref().map_or("", |b| b.brand_color.as_str()),
                "brand_logo_url": floor_brand.as_ref().map_or("", |b| b.brand_logo_url.as_str()),
            }),
        );
        body.insert(
            "kpis".to_owned(),
            json!({
                "core_posted_revenue_minor": 0, "pipeline_open_minor": 0, "unmatched_bank_count": 0, "pending_sign_count": 0,
                "active_bookings_count": active_bookings_count, "documents_count": 0, "inbox_count": 0,
                "open_kds_count": open_kds_count, "open_tasks_count": 0,
                "vendor_bills_count": 0, "stock_skus_count": 0,
            }),
        );
        body.insert("core_posted_revenue_minor".to_owned(), json!(0));
        body.insert("verification".to_owned(), json!(null));
        body.insert("roas".to_owned(), json!(null));
        body.insert("venues".to_owned(), json!(if role.is_pos_floor_role() { venues } else { Vec::new() }));
        body.insert("menu_items".to_owned(), json!(if role.is_pos_floor_role() { menu_items } else { Vec::new() }));
        body.insert("pos_sessions".to_owned(), json!(if role.is_pos_floor_role() { pos_sessions } else { Vec::new() }));
        body.insert("pos_tables".to_owned(), json!(if role.is_pos_floor_role() { pos_tables } else { Vec::new() }));
        body.insert("kitchen_tickets".to_owned(), json!(if role.is_pos_floor_role() { kitchen_tickets } else { Vec::new() }));
        body.insert("gift_vouchers".to_owned(), json!(if role.is_pos_floor_role() { gift_vouchers } else { Vec::new() }));
        body.insert("pos_voids".to_owned(), json!(if role.is_pos_floor_role() { pos_voids } else { Vec::new() }));
        body.insert("banquet_bookings".to_owned(), json!(if role.is_pos_floor_role() { banquet_bookings } else { Vec::new() }));
        let floor_enabled: Vec<String> = mod_state.enabled_ids.into_iter().filter(|id| {
            if role == Role::LabTechnician { matches!(id.as_str(), "science-lab-ops" | "team-hr-de" | "venue-edge-ops" | "voice-blackbox") }
            else if role.is_pos_floor_role() { matches!(id.as_str(), "hospitality-pos" | "reservations-host" | "delivery-aggregators" | "voice-blackbox") || (can_banquet_diary && id.as_str() == "banquet-events") }
            else if role == Role::Technician { matches!(id.as_str(), "venue-edge-ops" | "team-hr-de" | "voice-blackbox") }
            else { matches!(id.as_str(), "team-hr-de" | "venue-edge-ops" | "voice-blackbox") }
        }).collect();
        let has_sci = floor_enabled.iter().any(|m| m == "science-lab-ops");
        let has_edge = floor_enabled.iter().any(|m| m == "venue-edge-ops");
        let has_pos = floor_enabled.iter().any(|m| m == "hospitality-pos")
            || (role == Role::HostDesk && floor_enabled.iter().any(|m| m == "reservations-host"));
        let has_bq = floor_enabled.iter().any(|m| m == "banquet-events");
        let floor_routes: Vec<&str> = match role {
            Role::LabTechnician if has_sci && allowed_venues.is_empty() => vec!["science", "trust"],
            Role::Technician if has_edge => vec!["edge", "trust"],
            _ if !role.is_pos_floor_role() => vec!["trust"],
            _ => match (has_pos, can_banquet_diary && has_bq) {
                (true, true) => vec!["pos", "banquet"],
                (true, false) => vec!["pos"],
                (false, true) => vec!["banquet"],
                (false, false) => vec!["trust"],
            },
        };
        body.insert(
            "modules".to_owned(),
            json!({ "enabled_ids": floor_enabled, "allowed_routes": floor_routes, "modules": [], "cartridges": [] }),
        );
        for empty_key in [
            "contacts", "opportunities", "inbox_messages", "inbox_snippets",
            "orders", "order_lines", "vendor_bills", "bank_transactions", "sepa_batches",
            "trial_balance", "journal_moves", "documents", "sign_templates", "sign_requests",
            "workflow_rules", "trigger_links", "capi_outbox", "employees", "shifts", "approvals",
            "project_tasks", "campaigns", "custom_forms", "stock_levels", "purchase_orders",
            "fixed_assets", "subscriptions", "loyalty_accounts", "users", "company_entities",
            "transport_outbox",
        ] {
            body.insert(empty_key.to_owned(), json!([]));
        }
        Ok(serde_json::Value::Object(body))
    });
    match payload {
        Ok(val) => (StatusCode::OK, Json(val)).into_response(),
        Err(e) => store_err_response(&e),
    }
}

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
        let comp = db.get_company(cid).ok();
        let company_name = comp
            .as_ref()
            .map_or_else(|| "Statera Company".to_owned(), |c| c.name.clone());
        let company_iban = comp
            .as_ref()
            .map(|c| c.iban.clone())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| std::env::var("STATERA_COMPANY_IBAN").ok())
            .unwrap_or_else(|| "DE89370400440532013000".to_owned());
        let company_country = comp
            .as_ref()
            .map_or_else(|| "DE".to_owned(), |c| c.country.clone());
        let company_preset = comp
            .as_ref()
            .map_or_else(|| "de_skr03".to_owned(), |c| c.preset.clone());

        let verification = db.verify_all().ok();
        let venues = db.list_venue_spaces(cid).unwrap_or_default();
        let default_venue = venues
            .first()
            .map_or_else(|| "Main Venue".to_owned(), |v| v.venue_name.clone());
        let menu_items = db.list_menu_items(cid).unwrap_or_default();
        let contacts_raw = db.list_crm_contacts(cid).unwrap_or_default();
        let metas: HashMap<u64, ContactMetaRow> = db
            .list_contact_metas()
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.contact_id, m))
            .collect();
        let contacts: Vec<serde_json::Value> = contacts_raw
            .into_iter()
            .map(|c| {
                let meta = metas.get(&c.id);
                let attr = db.get_attribution(c.id).ok().flatten();
                json!({
                    "id": c.id,
                    "name": c.name,
                    "email_lower": c.email_lower,
                    "phone_e164": c.phone_e164,
                    "global_dnd": c.global_dnd,
                    "email_dnd": c.email_dnd,
                    "sms_dnd": c.sms_dnd,
                    "whatsapp_dnd": c.whatsapp_dnd,
                    "tags": c.tags,
                    "source_utm": c.source_utm,
                    "lead_score": meta.map_or(55, |m| m.lead_score),
                    "segment": meta.map_or("Lead", |m| m.segment.as_str()),
                    "company_name": meta.map_or("", |m| m.company_name.as_str()),
                    "preferred_venue": meta.map_or(default_venue.as_str(), |m| m.preferred_venue.as_str()),
                    "notes": meta.map_or("", |m| m.notes.as_str()),
                    "attribution": attr,
                })
            })
            .collect();
        let opp_extras = db.list_opp_extras().unwrap_or_default();
        let opportunities_raw = db.list_crm_opportunities(cid).unwrap_or_default();
        let pipeline_open_minor: u64 = opportunities_raw
            .iter()
            .filter(|o| o.status == statera_core::growth::OppStatus::Open)
            .map(|o| o.monetary_value_minor)
            .sum();
        let opportunities: Vec<serde_json::Value> = opportunities_raw
            .into_iter()
            .map(|o| {
                let ex = opp_extras.get(&o.id);
                let mut val = json!(o);
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("expected_close".to_owned(), json!(ex.map_or("", |e| e.0.as_str())));
                    obj.insert("lost_reason".to_owned(), json!(ex.map_or("", |e| e.1.as_str())));
                }
                val
            })
            .collect();

        let inbox_messages = db.list_inbox_messages(cid, 200).unwrap_or_default();
        let inbox_snippets = db.list_inbox_snippets(cid).unwrap_or_default();
        let banquet_bookings = db.list_banquet_bookings(cid).unwrap_or_default();
        let orders = db.list_sales_orders(cid).unwrap_or_default();
        let order_ids: HashSet<u64> = orders.iter().map(|o| o.id).collect();
        let order_lines: Vec<_> = db
            .list_all_order_lines()
            .unwrap_or_default()
            .into_iter()
            .filter(|l| order_ids.contains(&l.order_id))
            .collect();
        let vendor_bills = db.list_vendor_bills(cid).unwrap_or_default();
        let pos_sessions = db.list_pos_sessions(cid).unwrap_or_default();
        let pos_tables = db.list_pos_tables(cid).unwrap_or_default();
        let kitchen_tickets = db.list_kitchen_tickets(cid).unwrap_or_default();
        let gift_vouchers = db.list_gift_vouchers(cid).unwrap_or_default();
        let bank_transactions = db.list_bank_transactions(cid).unwrap_or_default();
        let sepa_batches = db.list_sepa_batches(cid).unwrap_or_default();
        let trial_balance = db.trial_balance(cid).unwrap_or_default();
        let journal_moves = db.list_journal_moves_detailed(cid).unwrap_or_default();
        let documents = db.list_doc_vault(cid).unwrap_or_default();
        let sign_templates = db.list_sign_templates(cid).unwrap_or_default();
        let sign_extras = db.list_sign_extras().unwrap_or_default();
        let sign_requests_raw = db.list_sign_requests(cid).unwrap_or_default();
        let pending_sign_count = sign_requests_raw.iter().filter(|s| s.status != "signed").count();
        let sign_requests: Vec<serde_json::Value> = sign_requests_raw
            .into_iter()
            .map(|s| {
                let ex = sign_extras.get(&s.id);
                let mut val = json!(s);
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("signature_image_b64".to_owned(), json!(ex.map_or("", |e| e.signature_image_b64.as_str())));
                    obj.insert("countersigner_name".to_owned(), json!(ex.map_or("", |e| e.countersigner_name.as_str())));
                    obj.insert("countersigned_at".to_owned(), json!(ex.and_then(|e| e.countersigned_at.as_deref())));
                }
                val
            })
            .collect();
        let workflow_rules = db.list_workflow_rules(cid).unwrap_or_default();
        let trigger_links = db.list_trigger_links(cid).unwrap_or_default();
        let capi_outbox = db.list_capi_outbox(cid, 100).unwrap_or_default();
        let roas = db.compute_cash_roas_summary(cid).ok();
        let employees = db.list_staff_employees(cid).unwrap_or_default();
        let shifts = db.list_staff_shifts(cid).unwrap_or_default();
        let approvals = db.list_proposals_for_company(cid).unwrap_or_default();
        let project_tasks = db.list_project_tasks(cid).unwrap_or_default();
        let campaigns = db.list_campaigns(cid).unwrap_or_default();
        let custom_forms = db.list_custom_forms(cid).unwrap_or_default();
        let stock_levels = db.list_stock_levels(cid).unwrap_or_default();
        let purchase_orders = db.list_purchase_orders(cid).unwrap_or_default();
        let fixed_assets = db.list_fixed_assets(cid).unwrap_or_default();
        let subscriptions = db.list_subscriptions(cid).unwrap_or_default();
        let loyalty_accounts = db.list_loyalty_accounts(cid).unwrap_or_default();
        let users = db.list_app_users().unwrap_or_default();
        let company_entities: Vec<_> = db
            .list_company_entities()
            .unwrap_or_default()
            .into_iter()
            .filter(|c| allowed.contains(&c.id))
            .collect();
        let transport_outbox = db.list_transport_outbox(cid).unwrap_or_default();
        let modules = db.list_company_modules(cid).ok();
        let ops_pulse = db.compute_ops_live_pulse(cid).ok();
        let pos_voids = db.list_pos_void_audit(cid).unwrap_or_default();
        let bank_drivers = db.list_bank_drivers_status(cid).unwrap_or_default();
        let bank_rails = db.list_bank_rail_configs(cid).unwrap_or_default();
        let service_connectors = db.list_service_connectors_status(cid).unwrap_or_default();
        let agent_notes = db.list_agent_notes(cid).unwrap_or_default();
        let learned_rules = db.list_learned_rules(cid).unwrap_or_default();

        let unmatched_bank_count = bank_transactions.iter().filter(|t| t.matched_ref.trim().is_empty()).count();
        let active_bookings_count = banquet_bookings.iter().filter(|b| b.state == "option" || b.state == "bestaetigt").count();
        let open_kds_count = kitchen_tickets.iter().filter(|k| k.status != "served").count();
        let open_tasks_count = project_tasks.iter().filter(|t| t.stage != "done").count();

        let mut body = serde_json::Map::new();
        body.insert("ok".to_owned(), json!(true));
        body.insert("version".to_owned(), json!(env!("CARGO_PKG_VERSION")));
        body.insert("lean_theorems".to_owned(), json!(statera_core::LEAN_THEOREMS));
        body.insert("lean_modules".to_owned(), json!(statera_core::LEAN_PROOF_MODULES));
        body.insert("lean_oracle_vectors".to_owned(), json!(statera_core::LEAN_ORACLE_VECTORS));
        body.insert("event_seq".to_owned(), json!(seq));
        body.insert("fiscal_mode".to_owned(), json!(fiscal_mode.as_str()));
        body.insert("session".to_owned(), json!(sess_clone));
        body.insert("capabilities".to_owned(), role_capabilities_json(sess_clone.role));
        body.insert("auth_policy".to_owned(), json!(db.get_auth_policy(cid).ok()));
        body.insert(
            "transports".to_owned(),
            json!({
                "mode": if std::env::var("STATERA_LIVE_SMTP").as_deref() == Ok("1") { "live_smtp" } else { "safe_outbox" },
                "smtp_configured": std::env::var("STATERA_LIVE_SMTP").as_deref() == Ok("1"),
                "openwa_configured": std::env::var("STATERA_LIVE_OPENWA").as_deref() == Ok("1"),
            }),
        );
        body.insert(
            "company".to_owned(),
            json!({
                "id": cid,
                "name": company_name,
                "country": company_country,
                "preset": company_preset,
                "iban": company_iban,
                "bic": std::env::var("STATERA_COMPANY_BIC").unwrap_or_else(|_| "BELADEBEXXX".to_owned()),
            }),
        );
        body.insert(
            "kpis".to_owned(),
            json!({
                "pipeline_open_minor": pipeline_open_minor,
                "unmatched_bank_count": unmatched_bank_count,
                "pending_sign_count": pending_sign_count,
                "active_bookings_count": active_bookings_count,
                "documents_count": documents.len(),
                "inbox_count": inbox_messages.len(),
                "open_kds_count": open_kds_count,
                "open_tasks_count": open_tasks_count,
                "vendor_bills_count": vendor_bills.len(),
                "stock_skus_count": stock_levels.len(),
            }),
        );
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
        // GoBD Z1 Betriebsprüfer isolation: restrict bootstrap strictly to fiscal/ledger/GoBD records.
        if sess_clone.role == statera_core::banking::Role::Betriebspruefer {
            for k in [
                "contacts", "opportunities", "inbox_messages", "inbox_snippets", "banquet_bookings",
                "pos_tables", "workflow_rules", "trigger_links", "capi_outbox", "employees",
                "shifts", "approvals", "project_tasks", "campaigns", "custom_forms", "gift_vouchers",
                "loyalty_accounts", "users", "transport_outbox", "agent_notes", "sign_templates", "sign_requests",
                "kitchen_tickets", "learned_rules", "bank_rails", "service_connectors",
                "menu_items", "venues",
            ] {
                body.insert(k.to_owned(), json!([]));
            }
            body.insert("roas".to_owned(), json!(null));
            body.insert("ops_pulse".to_owned(), json!(null));
            if let Some(kpis) = body.get_mut("kpis").and_then(serde_json::Value::as_object_mut) {
                for f in ["pipeline_open_minor", "inbox_count", "active_bookings_count", "open_kds_count", "open_tasks_count"] {
                    kpis.insert(f.to_owned(), json!(0));
                }
            }
        }
        Ok(serde_json::Value::Object(body))
    });

    match payload {
        Ok(val) => (StatusCode::OK, Json(val)).into_response(),
        Err(e) => store_err_response(&e),
    }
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
        let comp = db.get_company(cid).ok();
        let company_name = comp
            .as_ref()
            .map_or_else(|| "Statera Venue".to_owned(), |c| c.name.clone());
        let company_country = comp
            .as_ref()
            .map_or_else(|| "DE".to_owned(), |c| c.country.clone());
        let venue_ok = |vn: &str| {
            allowed_venues.is_empty()
                || allowed_venues.iter().any(|v| v.eq_ignore_ascii_case(vn))
        };
        let venues: Vec<_> = db
            .list_venue_spaces(cid)
            .unwrap_or_default()
            .into_iter()
            .filter(|v| venue_ok(&v.venue_name))
            .collect();
        let menu_items: Vec<_> = db
            .list_menu_items(cid)
            .unwrap_or_default()
            .into_iter()
            .filter(|m| venue_ok(&m.venue_name))
            .collect();
        let pos_tables: Vec<_> = db
            .list_pos_tables(cid)
            .unwrap_or_default()
            .into_iter()
            .filter(|t| venue_ok(&t.venue_name))
            .collect();
        let kitchen_tickets: Vec<_> = if can_kds {
            db.list_kitchen_tickets(cid)
                .unwrap_or_default()
                .into_iter()
                .filter(|k| venue_ok(&k.venue_name))
                .collect()
        } else {
            Vec::new()
        };
        let pos_sessions = if can_ring_pos {
            db.list_pos_sessions(cid).unwrap_or_default()
        } else {
            Vec::new()
        };
        let gift_vouchers = if can_ring_pos {
            db.list_gift_vouchers(cid).unwrap_or_default()
        } else {
            Vec::new()
        };
        let pos_voids = if can_ring_pos {
            db.list_pos_void_audit(cid).unwrap_or_default()
        } else {
            Vec::new()
        };
        let can_banquet_diary = matches!(
            role,
            statera_core::banking::Role::HostDesk | statera_core::banking::Role::KitchenKds
        );
        let banquet_bookings: Vec<_> = if can_banquet_diary {
            db.list_banquet_bookings(cid)
                .unwrap_or_default()
                .into_iter()
                .filter(|b| venue_ok(&b.venue_name))
                .collect()
        } else {
            Vec::new()
        };
        let active_bookings_count = banquet_bookings
            .iter()
            .filter(|b| b.state == "option" || b.state == "bestaetigt")
            .count();
        let open_kds_count = kitchen_tickets.iter().filter(|k| k.status != "served").count();
        let auth_policy = db.get_auth_policy(cid).ok();

        let mut body = serde_json::Map::new();
        body.insert("ok".to_owned(), json!(true));
        body.insert("version".to_owned(), json!(env!("CARGO_PKG_VERSION")));
        body.insert("lean_theorems".to_owned(), json!(statera_core::LEAN_THEOREMS));
        body.insert("lean_modules".to_owned(), json!(statera_core::LEAN_PROOF_MODULES));
        body.insert("lean_oracle_vectors".to_owned(), json!(statera_core::LEAN_ORACLE_VECTORS));
        body.insert("event_seq".to_owned(), json!(seq));
        body.insert("fiscal_mode".to_owned(), json!(fiscal_mode.as_str()));
        body.insert("session".to_owned(), json!(session));
        body.insert("capabilities".to_owned(), role_capabilities_json(role));
        body.insert("auth_policy".to_owned(), json!(auth_policy));
        body.insert(
            "company".to_owned(),
            json!({ "id": cid, "name": company_name, "country": company_country, "iban": "", "bic": "" }),
        );
        body.insert(
            "kpis".to_owned(),
            json!({
                "pipeline_open_minor": 0, "unmatched_bank_count": 0, "pending_sign_count": 0,
                "active_bookings_count": active_bookings_count, "documents_count": 0, "inbox_count": 0,
                "open_kds_count": open_kds_count, "open_tasks_count": 0,
                "vendor_bills_count": 0, "stock_skus_count": 0,
            }),
        );
        body.insert("verification".to_owned(), json!(null));
        body.insert("roas".to_owned(), json!(null));
        body.insert("venues".to_owned(), json!(venues));
        body.insert("menu_items".to_owned(), json!(menu_items));
        body.insert("pos_sessions".to_owned(), json!(pos_sessions));
        body.insert("pos_tables".to_owned(), json!(pos_tables));
        body.insert("kitchen_tickets".to_owned(), json!(kitchen_tickets));
        body.insert("gift_vouchers".to_owned(), json!(gift_vouchers));
        body.insert("pos_voids".to_owned(), json!(pos_voids));
        body.insert("banquet_bookings".to_owned(), json!(banquet_bookings));
        let floor_enabled: Vec<String> = db.list_company_modules(cid).map_or_else(
            |_| vec!["hospitality-pos".to_owned()],
            |m| {
                m.enabled_ids
                    .into_iter()
                    .filter(|id| {
                        matches!(
                            id.as_str(),
                            "hospitality-pos" | "reservations-host" | "delivery-aggregators" | "omarchy-workflows" | "voice-blackbox"
                        )
                    })
                    .collect()
            },
        );
        let floor_routes: Vec<&str> = if can_banquet_diary {
            vec!["pos", "banquet"]
        } else {
            vec!["pos"]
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

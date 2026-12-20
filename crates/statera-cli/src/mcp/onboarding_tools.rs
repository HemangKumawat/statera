//! Zero-touch LLM onboarding MCP tools (`Phase 29`): mailbox setup, letterhead, BYO-AI
//! configuration, Zenchef/DISH external sync, project tasks, inbox snippets, vendor bills,
//! German bank rails, `OpenWA` `WhatsApp` connect/ingest, Calm Mail re-triage, and `GoBD` reclassify.

#![forbid(unsafe_code)]

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::attribution::SixChannel;
use statera_core::bank_drivers::{builtin_german_bank_drivers, detect_german_bank_from_iban};
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_core::service_connectors::builtin_service_connectors;
use statera_store::connectors_store::save_connector_secret_0600;
use statera_store::db::StateraDb;
use statera_store::slice10::NewVendorBill;
use statera_store::transports::UpsertTransportConfig;
use statera_store::zenchef_store::ZenchefBookRequest;

use crate::mcp::ops_tools::{check_company, err_text, ok_text};
use crate::mcp::phase18_tools::resolve_http_mcp_role;
use crate::transports::mail_sync_svc::{MAIL_VAULT_SLUG, VAULT_REF_PREFIX};

fn preset_hosts(preset: &str) -> (&'static str, &'static str) {
    match preset.trim().to_ascii_lowercase().as_str() {
        "ionos" | "1und1" => ("imap.ionos.de", "smtp.ionos.de"),
        "gmail" | "gmail_xoauth2" | "google" => ("imap.gmail.com", "smtp.gmail.com"),
        "m365" | "outlook" => ("outlook.office365.com", "smtp.office365.com"),
        "strato" => ("imap.strato.de", "smtp.strato.de"),
        "all-inkl" | "allinkl" => ("kasserver.com", "kasserver.com"),
        "hetzner" => ("mail.your-server.de", "mail.your-server.de"),
        _ => ("", ""),
    }
}

fn require_admin_role(db: &StateraDb, cap: &AgentCapability, cid: u64, action: Action) -> Result<(), Value> {
    let role_opt = resolve_http_mcp_role(db, cap, cid).map_err(err_text)?;
    if let Some(role) = role_opt
        && (!matches!(role, Role::Owner | Role::Manager)
            || eval_role_policy(role, action, false) != PolicyDecision::Allow)
    {
        return Err(err_text(format!(
            "Forbidden: role '{}' cannot invoke this onboarding MCP tool",
            role.as_str()
        )));
    }
    Ok(())
}

fn s_arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

pub(crate) fn handle_onboarding_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return match name {
            "statera_email_setup" | "statera_email_status" | "statera_company_letterhead_update"
            | "statera_ai_provider_configure" | "statera_zenchef_sync" | "statera_project_task_create"
            | "statera_project_task_list" | "statera_inbox_snippet_create" | "statera_inbox_snippet_list"
            | "statera_vendor_bill_create" | "statera_bank_rail_connect" | "statera_openwa_connect"
            | "statera_openwa_ingest" | "statera_calm_mail_retriage" | "statera_docs_reclassify" => Some(e),
            _ => None,
        },
    };
    match name {
        "statera_email_setup" => Some(handle_email_setup(db, cap, cid, args)),
        "statera_email_status" => Some(handle_email_status(db, cid)),
        "statera_company_letterhead_update" => Some(handle_letterhead(db, cap, cid, args)),
        "statera_ai_provider_configure" => Some(handle_ai_provider(db, cap, cid, args)),
        "statera_zenchef_sync" => Some(handle_zenchef_sync(db, cap, cid, args)),
        "statera_project_task_create" => Some(handle_task_create(db, cap, cid, args)),
        "statera_project_task_list" => Some(match db.list_project_tasks(cid) {
            Ok(tasks) => ok_text(&json!({ "ok": true, "tasks": tasks })),
            Err(e) => err_text(e.to_string()),
        }),
        "statera_inbox_snippet_create" => {
            if let Err(e) = require_admin_role(db, cap, cid, Action::EditCrm) { return Some(e); }
            let ch = { let v = s_arg(args, "channel"); if v.is_empty() { "All" } else { v } };
            Some(match db.upsert_inbox_snippet(cid, s_arg(args, "title"), ch, s_arg(args, "body")) {
                Ok(row) => ok_text(&json!({ "ok": true, "snippet": row })),
                Err(e) => err_text(e.to_string()),
            })
        }
        "statera_inbox_snippet_list" => Some(match db.list_inbox_snippets(cid) {
            Ok(snippets) => ok_text(&json!({ "ok": true, "snippets": snippets })),
            Err(e) => err_text(e.to_string()),
        }),
        "statera_vendor_bill_create" => Some(handle_vendor_bill(db, cap, cid, args)),
        "statera_bank_rail_connect" => Some(handle_bank_connect(db, cap, cid, args)),
        "statera_openwa_connect" => Some(handle_openwa_connect(db, cap, cid, args)),
        "statera_openwa_ingest" => Some(handle_openwa_ingest(db, cap, cid, args)),
        "statera_calm_mail_retriage" => {
            if let Err(e) = require_admin_role(db, cap, cid, Action::EditCrm) { return Some(e); }
            let extra: Vec<String> = args
                .get("extra_known_emails")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect())
                .unwrap_or_default();
            Some(match db.retriage_screener_from_history(cid, "", &extra) {
                Ok(res) => ok_text(&json!({ "ok": true, "result": res })),
                Err(e) => err_text(e.to_string()),
            })
        }
        "statera_docs_reclassify" => {
            if let Err(e) = require_admin_role(db, cap, cid, Action::MutateLedger) { return Some(e); }
            Some(match db.reclassify_general_documents(cid) {
                Ok((inspected, updated)) => ok_text(&json!({ "ok": true, "inspected": inspected, "reclassified": updated })),
                Err(e) => err_text(e.to_string()),
            })
        }
        _ => None,
    }
}

fn handle_email_setup(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::MutateLedger) { return e; }
    let email = s_arg(args, "email_address");
    if !email.contains('@') { return err_text("valid email_address is required"); }
    let preset = s_arg(args, "provider_preset");
    let (def_imap, def_smtp) = preset_hosts(preset);
    let imap_host = { let h = s_arg(args, "imap_host"); if h.is_empty() { def_imap } else { h } };
    let smtp_host = { let h = s_arg(args, "smtp_host"); if h.is_empty() { def_smtp } else { h } };
    if imap_host.is_empty() { return err_text("imap_host (or known provider_preset) is required"); }
    let imap_port = args.get("imap_port").and_then(Value::as_u64).unwrap_or(993);
    let smtp_port = args.get("smtp_port").and_then(Value::as_u64).unwrap_or(587);
    let smtp_tls = { let t = s_arg(args, "smtp_tls_mode"); if t.is_empty() { "starttls" } else { t } };
    let user = { let u = s_arg(args, "username"); if u.is_empty() { email } else { u } };
    let password = s_arg(args, "password");
    let live_send = args.get("live_send").and_then(Value::as_bool).unwrap_or(false);
    let backfill = args.get("backfill_days").and_then(Value::as_u64).unwrap_or(30).clamp(1, 3650);
    let mut has_secret = false;
    if !password.is_empty()
        && let Some(vault_dir) = db.default_vault_dir()
    {
        if let Err(e) = save_connector_secret_0600(&vault_dir, cid, MAIL_VAULT_SLUG, password) {
            return err_text(e.to_string());
        }
        has_secret = true;
    }
    let marker = if has_secret { format!("{VAULT_REF_PREFIX}{MAIL_VAULT_SLUG}") } else { String::new() };
    let imap_ep = format!("{imap_host}:{imap_port}");
    let smtp_ep = if smtp_host.is_empty() { String::new() } else { format!("{smtp_host}:{smtp_port}") };
    let smtp_mode = if live_send && !smtp_ep.is_empty() { "live" } else { "safe_outbox" };
    let imap_extra = json!({ "provider_preset": preset, "use_tls": true, "auto_sync": true, "poll_interval_secs": 180, "backfill_days": backfill }).to_string();
    let smtp_extra = json!({ "provider_preset": preset, "tls_mode": smtp_tls }).to_string();
    if let Err(e) = db.upsert_transport_config(&UpsertTransportConfig {
        company_id: cid, channel: "imap", mode: "live", endpoint: &imap_ep, username: user,
        secret_ref: &marker, from_address: email, extra_json: &imap_extra, active: true,
    }) { return err_text(e.to_string()); }
    if let Err(e) = db.upsert_transport_config(&UpsertTransportConfig {
        company_id: cid, channel: "smtp", mode: smtp_mode, endpoint: &smtp_ep, username: user,
        secret_ref: &marker, from_address: email, extra_json: &smtp_extra, active: !smtp_ep.is_empty(),
    }) { return err_text(e.to_string()); }
    ok_text(&json!({
        "ok": true, "email_address": email, "imap": imap_ep, "smtp": smtp_ep,
        "send_mode": if smtp_mode == "live" { "live_send" } else { "read_and_draft_only" },
        "secret_sealed_0600": has_secret,
    }))
}

fn handle_email_status(db: &StateraDb, cid: u64) -> Value {
    let imap = db.get_transport_config(cid, "imap").ok().flatten();
    let smtp = db.get_transport_config(cid, "smtp").ok().flatten();
    let cursors = db.list_mail_sync_cursors(cid).unwrap_or_default();
    let outbox = db.outbox_metrics(cid).ok();
    ok_text(&json!({
        "ok": true,
        "imap_configured": imap.as_ref().is_some_and(|c| c.active && !c.endpoint.is_empty()),
        "imap_endpoint": imap.as_ref().map_or("", |c| c.endpoint.as_str()),
        "smtp_mode": smtp.as_ref().map_or("unconfigured", |c| c.mode.as_str()),
        "cursors": cursors,
        "outbox": outbox,
    }))
}

fn handle_letterhead(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::MutateLedger) { return e; }
    let cur = match db.get_company(cid) { Ok(c) => c, Err(e) => return err_text(e.to_string()) };
    let pick = |k: &str, prev: &str| { let v = s_arg(args, k); if v.is_empty() { prev.to_owned() } else { v.to_owned() } };
    match db.update_company_letterhead(
        cid, &pick("street", &cur.street), &pick("postal_code", &cur.postal_code),
        &pick("phone", &cur.phone), &pick("email", &cur.email), &pick("hrb_ref", &cur.hrb_ref),
        &pick("managing_director", &cur.managing_director), &pick("registry_court", &cur.registry_court),
    ) {
        Ok(company) => ok_text(&json!({ "ok": true, "company": company })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_ai_provider(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::MutateLedger) { return e; }
    let slug = s_arg(args, "slug");
    let Some(mut manifest) = builtin_service_connectors().into_iter().find(|s| s.slug == slug) else {
        return err_text(format!("unknown AI connector slug '{slug}'"));
    };
    let ep = s_arg(args, "endpoint_url");
    if !ep.is_empty() { ep.clone_into(&mut manifest.endpoint_url); }
    let model = s_arg(args, "model");
    if !model.is_empty() { model.clone_into(&mut manifest.default_model); }
    let api_key = s_arg(args, "api_key");
    let mut has_secret = false;
    if !api_key.is_empty() && let Some(vdir) = db.default_vault_dir() {
        if let Err(e) = save_connector_secret_0600(&vdir, cid, slug, api_key) { return err_text(e.to_string()); }
        has_secret = true;
    }
    let set_def = args.get("set_as_default").and_then(Value::as_bool).unwrap_or(true);
    let pub_cfg = json!({ "model": manifest.default_model, "endpoint_url": manifest.endpoint_url }).to_string();
    match db.upsert_service_connector(cid, &manifest, "mcp", "", &pub_cfg, has_secret, set_def, true) {
        Ok(row) => ok_text(&json!({ "ok": true, "connector": row })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_zenchef_sync(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::BookTable) { return e; }
    let provider = s_arg(args, "provider").to_ascii_lowercase();
    let ext_ref = s_arg(args, "external_ref");
    let venue = s_arg(args, "venue_name");
    let res_date = s_arg(args, "res_date");
    if provider.is_empty() || ext_ref.is_empty() { return err_text("provider and external_ref are required"); }
    let marker = format!("[ext:{provider}:{ext_ref}]");
    let cancel = matches!(s_arg(args, "status").to_ascii_lowercase().as_str(), "cancelled" | "canceled");
    if let Ok(list) = db.list_zenchef_reservations(cid, Some(res_date), Some(venue))
        && let Some(ex) = list.into_iter().find(|r| r.notes.contains(&marker))
    {
        if cancel && ex.status != "cancelled" {
            return match db.update_reservation_stage(cid, ex.id, "cancelled", None) {
                Ok(u) => ok_text(&json!({ "ok": true, "action": "cancelled", "reservation": u })),
                Err(e) => err_text(e.to_string()),
            };
        }
        return ok_text(&json!({ "ok": true, "action": "deduplicated", "reservation": ex }));
    }
    let raw_notes = s_arg(args, "notes");
    let notes = if raw_notes.is_empty() { marker } else { format!("{raw_notes} {marker}") };
    match db.book_zenchef_reservation(cid, &ZenchefBookRequest {
        venue_name: venue.to_owned(), res_date: res_date.to_owned(),
        start_time: s_arg(args, "start_time").to_owned(),
        party_size: args.get("party_size").and_then(Value::as_u64).unwrap_or(2).max(1),
        guest_name: s_arg(args, "guest_name").to_owned(),
        guest_email: s_arg(args, "guest_email").to_owned(),
        guest_phone: s_arg(args, "guest_phone").to_owned(),
        dietary_tags: String::new(), notes, source: format!("{provider}_bridge"), preferred_table_id: None,
    }) {
        Ok(res) => ok_text(&json!({ "ok": true, "action": "created", "reservation": res })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_task_create(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::EditCrm) { return e; }
    let prio = { let p = s_arg(args, "priority"); if p.is_empty() { "normal" } else { p } };
    match db.create_project_task(
        cid, s_arg(args, "project_name"), s_arg(args, "venue_name"), s_arg(args, "title"),
        s_arg(args, "description"), s_arg(args, "assignee"), prio, s_arg(args, "due_date"),
        args.get("linked_booking_id").and_then(Value::as_u64),
    ) {
        Ok(task) => ok_text(&json!({ "ok": true, "task": task })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_vendor_bill(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::MutateLedger) { return e; }
    let bill_date = s_arg(args, "bill_date");
    let due_date = { let d = s_arg(args, "due_date"); if d.is_empty() { bill_date } else { d } };
    match db.create_vendor_bill(cid, &NewVendorBill {
        reference: s_arg(args, "reference").to_owned(),
        supplier_name: s_arg(args, "supplier_name").to_owned(),
        venue_name: s_arg(args, "venue_name").to_owned(),
        bill_date: bill_date.to_owned(),
        due_date: due_date.to_owned(),
        net_minor: args.get("net_minor").and_then(Value::as_u64).unwrap_or(0),
        vat_rate_bps: args.get("vat_rate_bps").and_then(Value::as_u64).unwrap_or(1900),
        doc_vault_id: args.get("doc_vault_id").and_then(Value::as_u64),
    }) {
        Ok(bill) => ok_text(&json!({ "ok": true, "vendor_bill": bill })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_bank_connect(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::MutateLedger) { return e; }
    let iban = s_arg(args, "iban");
    let slug = s_arg(args, "driver_slug").trim().to_ascii_lowercase();
    let catalog = builtin_german_bank_drivers();
    let drv = if slug.is_empty() {
        let detected = detect_german_bank_from_iban(iban).matched_slug;
        catalog.into_iter().find(|d| d.slug == detected)
    } else {
        let prefixed = format!("de-{slug}");
        catalog
            .iter()
            .find(|d| d.slug == slug || d.slug == prefixed)
            .or_else(|| {
                catalog.iter().find(|d| {
                    d.slug.contains(&slug) || d.name.to_ascii_lowercase().contains(&slug)
                })
            })
            .cloned()
            .or_else(|| {
                if iban.is_empty() {
                    None
                } else {
                    let detected = detect_german_bank_from_iban(iban).matched_slug;
                    catalog.into_iter().find(|d| d.slug == detected)
                }
            })
    };
    let Some(drv) = drv else {
        return err_text("could not resolve German bank driver from driver_slug or IBAN");
    };
    let rail_ov = { let v = s_arg(args, "rail_override"); (!v.is_empty()).then_some(v) };
    let ep_ov = { let v = s_arg(args, "endpoint_override"); (!v.is_empty()).then_some(v) };
    match db.connect_bank_account_with_driver(
        cid, &drv, s_arg(args, "account_label"), iban, rail_ov, ep_ov,
        s_arg(args, "user_id"), s_arg(args, "customer_id"),
    ) {
        Ok(rail) => ok_text(&json!({ "ok": true, "driver": drv.slug, "rail": rail })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_openwa_connect(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::MutateLedger) { return e; }
    let endpoint = s_arg(args, "endpoint_url");
    if endpoint.is_empty() { return err_text("endpoint_url is required"); }
    let session_name = { let s = s_arg(args, "session_name"); if s.is_empty() { "business" } else { s } };
    let api_key = s_arg(args, "api_key");
    let live = args.get("live_send").and_then(Value::as_bool).unwrap_or(false);
    let mut has_secret = false;
    if !api_key.is_empty() && let Some(vdir) = db.default_vault_dir() {
        if let Err(e) = save_connector_secret_0600(&vdir, cid, "openwa-whatsapp", api_key) { return err_text(e.to_string()); }
        has_secret = true;
    }
    let Some(mut manifest) = builtin_service_connectors().into_iter().find(|s| s.slug == "openwa-whatsapp") else {
        return err_text("openwa-whatsapp connector missing from catalog");
    };
    endpoint.clone_into(&mut manifest.endpoint_url);
    let pub_cfg = json!({ "endpoint_url": endpoint, "session_name": session_name, "provider": "openwa" }).to_string();
    if let Err(e) = db.upsert_service_connector(cid, &manifest, "mcp", "", &pub_cfg, has_secret, false, true) {
        return err_text(e.to_string());
    }
    let marker = if has_secret { format!("{VAULT_REF_PREFIX}openwa-whatsapp") } else { String::new() };
    match db.upsert_transport_config(&UpsertTransportConfig {
        company_id: cid, channel: "whatsapp", mode: if live { "live" } else { "safe_outbox" },
        endpoint, username: session_name, secret_ref: &marker, from_address: session_name,
        extra_json: &pub_cfg, active: true,
    }) {
        Ok(cfg) => ok_text(&json!({ "ok": true, "connector": "openwa-whatsapp", "transport_mode": cfg.mode, "secret_sealed_0600": has_secret })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_openwa_ingest(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::EditCrm) { return e; }
    let phone = s_arg(args, "sender_phone");
    let body = s_arg(args, "body");
    if phone.is_empty() || body.is_empty() { return err_text("sender_phone and body are required"); }
    let ext_ref = {
        let r = s_arg(args, "external_ref");
        if r.is_empty() {
            format!("wa:{}", &statera_pqc::sha3_256_hex(format!("{phone}|{body}").as_bytes())[..24])
        } else {
            format!("wa:{r}")
        }
    };
    if db.inbox_external_ref_exists(cid, &ext_ref).unwrap_or(false) {
        return ok_text(&json!({ "ok": true, "deduplicated": true, "external_ref": ext_ref }));
    }
    let name = { let n = s_arg(args, "sender_name"); if n.is_empty() { phone } else { n } };
    let contact = match db.find_or_create_public_crm_contact(cid, name, "", phone, "openwa_whatsapp") {
        Ok((c, _)) => c,
        Err(e) => return err_text(e.to_string()),
    };
    match db.ingest_inbox_message(cid, contact.id, SixChannel::Whatsapp, "whatsapp_inbound", body, &ext_ref) {
        Ok(msg) => ok_text(&json!({ "ok": true, "deduplicated": false, "contact_id": contact.id, "message": msg })),
        Err(e) => err_text(e.to_string()),
    }
}

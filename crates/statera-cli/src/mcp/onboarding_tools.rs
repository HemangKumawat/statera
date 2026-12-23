//! Zero-touch LLM onboarding MCP tools (`Phase 29`): mailbox setup, letterhead, BYO-AI
//! configuration, external reservation sync, project tasks, inbox snippets, vendor bills,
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
use statera_store::reservations_store::DiningBookRequest;

use crate::egress::{EgressPolicy, validate_egress_url};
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
        "cloud-vps" | "your-server" => ("mail.your-server.de", "mail.your-server.de"),
        _ => ("", ""),
    }
}

fn require_read_role(db: &StateraDb, cap: &AgentCapability, cid: u64) -> Result<(), Value> {
    if let Some(role) = resolve_http_mcp_role(db, cap, cid).map_err(err_text)?
        && (!matches!(role, Role::Owner | Role::Manager) || eval_role_policy(role, Action::ExportPii, false) != PolicyDecision::Allow)
    {
        return Err(err_text(format!("Forbidden: role '{}' cannot read this onboarding MCP resource", role.as_str())));
    }
    Ok(())
}

fn require_admin_role(db: &StateraDb, cap: &AgentCapability, cid: u64, action: Action) -> Result<(), Value> {
    if !cap.allow_live_commit { return Err(err_text("Authorization guard: deny_commit_disabled")); }
    if let Some(role) = resolve_http_mcp_role(db, cap, cid).map_err(err_text)?
        && (!matches!(role, Role::Owner | Role::Manager) || eval_role_policy(role, action, false) != PolicyDecision::Allow)
    {
        return Err(err_text(format!("Forbidden: role '{}' cannot invoke this onboarding MCP tool", role.as_str())));
    }
    Ok(())
}

fn require_owner_role(db: &StateraDb, cap: &AgentCapability, cid: u64) -> Result<(), Value> {
    if !cap.allow_live_commit { return Err(err_text("Authorization guard: deny_commit_disabled")); }
    if let Some(role) = resolve_http_mcp_role(db, cap, cid).map_err(err_text)? && role != Role::Owner {
        return Err(err_text(format!("Forbidden: Owner role required (got '{}')", role.as_str())));
    }
    Ok(())
}

fn s_arg<'a>(args: &'a Value, key: &str) -> &'a str {
    args.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

pub(crate) fn handle_onboarding_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    fiscal_mode: statera_store::slice9::FiscalMode,
    name: &str,
    args: &Value,
) -> Option<Value> {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return match name {
            "statera_email_setup" | "statera_email_status" | "statera_company_letterhead_update"
            | "statera_ai_provider_configure" | "statera_reservations_sync" | "statera_project_task_create"
            | "statera_project_task_list" | "statera_inbox_snippet_create" | "statera_inbox_snippet_list"
            | "statera_vendor_bill_create" | "statera_bank_rail_connect" | "statera_openwa_connect"
            | "statera_openwa_ingest" | "statera_calm_mail_retriage" | "statera_docs_reclassify" => Some(e),
            _ => None,
        },
    };
    match name {
        "statera_email_setup" => Some(handle_email_setup(db, cap, fiscal_mode, cid, args)),
        "statera_email_status" => {
            if let Err(e) = require_read_role(db, cap, cid) { return Some(e); }
            Some(handle_email_status(db, cid))
        }
        "statera_company_letterhead_update" => Some(handle_letterhead(db, cap, cid, args)),
        "statera_ai_provider_configure" => Some(handle_ai_provider(db, cap, cid, args)),
        "statera_reservations_sync" => Some(handle_reservations_sync(db, cap, cid, args)),
        "statera_project_task_create" => Some(handle_task_create(db, cap, cid, args)),
        "statera_project_task_list" => {
            if let Err(e) = require_read_role(db, cap, cid) { return Some(e); }
            Some(match db.list_project_tasks(cid) {
                Ok(tasks) => ok_text(&json!({ "ok": true, "tasks": tasks })),
                Err(e) => err_text(e.to_string()),
            })
        }
        "statera_inbox_snippet_create" => {
            if let Err(e) = require_admin_role(db, cap, cid, Action::EditCrm) { return Some(e); }
            let ch = { let v = s_arg(args, "channel"); if v.is_empty() { "All" } else { v } };
            Some(match db.upsert_inbox_snippet(cid, s_arg(args, "title"), ch, s_arg(args, "body")) {
                Ok(row) => ok_text(&json!({ "ok": true, "snippet": row })),
                Err(e) => err_text(e.to_string()),
            })
        }
        "statera_inbox_snippet_list" => {
            if let Err(e) = require_read_role(db, cap, cid) { return Some(e); }
            Some(match db.list_inbox_snippets(cid) {
                Ok(snippets) => ok_text(&json!({ "ok": true, "snippets": snippets })),
                Err(e) => err_text(e.to_string()),
            })
        }
        "statera_vendor_bill_create" => Some(handle_vendor_bill(db, cap, cid, args)),
        "statera_bank_rail_connect" => Some(handle_bank_connect(db, cap, fiscal_mode, cid, args)),
        "statera_openwa_connect" => Some(handle_openwa_connect(db, cap, cid, args)),
        "statera_openwa_ingest" => Some(handle_openwa_ingest(db, cap, cid, args)),
        "statera_calm_mail_retriage" => {
            if let Err(e) = require_admin_role(db, cap, cid, Action::EditCrm) { return Some(e); }
            let extra: Vec<String> = args
                .get("extra_known_emails")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect())
                .unwrap_or_default();
            Some(match db.retriage_screener_from_history_with_vault(cid, "", &extra, db.default_vault_dir().as_deref()) {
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

fn handle_email_setup(db: &mut StateraDb, cap: &AgentCapability, fiscal_mode: statera_store::slice9::FiscalMode, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_owner_role(db, cap, cid) { return e; }
    let Some(email) = crate::transports::smtp_imap::extract_bare_email(s_arg(args, "email_address")) else {
        return err_text("valid email_address is required");
    };
    let is_prod = fiscal_mode == statera_store::slice9::FiscalMode::DeProd || db.is_latched_de_prod().unwrap_or(true);
    let preset = s_arg(args, "provider_preset");
    let (def_imap, def_smtp) = preset_hosts(preset);
    let imap_host = { let h = s_arg(args, "imap_host"); if h.is_empty() { def_imap } else { h } };
    let smtp_host = { let h = s_arg(args, "smtp_host"); if h.is_empty() { def_smtp } else { h } };
    let raw_smtp_tls = s_arg(args, "smtp_tls_mode");
    let req_imap_port = args.get("imap_port").and_then(Value::as_u64);
    let req_smtp_port = args.get("smtp_port").and_then(Value::as_u64);
    let def_imap_port = match req_imap_port { Some(p) => match u16::try_from(p) { Ok(v) if v > 0 => v, _ => return err_text("imap_port must be 1..=65535") }, None => 993 };
    let exp_smtp_port = match req_smtp_port { Some(p) => match u16::try_from(p) { Ok(v) if v > 0 => Some(v), _ => return err_text("smtp_port must be 1..=65535") }, None => None };
    let tls_hint = (!raw_smtp_tls.is_empty()).then_some(raw_smtp_tls).or(if exp_smtp_port == Some(465) { Some("implicit") } else { None });
    let (_, _, smtp_tls) = crate::transports::mail_sync_svc::resolve_smtp_endpoint_and_tls(smtp_host, tls_hint);
    let smtp_is_implicit = matches!(smtp_tls.to_ascii_lowercase().as_str(), "implicit" | "smtps" | "tls" | "ssl");
    let def_smtp_port = exp_smtp_port.unwrap_or(if smtp_is_implicit { 465 } else { 587 });
    let (imap_norm, imap_port) = match crate::egress::validate_mail_host_port(imap_host, def_imap_port, !is_prod) { Ok(hp) => hp, Err(e) => return err_text(format!("invalid imap_host: {e}")) };
    if req_imap_port.is_some() && imap_port != def_imap_port { return err_text(format!("conflicting inline IMAP port ({imap_port}) and explicit imap_port ({def_imap_port})")); }
    let (smtp_norm, smtp_port) = if smtp_host.is_empty() { (String::new(), def_smtp_port) } else {
        match crate::egress::validate_mail_host_port(smtp_host, def_smtp_port, !is_prod) { Ok(hp) => hp, Err(e) => return err_text(format!("invalid smtp_host: {e}")) }
    };
    if !smtp_norm.is_empty() && let Some(ep) = exp_smtp_port && smtp_port != ep { return err_text(format!("conflicting inline SMTP port ({smtp_port}) and explicit smtp_port ({ep})")); }
    let smtp_tls = if raw_smtp_tls.is_empty() && smtp_port == 465 { "implicit".to_owned() } else { smtp_tls };
    let tls_lc = smtp_tls.to_ascii_lowercase();
    let is_local_smtp = !is_prod && matches!(smtp_norm.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "::1");
    let tls_valid = matches!(tls_lc.as_str(), "starttls" | "implicit" | "smtps" | "tls" | "ssl") || (matches!(tls_lc.as_str(), "none" | "plain") && is_local_smtp);
    if !tls_valid { return err_text("invalid smtp_tls_mode: TLS (starttls/implicit) is required"); }
    let user = { let u = s_arg(args, "username"); if u.is_empty() { email.as_str() } else { u } };
    let password = s_arg(args, "password");
    if statera_store::vault_pq::is_redacted_sentinel(password) { return err_text("refusing to store redaction placeholder as mailbox password"); }
    let live_send = args.get("live_send").and_then(Value::as_bool).unwrap_or(false);
    let backfill = args.get("backfill_days").and_then(Value::as_u64).unwrap_or(30).clamp(1, 3650);
    let fmt_ep = |h: &str, p: u16| if h.contains(':') { format!("[{h}]:{p}") } else { format!("{h}:{p}") };
    let imap_ep = fmt_ep(&imap_norm, imap_port);
    let smtp_ep = if smtp_norm.is_empty() { String::new() } else { fmt_ep(&smtp_norm, smtp_port) };
    let prev_imap = db.get_transport_config(cid, "imap").ok().flatten();
    let prev_smtp = db.get_transport_config(cid, "smtp").ok().flatten();
    let vault_has_mail = match db.default_vault_dir() {
        Some(vd) => match statera_store::connectors_store::try_read_connector_secret_0600(&vd, cid, MAIL_VAULT_SLUG) {
            Ok(v) => v.is_some_and(|s| !s.trim().is_empty()),
            Err(e) => return err_text(format!("encrypted vault unreadable (fail closed): {e}")),
        },
        None => false,
    };
    let expected_mail_ref = format!("{VAULT_REF_PREFIX}{MAIL_VAULT_SLUG}");
    let is_mail_bound = |r: &str| r.trim() == expected_mail_ref || r.trim() == format!("{VAULT_REF_PREFIX}smtp-imap");
    let imap_retained = prev_imap.as_ref().is_some_and(|c| c.endpoint.eq_ignore_ascii_case(&imap_ep) && is_mail_bound(&c.secret_ref));
    let smtp_retained = smtp_ep.is_empty() || prev_smtp.as_ref().is_some_and(|c| c.endpoint.eq_ignore_ascii_case(&smtp_ep) && is_mail_bound(&c.secret_ref));
    if vault_has_mail && password.is_empty() && !(imap_retained && smtp_retained) {
        return err_text("re-enter mailbox password when changing or binding IMAP/SMTP host or port");
    }
    let mut has_secret = vault_has_mail;
    if !password.is_empty() {
        let Some(vault_dir) = db.default_vault_dir() else { return err_text("vault directory unavailable: refusing to drop mailbox password"); };
        if let Err(e) = save_connector_secret_0600(&vault_dir, cid, MAIL_VAULT_SLUG, password) { return err_text(e.to_string()); }
        has_secret = true;
    }
    let marker = if has_secret { expected_mail_ref } else { String::new() };
    let smtp_mode = if live_send && !smtp_ep.is_empty() { "live" } else { "safe_outbox" };
    let imap_extra = json!({ "provider_preset": preset, "use_tls": true, "auto_sync": true, "poll_interval_secs": 180, "backfill_days": backfill }).to_string();
    let smtp_extra = json!({ "provider_preset": preset, "tls_mode": smtp_tls }).to_string();
    let was_smtp_live = crate::transports::mail_sync_svc::is_email_live_send_enabled(db, cid);
    if let Err(e) = db.run_atomic_tx("mcp_email_setup", |tx| {
        if !was_smtp_live && smtp_mode == "live" { let _ = tx.park_safe_email_inbox_drafts(cid)?; }
        tx.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "imap", mode: "live", endpoint: &imap_ep, username: user, secret_ref: &marker, from_address: &email, extra_json: &imap_extra, active: true,
        })?;
        tx.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "smtp", mode: smtp_mode, endpoint: &smtp_ep, username: user, secret_ref: &marker, from_address: &email, extra_json: &smtp_extra, active: !smtp_ep.is_empty(),
        })?;
        if tx.get_transport_config(cid, "email")?.is_some() {
            tx.upsert_transport_config(&UpsertTransportConfig {
                company_id: cid, channel: "email", mode: smtp_mode, endpoint: &smtp_ep, username: user, secret_ref: &marker, from_address: &email, extra_json: &smtp_extra, active: !smtp_ep.is_empty(),
            })?;
        }
        Ok(())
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
    let live_send = crate::transports::mail_sync_svc::is_email_live_send_enabled(db, cid);
    ok_text(&json!({
        "ok": true, "imap_configured": imap.as_ref().is_some_and(|c| c.active && !c.endpoint.is_empty()),
        "imap_endpoint": imap.as_ref().map_or("", |c| c.endpoint.as_str()),
        "smtp_mode": if live_send { "live" } else if smtp.is_some() { "safe_outbox" } else { "unconfigured" },
        "live_send": live_send, "cursors": db.list_mail_sync_cursors(cid).unwrap_or_default(), "outbox": db.outbox_metrics(cid).ok(),
    }))
}

fn handle_letterhead(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_owner_role(db, cap, cid) { return e; }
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
    if let Err(e) = require_owner_role(db, cap, cid) { return e; }
    let slug_raw = s_arg(args, "slug").to_ascii_lowercase();
    let slug = slug_raw.as_str();
    let Some(mut manifest) = builtin_service_connectors().into_iter().find(|s| s.slug == slug) else { return err_text(format!("unknown AI connector slug '{slug}'")); };
    if !manifest.category.starts_with("ai_") { return err_text(format!("slug '{slug}' is not an AI provider connector")); }
    let prev = db.list_service_connectors_status(cid).ok().and_then(|l| l.into_iter().find(|s| s.installed && s.manifest.slug == slug));
    let prev_ep_opt = prev.as_ref().and_then(|s| {
        serde_json::from_str::<Value>(&s.config_public_json).ok()
            .and_then(|v| v.get("endpoint_url").and_then(Value::as_str).map(str::to_owned)).filter(|e| !e.trim().is_empty())
            .or_else(|| Some(s.manifest.endpoint_url.clone()).filter(|e| !e.trim().is_empty()))
    });
    let vault_has_ai = match db.default_vault_dir() {
        Some(vd) => match statera_store::connectors_store::try_read_connector_secret_0600(&vd, cid, slug) {
            Ok(v) => v.is_some_and(|s| !s.trim().is_empty()),
            Err(e) => return err_text(format!("encrypted vault unreadable (fail closed): {e}")),
        },
        None => false,
    };
    let (ep, api_key) = (s_arg(args, "endpoint_url"), s_arg(args, "api_key"));
    if statera_store::vault_pq::is_redacted_sentinel(api_key) { return err_text("refusing to store redaction placeholder as AI api_key"); }
    let policy = if slug == "ai-ollama-local" { EgressPolicy::LoopbackOnly } else { EgressPolicy::PublicHttps };
    if ep.is_empty() {
        if matches!(slug, "ai-openai-compat" | "ai-ollama-local") && let Some(pe) = prev_ep_opt {
            if let Err(e) = validate_egress_url(pe.trim(), policy) { return err_text(format!("stored endpoint_url fails egress policy: {e}")); }
            manifest.endpoint_url = pe;
        }
    } else {
        if !matches!(slug, "ai-openai-compat" | "ai-ollama-local") { return err_text(format!("endpoint_url override is forbidden for canonical cloud provider '{slug}'")); }
        if let Err(e) = validate_egress_url(ep, policy) { return err_text(format!("invalid endpoint_url: {e}")); }
        let bound_same = prev_ep_opt.as_deref().is_some_and(|pe| ep.eq_ignore_ascii_case(pe.trim()));
        if (vault_has_ai || prev.as_ref().is_some_and(|s| s.has_secret)) && api_key.is_empty() && !bound_same {
            return err_text("re-enter api_key when changing or binding endpoint_url for a connector with a sealed secret");
        }
        ep.clone_into(&mut manifest.endpoint_url);
    }
    let model = s_arg(args, "model");
    if !model.is_empty() { model.clone_into(&mut manifest.default_model); }
    if let Err(e) = statera_core::service_connectors::validate_service_manifest(&manifest) { return err_text(e); }
    let mut has_secret = vault_has_ai;
    if !api_key.is_empty() {
        let Some(vdir) = db.default_vault_dir() else { return err_text("vault directory unavailable: refusing to drop AI api_key"); };
        if let Err(e) = save_connector_secret_0600(&vdir, cid, slug, api_key) { return err_text(e.to_string()); }
        has_secret = true;
    } else if prev.is_none() && vault_has_ai {
        if let Some(vdir) = db.default_vault_dir() && let Err(e) = save_connector_secret_0600(&vdir, cid, slug, "") { return err_text(e.to_string()); }
        has_secret = false;
    }
    let set_def = args.get("set_as_default").and_then(Value::as_bool).unwrap_or(true);
    let pub_cfg = json!({ "model": manifest.default_model, "endpoint_url": manifest.endpoint_url }).to_string();
    match db.upsert_service_connector(cid, &manifest, "mcp", "", &pub_cfg, has_secret, set_def, true) {
        Ok(row) => ok_text(&json!({ "ok": true, "connector": row })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_reservations_sync(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::BookTable) { return e; }
    let provider = s_arg(args, "provider").to_ascii_lowercase();
    let ext_ref = s_arg(args, "external_ref");
    let venue = s_arg(args, "venue_name");
    let res_date = s_arg(args, "res_date");
    if provider.is_empty() || ext_ref.is_empty() { return err_text("provider and external_ref are required"); }
    let marker = format!("[ext:{provider}:{ext_ref}]");
    let cancel = matches!(s_arg(args, "status").to_ascii_lowercase().as_str(), "cancelled" | "canceled");
    if let Ok(list) = db.list_dining_reservations(cid, Some(res_date), Some(venue))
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
    if cancel {
        return ok_text(&json!({ "ok": true, "action": "already_absent" }));
    }
    let raw_notes = s_arg(args, "notes");
    let notes = if raw_notes.is_empty() { marker } else { format!("{raw_notes} {marker}") };
    match db.book_dining_reservation(cid, &DiningBookRequest {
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

fn handle_bank_connect(db: &mut StateraDb, cap: &AgentCapability, fiscal_mode: statera_store::slice9::FiscalMode, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_owner_role(db, cap, cid) { return e; }
    let iban = s_arg(args, "iban");
    let slug = s_arg(args, "driver_slug").trim().to_ascii_lowercase();
    let catalog = builtin_german_bank_drivers();
    let drv = if slug.is_empty() {
        let detected = detect_german_bank_from_iban(iban).matched_slug;
        catalog.into_iter().find(|d| d.slug == detected)
    } else {
        let prefixed = format!("de-{slug}");
        catalog.iter().find(|d| d.slug == slug || d.slug == prefixed)
            .or_else(|| catalog.iter().find(|d| d.slug.contains(&slug) || d.name.to_ascii_lowercase().contains(&slug)))
            .cloned()
            .or_else(|| (!iban.is_empty()).then(|| detect_german_bank_from_iban(iban).matched_slug).and_then(|det| catalog.into_iter().find(|d| d.slug == det)))
    };
    let Some(drv) = drv else {
        return err_text("could not resolve German bank driver from driver_slug or IBAN");
    };
    let is_prod = fiscal_mode == statera_store::slice9::FiscalMode::DeProd || db.is_latched_de_prod().unwrap_or(true);
    let rail_ov = { let v = s_arg(args, "rail_override"); (!v.is_empty()).then_some(v) };
    let def_rail = if is_prod && matches!(drv.primary_rail.as_str(), "fints_3_hbci" | "ebics_3") { "aqbanking_bridge" } else { drv.primary_rail.as_str() };
    let eff_rail = rail_ov.unwrap_or(def_rail).trim().to_ascii_lowercase();
    if is_prod && matches!(eff_rail.as_str(), "fints_3_hbci" | "ebics_3") {
        return err_text(format!("Direct '{eff_rail}' rail is disabled in de_prod; use 'aqbanking_bridge', 'psd2_open_banking', or file import"));
    }
    let ep_ov = { let v = s_arg(args, "endpoint_override"); (!v.is_empty()).then_some(v) };
    if let Some(ep) = ep_ov {
        let policy = if eff_rail == "aqbanking_bridge" { EgressPolicy::LoopbackOnly } else { EgressPolicy::PublicHttps };
        if let Err(e) = validate_egress_url(ep, policy) { return err_text(format!("invalid bank endpoint_override: {e}")); }
    }
    match db.connect_bank_account_with_driver(
        cid, &drv, s_arg(args, "account_label"), iban, Some(eff_rail.as_str()), ep_ov,
        s_arg(args, "user_id"), s_arg(args, "customer_id"),
    ) {
        Ok(rail) => ok_text(&json!({ "ok": true, "driver": drv.slug, "rail": rail })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_openwa_connect(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_owner_role(db, cap, cid) { return e; }
    let endpoint = s_arg(args, "endpoint_url");
    if endpoint.is_empty() { return err_text("endpoint_url is required"); }
    if let Err(e) = validate_egress_url(endpoint, EgressPolicy::ConnectorOrLocal) {
        return err_text(format!("invalid OpenWA endpoint_url: {e}"));
    }
    let session_name = { let s = s_arg(args, "session_name"); if s.is_empty() { "business" } else { s } };
    let api_key = s_arg(args, "api_key");
    if statera_store::vault_pq::is_redacted_sentinel(api_key) { return err_text("refusing to store redaction placeholder as OpenWA api_key"); }
    let live = args.get("live_send").and_then(Value::as_bool).unwrap_or(false);
    let prev = db.list_service_connectors_status(cid).ok()
        .and_then(|l| l.into_iter().find(|s| s.installed && s.manifest.slug == "openwa-whatsapp"));
    let prev_wa = db.get_transport_config(cid, "whatsapp").ok().flatten();
    let vault_has_wa = match db.default_vault_dir() {
        Some(vd) => match statera_store::connectors_store::try_read_connector_secret_0600(&vd, cid, "openwa-whatsapp") {
            Ok(v) => v.is_some_and(|s| !s.trim().is_empty()),
            Err(e) => return err_text(format!("encrypted vault unreadable (fail closed): {e}")),
        },
        None => false,
    };
    let expected_wa_ref = format!("{VAULT_REF_PREFIX}openwa-whatsapp");
    let prev_pub_ep = prev.as_ref().and_then(|s| {
        serde_json::from_str::<Value>(&s.config_public_json).ok()
            .and_then(|v| v.get("endpoint_url").and_then(Value::as_str).map(str::to_owned)).filter(|e| !e.trim().is_empty())
            .or_else(|| Some(s.manifest.endpoint_url.clone()).filter(|e| !e.trim().is_empty()))
    });
    let wa_transport_ok = prev_wa.as_ref().is_some_and(|c| c.endpoint.trim().eq_ignore_ascii_case(endpoint) && c.secret_ref.trim() == expected_wa_ref);
    let wa_conn_ok = prev_pub_ep.as_deref().is_none_or(|old| old.trim().eq_ignore_ascii_case(endpoint));
    if vault_has_wa && api_key.is_empty() && !(wa_transport_ok && wa_conn_ok) {
        return err_text("re-enter api_key when changing or binding OpenWA endpoint_url");
    }
    let Some(mut manifest) = builtin_service_connectors().into_iter().find(|s| s.slug == "openwa-whatsapp") else { return err_text("openwa-whatsapp connector missing from catalog"); };
    endpoint.clone_into(&mut manifest.endpoint_url);
    if let Err(e) = statera_core::service_connectors::validate_service_manifest(&manifest) { return err_text(e); }
    let mut sealed = vault_has_wa;
    if !api_key.is_empty() {
        let Some(vdir) = db.default_vault_dir() else { return err_text("vault directory unavailable: refusing to drop OpenWA api_key"); };
        if let Err(e) = save_connector_secret_0600(&vdir, cid, "openwa-whatsapp", api_key) { return err_text(e.to_string()); }
        sealed = true;
    }
    let pub_cfg = json!({ "endpoint_url": endpoint, "session": session_name, "session_name": session_name, "provider": "openwa" }).to_string();
    let marker = if sealed { expected_wa_ref } else { String::new() };
    let eff_mode = if live { "live" } else { "safe_outbox" };
    let was_wa_live = crate::transports::mail_sync_svc::is_openwa_live_send_enabled(db, cid);
    match db.run_atomic_tx("mcp_openwa_setup", |tx| {
        tx.upsert_service_connector(cid, &manifest, "mcp", "", &pub_cfg, sealed, false, true)?;
        if live && !was_wa_live { let _ = tx.park_safe_channel_inbox_drafts(cid, "whatsapp")?; }
        if tx.get_transport_config(cid, "openwa")?.is_some() {
            tx.upsert_transport_config(&UpsertTransportConfig { company_id: cid, channel: "openwa", mode: eff_mode, endpoint, username: session_name, secret_ref: &marker, from_address: session_name, extra_json: &pub_cfg, active: true })?;
        }
        tx.upsert_transport_config(&UpsertTransportConfig { company_id: cid, channel: "whatsapp", mode: eff_mode, endpoint, username: session_name, secret_ref: &marker, from_address: session_name, extra_json: &pub_cfg, active: true })
    }) {
        Ok(cfg) => ok_text(&json!({ "ok": true, "connector": "openwa-whatsapp", "transport_mode": cfg.mode, "secret_sealed_0600": sealed })),
        Err(e) => err_text(e.to_string()),
    }
}

fn handle_openwa_ingest(db: &mut StateraDb, cap: &AgentCapability, cid: u64, args: &Value) -> Value {
    if let Err(e) = require_admin_role(db, cap, cid, Action::EditCrm) { return e; }
    let (phone, body) = (s_arg(args, "sender_phone"), s_arg(args, "body"));
    if phone.is_empty() || body.is_empty() { return err_text("sender_phone and body are required"); }
    let r = s_arg(args, "external_ref");
    let ext_ref = if r.is_empty() { format!("wa:{}", &statera_pqc::sha3_256_hex(format!("{phone}|{body}").as_bytes())[..24]) } else { format!("wa:{r}") };
    if db.inbox_external_ref_exists(cid, &ext_ref).unwrap_or(false) { return ok_text(&json!({ "ok": true, "deduplicated": true, "external_ref": ext_ref })); }
    let name = { let n = s_arg(args, "sender_name"); if n.is_empty() { phone } else { n } };
    let contact = match db.find_or_create_public_crm_contact(cid, name, "", phone, "openwa_whatsapp") { Ok((c, _)) => c, Err(e) => return err_text(e.to_string()) };
    match db.ingest_inbox_message(cid, contact.id, SixChannel::Whatsapp, "whatsapp_inbound", body, &ext_ref) {
        Ok(msg) => ok_text(&json!({ "ok": true, "deduplicated": false, "contact_id": contact.id, "message": msg })), Err(e) => err_text(e.to_string()),
    }
}

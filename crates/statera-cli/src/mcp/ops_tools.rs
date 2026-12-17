//! DHH × Omarchy AI-Native Composable MCP Tools, Resources & Live Company Capability Manifest.

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::agent_manifest::{
    CLI_COMMAND_CATALOG, JSON2_MODELS_CATALOG, RUNTIME_SKILL_MAIN, RUNTIME_SKILL_RAW_INTAKE,
    filter_http_surfaces,
};
use statera_core::cartridge_registry::{
    BUNDLED_REGISTRY_TOML, parse_and_validate_cartridge_manifest, parse_registry_toml,
    search_registry,
};
use statera_store::db::StateraDb;

use crate::json2_ops::{
    execute_json2_mutation, execute_read_group, filter_and_project_records, load_model_records,
};

pub(crate) fn ok_text(v: &impl serde::Serialize) -> Value {
    json!({ "content": [{ "type": "text", "text": serde_json::to_string(v).unwrap_or_default() }] })
}

pub(crate) fn err_text(msg: impl Into<String>) -> Value {
    json!({ "isError": true, "content": [{ "type": "text", "text": msg.into() }] })
}

pub(crate) fn check_company(cap: &AgentCapability, args: &Value) -> Result<u64, Value> {
    if cap.revoked {
        return Err(err_text("AgentGate: capability revoked"));
    }
    let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
    if cap.allowed_companies.contains(&cid) {
        Ok(cid)
    } else {
        Err(err_text("AgentGate: deny_company"))
    }
}

/// Build the live, company-filtered AI-native capability manifest (routes, models, CLI catalog,
/// installed Ring-2 `x_*` cartridge schemas with exact fields, Lanyon specs & `AgentGate` bounds).
pub fn build_live_agent_manifest(
    db: &StateraDb,
    company_id: u64,
    cap: &AgentCapability,
) -> Value {
    let company = db.get_company(company_id).ok();
    let overview = db.list_company_modules(company_id).ok();
    let enabled_ids = overview.as_ref().map_or_else(Vec::new, |o| o.enabled_ids.clone());
    let active_profile = overview.as_ref().and_then(|o| o.active_profile.clone());
    let mut installed_cartridges = Vec::new();
    if let Some(ref ov) = overview {
        for c in ov.cartridges.iter().filter(|c| c.installed) {
            let fields = db
                .cartridge_workspace_schema(company_id, &c.slug)
                .map_or_else(|_| vec!["title".to_owned(), "status".to_owned()], |(_, _, f)| f);
            installed_cartridges.push(json!({
                "slug": c.slug,
                "name": c.name,
                "provides_model": c.provides_model,
                "fields": fields,
                "records_route": format!("/api/v3/modules/cartridges/{}/records", c.slug),
                "export_toml_route": format!("/api/v3/modules/cartridges/{}/manifest.toml", c.slug),
            }));
        }
    }
    json!({
        "product": "Statera",
        "version": env!("CARGO_PKG_VERSION"),
        "ai_native_architecture": "DHH Majestic Monolith x Omarchy Agent-Native",
        "company": company.map(|c| json!({ "id": c.id, "name": c.name, "country": c.country, "preset": c.preset })),
        "active_profile": active_profile,
        "enabled_modules": enabled_ids,
        "installed_cartridges": installed_cartridges,
        "registry_pack_count": parse_registry_toml(BUNDLED_REGISTRY_TOML).len(),
        "http_surfaces": filter_http_surfaces(&enabled_ids),
        "mcp_tools": crate::mcp::all_tool_definitions()
            .into_iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str).map(|n| json!({ "name": n })))
            .collect::<Vec<_>>(),
        "json2_models": JSON2_MODELS_CATALOG,
        "cli_commands": CLI_COMMAND_CATALOG,
        "mcp": {
            "stdio": "statera --db <path> mcp",
            "http_jsonrpc": "POST /api/v3/mcp",
            "resources": ["statera://doctor", "statera://manifest", "statera://skills/statera", "statera://skills/raw-data-intake", "statera://skills/meeting-crm", "statera://commands", "statera://notes"],
        },
        "verification": {
            "lean_proof_modules": statera_core::LEAN_PROOF_MODULES,
            "lean_theorems": statera_core::LEAN_THEOREMS,
            "lanyon_verified_specs": statera_core::LANYON_VERIFIED_SPECS,
            "lean_oracle_vectors": statera_core::LEAN_ORACLE_VECTORS,
        },
        "agent_gate": cap,
    })
}

pub(crate) fn extra_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_doctor",
            "description": "Run Statera's live ground-truth sensor: ledger verify, active modules, banks, CLIs, ops pulse, and open agent_notes.",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        }),
        json!({
            "name": "statera_capabilities",
            "description": "Return the live company-scoped capability manifest: enabled HTTP routes, CLI commands, /json/2/ models, and installed Ring-2 x_* cartridge fields.",
            "inputSchema": { "type": "object", "properties": { "company_id": { "type": "integer", "default": 1 } } }
        }),
        json!({
            "name": "statera_query",
            "description": "Universal /json/2/ search_read or read_group across ALL 22 core models (pos.table, pos.menu_item, zenchef.reservation, delivery.order, banquet.booking, team.shift, bank.transaction, doc.file, omarchy.workflow, agent.note, ...) AND any installed Ring-2 x_* extra cartridge.",
            "inputSchema": {
                "type": "object",
                "required": ["model"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "model": { "type": "string" },
                    "method": { "type": "string", "enum": ["search_read", "read_group"], "default": "search_read" },
                    "domain": { "type": "array", "default": [] },
                    "fields": { "type": "array", "items": { "type": "string" } },
                    "groupby": { "type": "array", "items": { "type": "string" } },
                    "limit": { "type": "integer", "default": 50 },
                    "offset": { "type": "integer", "default": 0 },
                    "order": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "statera_mutate_custom",
            "description": "Create, update, or delete records strictly inside an installed Ring-2 x_* cartridge workspace (zero Ring-0 mutation).",
            "inputSchema": {
                "type": "object",
                "required": ["model", "method"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "model": { "type": "string", "description": "Must start with x_" },
                    "method": { "type": "string", "enum": ["create", "write", "unlink"] },
                    "vals": { "type": "object" },
                    "ids": { "type": "array", "items": { "type": "integer" } }
                }
            }
        }),
        json!({
            "name": "statera_modules",
            "description": "Manage Ring-1 modules, 1-click vertical profiles, and all 50 signed Ring-2 cartridges (search registry, install, upload_toml, remove).",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["list", "toggle", "profile", "registry", "install", "upload_toml", "remove"] },
                    "id": { "type": "string" },
                    "slug": { "type": "string" },
                    "query": { "type": "string" },
                    "enabled": { "type": "boolean" },
                    "cascade": { "type": "boolean", "default": false },
                    "manifest_toml": { "type": "string" },
                    "signature_hex": { "type": "string", "description": "Mandatory pinned ML-DSA-65 detached signature hex for upload_toml verification" }
                }
            }
        }),
        json!({
            "name": "statera_workflows",
            "description": "List, toggle, or dry-run Omarchy declarative *.toml automation workflows safely.",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["list", "toggle", "dry_run"] },
                    "slug": { "type": "string" },
                    "enabled": { "type": "boolean" }
                }
            }
        }),
        json!({
            "name": "statera_notes",
            "description": "Read, add, or resolve items in the owner/agent operational task & bug queue (agent_notes).",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["list", "add", "resolve"] },
                    "title": { "type": "string" },
                    "body_md": { "type": "string" },
                    "area": { "type": "string", "default": "general" },
                    "note_id": { "type": "integer" },
                    "resolved_commit": { "type": "string", "default": "mcp-agent" }
                }
            }
        }),
    ]
}

pub(crate) fn mcp_resources_list() -> Value {
    json!({
        "resources": [
            { "uri": "statera://skills/statera", "name": "Statera Operations Skill (SKILL.md)", "mimeType": "text/markdown", "description": "Complete Omarchy-style runtime agent guide for operating Statera safely." },
            { "uri": "statera://skills/raw-data-intake", "name": "Raw-Data Intake & LLM Sorting Playbook", "mimeType": "text/markdown", "description": "Exact protocol for sorting messy folders, emails, invoices, menus & leases into Statera." },
            { "uri": "statera://manifest", "name": "Live Company Capability Manifest", "mimeType": "application/json", "description": "Enabled HTTP routes, CLI commands, /json/2/ models, and installed Ring-2 x_* schemas." },
            { "uri": "statera://doctor", "name": "Live Statera Doctor Sensor", "mimeType": "application/json", "description": "Ledger verify, active modules, banks, ops pulse, and open agent_notes." },
            { "uri": "statera://commands", "name": "Self-Describing CLI Command Table", "mimeType": "application/json", "description": "All Statera CLI commands with args, examples, and safety classes." },
            { "uri": "statera://notes", "name": "Statera Engineering Mini-Notes (01..06)", "mimeType": "application/json", "description": "Embedded Omarchy-style agent architecture notes including Mini-Note 06 Problem-Solution Ontology." },
        ]
    })
}

pub(crate) fn mcp_resources_read(db: &StateraDb, cap: &AgentCapability, uri: &str) -> Value {
    let (mime, text) = match uri {
        "statera://skills/statera" => ("text/markdown", RUNTIME_SKILL_MAIN.to_owned()),
        "statera://skills/raw-data-intake" => ("text/markdown", RUNTIME_SKILL_RAW_INTAKE.to_owned()),
        "statera://manifest" => {
            let Some(cid) = cap.allowed_companies.first().copied() else {
                return json!({ "isError": true, "error": "agent capability has no authorized companies" });
            };
            (
                "application/json",
                serde_json::to_string_pretty(&build_live_agent_manifest(db, cid, cap)).unwrap_or_default(),
            )
        }
        "statera://doctor" => {
            let Some(cid) = cap.allowed_companies.first().copied() else {
                return json!({ "isError": true, "error": "agent capability has no authorized companies" });
            };
            match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
                Ok(Some(r)) if !matches!(r, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) => {
                    return json!({ "isError": true, "error": "Forbidden: statera://doctor requires Owner or Manager role" });
                }
                Err(e) => return json!({ "isError": true, "error": e }),
                _ => {}
            }
            let doc = db.run_statera_doctor(cid).map_or_else(|e| json!({ "error": e.to_string() }), |r| json!(r));
            ("application/json", serde_json::to_string_pretty(&doc).unwrap_or_default())
        }
        "statera://commands" => ("application/json", serde_json::to_string_pretty(&CLI_COMMAND_CATALOG).unwrap_or_default()),
        "statera://notes" => ("application/json", serde_json::to_string_pretty(&statera_core::agent_manifest::EMBEDDED_MINI_NOTES.iter().map(|(f, t, b)| json!({ "file": f, "title": t, "markdown": b })).collect::<Vec<_>>()).unwrap_or_default()),
        _ => return json!({ "isError": true, "error": format!("unknown resource URI: {uri}") }),
    };
    json!({ "contents": [{ "uri": uri, "mimeType": mime, "text": text }] })
}

pub(crate) fn handle_extra_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    if let Some(res) = crate::mcp::blackbox_tools::handle_blackbox_tool(db, cap, name, args) {
        return Some(res);
    }
    if let Some(res) = crate::mcp::reputation_tools::handle_reputation_tool(db, cap, name, args) {
        return Some(res);
    }
    if let Some(res) = crate::mcp::phase17_tools::handle_phase17_tool_call(db, cap, name, args) {
        return Some(res);
    }
    if let Some(res) = crate::mcp::phase18_tools::handle_phase18_tool_call(db, cap, name, args) {
        return Some(res);
    }
    if let Some(res) = crate::mcp::intake_tools::handle_intake_tool_call(db, cap, name, args) {
        return Some(res);
    }
    let out = match name {
        "statera_doctor" => match check_company(cap, args) {
            Ok(cid) => match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
                Ok(Some(r)) if !matches!(r, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) => {
                    err_text("Forbidden: statera_doctor requires Owner or Manager role")
                }
                Err(e) => err_text(e),
                _ => db.run_statera_doctor(cid).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            },
            Err(e) => e,
        },
        "statera_capabilities" => match check_company(cap, args) {
            Ok(cid) => ok_text(&build_live_agent_manifest(db, cid, cap)),
            Err(e) => e,
        },
        "statera_query" => match check_company(cap, args) {
            Ok(cid) => {
                let model = args.get("model").and_then(Value::as_str).unwrap_or("");
                let method = args.get("method").and_then(Value::as_str).unwrap_or("search_read");
                let caller_role = match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
                    Ok(r) => r,
                    Err(e) => return Some(err_text(e)),
                };
                let lacks_pii = caller_role.is_some_and(|r| {
                    statera_core::banking::eval_role_policy(r, statera_core::banking::Action::ExportPii, false)
                        != statera_core::banking::PolicyDecision::Allow
                });
                if crate::json2::is_restricted_model(model) && lacks_pii {
                    return Some(err_text(format!("Forbidden: role lacks ExportPii/workflow scope for model '{model}'")));
                }
                match load_model_records(db, cid, model) {
                    Ok(Some(mut rows)) => {
                        if lacks_pii && model == "doc.file" {
                            rows.retain(|r| !matches!(r.get("category").and_then(Value::as_str), Some("payroll_hr" | "contract_lease")));
                        }
                        let res = if method == "read_group" {
                            execute_read_group(rows, args)
                        } else {
                            filter_and_project_records(rows, args)
                        };
                        ok_text(&json!({ "model": model, "count": res.len(), "records": res }))
                    }
                    Ok(None) => err_text(format!("unknown /json/2/ model: {model}")),
                    Err(e) => err_text(e.to_string()),
                }
            }
            Err(e) => e,
        },
        "statera_mutate_custom" => match check_company(cap, args) {
            Ok(cid) => {
                match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
                    Ok(Some(r))
                        if statera_core::banking::eval_role_policy(r, statera_core::banking::Action::MutateLedger, false)
                            != statera_core::banking::PolicyDecision::Allow =>
                    {
                        return Some(err_text("Forbidden: statera_mutate_custom requires MutateLedger permission"));
                    }
                    Err(e) => return Some(err_text(e)),
                    _ => {}
                }
                if cap.allow_live_commit {
                    let model = args.get("model").and_then(Value::as_str).unwrap_or("");
                    let method = args.get("method").and_then(Value::as_str).unwrap_or("");
                    if model.starts_with("x_") {
                        match execute_json2_mutation(db, cid, model, method, args) {
                            Ok(Some(v)) => ok_text(&json!({ "ok": true, "model": model, "method": method, "result": v })),
                            Ok(None) => err_text(format!("unsupported mutation method '{method}'")),
                            Err(e) => err_text(e.to_string()),
                        }
                    } else {
                        err_text("statera_mutate_custom is strictly confined to Ring-2 x_* models")
                    }
                } else {
                    err_text("AgentGate: deny_commit_disabled (read-only agent session)")
                }
            }
            Err(e) => e,
        },
        "statera_modules" => handle_modules_tool(db, cap, args),
        "statera_workflows" => handle_workflows_tool(db, cap, args),
        "statera_notes" => handle_notes_tool(db, cap, args),
        _ => return None,
    };
    Some(out)
}

fn handle_modules_tool(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
    if action == "list" {
        return db.list_company_modules(cid).map_or_else(|e| err_text(e.to_string()), |o| ok_text(&o));
    }
    if action == "registry" {
        let q = args.get("query").and_then(Value::as_str).unwrap_or("");
        let entries = search_registry(&parse_registry_toml(BUNDLED_REGISTRY_TOML), q);
        return ok_text(&json!({ "count": entries.len(), "entries": entries }));
    }
    if !cap.allow_live_commit {
        return err_text("AgentGate: deny_commit_disabled");
    }
    match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) if r != statera_core::banking::Role::Owner => {
            return err_text("Forbidden: Ring-1/Ring-2 module and cartridge mutations require Owner role");
        }
        Err(e) => return err_text(e),
        _ => {}
    }
    match action {
        "toggle" => {
            let id = args.get("id").and_then(Value::as_str).unwrap_or("");
            let en = args.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let cas = args.get("cascade").and_then(Value::as_bool).unwrap_or(false);
            db.set_company_module(cid, id, en, cas).map_or_else(|e| err_text(e.to_string()), |o| ok_text(&o))
        }
        "profile" => {
            let slug = args.get("slug").and_then(Value::as_str).unwrap_or("");
            db.apply_vertical_profile(cid, slug).map_or_else(|e| err_text(e.to_string()), |o| ok_text(&o))
        }
        "install" => {
            let slug = args.get("slug").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
            let in_catalog = statera_core::modules::find_builtin_cartridge(&slug).is_some()
                || statera_core::cartridge_registry::find_registry_entry(&parse_registry_toml(BUNDLED_REGISTRY_TOML), &slug).is_some();
            if !in_catalog {
                return err_text("Unknown cartridge slug — custom cartridges require signed upload_toml with valid ML-DSA-65 signature_hex");
            }
            db.install_cartridge(cid, &slug, None, None, None).map_or_else(|e| err_text(e.to_string()), |c| ok_text(&c))
        }
        "upload_toml" => {
            let raw = args.get("manifest_toml").and_then(Value::as_str).unwrap_or("");
            if raw.len() > 65_536 {
                return err_text("manifest_toml exceeds 64 KiB limit");
            }
            let sig = args.get("signature_hex").and_then(Value::as_str).unwrap_or("").trim();
            // Autonomous MCP cartridge uploads ALWAYS require a valid pinned ML-DSA-65 signature.
            if sig.is_empty() {
                return err_text("ML-DSA-65 signature_hex is mandatory for MCP cartridge uploads");
            }
            if !statera_pqc::verify_pinned_release(raw.as_bytes(), sig).unwrap_or(false) {
                return err_text("ML-DSA-65 cartridge signature verification failed");
            }
            match parse_and_validate_cartridge_manifest(raw) {
                Ok(p) => db.install_cartridge(cid, &p.slug, Some(&p.name), Some(&p.provides_model), Some(raw))
                    .map_or_else(|e| err_text(e.to_string()), |c| ok_text(&json!({ "cartridge": c, "fields": p.fields }))),
                Err(msg) => err_text(msg),
            }
        }
        "remove" => {
            let slug = args.get("slug").and_then(Value::as_str).unwrap_or("");
            db.remove_cartridge(cid, slug).map_or_else(|e| err_text(e.to_string()), |()| ok_text(&json!({ "ok": true, "removed": slug })))
        }
        _ => err_text(format!("unknown statera_modules action: {action}")),
    }
}

fn handle_workflows_tool(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r))
            if !matches!(
                r,
                statera_core::banking::Role::Owner | statera_core::banking::Role::Manager
            ) =>
        {
            return err_text("Forbidden: Omarchy workflows require Owner or Manager role");
        }
        Err(e) => return err_text(e),
        _ => {}
    }
    if !db.is_module_enabled(cid, "omarchy-workflows").unwrap_or(false) {
        return err_text("Module 'omarchy-workflows' is disabled for this company");
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
    let slug = args.get("slug").and_then(Value::as_str).unwrap_or("");
    match action {
        "list" => db.list_omarchy_workflows(cid).map_or_else(|e| err_text(e.to_string()), |w| ok_text(&w)),
        "dry_run" => {
            if !cap.allow_live_commit {
                return err_text("AgentGate: deny_commit_disabled (dry_run persists workflow run audit rows)");
            }
            db.run_omarchy_workflow(cid, slug, &json!({ "source": "mcp_dry_run" }), true, 0)
                .map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r))
        }
        "toggle" => {
            if !cap.allow_live_commit {
                return err_text("AgentGate: deny_commit_disabled");
            }
            let en = args.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            db.toggle_omarchy_workflow(cid, slug, en)
                .map_or_else(|e| err_text(e.to_string()), |w| ok_text(&w))
        }
        _ => err_text(format!("unknown statera_workflows action: {action}")),
    }
}

fn handle_notes_tool(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) if !matches!(r, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) => {
            return err_text("Forbidden: statera_notes requires Owner or Manager role");
        }
        Err(e) => return err_text(e),
        _ => {}
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("list");
    match action {
        "list" => db.list_agent_notes(cid).map_or_else(|e| err_text(e.to_string()), |n| ok_text(&n)),
        "add" => {
            if !cap.allow_live_commit {
                return err_text("AgentGate: deny_commit_disabled");
            }
            let title = args.get("title").and_then(Value::as_str).unwrap_or("");
            let body = args.get("body_md").and_then(Value::as_str).unwrap_or("");
            let area = args.get("area").and_then(Value::as_str).unwrap_or("general");
            db.create_agent_note(cid, "fix", area, title, body, "normal", &cap.agent_id)
                .map_or_else(|e| err_text(e.to_string()), |n| ok_text(&n))
        }
        "resolve" => {
            if !cap.allow_live_commit {
                return err_text("AgentGate: deny_commit_disabled");
            }
            let nid = args.get("note_id").and_then(Value::as_u64).unwrap_or(0);
            let commit = args.get("resolved_commit").and_then(Value::as_str).unwrap_or("mcp-agent");
            db.resolve_agent_note(cid, nid, commit)
                .map_or_else(|e| err_text(e.to_string()), |()| ok_text(&json!({ "ok": true, "resolved_note_id": nid })))
        }
        _ => err_text(format!("unknown statera_notes action: {action}")),
    }
}

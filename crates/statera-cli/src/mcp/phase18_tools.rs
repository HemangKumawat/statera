//! Phase 18 (`v0.6.0`) MCP tools:
//! - `statera_science_lab`: ELN, `OpenIRIS` instrument bookings, German `GefStoffV` chemicals,
//!   Cryo aliquots, deterministic dataset auto-sorting (`.czi`/`.lif`/`.nd2`/`.ome.zarr`/`.h5`),
//!   and future `x_sci.*` lab add-on hook registration.
//! - `statera_edge_tuning`: Frigate 0.17 local CCTV alert toggles, Art. 6(1)(f) legal holds,
//!   and multi-venue / university campus Wi-Fi RF/QoS/eduroam/air-gap tuning presets.

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::banking::Role;
use statera_core::science_autosort::WIFI_TUNING_PRESETS;
use statera_core::staff_diagnostics::DiagnosticScope;
use statera_store::db::StateraDb;
use statera_store::edge_tuning_store::{
    ApplyWifiPresetInput, CreateLegalHoldInput, UpsertCameraAlertRuleInput,
};
use statera_store::science_lab_store::{
    AutoSortDatasetInput, CreateSciBookingInput, RegisterSciHookInput, UpsertChemicalInput,
    UpsertExperimentInput,
};
use statera_store::staff_diag_store::{CreateFacilityTaskInput, ReportExternalOutageInput};

fn caller_email(cap: &AgentCapability) -> &str {
    cap.agent_id.strip_prefix("http-mcp:").unwrap_or(&cap.agent_id)
}

fn ok_text(v: &impl serde::Serialize) -> Value {
    json!({
        "content": [{ "type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default() }],
        "isError": false
    })
}

fn err_text(msg: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": msg.into() }], "isError": true })
}

pub(crate) fn phase18_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_science_lab",
            "description": "Operate the opt-in Science & University Research Lab OS: ELN, safety-gated OpenIRIS instrument bookings & Drittmittel billing, German GefStoffV § 6 Abs. 12 Gefahrstoffkataster + TRGS 510 checks, deterministic .czi/.lif/.nd2/.ome.zarr/.h5 auto-sorting (10y DFG lock) & extensible x_sci.* lab add-on hooks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "upsert_experiment", "book_instrument", "add_chemical", "upsert_sample", "autosort_dataset", "register_hook"],
                        "default": "overview"
                    },
                    "payload": { "type": "object" }
                }
            }
        }),
        json!({
            "name": "statera_edge_tuning",
            "description": "Configure toggleable local CCTV alert engine rules (loitering/tripwire/local-only VLM/tamper/cooldown/legal-hold) and unified multi-venue/university Wi-Fi RF/QoS/eduroam/air-gap tuning presets.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "upsert_alert_rule", "create_legal_hold", "apply_wifi_preset"],
                        "default": "overview"
                    },
                    "payload": { "type": "object" }
                }
            }
        }),
        json!({
            "name": "statera_staff_diagnostics",
            "description": "Manage real-world granular staff roles (Sweeper/Cleaner, Facility/IT Technician, Lab Tech, Temp/Contractor auto-expiring leases), opt-in break-glass scoped diagnostic grants (zero video frames, zero secrets, zero PII), external outage tracking & facility turnaround tasks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "run_probe", "report_outage", "create_task"],
                        "default": "overview"
                    },
                    "scope": { "type": "string" },
                    "payload": { "type": "object" }
                }
            }
        }),
        json!({
            "name": "statera_ota_manager",
            "description": "Inspect cryptographically signed OTA rollout status and evaluate anti-rollback, canary soak, and service-idle release gates (policy/staging/apply/rollback require full-instance Owner passkey via UI/REST API).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "evaluate"],
                        "default": "overview"
                    },
                    "release_id": { "type": "integer" }
                }
            }
        }),
        json!({
            "name": "statera_ngo",
            "description": "Read-only overview & full-text quote/AEO/media-watch search across the Nonprofit OS (SKR42 funds, grants, ZPP § 20 SGB V courses, chapters, social syndication & board reports; member/donor PII requires Owner or Manager role).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "search_quotes"],
                        "default": "overview"
                    },
                    "query": { "type": "string" }
                }
            }
        }),
    ]
}

pub(super) fn resolve_http_mcp_role(db: &StateraDb, cap: &AgentCapability, cid: u64) -> Result<Option<Role>, String> {
    let Some(actor) = cap.agent_id.strip_prefix("http-mcp:") else {
        return Ok(cap.effective_role);
    };
    match db.get_auth_user_by_email(actor) {
        Ok(Some(u)) if u.active && u.allowed_companies.contains(&cid) => {
            // Never re-escalate a down-scoped bearer token back to `u.role`.
            Ok(Some(cap.effective_role.unwrap_or(u.role)))
        }
        Ok(_) => Ok(Some(Role::AiAgent)),
        Err(e) => Err(e.to_string()),
    }
}

pub(crate) fn handle_phase18_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    fiscal_mode: statera_store::slice9::FiscalMode,
    name: &str,
    args: &Value,
) -> Option<Value> {
    if name != "statera_science_lab"
        && name != "statera_edge_tuning"
        && name != "statera_staff_diagnostics"
        && name != "statera_ota_manager"
        && name != "statera_ngo"
    {
        return None;
    }
    let cid = args.get("company_id").and_then(Value::as_u64).or_else(|| cap.allowed_companies.first().copied()).unwrap_or(1);
    if cap.revoked || !cap.allowed_companies.contains(&cid) {
        return Some(err_text(format!("company {cid} not authorized for agent {}", cap.agent_id)));
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("overview");
    let is_read_only = matches!(action, "overview" | "evaluate" | "search_quotes");
    if !is_read_only && !cap.allow_live_commit {
        return Some(err_text("Authorization guard: deny_commit_disabled"));
    }
    let payload = args.get("payload").cloned().unwrap_or_else(|| args.clone());
    let http_restricted_role = match resolve_http_mcp_role(db, cap, cid) {
        Ok(r) => r,
        Err(e) => return Some(err_text(e)),
    };

    if name == "statera_science_lab" {
        if let Some(r) = http_restricted_role
            && statera_core::banking::eval_role_policy(
                r,
                statera_core::banking::Action::OperateLabSafety,
                false,
            ) != statera_core::banking::PolicyDecision::Allow
        {
            return Some(err_text("Forbidden: role is not permitted to access Science Lab Ops"));
        }
        if !db.is_module_enabled(cid, "science-lab-ops").unwrap_or(false) {
            return Some(err_text("Module 'science-lab-ops' is disabled for this company"));
        }
        return Some(match action {
            "overview" => db.science_lab_overview(cid).map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov)),
            "upsert_experiment" => match serde_json::from_value::<UpsertExperimentInput>(payload) {
                Ok(mut inp) => {
                    caller_email(cap).clone_into(&mut inp.author_email);
                    db.upsert_sci_experiment(cid, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "experiment_id": id })))
                }
                Err(e) => err_text(format!("invalid experiment payload: {e}")),
            },
            "sign_experiment" => err_text(
                "4-eyes witness lock requires an authenticated second human user via the Statera UI or REST API (MCP agents cannot witness-lock ELN entries)",
            ),
            "book_instrument" => match serde_json::from_value::<CreateSciBookingInput>(payload) {
                Ok(inp) => db.book_sci_instrument(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, cents)| ok_text(&json!({ "booking_id": id, "total_cents": cents }))),
                Err(e) => err_text(format!("invalid booking payload: {e}")),
            },
            "add_chemical" => match serde_json::from_value::<UpsertChemicalInput>(payload) {
                Ok(inp) => db.upsert_sci_chemical_lot(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, w)| ok_text(&json!({ "chemical_id": id, "trgs510_warnings": w }))),
                Err(e) => err_text(format!("invalid chemical payload: {e}")),
            },
            "upsert_sample" => match serde_json::from_value::<statera_store::science_lab_store::UpsertSampleInput>(payload) {
                Ok(inp) => db.upsert_sci_sample_aliquot(cid, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "sample_id": id }))),
                Err(e) => err_text(format!("invalid sample payload: {e}")),
            },
            "autosort_dataset" => match serde_json::from_value::<AutoSortDatasetInput>(payload) {
                Ok(inp) => db.autosort_sci_dataset(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, d)| ok_text(&json!({ "dataset_id": id, "decision": d }))),
                Err(e) => err_text(format!("invalid dataset payload: {e}")),
            },
            "register_hook" => match serde_json::from_value::<RegisterSciHookInput>(payload) {
                Ok(inp) => db.register_sci_extension_hook(cid, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "hook_id": id }))),
                Err(e) => err_text(format!("invalid hook payload: {e}")),
            },
            other => err_text(format!("unknown statera_science_lab action: {other}")),
        });
    }

    if name == "statera_ngo" {
        if let Some(r) = http_restricted_role
            && !matches!(r, Role::Owner | Role::Manager)
        {
            return Some(err_text("Forbidden: NGO hub contains member/donor records and requires Owner or Manager role"));
        }
        let any_ngo = ["ngo-funds-grants", "ngo-courses-zpp", "ngo-outreach-chapters", "ngo-social-syndicator", "ngo-ads-studio", "ngo-watch-knowledge"]
            .iter()
            .any(|m| db.is_module_enabled(cid, m).unwrap_or(false));
        if !any_ngo {
            return Some(err_text("No NGO modules are enabled for this company (apply a nonprofit profile or enable NGO modules in App Store)"));
        }
        return Some(match action {
            "overview" => db.ngo_overview(cid).map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov)),
            "search_quotes" => {
                if !db.is_module_enabled(cid, "ngo-watch-knowledge").unwrap_or(false) {
                    return Some(err_text("Module 'ngo-watch-knowledge' is disabled for this company"));
                }
                let q = args.get("query").and_then(Value::as_str).unwrap_or("").trim();
                if q.is_empty() {
                    db.ngo_list_verified_quotes(cid).map_or_else(|e| err_text(e.to_string()), |rows| ok_text(&rows))
                } else {
                    db.ngo_verify_quote(cid, q).map_or_else(|e| err_text(e.to_string()), |res| ok_text(&res))
                }
            }
            other => err_text(format!("unknown statera_ngo action: {other}")),
        });
    }

    if name == "statera_ota_manager" {
        if let Some(r) = http_restricted_role
            && !matches!(r, Role::Owner | Role::Manager | Role::Technician | Role::LabTechnician)
        {
            return Some(err_text("Forbidden: role is not permitted to inspect OTA fleet status"));
        }
        let rid = args.get("release_id").and_then(Value::as_i64).unwrap_or(0);
        return Some(match action {
            "overview" => db.ota_overview(cid).map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov)),
            "evaluate" => {
                let pre_backup_ok = args.get("pre_backup_verified").and_then(Value::as_bool).unwrap_or(false);
                let strict_prod = fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
                db.evaluate_ota_release_for_mode(cid, rid, pre_backup_ok, false, strict_prod)
                    .map_or_else(|e| err_text(e.to_string()), |ev| ok_text(&ev))
            }
            "update_policy" | "stage_release" | "apply" | "rollback" => err_text(
                "Full-instance Owner passkey required: OTA policy, staging, apply, and rollback must be executed via the Statera UI/REST API (never via MCP)",
            ),
            other => err_text(format!("unknown statera_ota_manager action: {other}")),
        });
    }

    if name == "statera_staff_diagnostics" {
        if action == "overview"
            && let Some(r) = http_restricted_role
            && !matches!(r, Role::Owner | Role::Manager)
        {
            return Some(err_text("Forbidden: company-wide staff diagnostics overview requires Owner or Manager role"));
        }
        if matches!(action, "report_outage" | "create_task")
            && let Some(r) = http_restricted_role
            && statera_core::banking::eval_role_policy(
                r,
                statera_core::banking::Action::FacilityTask,
                false,
            ) != statera_core::banking::PolicyDecision::Allow
        {
            return Some(err_text("Forbidden: role is not permitted to create facility tasks or report outages"));
        }
        return Some(match action {
            "overview" => db.filtered_staff_diagnostics_overview(cid).map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov)),
            "create_lease" | "revoke_lease" | "grant_diag" | "revoke_diag" => err_text(
                "Human passkey session required: staff access leases and break-glass diagnostic grants must be managed via the Statera UI/REST API with venue-scope enforcement",
            ),
            "run_probe" => {
                let sc_s = args.get("scope").and_then(Value::as_str).unwrap_or("diag_external_bridges");
                let Some(sc) = DiagnosticScope::parse(sc_s) else {
                    return Some(err_text(format!("unknown diagnostic scope: {sc_s}")));
                };
                // Never synthesize Role::Manager from allow_live_commit: resolve live DB user role,
                // defaulting non-human stdio agents to AiAgent (requires active Owner/Manager break-glass grant).
                let actor = caller_email(cap);
                let probe_role = match resolve_http_mcp_role(db, cap, cid) {
                    Ok(Some(r)) => r,
                    Ok(None) => Role::AiAgent,
                    Err(e) => return Some(err_text(e)),
                };
                if let Some(req_mod) = match sc {
                    DiagnosticScope::DiagPosTsePrinters => Some("hospitality-pos"),
                    DiagnosticScope::DiagCctvHealth
                    | DiagnosticScope::DiagNetworkWifi
                    | DiagnosticScope::DiagRemoteDesk
                    | DiagnosticScope::DiagIpKvmPower => Some("venue-edge-ops"),
                    DiagnosticScope::DiagLabInstruments => Some("science-lab-ops"),
                    DiagnosticScope::DiagBlackboxLogs => Some("voice-blackbox"),
                    DiagnosticScope::DiagExternalBridges => None,
                } && !db.is_module_enabled(cid, req_mod).unwrap_or(false)
                {
                    return Some(err_text(format!("Module '{req_mod}' is disabled for this company")));
                }
                let venues = match db.get_auth_user_by_email(actor) {
                    Ok(Some(u)) => u.allowed_venues,
                    Ok(None) => Vec::new(),
                    Err(e) => return Some(err_text(format!("Authorization guard: failed to load user venue scope: {e}"))),
                };
                db.run_scoped_diagnostic_probe(cid, actor, probe_role, sc, &venues)
                    .map_or_else(|e| err_text(e.to_string()), |p| ok_text(&p))
            }
            "report_outage" => match serde_json::from_value::<ReportExternalOutageInput>(payload) {
                Ok(inp) => {
                    let Some((_, req_mod)) = statera_core::staff_diagnostics::normalize_external_system_key(&inp.system_key) else {
                        return Some(err_text(format!("Unknown external system_key '{}'", inp.system_key.trim())));
                    };
                    if let Some(req_mod) = req_mod
                        && !db.is_module_enabled(cid, req_mod).unwrap_or(false)
                    {
                        return Some(err_text(format!("Module '{req_mod}' is disabled for this company")));
                    }
                    db.report_external_outage(cid, caller_email(cap), &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "outage_id": id })))
                }
                Err(e) => err_text(format!("invalid outage payload: {e}")),
            },
            "create_task" => {
                if !db.is_module_enabled(cid, "venue-edge-ops").unwrap_or(false) {
                    return Some(err_text("Module 'venue-edge-ops' is disabled for this company"));
                }
                match serde_json::from_value::<CreateFacilityTaskInput>(payload) {
                    Ok(inp) => db.create_facility_task(cid, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "task_id": id }))),
                    Err(e) => err_text(format!("invalid task payload: {e}")),
                }
            }
            other => err_text(format!("unknown statera_staff_diagnostics action: {other}")),
        });
    }

    if let Some(r) = http_restricted_role
        && !matches!(r, Role::Owner | Role::Manager | Role::Technician)
    {
        return Some(err_text("Forbidden: Edge Ops Tuning requires Owner, Manager, or Technician role"));
    }
    if !db.is_module_enabled(cid, "venue-edge-ops").unwrap_or(false) {
        return Some(err_text("Module 'venue-edge-ops' is disabled for this company"));
    }
    Some(match action {
        "overview" => db.edge_tuning_overview(cid).map_or_else(
            |e| err_text(e.to_string()),
            |ov| ok_text(&json!({ "tuning": ov, "wifi_presets": WIFI_TUNING_PRESETS })),
        ),
        "upsert_alert_rule" => match serde_json::from_value::<UpsertCameraAlertRuleInput>(payload) {
            Ok(inp) => db.upsert_camera_alert_rule(cid, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "rule_id": id }))),
            Err(e) => err_text(format!("invalid alert rule payload: {e}")),
        },
        "create_legal_hold" => match serde_json::from_value::<CreateLegalHoldInput>(payload) {
            Ok(mut inp) => {
                caller_email(cap).clone_into(&mut inp.locked_by_email);
                db.create_camera_legal_hold(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, sha)| ok_text(&json!({ "hold_id": id, "clip_sha3_256": sha })))
            }
            Err(e) => err_text(format!("invalid legal hold payload: {e}")),
        },
        "apply_wifi_preset" => match serde_json::from_value::<ApplyWifiPresetInput>(payload) {
            Ok(inp) => db.apply_wifi_tuning_preset(cid, &inp).map_or_else(|e| err_text(e.to_string()), |p| ok_text(&p)),
            Err(e) => err_text(format!("invalid wifi preset payload: {e}")),
        },
        other => err_text(format!("unknown statera_edge_tuning action: {other}")),
    })
}

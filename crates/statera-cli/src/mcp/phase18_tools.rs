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
use statera_store::ota_store::{StageOtaReleaseInput, UpdateOtaPolicyInput};
use statera_store::science_lab_store::{
    AutoSortDatasetInput, CreateSciBookingInput, RegisterSciHookInput, UpsertChemicalInput,
    UpsertExperimentInput,
};
use statera_store::staff_diag_store::{
    CreateDiagnosticGrantInput, CreateFacilityTaskInput, CreateStaffLeaseInput,
    ReportExternalOutageInput,
};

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
                        "enum": ["overview", "upsert_experiment", "sign_experiment", "book_instrument", "add_chemical", "autosort_dataset", "register_hook"],
                        "default": "overview"
                    },
                    "experiment_id": { "type": "integer" },
                    "witness_email": { "type": "string" },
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
                        "enum": ["overview", "create_lease", "revoke_lease", "grant_diag", "revoke_diag", "run_probe", "report_outage", "create_task"],
                        "default": "overview"
                    },
                    "id": { "type": "integer" },
                    "scope": { "type": "string" },
                    "payload": { "type": "object" }
                }
            }
        }),
        json!({
            "name": "statera_ota_manager",
            "description": "Manage IWinter PQC-signed (ML-DSA-65) upstream security patch rollouts: update channel/maintenance window/hold policy, stage verified manifests, evaluate Lean-4 anti-rollback/canary/service-idle gates, execute pre-backup + atomic A/B swap or rollback.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "update_policy", "stage_release", "evaluate", "apply", "rollback"],
                        "default": "overview"
                    },
                    "release_id": { "type": "integer" },
                    "owner_override": { "type": "boolean", "default": false },
                    "payload": { "type": "object" }
                }
            }
        }),
    ]
}

pub(crate) fn handle_phase18_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    if name != "statera_science_lab"
        && name != "statera_edge_tuning"
        && name != "statera_staff_diagnostics"
        && name != "statera_ota_manager"
    {
        return None;
    }
    let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
    if cap.revoked || !cap.allowed_companies.contains(&cid) {
        return Some(err_text(format!("company {cid} not authorized for agent {}", cap.agent_id)));
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("overview");
    let payload = args.get("payload").cloned().unwrap_or_else(|| args.clone());

    if name == "statera_science_lab" {
        if !db.is_module_enabled(cid, "science-lab-ops").unwrap_or(false) {
            return Some(err_text("Module 'science-lab-ops' is disabled for this company"));
        }
        return Some(match action {
            "overview" => db.science_lab_overview(cid).map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov)),
            "upsert_experiment" => match serde_json::from_value::<UpsertExperimentInput>(payload) {
                Ok(inp) => db.upsert_sci_experiment(cid, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "experiment_id": id }))),
                Err(e) => err_text(format!("invalid experiment payload: {e}")),
            },
            "sign_experiment" => {
                let eid = args.get("experiment_id").and_then(Value::as_i64).unwrap_or(0);
                let witness = args.get("witness_email").and_then(Value::as_str).unwrap_or(&cap.agent_id);
                db.sign_sci_experiment(cid, eid, witness).map_or_else(|e| err_text(e.to_string()), |seal| ok_text(&json!({ "experiment_id": eid, "content_sha3_256": seal })))
            }
            "book_instrument" => match serde_json::from_value::<CreateSciBookingInput>(payload) {
                Ok(inp) => db.book_sci_instrument(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, cents)| ok_text(&json!({ "booking_id": id, "total_cents": cents }))),
                Err(e) => err_text(format!("invalid booking payload: {e}")),
            },
            "add_chemical" => match serde_json::from_value::<UpsertChemicalInput>(payload) {
                Ok(inp) => db.upsert_sci_chemical_lot(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, w)| ok_text(&json!({ "chemical_id": id, "trgs510_warnings": w }))),
                Err(e) => err_text(format!("invalid chemical payload: {e}")),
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

    if name == "statera_ota_manager" {
        let rid = args.get("release_id").and_then(Value::as_i64).unwrap_or(0);
        let ovr = args.get("owner_override").and_then(Value::as_bool).unwrap_or(false);
        return Some(match action {
            "overview" => db.ota_overview(cid).map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov)),
            "update_policy" => match serde_json::from_value::<UpdateOtaPolicyInput>(payload) {
                Ok(inp) => db.upsert_ota_policy(cid, &inp).map_or_else(|e| err_text(e.to_string()), |p| ok_text(&p)),
                Err(e) => err_text(format!("invalid ota policy payload: {e}")),
            },
            "stage_release" => match serde_json::from_value::<StageOtaReleaseInput>(payload) {
                Ok(inp) => db.stage_ota_release(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, sig)| ok_text(&json!({ "release_id": id, "sig_verified": sig }))),
                Err(e) => err_text(format!("invalid ota release payload: {e}")),
            },
            "evaluate" => db.evaluate_ota_release(cid, rid, true, ovr).map_or_else(|e| err_text(e.to_string()), |ev| ok_text(&ev)),
            "apply" => db.apply_ota_release(cid, rid, &cap.agent_id, ovr, false).map_or_else(|e| err_text(e.to_string()), |r| ok_text(&r)),
            "rollback" => db.manual_rollback_ota(cid, rid, &cap.agent_id, "MCP rollback request").map_or_else(|e| err_text(e.to_string()), |s| ok_text(&json!({ "active_slot": s }))),
            other => err_text(format!("unknown statera_ota_manager action: {other}")),
        });
    }

    if name == "statera_staff_diagnostics" {
        return Some(match action {
            "overview" => db.staff_diagnostics_overview(cid).map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov)),
            "create_lease" => match serde_json::from_value::<CreateStaffLeaseInput>(payload) {
                Ok(inp) => db.create_staff_access_lease(cid, &cap.agent_id, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "lease_id": id }))),
                Err(e) => err_text(format!("invalid lease payload: {e}")),
            },
            "revoke_lease" => {
                let id = args.get("id").and_then(Value::as_i64).unwrap_or(0);
                db.revoke_staff_access_lease(cid, id, &cap.agent_id).map_or_else(|e| err_text(e.to_string()), |em| ok_text(&json!({ "revoked_email": em })))
            }
            "grant_diag" => match serde_json::from_value::<CreateDiagnosticGrantInput>(payload) {
                Ok(inp) => db.grant_diagnostic_access(cid, &cap.agent_id, &inp).map_or_else(|e| err_text(e.to_string()), |(id, sha)| ok_text(&json!({ "grant_id": id, "grant_sha3_256": sha }))),
                Err(e) => err_text(format!("invalid grant payload: {e}")),
            },
            "revoke_diag" => {
                let id = args.get("id").and_then(Value::as_i64).unwrap_or(0);
                db.revoke_diagnostic_grant(cid, id, &cap.agent_id).map_or_else(|e| err_text(e.to_string()), |()| ok_text(&json!({ "revoked_grant_id": id })))
            }
            "run_probe" => {
                let sc_s = args.get("scope").and_then(Value::as_str).unwrap_or("diag_external_bridges");
                let Some(sc) = DiagnosticScope::parse(sc_s) else {
                    return Some(err_text(format!("unknown diagnostic scope: {sc_s}")));
                };
                db.run_scoped_diagnostic_probe(cid, &cap.agent_id, Role::Owner, sc)
                    .map_or_else(|e| err_text(e.to_string()), |p| ok_text(&p))
            }
            "report_outage" => match serde_json::from_value::<ReportExternalOutageInput>(payload) {
                Ok(inp) => db.report_external_outage(cid, &cap.agent_id, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "outage_id": id }))),
                Err(e) => err_text(format!("invalid outage payload: {e}")),
            },
            "create_task" => match serde_json::from_value::<CreateFacilityTaskInput>(payload) {
                Ok(inp) => db.create_facility_task(cid, &inp).map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "task_id": id }))),
                Err(e) => err_text(format!("invalid task payload: {e}")),
            },
            other => err_text(format!("unknown statera_staff_diagnostics action: {other}")),
        });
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
            Ok(inp) => db.create_camera_legal_hold(cid, &inp).map_or_else(|e| err_text(e.to_string()), |(id, sha)| ok_text(&json!({ "hold_id": id, "clip_sha3_256": sha }))),
            Err(e) => err_text(format!("invalid legal hold payload: {e}")),
        },
        "apply_wifi_preset" => match serde_json::from_value::<ApplyWifiPresetInput>(payload) {
            Ok(inp) => db.apply_wifi_tuning_preset(cid, &inp).map_or_else(|e| err_text(e.to_string()), |p| ok_text(&p)),
            Err(e) => err_text(format!("invalid wifi preset payload: {e}")),
        },
        other => err_text(format!("unknown statera_edge_tuning action: {other}")),
    })
}

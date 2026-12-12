//! MCP tools for Phase 17 opt-in modules:
//! - `statera_social_autopilot`: Postiz-style multi-channel scheduling, fingerprint approval,
//!   48h staleness checks, social comment → sentiment sync & 9-field guest complaint register.
//! - `statera_edge_ops`: DSGVO-enforced local-only CCTV camera setup/events/viewing log &
//!   multi-venue Wi-Fi monitoring / Abmahnung evidence pack generation.

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_store::db::StateraDb;
use statera_store::edge_ops_store::{
    IngestCameraEventInput, LogCameraViewingInput, UpsertCameraInput, UpsertWifiNodeInput,
};
use statera_store::social_autopilot_store::{
    SyncSocialCommentInput, UpsertChannelInput, UpsertComplaintInput, UpsertPostInput,
};

fn ok_text(v: &impl serde::Serialize) -> Value {
    json!({
        "content": [{ "type": "text", "text": serde_json::to_string_pretty(v).unwrap_or_default() }],
        "isError": false
    })
}

fn err_text(msg: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": msg.into() }],
        "isError": true
    })
}

pub(crate) fn phase17_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_social_autopilot",
            "description": "Manage Postiz-style social publishing, SHA3-256 fingerprint approval, 48h staleness alerts, social comment -> Sentiment Radar sync, and the 9-field guest complaint register (requires 'postiz-social-autopilot' module).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "upsert_channel", "draft_post", "approve_post", "publish_post", "sync_comment_to_sentiment", "upsert_complaint"],
                        "default": "overview"
                    },
                    "venue": { "type": "string" },
                    "post_id": { "type": "integer" },
                    "content_fingerprint": { "type": "string" },
                    "approver": { "type": "string" },
                    "payload": { "type": "object" }
                }
            }
        }),
        json!({
            "name": "statera_edge_ops",
            "description": "Manage DSGVO-enforced local-only CCTV cameras (Reolink/Axis/Frigate OpenVINO; zero dining/kitchen/audio/cloud) and multi-venue Wi-Fi monitoring (MikroTik/FRITZ!Box/OpenWrt/UniFi quotas, VLAN isolation & Abmahnung evidence packs; requires 'venue-edge-ops' module).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": {
                        "type": "string",
                        "enum": ["overview", "upsert_camera", "ingest_camera_event", "log_camera_viewing", "upsert_wifi_node", "wifi_evidence_pack"],
                        "default": "overview"
                    },
                    "venue": { "type": "string" },
                    "node_id": { "type": "integer" },
                    "payload": { "type": "object" }
                }
            }
        }),
    ]
}

pub(crate) fn handle_phase17_tool_call(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    if name != "statera_social_autopilot" && name != "statera_edge_ops" {
        return None;
    }
    let cid = args.get("company_id").and_then(Value::as_u64).unwrap_or(1);
    if cap.revoked || !cap.allowed_companies.contains(&cid) {
        return Some(err_text(format!("company {cid} not authorized for agent {}", cap.agent_id)));
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("overview");
    let payload = args.get("payload").cloned().unwrap_or_else(|| args.clone());

    if name == "statera_social_autopilot" {
        if !db.is_module_enabled(cid, "postiz-social-autopilot").unwrap_or(false) {
            return Some(err_text("Module 'postiz-social-autopilot' is disabled for this company"));
        }
        return Some(match action {
            "overview" => {
                let venue = args.get("venue").and_then(Value::as_str);
                db.social_autopilot_overview(cid, venue)
                    .map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov))
            }
            "upsert_channel" => match serde_json::from_value::<UpsertChannelInput>(payload) {
                Ok(inp) => db
                    .upsert_social_channel(cid, &inp)
                    .map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "channel_id": id }))),
                Err(e) => err_text(format!("invalid channel payload: {e}")),
            },
            "draft_post" => match serde_json::from_value::<UpsertPostInput>(payload) {
                Ok(inp) => db.upsert_social_post(cid, &inp).map_or_else(
                    |e| err_text(e.to_string()),
                    |(id, fp)| ok_text(&json!({ "post_id": id, "content_fingerprint": fp })),
                ),
                Err(e) => err_text(format!("invalid post payload: {e}")),
            },
            "approve_post" => {
                let post_id = args.get("post_id").and_then(Value::as_i64).unwrap_or(0);
                let fp = args.get("content_fingerprint").and_then(Value::as_str).unwrap_or("");
                let approver = args.get("approver").and_then(Value::as_str).unwrap_or(&cap.agent_id);
                db.approve_social_post(cid, post_id, fp, approver).map_or_else(
                    |e| err_text(e.to_string()),
                    |status| ok_text(&json!({ "post_id": post_id, "status": status })),
                )
            }
            "publish_post" => {
                let post_id = args.get("post_id").and_then(Value::as_i64).unwrap_or(0);
                let url = payload.get("external_post_url").and_then(Value::as_str).unwrap_or("");
                let reach = payload.get("reach_count").and_then(Value::as_i64);
                let likes = payload.get("likes_count").and_then(Value::as_i64);
                let comments = payload.get("comments_count").and_then(Value::as_i64);
                db.publish_autopilot_post(cid, post_id, url, reach, likes, comments).map_or_else(
                    |e| err_text(e.to_string()),
                    |()| ok_text(&json!({ "post_id": post_id, "status": "published" })),
                )
            }
            "sync_comment_to_sentiment" => match serde_json::from_value::<SyncSocialCommentInput>(payload) {
                Ok(inp) => db.sync_social_comment_to_sentiment(cid, &inp).map_or_else(
                    |e| err_text(e.to_string()),
                    |(rid, cid_out)| ok_text(&json!({ "review_id": rid, "complaint_id": cid_out })),
                ),
                Err(e) => err_text(format!("invalid comment payload: {e}")),
            },
            "upsert_complaint" => match serde_json::from_value::<UpsertComplaintInput>(payload) {
                Ok(inp) => db
                    .upsert_guest_complaint(cid, &inp)
                    .map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "complaint_id": id }))),
                Err(e) => err_text(format!("invalid complaint payload: {e}")),
            },
            other => err_text(format!("unknown statera_social_autopilot action: {other}")),
        });
    }

    // statera_edge_ops
    if !db.is_module_enabled(cid, "venue-edge-ops").unwrap_or(false) {
        return Some(err_text("Module 'venue-edge-ops' is disabled for this company"));
    }
    Some(match action {
        "overview" => {
            let venue = args.get("venue").and_then(Value::as_str);
            db.edge_ops_overview(cid, venue)
                .map_or_else(|e| err_text(e.to_string()), |ov| ok_text(&ov))
        }
        "upsert_camera" => match serde_json::from_value::<UpsertCameraInput>(payload) {
            Ok(inp) => db
                .upsert_edge_camera(cid, &inp)
                .map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "camera_id": id }))),
            Err(e) => err_text(format!("invalid camera payload: {e}")),
        },
        "ingest_camera_event" => match serde_json::from_value::<IngestCameraEventInput>(payload) {
            Ok(inp) => db
                .ingest_edge_camera_event(cid, &inp)
                .map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "event_id": id }))),
            Err(e) => err_text(format!("invalid camera event payload: {e}")),
        },
        "log_camera_viewing" => match serde_json::from_value::<LogCameraViewingInput>(payload) {
            Ok(inp) => db
                .log_edge_camera_viewing(cid, &inp)
                .map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "viewing_log_id": id }))),
            Err(e) => err_text(format!("invalid viewing log payload: {e}")),
        },
        "upsert_wifi_node" => match serde_json::from_value::<UpsertWifiNodeInput>(payload) {
            Ok(inp) => db
                .upsert_edge_wifi_node(cid, &inp)
                .map_or_else(|e| err_text(e.to_string()), |id| ok_text(&json!({ "wifi_node_id": id }))),
            Err(e) => err_text(format!("invalid wifi node payload: {e}")),
        },
        "wifi_evidence_pack" => {
            let node_id = args.get("node_id").and_then(Value::as_i64).unwrap_or(0);
            db.build_wifi_abmahnung_evidence_pack(cid, node_id)
                .map_or_else(|e| err_text(e.to_string()), |pack| ok_text(&pack))
        }
        other => err_text(format!("unknown statera_edge_ops action: {other}")),
    })
}

//! MCP Tools for Opt-In `reputation-reach` (Aspect Sentiment Radar & Agent-Scraped Web Presence Hub).

use serde_json::{Value, json};
use statera_core::agent_gate::AgentCapability;
use statera_core::sentiment::aspects_for_preset;
use statera_store::db::StateraDb;
use statera_store::reputation_store::{IngestReviewInput, UpsertListingInput};

fn ok_text(v: &impl serde::Serialize) -> Value {
    json!({ "content": [{ "type": "text", "text": serde_json::to_string(v).unwrap_or_default() }] })
}

fn err_text(msg: impl Into<String>) -> Value {
    json!({ "isError": true, "content": [{ "type": "text", "text": msg.into() }] })
}

fn check_company(cap: &AgentCapability, args: &Value) -> Result<u64, Value> {
    if cap.revoked {
        return Err(err_text("Authorization guard: capability revoked"));
    }
    let cid = args.get("company_id").and_then(Value::as_u64).or_else(|| cap.allowed_companies.first().copied()).unwrap_or(1);
    if cap.allowed_companies.contains(&cid) {
        Ok(cid)
    } else {
        Err(err_text("Authorization guard: deny_company"))
    }
}

pub(crate) fn reputation_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "statera_sentiment",
            "description": "Aspect-level sentiment radar across Google Maps, TripAdvisor, Booking Portals, Lieferando, Wolt, Uber Eats, EventInc, Trustpilot, etc. Actions: overview, ingest_reviews, set_reply_draft, aspects_catalog.",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["overview", "ingest_reviews", "set_reply_draft", "aspects_catalog"] },
                    "venue": { "type": "string" },
                    "preset": { "type": "string", "default": "general" },
                    "reviews": { "type": "array", "items": { "type": "object" } },
                    "review_id": { "type": "integer" },
                    "reply_draft": { "type": "string" },
                    "reply_status": { "type": "string", "enum": ["pending", "approved", "posted"], "default": "pending" }
                }
            }
        }),
        json!({
            "name": "statera_web_presence",
            "description": "Consolidated external web presence, event postings & 30d reach hub. Scrapers push listings/event pages via upsert_listings; owners/agents read total reach & NAP drift via overview.",
            "inputSchema": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "company_id": { "type": "integer", "default": 1 },
                    "action": { "type": "string", "enum": ["overview", "upsert_listings", "request_scrape"] },
                    "venue": { "type": "string" },
                    "listings": { "type": "array", "items": { "type": "object" } },
                    "targets": { "type": "array", "items": { "type": "string" } }
                }
            }
        }),
    ]
}

pub(crate) fn handle_reputation_tool(
    db: &mut StateraDb,
    cap: &AgentCapability,
    name: &str,
    args: &Value,
) -> Option<Value> {
    match name {
        "statera_sentiment" => Some(call_sentiment(db, cap, args)),
        "statera_web_presence" => Some(call_web_presence(db, cap, args)),
        _ => None,
    }
}

fn call_sentiment(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    if cap.revoked {
        return err_text("Authorization guard: capability revoked");
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("overview");
    if action == "aspects_catalog" {
        let preset = args.get("preset").and_then(Value::as_str).unwrap_or("general");
        return ok_text(&json!({ "preset": preset, "aspects": aspects_for_preset(preset) }));
    }
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    if !db.is_module_enabled(cid, "reputation-reach").unwrap_or(false) {
        return err_text("Module 'reputation-reach' is disabled for this company");
    }
    match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) if statera_core::banking::eval_role_policy(r, statera_core::banking::Action::ExportPii, false) != statera_core::banking::PolicyDecision::Allow => {
            return err_text("Forbidden: statera_sentiment requires ExportPii permission");
        }
        Err(e) => return err_text(e),
        _ => {}
    }
    match action {
        "overview" => {
            let venue = args.get("venue").and_then(Value::as_str);
            match db.reputation_and_reach_overview(cid, venue) {
                Ok(ov) => ok_text(&ov),
                Err(e) => err_text(e.to_string()),
            }
        }
        "ingest_reviews" => {
            if !cap.allow_live_commit {
                return err_text("Authorization guard: read-only session cannot ingest reviews");
            }
            let Some(arr) = args.get("reviews").and_then(Value::as_array) else {
                return err_text("reviews array required");
            };
            let mut ids = Vec::with_capacity(arr.len());
            for raw in arr {
                let Ok(inp) = serde_json::from_value::<IngestReviewInput>(raw.clone()) else {
                    return err_text("invalid review object in reviews[]");
                };
                match db.upsert_sentiment_review(cid, &inp) {
                    Ok(id) => ids.push(id),
                    Err(e) => return err_text(e.to_string()),
                }
            }
            ok_text(&json!({ "ok": true, "ingested": ids.len(), "ids": ids }))
        }
        "set_reply_draft" => {
            if !cap.allow_live_commit {
                return err_text("Authorization guard: read-only session cannot write reply drafts");
            }
            let Some(rid) = args.get("review_id").and_then(Value::as_u64) else {
                return err_text("review_id required");
            };
            let draft = args.get("reply_draft").and_then(Value::as_str).unwrap_or("");
            // Agents may only stage drafts as `pending`; human operators approve/post via UI.
            let status = "pending";
            match db.save_review_reply_draft(cid, rid, draft, status) {
                Ok(true) => ok_text(&json!({ "ok": true, "review_id": rid, "reply_status": status })),
                Ok(false) => err_text("review not found"),
                Err(e) => err_text(e.to_string()),
            }
        }
        other => err_text(format!("unknown statera_sentiment action: {other}")),
    }
}

fn call_web_presence(db: &mut StateraDb, cap: &AgentCapability, args: &Value) -> Value {
    let cid = match check_company(cap, args) {
        Ok(c) => c,
        Err(e) => return e,
    };
    if !db.is_module_enabled(cid, "reputation-reach").unwrap_or(false) {
        return err_text("Module 'reputation-reach' is disabled for this company");
    }
    match super::phase18_tools::resolve_http_mcp_role(db, cap, cid) {
        Ok(Some(r)) if statera_core::banking::eval_role_policy(r, statera_core::banking::Action::ExportPii, false) != statera_core::banking::PolicyDecision::Allow => {
            return err_text("Forbidden: statera_sentiment requires ExportPii permission");
        }
        Err(e) => return err_text(e),
        _ => {}
    }
    let action = args.get("action").and_then(Value::as_str).unwrap_or("overview");
    match action {
        "overview" => {
            let venue = args.get("venue").and_then(Value::as_str);
            match db.reputation_and_reach_overview(cid, venue) {
                Ok(ov) => ok_text(&json!({ "reach_card": ov.reach_card, "listings": ov.listings })),
                Err(e) => err_text(e.to_string()),
            }
        }
        "upsert_listings" => {
            if !cap.allow_live_commit {
                return err_text("Authorization guard: read-only session cannot upsert web presence listings");
            }
            let Some(arr) = args.get("listings").and_then(Value::as_array) else {
                return err_text("listings array required");
            };
            let mut ids = Vec::with_capacity(arr.len());
            for raw in arr {
                let Ok(inp) = serde_json::from_value::<UpsertListingInput>(raw.clone()) else {
                    return err_text("invalid listing object in listings[]");
                };
                match db.upsert_web_presence_listing(cid, &inp) {
                    Ok(id) => ids.push(id),
                    Err(e) => return err_text(e.to_string()),
                }
            }
            ok_text(&json!({ "ok": true, "synced": ids.len(), "ids": ids }))
        }
        "request_scrape" => {
            if !cap.allow_live_commit {
                return err_text("Authorization guard: read-only session cannot queue scrape jobs");
            }
            let venue = args.get("venue").and_then(Value::as_str).unwrap_or("All Locations");
            let title = format!("Scrape external web presence & reviews ({venue})");
            let body = "Scrape configured public directory listings, Google Maps, review platforms, and social channels and push back via MCP.".to_owned();
            match db.create_agent_note(cid, "scrape_task", "reputation-scrape", &title, &body, "normal", &cap.agent_id) {
                Ok(n) => ok_text(&json!({ "ok": true, "agent_note_id": n.id })),
                Err(e) => err_text(e.to_string()),
            }
        }
        other => err_text(format!("unknown statera_web_presence action: {other}")),
    }
}

//! Real outbound HTTP dispatcher for `delivery_sync_outbox` (`Lieferando`, `Wolt`, `Uber Eats`).
//!
//! Never marks a partner menu/86/status job as synced unless a configured external HTTPS partner
//! API endpoint genuinely returns `2xx`. Unconfigured channels transition honestly to
//! `awaiting_partner_endpoint` instead of silently faking `last_menu_sync_at`.

use std::time::Duration;

use reqwest::Method;

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;

/// Select the real partner REST HTTP method required by each delivery platform & sync action.
#[must_use]
pub fn delivery_outbox_http_method(platform: &str, action: &str) -> Method {
    match (platform.trim().to_ascii_lowercase().as_str(), action.trim()) {
        ("wolt" | "deliveroo" | "glovo" | "boltfood" | "doordash" | "foodora" | "dish", "sync_item_86" | "pause_store" | "resume_store") => Method::PATCH,
        ("ubereats" | "deliveroo" | "glovo" | "boltfood" | "doordash" | "foodora" | "dish", "push_full_menu")
        | ("lieferando", "push_full_menu" | "sync_item_86" | "pause_store" | "resume_store") => Method::PUT,
        _ => Method::POST,
    }
}

fn read_channel_bearer_token(vault_dir: &std::path::Path, company_id: u64, channel_id: u64, platform: &str) -> Option<String> {
    let keys = [
        format!("delivery_channel_api_key:{channel_id}"),
        format!("delivery_api:{}", platform.trim().to_ascii_lowercase()),
    ];
    for key in keys {
        if let Ok(Some(sec)) = statera_store::vault_pq::try_read_connector_secret_pq(vault_dir, company_id, &key) {
            let trimmed = sec.trim();
            if !trimmed.is_empty() && trimmed != "[VAULT]" {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

pub async fn dispatch_pending_delivery_outbox(state: &AppState) {
    let jobs = match state.pool.read(|db| db.list_pending_delivery_outbox(20)) {
        Ok(j) if !j.is_empty() => j,
        _ => return,
    };
    let vault_dir = vault_dir_for_db(&state.db_path);
    let policy = if state.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox {
        EgressPolicy::ConnectorOrLocal
    } else {
        EgressPolicy::PublicHttps
    };
    let mark_status = |cid: u64, job_id: u64, ch_id: u64, act: &str, st_s: &str, err_s: &str| {
        if let Err(e) = state.pool.write(|db| db.mark_delivery_outbox_status(job_id, ch_id, act, st_s, err_s)) {
            eprintln!("[delivery_outbox] failed persisting status '{st_s}' for job #{job_id}: {e}");
            state.emit_for(cid, "delivery", &format!("Delivery outbox status persistence error for job #{job_id}: {e}"));
        }
    };
    for job in jobs {
        if !state.pool.read(|db| db.is_module_enabled(job.company_id, "delivery-aggregators")).unwrap_or(false) {
            continue;
        }
        let target = job.target_url.trim();
        let tlc = target.to_ascii_lowercase();
        if !tlc.starts_with("https://") && !tlc.starts_with("http://") {
            mark_status(job.company_id, job.id, job.channel_id, &job.action, "awaiting_partner_endpoint", "no live partner API base URL configured on delivery channel");
            continue;
        }
        let Ok((client, parsed)) = pqc_client_for_url(target, policy, Duration::from_secs(10)).await else {
            mark_status(job.company_id, job.id, job.channel_id, &job.action, "dead_letter", "delivery partner URL blocked by SSRF egress policy");
            continue;
        };
        let method = delivery_outbox_http_method(&job.platform, &job.action);
        let mut req = client
            .request(method, parsed)
            .header("content-type", "application/json")
            .header("x-statera-delivery-action", &job.action);
        if let Some(tok) = read_channel_bearer_token(&vault_dir, job.company_id, job.channel_id, &job.platform) {
            req = req.bearer_auth(tok);
        }
        let resp = req.body(job.payload_json.clone()).send().await;
        match resp {
            Ok(r) if r.status().is_success() => {
                mark_status(job.company_id, job.id, job.channel_id, &job.action, "sent", "");
            }
            Ok(r) => {
                let next_st = if job.attempts + 1 >= 5 { "dead_letter" } else { "retrying" };
                let err = format!("partner HTTP {}", r.status().as_u16());
                mark_status(job.company_id, job.id, job.channel_id, &job.action, next_st, &err);
            }
            Err(e) => {
                let next_st = if job.attempts + 1 >= 5 { "dead_letter" } else { "retrying" };
                let err = format!("partner transport error: {e}");
                mark_status(job.company_id, job.id, job.channel_id, &job.action, next_st, &err);
            }
        }
    }
}

/// Evaluate scheduled (`schedule.daily`) and periodic staleness (`ngo.chapter.stale_detected`)
/// Omarchy workflows across active companies ONCE per UTC calendar day per company, persisted
/// in SQLite (`omarchy_workflow_runs`) so restarts never re-fire the same UTC calendar day.
pub fn run_scheduled_omarchy_workflows(state: &AppState) {
    let today = statera_store::slice9::berlin_today_and_hhmm().0;
    let companies = state.pool.read(statera_store::db::StateraDb::list_companies).unwrap_or_default();
    for comp in companies {
        let cid = comp.id;
        let _ = state.pool.write(|db| {
            let already_ran_daily = db
                .has_omarchy_workflow_run_on_date(cid, "schedule.daily", &today)
                .unwrap_or(false);
            if !already_ran_daily {
                let _ = db.fire_omarchy_workflows_for_event(
                    cid,
                    "schedule.daily",
                    &serde_json::json!({ "date": today, "company_id": cid }),
                );
            }
            if db.is_module_enabled(cid, "ngo-outreach-chapters").unwrap_or(false) {
                let already_ran_stale = db
                    .has_omarchy_workflow_run_on_date(cid, "ngo.chapter.stale_detected", &today)
                    .unwrap_or(false);
                if !already_ran_stale {
                    let now = chrono::Utc::now();
                    let chapters = db.ngo_list_chapters(cid).unwrap_or_default();
                    for ch in chapters {
                        let age_days = chrono::DateTime::parse_from_rfc3339(&ch.last_touched_at)
                            .map_or(0, |dt| (now - dt.with_timezone(&chrono::Utc)).num_days());
                        if age_days >= 14 {
                            let _ = db.fire_omarchy_workflows_for_event(
                                cid,
                                "ngo.chapter.stale_detected",
                                &serde_json::json!({
                                    "chapter": ch.city,
                                    "chapter_name": ch.name,
                                    "city": ch.city,
                                    "lead_name": ch.lead_name,
                                    "stale_days": age_days
                                }),
                            );
                        }
                    }
                }
            }
            Ok(())
        });
    }
}

//! Durable Tokio + `SQLite` Outbox Dispatcher (`Wave 1.1`):
//! Sends queued jobs live over SMTP, `OpenWA` / `WhatsApp` Cloud API, BYO SMS, Meta CAPI,
//! Google Ads Offline Conversions, GA4 Measurement Protocol, and HMAC-signed outbound webhooks,
//! enforcing Lean-proved `retire_answered`, DND halt, bounded exponential backoff, and dead-lettering.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::transports::OutboxDecision;
use statera_pqc::{
    SigDomain, compute_hmac_sha256_hex, compute_webhook_hmac_v2, sign_detached_in,
};
use statera_store::pool::DbPool;
use statera_store::transports::{OutboxJobRow, TransportConfigRow};

use crate::egress;
use crate::transports::mail_oauth::{MailCredential, resolve_live_mail_credential};
use crate::transports::mail_sync_svc::poll_due_mailboxes;
use crate::transports::smtp_imap::SmtpEnvelope;
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DispatchBatchReport {
    pub inspected: u64, pub sent: u64, pub safe_outbox_skipped: u64, pub cancelled_answered: u64,
    pub blocked_dnd: u64, pub retrying: u64, pub dead_lettered: u64, pub dead_letters: Vec<(u64, u64, String)>,
}

/// Build an outbound `reqwest::Client` strictly enforcing `TLS 1.3` + `X25519MLKEM768` FIRST.
pub fn build_pqc_http_client() -> Result<reqwest::Client, String> {
    egress::build_pqc_http_client(Duration::from_secs(20), false)
}

async fn send_live_channel(
    _client: &reqwest::Client,
    cfg: &TransportConfigRow,
    mail_cred: Option<&MailCredential>,
    job: &OutboxJobRow,
    webhook_secret: &str,
    pq_webhook_sig: Option<&str>,
    allow_local: bool,
) -> Result<String, String> {
    let payload: Value =
        serde_json::from_str(&job.payload_json).unwrap_or_else(|_| json!({ "raw": job.payload_json }));
    let extra: Value = serde_json::from_str(&cfg.extra_json).unwrap_or_else(|_| json!({}));

    match job.channel.as_str() {
        "email" | "smtp" => {
            let (host, port, tls_mode_owned) = super::mail_sync_svc::resolve_smtp_endpoint_and_tls(
                &cfg.endpoint,
                extra.get("tls_mode").and_then(Value::as_str),
            );
            let tls_mode = tls_mode_owned.as_str();
            let from = if cfg.from_address.is_empty() {
                "noreply@statera.local"
            } else {
                &cfg.from_address
            };
            let body = payload
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or(&job.payload_json);
            let nonce = statera_pqc::random_token_hex(8).unwrap_or_else(|_| chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0).to_string());
            let msg_id = format!("statera-{}-{nonce}@statera.local", job.id);
            let cc = payload.get("cc").and_then(Value::as_str).unwrap_or("");
            let in_reply_to = payload.get("in_reply_to").and_then(Value::as_str).unwrap_or("");
            let owned_atts = crate::transports::mail_mime::decode_outbox_attachments(&payload);
            let att_refs: Vec<crate::transports::smtp_imap::SmtpAttachment<'_>> = owned_atts
                .iter()
                .map(|a| crate::transports::smtp_imap::SmtpAttachment {
                    filename: &a.filename, content_type: &a.content_type, bytes: &a.bytes,
                })
                .collect();
            let fallback_cred = MailCredential::Password(cfg.secret_ref.clone());
            let effective_cred = mail_cred.unwrap_or(&fallback_cred);
            crate::transports::smtp_imap::smtp_send_mail_with_auth(&SmtpEnvelope {
                host: &host, port, tls_mode, username: &cfg.username, password: &cfg.secret_ref,
                from, to: &job.destination,
                subject: if job.subject.is_empty() { "Message from Statera" } else { &job.subject },
                body, message_id: &msg_id,
            }, effective_cred, cc, in_reply_to, &att_refs, allow_local).await
        }
        "whatsapp" | "openwa" => {
            let provider = extra
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("openwa");
            let policy = if provider.eq_ignore_ascii_case("cloud_api") {
                crate::egress::EgressPolicy::PublicHttps
            } else {
                crate::egress::EgressPolicy::ConnectorOrLocal
            };
            let (pinned_client, parsed_url) =
                crate::egress::pqc_client_for_url(&cfg.endpoint, policy, Duration::from_secs(20))
                    .await?;
            let text = payload
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or(&job.payload_json);
            let req = if provider.eq_ignore_ascii_case("cloud_api") {
                pinned_client
                    .post(parsed_url)
                    .bearer_auth(&cfg.secret_ref)
                    .json(&json!({
                        "messaging_product": "whatsapp",
                        "to": job.destination,
                        "type": "text",
                        "text": { "body": text }
                    }))
            } else {
                let session = extra
                    .get("session")
                    .or_else(|| extra.get("session_name"))
                    .and_then(Value::as_str)
                    .unwrap_or("business");
                let mut r = pinned_client.post(parsed_url).json(&json!({
                    "session": session,
                    "chatId": job.destination,
                    "text": text
                }));
                if !cfg.secret_ref.is_empty() {
                    r = r.header("X-Api-Key", &cfg.secret_ref);
                }
                r
            };
            let resp = req
                .send()
                .await
                .map_err(|e| format!("WhatsApp HTTP failed: {e}"))?;
            let status = resp.status();
            if !status.is_success() {
                return Err(format!("WhatsApp HTTP {status}"));
            }
            Ok(format!("wa:{status}"))
        }
        "sms" => {
            let (pinned_client, parsed_url) = crate::egress::pqc_client_for_url(&cfg.endpoint, crate::egress::EgressPolicy::PublicHttps, Duration::from_secs(20)).await?;
            let text = payload.get("body").and_then(Value::as_str).unwrap_or(&job.payload_json);
            let mut req = pinned_client.post(parsed_url).json(&json!({ "from": cfg.from_address, "to": job.destination, "text": text }));
            if !cfg.username.is_empty() {
                req = req.basic_auth(&cfg.username, Some(&cfg.secret_ref));
            } else if !cfg.secret_ref.is_empty() {
                req = req.bearer_auth(&cfg.secret_ref);
            }
            let status = req.send().await.map_err(|e| format!("BYO SMS HTTP failed: {e}"))?.status();
            if !status.is_success() { return Err(format!("BYO SMS HTTP {status}")); }
            Ok(format!("sms:{status}"))
        }
        "meta_capi" | "google_ads" | "ga4_mp" => {
            let (pinned_client, parsed_url) = crate::egress::pqc_client_for_url(&cfg.endpoint, crate::egress::EgressPolicy::PublicHttps, Duration::from_secs(20)).await?;
            let mut req = pinned_client.post(parsed_url).json(&payload);
            if !cfg.secret_ref.is_empty() { req = req.bearer_auth(&cfg.secret_ref); }
            let status = req.send().await.map_err(|e| format!("{} HTTP failed: {e}", job.channel))?.status();
            if !status.is_success() { return Err(format!("{} HTTP {status}", job.channel)); }
            Ok(format!("{}:{status}", job.channel))
        }
        "webhook" => {
            let target = if job.destination.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://"))
                || job.destination.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://"))
            {
                job.destination.as_str()
            } else {
                cfg.endpoint.as_str()
            };
            let (pinned_client, parsed_url) = crate::egress::pqc_client_for_url(
                target,
                crate::egress::EgressPolicy::PublicHttps,
                Duration::from_secs(20),
            )
            .await?;
            // Domain-separated per-tenant fallback secret so outbound webhooks can NEVER forge inbound Mollie/Stripe HMACs.
            let derived_fallback = statera_pqc::sha3_256_hex(
                format!("statera-outbound-webhook-v1:{}:{webhook_secret}", job.company_id).as_bytes(),
            );
            let secret = if cfg.secret_ref.is_empty() {
                derived_fallback.as_str()
            } else {
                cfg.secret_ref.as_str()
            };
            let unix_ts = Utc::now().timestamp();
            let sig = compute_hmac_sha256_hex(secret.as_bytes(), job.payload_json.as_bytes());
            let sig_v2 = compute_webhook_hmac_v2(secret.as_bytes(), unix_ts, job.payload_json.as_bytes());
            let mut req = pinned_client
                .post(parsed_url)
                .header("content-type", "application/json")
                .header("x-statera-signature", sig)
                .header("x-statera-timestamp", unix_ts.to_string())
                .header("x-statera-signature-v2", sig_v2);
            if let Some(pq_sig) = pq_webhook_sig {
                req = req.header("x-statera-signature-detached", pq_sig);
            }
            let resp = req
                .body(job.payload_json.clone())
                .send()
                .await
                .map_err(|e| format!("webhook HTTP failed: {e}"))?;
            let status = resp.status();
            if !status.is_success() {
                return Err(format!("webhook HTTP {status}"));
            }
            Ok(format!("webhook:{status}"))
        }
        other => Err(format!("unsupported transport channel: {other}")),
    }
}

/// Process all currently due `outbox_jobs` once (callable by background loop, CLI, HTTP, and tests).
/// Fallback bridge: if no explicit live `transport_configs` row exists, resolve an installed
/// `ServiceConnector` (`msg-smtp-imap` / `openwa-whatsapp`) + its `0600` external vault secret.
fn resolve_vault_transport_fallback(
    pool: &DbPool,
    vault_dir: &Path,
    company_id: u64,
    channel: &str,
) -> Result<Option<TransportConfigRow>, String> {
    let slug = match channel {
        "email" | "smtp" => "msg-smtp-imap",
        "whatsapp" | "openwa" => "openwa-whatsapp",
        _ => return Ok(None),
    };
    let svcs = pool.read(|db| db.list_service_connectors_status(company_id)).map_err(|e| e.to_string())?;
    let Some(svc) = svcs.into_iter().find(|s| s.installed && s.manifest.slug == slug) else { return Ok(None); };
    let Some(secret) = statera_store::connectors_store::try_read_connector_secret_0600(vault_dir, company_id, slug)
        .map_err(|e| format!("vault decrypt failed for '{slug}': {e}"))?
        .filter(|s| !s.trim().is_empty())
    else { return Ok(None); };
    let cfg: Value = serde_json::from_str(&svc.config_public_json).unwrap_or_default();
    let endpoint = cfg["target"].as_str().or_else(|| cfg["endpoint_url"].as_str()).or_else(|| cfg["smtp_host"].as_str())
        .filter(|s| !s.trim().is_empty()).unwrap_or(&svc.manifest.endpoint_url).to_owned();
    if endpoint.is_empty() { return Ok(None); }
    Ok(Some(TransportConfigRow {
        id: 0, company_id, channel: channel.to_owned(), mode: "live".to_owned(), endpoint,
        username: cfg["username"].as_str().unwrap_or_default().to_owned(), secret_ref: secret,
        from_address: cfg["from_address"].as_str().unwrap_or_default().to_owned(),
        extra_json: svc.config_public_json, active: true, updated_at: svc.updated_at,
    }))
}

pub async fn dispatch_outbox_once(
    pool: &Arc<DbPool>,
    client: &reqwest::Client,
    webhook_secret: &str,
    base_backoff_secs: u64,
) -> Result<DispatchBatchReport, String> {
    dispatch_outbox_with_vault(pool, client, webhook_secret, base_backoff_secs, None, true).await
}

pub async fn dispatch_outbox_with_vault(
    pool: &Arc<DbPool>,
    client: &reqwest::Client,
    webhook_secret: &str,
    base_backoff_secs: u64,
    vault_dir: Option<&Path>,
    allow_local: bool,
) -> Result<DispatchBatchReport, String> {
    dispatch_outbox_with_vault_scoped(pool, client, webhook_secret, base_backoff_secs, vault_dir, None, allow_local).await
}

pub async fn dispatch_outbox_with_vault_scoped(
    pool: &Arc<DbPool>,
    client: &reqwest::Client,
    webhook_secret: &str,
    base_backoff_secs: u64,
    vault_dir: Option<&Path>,
    company_filter: Option<u64>,
    allow_local: bool,
) -> Result<DispatchBatchReport, String> {
    let due = pool
        .read(|db| db.list_due_outbox_jobs_scoped(company_filter, 50))
        .map_err(|e| e.to_string())?;
    let mut rep = DispatchBatchReport::default();

    for job in due {
        let mod_ok = pool
            .read(|db| {
                let Some(reqs) = required_modules_for_outbox_thread(&job.thread_key) else {
                    return Ok(true);
                };
                Ok(reqs.iter().any(|s| db.is_module_enabled(job.company_id, s).unwrap_or(false)))
            })
            .unwrap_or(false);
        if !mod_ok {
            // Defer disabled/unmatched jobs forward 300s so they cannot head-of-line starve active outbox traffic.
            let _ = pool.write(|db| db.defer_outbox_job(job.id, 300));
            continue;
        }
        rep.inspected += 1;
        let guard = pool
            .read(|db| db.evaluate_outbox_job_guard(&job))
            .map_err(|e| e.to_string())?;

        match guard {
            OutboxDecision::CancelledAnswered => {
                pool.write(|db| db.mark_outbox_status(job.id, "cancelled_answered", "", "retired: inbound reply received")).map_err(|e| e.to_string())?;
                rep.cancelled_answered += 1;
                continue;
            }
            OutboxDecision::BlockedDnd => {
                pool.write(|db| db.mark_outbox_status(job.id, "blocked_dnd", "", "blocked by DND or UWG consent")).map_err(|e| e.to_string())?;
                rep.blocked_dnd += 1;
                continue;
            }
            OutboxDecision::DeadLetter => {
                pool.write(|db| db.mark_outbox_status(job.id, "dead_letter", "", "max retry attempts exhausted")).map_err(|e| e.to_string())?;
                rep.dead_lettered += 1;
                rep.dead_letters.push((job.company_id, job.id, job.channel.clone()));
                continue;
            }
            OutboxDecision::DispatchNow => {}
        }

        let (had_explicit, explicit_cfg) = pool
            .read(|db| {
                let aliases: &[&str] = match job.channel.as_str() {
                    "email" | "smtp" => &["email", "smtp"],
                    "whatsapp" | "openwa" => &["whatsapp", "openwa"],
                    _ => &[],
                };
                if aliases.is_empty() {
                    let p = db.get_transport_config(job.company_id, &job.channel)?;
                    return Ok((p.is_some(), p));
                }
                let mut primary: Option<TransportConfigRow> = None;
                let mut any_row = false;
                for &ch in aliases {
                    if let Some(c) = db.get_transport_config(job.company_id, ch)? {
                        any_row = true;
                        if !c.active || !c.mode.eq_ignore_ascii_case("live") {
                            return Ok((true, Some(c)));
                        }
                        if primary.is_none() || ch == job.channel { primary = Some(c); }
                    }
                }
                Ok((any_row, primary))
            })
            .map_err(|e| e.to_string())?;
        let mut fail_job = |msg: &str| -> Result<(), String> {
            let st = pool.write(|db| db.record_outbox_failure(&job, msg, base_backoff_secs)).map_err(|e| e.to_string())?;
            if st == "dead_letter" { rep.dead_lettered += 1; rep.dead_letters.push((job.company_id, job.id, msg.to_owned())); } else { rep.retrying += 1; }
            Ok(())
        };
        let mut resolved_mail_cred: Option<MailCredential> = None;
        let cfg_res: Result<Option<TransportConfigRow>, String> = match explicit_cfg {
            Some(mut c) if c.active && c.mode.eq_ignore_ascii_case("live") => {
                if matches!(job.channel.as_str(), "email" | "smtp")
                    && c.secret_ref.trim().starts_with(super::mail_sync_svc::VAULT_REF_PREFIX)
                {
                    let Some(vd) = vault_dir else {
                        fail_job("vault directory unavailable for vault-backed mail secret")?;
                        continue;
                    };
                    match resolve_live_mail_credential(vd, job.company_id, &c.secret_ref, allow_local).await {
                        Ok(cred) if !cred.is_empty() => resolved_mail_cred = Some(cred),
                        Ok(_) => { fail_job("vault-backed mail secret is missing or empty")?; continue; }
                        Err(e) => { fail_job(&e)?; continue; }
                    }
                } else if c.secret_ref.trim().starts_with(super::mail_sync_svc::VAULT_REF_PREFIX) {
                    let Some(vd) = vault_dir else {
                        fail_job("vault directory unavailable for vault-backed transport secret")?;
                        continue;
                    };
                    match super::try_resolve_transport_secret(vd, job.company_id, &c.channel, &c.secret_ref) {
                        Ok(s) if !s.trim().is_empty() => c.secret_ref = s,
                        Ok(_) => { fail_job("vault-backed transport secret is missing or empty")?; continue; }
                        Err(e) => { fail_job(&format!("vault decrypt failed: {e}"))?; continue; }
                    }
                }
                Ok(Some(c))
            }
            None if matches!(job.channel.as_str(), "email" | "smtp") => {
                let live_env = pool.read(|db| Ok(crate::transports::mail_sync_svc::is_email_live_send_enabled(db, job.company_id))).unwrap_or(false);
                if live_env { vault_dir.map_or(Ok(None), |vd| resolve_vault_transport_fallback(pool, vd, job.company_id, &job.channel)) } else { Ok(None) }
            }
            None if matches!(job.channel.as_str(), "whatsapp" | "openwa") => {
                let live_wa = std::env::var("STATERA_LIVE_OPENWA").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                if live_wa { vault_dir.map_or(Ok(None), |vd| resolve_vault_transport_fallback(pool, vd, job.company_id, &job.channel)) } else { Ok(None) }
            }
            Some(_) | None => Ok(None),
        };
        let cfg_opt = match cfg_res {
            Ok(v) => v,
            Err(e) => { fail_job(&e)?; continue; }
        };

        let cfg_resolved = if let Some(cfg) = cfg_opt {
            Some(cfg)
        } else if !had_explicit && job.channel == "webhook" && job.destination.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
            Some(TransportConfigRow {
                id: 0, company_id: job.company_id, channel: "webhook".to_owned(), mode: "live".to_owned(),
                endpoint: job.destination.clone(), username: String::new(), secret_ref: String::new(),
                from_address: String::new(), extra_json: "{}".to_owned(), active: true, updated_at: String::new(),
            })
        } else {
            // Push skipped safe_outbox job forward 300s to eliminate head-of-line queue stalls.
            pool.write(|db| db.defer_outbox_job(job.id, 300))
                .map_err(|e| e.to_string())?;
            rep.safe_outbox_skipped += 1;
            None
        };
        let Some(cfg) = cfg_resolved else {
            continue;
        };

        // Atomically claim (`pending`/`retrying` -> `sending`) before any network I/O.
        if !pool.write(|db| db.claim_outbox_job(job.id)).map_err(|e| e.to_string())? { continue; }
        let pq_sig = if job.channel == "webhook" {
            pool.write(|db| Ok(db.active_audit_keypair().ok().and_then(|kp| sign_detached_in(SigDomain::Webhook, &kp, job.payload_json.as_bytes()).ok()))).ok().flatten()
        } else { None };
        match send_live_channel(client, &cfg, resolved_mail_cred.as_ref(), &job, webhook_secret, pq_sig.as_deref(), allow_local).await {
            Ok(ext_id) => {
                pool.write(|db| db.mark_outbox_status(job.id, "sent", &ext_id, "")).map_err(|e| e.to_string())?;
                rep.sent += 1;
            }
            Err(err_msg) => {
                let st = pool.write(|db| db.record_outbox_failure(&job, &err_msg, base_backoff_secs)).map_err(|e| e.to_string())?;
                if st == "dead_letter" { rep.dead_lettered += 1; rep.dead_letters.push((job.company_id, job.id, err_msg)); } else { rep.retrying += 1; }
            }
        }
    }
    Ok(rep)
}

/// Spawn the background Tokio outbox + workflow-timer worker inside `statera serve`.
pub fn spawn_background_workers(state: AppState) {
    tokio::spawn(async move {
        let Ok(client) = build_pqc_http_client() else {
            state.emit("transports", "CRITICAL: failed to initialize outbound HTTP client");
            return;
        };
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        let mut tick_n: u64 = 0;
        loop {
            interval.tick().await;
            tick_n = tick_n.wrapping_add(1);
            match state.pool.write(|db| db.process_due_workflow_timers(50, None)) {
                Ok(n) if n > 0 => state.emit("workflows", &format!("resumed {n} delayed DAG workflow timers")),
                Ok(_) => {}
                Err(err) => state.emit("workflows", &format!("workflow timer error: {err}")),
            }
            let vault_dir = vault_dir_for_db(&state.db_path);
            let allow_local = state.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox;
            match dispatch_outbox_with_vault(&state.pool, &client, &state.webhook_secret, 15, Some(&vault_dir), allow_local).await {
                Ok(rep) => {
                    for (cid, job_id, reason) in &rep.dead_letters {
                        state.emit_for(*cid, "transports", &format!("DEAD LETTER outbox job #{job_id}: {reason}"));
                    }
                }
                Err(err) => state.emit("transports", &format!("outbox worker error: {err}")),
            }
            if tick_n.is_multiple_of(3) { super::delivery_outbox::dispatch_pending_delivery_outbox(&state).await; }
            if tick_n.is_multiple_of(6) { poll_due_mailboxes(&state, &vault_dir).await; }
            if tick_n.is_multiple_of(720) { super::delivery_outbox::run_scheduled_omarchy_workflows(&state); }
            for (bb_cid, bb_rid, entries) in state.blackbox_ring.drain_expired_watchers() {
                if let Ok(srv_json) = serde_json::to_string(&entries) {
                    let _ = state.pool.write(|db| db.update_blackbox_post_logs(bb_cid, bb_rid, None, Some(&srv_json)));
                }
            }
        }
    });
}

fn required_modules_for_outbox_thread(thread_key: &str) -> Option<&'static [&'static str]> {
    if thread_key.starts_with("GUT-") { return Some(&["hospitality-pos", "reservations-host", "banquet-events"]); }
    match thread_key.split_once(':').map_or("", |(p, _)| p) {
        "withdrawal" => None,
        "support_session" => Some(&["support-desk"]),
        "meeting" => Some(&["meeting-crm"]),
        "res" | "waitlist" | "guarantee" | "reservation" => Some(&["reservations-host"]),
        "gutschein" | "voucher" => Some(&["hospitality-pos", "reservations-host", "banquet-events"]),
        "omarchy" | "workflow" => Some(&["omarchy-workflows"]),
        "wf" | "campaign" | "camp" | "capi" | "sip" => Some(&["growth-automation"]),
        "review" => Some(&["growth-automation", "reservations-host", "hospitality-pos", "inbox-crm"]),
        "contact" | "forward" | "doi" | "inbox" | "crm" | "mail" => Some(&["inbox-crm"]),
        _ => Some(&[]),
    }
}

#[cfg(test)]
mod tests {
    use super::required_modules_for_outbox_thread;
    use statera_core::modules::MODULE_CATALOG;
    #[test]
    fn outbox_thread_module_slugs_exist_in_catalog() {
        for key in ["withdrawal:1", "support_session:1", "meeting:1", "res:1", "waitlist:1", "guarantee:1", "gutschein:1", "voucher:1", "GUT-2026-1", "omarchy:s1", "workflow:1", "wf:1", "campaign:1", "capi:1", "sip:1", "review:1:email", "contact:1", "forward:1", "doi:1", "inbox:1"] {
            if let Some(mods) = required_modules_for_outbox_thread(key) {
                assert!(!mods.is_empty(), "known outbox prefix {key} must map to >=1 module");
                for slug in mods { assert!(MODULE_CATALOG.iter().any(|m| m.id == *slug), "unknown slug {slug}"); }
            }
        }
        assert_eq!(required_modules_for_outbox_thread("omarchy:rule1"), Some(&["omarchy-workflows"][..]));
        assert_eq!(required_modules_for_outbox_thread("wf:9"), Some(&["growth-automation"][..]));
        assert_eq!(required_modules_for_outbox_thread("unknown_prefix:9"), Some(&[][..]));
    }
}

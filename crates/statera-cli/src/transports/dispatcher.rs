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
use statera_store::connectors_store::read_connector_secret_0600;
use statera_store::pool::DbPool;
use statera_store::transports::{OutboxJobRow, TransportConfigRow};

use crate::egress;
use crate::transports::mail_sync_svc::{poll_due_mailboxes, resolve_mail_secret};
use crate::transports::smtp_imap::{SmtpEnvelope, smtp_send_mail_with_headers};
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DispatchBatchReport {
    pub inspected: u64,
    pub sent: u64,
    pub safe_outbox_skipped: u64,
    pub cancelled_answered: u64,
    pub blocked_dnd: u64,
    pub retrying: u64,
    pub dead_lettered: u64,
    pub dead_letters: Vec<(u64, u64, String)>,
}

/// Build an outbound `reqwest::Client` strictly enforcing `TLS 1.3` + `X25519MLKEM768` FIRST.
pub fn build_pqc_http_client() -> Result<reqwest::Client, String> {
    egress::build_pqc_http_client(Duration::from_secs(20), false)
}

fn parse_host_port(endpoint: &str, default_port: u16) -> (String, u16) {
    let trimmed = endpoint
        .trim()
        .trim_start_matches("smtp://")
        .trim_start_matches("smtps://")
        .trim_start_matches("imap://")
        .trim_start_matches("imaps://");
    if let Some((h, p)) = trimmed.rsplit_once(':')
        && let Ok(port) = p.parse::<u16>()
    {
        return (h.to_owned(), port);
    }
    (trimmed.to_owned(), default_port)
}

async fn send_live_channel(
    _client: &reqwest::Client,
    cfg: &TransportConfigRow,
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
            let (host, port) = parse_host_port(&cfg.endpoint, 587);
            let tls_mode = extra
                .get("tls_mode")
                .and_then(Value::as_str)
                .unwrap_or("starttls");
            let from = if cfg.from_address.is_empty() {
                "noreply@statera.local"
            } else {
                &cfg.from_address
            };
            let body = payload
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or(&job.payload_json);
            let msg_id = format!("statera-job-{}@statera.local", job.id);
            let cc = payload.get("cc").and_then(Value::as_str).unwrap_or("");
            let in_reply_to = payload.get("in_reply_to").and_then(Value::as_str).unwrap_or("");
            smtp_send_mail_with_headers(&SmtpEnvelope {
                host: &host,
                port,
                tls_mode,
                username: &cfg.username,
                password: &cfg.secret_ref,
                from,
                to: &job.destination,
                subject: if job.subject.is_empty() { "Message from Statera" } else { &job.subject },
                body,
                message_id: &msg_id,
            }, cc, in_reply_to, allow_local).await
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
            let target = if job.destination.starts_with("http://")
                || job.destination.starts_with("https://")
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
                req = req.header("x-statera-ml-dsa-65-signature", pq_sig);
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
) -> Option<TransportConfigRow> {
    let slug = match channel {
        "email" | "smtp" => "msg-smtp-imap",
        "whatsapp" | "openwa" => "openwa-whatsapp",
        _ => return None,
    };
    let secret = read_connector_secret_0600(vault_dir, company_id, slug)?;
    let svcs = pool
        .read(|db| db.list_service_connectors_status(company_id))
        .ok()?;
    let svc = svcs.into_iter().find(|s| s.installed && s.manifest.slug == slug)?;
    let cfg: Value = serde_json::from_str(&svc.config_public_json).unwrap_or_default();
    let endpoint = cfg["target"]
        .as_str()
        .or_else(|| cfg["endpoint_url"].as_str())
        .or_else(|| cfg["smtp_host"].as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&svc.manifest.endpoint_url)
        .to_owned();
    if endpoint.is_empty() {
        return None;
    }
    Some(TransportConfigRow {
        id: 0,
        company_id,
        channel: channel.to_owned(),
        mode: "live".to_owned(),
        endpoint,
        username: cfg["username"].as_str().unwrap_or_default().to_owned(),
        secret_ref: secret,
        from_address: cfg["from_address"].as_str().unwrap_or_default().to_owned(),
        extra_json: svc.config_public_json,
        active: true,
        updated_at: svc.updated_at,
    })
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
        rep.inspected += 1;
        let guard = pool
            .read(|db| db.evaluate_outbox_job_guard(&job))
            .map_err(|e| e.to_string())?;

        match guard {
            OutboxDecision::CancelledAnswered => {
                pool.write(|db| {
                    db.mark_outbox_status(
                        job.id,
                        "cancelled_answered",
                        "",
                        "retired: inbound reply received",
                    )
                })
                .map_err(|e| e.to_string())?;
                rep.cancelled_answered += 1;
                continue;
            }
            OutboxDecision::BlockedDnd => {
                pool.write(|db| {
                    db.mark_outbox_status(job.id, "blocked_dnd", "", "blocked by DND or UWG consent")
                })
                .map_err(|e| e.to_string())?;
                rep.blocked_dnd += 1;
                continue;
            }
            OutboxDecision::DeadLetter => {
                pool.write(|db| {
                    db.mark_outbox_status(
                        job.id,
                        "dead_letter",
                        "",
                        "max retry attempts exhausted",
                    )
                })
                .map_err(|e| e.to_string())?;
                rep.dead_lettered += 1;
                rep.dead_letters.push((job.company_id, job.id, job.channel.clone()));
                continue;
            }
            OutboxDecision::DispatchNow => {}
        }

        let explicit_cfg = pool
            .read(|db| {
                let p = db.get_transport_config(job.company_id, &job.channel)?;
                if p.is_some() || job.channel != "email" { return Ok(p); }
                db.get_transport_config(job.company_id, "smtp")
            })
            .map_err(|e| e.to_string())?;
        let cfg_opt = match explicit_cfg {
            Some(mut c) if c.active && c.mode == "live" => {
                if let Some(vd) = vault_dir && matches!(job.channel.as_str(), "email" | "smtp") {
                    c.secret_ref = resolve_mail_secret(vd, job.company_id, &c.secret_ref);
                }
                Some(c)
            }
            Some(_) => None,
            None => vault_dir.and_then(|vd| resolve_vault_transport_fallback(pool, vd, job.company_id, &job.channel)),
        };

        let cfg_resolved = if let Some(cfg) = cfg_opt {
            Some(cfg)
        } else if job.channel == "webhook" && job.destination.starts_with("https://") {
            Some(TransportConfigRow {
                id: 0,
                company_id: job.company_id,
                channel: "webhook".to_owned(),
                mode: "live".to_owned(),
                endpoint: job.destination.clone(),
                username: String::new(),
                secret_ref: String::new(),
                from_address: String::new(),
                extra_json: "{}".to_owned(),
                active: true,
                updated_at: String::new(),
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
        let claimed = pool
            .write(|db| db.claim_outbox_job(job.id))
            .map_err(|e| e.to_string())?;
        if !claimed {
            continue;
        }
        let pq_sig = if job.channel == "webhook" {
            pool.write(|db| {
                Ok(db
                    .active_audit_keypair()
                    .ok()
                    .and_then(|kp| sign_detached_in(SigDomain::Webhook, &kp, job.payload_json.as_bytes()).ok()))
            })
            .ok()
            .flatten()
        } else {
            None
        };

        match send_live_channel(client, &cfg, &job, webhook_secret, pq_sig.as_deref(), allow_local).await {
            Ok(ext_id) => {
                pool.write(|db| db.mark_outbox_status(job.id, "sent", &ext_id, ""))
                    .map_err(|e| e.to_string())?;
                rep.sent += 1;
            }
            Err(err_msg) => {
                let st = pool
                    .write(|db| db.record_outbox_failure(&job, &err_msg, base_backoff_secs))
                    .map_err(|e| e.to_string())?;
                if st == "dead_letter" {
                    rep.dead_lettered += 1;
                    rep.dead_letters.push((job.company_id, job.id, err_msg));
                } else {
                    rep.retrying += 1;
                }
            }
        }
    }
    Ok(rep)
}

/// Spawn the background Tokio outbox + workflow-timer worker inside `statera serve`.
pub fn spawn_background_workers(state: AppState) {
    tokio::spawn(async move {
        let Ok(client) = build_pqc_http_client() else {
            state.emit("transports", "CRITICAL: failed to initialize PQC HTTP client");
            return;
        };
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        let mut tick_n: u64 = 0;
        loop {
            interval.tick().await;
            tick_n = tick_n.wrapping_add(1);
            match state
                .pool
                .write(|db| db.process_due_workflow_timers(50, None))
            {
                Ok(n) if n > 0 => {
                    state.emit("workflows", &format!("resumed {n} delayed DAG workflow timers"));
                }
                Ok(_) => {}
                Err(err) => {
                    state.emit("workflows", &format!("workflow timer error: {err}"));
                }
            }
            let vault_dir = vault_dir_for_db(&state.db_path);
            let allow_local = state.fiscal_mode == statera_store::slice9::FiscalMode::DevSandbox;
            match dispatch_outbox_with_vault(&state.pool, &client, &state.webhook_secret, 15, Some(&vault_dir), allow_local).await {
                Ok(rep) => {
                    for (cid, job_id, reason) in &rep.dead_letters {
                        state.emit_for(
                            *cid,
                            "transports",
                            &format!("DEAD LETTER outbox job #{job_id}: {reason}"),
                        );
                    }
                }
                Err(err) => {
                    state.emit("transports", &format!("outbox worker error: {err}"));
                }
            }
            if tick_n.is_multiple_of(6) {
                poll_due_mailboxes(&state, &vault_dir).await;
            }
            for (bb_cid, bb_rid, entries) in state.blackbox_ring.drain_expired_watchers() {
                if let Ok(srv_json) = serde_json::to_string(&entries) {
                    let _ = state.pool.write(|db| {
                        db.update_blackbox_post_logs(bb_cid, bb_rid, None, Some(&srv_json))
                    });
                }
            }
        }
    });
}

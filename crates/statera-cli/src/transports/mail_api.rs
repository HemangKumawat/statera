//! HTTP API for Mailbox Setup, Non-Destructive Connection Testing, Enhanced IMAP Sync,
//! and Idempotent Batch Email Ingestion (`Phase 21`).

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role};
use statera_store::connectors_store::{read_connector_secret_0600, save_connector_secret_0600};
use statera_store::slice9::FiscalMode;
use statera_store::transports::UpsertTransportConfig;

use crate::transports::imap_client::imap_test_connection;
use crate::transports::mail_mime::{
    InboundImapMessage, InboundMailAttachment, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS_PER_EMAIL,
    MAX_BATCH_ATTACHMENT_BYTES, is_archivable_attachment, parse_raw_rfc5322,
    sanitize_attachment_filename,
};
use crate::transports::mail_sync_svc::{
    ImapSyncReq, MAIL_VAULT_SLUG, VAULT_REF_PREFIX, ingest_parsed_emails_tx,
    is_vault_bound_mail_secret, parse_imap_host_port, parse_smtp_host_port, resolve_mail_secret,
    sync_company_imap,
};
use crate::transports::smtp_imap::{smtp_test_connection, validate_smtp_tls_mode};
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct EmailSetupBody {
    #[serde(default)] pub provider_preset: String,
    pub email_address: String,
    #[serde(default)] pub username: String,
    #[serde(default)] pub password: String,
    pub imap_host: String,
    #[serde(default = "def_imap_port")] pub imap_port: u16,
    #[serde(default = "def_true")] pub imap_tls: bool,
    #[serde(default)] pub smtp_host: String,
    #[serde(default = "def_smtp_port")] pub smtp_port: u16,
    #[serde(default = "def_starttls")] pub smtp_tls_mode: String,
    #[serde(default)] pub live_send: bool,
    #[serde(default = "def_true")] pub auto_sync: bool,
    #[serde(default = "def_poll_secs")] pub poll_interval_secs: u64,
    #[serde(default = "def_backfill_days")] pub backfill_days: u32,
}

fn def_imap_port() -> u16 { 993 }
fn def_smtp_port() -> u16 { 587 }
fn def_true() -> bool { true }
fn def_starttls() -> String { "starttls".to_owned() }
fn def_poll_secs() -> u64 { 180 }
fn def_backfill_days() -> u32 { 30 }

fn saved_smtp_params(saved: Option<&statera_store::transports::TransportConfigRow>) -> (String, u16, String) {
    let Some(c) = saved else {
        return (String::new(), 587, "starttls".to_owned());
    };
    let tls = serde_json::from_str::<Value>(&c.extra_json)
        .ok()
        .and_then(|v| v.get("tls_mode").and_then(Value::as_str).map(ToOwned::to_owned))
        .unwrap_or_else(|| "starttls".to_owned());
    let (h, p) = parse_smtp_host_port(&c.endpoint, &tls);
    (h, p, tls)
}

pub async fn api_email_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Only company Owners and Managers can view mailbox settings");
    }
    if let Err(r) = deny_venue_scoped(&session, "company mailbox status") {
        return r;
    }
    let cid = session.active_company_id;
    let vault_dir = vault_dir_for_db(&st.db_path);
    let res = st.pool.read(|db| {
        Ok((
            db.get_transport_config(cid, "imap")?,
            db.get_transport_config(cid, "smtp")?,
            db.list_mail_sync_cursors(cid)?,
            db.outbox_metrics(cid)?,
        ))
    });
    match res {
        Ok((imap, smtp, cursors, outbox)) => {
            let has_vault_secret = read_connector_secret_0600(&vault_dir, cid, MAIL_VAULT_SLUG)
                .is_some_and(|s| !s.is_empty());
            let imap_extra: Value = imap
                .as_ref()
                .and_then(|c| serde_json::from_str(&c.extra_json).ok())
                .unwrap_or_else(|| json!({}));
            let use_tls = imap_extra.get("use_tls").and_then(Value::as_bool).unwrap_or(true);
            let (imap_host, imap_port) = imap
                .as_ref()
                .map_or_else(|| (String::new(), 993), |c| parse_imap_host_port(&c.endpoint, use_tls));
            let (smtp_host, smtp_port, smtp_tls) = saved_smtp_params(smtp.as_ref());
            let configured = imap.as_ref().is_some_and(|c| c.active && !c.endpoint.is_empty());
            let live_send = smtp.as_ref().is_some_and(|c| c.active && c.mode == "live");
            let has_legacy_pw = imap.as_ref().is_some_and(|c| {
                let s = c.secret_ref.trim();
                !s.is_empty() && !s.starts_with(VAULT_REF_PREFIX)
            });
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "configured": configured,
                    "provider_preset": imap_extra.get("provider_preset").and_then(Value::as_str).unwrap_or("custom"),
                    "email_address": smtp.as_ref().map(|c| c.from_address.as_str()).filter(|s| !s.is_empty())
                        .or_else(|| imap.as_ref().map(|c| c.from_address.as_str()).filter(|s| !s.is_empty()))
                        .or_else(|| imap.as_ref().map(|c| c.username.as_str()))
                        .unwrap_or(""),
                    "username": imap.as_ref().map_or("", |c| c.username.as_str()),
                    "imap_host": imap_host,
                    "imap_port": imap_port,
                    "imap_tls": use_tls,
                    "smtp_host": smtp_host,
                    "smtp_port": smtp_port,
                    "smtp_tls_mode": smtp_tls,
                    "send_mode": if live_send { "live_send" } else { "read_and_draft_only" },
                    "live_send": live_send,
                    "auto_sync": imap_extra.get("auto_sync").and_then(Value::as_bool).unwrap_or(true),
                    "poll_interval_secs": imap_extra.get("poll_interval_secs").and_then(Value::as_u64).unwrap_or(180),
                    "backfill_days": imap_extra.get("backfill_days").and_then(Value::as_u64).unwrap_or(30),
                    "has_password": has_vault_secret || has_legacy_pw,
                    "cursors": cursors,
                    "outbox": outbox,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_email_setup(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<EmailSetupBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped company Owners can configure mailboxes");
    }
    let email = b.email_address.trim();
    let imap_host = b.imap_host.trim();
    if email.is_empty() || !email.contains('@') || imap_host.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "Valid email address and IMAP host are required");
    }
    let allow_local = st.fiscal_mode == FiscalMode::DevSandbox;
    let smtp_tls = if b.smtp_tls_mode.trim().is_empty() { "starttls" } else { b.smtp_tls_mode.trim() };
    let smtp_is_plain = match validate_smtp_tls_mode(smtp_tls) {
        Ok(p) => p,
        Err(e) => return json_err(StatusCode::BAD_REQUEST, e),
    };
    if !allow_local && (!b.imap_tls || smtp_is_plain) {
        return json_err(StatusCode::BAD_REQUEST, "Plaintext IMAP/SMTP is disabled in production; enable TLS");
    }
    let cid = session.active_company_id;
    let vault_dir = vault_dir_for_db(&st.db_path);
    let imap_ep = format!("{imap_host}:{}", b.imap_port);
    let smtp_host = b.smtp_host.trim();
    let smtp_ep = if smtp_host.is_empty() { String::new() } else { format!("{smtp_host}:{}", b.smtp_port) };

    let has_saved = read_connector_secret_0600(&vault_dir, cid, MAIL_VAULT_SLUG)
        .is_some_and(|s| !s.is_empty());
    let saved_smtp_before = st.pool.read(|db| db.get_transport_config(cid, "smtp")).ok().flatten();
    let was_smtp_live = saved_smtp_before.as_ref().is_some_and(|c| c.active && c.mode == "live");
    // Prevent credential exfiltration oracle: binding or changing IMAP/SMTP endpoint requires entering password.
    if b.password.is_empty() {
        let saved_imap = st.pool.read(|db| db.get_transport_config(cid, "imap")).ok().flatten();
        let imap_changed = saved_imap.as_ref().is_none_or(|c| {
            !c.endpoint.eq_ignore_ascii_case(&imap_ep) || !is_vault_bound_mail_secret(&c.secret_ref)
        });
        let smtp_changed = !smtp_ep.is_empty()
            && saved_smtp_before.as_ref().is_none_or(|c| {
                !c.endpoint.eq_ignore_ascii_case(&smtp_ep) || !is_vault_bound_mail_secret(&c.secret_ref)
            });
        if has_saved && (imap_changed || smtp_changed) {
            return json_err(
                StatusCode::FORBIDDEN,
                "Re-enter your mailbox password whenever changing IMAP or SMTP host/port",
            );
        }
    } else if let Err(e) = save_connector_secret_0600(&vault_dir, cid, MAIL_VAULT_SLUG, &b.password) {
        return store_err_response(&e);
    }

    let user = if b.username.trim().is_empty() { email } else { b.username.trim() };
    let imap_extra = json!({
        "provider_preset": b.provider_preset.trim(),
        "use_tls": b.imap_tls,
        "auto_sync": b.auto_sync,
        "poll_interval_secs": b.poll_interval_secs.clamp(30, 86_400),
        "backfill_days": b.backfill_days.clamp(1, 3650),
    })
    .to_string();
    let smtp_extra = json!({
        "provider_preset": b.provider_preset.trim(),
        "tls_mode": if smtp_tls.is_empty() { "starttls" } else { smtp_tls },
    })
    .to_string();
    let smtp_mode = if b.live_send && !smtp_ep.is_empty() { "live" } else { "safe_outbox" };
    let has_vault_secret = !b.password.is_empty() || has_saved;
    let vault_marker = if has_vault_secret { format!("{VAULT_REF_PREFIX}{MAIL_VAULT_SLUG}") } else { String::new() };

    let write_res = st.pool.write(|db| {
        if !was_smtp_live && smtp_mode == "live" {
            let _ = db.park_safe_email_inbox_drafts(cid)?;
        }
        db.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "imap", mode: "live", endpoint: &imap_ep, username: user,
            secret_ref: &vault_marker, from_address: email, extra_json: &imap_extra, active: true,
        })?;
        db.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "smtp", mode: smtp_mode, endpoint: &smtp_ep, username: user,
            secret_ref: &vault_marker, from_address: email, extra_json: &smtp_extra, active: !smtp_ep.is_empty(),
        })?;
        Ok(())
    });
    match write_res {
        Ok(()) => {
            st.emit_for(cid, "mail_sync", &format!("Mailbox configured for {email} ({smtp_mode})"));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "email_address": email,
                    "send_mode": if smtp_mode == "live" { "live_send" } else { "read_and_draft_only" },
                    "secret_sealed_in_0600_vault": has_vault_secret,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct EmailTestBody {
    #[serde(default)] pub imap_host: Option<String>,
    #[serde(default)] pub imap_port: Option<u16>,
    #[serde(default)] pub imap_tls: Option<bool>,
    #[serde(default)] pub smtp_host: Option<String>,
    #[serde(default)] pub smtp_port: Option<u16>,
    #[serde(default)] pub smtp_tls_mode: Option<String>,
    #[serde(default)] pub username: Option<String>,
    #[serde(default)] pub password: Option<String>,
}

pub async fn api_email_test(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    body_bytes: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped company Owners can test mailbox connections");
    }
    let req: EmailTestBody = if body_bytes.is_empty() {
        EmailTestBody::default()
    } else {
        serde_json::from_slice(&body_bytes).unwrap_or_default()
    };
    let cid = session.active_company_id;
    let allow_local = st.fiscal_mode == FiscalMode::DevSandbox;
    let vault_dir = vault_dir_for_db(&st.db_path);
    let saved_imap = st.pool.read(|db| db.get_transport_config(cid, "imap")).ok().flatten();
    let saved_smtp = st.pool.read(|db| db.get_transport_config(cid, "smtp")).ok().flatten();
    let saved_extra: Value = saved_imap
        .as_ref()
        .and_then(|c| serde_json::from_str(&c.extra_json).ok())
        .unwrap_or_else(|| json!({}));
    let saved_imap_tls = saved_extra.get("use_tls").and_then(Value::as_bool).unwrap_or(true);
    let use_tls = req.imap_tls.unwrap_or(saved_imap_tls);
    let (saved_imap_host, saved_imap_port) = saved_imap
        .as_ref()
        .map_or_else(|| (String::new(), 993), |c| parse_imap_host_port(&c.endpoint, saved_imap_tls));
    let imap_host = req.imap_host.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&saved_imap_host).to_owned();
    let imap_port = req.imap_port.unwrap_or(saved_imap_port);
    let (saved_smtp_host, saved_smtp_port, saved_smtp_tls) = saved_smtp_params(saved_smtp.as_ref());
    let smtp_host = req.smtp_host.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&saved_smtp_host).to_owned();
    let smtp_tls = req.smtp_tls_mode.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&saved_smtp_tls).to_owned();
    let smtp_port = req.smtp_port.unwrap_or(if smtp_host.eq_ignore_ascii_case(&saved_smtp_host) && !saved_smtp_host.is_empty() {
        saved_smtp_port
    } else if smtp_tls == "implicit" { 465 } else { 587 });

    let username = req.username.as_deref().map(str::trim).filter(|s| !s.is_empty())
        .or_else(|| saved_imap.as_ref().map(|c| c.username.as_str()))
        .unwrap_or("")
        .to_owned();

    // Never transmit saved vault/legacy password to an unbound, changed, or cross-channel endpoint!
    let supplied_pw = req.password.as_deref().filter(|s| !s.is_empty());
    let (imap_password, smtp_password) = if let Some(pw) = supplied_pw {
        (pw.to_owned(), pw.to_owned())
    } else {
        let imap_mismatch = saved_imap_host.is_empty()
            || !imap_host.eq_ignore_ascii_case(&saved_imap_host)
            || imap_port != saved_imap_port;
        let smtp_mismatch = !smtp_host.is_empty()
            && (saved_smtp_host.is_empty() || !smtp_host.eq_ignore_ascii_case(&saved_smtp_host) || smtp_port != saved_smtp_port);
        if imap_mismatch || smtp_mismatch {
            return json_err(StatusCode::FORBIDDEN, "Enter password to test a new or different IMAP/SMTP host/port");
        }
        let ipw = resolve_mail_secret(&vault_dir, cid, saved_imap.as_ref().map_or("", |c| c.secret_ref.as_str()));
        let spw = saved_smtp
            .as_ref()
            .map_or_else(String::new, |c| resolve_mail_secret(&vault_dir, cid, &c.secret_ref));
        (ipw, spw)
    };
    if imap_host.is_empty() || username.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "IMAP host and username are required to test connection");
    }

    let imap_res = imap_test_connection(&imap_host, imap_port, use_tls, &username, &imap_password, "INBOX", allow_local).await;
    let smtp_res = if smtp_host.is_empty() {
        None
    } else {
        Some(smtp_test_connection(&smtp_host, smtp_port, &smtp_tls, &username, &smtp_password, allow_local).await)
    };
    let all_ok = imap_res.is_ok() && smtp_res.as_ref().is_none_or(Result::is_ok);
    let err_summary = match (&imap_res, &smtp_res) {
        (Err(e), _) | (_, Some(Err(e))) => Some(e.clone()),
        _ => None,
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": all_ok,
            "error": err_summary,
            "imap": match imap_res {
                Ok(r) => json!(r),
                Err(e) => json!({ "ok": false, "error": e }),
            },
            "smtp": match smtp_res {
                None => json!({ "skipped": true }),
                Some(Ok(msg)) => json!({ "ok": true, "detail": msg }),
                Some(Err(e)) => json!({ "ok": false, "error": e }),
            },
        })),
    )
        .into_response()
}

pub async fn api_sync_imap_enhanced(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    body_bytes: Bytes,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "IMAP inbound sync") {
        return r;
    }
    let req: ImapSyncReq = if body_bytes.is_empty() {
        ImapSyncReq::default()
    } else {
        serde_json::from_slice(&body_bytes).unwrap_or_default()
    };
    let cid = session.active_company_id;
    let allow_local = st.fiscal_mode == FiscalMode::DevSandbox;
    let vault_dir = vault_dir_for_db(&st.db_path);
    match sync_company_imap(&st.pool, &vault_dir, cid, &req, allow_local).await {
        Ok(out) => {
            st.emit_for(cid, "inbox", &format!("Mail synced {} new ({} attachments archived)", out.imported, out.attachments_archived));
            (StatusCode::OK, Json(json!({
                "ok": true, "folder": out.folder, "imported": out.imported,
                "duplicates_skipped": out.duplicates_skipped, "attachments_archived": out.attachments_archived,
                "retired_followups": out.retired_followups, "highest_uid": out.highest_uid,
            }))).into_response()
        }
        Err(e) if e.contains("not configured") => json_err(StatusCode::PRECONDITION_FAILED, e),
        Err(e) => json_err(StatusCode::BAD_GATEWAY, e),
    }
}

#[derive(Debug, Deserialize)]
pub struct BatchAttachmentInput {
    pub filename: String,
    #[serde(default)] pub content_type: String,
    pub content_base64: String,
}

#[derive(Debug, Deserialize)]
pub struct BatchEmailItem {
    #[serde(default)] pub raw_rfc5322: Option<String>,
    #[serde(default)] pub from_name: String,
    #[serde(default)] pub from_email: String,
    #[serde(default)] pub subject: String,
    #[serde(default)] pub body: String,
    #[serde(default)] pub message_id: String,
    #[serde(default)] pub attachments: Vec<BatchAttachmentInput>,
}

#[derive(Debug, Deserialize)]
pub struct BatchEmailIngestBody {
    pub messages: Vec<BatchEmailItem>,
    #[serde(default = "def_source")] pub source_tag: String,
}

fn def_source() -> String { "email_import".to_owned() }

pub async fn api_email_ingest_batch(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<BatchEmailIngestBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "batch email import") {
        return r;
    }
    if b.messages.len() > 250 {
        return json_err(StatusCode::BAD_REQUEST, "Maximum 250 emails per ingest batch");
    }
    let cid = session.active_company_id;
    let vault_root = vault_dir_for_db(&st.db_path);
    let mut parsed = Vec::with_capacity(b.messages.len());
    let mut batch_att_bytes = 0_usize;
    for (idx, item) in b.messages.iter().enumerate() {
        if let Some(raw) = item.raw_rfc5322.as_deref()
            && let Some(mut m) = parse_raw_rfc5322(format!("batch-{}", idx + 1), raw.as_bytes())
        {
            m.attachments.retain(|att| {
                if batch_att_bytes.saturating_add(att.bytes.len()) <= MAX_BATCH_ATTACHMENT_BYTES {
                    batch_att_bytes = batch_att_bytes.saturating_add(att.bytes.len());
                    true
                } else {
                    false
                }
            });
            parsed.push(m);
            continue;
        }
        let mut atts = Vec::new();
        for (aidx, a) in item.attachments.iter().take(MAX_ATTACHMENTS_PER_EMAIL).enumerate() {
            if let Ok(bytes) = B64.decode(a.content_base64.trim()) {
                let clean = sanitize_attachment_filename(&a.filename, aidx + 1, &a.content_type);
                if bytes.len() <= MAX_ATTACHMENT_BYTES
                    && is_archivable_attachment(&clean, &a.content_type, bytes.len())
                    && batch_att_bytes.saturating_add(bytes.len()) <= MAX_BATCH_ATTACHMENT_BYTES
                {
                    batch_att_bytes = batch_att_bytes.saturating_add(bytes.len());
                    atts.push(InboundMailAttachment { filename: clean, content_type: a.content_type.clone(), bytes });
                }
            }
        }
        parsed.push(InboundImapMessage {
            uid: format!("batch-{}", idx + 1),
            from_name: item.from_name.clone(),
            from_email: item.from_email.trim().to_ascii_lowercase(),
            subject: item.subject.clone(),
            message_id: item.message_id.clone(),
            body: item.body.clone(),
            body_html: String::new(),
            cc_addresses: String::new(),
            in_reply_to: String::new(),
            imap_folder: "INBOX".to_owned(),
            spam_headers_flagged: false,
            inline_images: Vec::new(),
            attachments: atts,
        });
    }
    let source = b.source_tag.trim().to_owned();
    match st.pool.write(|db| ingest_parsed_emails_tx(db, cid, Some(&vault_root), 0, &parsed, &source)) {
        Ok((imported, duplicates, attachments, retired)) => {
            st.emit_for(cid, "inbox", &format!("Imported {imported} emails ({attachments} attachments archived)"));
            (StatusCode::OK, Json(json!({
                "ok": true, "imported": imported, "duplicates_skipped": duplicates,
                "attachments_archived": attachments, "retired_followups": retired,
            }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

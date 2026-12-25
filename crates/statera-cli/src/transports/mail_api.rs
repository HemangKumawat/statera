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

use crate::transports::imap_client::imap_test_connection_auth;
use crate::transports::mail_oauth::{MailCredential, build_oauth_providers_status, detect_mail_auth_mode, resolve_live_mail_credential};
use crate::transports::mail_mime::{
    InboundImapMessage, InboundMailAttachment, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS_PER_EMAIL,
    MAX_BATCH_ATTACHMENT_BYTES, is_archivable_attachment, parse_raw_rfc5322,
    sanitize_attachment_filename,
};
use crate::transports::mail_sync_svc::{
    ImapSyncReq, MAIL_VAULT_SLUG, VAULT_REF_PREFIX, ingest_parsed_emails_tx,
    is_vault_bound_mail_secret, parse_imap_host_port, sync_company_imap,
};
use crate::transports::smtp_imap::{smtp_test_connection_auth, validate_smtp_tls_mode};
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
    #[serde(default)] pub imap_port: Option<u16>,
    #[serde(default = "def_true")] pub imap_tls: bool,
    #[serde(default)] pub smtp_host: String,
    #[serde(default)] pub smtp_port: Option<u16>,
    #[serde(default)] pub smtp_tls_mode: String,
    #[serde(default)] pub live_send: bool,
    #[serde(default = "def_true")] pub auto_sync: bool,
    #[serde(default = "def_poll_secs")] pub poll_interval_secs: u64,
    #[serde(default = "def_backfill_days")] pub backfill_days: u32,
}

fn def_true() -> bool { true }
fn def_poll_secs() -> u64 { 180 }
fn def_backfill_days() -> u32 { 30 }

fn saved_smtp_params(saved: Option<&statera_store::transports::TransportConfigRow>) -> (String, u16, String) {
    let Some(c) = saved else {
        return (String::new(), 587, "starttls".to_owned());
    };
    let tls_opt = serde_json::from_str::<Value>(&c.extra_json)
        .ok()
        .and_then(|v| v.get("tls_mode").and_then(Value::as_str).map(ToOwned::to_owned));
    super::mail_sync_svc::resolve_smtp_endpoint_and_tls(&c.endpoint, tls_opt.as_deref())
}

pub async fn api_email_status(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    headers: axum::http::HeaderMap,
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
            super::mail_sync_svc::is_email_live_send_enabled(db, cid),
        ))
    });
    match res {
        Ok((imap, smtp, cursors, outbox, live_send)) => {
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
            let has_legacy_pw = imap.as_ref().is_some_and(|c| {
                let s = c.secret_ref.trim();
                !s.is_empty() && !s.starts_with(VAULT_REF_PREFIX)
            });
            (StatusCode::OK, Json(json!({
                "ok": true, "configured": configured,
                "provider_preset": imap_extra.get("provider_preset").and_then(Value::as_str).unwrap_or("custom"),
                "email_address": smtp.as_ref().map(|c| c.from_address.as_str()).filter(|s| !s.is_empty())
                    .or_else(|| imap.as_ref().map(|c| c.from_address.as_str()).filter(|s| !s.is_empty()))
                    .or_else(|| imap.as_ref().map(|c| c.username.as_str())).unwrap_or(""),
                "username": imap.as_ref().map_or("", |c| c.username.as_str()),
                "imap_host": imap_host, "imap_port": imap_port, "imap_tls": use_tls,
                "smtp_host": smtp_host, "smtp_port": smtp_port, "smtp_tls_mode": smtp_tls,
                "send_mode": if live_send { "live_send" } else { "read_and_draft_only" },
                "live_send": live_send,
                "auto_sync": imap_extra.get("auto_sync").and_then(Value::as_bool).unwrap_or(true),
                "poll_interval_secs": imap_extra.get("poll_interval_secs").and_then(Value::as_u64).unwrap_or(180),
                "backfill_days": imap_extra.get("backfill_days").and_then(Value::as_u64).unwrap_or(30),
                "auth_mode": imap.as_ref().map_or("password", |c| detect_mail_auth_mode(&vault_dir, cid, &c.secret_ref)),
                "oauth_providers": build_oauth_providers_status(&st, &headers, cid),
                "has_password": has_vault_secret || has_legacy_pw, "cursors": cursors, "outbox": outbox,
            }))).into_response()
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
    let raw_smtp_tls = b.smtp_tls_mode.trim();
    let imaps_scheme = imap_host.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("imaps://"));
    if imaps_scheme && !b.imap_tls { return json_err(StatusCode::BAD_REQUEST, "Conflicting imaps:// scheme with imap_tls=false"); }
    let eff_imap_tls = imaps_scheme || b.imap_tls;
    if !raw_smtp_tls.is_empty() && let Err(e) = validate_smtp_tls_mode(raw_smtp_tls) { return json_err(StatusCode::BAD_REQUEST, e); }
    if b.imap_port == Some(0) || b.smtp_port == Some(0) { return json_err(StatusCode::BAD_REQUEST, "IMAP/SMTP port must be 1..=65535"); }
    let def_imap = b.imap_port.unwrap_or(if eff_imap_tls { 993 } else { 143 });
    let (norm_imap, eff_imap_port) = match crate::egress::validate_mail_host_port(imap_host, def_imap, allow_local) {
        Ok(hp) => hp, Err(msg) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid IMAP host: {msg}")),
    };
    if let Some(req_p) = b.imap_port && req_p != eff_imap_port {
        return json_err(StatusCode::BAD_REQUEST, format!("Conflicting inline IMAP port ({eff_imap_port}) and explicit imap_port ({req_p})"));
    }
    let smtp_host = b.smtp_host.trim();
    let explicit_tls_hint = (!raw_smtp_tls.is_empty()).then_some(raw_smtp_tls).or(if b.smtp_port == Some(465) { Some("implicit") } else { None });
    let (_, _, eff_smtp_tls) = super::mail_sync_svc::resolve_smtp_endpoint_and_tls(smtp_host, explicit_tls_hint);
    let smtp_is_plain = match validate_smtp_tls_mode(&eff_smtp_tls) { Ok(p) => p, Err(e) => return json_err(StatusCode::BAD_REQUEST, e) };
    if !allow_local && (!eff_imap_tls || (!smtp_host.is_empty() && smtp_is_plain)) { return json_err(StatusCode::BAD_REQUEST, "Plaintext IMAP/SMTP is disabled in production; enable TLS"); }
    let smtp_is_implicit = matches!(eff_smtp_tls.to_ascii_lowercase().as_str(), "implicit" | "smtps" | "ssl" | "tls");
    let def_smtp = b.smtp_port.unwrap_or(if smtp_is_implicit { 465 } else { 587 });
    let (norm_smtp, eff_smtp_port) = if smtp_host.is_empty() { (String::new(), def_smtp) } else {
        match crate::egress::validate_mail_host_port(smtp_host, def_smtp, allow_local) {
            Ok(hp) => hp, Err(msg) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid SMTP host: {msg}")),
        }
    };
    if !norm_smtp.is_empty() && let Some(req_p) = b.smtp_port && req_p != eff_smtp_port {
        return json_err(StatusCode::BAD_REQUEST, format!("Conflicting inline SMTP port ({eff_smtp_port}) and explicit smtp_port ({req_p})"));
    }
    let eff_smtp_tls = if raw_smtp_tls.is_empty() && eff_smtp_port == 465 { "implicit".to_owned() } else { eff_smtp_tls };
    let cid = session.active_company_id;
    let vault_dir = vault_dir_for_db(&st.db_path);
    let fmt_ep = |h: &str, p: u16| if h.contains(':') { format!("[{h}]:{p}") } else { format!("{h}:{p}") };
    let imap_ep = fmt_ep(&norm_imap, eff_imap_port);
    let smtp_ep = if norm_smtp.is_empty() { String::new() } else { fmt_ep(&norm_smtp, eff_smtp_port) };

    let has_saved = match statera_store::connectors_store::try_read_connector_secret_0600(&vault_dir, cid, MAIL_VAULT_SLUG) {
        Ok(v) => v.is_some_and(|s| !s.is_empty()),
        Err(e) => return store_err_response(&e),
    };
    let saved_smtp_before = st.pool.read(|db| db.get_transport_config(cid, "smtp")).ok().flatten();
    let pw_trim = b.password.trim();
    if statera_store::vault_pq::is_redacted_sentinel(pw_trim) {
        return json_err(StatusCode::BAD_REQUEST, "Refusing to store a redaction placeholder as mailbox password; leave password blank to preserve the saved secret");
    }
    // Prevent credential exfiltration oracle: binding or changing IMAP/SMTP endpoint requires entering password.
    if pw_trim.is_empty() {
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
        "provider_preset": b.provider_preset.trim(), "use_tls": eff_imap_tls, "auto_sync": b.auto_sync,
        "poll_interval_secs": b.poll_interval_secs.clamp(30, 86_400), "backfill_days": b.backfill_days.clamp(1, 3650),
    }).to_string();
    let smtp_extra = json!({ "provider_preset": b.provider_preset.trim(), "tls_mode": eff_smtp_tls }).to_string();
    let smtp_mode = if b.live_send && !smtp_ep.is_empty() { "live" } else { "safe_outbox" };
    let has_vault_secret = !pw_trim.is_empty() || has_saved;
    let vault_marker = if has_vault_secret { format!("{VAULT_REF_PREFIX}{MAIL_VAULT_SLUG}") } else { String::new() };

    let write_res = st.pool.write(|db| db.run_atomic_tx("email_setup", |tx| {
        let was_smtp_live = tx.is_channel_live_send_enabled(cid, "email", "smtp", "STATERA_LIVE_SMTP")?;
        if !was_smtp_live && smtp_mode == "live" { let _ = tx.park_safe_email_inbox_drafts(cid)?; }
        tx.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "imap", mode: "live", endpoint: &imap_ep, username: user,
            secret_ref: &vault_marker, from_address: email, extra_json: &imap_extra, active: true,
        })?;
        tx.upsert_transport_config(&UpsertTransportConfig {
            company_id: cid, channel: "smtp", mode: smtp_mode, endpoint: &smtp_ep, username: user,
            secret_ref: &vault_marker, from_address: email, extra_json: &smtp_extra, active: !smtp_ep.is_empty(),
        })?;
        if tx.get_transport_config(cid, "email")?.is_some() {
            tx.upsert_transport_config(&UpsertTransportConfig {
                company_id: cid, channel: "email", mode: smtp_mode, endpoint: &smtp_ep, username: user,
                secret_ref: &vault_marker, from_address: email, extra_json: &smtp_extra, active: !smtp_ep.is_empty(),
            })?;
        }
        Ok(())
    }));
    match write_res {
        Ok(()) => {
            st.emit_for(cid, "mail_sync", &format!("Mailbox configured ({smtp_mode})"));
            (StatusCode::OK, Json(json!({
                "ok": true, "email_address": email,
                "send_mode": if smtp_mode == "live" { "live_send" } else { "read_and_draft_only" },
                "secret_sealed_in_0600_vault": has_vault_secret,
            }))).into_response()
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
        match serde_json::from_slice(&body_bytes) {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid email test JSON: {e}")),
        }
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
    let (saved_imap_host, saved_imap_port) = saved_imap
        .as_ref()
        .map_or_else(|| (String::new(), 993), |c| parse_imap_host_port(&c.endpoint, saved_imap_tls));
    let raw_imap_host = req.imap_host.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&saved_imap_host).to_owned();
    let imaps_scheme = raw_imap_host.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("imaps://"));
    if imaps_scheme && req.imap_tls == Some(false) { return json_err(StatusCode::BAD_REQUEST, "Conflicting imaps:// scheme with imap_tls=false"); }
    let use_tls = imaps_scheme || req.imap_tls.unwrap_or(saved_imap_tls);
    let norm_saved = |h: &str, p: u16| {
        if h.trim().is_empty() { String::new() } else { crate::egress::validate_mail_host_port(h, p, allow_local).map_or_else(|_| h.trim().trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase(), |(nh, _)| nh) }
    };
    let norm_saved_imap = norm_saved(&saved_imap_host, saved_imap_port);
    let imap_port = req.imap_port.unwrap_or_else(|| {
        if !norm_saved_imap.is_empty() && raw_imap_host.trim().trim_matches(['[', ']']).eq_ignore_ascii_case(&norm_saved_imap) { saved_imap_port }
        else if use_tls { 993 } else { 143 }
    });
    let (saved_smtp_host, saved_smtp_port, saved_smtp_tls) = saved_smtp_params(saved_smtp.as_ref());
    let raw_smtp_host = req.smtp_host.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&saved_smtp_host).to_owned();
    let raw_smtp_tls_req = req.smtp_tls_mode.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let smtp_tls = raw_smtp_tls_req.or(if req.smtp_port == Some(465) { Some("implicit") } else { None }).unwrap_or(&saved_smtp_tls).to_owned();
    let username = req.username.as_deref().map(str::trim).filter(|s| !s.is_empty())
        .or_else(|| saved_imap.as_ref().map(|c| c.username.as_str()))
        .unwrap_or("")
        .to_owned();
    if raw_imap_host.is_empty() || username.is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "IMAP host and username are required to test connection");
    }
    if !allow_local && !use_tls {
        return json_err(StatusCode::BAD_REQUEST, "Plaintext IMAP is forbidden in de_prod (TLS required)");
    }
    let (_, _, smtp_tls) = super::mail_sync_svc::resolve_smtp_endpoint_and_tls(&raw_smtp_host, (!smtp_tls.is_empty()).then_some(smtp_tls.as_str()));
    if !allow_local && !raw_smtp_host.is_empty() && matches!(smtp_tls.to_ascii_lowercase().as_str(), "none" | "plain") {
        return json_err(StatusCode::BAD_REQUEST, "Plaintext SMTP is forbidden in de_prod (STARTTLS/implicit TLS required)");
    }
    let (imap_host, imap_port) = match crate::egress::validate_mail_host_port(&raw_imap_host, imap_port, allow_local) {
        Ok(hp) => hp, Err(msg) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid IMAP host: {msg}")),
    };
    if let Some(req_p) = req.imap_port && req_p != imap_port {
        return json_err(StatusCode::BAD_REQUEST, format!("Conflicting inline IMAP port ({imap_port}) and explicit imap_port ({req_p})"));
    }
    let is_implicit_tls = matches!(smtp_tls.to_ascii_lowercase().as_str(), "implicit" | "smtps" | "ssl" | "tls");
    let norm_saved_smtp = norm_saved(&saved_smtp_host, saved_smtp_port);
    let def_smtp_port = req.smtp_port.unwrap_or_else(|| {
        if !norm_saved_smtp.is_empty() && raw_smtp_host.trim().trim_matches(['[', ']']).eq_ignore_ascii_case(&norm_saved_smtp) { saved_smtp_port }
        else if is_implicit_tls { 465 } else { 587 }
    });
    let (smtp_host, smtp_port) = if raw_smtp_host.is_empty() { (String::new(), def_smtp_port) } else {
        match crate::egress::validate_mail_host_port(&raw_smtp_host, def_smtp_port, allow_local) {
            Ok(hp) => hp, Err(msg) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid SMTP host: {msg}")),
        }
    };
    if !smtp_host.is_empty() && let Some(req_p) = req.smtp_port && req_p != smtp_port {
        return json_err(StatusCode::BAD_REQUEST, format!("Conflicting inline SMTP port ({smtp_port}) and explicit smtp_port ({req_p})"));
    }
    let smtp_tls = if raw_smtp_tls_req.is_none() && smtp_port == 465 { "implicit".to_owned() } else { smtp_tls };

    let supplied_pw = req.password.as_deref().filter(|s| !s.is_empty());
    let (imap_cred, smtp_cred) = if let Some(pw) = supplied_pw {
        (MailCredential::Password(pw.to_owned()), MailCredential::Password(pw.to_owned()))
    } else {
        let imap_mismatch = norm_saved_imap.is_empty() || !imap_host.eq_ignore_ascii_case(&norm_saved_imap) || imap_port != saved_imap_port;
        let smtp_mismatch = !smtp_host.is_empty() && (norm_saved_smtp.is_empty() || !smtp_host.eq_ignore_ascii_case(&norm_saved_smtp) || smtp_port != saved_smtp_port);
        if imap_mismatch || smtp_mismatch {
            return json_err(StatusCode::FORBIDDEN, "Enter password to test a new or different IMAP/SMTP host/port");
        }
        let ic = match resolve_live_mail_credential(&vault_dir, cid, saved_imap.as_ref().map_or("", |c| c.secret_ref.as_str()), allow_local).await {
            Ok(v) => v, Err(e) => return json_err(StatusCode::BAD_GATEWAY, e),
        };
        let sc = match saved_smtp.as_ref() {
            Some(c) => match resolve_live_mail_credential(&vault_dir, cid, &c.secret_ref, allow_local).await { Ok(v) => v, Err(e) => return json_err(StatusCode::BAD_GATEWAY, e) },
            None => MailCredential::Password(String::new()),
        };
        (ic, sc)
    };
    let imap_res = imap_test_connection_auth(&imap_host, imap_port, use_tls, &username, &imap_cred, "INBOX", allow_local).await;
    let smtp_res = if smtp_host.is_empty() { None } else {
        Some(smtp_test_connection_auth(&smtp_host, smtp_port, &smtp_tls, &username, &smtp_cred, allow_local).await)
    };
    let all_ok = imap_res.is_ok() && smtp_res.as_ref().is_none_or(Result::is_ok);
    let err_summary = match (&imap_res, &smtp_res) {
        (Err(e), _) | (_, Some(Err(e))) => Some(e.clone()),
        _ => None,
    };
    (StatusCode::OK, Json(json!({
        "ok": all_ok, "error": err_summary,
        "imap": match imap_res { Ok(r) => json!(r), Err(e) => json!({ "ok": false, "error": e }) },
        "smtp": match smtp_res { None => json!({ "skipped": true }), Some(Ok(msg)) => json!({ "ok": true, "detail": msg }), Some(Err(e)) => json!({ "ok": false, "error": e }) },
    }))).into_response()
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
        match serde_json::from_slice(&body_bytes) {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid IMAP sync JSON: {e}")),
        }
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
                "retired_followups": out.retired_followups, "highest_uid": out.highest_uid, "warnings": out.warnings,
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
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "batch email import") { return r; }
    if b.messages.len() > 250 { return json_err(StatusCode::BAD_REQUEST, "Maximum 250 emails per ingest batch"); }
    let (cid, vault_root) = (session.active_company_id, vault_dir_for_db(&st.db_path));
    let (mut parsed, mut batch_att_bytes, mut skipped_attachments) = (Vec::with_capacity(b.messages.len()), 0_usize, Vec::new());
    for (idx, item) in b.messages.iter().enumerate() {
        if let Some(raw) = item.raw_rfc5322.as_deref().filter(|s| !s.trim().is_empty()) {
            let Some(m) = parse_raw_rfc5322(format!("batch-{}", idx + 1), raw.as_bytes()) else {
                return json_err(StatusCode::BAD_REQUEST, format!("Email #{} contains unparseable raw_rfc5322", idx + 1));
            };
            for sk in &m.skipped_attachments { skipped_attachments.push(format!("email #{}: {sk}", idx + 1)); }
            for att in &m.attachments {
                if batch_att_bytes.saturating_add(att.bytes.len()) > MAX_BATCH_ATTACHMENT_BYTES {
                    return json_err(StatusCode::PAYLOAD_TOO_LARGE, "Batch attachment payload exceeds total byte safety cap");
                }
                batch_att_bytes = batch_att_bytes.saturating_add(att.bytes.len());
            }
            parsed.push(m); continue;
        }
        if item.attachments.len() > MAX_ATTACHMENTS_PER_EMAIL { return json_err(StatusCode::BAD_REQUEST, format!("Email #{} exceeds maximum {MAX_ATTACHMENTS_PER_EMAIL} attachments", idx + 1)); }
        let mut atts = Vec::new();
        for (aidx, a) in item.attachments.iter().enumerate() {
            let Ok(bytes) = B64.decode(a.content_base64.trim()) else { return json_err(StatusCode::BAD_REQUEST, format!("Email #{} attachment '{}' has invalid base64 payload", idx + 1, a.filename)); };
            let clean = sanitize_attachment_filename(&a.filename, aidx + 1, &a.content_type);
            if bytes.len() > MAX_ATTACHMENT_BYTES || batch_att_bytes.saturating_add(bytes.len()) > MAX_BATCH_ATTACHMENT_BYTES { return json_err(StatusCode::PAYLOAD_TOO_LARGE, format!("Email #{} attachment '{clean}' exceeds attachment byte safety cap", idx + 1)); }
            if is_archivable_attachment(&clean, &a.content_type, bytes.len()) {
                batch_att_bytes = batch_att_bytes.saturating_add(bytes.len());
                atts.push(InboundMailAttachment { filename: clean, content_type: a.content_type.clone(), bytes });
            } else { skipped_attachments.push(format!("email #{}: '{clean}' ({} B, {})", idx + 1, bytes.len(), a.content_type)); }
        }
        parsed.push(InboundImapMessage {
            uid: format!("batch-{}", idx + 1), from_name: item.from_name.clone(),
            from_email: item.from_email.trim().to_ascii_lowercase(), subject: item.subject.clone(),
            message_id: item.message_id.clone(), body: item.body.clone(), body_html: String::new(),
            cc_addresses: String::new(), in_reply_to: String::new(), imap_folder: "INBOX".to_owned(),
            spam_headers_flagged: false, inline_images: Vec::new(), attachments: atts, skipped_attachments: Vec::new(),
        });
    }
    let source = b.source_tag.trim().to_owned();
    match st.pool.write(|db| ingest_parsed_emails_tx(db, cid, Some(&vault_root), 0, &parsed, &source)) {
        Ok((imported, duplicates, attachments, retired)) => {
            st.emit_for(cid, "inbox", &format!("Imported {imported} emails ({attachments} attachments archived)"));
            (StatusCode::OK, Json(json!({ "ok": true, "imported": imported, "duplicates_skipped": duplicates, "attachments_archived": attachments, "retired_followups": retired, "skipped_attachments": skipped_attachments }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

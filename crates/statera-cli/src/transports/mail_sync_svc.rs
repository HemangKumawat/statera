//! Vault-backed IMAP sync engine, incremental cursor updates, idempotent email ingestion,
//! automatic `GoBD` vault attachment archiving, and background poll scheduling (`Phase 21`).

use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::attribution::SixChannel;
use statera_pqc::sha3_256_hex;
use statera_store::db::{StateraDb, StoreError};
use statera_store::pool::DbPool;
use statera_store::slice7::InboundEmailMeta;
use statera_store::slice8::DocIngestRequest;
use statera_store::slice9::FiscalMode;
use statera_store::transports::UpdateMailCursor;

use crate::transports::imap_client::{ImapSyncOptions, imap_sync_folder_auth};
use crate::transports::imap_discovery::{ImapDiscoveryResult, imap_discover_sent_and_spam_auth};
use crate::transports::mail_mime::InboundImapMessage;
use crate::transports::mail_oauth::resolve_live_mail_credential;

pub const MAIL_VAULT_SLUG: &str = "msg-smtp-imap";
pub const VAULT_REF_PREFIX: &str = "vault:";

struct SpamSyncBatch {
    folder: String,
    uid_validity: u64,
    highest_uid: u64,
    messages: Vec<InboundImapMessage>,
    warnings: Vec<String>,
}

/// True only when `secret_ref` explicitly targets the company `0600` PQ mail vault
/// (`vault:` or `vault:msg-smtp-imap`) — matches `resolve_mail_secret` so empty rows can't self-promote.
pub fn is_vault_bound_mail_secret(secret_ref: &str) -> bool {
    secret_ref.trim().strip_prefix(VAULT_REF_PREFIX).is_some_and(|slug| slug.is_empty() || slug == MAIL_VAULT_SLUG)
}

/// Resolve a mail transport secret fail-closed: strictly restricts `vault:` reads to mail vault slots
/// and propagates PQ vault decrypt/I/O failures instead of falling back to an empty password.
pub fn try_resolve_mail_secret(vault_dir: &Path, company_id: u64, secret_ref: &str) -> Result<String, statera_store::db::StoreError> {
    let trimmed = secret_ref.trim();
    if let Some(slug) = trimmed.strip_prefix(VAULT_REF_PREFIX) {
        let target = if slug.is_empty() || slug == MAIL_VAULT_SLUG {
            Some(MAIL_VAULT_SLUG)
        } else if matches!(slug, "transport-secret-email" | "transport-secret-smtp" | "transport-secret-imap") {
            Some(slug)
        } else {
            None
        };
        let Some(slot) = target else {
            return Err(statera_store::db::StoreError::Forbidden(format!("disallowed mail vault slot '{slug}'")));
        };
        return Ok(statera_store::connectors_store::try_read_connector_secret_0600(vault_dir, company_id, slot)?.unwrap_or_default());
    }
    Ok(trimmed.to_owned())
}

fn split_mail_host_port(endpoint: &str, schemes: &[&str], default_port: u16) -> (String, u16) {
    let mut t = endpoint.trim();
    for pfx in schemes {
        if t.get(..pfx.len()).is_some_and(|p| p.eq_ignore_ascii_case(pfx)) { t = &t[pfx.len()..]; break; }
    }
    if let Some(rest) = t.strip_prefix('[') && let Some((h, tail)) = rest.split_once(']') {
        let port = tail.strip_prefix(':').and_then(|p| p.parse::<u16>().ok()).filter(|&p| p > 0).unwrap_or(default_port);
        return (h.to_owned(), port);
    }
    if t.parse::<std::net::IpAddr>().is_ok() { return (t.to_owned(), default_port); }
    if let Some((h, p)) = t.rsplit_once(':') && let Ok(port) = p.parse::<u16>() && port > 0 {
        return (h.to_owned(), port);
    }
    (t.to_owned(), default_port)
}

pub fn resolve_imap_endpoint_and_tls(endpoint: &str, extra_use_tls: Option<bool>) -> (String, u16, bool) {
    let ep_imaps = endpoint.trim().get(..8).is_some_and(|p| p.eq_ignore_ascii_case("imaps://"));
    let use_tls = ep_imaps || extra_use_tls.unwrap_or(true);
    let (h, p) = split_mail_host_port(endpoint, &["imaps://", "imap://"], if use_tls { 993 } else { 143 });
    (h, p, use_tls)
}

pub fn parse_imap_host_port(endpoint: &str, use_tls: bool) -> (String, u16) {
    let (h, p, _) = resolve_imap_endpoint_and_tls(endpoint, Some(use_tls));
    (h, p)
}

pub fn resolve_smtp_endpoint_and_tls(endpoint: &str, extra_tls_mode: Option<&str>) -> (String, u16, String) {
    let ep_smtps = endpoint.trim().get(..8).is_some_and(|p| p.eq_ignore_ascii_case("smtps://"));
    let explicit_tls = extra_tls_mode.map(str::trim).filter(|s| !s.is_empty());
    let init_implicit = ep_smtps || explicit_tls.is_some_and(|m| matches!(m.to_ascii_lowercase().as_str(), "implicit" | "smtps" | "ssl" | "tls"));
    let (h, p) = split_mail_host_port(endpoint, &["smtps://", "smtp://"], if init_implicit { 465 } else { 587 });
    let tls_mode = if ep_smtps || (explicit_tls.is_none() && p == 465) {
        "implicit".to_owned()
    } else {
        explicit_tls.unwrap_or("starttls").to_owned()
    };
    (h, p, tls_mode)
}

pub fn parse_smtp_host_port(endpoint: &str, tls_mode: &str) -> (String, u16) {
    let (h, p, _) = resolve_smtp_endpoint_and_tls(endpoint, (!tls_mode.trim().is_empty()).then_some(tls_mode));
    (h, p)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MailSyncOutcome {
    pub folder: String,
    pub imported: u64,
    pub duplicates_skipped: u64,
    pub attachments_archived: u64,
    pub retired_followups: u64,
    pub highest_uid: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ImapSyncReq {
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub backfill_days: Option<u32>,
    #[serde(default)]
    pub older_before_uid: Option<u64>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub unseen_only: Option<bool>,
}

/// Sync one company's configured IMAP mailbox incrementally, archiving PDF/image attachments
/// into the `GoBD` Document Vault and persisting status/errors into `mail_sync_cursors`.
pub async fn sync_company_imap(
    pool: &Arc<DbPool>,
    vault_dir: &Path,
    company_id: u64,
    req: &ImapSyncReq,
    allow_local_plain: bool,
) -> Result<MailSyncOutcome, String> {
    let cfg = pool
        .read(|db| db.get_transport_config(company_id, "imap"))
        .map_err(|e| e.to_string())?
        .filter(|c| c.active && !c.endpoint.trim().is_empty())
        .ok_or_else(|| "IMAP mailbox not configured yet".to_owned())?;
    let extra: Value = serde_json::from_str(&cfg.extra_json).unwrap_or_else(|_| json!({}));
    let (host, port, use_tls) = resolve_imap_endpoint_and_tls(&cfg.endpoint, extra.get("use_tls").and_then(Value::as_bool));
    let poll_secs = extra
        .get("poll_interval_secs")
        .and_then(Value::as_u64)
        .unwrap_or(180)
        .clamp(30, 86_400);
    let cfg_backfill = u32::try_from(
        extra
            .get("backfill_days")
            .and_then(Value::as_u64)
            .unwrap_or(30)
            .min(3650),
    )
    .unwrap_or(30);
    let folder = req
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("INBOX")
        .to_owned();
    let cred = resolve_live_mail_credential(vault_dir, company_id, &cfg.secret_ref, allow_local_plain).await?;
    let mailbox_key = format!("{}@{}", cfg.username.trim(), host);
    let prev_cursor = pool
        .read(|db| db.get_mail_sync_cursor(company_id, &mailbox_key, &folder))
        .map_err(|e| format!("failed reading mail sync cursor for '{folder}': {e}"))?;
    let opts = ImapSyncOptions {
        folder: folder.clone(),
        since_uid: if req.backfill_days.is_some() || req.older_before_uid.is_some() {
            None
        } else {
            prev_cursor.as_ref().map(|c| c.last_uid).filter(|&u| u > 0)
        },
        older_before_uid: req.older_before_uid,
        prev_uid_validity: prev_cursor.as_ref().map_or(0, |c| c.uid_validity),
        backfill_days: req.backfill_days.or(Some(cfg_backfill)),
        unseen_only: req.unseen_only.unwrap_or(false),
        limit: req.limit.unwrap_or(50).clamp(1, 500),
        allow_local_plain,
    };

    let existing_spam_folder = if req.folder.is_none() {
        let cs = pool.read(|db| db.list_mail_sync_cursors(company_id))
            .map_err(|e| format!("failed listing mail sync cursors: {e}"))?;
        cs.into_iter()
            .find(|c| c.mailbox_key == mailbox_key && statera_store::calm_mail_history::is_spam_folder_name(&c.folder))
            .map(|c| c.folder)
    } else { None };
    let run_discovery_now = folder.eq_ignore_ascii_case("INBOX") && (prev_cursor.is_none() || req.backfill_days.is_some() || existing_spam_folder.is_none());
    let discovery = if run_discovery_now {
        imap_discover_sent_and_spam_auth(&host, port, use_tls, &cfg.username, &cred, allow_local_plain).await
    } else { ImapDiscoveryResult::default() };
    let mut warnings: Vec<String> = discovery.warning.into_iter().collect();

    let own_mailbox = if cfg.from_address.trim().is_empty() { cfg.username.trim().to_ascii_lowercase() } else { cfg.from_address.trim().to_ascii_lowercase() };

    let mut batch = match imap_sync_folder_auth(&host, port, use_tls, &cfg.username, &cred, &opts).await {
        Ok(b) => b,
        Err(err) => {
            if let Err(ce) = pool.write(|db| db.record_mail_sync_cursor(&UpdateMailCursor {
                company_id, mailbox_key: &mailbox_key, folder: &folder,
                uid_validity: prev_cursor.as_ref().map_or(0, |c| c.uid_validity), last_uid: prev_cursor.as_ref().map_or(0, |c| c.last_uid),
                last_status: "error", last_error: &err, added_messages: 0, added_attachments: 0, poll_interval_secs: poll_secs, backfill_days: cfg_backfill,
            })) {
                eprintln!("[mail_sync] company {company_id} failed recording IMAP error cursor: {ce}");
            }
            return Err(err);
        }
    };
    for msg in &mut batch.messages { msg.imap_folder.clone_from(&folder); }

    let tracked_spam_folder = discovery.spam_folder.clone().or(existing_spam_folder);
    let mut spam_batch: Option<SpamSyncBatch> = None;
    if req.folder.is_none() && let Some(ref spam_folder) = tracked_spam_folder {
        let prev_spam_cursor = pool
            .read(|db| db.get_mail_sync_cursor(company_id, &mailbox_key, spam_folder))
            .map_err(|e| format!("failed reading spam sync cursor '{spam_folder}': {e}"))?;
        let spam_opts = ImapSyncOptions {
            folder: spam_folder.clone(),
            since_uid: if req.backfill_days.is_some() { None } else { prev_spam_cursor.as_ref().map(|c| c.last_uid).filter(|&u| u > 0) },
            older_before_uid: None, prev_uid_validity: prev_spam_cursor.as_ref().map_or(0, |c| c.uid_validity),
            backfill_days: Some(cfg_backfill.min(30)), unseen_only: false, limit: 30, allow_local_plain,
        };
        match imap_sync_folder_auth(&host, port, use_tls, &cfg.username, &cred, &spam_opts).await {
            Ok(mut sb) => {
                for msg in &mut sb.messages { msg.imap_folder.clone_from(spam_folder); msg.spam_headers_flagged = true; }
                let mut sw = Vec::new();
                if !sb.skipped_oversized_uids.is_empty() { sw.push(format!("Spam folder '{spam_folder}' skipped oversized UID(s): {:?}", sb.skipped_oversized_uids)); }
                if !sb.unparseable_uids.is_empty() { sw.push(format!("Spam folder '{spam_folder}' unparseable UID(s): {:?}", sb.unparseable_uids)); }
                for m in &sb.messages {
                    for sk in &m.skipped_attachments { sw.push(format!("Spam UID {}: {sk}", m.uid)); }
                }
                warnings.extend(sw.iter().cloned());
                spam_batch = Some(SpamSyncBatch {
                    folder: spam_folder.clone(),
                    uid_validity: sb.uid_validity,
                    highest_uid: sb.highest_uid,
                    messages: sb.messages,
                    warnings: sw,
                });
            }
            Err(e) => {
                eprintln!("[mail_sync] company {company_id} spam folder '{spam_folder}' sync failed: {e}");
                warnings.push(format!("Spam folder '{spam_folder}' sync failed: {e}"));
            }
        }
    }

    if !batch.skipped_oversized_uids.is_empty() {
        warnings.push(format!("Skipped oversized (>10 MiB) IMAP UID(s): {:?}", batch.skipped_oversized_uids));
    }
    if !batch.unparseable_uids.is_empty() {
        warnings.push(format!("Unparseable RFC 5322 IMAP UID(s): {:?}", batch.unparseable_uids));
    }
    for m in &batch.messages {
        for sk in &m.skipped_attachments { warnings.push(format!("UID {}: {sk}", m.uid)); }
    }
    let vault_root = vault_dir.to_path_buf();
    let write_res = pool.write(|db| {
        if !discovery.sent_recipients.is_empty()
            && let Err(e) = db.retriage_screener_from_history_with_vault(company_id, &own_mailbox, &discovery.sent_recipients, Some(&vault_root))
        {
            eprintln!("[mail_sync] company {company_id} screener retriage failed: {e}");
            warnings.push(format!("Screener history retriage error: {e}"));
        }
        let mut res = ingest_parsed_emails_tx(db, company_id, Some(&vault_root), batch.uid_validity, &batch.messages, "imap")?;
        if let Some(sb) = spam_batch.as_ref() {
            let sres = ingest_parsed_emails_tx(db, company_id, Some(&vault_root), sb.uid_validity, &sb.messages, "imap_spam")?;
            res.0 += sres.0; res.1 += sres.1; res.2 += sres.2; res.3 += sres.3;
            let sw_text = sb.warnings.join("; ");
            db.record_mail_sync_cursor(&UpdateMailCursor {
                company_id, mailbox_key: &mailbox_key, folder: &sb.folder, uid_validity: sb.uid_validity, last_uid: sb.highest_uid,
                last_status: if sb.warnings.is_empty() { "ok" } else { "warning" }, last_error: &sw_text,
                added_messages: sres.0, added_attachments: sres.2, poll_interval_secs: poll_secs, backfill_days: cfg_backfill.min(30),
            })?;
        }
        let warn_joined = warnings.join("; ");
        db.record_mail_sync_cursor(&UpdateMailCursor {
            company_id, mailbox_key: &mailbox_key, folder: &folder,
            uid_validity: batch.uid_validity, last_uid: batch.highest_uid,
            last_status: if warnings.is_empty() { "ok" } else { "warning" }, last_error: &warn_joined,
            added_messages: res.0, added_attachments: res.2, poll_interval_secs: poll_secs, backfill_days: cfg_backfill,
        })?;
        Ok(res)
    });
    let (imported, duplicates_skipped, attachments_archived, retired_followups) = match write_res {
        Ok(v) => v,
        Err(e) => {
            let msg = e.to_string();
            if let Err(ce) = pool.write(|db| db.record_mail_sync_cursor(&UpdateMailCursor {
                company_id, mailbox_key: &mailbox_key, folder: &folder,
                uid_validity: prev_cursor.as_ref().map_or(0, |c| c.uid_validity), last_uid: prev_cursor.as_ref().map_or(0, |c| c.last_uid),
                last_status: "error", last_error: &msg, added_messages: 0, added_attachments: 0, poll_interval_secs: poll_secs, backfill_days: cfg_backfill,
            })) {
                eprintln!("[mail_sync] company {company_id} failed recording ingest error cursor: {ce}");
            }
            return Err(msg);
        }
    };

    Ok(MailSyncOutcome {
        folder, imported, duplicates_skipped, attachments_archived, retired_followups, highest_uid: batch.highest_uid, warnings,
    })
}

pub fn ingest_parsed_emails_tx(
    db: &mut StateraDb,
    company_id: u64,
    vault_root: Option<&Path>,
    uid_validity: u64,
    messages: &[InboundImapMessage],
    source_tag: &str,
) -> Result<(u64, u64, u64, u64), StoreError> {
    let mut imported = 0_u64;
    let mut duplicates = 0_u64;
    let mut attachments_archived = 0_u64;
    let mut retired = 0_u64;
    for m in messages {
        let ext_ref = if !m.message_id.trim().is_empty() {
            format!("msg:{}", m.message_id.trim())
        } else if uid_validity > 0 {
            format!("imap:{uid_validity}:{}", m.uid)
        } else if m.uid.starts_with("batch-") || m.uid.starts_with("mcp-") {
            let fp = sha3_256_hex(
                format!("{}|{}|{}", m.from_email.trim(), m.subject, m.body).as_bytes(),
            );
            format!("msg-sha3:{}", &fp[..32])
        } else {
            format!("imap-{}", m.uid)
        };
        if db.inbox_external_ref_exists(company_id, &ext_ref)? {
            // Hydrate body_html + inline cid: images onto pre-v0.11.0 legacy rows during backfill/re-sync.
            if let Some(mid) = db.backfill_inbox_email_html(
                company_id, &ext_ref, &m.subject, &m.body_html, &m.cc_addresses, &m.in_reply_to,
            )? {
                for img in &m.inline_images {
                    db.save_inbox_inline_media(
                        company_id, mid, &img.content_id, &img.content_type, &img.bytes,
                    )?;
                }
            }
            duplicates += 1;
            continue;
        }
        let sender_email = if m.from_email.trim().is_empty() {
            "unknown@sender.local"
        } else {
            m.from_email.trim()
        };
        let sender_name = if m.from_name.trim().is_empty() {
            sender_email
        } else {
            m.from_name.trim()
        };
        let allow_einvoice_scan = source_tag != "imap_spam" && !m.spam_headers_flagged
            && db.is_approved_einvoice_sender(company_id, sender_email).unwrap_or(false);
        let parsed_atts: Vec<_> = m.attachments.iter().map(|att| {
            allow_einvoice_scan.then(|| statera_store::german::einvoice_parse::parse_inbound_einvoice_bytes(&att.bytes).ok()).flatten()
        }).collect();
        let (msg_ret, msg_atts) = db.run_atomic_tx("ingest_email_msg", |db| {
            let (contact, _) = db.find_or_create_public_crm_contact(company_id, sender_name, sender_email, "", source_tag)?;
            let body = if m.subject.is_empty() { m.body.clone() } else { format!("[{}] {}", m.subject, m.body) };
            let r_cnt = db.retire_answered_for_contact(company_id, contact.id)?;
            let meta = InboundEmailMeta {
                subject: m.subject.clone(), body_html: m.body_html.clone(), cc_addresses: m.cc_addresses.clone(),
                in_reply_to: m.in_reply_to.clone(),
                imap_folder: if m.imap_folder.is_empty() { "INBOX".to_owned() } else { m.imap_folder.clone() },
                spam_headers_flagged: m.spam_headers_flagged, own_mailbox_email: String::new(),
            };
            let row = db.ingest_inbox_email_rich_with_vault(company_id, contact.id, SixChannel::Email, "email_inbound", &body, &ext_ref, &meta, vault_root)?;
            for img in &m.inline_images { db.save_inbox_inline_media(company_id, row.id, &img.content_id, &img.content_type, &img.bytes)?; }
            let mut att_cnt = 0_u64;
            for (att, parsed_opt) in m.attachments.iter().zip(parsed_atts.iter()) {
                let doc_req = DocIngestRequest { original_filename: att.filename.clone(), raw_bytes: att.bytes.clone(), text_override: None, hint: None, classifier_source: format!("email_attachment:{source_tag}") };
                let ingested = db.ingest_and_autosort_document(company_id, vault_root, &doc_req)?;
                db.link_inbox_message_doc(company_id, row.id, ingested.document.id)?;
                if let Some(p) = parsed_opt && let Err(err) = db.try_autocreate_einvoice_vendor_bill_parsed(company_id, Some(ingested.document.id), p, "") {
                    eprintln!("[mail_sync] einvoice auto-draft failed for doc #{}: {err}", ingested.document.id);
                }
                att_cnt += 1;
            }
            Ok((r_cnt, att_cnt))
        })?;
        retired += msg_ret;
        attachments_archived += msg_atts;
        imported += 1;
    }
    Ok((imported, duplicates, attachments_archived, retired))
}

/// Check whether a company's IMAP mailbox is due for its periodic background poll.
pub fn company_imap_due_for_poll(pool: &Arc<DbPool>, company_id: u64) -> bool {
    let Ok(cfg_opt) = pool.read(|db| db.get_transport_config(company_id, "imap")) else {
        return false;
    };
    let Some(cfg) = cfg_opt.filter(|c| c.active && !c.endpoint.trim().is_empty()) else {
        return false;
    };
    let extra: Value = serde_json::from_str(&cfg.extra_json).unwrap_or_else(|_| json!({}));
    if !extra.get("auto_sync").and_then(Value::as_bool).unwrap_or(true) {
        return false;
    }
    let poll_secs = extra
        .get("poll_interval_secs")
        .and_then(Value::as_u64)
        .unwrap_or(180)
        .clamp(30, 86_400);
    let use_tls = extra.get("use_tls").and_then(Value::as_bool).unwrap_or(true);
    let (host, _) = parse_imap_host_port(&cfg.endpoint, use_tls);
    let active_key = format!("{}@{host}", cfg.username.trim());
    let Ok(cursors) = pool.read(|db| db.list_mail_sync_cursors(company_id)) else {
        return false;
    };
    let Some(inbox) = cursors
        .into_iter()
        .find(|c| c.folder.eq_ignore_ascii_case("INBOX") && c.mailbox_key.eq_ignore_ascii_case(&active_key))
    else {
        return true;
    };
    if inbox.last_sync_at.trim().is_empty() {
        return true;
    }
    let Ok(last) = DateTime::parse_from_rfc3339(&inbox.last_sync_at) else {
        return true;
    };
    let elapsed = Utc::now().signed_duration_since(last.with_timezone(&Utc)).num_seconds();
    elapsed < 0 || u64::try_from(elapsed).unwrap_or(0) >= poll_secs
}

/// Poll all companies whose active IMAP mailbox is due, emitting live SSE deltas or errors.
pub async fn poll_due_mailboxes(state: &crate::web::AppState, vault_dir: &Path) {
    let cids = match state.pool.read(StateraDb::list_active_imap_company_ids) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[mail_sync] failed to list active IMAP companies: {e}");
            return;
        }
    };
    let allow_local = state.fiscal_mode == FiscalMode::DevSandbox;
    for cid in cids {
        if !state.pool.read(|db| db.is_module_enabled(cid, "inbox-crm")).unwrap_or(false) || !company_imap_due_for_poll(&state.pool, cid) { continue; }
        match sync_company_imap(&state.pool, vault_dir, cid, &ImapSyncReq::default(), allow_local).await {
            Ok(out) if out.imported > 0 || out.attachments_archived > 0 => {
                state.emit_for(cid, "inbox", &format!("Auto-synced {} emails ({} attachments archived)", out.imported, out.attachments_archived));
            }
            Ok(out) if !out.warnings.is_empty() => state.emit_for(cid, "mail_sync", &format!("Mailbox sync completed with {} warning(s): {}", out.warnings.len(), out.warnings[0])),
            Ok(_) => {}
            Err(err) => state.emit_for(cid, "mail_sync", &format!("Mailbox sync paused: {err}")),
        }
    }
}

/// Single source of truth for outbound email live SMTP sending (fails closed on DB error or any disabled alias).
pub fn is_email_live_send_enabled(db: &StateraDb, company_id: u64) -> bool {
    db.is_channel_live_send_enabled(company_id, "email", "smtp", "STATERA_LIVE_SMTP").unwrap_or(false)
}

/// Single source of truth for outbound WhatsApp/OpenWA live sending (fails closed on DB error or any disabled alias).
pub fn is_openwa_live_send_enabled(db: &StateraDb, company_id: u64) -> bool {
    db.is_channel_live_send_enabled(company_id, "whatsapp", "openwa", "STATERA_LIVE_OPENWA").unwrap_or(false)
}

pub fn build_bootstrap_transports_json(db: &StateraDb, company_id: u64) -> Value {
    let imap = db.get_transport_config(company_id, "imap").ok().flatten();
    let smtp = db.get_transport_config(company_id, "smtp").ok().flatten();
    let cursors = db.list_mail_sync_cursors(company_id).unwrap_or_default();
    let active_key = imap.as_ref().map(|c| {
        let ex: Value = serde_json::from_str(&c.extra_json).unwrap_or_else(|_| json!({}));
        let tls = ex.get("use_tls").and_then(Value::as_bool).unwrap_or(true);
        let (h, _) = parse_imap_host_port(&c.endpoint, tls);
        format!("{}@{h}", c.username.trim())
    });
    let inbox_cur = cursors.into_iter().find(|c| c.folder.eq_ignore_ascii_case("INBOX") && active_key.as_deref().is_none_or(|k| c.mailbox_key.eq_ignore_ascii_case(k)));
    let outbox = db.outbox_metrics(company_id).ok();
    let imap_configured = imap.as_ref().is_some_and(|c| c.active && !c.endpoint.is_empty());
    let smtp_live = is_email_live_send_enabled(db, company_id);
    let openwa_live = is_openwa_live_send_enabled(db, company_id);
    let email_address = smtp.as_ref().map(|c| c.from_address.as_str()).filter(|s| !s.is_empty())
        .or_else(|| imap.as_ref().map(|c| c.from_address.as_str()).filter(|s| !s.is_empty()))
        .or_else(|| imap.as_ref().map(|c| c.username.as_str())).unwrap_or("");
    json!({
        "mode": if smtp_live { "live_smtp" } else { "safe_outbox" }, "send_mode": if smtp_live { "live_send" } else { "read_and_draft_only" },
        "imap_configured": imap_configured, "smtp_configured": smtp_live, "email_address": email_address,
        "last_sync_at": inbox_cur.as_ref().map_or("", |c| c.last_sync_at.as_str()), "last_sync_status": inbox_cur.as_ref().map_or("idle", |c| c.last_status.as_str()),
        "last_sync_error": inbox_cur.as_ref().map_or("", |c| c.last_error.as_str()), "synced_messages": inbox_cur.as_ref().map_or(0, |c| c.synced_messages),
        "synced_attachments": inbox_cur.as_ref().map_or(0, |c| c.synced_attachments), "outbox_pending": outbox.as_ref().map_or(0, |m| m.pending + m.retrying),
        "openwa_configured": openwa_live,
    })
}

//! Vault-backed IMAP sync engine, incremental cursor updates, idempotent email ingestion,
//! automatic `GoBD` vault attachment archiving, and background poll scheduling (`Phase 21`).

use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::attribution::SixChannel;
use statera_pqc::sha3_256_hex;
use statera_store::connectors_store::read_connector_secret_0600;
use statera_store::db::{StateraDb, StoreError};
use statera_store::pool::DbPool;
use statera_store::slice8::DocIngestRequest;
use statera_store::slice9::FiscalMode;
use statera_store::transports::UpdateMailCursor;

use crate::transports::imap_client::{ImapSyncOptions, imap_sync_folder};
use crate::transports::mail_mime::InboundImapMessage;

pub const MAIL_VAULT_SLUG: &str = "msg-smtp-imap";
pub const VAULT_REF_PREFIX: &str = "vault:";

/// True only when `secret_ref` explicitly targets the company `0600` PQ mail vault
/// (`vault:` or `vault:msg-smtp-imap`) — matches `resolve_mail_secret` so empty rows can't self-promote.
pub fn is_vault_bound_mail_secret(secret_ref: &str) -> bool {
    secret_ref
        .trim()
        .strip_prefix(VAULT_REF_PREFIX)
        .is_some_and(|slug| slug.is_empty() || slug == MAIL_VAULT_SLUG)
}

/// Resolve a mail transport secret safely: strictly restricts `vault:` reads to `MAIL_VAULT_SLUG`
/// so no other connector's API key (or empty pre-vault sleeper row) can read the sealed secret.
pub fn resolve_mail_secret(vault_dir: &Path, company_id: u64, secret_ref: &str) -> String {
    let trimmed = secret_ref.trim();
    if let Some(slug) = trimmed.strip_prefix(VAULT_REF_PREFIX) {
        if slug.is_empty() || slug == MAIL_VAULT_SLUG {
            return read_connector_secret_0600(vault_dir, company_id, MAIL_VAULT_SLUG)
                .unwrap_or_default();
        }
        return String::new();
    }
    trimmed.to_owned()
}

pub fn parse_imap_host_port(endpoint: &str, use_tls: bool) -> (String, u16) {
    let default_port = if use_tls { 993 } else { 143 };
    let trimmed = endpoint
        .trim()
        .trim_start_matches("imap://")
        .trim_start_matches("imaps://");
    trimmed.rsplit_once(':').map_or_else(
        || (trimmed.to_owned(), default_port),
        |(h, p)| (h.to_owned(), p.parse::<u16>().unwrap_or(default_port)),
    )
}

pub fn parse_smtp_host_port(endpoint: &str, tls_mode: &str) -> (String, u16) {
    let default_port = if tls_mode.eq_ignore_ascii_case("implicit") { 465 } else { 587 };
    let trimmed = endpoint
        .trim()
        .trim_start_matches("smtp://")
        .trim_start_matches("smtps://");
    trimmed.rsplit_once(':').map_or_else(
        || (trimmed.to_owned(), default_port),
        |(h, p)| (h.to_owned(), p.parse::<u16>().unwrap_or(default_port)),
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MailSyncOutcome {
    pub folder: String,
    pub imported: u64,
    pub duplicates_skipped: u64,
    pub attachments_archived: u64,
    pub retired_followups: u64,
    pub highest_uid: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ImapSyncReq {
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub backfill_days: Option<u32>,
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
    let use_tls = extra.get("use_tls").and_then(Value::as_bool).unwrap_or(true);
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
    let (host, port) = parse_imap_host_port(&cfg.endpoint, use_tls);
    let password = resolve_mail_secret(vault_dir, company_id, &cfg.secret_ref);
    let mailbox_key = format!("{}@{}", cfg.username.trim(), host);
    let prev_cursor = pool
        .read(|db| db.get_mail_sync_cursor(company_id, &mailbox_key, &folder))
        .ok()
        .flatten();
    let opts = ImapSyncOptions {
        folder: folder.clone(),
        since_uid: if req.backfill_days.is_some() {
            None
        } else {
            prev_cursor.as_ref().map(|c| c.last_uid).filter(|&u| u > 0)
        },
        prev_uid_validity: prev_cursor.as_ref().map_or(0, |c| c.uid_validity),
        backfill_days: req.backfill_days.or(Some(cfg_backfill)),
        unseen_only: req.unseen_only.unwrap_or(false),
        limit: req.limit.unwrap_or(50).clamp(1, 200),
        allow_local_plain,
    };

    let batch = match imap_sync_folder(&host, port, use_tls, &cfg.username, &password, &opts).await {
        Ok(b) => b,
        Err(err) => {
            let _ = pool.write(|db| {
                db.record_mail_sync_cursor(&UpdateMailCursor {
                    company_id,
                    mailbox_key: &mailbox_key,
                    folder: &folder,
                    uid_validity: prev_cursor.as_ref().map_or(0, |c| c.uid_validity),
                    last_uid: prev_cursor.as_ref().map_or(0, |c| c.last_uid),
                    last_status: "error",
                    last_error: &err,
                    added_messages: 0,
                    added_attachments: 0,
                    poll_interval_secs: poll_secs,
                    backfill_days: cfg_backfill,
                })
            });
            return Err(err);
        }
    };

    let vault_root = vault_dir.to_path_buf();
    let (imported, duplicates_skipped, attachments_archived, retired_followups) = pool
        .write(|db| {
            let res = ingest_parsed_emails_tx(
                db,
                company_id,
                Some(&vault_root),
                batch.uid_validity,
                &batch.messages,
                "imap",
            )?;
            let _ = db.record_mail_sync_cursor(&UpdateMailCursor {
                company_id,
                mailbox_key: &mailbox_key,
                folder: &folder,
                uid_validity: batch.uid_validity,
                last_uid: batch.highest_uid,
                last_status: "ok",
                last_error: "",
                added_messages: res.0,
                added_attachments: res.2,
                poll_interval_secs: poll_secs,
                backfill_days: cfg_backfill,
            })?;
            Ok(res)
        })
        .map_err(|e| e.to_string())?;

    Ok(MailSyncOutcome {
        folder,
        imported,
        duplicates_skipped,
        attachments_archived,
        retired_followups,
        highest_uid: batch.highest_uid,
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
        let (contact, _) = db.find_or_create_public_crm_contact(
            company_id,
            sender_name,
            sender_email,
            "",
            source_tag,
        )?;
        let body = if m.subject.is_empty() {
            m.body.clone()
        } else {
            format!("[{}] {}", m.subject, m.body)
        };
        retired += db.retire_answered_for_contact(company_id, contact.id)?;
        let row = db.ingest_inbox_message(
            company_id,
            contact.id,
            SixChannel::Email,
            "email_inbound",
            &body,
            &ext_ref,
        )?;
        for att in &m.attachments {
            let doc_req = DocIngestRequest {
                original_filename: att.filename.clone(),
                raw_bytes: att.bytes.clone(),
                text_override: None,
                hint: None,
                classifier_source: format!("email_attachment:{source_tag}"),
            };
            if let Ok(doc_res) = db.ingest_and_autosort_document(company_id, vault_root, &doc_req) {
                let _ = db.link_inbox_message_doc(company_id, row.id, doc_res.document.id);
                attachments_archived += 1;
            }
        }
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
    let Ok(cids) = state
        .pool
        .read(StateraDb::list_active_imap_company_ids)
    else {
        return;
    };
    let allow_local = state.fiscal_mode == FiscalMode::DevSandbox;
    for cid in cids {
        if !company_imap_due_for_poll(&state.pool, cid) {
            continue;
        }
        match sync_company_imap(&state.pool, vault_dir, cid, &ImapSyncReq::default(), allow_local).await {
            Ok(out) if out.imported > 0 || out.attachments_archived > 0 => {
                state.emit_for(
                    cid,
                    "inbox",
                    &format!(
                        "Auto-synced {} emails ({} attachments archived)",
                        out.imported, out.attachments_archived
                    ),
                );
            }
            Ok(_) => {}
            Err(err) => {
                state.emit_for(cid, "mail_sync", &format!("Mailbox sync paused: {err}"));
            }
        }
    }
}

/// Build ground-truth mailbox + outbox + intake status JSON for `/api/v2/bootstrap` & Ambient Lifeline.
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
    let inbox_cur = cursors.into_iter().find(|c| {
        c.folder.eq_ignore_ascii_case("INBOX")
            && active_key.as_deref().is_none_or(|k| c.mailbox_key.eq_ignore_ascii_case(k))
    });
    let outbox = db.outbox_metrics(company_id).ok();
    let email_cfg = db.get_transport_config(company_id, "email").ok().flatten();
    let smtp_eff = email_cfg.as_ref().or(smtp.as_ref());
    let imap_configured = imap.as_ref().is_some_and(|c| c.active && !c.endpoint.is_empty());
    let smtp_live = smtp_eff.is_some_and(|c| c.active && c.mode == "live")
        || (smtp_eff.is_none() && std::env::var("STATERA_LIVE_SMTP").as_deref() == Ok("1"));
    let email_address = smtp
        .as_ref()
        .map(|c| c.from_address.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| imap.as_ref().map(|c| c.from_address.as_str()).filter(|s| !s.is_empty()))
        .or_else(|| imap.as_ref().map(|c| c.username.as_str()))
        .unwrap_or("");
    json!({
        "mode": if smtp_live { "live_smtp" } else { "safe_outbox" },
        "send_mode": if smtp_live { "live_send" } else { "read_and_draft_only" },
        "imap_configured": imap_configured,
        "smtp_configured": smtp_live,
        "email_address": email_address,
        "last_sync_at": inbox_cur.as_ref().map_or("", |c| c.last_sync_at.as_str()),
        "last_sync_status": inbox_cur.as_ref().map_or("idle", |c| c.last_status.as_str()),
        "last_sync_error": inbox_cur.as_ref().map_or("", |c| c.last_error.as_str()),
        "synced_messages": inbox_cur.as_ref().map_or(0, |c| c.synced_messages),
        "synced_attachments": inbox_cur.as_ref().map_or(0, |c| c.synced_attachments),
        "outbox_pending": outbox.as_ref().map_or(0, |m| m.pending + m.retrying),
        "openwa_configured": std::env::var("STATERA_LIVE_OPENWA").as_deref() == Ok("1"),
    })
}

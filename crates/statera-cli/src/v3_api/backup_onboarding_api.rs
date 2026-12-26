//! Turnkey Self-Host Backups & Guided In-Browser Owner Setup Wizard:
//! - 1-click hot consistent `SQLite` backup download (`GET /api/v3/backup/download`) — Owner-only,
//!   **PQ-sealed (`ML-KEM-1024 + X25519 + AES-256-GCM`)** by default (or explicit `?format=raw`),
//!   detached-signed with `ML-DSA-65` (`SigDomain::Backup`) + `SHA3-256` digest header.
//! - Guided in-browser Owner Setup Wizard (`POST /api/v3/onboarding/apply`).

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::bank_drivers::{builtin_german_bank_drivers, detect_german_bank_from_iban};
use statera_core::banking::{Action, Role};
use statera_core::service_connectors::builtin_service_connectors;
use statera_pqc::{
    SigDomain, load_or_create_pq_seal_keypair_0600, random_token_hex, seal_bytes_pq, sha3_256_hex,
    sign_detached_in,
};

use crate::cli::dr_bundle::{
    build_dr_zip_bytes, make_private_staging_dir_for_db, restore_dr_bytes,
    verify_restored_dr_integrity,
};
use statera_store::vault_pq::verify_connector_vault_readable;
use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Default, Deserialize)]
pub struct BackupDownloadQuery {
    #[serde(default)]
    pub format: String, // "pq" (default ML-KEM-1024+X25519+AES-256-GCM) | "raw" (owner explicit sqlite)
}

pub(crate) fn require_full_instance_owner(
    st: &AppState,
    session: &statera_store::auth::AuthenticatedSession,
) -> Result<(), Response> {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Only unscoped Owner role may execute full-instance backup or host-global OTA operations",
        ));
    }
    let all_ids: Vec<u64> = match st.pool.read(|db| {
        Ok(db
            .list_company_entities()?
            .into_iter()
            .map(|c| c.id)
            .collect())
    }) {
        Ok(ids) => ids,
        Err(e) => return Err(store_err_response(&e)),
    };
    if all_ids.is_empty() || all_ids.iter().any(|id| !session.allowed_companies.contains(id)) {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "Full database backup requires Owner scope over every legal entity on this instance",
        ));
    }
    Ok(())
}

/// 1-click hot consistent `SQLite` backup (`VACUUM INTO`) — full-instance Owner-only, snapshotted inside a
/// `0700` private dir with CSPRNG filename, encrypted DR bundle by default (`GET`/`POST`), or explicit
/// plaintext SQLite via `POST /api/v3/backup/download?format=raw` with fresh step-up verification.
pub async fn api_v3_backup_download(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    method: Method,
    Query(q): Query<BackupDownloadQuery>,
    body: Option<Json<PqKeyExportBody>>,
) -> Response {
    if let Err(resp) = require_full_instance_owner(&st, &session) {
        return resp;
    }
    let want_raw = q.format.eq_ignore_ascii_case("raw") || q.format.eq_ignore_ascii_case("sqlite");
    if want_raw {
        if method != Method::POST {
            return json_err(
                StatusCode::METHOD_NOT_ALLOWED,
                "Plaintext raw SQLite export requires POST /api/v3/backup/download?format=raw with step-up verification",
            );
        }
        let tok = body
            .and_then(|j| j.0.stepup_token)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let cid = session.active_company_id;
        let email = session.user_email.clone();
        let ph = sha3_256_hex(format!("export_raw_backup|{cid}|{}", email.to_ascii_lowercase()).as_bytes());
        let stepup_ok = match tok {
            Some(ref raw_tok) => match st.pool.write(|db| {
                db.consume_stepup_token_strict(raw_tok, &email, "export_raw_backup", &ph)
            }) {
                Ok(v) => v,
                Err(e) => return store_err_response(&e),
            },
            None => false,
        };
        if let Err(resp) = enforce_cedar(&session, Action::RotateKeys, stepup_ok) {
            return resp;
        }
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let Ok(nonce) = random_token_hex(12) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "CSPRNG nonce generation failed");
    };
    let vault_dir = vault_dir_for_db(&st.db_path);
    if !want_raw && let Err(e) = verify_connector_vault_readable(&vault_dir) {
        eprintln!("[statera][backup] connector vault unreadable: {e}");
        return json_err(StatusCode::CONFLICT, "Refusing backup while encrypted connector vault is unreadable");
    }
    let tmp_dir = match make_private_staging_dir_for_db(&st.db_path, ".statera-bk") {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[statera][backup] staging dir failed: {e}");
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Backup staging failed");
        }
    };
    let tmp_path = tmp_dir.join(format!("statera-snap-{stamp}-{nonce}.sqlite"));
    let snap_res = st.pool.write(|db| {
        let ver = db.verify_all()?;
        if !ver.ok {
            return Err(statera_store::db::StoreError::Integrity(format!(
                "refusing to sign backup while ledger/audit verify_all failed ({} issues)",
                ver.issues.len()
            )));
        }
        db.verify_active_audit_key_matches_db()?;
        db.snapshot_consistent(&tmp_path)?;
        let kp = db.active_audit_keypair()?;
        Ok((ver.ok, ver.audit_entries_verified, kp))
    });
    let (verify_ok, audit_links, audit_kp) = match snap_res {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            if matches!(e, statera_store::db::StoreError::Integrity(ref m) if !m.starts_with("refusing to sign backup")) {
                eprintln!("[statera][backup] snapshot failed: {e}");
                return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Backup snapshot failed");
            }
            return store_err_response(&e);
        }
    };
    let (body_bytes, content_type, ext, format_label) = if want_raw {
        let raw_bytes = match std::fs::read(&tmp_path) {
            Ok(b) => { let _ = std::fs::remove_dir_all(&tmp_dir); b }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp_dir);
                eprintln!("[statera][backup] read snapshot failed: {e}");
                return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to read backup snapshot");
            }
        };
        (raw_bytes, "application/x-sqlite3", "sqlite", "plaintext_explicit_owner")
    } else {
        let zip_res = build_dr_zip_bytes(&st.db_path, &tmp_path, &vault_dir, false);
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let (dr_zip_bytes, _files_packed) = match zip_res {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[statera][backup] assemble DR bundle failed: {e}");
                return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to assemble DR backup bundle");
            }
        };
        let key_path = vault_dir.join("vault_unseal.pqkey");
        let seal_kp = match load_or_create_pq_seal_keypair_0600(&key_path) {
            Ok(kp) => kp,
            Err(e) => {
                eprintln!("[statera][backup] key init failed: {e}");
                return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Encrypted backup key initialization failed");
            }
        };
        let sealed = match seal_bytes_pq(&seal_kp.public_key(), "statera-backup-v1", &dr_zip_bytes) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("[statera][backup] sealing failed: {e}");
                return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Encrypted backup sealing failed");
            }
        };
        (sealed, "application/octet-stream", "enc", "encrypted_dr_bundle")
    };

    let sha3_hex = sha3_256_hex(&body_bytes);
    let pq_sig = match sign_detached_in(SigDomain::Backup, &audit_kp, &body_bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[statera][backup] signature failed: {e}");
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Backup signature generation failed");
        }
    };
    let key_fp = sha3_256_hex(audit_kp.public_key_hex.as_bytes());

    let fname = format!("attachment; filename=\"statera-backup-{stamp}.{ext}\"");
    let mut resp = Response::new(axum::body::Body::from(body_bytes));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(v) = HeaderValue::from_str(&fname) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = HeaderValue::from_str(&sha3_hex) {
        h.insert("x-statera-sha3-256", v);
    }
    if let Ok(v) = HeaderValue::from_str(&audit_links.to_string()) {
        h.insert("x-statera-audit-links", v);
    }
    h.insert("x-statera-verify-ok", HeaderValue::from_static(if verify_ok { "true" } else { "false" }));
    h.insert("x-statera-backup-format", HeaderValue::from_static(format_label));
    if let Ok(v) = HeaderValue::from_str(&pq_sig) {
        h.insert("x-statera-signature", v);
    }
    if let Ok(v) = HeaderValue::from_str(&key_fp) {
        h.insert("x-statera-key-fp", v);
    }
    resp
}

#[derive(Debug, Default, Deserialize)]
pub struct PqKeyExportBody {
    #[serde(default)]
    pub stepup_token: Option<String>,
}

/// Export the host's offline backup recovery key (`vault_unseal.pqkey`) for disaster recovery.
/// Requires Owner role + fresh single-use step-up verification (`Action::RotateKeys`) and seals an audit entry.
pub async fn api_v3_backup_pq_key_download(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    body: Option<Json<PqKeyExportBody>>,
) -> Response {
    if let Err(resp) = require_full_instance_owner(&st, &session) {
        return resp;
    }
    let tok = body
        .and_then(|j| j.0.stepup_token)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let cid = session.active_company_id;
    let email = session.user_email.clone();
    let ph = sha3_256_hex(format!("export_pq_key|{cid}|{}", email.to_ascii_lowercase()).as_bytes());
    let stepup_ok = match tok {
        Some(ref raw_tok) => match st.pool.write(|db| db.consume_stepup_token_strict(raw_tok, &email, "export_pq_key", &ph)) {
            Ok(v) => v,
            Err(e) => return store_err_response(&e),
        },
        None => false,
    };
    if let Err(resp) = enforce_cedar(&session, Action::RotateKeys, stepup_ok) {
        return resp;
    }
    let key_path = vault_dir_for_db(&st.db_path).join("vault_unseal.pqkey");
    let kp = match load_or_create_pq_seal_keypair_0600(&key_path) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("[statera][backup] recovery key init failed: {e}");
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Recovery key initialization failed");
        }
    };
    let bytes = match serde_json::to_vec_pretty(&kp).map(statera_pqc::Zeroizing::new) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[statera][backup] recovery key serialize failed: {e}");
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Recovery key serialization failed");
        }
    };
    let sha3 = sha3_256_hex(&bytes);
    if let Err(e) = st.pool.write(|db| {
        db.record_audit_event(
            "security.pq_key_exported",
            &format!("company={cid}|actor={email}|sha3={sha3}"),
        )
    }) {
        return store_err_response(&e);
    }
    st.emit_for(cid, "security", "Owner exported offline backup recovery key (audited)");
    let mut resp = Response::new(axum::body::Body::from(bytes.to_vec()));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"statera-recovery-key.json\""),
    );
    if let Ok(v) = HeaderValue::from_str(&sha3) {
        h.insert("x-statera-sha3-256", v);
    }
    resp
}

/// Live Disaster-Recovery round-trip self-test (`POST /api/v3/backup/verify-roundtrip`):
/// builds a full DR bundle, seals with `STPQ1\0`, unseals via `open_bytes_pq`, restores into a
/// private `0700` temp directory, runs `verify_all()`, cleans up, and returns verifiable proof.
pub async fn api_v3_backup_verify_roundtrip(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> Response {
    if let Err(resp) = require_full_instance_owner(&st, &session) {
        return resp;
    }
    let vault_dir = vault_dir_for_db(&st.db_path);
    // Stage completely OUTSIDE live `vault/` in a private 0700 sibling directory (zero live vault mutation).
    let tmp_dir = match make_private_staging_dir_for_db(&st.db_path, ".statera-verify") {
        Ok(d) => d,
        Err(e) => {
            eprintln!("[statera][backup] verify staging dir failed: {e}");
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Backup verification staging failed");
        }
    };
    let snap_path = tmp_dir.join("snap.sqlite");
    if let Err(e) = st.pool.write(|db| db.snapshot_consistent(&snap_path)) {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        eprintln!("[statera][backup] verify snapshot failed: {e}");
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "Backup verification snapshot failed");
    }
    let res: Result<(usize, usize, usize, String), String> = (|| {
        let (dr_zip, packed) = build_dr_zip_bytes(&st.db_path, &snap_path, &vault_dir, false)?;
        let live_key_path = vault_dir.join("vault_unseal.pqkey");
        let (seal_kp, restore_key_opt) = if live_key_path.is_file() {
            let kp = statera_pqc::load_pq_seal_keypair_readonly(&live_key_path)
                .map_err(|e| format!("read recovery unseal key: {e}"))?;
            (kp, Some(live_key_path))
        } else {
            // Live vault has no seal key yet: use an ephemeral in-memory keypair (zero writes to live vault/).
            let kp = statera_pqc::generate_pq_seal_keypair().map_err(|e| format!("ephemeral backup key: {e}"))?;
            (kp, None)
        };
        let sealed = seal_bytes_pq(&seal_kp.public_key(), "statera-backup-v1", &dr_zip).map_err(|e| e.to_string())?;
        let digest = sha3_256_hex(&sealed);
        let opened = statera_pqc::open_bytes_pq(&seal_kp, "statera-backup-v1", &sealed).map_err(|e| e.to_string())?;
        let restored_db = tmp_dir.join("restored").join("statera.db");
        let restored_files = restore_dr_bytes(&opened, &restored_db, restore_key_opt.as_deref(), false)?;
        if restored_files != packed {
            return Err(format!("restored file count mismatch: {restored_files} != {packed}"));
        }
        let (audit_links, vault_secrets) = verify_restored_dr_integrity(&restored_db, false)?;
        Ok((restored_files, usize::try_from(audit_links).unwrap_or(0), vault_secrets, digest))
    })();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    match res {
        Ok((files_restored, audit_links, vault_secrets, sha3)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "restorable": true,
                "files_restored": files_restored,
                "audit_entries_verified": audit_links,
                "vault_secrets_verified": vault_secrets,
                "sealed_sha3_256": sha3,
            })),
        )
            .into_response(),
        Err(e) => {
            eprintln!("[statera][backup] verify-roundtrip failed: {e}");
            json_err(StatusCode::INTERNAL_SERVER_ERROR, "Backup round-trip verification failed")
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct OnboardingApplyBody {
    #[serde(alias = "name")]
    pub company_name: String,
    #[serde(default)]
    pub legal_form: String,
    #[serde(default)]
    pub vat_id: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub iban: String,
    #[serde(default)]
    pub profile_slug: String,
    #[serde(default)]
    pub ai_provider_slug: String,
}

/// Guided in-browser Owner Setup Wizard: sets company profile, vertical modules, auto-detected German bank, and BYO-AI in 1 click.
pub async fn api_v3_onboarding_apply(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<OnboardingApplyBody>,
) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(
            StatusCode::FORBIDDEN,
            "Only unscoped Owner role may modify company legal profile & vertical onboarding",
        );
    }
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let want_ai = b.ai_provider_slug.trim().to_ascii_lowercase();
    let want_profile = b.profile_slug.trim();
    if !want_profile.is_empty() && statera_core::modules::find_profile(want_profile).is_none() {
        return json_err(StatusCode::BAD_REQUEST, format!("unknown vertical profile '{want_profile}'"));
    }
    let vault_dir = crate::v2_api::vault_dir_for_db(&st.db_path);
    let res = st.pool.write(|db| {
        db.run_atomic_tx("owner_setup_wizard", |db| {
            // Validate requested AI provider BEFORE mutating company profile / modules.
            let planned_ai = if want_ai.is_empty() {
                None
            } else if let Some(existing) = db.list_service_connectors_status(cid)?.into_iter().find(|r| r.installed && r.manifest.slug.eq_ignore_ascii_case(&want_ai)) {
                if !existing.manifest.category.starts_with("ai_") {
                    return Err(statera_store::db::StoreError::Integrity(format!("connector '{}' is not an AI provider", existing.manifest.slug)));
                }
                Some(Ok(existing))
            } else if let Some(svc) = builtin_service_connectors().into_iter().find(|s| s.slug.eq_ignore_ascii_case(&want_ai)) {
                if !svc.category.starts_with("ai_") {
                    return Err(statera_store::db::StoreError::Integrity(format!("connector '{}' is not an AI provider", svc.slug)));
                }
                Some(Err(svc))
            } else {
                return Err(statera_store::db::StoreError::Integrity(format!("unknown AI provider slug '{want_ai}'")));
            };
            let comp = db.update_company_profile(
                cid, &b.company_name,
                if b.legal_form.trim().is_empty() { "GmbH" } else { &b.legal_form },
                &b.vat_id, &b.iban, &b.city,
            )?;
            let mut applied_profile = None;
            if !want_profile.is_empty() {
                db.apply_vertical_profile(cid, want_profile)?;
                applied_profile = Some(want_profile.to_owned());
            }
            let mut detected_bank = None;
            let clean_iban = b.iban.trim();
            if !clean_iban.is_empty() {
                let det = detect_german_bank_from_iban(clean_iban);
                if det.iban_valid_checksum
                    && !det.matched_slug.is_empty()
                    && let Some(manifest) = builtin_german_bank_drivers().into_iter().find(|d| d.slug == det.matched_slug)
                {
                    db.install_bank_driver(cid, &manifest, "bundled", "", b"", true)?;
                    detected_bank = Some(manifest.name);
                }
            }
            let mut active_ai = None;
            if let Some(choice) = planned_ai {
                match choice {
                    Ok(existing) => {
                        db.set_active_ai_default(cid, &existing.manifest.slug)?;
                        active_ai = Some(existing.manifest.name);
                    }
                    Err(svc) => {
                        statera_store::connectors_store::save_connector_secret_0600(&vault_dir, cid, &svc.slug, "")?;
                        db.upsert_service_connector(cid, &svc, "bundled", "", "{}", false, true, true)?;
                        active_ai = Some(svc.name);
                    }
                }
            }
            Ok((comp, applied_profile, detected_bank, active_ai))
        })
    });
    match res {
        Ok((comp, profile, bank, ai)) => {
            st.emit_for(
                cid,
                "security",
                &format!("Owner Setup Wizard applied for '{}'", comp.name),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "company": comp,
                    "applied_profile": profile,
                    "auto_installed_bank": bank,
                    "activated_ai": ai,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

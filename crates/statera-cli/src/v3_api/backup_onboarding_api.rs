//! Turnkey Self-Host Backups & Guided In-Browser Owner Setup Wizard:
//! - 1-click hot consistent `SQLite` backup download (`GET /api/v3/backup/download`) — Owner-only,
//!   **PQ-sealed (`ML-KEM-1024 + X25519 + AES-256-GCM`)** by default (or explicit `?format=raw`),
//!   detached-signed with `ML-DSA-65` (`SigDomain::Backup`) + `SHA3-256` digest header.
//! - Guided in-browser Owner Setup Wizard (`POST /api/v3/onboarding/apply`).

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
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
/// `0700` private dir with CSPRNG filename, **PQ-sealed (`ML-KEM-1024 + X25519 + AES-256-GCM`)**
/// by default (or explicit `?format=raw`), and detached-signed with `ML-DSA-65` (`SigDomain::Backup`).
pub async fn api_v3_backup_download(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<BackupDownloadQuery>,
) -> Response {
    if let Err(resp) = require_full_instance_owner(&st, &session) {
        return resp;
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let Ok(nonce) = random_token_hex(12) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "CSPRNG nonce generation failed");
    };
    let vault_dir = vault_dir_for_db(&st.db_path);
    let tmp_dir = vault_dir.join("tmp-backups");
    if let Err(e) = std::fs::create_dir_all(&tmp_dir) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("tmp-backups dir failed: {e}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if let Err(e) = std::fs::set_permissions(&tmp_dir, std::fs::Permissions::from_mode(0o700)) {
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("tmp-backups chmod 0700 failed: {e}"));
        }
    }
    let tmp_path = tmp_dir.join(format!("statera-snap-{stamp}-{nonce}.sqlite"));
    let snap_res = st.pool.write(|db| {
        let ver = db.verify_all()?;
        if !ver.ok {
            return Err(statera_store::db::StoreError::Integrity(format!(
                "refusing to sign backup while ledger/audit verify_all failed ({} issues)",
                ver.issues.len()
            )));
        }
        db.snapshot_consistent(&tmp_path)?;
        let kp = db.active_audit_keypair()?;
        Ok((ver.ok, ver.audit_entries_verified, kp))
    });
    let (verify_ok, audit_links, audit_kp) = match snap_res {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            return store_err_response(&e);
        }
    };
    let raw_bytes = match std::fs::read(&tmp_path) {
        Ok(b) => {
            let _ = std::fs::remove_file(&tmp_path);
            b
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("read snapshot: {e}"));
        }
    };

    let want_raw = q.format.eq_ignore_ascii_case("raw") || q.format.eq_ignore_ascii_case("sqlite");
    let (body_bytes, content_type, ext, cipher_label) = if want_raw {
        (
            raw_bytes,
            "application/x-sqlite3",
            "sqlite",
            "plaintext_explicit_owner",
        )
    } else {
        let key_path = vault_dir.join("vault_unseal.pqkey");
        let Ok(seal_kp) = load_or_create_pq_seal_keypair_0600(&key_path) else {
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, "PQ backup key init failed");
        };
        let Ok(sealed) = seal_bytes_pq(&seal_kp.public_key(), "statera-backup-v1", &raw_bytes)
        else {
            return json_err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "ML-KEM-1024 backup sealing failed",
            );
        };
        (
            sealed,
            "application/octet-stream",
            "statera.pqenc",
            "ml_kem_1024_x25519_aes256gcm",
        )
    };

    let sha3_hex = sha3_256_hex(&body_bytes);
    let Ok(pq_sig) = sign_detached_in(SigDomain::Backup, &audit_kp, &body_bytes) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "ML-DSA-65 backup signing failed");
    };
    let key_fp = sha3_256_hex(audit_kp.public_key_hex.as_bytes());

    let fname = format!("attachment; filename=\"statera-backup-{stamp}.{ext}\"");
    let mut resp = Response::new(axum::body::Body::from(body_bytes));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if let Ok(v) = HeaderValue::from_str(&fname) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = HeaderValue::from_str(&sha3_hex) {
        h.insert("x-statera-sha3-256", v);
    }
    if let Ok(v) = HeaderValue::from_str(&audit_links.to_string()) {
        h.insert("x-statera-audit-links", v);
    }
    h.insert(
        "x-statera-verify-ok",
        HeaderValue::from_static(if verify_ok { "true" } else { "false" }),
    );
    h.insert(
        "x-statera-backup-cipher",
        HeaderValue::from_static(cipher_label),
    );
    if let Ok(v) = HeaderValue::from_str(&pq_sig) {
        h.insert("x-statera-ml-dsa-65-signature", v);
    }
    if let Ok(v) = HeaderValue::from_str(&key_fp) {
        h.insert("x-statera-ml-dsa-65-key-fp", v);
    }
    resp
}

/// Export the host's `ML-KEM-1024 + X25519` recovery key (`vault_unseal.pqkey`) for offline disaster recovery.
/// Store in a hardware password manager / offline USB — required to decrypt `.statera.pqenc` backups if this host disk fails.
pub async fn api_v3_backup_pq_key_download(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> Response {
    if let Err(resp) = require_full_instance_owner(&st, &session) {
        return resp;
    }
    let key_path = vault_dir_for_db(&st.db_path).join("vault_unseal.pqkey");
    if let Err(e) = load_or_create_pq_seal_keypair_0600(&key_path) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("PQ recovery key init failed: {e}"));
    }
    let Ok(bytes) = std::fs::read(&key_path).map(statera_pqc::Zeroizing::new) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "PQ recovery key unreadable");
    };
    let sha3 = sha3_256_hex(&bytes);
    let mut resp = Response::new(axum::body::Body::from(bytes.to_vec()));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"statera-vault-unseal.pqkey\""),
    );
    if let Ok(v) = HeaderValue::from_str(&sha3) {
        h.insert("x-statera-sha3-256", v);
    }
    resp
}

#[derive(Debug, Deserialize)]
pub struct OnboardingApplyBody {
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
    let res = st.pool.write(|db| {
        let comp = db.update_company_profile(
            cid,
            &b.company_name,
            if b.legal_form.trim().is_empty() {
                "GmbH"
            } else {
                &b.legal_form
            },
            &b.vat_id,
            &b.iban,
            &b.city,
        )?;
        let mut applied_profile = None;
        if !b.profile_slug.trim().is_empty() {
            db.apply_vertical_profile(cid, b.profile_slug.trim())?;
            applied_profile = Some(b.profile_slug.trim().to_owned());
        }
        let mut detected_bank = None;
        let clean_iban = b.iban.trim();
        if !clean_iban.is_empty() {
            let det = detect_german_bank_from_iban(clean_iban);
            if det.iban_valid_checksum
                && !det.matched_slug.is_empty()
                && let Some(manifest) = builtin_german_bank_drivers()
                    .into_iter()
                    .find(|d| d.slug == det.matched_slug)
            {
                db.install_bank_driver(cid, &manifest, "bundled", "", b"", true)?;
                detected_bank = Some(manifest.name);
            }
        }
        let mut active_ai = None;
        if !b.ai_provider_slug.trim().is_empty()
            && let Some(svc) = builtin_service_connectors()
                .into_iter()
                .find(|s| s.slug == b.ai_provider_slug.trim())
        {
            db.upsert_service_connector(
                cid, &svc, "bundled", "", "{}", false, true, true,
            )?;
            active_ai = Some(svc.name);
        }
        Ok((comp, applied_profile, detected_bank, active_ai))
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

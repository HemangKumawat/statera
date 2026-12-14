//! German Bank Mini-Module Store, Live IBAN Auto-Detection, & Verified GitHub Auto-Download API.
//!
//! When a user selects a German bank (or pastes an IBAN), Statera resolves the bank's
//! declarative `bank.toml` mini-module:
//! 1. Optionally downloads `https://raw.githubusercontent.com/<repo>/<branch>/cartridges/banks/<slug>/bank.toml`
//!    over TLS, verifies optional `ML-DSA-65` `.sig` against `release-pubkey.ml-dsa-65.hex`, and enforces
//!    HTTPS-only, non-private bank endpoints (`validate_bank_driver_manifest`).
//! 2. Falls back cleanly to the signed bundled German bank catalog when offline or before a custom
//!    GitHub registry is published.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::bank_drivers::{
    BankDriverManifest, builtin_german_bank_drivers, detect_german_bank_from_iban,
    validate_bank_driver_manifest,
};
use statera_core::banking::Action;
use statera_pqc::verify_pinned_release;

use crate::egress::build_pqc_http_client;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

const DEFAULT_GITHUB_REPO: &str = "HemangKumawat/statera";

fn valid_github_repo(repo: &str) -> bool {
    let parts: Vec<&str> = repo.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 80
                && *p != "."
                && *p != ".."
                && !p.contains("..")
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        })
}

fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 64
        && !branch.starts_with('/')
        && !branch.ends_with('/')
        && !branch.contains("..")
        && !branch.contains("//")
        && branch
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '/')
}

fn valid_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Attempt to auto-download a bank mini-module TOML (+ `ML-DSA-65` `.sig` verified strictly
/// against the compiled-in pinned release key) from GitHub over TLS 1.3 `X25519MLKEM768`.
async fn fetch_bank_driver_from_github(
    repo: &str,
    branch: &str,
    slug: &str,
) -> Result<(BankDriverManifest, String, Vec<u8>, bool), String> {
    if !valid_github_repo(repo) || !valid_branch(branch) || !valid_slug(slug) {
        return Err("Invalid GitHub repository, branch, or bank driver slug".to_owned());
    }
    let url = format!(
        "https://raw.githubusercontent.com/{repo}/{branch}/cartridges/banks/{slug}/bank.toml"
    );
    let client = build_pqc_http_client(Duration::from_secs(6), true)?;
    let resp = client
        .get(&url)
        .header("User-Agent", "Statera-Bank-Registry/0.4")
        .send()
        .await
        .map_err(|e| format!("github fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {} for {url}", resp.status()));
    }
    let raw = resp
        .bytes()
        .await
        .map_err(|e| format!("read body: {e}"))?
        .to_vec();
    let text = String::from_utf8(raw.clone()).map_err(|e| format!("utf8: {e}"))?;
    let manifest: BankDriverManifest =
        toml::from_str(&text).map_err(|e| format!("invalid bank.toml: {e}"))?;
    validate_bank_driver_manifest(&manifest)?;
    if manifest.slug != slug {
        return Err(format!(
            "manifest slug '{}' does not match requested slug '{slug}'",
            manifest.slug
        ));
    }

    // Verify optional ML-DSA-65 signature strictly against the compiled-in pinned release key
    // (NEVER fetch a verifying public key from the same untrusted remote repo).
    let sig_url = format!("{url}.sig");
    let mut sig_verified = false;
    if let Ok(sr) = client.get(&sig_url).send().await
        && sr.status().is_success()
        && let Ok(sig_hex) = sr.text().await
    {
        if verify_pinned_release(&raw, sig_hex.trim()).unwrap_or(false) {
            sig_verified = true;
        } else {
            return Err(
                "ML-DSA-65 pinned release signature verification FAILED for downloaded bank.toml"
                    .to_owned(),
            );
        }
    }
    Ok((manifest, url, raw, sig_verified))
}

async fn resolve_bank_driver(
    slug: &str,
    prefer_github: bool,
    github_repo: Option<&str>,
    branch: Option<&str>,
) -> Result<(BankDriverManifest, String, String, Vec<u8>, bool, Option<String>), String> {
    let clean_slug = slug.trim().to_ascii_lowercase();
    let repo = github_repo
        .filter(|s| !s.trim().is_empty())
        .map(str::trim)
        .or(option_env!("STATERA_BANK_GITHUB_REPO"))
        .unwrap_or(DEFAULT_GITHUB_REPO);
    let br = branch.filter(|s| !s.trim().is_empty()).unwrap_or("main");

    let mut github_note: Option<String> = None;
    if prefer_github {
        match fetch_bank_driver_from_github(repo, br, &clean_slug).await {
            Ok((m, url, raw, sig_ok)) => {
                return Ok((m, "github".to_owned(), url, raw, sig_ok, None));
            }
            Err(err) => {
                if err.contains("signature verification FAILED") {
                    return Err(err);
                }
                github_note = Some(err);
            }
        }
    }
    if let Some(m) = builtin_german_bank_drivers()
        .into_iter()
        .find(|d| d.slug == clean_slug)
    {
        let source_kind = if github_note.is_some() {
            "bundled_fallback"
        } else {
            "bundled"
        };
        let url = format!(
            "https://raw.githubusercontent.com/{repo}/{br}/cartridges/banks/{clean_slug}/bank.toml"
        );
        return Ok((m, source_kind.to_owned(), url, Vec::new(), true, github_note));
    }
    Err(github_note.unwrap_or_else(|| format!("Unknown bank driver '{clean_slug}'")))
}

pub async fn api_v3_list_bank_drivers(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Bank drivers and connected rail configs require Owner or Manager role");
    }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company banking drivers and rails") {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.read(|db| {
        let drivers = db.list_bank_drivers_status(cid)?;
        let rails = db.list_bank_rail_configs(cid)?;
        Ok((drivers, rails))
    }) {
        Ok((drivers, rails)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "default_github_repo": DEFAULT_GITHUB_REPO,
                "drivers": drivers,
                "connected_accounts": rails,
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct DetectIbanQuery {
    pub iban: String,
}

pub async fn api_v3_detect_iban(
    AuthCtx(session): AuthCtx,
    Query(q): Query<DetectIbanQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let m = detect_german_bank_from_iban(&q.iban);
    (StatusCode::OK, Json(json!({ "ok": true, "match": m }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct InstallBankDriverBody {
    pub slug: String,
    #[serde(default)]
    pub prefer_github: bool,
    #[serde(default)]
    pub github_repo: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub allow_unsigned: bool,
}

pub async fn api_v3_install_bank_driver(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<InstallBankDriverBody>,
) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may install bank driver manifests");
    }
    let cid = session.active_company_id;
    let resolved = resolve_bank_driver(
        &b.slug,
        b.prefer_github,
        b.github_repo.as_deref(),
        b.branch.as_deref(),
    )
    .await;
    let (manifest, source_kind, source_url, raw, sig_ok, github_note) = match resolved {
        Ok(r) => r,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    if source_kind == "github" && !sig_ok {
        return json_err(
            StatusCode::FORBIDDEN,
            "Refused unsigned remote GitHub bank driver manifest (valid pinned ML-DSA-65 .sig required)",
        );
    }
    match st.pool.write(|db| {
        db.install_bank_driver(cid, &manifest, &source_kind, &source_url, &raw, sig_ok)
    }) {
        Ok(row) => {
            st.emit_for(
                cid,
                "accounting",
                &format!("Installed bank mini-module '{}' ({source_kind})", row.manifest.slug),
            );
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "driver": row, "github_note": github_note })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_remove_bank_driver(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may install bank driver manifests");
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.remove_bank_driver(cid, &slug)) {
        Ok(()) => {
            st.emit_for(cid, "accounting", &format!("Removed bank mini-module '{slug}'"));
            (StatusCode::OK, Json(json!({ "ok": true, "removed": slug }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ConnectBankBody {
    pub iban: String,
    #[serde(default)]
    pub account_label: String,
    #[serde(default)]
    pub driver_slug: Option<String>,
    #[serde(default)]
    pub rail_kind: Option<String>,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub customer_id: String,
    #[serde(default)]
    pub prefer_github: bool,
    #[serde(default)]
    pub github_repo: Option<String>,
    #[serde(default)]
    pub allow_unsigned: bool,
}

/// One-click German bank onboarding: detects bank from IBAN, auto-downloads/installs its
/// bank mini-module if needed, and configures the live `FinTS`/EBICS/PSD2 rail!
pub async fn api_v3_connect_bank_account(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ConnectBankBody>,
) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may install bank driver manifests");
    }
    if let Some(ep) = b.endpoint.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && let Err(msg) = crate::egress::validate_egress_url(ep, crate::egress::EgressPolicy::ConnectorOrLocal)
    {
        return json_err(StatusCode::BAD_REQUEST, format!("Invalid bank rail endpoint: {msg}"));
    }
    let cid = session.active_company_id;
    let detected = detect_german_bank_from_iban(&b.iban);
    let target_slug = b
        .driver_slug
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&detected.matched_slug)
        .to_owned();

    let resolved = resolve_bank_driver(
        &target_slug,
        b.prefer_github,
        b.github_repo.as_deref(),
        None,
    )
    .await;
    let (manifest, source_kind, source_url, raw, sig_ok, github_note) = match resolved {
        Ok(r) => r,
        Err(msg) => return json_err(StatusCode::BAD_REQUEST, msg),
    };
    if source_kind == "github" && !sig_ok {
        return json_err(
            StatusCode::FORBIDDEN,
            "Refused unsigned remote GitHub bank.toml manifest (valid pinned ML-DSA-65 .sig required)",
        );
    }

    match st.pool.write(|db| {
        let driver_row =
            db.install_bank_driver(cid, &manifest, &source_kind, &source_url, &raw, sig_ok)?;
        let rail = db.connect_bank_account_with_driver(
            cid,
            &manifest,
            &b.account_label,
            &b.iban,
            b.rail_kind.as_deref(),
            b.endpoint.as_deref(),
            &b.user_id,
            &b.customer_id,
        )?;
        Ok((driver_row, rail))
    }) {
        Ok((driver, account)) => {
            st.emit_for(cid, 
                "accounting",
                &format!("Connected bank '{}' ({})", account.account_label, account.iban),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "detected": detected,
                    "driver": driver,
                    "account": account,
                    "github_note": github_note,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

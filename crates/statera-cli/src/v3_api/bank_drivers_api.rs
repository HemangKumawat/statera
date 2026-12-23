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

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

fn default_github_repo() -> String {
    option_env!("STATERA_BANK_GITHUB_REPO")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(statera_core::ota_update::default_github_repo_slug, ToOwned::to_owned)
}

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
    const MAX_REMOTE_BANK_TOML_BYTES: usize = 256 * 1024;
    const MAX_REMOTE_SIG_BYTES: usize = 32 * 1024;
    if !valid_github_repo(repo) || !valid_branch(branch) || !valid_slug(slug) {
        return Err("Invalid GitHub repository, branch, or bank driver slug".to_owned());
    }
    let url = format!(
        "https://raw.githubusercontent.com/{repo}/{branch}/cartridges/banks/{slug}/bank.toml"
    );
    let (client, parsed) = crate::egress::pqc_client_for_url(
        &url,
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(6),
    )
    .await?;
    let ua = format!("Statera-Bank-Registry/{}", statera_core::ota_update::compiled_release_version());
    let resp = client
        .get(parsed)
        .header("User-Agent", &ua)
        .send()
        .await
        .map_err(|e| format!("github fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {} for {url}", resp.status()));
    }
    let raw = crate::egress::read_response_capped(resp, MAX_REMOTE_BANK_TOML_BYTES, "bank.toml").await?;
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
    {
        let sig_bytes = crate::egress::read_response_capped(sr, MAX_REMOTE_SIG_BYTES, "bank.toml.sig")
            .await
            .map_err(|e| format!("Release signature verification failed: {e}"))?;
        let sig_hex = String::from_utf8(sig_bytes)
            .map_err(|_| "Release signature verification failed: unreadable signature file".to_owned())?;
        if verify_pinned_release(&raw, sig_hex.trim()).unwrap_or(false) {
            sig_verified = true;
        } else {
            return Err(
                "Pinned release signature verification failed for downloaded bank driver"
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
    let def_repo = default_github_repo();
    let repo = github_repo
        .filter(|s| !s.trim().is_empty())
        .map_or(def_repo.as_str(), str::trim);
    let br = branch.filter(|s| !s.trim().is_empty()).unwrap_or("main");

    let mut github_note: Option<String> = None;
    if prefer_github {
        match fetch_bank_driver_from_github(repo, br, &clean_slug).await {
            Ok((m, url, raw, sig_ok)) => {
                return Ok((m, "github".to_owned(), url, raw, sig_ok, None));
            }
            Err(err) => {
                if err.to_ascii_lowercase().contains("signature") {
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
        let source_kind = if github_note.is_some() { "bundled_fallback" } else { "bundled" };
        let safe_repo = if valid_github_repo(repo) { repo } else { &def_repo };
        let safe_br = if valid_branch(br) { br } else { "main" };
        let url = format!("https://raw.githubusercontent.com/{safe_repo}/{safe_br}/cartridges/banks/{clean_slug}/bank.toml");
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
                "default_github_repo": default_github_repo(),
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
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<DetectIbanQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let mut m = detect_german_bank_from_iban(&q.iban);
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd
        && matches!(m.recommended_rail.as_str(), "fints_3_hbci" | "ebics_3")
    {
        "aqbanking_bridge".clone_into(&mut m.recommended_rail);
    }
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
        Err(msg) => {
            let st_code = if msg.contains("signature") {
                StatusCode::FORBIDDEN
            } else if msg.to_ascii_lowercase().contains("not found") || msg.contains("HTTP 404") || msg.contains("Unknown bank driver") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            return json_err(st_code, msg);
        }
    };
    for (lbl, u, pol) in [
        ("fints_url", manifest.fints_url.trim(), if manifest.primary_rail == "aqbanking_bridge" { crate::egress::EgressPolicy::LoopbackOnly } else { crate::egress::EgressPolicy::PublicHttps }),
        ("ebics_url", manifest.ebics_url.trim(), crate::egress::EgressPolicy::PublicHttps),
    ] {
        if !u.is_empty() && let Err(msg) = crate::egress::validate_egress_url(u, pol) {
            return json_err(StatusCode::BAD_REQUEST, format!("Invalid bank driver {lbl}: {msg}"));
        }
    }
    if source_kind == "github"
        && !sig_ok
        && (st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd || !b.allow_unsigned)
    {
        return json_err(
            StatusCode::FORBIDDEN,
            "Refused unsigned remote GitHub bank driver manifest (valid pinned signature .sig required; or allow_unsigned=true in dev_sandbox)",
        );
    }
    let effective_source = if source_kind == "github" && !sig_ok { "github_community_unsigned" } else { &source_kind };
    match st.pool.write(|db| {
        db.install_bank_driver(cid, &manifest, effective_source, &source_url, &raw, sig_ok)
    }) {
        Ok(row) => {
            st.emit_for(
                cid,
                "accounting",
                &format!("Installed bank mini-module '{}' ({effective_source})", row.manifest.slug),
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
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may remove bank driver manifests");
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
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may configure bank account connections");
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
        Err(msg) => {
            let st_code = if msg.to_ascii_lowercase().contains("signature") {
                StatusCode::FORBIDDEN
            } else if msg.to_ascii_lowercase().contains("not found") || msg.contains("HTTP 404") || msg.contains("Unknown bank driver") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            return json_err(st_code, msg);
        }
    };
    let is_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    let default_rail = if is_prod && matches!(manifest.primary_rail.trim(), "fints_3_hbci" | "ebics_3") {
        "aqbanking_bridge"
    } else {
        manifest.primary_rail.trim()
    };
    let eff_rail = b.rail_kind.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(default_rail).to_ascii_lowercase();
    if is_prod && matches!(eff_rail.as_str(), "fints_3_hbci" | "ebics_3") {
        return json_err(
            StatusCode::BAD_REQUEST,
            format!("Direct '{eff_rail}' sync is disabled in de_prod; select 'aqbanking_bridge' (local AqBanking/Hibiscus companion), 'psd2_open_banking', or CAMT.053/MT940 import"),
        );
    }
    let eff_ep = b
        .endpoint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| match eff_rail.as_str() {
            "ebics_3" => (!manifest.ebics_url.trim().is_empty()).then_some(manifest.ebics_url.trim()),
            "fints_3_hbci" => (!manifest.fints_url.trim().is_empty()).then_some(manifest.fints_url.trim()),
            _ => None,
        });
    if let Some(ep) = eff_ep {
        let policy = if eff_rail == "aqbanking_bridge" {
            crate::egress::EgressPolicy::LoopbackOnly
        } else {
            crate::egress::EgressPolicy::PublicHttps
        };
        if let Err(msg) = crate::egress::validate_egress_url(ep, policy) {
            return json_err(StatusCode::BAD_REQUEST, format!("Invalid bank rail endpoint for {eff_rail}: {msg}"));
        }
    }
    if source_kind == "github"
        && !sig_ok
        && (st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd || !b.allow_unsigned)
    {
        return json_err(
            StatusCode::FORBIDDEN,
            "Refused unsigned remote GitHub bank.toml manifest (valid pinned release .sig required; or allow_unsigned=true in dev_sandbox)",
        );
    }
    let effective_source = if source_kind == "github" && !sig_ok { "github_community_unsigned" } else { &source_kind };

    match st.pool.write(|db| {
        db.run_atomic_tx("connect_bank_account", |db| {
            let driver_row =
                db.install_bank_driver(cid, &manifest, effective_source, &source_url, &raw, sig_ok)?;
            let rail = db.connect_bank_account_with_driver(
                cid,
                &manifest,
                &b.account_label,
                &b.iban,
                Some(eff_rail.as_str()),
                eff_ep,
                &b.user_id,
                &b.customer_id,
            )?;
            Ok((driver_row, rail))
        })
    }) {
        Ok((driver, account)) => {
            st.emit_for(
                cid,
                "accounting",
                "Saved bank rail config — import CAMT.053/MT940 or connect AqBanking bridge to sync",
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "live_bank_contacted": false,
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

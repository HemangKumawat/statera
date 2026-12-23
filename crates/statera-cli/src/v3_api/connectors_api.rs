//! Swappable Service & BYO-AI Connector Store (`GitHub`-syncable), Draft-Only BYO-AI Runner
//! (runs on user's own `claude`/`gemini`/`codex` CLI login, local `Ollama`, or BYO API key),
//! plus **`statera doctor`** & **Agent Reference Notes** HTTP endpoints.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::service_connectors::{
    ServiceConnectorManifest, builtin_service_connectors, validate_service_manifest,
};
use statera_pqc::{SecretString, verify_pinned_release};
use statera_store::connectors_store::save_connector_secret_0600;
use crate::v2_api::vault_dir_for_db;
use crate::v3_api::ai_runner::{probe_service_connector, run_byo_ai_draft};
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

fn default_github_repo() -> String {
    statera_core::ota_update::default_github_repo_slug()
}

fn valid_repo(repo: &str) -> bool {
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

fn valid_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn fetch_service_from_github(
    repo: &str,
    slug: &str,
) -> Result<(ServiceConnectorManifest, String, bool), String> {
    if !valid_repo(repo) || !valid_slug(slug) {
        return Err("Invalid GitHub repository or service connector slug".to_owned());
    }
    let url = format!(
        "https://raw.githubusercontent.com/{repo}/main/cartridges/services/{slug}/service.toml"
    );
    let (client, parsed) = crate::egress::pqc_client_for_url(&url, crate::egress::EgressPolicy::PublicHttps, Duration::from_secs(6)).await?;
    let ua = format!("Statera-Service-Registry/{}", statera_core::ota_update::compiled_release_version());
    let resp = client.get(parsed).header("User-Agent", &ua).send().await.map_err(|e| format!("github fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {} for {url}", resp.status()));
    }
    let raw = crate::egress::read_response_capped(resp, 256 * 1024, "service.toml").await?;
    let text = String::from_utf8(raw.clone()).map_err(|e| format!("utf8: {e}"))?;
    let manifest: ServiceConnectorManifest =
        toml::from_str(&text).map_err(|e| format!("invalid service.toml: {e}"))?;
    validate_service_manifest(&manifest)?;
    if manifest.slug != slug {
        return Err(format!(
            "manifest slug '{}' does not match requested slug '{slug}'",
            manifest.slug
        ));
    }

    let mut sig_verified = false;
    let sig_url = format!("{url}.sig");
    if let Ok(sr) = client.get(&sig_url).send().await
        && sr.status().is_success()
    {
        let sig_bytes = crate::egress::read_response_capped(sr, 32 * 1024, "service.toml.sig")
            .await
            .map_err(|e| format!("Release signature check failed: {e}"))?;
        let sig_hex = String::from_utf8(sig_bytes)
            .map_err(|_| "Release signature check failed: unreadable signature file".to_owned())?;
        if verify_pinned_release(&raw, sig_hex.trim()).unwrap_or(false) {
            sig_verified = true;
        } else {
            return Err("Pinned release signature check failed on downloaded service connector".to_owned());
        }
    }
    Ok((manifest, url, sig_verified))
}

pub async fn api_v3_list_services(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company service connectors") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_service_connectors_status(cid)) {
        Ok(services) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "default_github_repo": default_github_repo(), "services": services })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct InstallServiceBody {
    pub slug: String,
    #[serde(default)]
    pub prefer_github: bool,
    #[serde(default)]
    pub github_repo: Option<String>,
    #[serde(default = "default_obj")]
    pub config_public_json: String,
    #[serde(default)]
    pub secret_value: Option<SecretString>,
    #[serde(default)]
    pub set_as_ai_default: bool,
    #[serde(default)]
    pub allow_unsigned: bool,
}
fn default_obj() -> String { "{}".to_owned() }

pub async fn api_v3_install_service(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<InstallServiceBody>,
) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Installing or updating service connectors requires unscoped Owner role");
    }
    let cid = session.active_company_id;
    let slug = b.slug.trim().to_ascii_lowercase();
    let def_repo = default_github_repo();
    let repo = b.github_repo.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or(&def_repo);
    let safe_repo = if valid_repo(repo) { repo } else { &def_repo };

    let mut github_note: Option<String> = None;
    let (mut manifest, source_kind, source_url, sig_ok) = if b.prefer_github {
        match fetch_service_from_github(repo, &slug).await {
            Ok((m, url, sv)) => {
                if !sv && (st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd || !b.allow_unsigned) {
                    return json_err(
                        StatusCode::FORBIDDEN,
                        "Refused unsigned remote GitHub service manifest (pinned signature .sig required; or pass allow_unsigned=true in dev_sandbox)",
                    );
                }
                (m, if sv { "github".to_owned() } else { "github_community_unsigned".to_owned() }, url, sv)
            }
            Err(err) => {
                if err.to_ascii_lowercase().contains("signature") {
                    return json_err(StatusCode::FORBIDDEN, err);
                }
                let is_404 = err.to_ascii_lowercase().contains("not found") || err.contains("HTTP 404");
                github_note = Some(err);
                let Some(local) = builtin_service_connectors().into_iter().find(|s| s.slug == slug) else {
                    return json_err(if is_404 { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST }, github_note.unwrap_or_default());
                };
                (local, "bundled_fallback".to_owned(), format!("https://raw.githubusercontent.com/{safe_repo}/main/cartridges/services/{slug}/service.toml"), true)
            }
        }
    } else if let Some(local) = builtin_service_connectors().into_iter().find(|s| s.slug == slug) {
        (local, "bundled".to_owned(), format!("https://raw.githubusercontent.com/{safe_repo}/main/cartridges/services/{slug}/service.toml"), true)
    } else {
        return json_err(StatusCode::NOT_FOUND, format!("unknown service connector '{slug}'"));
    };

    let url_policy = if manifest.category == "ai_local" {
        crate::egress::EgressPolicy::LoopbackOnly
    } else if manifest.slug == "openwa-whatsapp" {
        crate::egress::EgressPolicy::ConnectorOrLocal
    } else { crate::egress::EgressPolicy::PublicHttps };
    if !manifest.endpoint_url.trim().is_empty() && let Err(msg) = crate::egress::validate_egress_url(manifest.endpoint_url.trim(), url_policy) {
        return json_err(StatusCode::BAD_REQUEST, format!("Invalid service endpoint_url: {msg}"));
    }
    let allow_local_host = matches!(url_policy, crate::egress::EgressPolicy::ConnectorOrLocal);
    if !b.config_public_json.trim().is_empty() {
        let cfg_v = match serde_json::from_str::<serde_json::Value>(&b.config_public_json) {
            Ok(v) => v,
            Err(e) => return json_err(StatusCode::BAD_REQUEST, format!("Invalid service config_public_json: {e}")),
        };
        if statera_store::vault_pq::config_json_has_nonempty_secret_key(&cfg_v) {
            return json_err(StatusCode::BAD_REQUEST, "Store connector secrets in secret_value (encrypted vault), not inside config_public_json");
        }
        let canonical_cloud_ai = matches!(manifest.slug.as_str(), "ai-anthropic-api" | "ai-gemini-api");
        let custom_ai_ep = matches!(manifest.slug.as_str(), "ai-openai-compat" | "ai-ollama-local" | "openwa-whatsapp");
        let is_ai_conn = manifest.category.starts_with("ai_");
        let mut custom_ep_override: Option<String> = None;
        for k in ["endpoint_url", "base_url", "url", "target", "caldav_url"] {
            if let Some(u) = cfg_v.get(k).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                let is_model_id = k == "target" && is_ai_conn && !u.contains("://") && !u.starts_with("//");
                if is_model_id { continue; }
                if canonical_cloud_ai && !u.eq_ignore_ascii_case(manifest.endpoint_url.trim()) {
                    return json_err(StatusCode::BAD_REQUEST, format!("Overriding '{k}' is forbidden for canonical cloud AI provider '{}'", manifest.slug));
                }
                if let Err(msg) = crate::egress::validate_egress_url(u, url_policy) {
                    return json_err(StatusCode::BAD_REQUEST, format!("Invalid service config '{k}': {msg}"));
                }
                let u_lc = u.to_ascii_lowercase();
                if custom_ai_ep && matches!(k, "endpoint_url" | "base_url" | "url" | "target") && (u_lc.starts_with("https://") || u_lc.starts_with("http://")) && custom_ep_override.is_none() {
                    custom_ep_override = Some(u.to_owned());
                }
            }
        }
        if let Some(ep) = custom_ep_override {
            manifest.endpoint_url = ep;
        }
        for k in ["smtp_host", "imap_host", "host"] {
            if let Some(h) = cfg_v.get(k).and_then(serde_json::Value::as_str).map(str::trim).filter(|s| !s.is_empty())
                && let Err(msg) = crate::egress::validate_mail_host(h, allow_local_host)
            { return json_err(StatusCode::BAD_REQUEST, format!("Invalid service config '{k}': {msg}")); }
        }
    }

    if let Err(e) = statera_core::service_connectors::validate_service_manifest(&manifest) {
        return json_err(StatusCode::BAD_REQUEST, e);
    }
    let vault_dir = vault_dir_for_db(&st.db_path);
    let secret_opt = b.secret_value.as_ref().filter(|s| !s.expose().trim().is_empty());
    if secret_opt.is_some_and(|sec| statera_store::vault_pq::is_redacted_sentinel(sec.expose())) {
        return json_err(StatusCode::BAD_REQUEST, "Refusing to store a redaction placeholder as secret_value; omit it to preserve the vaulted secret or provide a real value");
    }
    let is_ai_conn = manifest.category.starts_with("ai_");
    match st.pool.write(|db| {
        let prev = db.list_service_connectors_status(cid)?.into_iter().find(|s| s.installed && s.manifest.slug == manifest.slug);
        let extract_dests = |raw: &str| -> Vec<String> {
            let v = serde_json::from_str::<serde_json::Value>(raw).ok();
            ["target", "endpoint_url", "smtp_host", "imap_host", "base_url", "url", "caldav_url", "host"].iter().map(|k| {
                let s = v.as_ref().and_then(|o| o.get(*k)).and_then(serde_json::Value::as_str).map_or("", str::trim);
                if *k == "target" && is_ai_conn && !s.contains("://") && !s.starts_with("//") { String::new() } else { s.to_owned() }
            }).collect()
        };
        let new_dests = extract_dests(&b.config_public_json);
        let endpoint_or_cat_changed = prev.as_ref().is_some_and(|p| !p.manifest.endpoint_url.trim().eq_ignore_ascii_case(manifest.endpoint_url.trim()) || p.manifest.category != manifest.category || extract_dests(&p.config_public_json) != new_dests);
        let vault_has_prior = statera_store::connectors_store::try_read_connector_secret_0600(&vault_dir, cid, &manifest.slug)?.is_some_and(|s| !s.trim().is_empty());
        let (has_secret, wipe_prev_secret) = if let Some(sec) = secret_opt {
            save_connector_secret_0600(&vault_dir, cid, &manifest.slug, sec.expose())?; (true, false)
        } else if endpoint_or_cat_changed || (prev.is_none() && vault_has_prior) {
            save_connector_secret_0600(&vault_dir, cid, &manifest.slug, "")?; (false, true)
        } else {
            let kept = prev.as_ref().is_some_and(|p| p.has_secret) && vault_has_prior;
            (kept, !kept)
        };
        let mut row = db.upsert_service_connector(cid, &manifest, &source_kind, &source_url, &b.config_public_json, has_secret, b.set_as_ai_default, sig_ok)?;
        if wipe_prev_secret { db.clear_service_connector_secret_flag(cid, &manifest.slug)?; row.has_secret = false; }
        Ok(row)
    }) {
        Ok(row) => {
            st.emit_for(cid, "security", &format!("Configured service connector '{}'", row.manifest.slug));
            (StatusCode::OK, Json(json!({ "ok": true, "service": row, "github_note": github_note }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_remove_service(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(slug): AxumPath<String>) -> impl IntoResponse {
    if session.role != statera_core::banking::Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Removing service connectors requires unscoped Owner role");
    }
    let (cid, clean_slug, vault_dir) = (session.active_company_id, slug.trim().to_ascii_lowercase(), vault_dir_for_db(&st.db_path));
    match st.pool.write(|db| { db.remove_service_connector(cid, &clean_slug)?; save_connector_secret_0600(&vault_dir, cid, &clean_slug, "") }) {
        Ok(()) => { st.emit_for(cid, "security", &format!("Removed service connector '{clean_slug}'")); (StatusCode::OK, Json(json!({ "ok": true, "removed": clean_slug }))).into_response() }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_test_service(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager)
        || !session.allowed_venues.is_empty()
    {
        return json_err(StatusCode::FORBIDDEN, "Service connector probes require unscoped Owner or Manager role");
    }
    let cid = session.active_company_id;
    let clean_slug = slug.trim().to_ascii_lowercase();
    let found = st.pool.read(|db| {
        let svcs = db.list_service_connectors_status(cid)?;
        Ok(svcs.into_iter().find(|s| s.manifest.slug.eq_ignore_ascii_case(&clean_slug)))
    });
    let Ok(Some(svc)) = found else {
        return json_err(StatusCode::NOT_FOUND, format!("unknown service connector '{slug}'"));
    };
    let vault_dir = vault_dir_for_db(&st.db_path);
    let probe = probe_service_connector(&vault_dir, cid, &svc).await;
    (StatusCode::OK, Json(json!({ "ok": probe.ok, "probe": probe }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct AiAssistBody {
    pub task: String, // "inbox_reply" | "ops_brief" | "doc_summary"
    pub prompt: String,
    #[serde(default)]
    pub provider_slug: Option<String>,
}

/// Safe, draft-only BYO-AI runner (bounded by `AgentGate`: never posts ledger moves or sends messages).
/// Uses the user's configured subscription CLI (`claude`, `gemini`, `codex`), local `Ollama`,
/// BYO API key (`0600` vault), or deterministic local FTS5 KB fallback.
pub async fn api_v3_ai_assist(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<AiAssistBody>,
) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "BYO-AI assist requires Owner or Manager role");
    }
    if let Err(resp) = deny_venue_scoped(&session, "company BYO-AI assist") { return resp; }
    let cid = session.active_company_id;
    let ctx_data = st.pool.read(|db| {
        let svcs = db.list_service_connectors_status(cid)?;
        let ops_on = db.is_module_enabled(cid, "hospitality-pos")? || db.is_module_enabled(cid, "team-hr-de")?;
        let pulse = if ops_on { db.compute_ops_live_pulse(cid)? } else { statera_store::ops_pulse::OpsLivePulse::default() };
        let kb = if db.is_module_enabled(cid, "growth-automation")? { db.search_ai_kb(cid, &b.prompt, 3)? } else { Vec::new() };
        let rules = db.match_active_learned_rules(cid, &b.prompt).unwrap_or_default();
        let profile = db.list_company_modules(cid).ok().and_then(|m| m.active_profile);
        Ok((svcs, pulse, kb, rules, profile))
    });
    let Ok((svcs, pulse, kb, rules, active_profile)) = ctx_data else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let active = if let Some(s) = b.provider_slug.as_deref() {
        let want_s = s.trim().to_ascii_lowercase();
        let Some(found) = svcs
            .iter()
            .find(|r| r.installed && r.manifest.slug.eq_ignore_ascii_case(&want_s) && r.manifest.category.starts_with("ai_"))
        else {
            return json_err(StatusCode::FORBIDDEN, format!("AI provider '{s}' is not installed for this workspace"));
        };
        Some(found)
    } else {
        svcs.iter()
            .find(|r| r.installed && r.is_active_default && r.manifest.category.starts_with("ai_"))
            .or_else(|| svcs.iter().find(|r| r.installed && r.manifest.category.starts_with("ai_")))
    };

    let mut kb_pairs: Vec<(String, String)> = rules
        .into_iter()
        .map(|r| (format!("Learned Rule ({})", r.rule_kind), format!("{} -> {}", r.match_pattern, r.target_value)))
        .collect();
    kb_pairs.extend(kb.into_iter().map(|h| (h.title, h.snippet)));
    let vault_dir = vault_dir_for_db(&st.db_path);
    let out = run_byo_ai_draft(&vault_dir, cid, active, active_profile.as_deref(), &b.task, &b.prompt, &pulse, &kb_pairs).await;
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "provider": out.provider,
            "mode": out.mode,
            "draft": out.draft,
            "fallback_note": out.fallback_note,
        })),
    )
        .into_response()
}

pub async fn api_v3_agent_doctor(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may access agent doctor diagnostics");
    }
    match st.pool.read(|db| db.run_statera_doctor(session.active_company_id)) {
        Ok(report) => (StatusCode::OK, Json(json!({ "ok": true, "doctor": report }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_agent_notes(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may view company agent notes");
    }
    match st.pool.read(|db| db.list_agent_notes(session.active_company_id)) {
        Ok(notes) => (StatusCode::OK, Json(json!({ "ok": true, "notes": notes }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateAgentNoteBody {
    #[serde(default = "default_fix")]
    pub kind: String,
    #[serde(default = "default_gen")]
    pub area: String,
    pub title: String,
    #[serde(default)]
    pub body_md: String,
    #[serde(default = "default_norm")]
    pub severity: String,
}
fn default_fix() -> String { "fix".to_owned() }
fn default_gen() -> String { "general".to_owned() }
fn default_norm() -> String { "normal".to_owned() }

pub async fn api_v3_create_agent_note(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CreateAgentNoteBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may create agent ops notes");
    }
    let cid = session.active_company_id;
    let author = session.user_email;
    match st.pool.write(|db| {
        db.create_agent_note(cid, &b.kind, &b.area, &b.title, &b.body_md, &b.severity, &author)
    }) {
        Ok(note) => (StatusCode::OK, Json(json!({ "ok": true, "note": note }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ResolveAgentNoteBody {
    #[serde(default)]
    pub resolved_commit: String,
}

pub async fn api_v3_resolve_agent_note(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>, Json(b): Json<ResolveAgentNoteBody>) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may resolve agent ops notes");
    }
    match st.pool.write(|db| db.resolve_agent_note(session.active_company_id, id, &b.resolved_commit)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "resolved_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_learned_rules(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner or Manager may read company learned accounting rules");
    }
    match st.pool.read(|db| db.list_learned_rules(session.active_company_id)) {
        Ok(rules) => (StatusCode::OK, Json(json!({ "ok": true, "rules": rules }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PromoteRuleBody {
    #[serde(default = "default_rule_kind")]
    pub rule_kind: String,
    pub match_pattern: String,
    pub target_value: String,
    #[serde(default)]
    pub niche_note: String,
    #[serde(default = "default_auto_band")]
    pub assurance_band: String,
}
fn default_rule_kind() -> String { "bank_vendor_account".to_owned() }
fn default_auto_band() -> String { "auto".to_owned() }

pub async fn api_v3_promote_learned_rule(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<PromoteRuleBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company learned accounting rules") { return resp; }
    let (cid, actor) = (session.active_company_id, session.user_email);
    match st.pool.write(|db| db.promote_learned_rule(cid, &b.rule_kind, &b.match_pattern, &b.target_value, &b.niche_note, &b.assurance_band, &actor)) {
        Ok(rule) => {
            st.emit_for(cid, "security", &format!("Promoted learned rule '{}' -> '{}'", rule.match_pattern, rule.target_value));
            (StatusCode::OK, Json(json!({ "ok": true, "rule": rule }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct QuarantineRuleBody { #[serde(default)] pub reason: String }

pub async fn api_v3_quarantine_learned_rule(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>, Json(b): Json<QuarantineRuleBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company learned accounting rules") { return resp; }
    match st.pool.write(|db| db.quarantine_learned_rule(session.active_company_id, id, &b.reason)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "quarantined_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_reference_notes(AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if !matches!(session.role, statera_core::banking::Role::Owner | statera_core::banking::Role::Manager | statera_core::banking::Role::Technician | statera_core::banking::Role::LabTechnician) {
        return json_err(StatusCode::FORBIDDEN, "Engineering reference notes require Owner, Manager, or Technician role");
    }
    let notes: Vec<serde_json::Value> = statera_core::agent_manifest::EMBEDDED_REFERENCE_NOTES.iter().map(|(file, title, markdown)| json!({ "file": file, "title": title, "markdown": markdown })).collect();
    (StatusCode::OK, Json(json!({ "ok": true, "notes": notes }))).into_response()
}

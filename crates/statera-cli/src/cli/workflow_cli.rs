//! Omarchy-Style Workflow CLI & TLS 1.3 GitHub Raw-URL Recipe Installer:
//! `statera workflow list | init | load-dir | export | install <url> | remove`

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Subcommand;
use serde_json::json;
use statera_core::cartridge_registry::{
    BUNDLED_REGISTRY_TOML, ParsedCartridgeManifest, parse_and_validate_cartridge_manifest,
    parse_registry_toml, search_registry,
};
use statera_core::delivery::validate_custom_delivery_endpoint;
use statera_core::omarchy_workflows::{
    OmarchyWorkflowSpec, WorkflowActionSpec, parse_omarchy_workflow_toml,
    render_omarchy_workflow_toml, validate_omarchy_workflow,
};
use statera_store::db::StateraDb;

use crate::cli::args::{CartridgesAction, MigrateAction, ModuleAction};

const MAX_REMOTE_WORKFLOW_BYTES: usize = 65_536;

#[derive(Debug, Subcommand)]
pub enum WorkflowAction {
    /// List installed Omarchy custom workflows for a company
    List {
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    /// Scaffold a fresh Omarchy-style `workflow.toml` recipe file on disk
    Init {
        slug: String,
        #[arg(long, default_value = "cartridges/workflows")]
        dir: PathBuf,
        #[arg(long, default_value = "schedule.daily")]
        trigger: String,
        #[arg(long, default_value = "omarchy-workflows")]
        module: String,
    },
    /// Load & validate all `*.toml` / `*.json` overlay recipes from a folder into SQLite
    LoadDir {
        dir: PathBuf,
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    /// Export an installed workflow as clean, git-committable Omarchy `.toml`
    Export {
        slug: String,
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    /// Fetch, validate & install a workflow `.toml` from a GitHub URL over TLS 1.3
    Install {
        url: String,
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    /// Cleanly remove an installed custom workflow (preserves core ledger history)
    Remove {
        slug: String,
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
}

/// Rewrite standard GitHub blob URLs to `raw.githubusercontent.com` and enforce strict
/// GitHub-only HTTPS host allowlist (zero SSRF).
pub fn normalize_workflow_source_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Workflow URL is required".to_owned());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || trimmed.contains(['?', '#', '%'])
        || trimmed.split('/').any(|s| s == "." || s == "..")
    {
        return Err("Remote recipe/cartridge URLs must not contain query strings, fragments, percent-escapes, or traversal segments".to_owned());
    }
    validate_custom_delivery_endpoint(trimmed)?;
    let after_scheme = &trimmed[8..];
    let (authority, path_rest) = after_scheme.split_once('/').map_or((after_scheme, ""), |(a, p)| (a, p));
    let host = authority.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host != "github.com" && host != "raw.githubusercontent.com" {
        return Err(format!(
            "Remote recipe/cartridge URLs must come from github.com or raw.githubusercontent.com (got '{host}')"
        ));
    }
    if host == "github.com" && !path_rest.is_empty() {
        let parts: Vec<&str> = path_rest.split('/').collect();
        if parts.len() >= 5 && parts[2] == "blob" {
            let owner = parts[0];
            let repo = parts[1];
            let branch_and_path = parts[3..].join("/");
            let raw = format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch_and_path}");
            validate_custom_delivery_endpoint(&raw)?;
            return Ok(raw);
        }
    }
    Ok(if path_rest.is_empty() { format!("https://{host}") } else { format!("https://{host}/{path_rest}") })
}

async fn read_capped_utf8(mut resp: reqwest::Response, label: &str) -> Result<String, String> {
    if let Some(cl) = resp.content_length()
        && u64::try_from(MAX_REMOTE_WORKFLOW_BYTES).is_ok_and(|max| cl > max)
    {
        return Err(format!("{label} exceeds maximum size ({cl} > {MAX_REMOTE_WORKFLOW_BYTES} bytes)"));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("failed reading {label}: {e}"))? {
        if buf.len().saturating_add(chunk.len()) > MAX_REMOTE_WORKFLOW_BYTES {
            return Err(format!("{label} exceeds maximum size ({MAX_REMOTE_WORKFLOW_BYTES} bytes)"));
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf).map_err(|e| format!("invalid UTF-8 in {label}: {e}"))
}

/// Download a remote Omarchy `workflow.toml` over encrypted TLS 1.3,
/// enforce streaming size cap (`<= 64 KiB`), validate against the formal safety envelope,
/// and when `require_signed` is true (`DeProd`), verify sibling `.sig` against `PINNED_RELEASE_PUBKEY_HEX`.
pub async fn fetch_omarchy_workflow_from_url_checked(raw_url: &str, require_signed: bool) -> Result<(String, String), String> {
    let resolved = normalize_workflow_source_url(raw_url)?;
    let (client, pinned_url) = crate::egress::pqc_client_for_url(
        &resolved,
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(8),
    )
    .await?;
    let ua = format!("Statera-Omarchy-Workflow-Installer/{}", statera_core::ota_update::compiled_release_version());
    let resp = client
        .get(pinned_url)
        .header("User-Agent", &ua)
        .send()
        .await
        .map_err(|e| format!("workflow download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Remote host returned HTTP {} for {resolved}", resp.status()));
    }
    let text = read_capped_utf8(resp, "workflow recipe").await?;
    let _ = parse_omarchy_workflow_toml(&text)?;
    let sig_url = format!("{resolved}.sig");
    let sig_check = async {
        let (sig_client, sig_pinned) = crate::egress::pqc_client_for_url(&sig_url, crate::egress::EgressPolicy::PublicHttps, Duration::from_secs(8)).await?;
        let sig_resp = sig_client.get(sig_pinned).header("User-Agent", &ua).send().await.map_err(|e| format!("workflow signature download failed: {e}"))?;
        if sig_resp.status() == reqwest::StatusCode::NOT_FOUND { return Ok::<Option<bool>, String>(None); }
        if !sig_resp.status().is_success() { return Err(format!("Remote host returned HTTP {} for sibling signature {sig_url}", sig_resp.status())); }
        let sig_hex = read_capped_utf8(sig_resp, "workflow signature").await?;
        Ok(Some(statera_pqc::verify_pinned_release(text.as_bytes(), sig_hex.trim()).unwrap_or(false)))
    }.await;
    match sig_check {
        Ok(Some(false)) => return Err("Rejected remote workflow: sibling .sig failed pinned signature verification".to_owned()),
        Ok(None) if require_signed => return Err("DeProd requires a signed workflow (.sig missing)".to_owned()),
        Err(e) => return Err(format!("Rejected remote workflow: sibling .sig verification error: {e}")),
        Ok(Some(true) | None) => {}
    }
    Ok((resolved, text))
}

/// Download a remote Omarchy `workflow.toml` over encrypted TLS 1.3 (`dev_sandbox` helper).
pub async fn fetch_omarchy_workflow_from_url(raw_url: &str) -> Result<(String, String), String> {
    fetch_omarchy_workflow_from_url_checked(raw_url, false).await
}

/// Fetch a UTF-8 TOML file (`<= 64 KiB`) from a validated GitHub HTTPS URL over encrypted TLS 1.3.
pub async fn fetch_public_toml_from_url(raw_url: &str) -> Result<(String, String), String> {
    let resolved = normalize_workflow_source_url(raw_url)?;
    let (client, pinned_url) = crate::egress::pqc_client_for_url(
        &resolved,
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(8),
    )
    .await?;
    let ua = format!("Statera-Cartridge-Registry/{}", statera_core::ota_update::compiled_release_version());
    let resp = client
        .get(pinned_url)
        .header("User-Agent", &ua)
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Remote host returned HTTP {} for {resolved}", resp.status()));
    }
    let text = read_capped_utf8(resp, "remote manifest").await?;
    Ok((resolved, text))
}

/// Download & validate a remote extension pack `manifest.toml` over encrypted TLS 1.3 and check sibling
/// `signature.hex` against Statera's compile-time pinned release key (denied if tampered).
pub async fn fetch_cartridge_manifest_from_url(
    raw_url: &str,
) -> Result<(String, String, ParsedCartridgeManifest, bool), String> {
    crate::cli::plugin_store_url::fetch_store_cartridge_manifest(raw_url, false).await
}

pub async fn run_workflow_cli(
    db_path: &Path,
    action: WorkflowAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        WorkflowAction::List { company } => {
            let db = StateraDb::open(db_path)?;
            let rows = db.list_omarchy_workflows(company)?;
            println!("{}", serde_json::to_string_pretty(&rows)?);
        }
        WorkflowAction::Init {
            slug,
            dir,
            trigger,
            module,
        } => {
            let clean = slug.trim().to_ascii_lowercase();
            let spec = OmarchyWorkflowSpec {
                slug: clean.clone(),
                name: format!("Custom Overlay: {clean}"),
                version: "1.0.0".to_owned(),
                author: "Custom Business Overlay".to_owned(),
                category: "custom".to_owned(),
                trigger,
                required_module: module,
                enabled: true,
                description: "Custom automation workflow — edit conditions/actions and run `statera workflow load-dir`.".to_owned(),
                conditions: vec![],
                actions: vec![WorkflowActionSpec {
                    kind: "notify_staff".to_owned(),
                    target: "team".to_owned(),
                    template: "Workflow triggered for {{title}} ({{date}})".to_owned(),
                }],
            };
            validate_omarchy_workflow(&spec).map_err(std::io::Error::other)?;
            fs::create_dir_all(&dir)?;
            let out_path = dir.join(format!("{clean}.toml"));
            let toml = render_omarchy_workflow_toml(&spec);
            fs::write(&out_path, &toml)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "slug": clean,
                    "path": out_path,
                }))?
            );
        }
        WorkflowAction::LoadDir { dir, company } => {
            let mut db = StateraDb::open(db_path)?;
            let require_signed = db.is_latched_de_prod()? || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd;
            if require_signed {
                for ent in std::fs::read_dir(&dir)? {
                    let p = ent?.path();
                    if !p.is_file() { continue; }
                    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
                    if !matches!(ext, "toml" | "json") { continue; }
                    let sig_p = std::path::PathBuf::from(format!("{}.sig", p.display()));
                    let sig_hex = std::fs::read_to_string(&sig_p).map_err(|_| {
                        std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("DeProd requires sibling .sig for workflow '{}'", p.display()))
                    })?;
                    let body = std::fs::read(&p)?;
                    if !statera_pqc::verify_pinned_release(&body, sig_hex.trim()).unwrap_or(false) {
                        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("Invalid pinned release signature for workflow '{}'", p.display())).into());
                    }
                }
            }
            let loaded = db.load_omarchy_workflows_dir(company, &dir)?;
            let slugs: Vec<&str> = loaded.iter().map(|w| w.slug.as_str()).collect();
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "loaded_count": loaded.len(),
                    "slugs": slugs,
                }))?
            );
        }
        WorkflowAction::Export { slug, company } => {
            let db = StateraDb::open(db_path)?;
            let wf = db.get_omarchy_workflow(company, &slug)?;
            print!("{}", wf.toml_source);
        }
        WorkflowAction::Install { url, company } => {
            let mut db = StateraDb::open(db_path)?;
            let require_signed = db.is_latched_de_prod()? || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd;
            let (resolved, text) = fetch_omarchy_workflow_from_url_checked(&url, require_signed)
                .await
                .map_err(std::io::Error::other)?;
            let wf = db.upsert_omarchy_workflow_toml(company, &text, &format!("url:{resolved}"))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "resolved_url": resolved,
                    "workflow": wf,
                }))?
            );
        }
        WorkflowAction::Remove { slug, company } => {
            let mut db = StateraDb::open(db_path)?;
            db.delete_omarchy_workflow(company, &slug)?;
            println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "removed": slug }))?);
        }
    }
    Ok(())
}

pub fn run_migrate_cli(db_path: &Path, action: MigrateAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        MigrateAction::ErpBundle { scope, bundle, filestore } => {
            let raw = fs::read_to_string(&bundle)?;
            if scope == "core-books" {
                let parsed: statera_store::migrate_erp::ErpCoreBooksBundle = serde_json::from_str(&raw)?;
                let mut db = StateraDb::open(db_path)?;
                let vault_dir = db_path
                    .parent()
                    .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
                    .join("vault");
                let report = db.migrate_erp_core_books(&parsed, filestore.as_deref(), Some(&vault_dir))?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if !report.filestore_sha256_mismatches.is_empty() || report.trial_balance_diff_minor != 0 {
                    return Err("Legacy ERP migration parity check failed".into());
                }
            } else if scope == "valuation" {
                let layers: Vec<statera_store::wms_mrp::ErpValuationLayerImport> = serde_json::from_str(&raw)?;
                let mut db = StateraDb::open(db_path)?;
                let report = db.migrate_erp_valuation_layers(1, &layers)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if report.diff_minor != 0 {
                    return Err("Legacy ERP valuation migration diff != 0".into());
                }
            } else {
                return Err(format!("unsupported scope '{scope}' (supported: core-books, valuation)").into());
            }
        }
        MigrateAction::BanquetEvents { file, company, format, venue, source_model } => {
            super::migrate_hospitality_cli::run_migrate_banquet_events(db_path, company, &file, &format, &venue, &source_model)?;
        }
        MigrateAction::TillExport { kind, file, company, venue, portal } => {
            super::migrate_hospitality_cli::run_migrate_till_export(db_path, company, &kind, &file, &venue, &portal)?;
        }
    }
    Ok(())
}

pub fn run_diff_erp_cli(db_path: &Path, expected: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(expected)?;
    let snaps: Vec<statera_store::cutover::ExpectedEntitySnapshot> = serde_json::from_str(&raw)?;
    let db = StateraDb::open(db_path)?;
    let report = db.diff_erp_all_entities(&snaps)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    if !report.all_passed {
        return Err("ERP migration cutover parity check detected non-zero variance".into());
    }
    Ok(())
}

pub async fn run_cartridges_cli(action: CartridgesAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        CartridgesAction::Verify { dir } => {
            let rep = statera_store::cutover::verify_signed_cartridges_dir(&dir)?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
            if !rep.all_valid {
                return Err("extension pack signature verification failed".into());
            }
        }
        CartridgesAction::SignPublic { dir, keyfile } => {
            let rep = if let Some(kf) = keyfile {
                let (_kid, kp) = statera_pqc::load_audit_keypair_file(&kf)?;
                statera_store::cutover::sign_cartridges_dir_with_keypair(&dir, &kp)?
            } else {
                statera_store::cutover::sign_cartridges_dir_public_only(&dir)?
            };
            println!("{}", serde_json::to_string_pretty(&rep)?);
            if !rep.all_valid {
                return Err("cartridge signing verification failed".into());
            }
        }
        CartridgesAction::Init { slug, dir, kind } => {
            let clean: String = slug.trim().to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            if clean.is_empty() {
                return Err("cartridge slug must contain ASCII letters or digits".into());
            }
            let (chart, profile_ref, mods) = match kind.trim().to_ascii_lowercase().as_str() {
                "ngo" | "verein" => ("[\"SKR42\", \"SKR03\"]", "ngo-verein-de", "[\"core-ledger\", \"inbox-crm\", \"banquet-events\", \"projects-field\", \"team-hr-de\", \"omarchy-workflows\"]"),
                "university" | "uni" | "lab" => ("[\"UNI_DRITTMITTEL\", \"SKR04\"]", "university-lab-de", "[\"core-ledger\", \"inbox-crm\", \"support-desk\", \"banquet-events\", \"inventory-mrp\", \"projects-field\", \"team-hr-de\", \"omarchy-workflows\"]"),
                "hospitality" => ("[\"SKR03\", \"SKR04\"]", "hospitality-de", "[\"core-ledger\", \"inbox-crm\", \"hospitality-pos\", \"reservations-host\", \"banquet-events\", \"omarchy-workflows\"]"),
                _ => ("[\"SKR03\", \"SKR04\", \"SKR42\"]", "community-custom", "[\"core-ledger\", \"inbox-crm\", \"banquet-events\", \"projects-field\", \"omarchy-workflows\"]"),
            };
            let target_dir = dir.join(&clean);
            fs::create_dir_all(&target_dir)?;
            let ver = statera_core::ota_update::compiled_release_version();
            let manifest = format!(
                "id = \"{clean}\"\nname = \"{clean} Vertical Cartridge\"\nversion = \"{ver}\"\nlicense = \"MIT OR Apache-2.0\"\nring = 2\nprofile = \"{profile_ref}\"\nchart_of_accounts = {chart}\nenabled_modules = {mods}\ncapabilities = [\"read_model_scoped\", \"write_custom_field\", \"emit_signed_webhook\"]\n"
            );
            let mpath = target_dir.join("manifest.toml");
            fs::write(&mpath, manifest)?;
            println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "slug": clean, "kind": kind, "manifest": mpath }))?);
        }
        CartridgesAction::Registry { query, url } => {
            let (src, raw) = match url {
                Some(u) => crate::cli::plugin_store_url::fetch_plugin_text_from_url(&u, "registry.toml", "plugin registry").await?,
                None => ("bundled:cartridges/registry.toml".to_owned(), BUNDLED_REGISTRY_TOML.to_owned()),
            };
            let mut entries = search_registry(&parse_registry_toml(&raw), &query);
            if src.starts_with("https://") {
                entries.retain_mut(|e| {
                    if let Ok(resolved) = crate::cli::plugin_store_url::resolve_registry_entry_manifest_url(&src, &e.manifest_url) {
                        e.manifest_url = resolved;
                        true
                    } else {
                        false
                    }
                });
            }
            println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "source": src, "count": entries.len(), "cartridges": entries }))?);
        }
    }
    Ok(())
}

pub async fn run_module_cli(db_path: &Path, action: ModuleAction) -> Result<(), Box<dyn std::error::Error>> {
    let out = match action {
        ModuleAction::InstallUrl { url, company, apply_profile, allow_community_unsigned } => {
            let (resolved, raw, parsed, sig_ok) = crate::cli::plugin_store_url::fetch_store_cartridge_manifest(&url, allow_community_unsigned).await?;
            if !sig_ok {
                statera_core::cartridge_registry::validate_unsigned_community_manifest(&raw, &parsed)?;
                if apply_profile {
                    return Err("Refusing --apply-profile on unsigned community pack (requires valid release signature.hex)".into());
                }
            }
            let mut db = StateraDb::open(db_path)?;
            let prof_opt = if sig_ok { apply_profile.then_some(parsed.profile.as_deref()).flatten() } else { None };
            let row = db.apply_profile_and_install_cartridge(company, prof_opt, &parsed.slug, Some(&parsed.name), Some(&parsed.provides_model), Some(&raw))?;
            json!({ "ok": true, "source_url": resolved, "signature_verified": sig_ok, "community_unsigned": !sig_ok, "cartridge": row })
        }
        other => {
            let mut db = StateraDb::open(db_path)?;
            match other {
                ModuleAction::List { company } => serde_json::to_value(db.list_company_modules(company)?)?,
                ModuleAction::Enable { id, company } => serde_json::to_value(db.set_company_module(company, &id, true, false)?)?,
                ModuleAction::Disable { id, company, cascade } => serde_json::to_value(db.set_company_module(company, &id, false, cascade)?)?,
                ModuleAction::Profile { slug, company } => serde_json::to_value(db.apply_vertical_profile(company, &slug)?)?,
                ModuleAction::Install { slug, company, name, model } => serde_json::to_value(db.install_cartridge(company, &slug, name.as_deref(), model.as_deref(), None)?)?,
                ModuleAction::Upload { path, company, apply_profile, allow_community_unsigned } => {
                    let raw = fs::read_to_string(&path)?;
                    let parsed = parse_and_validate_cartridge_manifest(&raw)?;
                    let sig_ok = if let Some(sig_path) = path.parent().map(|d| d.join("signature.hex")).filter(|p| p.is_file()) {
                        let sig_hex = fs::read_to_string(sig_path)?;
                        if !statera_pqc::verify_pinned_release(raw.as_bytes(), sig_hex.trim()).unwrap_or(false) {
                            return Err("Sibling signature.hex failed cryptographic verification against pinned release key".into());
                        }
                        true
                    } else { false };
                    let is_de_prod = db.is_latched_de_prod()? || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd;
                    if is_de_prod && !sig_ok && !allow_community_unsigned {
                        return Err("Production fiscal mode (de_prod) requires valid pinned signature.hex or explicit --allow-community-unsigned for local pure-declarative x_* packs".into());
                    }
                    if !sig_ok {
                        statera_core::cartridge_registry::validate_unsigned_community_manifest(&raw, &parsed)?;
                        if apply_profile {
                            return Err("Refusing --apply-profile on unsigned local cartridge (requires valid sibling signature.hex)".into());
                        }
                    }
                    let prof_opt = if sig_ok { apply_profile.then_some(parsed.profile.as_deref()).flatten() } else { None };
                    let row = db.apply_profile_and_install_cartridge(company, prof_opt, &parsed.slug, Some(&parsed.name), Some(&parsed.provides_model), Some(&raw))?;
                    json!({ "ok": true, "path": path, "signature_verified": sig_ok, "community_unsigned": !sig_ok, "fields": parsed.fields, "cartridge": row })
                }
                ModuleAction::Remove { slug, company } => { db.remove_cartridge(company, &slug)?; json!({ "ok": true, "removed": slug }) }
                ModuleAction::InstallUrl { .. } => unreachable!(),
            }
        }
    };
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::normalize_workflow_source_url;

    #[test]
    fn github_blob_rewrites_to_raw_and_blocks_ssrf() {
        let raw = normalize_workflow_source_url(
            "https://github.com/example-org/statera/blob/main/cartridges/workflows/vip-delivery-direct-flyer.toml",
        )
        .expect("rewrite github blob");
        assert_eq!(
            raw,
            "https://raw.githubusercontent.com/example-org/statera/main/cartridges/workflows/vip-delivery-direct-flyer.toml"
        );
        assert!(normalize_workflow_source_url("http://127.0.0.1:8080/evil.toml").is_err());
        assert!(normalize_workflow_source_url("https://169.254.169.254/latest").is_err());
        assert!(normalize_workflow_source_url("file:///etc/passwd").is_err());
    }
}

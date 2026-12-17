//! Omarchy-Style Workflow CLI & PQC-TLS GitHub Raw-URL Recipe Installer:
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
    OmarchyWorkflowSpec, WorkflowActionSpec, WorkflowCondition, parse_omarchy_workflow_toml,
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
        #[arg(long, default_value = "delivery.order.received")]
        trigger: String,
        #[arg(long, default_value = "delivery-aggregators")]
        module: String,
    },
    /// Load & Lean-validate all `*.toml` / `*.json` overlay recipes from a folder into SQLite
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
    /// Fetch, Lean-validate & install a workflow `.toml` from a GitHub URL over PQC TLS 1.3
    Install {
        url: String,
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    /// Cleanly remove an installed custom workflow (zero Ring-0 trace)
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
    if trimmed.contains(['?', '#', '%']) || trimmed.split('/').any(|s| s == "." || s == "..") {
        return Err("Remote recipe/cartridge URLs must not contain query strings, fragments, percent-escapes, or traversal segments".to_owned());
    }
    validate_custom_delivery_endpoint(trimmed)?;
    let authority = trimmed
        .strip_prefix("https://")
        .unwrap_or("")
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host = authority.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host != "github.com" && host != "raw.githubusercontent.com" {
        return Err(format!(
            "Remote recipe/cartridge URLs must come from github.com or raw.githubusercontent.com (got '{host}')"
        ));
    }
    if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() >= 5 && parts[2] == "blob" {
            let owner = parts[0];
            let repo = parts[1];
            let branch_and_path = parts[3..].join("/");
            let raw = format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch_and_path}");
            validate_custom_delivery_endpoint(&raw)?;
            return Ok(raw);
        }
    }
    Ok(trimmed.to_owned())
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

/// Download a remote Omarchy `workflow.toml` over Post-Quantum TLS 1.3 (`X25519MLKEM768`),
/// enforce streaming size cap (`<= 64 KiB`), and validate against the Lean-proved safety envelope.
pub async fn fetch_omarchy_workflow_from_url(raw_url: &str) -> Result<(String, String), String> {
    let resolved = normalize_workflow_source_url(raw_url)?;
    let (client, pinned_url) = crate::egress::pqc_client_for_url(
        &resolved,
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(8),
    )
    .await?;
    let resp = client
        .get(pinned_url)
        .header("User-Agent", "Statera-Omarchy-Workflow-Installer/0.4")
        .send()
        .await
        .map_err(|e| format!("workflow download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Remote host returned HTTP {} for {resolved}", resp.status()));
    }
    let text = read_capped_utf8(resp, "workflow recipe").await?;
    let _ = parse_omarchy_workflow_toml(&text)?;
    Ok((resolved, text))
}

/// Fetch a UTF-8 TOML file (`<= 64 KiB`) from a validated GitHub HTTPS URL over PQC TLS 1.3 (`X25519MLKEM768`).
pub async fn fetch_public_toml_from_url(raw_url: &str) -> Result<(String, String), String> {
    let resolved = normalize_workflow_source_url(raw_url)?;
    let (client, pinned_url) = crate::egress::pqc_client_for_url(
        &resolved,
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(8),
    )
    .await?;
    let resp = client
        .get(pinned_url)
        .header("User-Agent", "Statera-Cartridge-Registry/0.4")
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Remote host returned HTTP {} for {resolved}", resp.status()));
    }
    let text = read_capped_utf8(resp, "remote manifest").await?;
    Ok((resolved, text))
}

/// Download & Ring-2 validate a remote cartridge `manifest.toml` over PQC TLS 1.3 and check sibling
/// `signature.hex` against Statera's compile-time pinned `ML-DSA-65` release key (fail-closed if tampered).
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
                description: "Omarchy-style custom workflow — edit conditions/actions and run `statera workflow load-dir`.".to_owned(),
                conditions: vec![WorkflowCondition {
                    field: "gross_total_minor".to_owned(),
                    op: "gte".to_owned(),
                    value: "2500".to_owned(),
                }],
                actions: vec![WorkflowActionSpec {
                    kind: "notify_staff".to_owned(),
                    target: "floor".to_owned(),
                    template: "Overlay {{display_code}} fired for {{customer_name}}".to_owned(),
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
            let (resolved, text) = fetch_omarchy_workflow_from_url(&url)
                .await
                .map_err(std::io::Error::other)?;
            let mut db = StateraDb::open(db_path)?;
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
        MigrateAction::Odoo { scope, bundle, filestore } => {
            let raw = fs::read_to_string(&bundle)?;
            if scope == "core-books" {
                let parsed: statera_store::migrate_odoo::OdooCoreBooksBundle = serde_json::from_str(&raw)?;
                let mut db = StateraDb::open(db_path)?;
                let vault_dir = db_path
                    .parent()
                    .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
                    .join("vault");
                let report = db.migrate_odoo_core_books(&parsed, filestore.as_deref(), Some(&vault_dir))?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if !report.filestore_sha256_mismatches.is_empty() || report.trial_balance_diff_minor != 0 {
                    return Err("Odoo migration parity check failed".into());
                }
            } else if scope == "valuation" {
                let layers: Vec<statera_store::wms_mrp::OdooValuationLayerImport> = serde_json::from_str(&raw)?;
                let mut db = StateraDb::open(db_path)?;
                let report = db.migrate_odoo_valuation_layers(1, &layers)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                if report.diff_minor != 0 {
                    return Err("Odoo valuation migration diff != 0".into());
                }
            } else {
                return Err(format!("unsupported scope '{scope}' (supported: core-books, valuation)").into());
            }
        }
    }
    Ok(())
}

pub fn run_diff_odoo_cli(db_path: &Path, expected: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let raw = fs::read_to_string(expected)?;
    let snaps: Vec<statera_store::cutover::ExpectedEntitySnapshot> = serde_json::from_str(&raw)?;
    let db = StateraDb::open(db_path)?;
    let report = db.diff_odoo_all_entities(&snaps)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    if !report.all_passed {
        return Err("statera diff-odoo detected non-zero variance".into());
    }
    Ok(())
}

pub async fn run_cartridges_cli(action: CartridgesAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        CartridgesAction::Verify { dir } => {
            let rep = statera_store::cutover::verify_signed_cartridges_dir(&dir)?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
            if !rep.all_valid {
                return Err("cartridge ML-DSA-65 verification failed".into());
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
            let manifest = format!(
                "id = \"{clean}\"\nname = \"{clean} Vertical Cartridge\"\nversion = \"0.4.0\"\nlicense = \"MIT OR Apache-2.0\"\nring = 2\nprofile = \"{profile_ref}\"\nchart_of_accounts = {chart}\nenabled_modules = {mods}\ncapabilities = [\"read_model_scoped\", \"write_custom_field\", \"emit_signed_webhook\"]\n"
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
        ModuleAction::InstallUrl { url, company, apply_profile } => {
            let (resolved, raw, parsed, sig_ok) = crate::cli::plugin_store_url::fetch_store_cartridge_manifest(&url, false).await?;
            let mut db = StateraDb::open(db_path)?;
            let prof_opt = apply_profile.then_some(parsed.profile.as_deref()).flatten();
            let row = db.apply_profile_and_install_cartridge(company, prof_opt, &parsed.slug, Some(&parsed.name), Some(&parsed.provides_model), Some(&raw))?;
            json!({ "ok": true, "source_url": resolved, "ml_dsa_65_verified": sig_ok, "cartridge": row })
        }
        other => {
            let mut db = StateraDb::open(db_path)?;
            match other {
                ModuleAction::List { company } => serde_json::to_value(db.list_company_modules(company)?)?,
                ModuleAction::Enable { id, company } => serde_json::to_value(db.set_company_module(company, &id, true, false)?)?,
                ModuleAction::Disable { id, company, cascade } => serde_json::to_value(db.set_company_module(company, &id, false, cascade)?)?,
                ModuleAction::Profile { slug, company } => serde_json::to_value(db.apply_vertical_profile(company, &slug)?)?,
                ModuleAction::Install { slug, company, name, model } => serde_json::to_value(db.install_cartridge(company, &slug, name.as_deref(), model.as_deref(), None)?)?,
                ModuleAction::Upload { path, company, apply_profile } => {
                    let raw = fs::read_to_string(&path)?;
                    let parsed = parse_and_validate_cartridge_manifest(&raw)?;
                    let sig_ok = if let Some(sig_path) = path.parent().map(|d| d.join("signature.hex")).filter(|p| p.is_file()) {
                        let sig_hex = fs::read_to_string(sig_path)?;
                        if !statera_pqc::verify_pinned_release(raw.as_bytes(), sig_hex.trim()).unwrap_or(false) {
                            return Err("Sibling signature.hex failed ML-DSA-65 verification against pinned release key".into());
                        }
                        true
                    } else {
                        false
                    };
                    let prof_opt = apply_profile.then_some(parsed.profile.as_deref()).flatten();
                    let row = db.apply_profile_and_install_cartridge(company, prof_opt, &parsed.slug, Some(&parsed.name), Some(&parsed.provides_model), Some(&raw))?;
                    json!({ "ok": true, "path": path, "ml_dsa_65_verified": sig_ok, "fields": parsed.fields, "cartridge": row })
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
            "https://github.com/HemangKumawat/statera/blob/main/cartridges/workflows/vip-delivery-direct-flyer.toml",
        )
        .expect("rewrite github blob");
        assert_eq!(
            raw,
            "https://raw.githubusercontent.com/HemangKumawat/statera/main/cartridges/workflows/vip-delivery-direct-flyer.toml"
        );
        assert!(normalize_workflow_source_url("http://127.0.0.1:8080/evil.toml").is_err());
        assert!(normalize_workflow_source_url("https://169.254.169.254/latest").is_err());
        assert!(normalize_workflow_source_url("file:///etc/passwd").is_err());
    }
}

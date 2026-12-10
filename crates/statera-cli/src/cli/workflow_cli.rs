//! Omarchy-Style Workflow CLI & PQC-TLS GitHub Raw-URL Recipe Installer:
//! `statera workflow list | init | load-dir | export | install <url> | remove`

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Subcommand;
use serde_json::json;
use statera_core::delivery::validate_custom_delivery_endpoint;
use statera_core::omarchy_workflows::{
    OmarchyWorkflowSpec, WorkflowActionSpec, WorkflowCondition, parse_omarchy_workflow_toml,
    render_omarchy_workflow_toml, validate_omarchy_workflow,
};
use statera_store::db::StateraDb;

use crate::egress::build_pqc_http_client;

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
/// HTTPS + non-private/non-loopback host validation (zero SSRF).
pub fn normalize_workflow_source_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Workflow URL is required".to_owned());
    }
    validate_custom_delivery_endpoint(trimmed)?;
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

/// Download a remote Omarchy `workflow.toml` over Post-Quantum TLS 1.3 (`X25519MLKEM768`),
/// enforce size cap (`<= 64 KiB`), and validate against the Lean-proved safety envelope.
pub async fn fetch_omarchy_workflow_from_url(raw_url: &str) -> Result<(String, String), String> {
    let resolved = normalize_workflow_source_url(raw_url)?;
    let client = build_pqc_http_client(Duration::from_secs(8), true)?;
    let resp = client
        .get(&resolved)
        .header("User-Agent", "Statera-Omarchy-Workflow-Installer/0.4")
        .send()
        .await
        .map_err(|e| format!("workflow download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Remote host returned HTTP {} for {resolved}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("failed reading workflow body: {e}"))?;
    if bytes.len() > MAX_REMOTE_WORKFLOW_BYTES {
        return Err(format!(
            "Workflow recipe exceeds maximum size ({} > {MAX_REMOTE_WORKFLOW_BYTES} bytes)",
            bytes.len()
        ));
    }
    let text = String::from_utf8(bytes.to_vec()).map_err(|e| format!("invalid UTF-8: {e}"))?;
    let _ = parse_omarchy_workflow_toml(&text)?;
    Ok((resolved, text))
}

pub fn run_workflow_cli(db_path: &Path, action: WorkflowAction) -> Result<(), Box<dyn std::error::Error>> {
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
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            let (resolved, text) = rt
                .block_on(fetch_omarchy_workflow_from_url(&url))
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

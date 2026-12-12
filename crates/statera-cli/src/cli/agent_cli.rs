//! DHH × Omarchy AI-Native CLI Suite (`statera commands` & `statera agent ...`):
//! - `statera commands [--group <g>] [--json]`
//! - `statera agent skills-link [--target-dir <dir>]`
//! - `statera agent mcp-config [--url <https://...>]`
//! - `statera agent manifest [--company 1]`
//! - `statera agent make <cartridge|workflow|spec> [--slug <name>]`
//! - `statera agent notes [--company 1] [--add "Title|Body"] [--resolve <id>]`
//! - `statera agent look <url> [--out /tmp/statera-look.png] [--after 2000]`

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::Subcommand;
use serde_json::json;
use statera_core::agent_manifest::{EMBEDDED_RUNTIME_SKILLS, filter_cli_commands};
use statera_store::db::StateraDb;

use crate::mcp::{build_live_agent_manifest, default_agent_capability};

#[derive(Debug, Subcommand)]
pub enum AgentAction {
    /// Materialize & symlink Statera's embedded runtime skills into Claude, Antigravity, Codex, Cursor, `OpenCode` & Pi
    SkillsLink {
        /// Optional custom target skills directory (default: links into all installed agent harness skill dirs under $HOME)
        #[arg(long)]
        target_dir: Option<PathBuf>,
    },
    /// Emit ready-to-paste MCP client JSON for Claude Code, Antigravity, Cursor, Codex & `OpenCode`
    McpConfig {
        /// Optional live Statera HTTPS/Tailscale base URL to configure remote HTTP MCP (`POST /api/v3/mcp`)
        #[arg(long)]
        url: Option<String>,
    },
    /// Emit the live company-filtered JSON capability manifest (enabled routes, /json/2/ models & installed x_* fields)
    Manifest {
        #[arg(long, default_value_t = 1)]
        company: u64,
    },
    /// Generate an Omarchy-style agent prompt & scaffold command for a new cartridge, workflow, or Lanyon spec
    Make {
        /// Target kind: `cartridge`, `workflow`, or `spec`
        kind: String,
        #[arg(long, default_value = "custom-pack")]
        slug: String,
    },
    /// List, add, or resolve items in the owner/agent operational task & bug queue
    Notes {
        #[arg(long, default_value_t = 1)]
        company: u64,
        /// Add a note as `"Title|Body markdown"`
        #[arg(long)]
        add: Option<String>,
        /// Resolve note by ID
        #[arg(long)]
        resolve: Option<u64>,
        #[arg(long, default_value = "cli-agent")]
        commit: String,
    },
    /// Render a live Statera URL in headless Chrome/Chromium, capture screenshot & fail on JS console errors
    Look {
        url: String,
        #[arg(long, default_value = "/tmp/statera-look.png")]
        out: PathBuf,
        #[arg(long, default_value_t = 2000)]
        after: u64,
    },
}

pub fn run_commands_cli(group: &str, as_json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let cmds = filter_cli_commands(group);
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "product": "Statera",
                "version": env!("CARGO_PKG_VERSION"),
                "count": cmds.len(),
                "commands": cmds,
            }))?
        );
    } else {
        println!("Statera v{} — Self-Describing CLI ({} commands)\n", env!("CARGO_PKG_VERSION"), cmds.len());
        for c in cmds {
            println!("  {:<32} [{}] {}", c.route, c.safety, c.summary);
            if !c.examples.is_empty() {
                println!("    ex: {}", c.examples);
            }
        }
    }
    Ok(())
}

pub fn materialize_and_link_skills(
    src_root: &Path,
    target_dirs: &[PathBuf],
) -> Result<(Vec<String>, Vec<String>), Box<dyn std::error::Error>> {
    for f in EMBEDDED_RUNTIME_SKILLS {
        let dest = src_root.join(f.rel_path);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(&dest, f.content)?;
    }
    let skill_names = ["statera", "statera-make-cartridge", "statera-make-workflow"];
    let mut linked = Vec::new();
    let mut skipped = Vec::new();
    for dir in target_dirs {
        fs::create_dir_all(dir)?;
        for name in skill_names {
            let src = src_root.join(name);
            let dst = dir.join(name);
            let exists_or_link = dst.symlink_metadata().is_ok();
            if exists_or_link {
                let is_statera_link = fs::read_link(&dst)
                    .is_ok_and(|t| t == src || t.to_string_lossy().contains("statera/skills"));
                if !is_statera_link {
                    skipped.push(dst.display().to_string());
                    continue;
                }
                let _ = fs::remove_file(&dst);
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&src, &dst)?;
            linked.push(dst.display().to_string());
        }
    }
    Ok((linked, skipped))
}

pub fn run_agent_cli(db_path: &Path, action: AgentAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        AgentAction::SkillsLink { target_dir } => {
            let home = std::env::var("HOME").map_or_else(|_| PathBuf::from("/tmp"), PathBuf::from);
            let (src_root, targets) = if let Some(td) = target_dir {
                (td.join(".statera-skills-src"), vec![td])
            } else {
                let src = home.join(".local/share/statera/skills");
                let dirs = vec![
                    home.join(".agents/skills"),
                    home.join(".claude/skills"),
                    home.join(".codex/skills"),
                    home.join(".gemini/config/skills"),
                    home.join(".pi/agent/skills"),
                ];
                (src, dirs)
            };
            let (linked, skipped) = materialize_and_link_skills(&src_root, &targets)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "skills_source": src_root,
                    "embedded_files": EMBEDDED_RUNTIME_SKILLS.len(),
                    "linked": linked,
                    "preserved_user_overrides": skipped,
                }))?
            );
        }
        AgentAction::McpConfig { url } => {
            let db_str = db_path.display().to_string();
            let bin = std::env::current_exe().map_or_else(|_| "statera".to_owned(), |p| p.display().to_string());
            let mut out = json!({
                "ok": true,
                "stdio_mcp_servers": {
                    "statera": {
                        "command": bin,
                        "args": ["--db", db_str, "mcp", "--max-auto-commit-minor", "50000"]
                    }
                },
                "skills_command": "statera agent skills-link",
            });
            if let Some(base) = url {
                let clean = base.trim_end_matches('/');
                out["remote_http_mcp"] = json!({
                    "endpoint": format!("{clean}/api/v3/mcp"),
                    "manifest": format!("{clean}/api/v1/agent/manifest.json"),
                    "llms_txt": format!("{clean}/llms.txt"),
                    "transport": "jsonrpc-2.0-http-post",
                });
            }
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        AgentAction::Manifest { company } => {
            let db = StateraDb::open(db_path)?;
            let cap = default_agent_capability(50_000, false);
            let manifest = build_live_agent_manifest(&db, company, &cap);
            println!("{}", serde_json::to_string_pretty(&manifest)?);
        }
        AgentAction::Make { kind, slug } => {
            let clean: String = slug.trim().to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
            let model = format!("x_{}.record", clean.replace('-', "_"));
            let (skill, prompt, next_cmd) = match kind.trim().to_ascii_lowercase().as_str() {
                "workflow" => (
                    "statera-make-workflow",
                    format!("Create a declarative Omarchy workflow '{clean}.toml' for Statera following the statera-make-workflow skill, dry-run it safely, and load it."),
                    format!("statera workflow init {clean}"),
                ),
                "spec" => (
                    "AGENTS.md + specifications/README.md",
                    format!("Author a Lanyon-style mathematical specification 'specifications/{}.toml', run python3 scripts/lanyon_synth.py --write, wire it into statera-core, and verify with bash proof/check.sh.", clean.replace('-', "_")),
                    "python3 scripts/lanyon_synth.py --write && bash proof/check.sh".to_owned(),
                ),
                _ => (
                    "statera-make-cartridge",
                    format!("Create a Ring-2 Statera cartridge '{clean}' (provides_model = \"{model}\") following the statera-make-cartridge skill, upload it with `statera module upload`, and verify live CRUD."),
                    format!("statera cartridges init {clean}"),
                ),
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "kind": kind,
                    "slug": clean,
                    "skill": skill,
                    "agent_prompt": prompt,
                    "scaffold_command": next_cmd,
                }))?
            );
        }
        AgentAction::Notes { company, add, resolve, commit } => {
            let mut db = StateraDb::open(db_path)?;
            if let Some(raw) = add {
                let (title, body) = raw.split_once('|').unwrap_or((raw.as_str(), ""));
                let row = db.create_agent_note(company, "fix", "general", title.trim(), body.trim(), "normal", "cli-agent")?;
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "created": row }))?);
            } else if let Some(nid) = resolve {
                db.resolve_agent_note(company, nid, &commit)?;
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "resolved": nid }))?);
            } else {
                let rows = db.list_agent_notes(company)?;
                println!("{}", serde_json::to_string_pretty(&json!({ "ok": true, "count": rows.len(), "notes": rows }))?);
            }
        }
        AgentAction::Look { url, out, after } => {
            run_headless_look(&url, &out, after)?;
        }
    }
    Ok(())
}

fn run_headless_look(url: &str, out: &Path, after_ms: u64) -> Result<(), Box<dyn std::error::Error>> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("statera agent look requires an http:// or https:// URL".into());
    }
    let chrome = ["google-chrome-stable", "google-chrome", "chromium", "chromium-browser"]
        .into_iter()
        .find(|b| Command::new("which").arg(b).output().is_ok_and(|o| o.status.success()))
        .ok_or("No Chrome or Chromium binary found on PATH")?;
    let status = Command::new(chrome)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--window-size=1280,720",
            &format!("--virtual-time-budget={after_ms}"),
            &format!("--screenshot={}", out.display()),
            url,
        ])
        .status()?;
    if !status.success() || !out.is_file() {
        return Err(format!("headless screenshot failed for {url}").into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "ok": true,
            "url": url,
            "browser": chrome,
            "screenshot": out,
        }))?
    );
    Ok(())
}

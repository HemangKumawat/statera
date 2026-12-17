//! CLI Raw-Data Intake commands (`statera intake scan|list|commit`) for LLM and admin onboarding.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use clap::Subcommand;
use serde_json::json;
use statera_pqc::sha3_256_hex;
use statera_store::db::StateraDb;
use statera_store::intake_store::StageIntakeInput;
use statera_store::slice8::extract_text_from_bytes;

#[derive(Debug, Subcommand)]
pub enum IntakeAction {
    /// Scan a raw directory (PDFs, images, EML, CSV, TXT), extract text/SHA3, and optionally stage
    Scan {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long, default_value = "cli-scan")]
        batch_key: String,
        /// Immediately stage discovered files into `intake_items` as `document` (or `email` for `.eml`)
        #[arg(long)]
        stage: bool,
    },
    /// List staged or historical raw-data intake items for a company
    List {
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long, default_value = "staged")]
        status: String,
    },
    /// Commit one staged item (`--id`) or all high-confidence items (`--min-confidence 9200`)
    Commit {
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long)]
        id: Option<u64>,
        #[arg(long, default_value_t = 9200)]
        min_confidence: u32,
        #[arg(long)]
        vault_dir: Option<PathBuf>,
    },
}

pub fn handle_intake(db_path: &Path, action: IntakeAction) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = StateraDb::open(db_path)?;
    match action {
        IntakeAction::Scan {
            dir,
            company,
            batch_key,
            stage,
        } => {
            let mut paths = Vec::new();
            for entry in fs::read_dir(&dir)? {
                let p = entry?.path();
                if let Ok(md) = fs::symlink_metadata(&p)
                    && md.file_type().is_file()
                    && md.len() <= 16 * 1024 * 1024
                {
                    paths.push(p);
                }
            }
            paths.sort();
            let mut scanned = Vec::new();
            let mut staged_count = 0_u64;
            for p in paths {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("file.bin").to_owned();
                let raw = fs::read(&p)?;
                let hash = sha3_256_hex(&raw);
                let text = extract_text_from_bytes(&name, &raw);
                let needs_ocr = text.trim().is_empty() && raw.len() > 32;
                let domain = if Path::new(&name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("eml"))
                {
                    "email"
                } else {
                    "document"
                };
                let conf = if needs_ocr { 6500 } else { 8800 };
                let excerpt: String = text.chars().take(600).collect();
                let mut staged_id = None;
                if stage {
                    let payload = if domain == "email" {
                        json!({ "subject": name, "body": text, "external_ref": format!("eml:{hash}") })
                    } else if raw.len() <= 8 * 1024 * 1024 {
                        json!({ "original_filename": name, "content_text": text, "content_base64": B64.encode(&raw) })
                    } else {
                        json!({ "original_filename": name, "content_text": text })
                    };
                    let res = db.stage_intake_item(
                        company,
                        &StageIntakeInput {
                            batch_key: batch_key.clone(),
                            source_kind: "file".to_owned(),
                            source_path: p.to_string_lossy().into_owned(),
                            source_sha3_256: hash.clone(),
                            target_domain: domain.to_owned(),
                            title: name.clone(),
                            summary: if needs_ocr {
                                "Scanned file — needs OCR or vision reading before filing".to_owned()
                            } else {
                                format!("Extracted {} chars from {name}", text.len())
                            },
                            confidence_bps: conf,
                            reasoning: if needs_ocr {
                                "No embedded text layer found; run OCR/vision before approving".to_owned()
                            } else {
                                "Auto-scanned via CLI intake; ready for entity & folder confirmation".to_owned()
                            },
                            proposed_payload: payload,
                            raw_excerpt: excerpt.clone(),
                        },
                        "cli-intake",
                    )?;
                    if res.created {
                        staged_count += 1;
                    }
                    staged_id = Some(res.item.id);
                }
                scanned.push(json!({
                    "file": name,
                    "bytes": raw.len(),
                    "sha3_256": hash,
                    "suggested_domain": domain,
                    "extracted_chars": text.len(),
                    "needs_ocr": needs_ocr,
                    "staged_id": staged_id,
                    "excerpt": excerpt,
                }));
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "company_id": company,
                    "scanned_count": scanned.len(),
                    "staged_count": staged_count,
                    "files": scanned,
                }))?
            );
        }
        IntakeAction::List { company, status } => {
            let summary = db.intake_summary(company)?;
            let items = db.list_intake_items(company, Some(&status), 200)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "summary": summary, "items": items }))?
            );
        }
        IntakeAction::Commit {
            company,
            id,
            min_confidence,
            vault_dir,
        } => {
            let effective_vault = vault_dir.or_else(|| db.default_vault_dir());
            let mut committed = Vec::new();
            if let Some(one_id) = id {
                committed.push(db.commit_intake_item(company, one_id, effective_vault.as_deref(), "cli-intake")?);
            } else {
                let ids: Vec<u64> = db
                    .list_intake_items(company, Some("staged"), 200)?
                    .into_iter()
                    .filter(|i| i.confidence_bps >= min_confidence)
                    .map(|i| i.id)
                    .collect();
                for item_id in ids {
                    committed.push(db.commit_intake_item(company, item_id, effective_vault.as_deref(), "cli-intake")?);
                }
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "committed_count": committed.len(), "results": committed }))?
            );
        }
    }
    Ok(())
}

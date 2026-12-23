//! Native `statera prompts` CLI for power users & local agent piping.
//!
//! Works directly against a local SQLite `--db` OR against any live Community Workspace / Statera
//! server via `--server <https://...> --token <bearer>` (over encrypted TLS 1.3).

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use clap::Subcommand;
use serde_json::{Value, json};
use statera_store::db::StateraDb;
use statera_store::prompt_commons_store::{SubmitPromptInput, UpsertDonorInput};

use crate::egress::{EgressPolicy, pqc_client_for_url};

#[derive(Debug, Subcommand)]
pub enum PromptsAction {
    /// List mega-prompt requests and your spare-capacity reset schedule
    List {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
        #[arg(long)]
        status: Option<String>,
    },
    /// Submit a verbatim mega-prompt request (`--prompt` or `--prompt-file`)
    Submit {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        prompt: Option<String>,
        #[arg(long)]
        prompt_file: Option<PathBuf>,
        #[arg(long, default_value = "")]
        expected_output: String,
        #[arg(long, default_value = "public_community")]
        sensitivity: String,
        #[arg(long, default_value_t = true)]
        heavy: bool,
        #[arg(long, default_value = "")]
        preferred_tools: String,
        #[arg(long, default_value = "")]
        tags: String,
    },
    /// Set your personal spare-AI-credit schedule and T-24h auto-distribution window
    DonorSet {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
        #[arg(long, default_value_t = false)]
        opted_in: bool,
        #[arg(long, default_value_t = false)]
        auto_distribute: bool,
        #[arg(long)]
        reset_in_hours: Option<u64>,
        #[arg(long)]
        reset_at_sec: Option<u64>,
        #[arg(long, default_value_t = 24)]
        window_hours: u64,
        #[arg(long, default_value_t = 3)]
        max_per_cycle: u32,
        #[arg(long, default_value_t = false)]
        allow_internal: bool,
        #[arg(long, default_value = "")]
        tools: String,
        #[arg(long, default_value = "")]
        notes: String,
        #[arg(long, default_value_t = false)]
        reset_cycle_counter: bool,
    },
    /// Run the formally verified T-24h reset-window distributor now
    Distribute {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 25)]
        max_assignments: usize,
    },
    /// Claim an open mega-prompt task to run locally on your own AI tools
    Claim {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
        #[arg(long)]
        id: i64,
    },
    /// Release an assigned mega-prompt back to the open queue
    Release {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long)]
        id: i64,
        #[arg(long, default_value_t = false)]
        owner: bool,
    },
    /// Upload finished markdown output for a prompt task (`--result` or `--result-file`)
    Complete {
        #[arg(long, env = "STATERA_SERVER")]
        server: Option<String>,
        #[arg(long, env = "STATERA_TOKEN")]
        token: Option<String>,
        #[arg(long, default_value_t = 1)]
        company_id: u64,
        #[arg(long, default_value_t = 1)]
        user_id: u64,
        #[arg(long, default_value = "cli@local")]
        email: String,
        #[arg(long)]
        id: i64,
        #[arg(long)]
        result: Option<String>,
        #[arg(long)]
        result_file: Option<PathBuf>,
        #[arg(long, default_value_t = false)]
        owner: bool,
    },
}

fn read_text_or_file(
    inline: Option<String>,
    file: Option<PathBuf>,
    label: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    if let Some(p) = file {
        return Ok(fs::read_to_string(p)?);
    }
    inline.ok_or_else(|| format!("Provide --{label} or --{label}-file").into())
}

async fn remote_call(
    server: &str,
    token: Option<&str>,
    path: &str,
    post_body: Option<&Value>,
) -> Result<Value, Box<dyn std::error::Error>> {
    let base = server.trim_end_matches('/');
    let url = format!("{base}{path}");
    let (client, parsed) = pqc_client_for_url(&url, EgressPolicy::ConnectorOrLocal, Duration::from_secs(30))
        .await
        .map_err(|e| format!("HTTP client/egress error: {e}"))?;
    let mut req = match post_body {
        Some(body) => client.post(parsed).json(body),
        None => client.get(parsed),
    };
    if let Some(tok) = token.map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(tok);
    }
    let resp = req.send().await?;
    let status = resp.status();
    let text = crate::egress::read_response_text_capped(resp, 4 * 1024 * 1024, "prompts CLI response")
        .await
        .map_err(|e| format!("Response read error: {e}"))?;
    if !status.is_success() {
        return Err(format!("Server returned {status}: {text}").into());
    }
    Ok(serde_json::from_str(&text)?)
}

fn filter_status(mut val: Value, status: Option<&str>) -> Value {
    let Some(want) = status.map(str::trim).filter(|s| !s.is_empty()) else {
        return val;
    };
    if let Some(arr) = val.get_mut("tasks").and_then(Value::as_array_mut) {
        arr.retain(|item| item.get("status").and_then(Value::as_str) == Some(want));
    }
    val
}

pub async fn run_prompts_cli(
    db_path: &Path,
    action: PromptsAction,
) -> Result<Value, Box<dyn std::error::Error>> {
    match action {
        PromptsAction::List {
            server,
            token,
            company_id,
            user_id,
            email,
            status,
        } => {
            let val = if let Some(srv) = server {
                remote_call(&srv, token.as_deref(), "/api/v3/prompts/overview", None).await?
            } else {
                let db = StateraDb::open(db_path)?;
                db.pc_get_overview(company_id, user_id, &email)?
            };
            Ok(filter_status(val, status.as_deref()))
        }
        PromptsAction::Submit {
            server,
            token,
            company_id,
            user_id,
            email,
            title,
            prompt,
            prompt_file,
            expected_output,
            sensitivity,
            heavy,
            preferred_tools,
            tags,
        } => {
            let prompt_body = read_text_or_file(prompt, prompt_file, "prompt")?;
            if let Some(srv) = server {
                let body = json!({
                    "title": title,
                    "prompt_body": prompt_body,
                    "expected_output": expected_output,
                    "sensitivity": sensitivity,
                    "is_heavy": heavy,
                    "preferred_tools": preferred_tools,
                    "tags": tags,
                });
                remote_call(&srv, token.as_deref(), "/api/v3/prompts/submit", Some(&body)).await
            } else {
                let mut db = StateraDb::open(db_path)?;
                let input = SubmitPromptInput {
                    title: &title,
                    prompt_body: &prompt_body,
                    expected_output: &expected_output,
                    sensitivity: &sensitivity,
                    is_heavy: heavy,
                    preferred_tools: &preferred_tools,
                    tags: &tags,
                };
                Ok(db.pc_submit_task(company_id, user_id, &email, &input)?)
            }
        }
        PromptsAction::DonorSet {
            server,
            token,
            company_id,
            user_id,
            email,
            opted_in,
            auto_distribute,
            reset_in_hours,
            reset_at_sec,
            window_hours,
            max_per_cycle,
            allow_internal,
            tools,
            notes,
            reset_cycle_counter,
        } => {
            let now_sec = u64::try_from(Utc::now().timestamp()).unwrap_or(0);
            let computed_reset = reset_at_sec.unwrap_or_else(|| {
                if let Some(hrs) = reset_in_hours {
                    now_sec.saturating_add(hrs.saturating_mul(3600))
                } else if opted_in {
                    now_sec.saturating_add(168 * 3600)
                } else {
                    0
                }
            });
            let window_sec = window_hours.saturating_mul(3600);
            if let Some(srv) = server {
                let body = json!({
                    "opted_in": opted_in,
                    "auto_distribute": auto_distribute,
                    "reset_at_sec": computed_reset,
                    "window_sec": window_sec,
                    "max_per_cycle": max_per_cycle,
                    "allow_internal": allow_internal,
                    "tools_csv": tools,
                    "notes": notes,
                    "reset_cycle_counter": reset_cycle_counter,
                });
                remote_call(&srv, token.as_deref(), "/api/v3/prompts/donor", Some(&body)).await
            } else {
                let mut db = StateraDb::open(db_path)?;
                let input = UpsertDonorInput {
                    opted_in,
                    auto_distribute,
                    reset_at_sec: computed_reset,
                    window_sec,
                    max_per_cycle,
                    allow_internal,
                    tools_csv: &tools,
                    notes: &notes,
                    reset_cycle_counter,
                };
                Ok(db.pc_upsert_donor(company_id, user_id, &email, &input)?)
            }
        }
        PromptsAction::Distribute {
            server,
            token,
            company_id,
            max_assignments,
        } => {
            if let Some(srv) = server {
                let body = json!({ "max_assignments": max_assignments });
                remote_call(
                    &srv,
                    token.as_deref(),
                    "/api/v3/prompts/distribute",
                    Some(&body),
                )
                .await
            } else {
                let mut db = StateraDb::open(db_path)?;
                Ok(db.pc_run_distribute(company_id, None, max_assignments)?)
            }
        }
        PromptsAction::Claim {
            server,
            token,
            company_id,
            user_id,
            email,
            id,
        } => {
            if let Some(srv) = server {
                remote_call(
                    &srv,
                    token.as_deref(),
                    &format!("/api/v3/prompts/{id}/claim"),
                    Some(&json!({})),
                )
                .await
            } else {
                let mut db = StateraDb::open(db_path)?;
                Ok(db.pc_claim_task(company_id, id, user_id, &email)?)
            }
        }
        PromptsAction::Release {
            server,
            token,
            company_id,
            user_id,
            id,
            owner,
        } => {
            if let Some(srv) = server {
                remote_call(
                    &srv,
                    token.as_deref(),
                    &format!("/api/v3/prompts/{id}/release"),
                    Some(&json!({})),
                )
                .await
            } else {
                let mut db = StateraDb::open(db_path)?;
                Ok(db.pc_release_task(company_id, id, user_id, owner)?)
            }
        }
        PromptsAction::Complete {
            server,
            token,
            company_id,
            user_id,
            email,
            id,
            result,
            result_file,
            owner,
        } => {
            let result_md = read_text_or_file(result, result_file, "result")?;
            if let Some(srv) = server {
                let body = json!({ "result_md": result_md });
                remote_call(
                    &srv,
                    token.as_deref(),
                    &format!("/api/v3/prompts/{id}/complete"),
                    Some(&body),
                )
                .await
            } else {
                let mut db = StateraDb::open(db_path)?;
                Ok(db.pc_complete_task(company_id, id, user_id, &email, owner, &result_md)?)
            }
        }
    }
}

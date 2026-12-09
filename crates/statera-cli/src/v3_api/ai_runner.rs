//! Safe, draft-only BYO-AI runner bounded by `AgentGate`.
//!
//! Runs strictly on the user's own signed-in CLI (`claude`, `gemini`, `codex`), local `Ollama`,
//! or BYO API key (`Anthropic`, `Gemini`, `OpenAI`-compatible) read from the `0600` external vault.
//! Never sends external messages or mutates the accounting ledger.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use statera_store::connectors_store::{ServiceConnectorStatusRow, read_connector_secret_0600};
use statera_store::ops_pulse::OpsLivePulse;

#[derive(Debug)]
pub struct AiDraftOutcome {
    pub provider: String,
    pub mode: String,
    pub draft: String,
    pub fallback_note: Option<String>,
}

/// Interactive HTTP request cap for user-triggered AI draft buttons (keeps UI responsive).
const INTERACTIVE_AI_TIMEOUT: Duration = Duration::from_secs(20);

pub async fn run_byo_ai_draft(
    vault_dir: &Path,
    company_id: u64,
    active: Option<&ServiceConnectorStatusRow>,
    task: &str,
    user_prompt: &str,
    pulse: &OpsLivePulse,
    kb_snippets: &[(String, String)],
) -> AiDraftOutcome {
    let kb_block = kb_snippets
        .iter()
        .map(|(t, s)| format!("- {t}: {s}"))
        .collect::<Vec<_>>()
        .join("\n");
    let full_prompt = format!(
        "You are Statera's draft-only hospitality/ERP assistant. Never claim an email/payment was sent. Be concise.\n\
         Task: {task}\nLive Ops: {} guests inside, labor {}.{}%, {} missing GoBD receipts.\n{}\nUser request: {}",
        pulse.guests_inside_now,
        pulse.labor_cost_pct_tenths / 10,
        pulse.labor_cost_pct_tenths % 10,
        pulse.missing_receipts.len(),
        if kb_block.is_empty() { String::new() } else { format!("Tenant KB facts:\n{kb_block}") },
        user_prompt.trim(),
    );

    let mut fallback_note: Option<String> = None;

    if let Some(svc) = active {
        match svc.manifest.category.as_str() {
            "ai_cli" => match run_cli_subscription(svc, &full_prompt).await {
                Ok(draft) => {
                    return AiDraftOutcome {
                        provider: svc.manifest.name.clone(),
                        mode: "user_cli_subscription".to_owned(),
                        draft,
                        fallback_note: None,
                    };
                }
                Err(reason) => fallback_note = Some(reason),
            },
            "ai_local" => match run_local_ollama(svc, &full_prompt).await {
                Ok(draft) => {
                    return AiDraftOutcome {
                        provider: svc.manifest.name.clone(),
                        mode: "local_ollama".to_owned(),
                        draft,
                        fallback_note: None,
                    };
                }
                Err(reason) => fallback_note = Some(reason),
            },
            "ai_api" => match run_byo_api(vault_dir, company_id, svc, &full_prompt).await {
                Ok(draft) => {
                    return AiDraftOutcome {
                        provider: svc.manifest.name.clone(),
                        mode: "byo_api_key".to_owned(),
                        draft,
                        fallback_note: None,
                    };
                }
                Err(reason) => fallback_note = Some(reason),
            },
            _ => {}
        }
    }

    // Honest deterministic local FTS5 + Live Ops fallback (never fakes cloud AI).
    let draft = match task {
        "inbox_reply" => {
            let kb_line = kb_snippets
                .first()
                .map_or_else(String::new, |(_, s)| format!(" Hinweis aus unseren Hausinfos: {s}"));
            format!(
                "Guten Tag! Vielen Dank für Ihre Nachricht.{kb_line} Wir prüfen Ihren Wunschtermin sofort und melden uns zeitnah mit einem konkreten Vorschlag. Herzliche Grüße!"
            )
        }
        _ => format!(
            "Live Owner Brief (Local Engine):\n\
             • Live Guests Inside: {} / {} seats\n\
             • Live Labor Cost: {}.{}% ({})\n\
             • Missing GoBD Receipts: {} unmatched outgoing bank debit(s)\n\
             • Held KDS Courses: {} · 86'd Sold-Out Dishes: {}\n\
             Tip: Connect your signed-in Claude/Gemini/Codex CLI, local Ollama, or BYO API key in Trust → AI, Services & Agent Notes for full LLM drafting.",
            pulse.guests_inside_now,
            pulse.total_pos_seats,
            pulse.labor_cost_pct_tenths / 10,
            pulse.labor_cost_pct_tenths % 10,
            pulse.labor_health,
            pulse.missing_receipts.len(),
            pulse.held_kds_courses_count,
            pulse.sold_out_items_count,
        ),
    };
    AiDraftOutcome {
        provider: "Statera Local KB & Ops Engine".to_owned(),
        mode: "local_deterministic_fallback".to_owned(),
        draft,
        fallback_note,
    }
}

async fn run_cli_subscription(svc: &ServiceConnectorStatusRow, prompt: &str) -> Result<String, String> {
    if !svc.cli_detected_on_host {
        return Err(format!("CLI '{}' not installed on this host", svc.manifest.cli_binary));
    }
    let bin = svc.manifest.cli_binary.clone();
    let owned_prompt = prompt.to_owned();
    let args: Vec<String> = match bin.as_str() {
        "claude" => vec!["-p".to_owned(), owned_prompt, "--output-format".to_owned(), "text".to_owned()],
        "gemini" => vec!["-p".to_owned(), owned_prompt],
        "codex" => vec!["exec".to_owned(), owned_prompt],
        _ => return Err(format!("Unsupported CLI binary '{bin}'")),
    };
    let bin_for_err = bin.clone();
    let output = tokio::time::timeout(
        INTERACTIVE_AI_TIMEOUT,
        tokio::task::spawn_blocking(move || {
            Command::new(&bin)
                .args(&args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
        }),
    )
    .await
    .map_err(|_| format!("CLI '{bin_for_err}' timed out after {}s", INTERACTIVE_AI_TIMEOUT.as_secs()))?
    .map_err(|e| format!("CLI '{bin_for_err}' task join failed: {e}"))?
    .map_err(|e| format!("CLI '{bin_for_err}' launch failed: {e}"))?;
    if !output.status.success() {
        return Err(format!("CLI '{bin_for_err}' exited with status {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        return Err(format!("CLI '{bin_for_err}' returned empty output"));
    }
    Ok(text)
}

async fn run_local_ollama(svc: &ServiceConnectorStatusRow, prompt: &str) -> Result<String, String> {
    let url = if svc.manifest.endpoint_url.is_empty() {
        "http://127.0.0.1:11434/api/generate"
    } else {
        svc.manifest.endpoint_url.as_str()
    };
    let model = if svc.manifest.default_model.is_empty() {
        "qwen2.5:7b"
    } else {
        svc.manifest.default_model.as_str()
    };
    let client = reqwest::Client::builder()
        .timeout(INTERACTIVE_AI_TIMEOUT)
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let resp = client
        .post(url)
        .json(&json!({ "model": model, "prompt": prompt, "stream": false }))
        .send()
        .await
        .map_err(|e| format!("Ollama unreachable: {e}"))?;
    let v: Value = resp.json().await.map_err(|e| format!("Ollama parse: {e}"))?;
    v.get("response")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Ollama returned empty response".to_owned())
}

async fn run_byo_api(
    vault_dir: &Path,
    company_id: u64,
    svc: &ServiceConnectorStatusRow,
    prompt: &str,
) -> Result<String, String> {
    let secret = read_connector_secret_0600(vault_dir, company_id, &svc.manifest.slug)
        .ok_or_else(|| format!("No API key saved in 0600 vault for '{}'", svc.manifest.slug))?;
    let client = reqwest::Client::builder()
        .timeout(INTERACTIVE_AI_TIMEOUT)
        .build()
        .map_err(|e| format!("http client: {e}"))?;

    match svc.manifest.slug.as_str() {
        "ai-anthropic-api" => {
            let resp = client
                .post(&svc.manifest.endpoint_url)
                .header("x-api-key", &secret)
                .header("anthropic-version", "2023-06-01")
                .json(&json!({
                    "model": svc.manifest.default_model,
                    "max_tokens": 400,
                    "messages": [{ "role": "user", "content": prompt }],
                }))
                .send()
                .await
                .map_err(|e| format!("Anthropic API error: {e}"))?;
            let v: Value = resp.json().await.map_err(|e| format!("Anthropic parse: {e}"))?;
            v["content"][0]["text"]
                .as_str()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Anthropic returned empty text".to_owned())
        }
        "ai-gemini-api" => {
            let url = format!(
                "{}/models/{}:generateContent",
                svc.manifest.endpoint_url.trim_end_matches('/'),
                svc.manifest.default_model
            );
            let resp = client
                .post(&url)
                .header("x-goog-api-key", &secret)
                .json(&json!({
                    "contents": [{ "parts": [{ "text": prompt }] }]
                }))
                .send()
                .await
                .map_err(|e| format!("Gemini API error: {e}"))?;
            let v: Value = resp.json().await.map_err(|e| format!("Gemini parse: {e}"))?;
            v["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Gemini returned empty text".to_owned())
        }
        _ => {
            let resp = client
                .post(&svc.manifest.endpoint_url)
                .bearer_auth(&secret)
                .json(&json!({
                    "model": svc.manifest.default_model,
                    "messages": [{ "role": "user", "content": prompt }],
                }))
                .send()
                .await
                .map_err(|e| format!("OpenAI-compat API error: {e}"))?;
            let v: Value = resp.json().await.map_err(|e| format!("OpenAI-compat parse: {e}"))?;
            v["choices"][0]["message"]["content"]
                .as_str()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "OpenAI-compat returned empty text".to_owned())
        }
    }
}

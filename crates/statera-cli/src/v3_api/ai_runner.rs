//! Safe, draft-only BYO-AI runner bounded by `AgentGate`.
//!
//! Runs strictly on the user's own signed-in CLI (`claude`, `gemini`, `codex`), local `Ollama`,
//! or BYO API key (`Anthropic`, `Gemini`, `OpenAI`-compatible) read from the `0600` external vault.
//! Never sends external messages or mutates the accounting ledger.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use statera_store::connectors_store::{
    ServiceConnectorStatusRow, read_connector_secret_0600, resolve_cli_path_on_host,
};
use statera_store::ops_pulse::OpsLivePulse;

#[derive(Debug, Serialize)]
pub struct ServiceProbeResult {
    pub ok: bool,
    pub slug: String,
    pub check_kind: String,
    pub latency_ms: u64,
    pub summary: String,
    pub detail: String,
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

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
    let bin = svc.manifest.cli_binary.clone();
    let Some(resolved) = resolve_cli_path_on_host(&bin) else {
        return Err(format!("CLI '{bin}' not installed on this host"));
    };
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
            Command::new(&resolved)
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

/// Live 1-click connection health probe for any swappable AI or external service connector.
pub async fn probe_service_connector(
    vault_dir: &Path,
    company_id: u64,
    svc: &ServiceConnectorStatusRow,
) -> ServiceProbeResult {
    let started = Instant::now();
    let slug = svc.manifest.slug.clone();
    let elapsed = || u64::try_from(started.elapsed().as_millis()).unwrap_or(0);

    match svc.manifest.category.as_str() {
        "ai_cli" => {
            let Some(resolved) = resolve_cli_path_on_host(&svc.manifest.cli_binary) else {
                return ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "host_cli".to_owned(),
                    latency_ms: elapsed(),
                    summary: format!("CLI '{}' not found on host PATH", svc.manifest.cli_binary),
                    detail: "Install the CLI on this machine and sign in with your own subscription, then click Test again.".to_owned(),
                };
            };
            let res = tokio::time::timeout(
                PROBE_TIMEOUT,
                tokio::task::spawn_blocking(move || {
                    Command::new(&resolved)
                        .arg("--version")
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .output()
                }),
            )
            .await;
            match res {
                Ok(Ok(Ok(out))) if out.status.success() => {
                    let ver = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                    let detail = if ver.is_empty() {
                        String::from_utf8_lossy(&out.stderr).trim().to_owned()
                    } else {
                        ver
                    };
                    ServiceProbeResult {
                        ok: true,
                        slug,
                        check_kind: "host_cli".to_owned(),
                        latency_ms: elapsed(),
                        summary: format!("Host CLI '{}' ready", svc.manifest.cli_binary),
                        detail,
                    }
                }
                _ => ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "host_cli".to_owned(),
                    latency_ms: elapsed(),
                    summary: format!("CLI '{}' found but --version probe failed", svc.manifest.cli_binary),
                    detail: "Check executable permissions or run it once interactively to finish login.".to_owned(),
                },
            }
        }
        "ai_local" => {
            let base = if svc.manifest.endpoint_url.is_empty() {
                "http://127.0.0.1:11434"
            } else {
                svc.manifest
                    .endpoint_url
                    .split("/api/")
                    .next()
                    .unwrap_or("http://127.0.0.1:11434")
            };
            let tags_url = format!("{}/api/tags", base.trim_end_matches('/'));
            let Ok(client) = reqwest::Client::builder().timeout(PROBE_TIMEOUT).build() else {
                return ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "local_http".to_owned(),
                    latency_ms: elapsed(),
                    summary: "HTTP client init failed".to_owned(),
                    detail: String::new(),
                };
            };
            match client.get(&tags_url).send().await {
                Ok(r) if r.status().is_success() => {
                    let v: Value = r.json().await.unwrap_or_default();
                    let names: Vec<String> = v["models"]
                        .as_array()
                        .map_or_default(|arr| {
                            arr.iter()
                                .filter_map(|m| m["name"].as_str().map(str::to_owned))
                                .take(5)
                                .collect()
                        });
                    ServiceProbeResult {
                        ok: true,
                        slug,
                        check_kind: "local_http".to_owned(),
                        latency_ms: elapsed(),
                        summary: format!("Local Ollama reachable ({} model(s))", names.len()),
                        detail: if names.is_empty() {
                            "Ollama is up (no models pulled yet; run `ollama pull qwen2.5:7b`).".to_owned()
                        } else {
                            format!("Models: {}", names.join(", "))
                        },
                    }
                }
                Err(e) => ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "local_http".to_owned(),
                    latency_ms: elapsed(),
                    summary: format!("Ollama not listening at {tags_url}"),
                    detail: e.to_string(),
                },
                Ok(r) => ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "local_http".to_owned(),
                    latency_ms: elapsed(),
                    summary: format!("Ollama returned HTTP {}", r.status()),
                    detail: tags_url,
                },
            }
        }
        _ => {
            let has_vault = read_connector_secret_0600(vault_dir, company_id, &slug).is_some();
            if svc.manifest.auth_mode == "usb_hardware" {
                let cfg: Value = serde_json::from_str(&svc.config_public_json).unwrap_or_default();
                let mp = cfg["mount_path"].as_str().unwrap_or("/mnt/tse");
                let exists = Path::new(mp).exists();
                return ServiceProbeResult {
                    ok: exists,
                    slug,
                    check_kind: "usb_mount".to_owned(),
                    latency_ms: elapsed(),
                    summary: if exists {
                        format!("USB TSE mount '{mp}' present")
                    } else {
                        format!("USB TSE mount '{mp}' not mounted")
                    },
                    detail: "Plug in the Swissbit USB TSE stick or set mount_path in connector config.".to_owned(),
                };
            }
            if !has_vault && svc.manifest.auth_mode != "local_no_auth" {
                return ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "vault_0600".to_owned(),
                    latency_ms: elapsed(),
                    summary: "No secret saved in 0600 vault yet".to_owned(),
                    detail: "Click Plug Key / Plug In and save your own credential (never stored in SQLite).".to_owned(),
                };
            }
            if (svc.manifest.endpoint_url.starts_with("https://")
                || svc.manifest.endpoint_url.starts_with("http://127.0.0.1"))
                && let Ok(client) = reqwest::Client::builder().timeout(PROBE_TIMEOUT).build()
            {
                match client.head(&svc.manifest.endpoint_url).send().await {
                    Ok(r) => {
                        return ServiceProbeResult {
                            ok: true,
                            slug,
                            check_kind: "vault_and_tls".to_owned(),
                            latency_ms: elapsed(),
                            summary: format!(
                                "0600 vault key present · endpoint reachable (HTTP {})",
                                r.status().as_u16()
                            ),
                            detail: svc.manifest.endpoint_url.clone(),
                        };
                    }
                    Err(e) => {
                        return ServiceProbeResult {
                            ok: false,
                            slug,
                            check_kind: "vault_and_tls".to_owned(),
                            latency_ms: elapsed(),
                            summary: "0600 vault key present, but endpoint unreachable".to_owned(),
                            detail: format!("{}: {e}", svc.manifest.endpoint_url),
                        };
                    }
                }
            }
            ServiceProbeResult {
                ok: true,
                slug,
                check_kind: "vault_0600".to_owned(),
                latency_ms: elapsed(),
                summary: "0600 external vault credential verified present".to_owned(),
                detail: "Ready for live transport dispatch.".to_owned(),
            }
        }
    }
}

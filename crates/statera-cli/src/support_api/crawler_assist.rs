//! SSRF-hardened (`EgressPolicy::PublicHttps`) HTML URL crawler, optional local `Ollama`
//! embedding fetcher, and grounded Human Agent Assist (`draft_reply` | `suggest_replies` | `internal_note`).

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::support_desk::KbEvidenceSnippet;
use statera_store::connectors_store::ServiceConnectorStatusRow;

use crate::egress::{EgressPolicy, pqc_client_for_url};
use crate::v3_api::ai_runner::run_byo_ai_draft;
use crate::web::AppState;

const CRAWL_TIMEOUT: Duration = Duration::from_secs(10);
const EMBED_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_CRAWL_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentAssistOutcome {
    pub mode: String,
    pub provider: String,
    pub draft: String,
    pub suggestions: Vec<String>,
    pub citations: Vec<KbEvidenceSnippet>,
}

/// Optional local `Ollama` embedding vector (returns `None` cleanly if `Ollama` is offline).
pub async fn try_ollama_embedding(
    active_ollama: Option<&ServiceConnectorStatusRow>,
    text: &str,
) -> Option<(String, Vec<f32>)> {
    let svc = active_ollama?;
    let base = if svc.manifest.endpoint_url.is_empty() {
        "http://127.0.0.1:11434"
    } else {
        svc.manifest
            .endpoint_url
            .trim_end_matches("/api/generate")
            .trim_end_matches('/')
    };
    let url = format!("{base}/api/embeddings");
    let model = "nomic-embed-text";
    let (client, parsed) = pqc_client_for_url(&url, EgressPolicy::LoopbackOnly, EMBED_TIMEOUT)
        .await
        .ok()?;
    let resp = client
        .post(parsed)
        .json(&json!({ "model": model, "prompt": text.chars().take(1500).collect::<String>() }))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = crate::egress::read_response_json_capped(resp, 2 * 1024 * 1024, "Ollama embedding").await.ok()?;
    let arr = val.get("embedding")?.as_array()?;
    let mut vec = Vec::with_capacity(arr.len());
    for v in arr {
        #[expect(clippy::cast_possible_truncation, clippy::as_conversions, reason = "JSON f64 embedding element to f32")]
        vec.push(v.as_f64()? as f32);
    }
    if vec.is_empty() {
        None
    } else {
        Some((model.to_owned(), vec))
    }
}

/// SSRF-hardened (`EgressPolicy::PublicHttps`, pinned DNS, no redirects) URL crawler -> `(title, clean_text)`.
pub async fn crawl_public_url_to_text(url: &str) -> Result<(String, String), String> {
    let (client, parsed) = pqc_client_for_url(url, EgressPolicy::PublicHttps, CRAWL_TIMEOUT).await?;
    let mut resp = client
        .get(parsed)
        .header("user-agent", "Statera-SupportDesk-Crawler/1.0")
        .send()
        .await
        .map_err(|e| format!("Crawl fetch failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Target URL returned HTTP {}", resp.status()));
    }
    let mut buf = Vec::with_capacity(8_192);
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Read response body: {e}"))? {
        let remaining = MAX_CRAWL_BYTES.saturating_sub(buf.len());
        if remaining == 0 {
            break;
        }
        let take = chunk.len().min(remaining);
        buf.extend_from_slice(&chunk[..take]);
        if buf.len() >= MAX_CRAWL_BYTES {
            break;
        }
    }
    let html = String::from_utf8_lossy(&buf);
    let title = extract_html_title(&html).unwrap_or_else(|| url.to_owned());
    let text = strip_html_to_plain(&html);
    if text.trim().is_empty() {
        return Err("Crawled page contained no extractable text".to_owned());
    }
    Ok((title, text))
}

fn extract_html_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let after_open = html[start..].find('>')? + start + 1;
    let end = lower[after_open..].find("</title>")? + after_open;
    let raw = html[after_open..end].trim();
    if raw.is_empty() {
        None
    } else {
        Some(raw.chars().take(140).collect())
    }
}

fn strip_html_to_plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut skip_block: Option<&'static str> = None;
    let bytes = html.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        let rest = &html[i..];
        let lower_prefix: String = rest.chars().take(10).collect::<String>().to_ascii_lowercase();
        if let Some(end_tag) = skip_block {
            if lower_prefix.starts_with(end_tag) {
                skip_block = None;
                i += end_tag.len();
                continue;
            }
            i += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        if lower_prefix.starts_with("<script") {
            skip_block = Some("</script>");
            i += 7;
            continue;
        }
        if lower_prefix.starts_with("<style") {
            skip_block = Some("</style>");
            i += 6;
            continue;
        }
        let ch = rest.chars().next().unwrap_or(' ');
        if ch == '<' {
            in_tag = true;
            out.push(' ');
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Human Agent Assist for Unified Inbox & Support Tickets (`draft_reply` | `suggest_replies` | `internal_note`).
pub async fn run_human_agent_assist(
    st: &AppState,
    vault_dir: &Path,
    company_id: CompanyId,
    mode: &str,
    contact_name: &str,
    latest_message: &str,
    channel: &str,
) -> AgentAssistOutcome {
    let hits = st
        .pool
        .read(|db| {
            if !db.is_module_enabled(company_id, "support-desk")? {
                return Ok(Vec::new());
            }
            db.search_support_kb_contextual(company_id, latest_message, None, None, 3)
        })
        .unwrap_or_default();
    let active_svc = st
        .pool
        .read(|db| db.list_service_connectors_status(company_id))
        .unwrap_or_default();
    let primary_ai = active_svc
        .iter()
        .find(|s| s.installed && s.is_active_default && matches!(s.manifest.category.as_str(), "ai_cli" | "ai_local" | "ai_api"))
        .or_else(|| active_svc.iter().find(|s| s.installed && matches!(s.manifest.category.as_str(), "ai_cli" | "ai_local" | "ai_api")));
    let kb_pairs: Vec<(String, String)> =
        hits.iter().map(|h| (h.title.clone(), h.snippet.clone())).collect();
    let kb_hint = hits.first().map_or_else(String::new, |h| {
        format!(
            " ({}: {})",
            h.title,
            h.snippet.chars().take(180).collect::<String>()
        )
    });

    let prof = st.pool.read(|db| db.list_company_modules(company_id).map(|m| m.active_profile)).ok().flatten();
    let is_hosp = prof.as_deref().is_some_and(|p| p.contains("hospitality") || p.contains("dining") || p.contains("kitchen"));
    let (slot_noun, contact_lbl, action_lbl) = if is_hosp {
        ("einen Tisch oder Termin", "Gast", "Tisch/Angebot")
    } else {
        ("einen Termin", "Kontakt", "Anfrage/Aufgabe")
    };
    let suggestions = vec![
        format!(
            "Hallo {contact_name}, vielen Dank für Ihre Nachricht!{} Geben Sie uns gern Bescheid, falls wir direkt {slot_noun} für Sie reservieren sollen.",
            if kb_hint.is_empty() {
                String::new()
            } else {
                format!(" Zu Ihrer Frage:{kb_hint}")
            }
        ),
        format!(
            "Guten Tag {contact_name}, sehr gern kümmern wir uns persönlich darum. Wann passt Ihnen ein kurzes Telefonat oder ein gemeinsamer Termin?"
        ),
        format!(
            "Vielen Dank, {contact_name}! Wir haben Ihr Anliegen notiert und melden uns heute noch mit allen Details zurück."
        ),
    ];

    let default_draft = match mode {
        "internal_note" => format!(
            "[AI Handoff Note · {}] {contact_lbl}: {contact_name}\nKernanliegen: \"{}\"\nPassende KB-Quelle: {}\nEmpfohlener nächster Schritt: Persönlich bestätigen und ggf. {action_lbl} im System aktualisieren.",
            channel.to_uppercase(),
            latest_message.trim(),
            hits.first()
                .map_or("Keine direkte FAQ-Quelle — ggf. als FAQ anlegen", |h| h.title.as_str()),
        ),
        _ => suggestions[0].clone(),
    };

    if let Some(svc) = primary_ai
        && let Ok(pulse) = st.pool.read(|db| db.compute_ops_live_pulse(company_id))
    {
        let prompt = format!(
            "Mode: {mode}. Channel: {channel}. Contact: {contact_name}. Message: {latest_message}. Be concise and warm."
        );
        let outcome = run_byo_ai_draft(
            vault_dir,
            company_id,
            Some(svc),
            prof.as_deref(),
            "inbox_reply",
            &prompt,
            &pulse,
            &kb_pairs,
        )
        .await;
        if outcome.mode != "local_deterministic_fallback" {
            return AgentAssistOutcome {
                mode: mode.to_owned(),
                provider: outcome.provider,
                draft: outcome.draft,
                suggestions,
                citations: hits,
            };
        }
    }

    AgentAssistOutcome {
        mode: mode.to_owned(),
        provider: "Statera Grounded Assist Engine".to_owned(),
        draft: default_draft,
        suggestions,
        citations: hits,
    }
}

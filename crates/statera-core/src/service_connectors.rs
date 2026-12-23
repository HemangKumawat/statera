//! Swappable External Service & BYO-AI Connectors (`service-driver/1`).
//!
//! Covers AI subscription CLIs (`claude`, `gemini`, `codex`, `cursor-agent`), local `Ollama`,
//! BYO AI APIs (`Anthropic`, `Gemini`, `OpenAI-compatible`), Payments (`Stripe`, `Mollie`, `ZVT`),
//! German Fiscal TSE (`Fiskaly`, `Swissbit`), Messaging (`SMTP/IMAP`, `OpenWA`, `Sipgate`), and
//! Calendars (`CalDAV`). Every connector is a clean TOML mini-module in `cartridges/services/`
//! that can be auto-downloaded from `GitHub` with HTTPS-only + optional `ML-DSA-65` verification.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceConnectorManifest {
    pub slug: String,
    pub name: String,
    pub category: String, // "ai_cli" | "ai_api" | "ai_local" | "payments" | "tse" | "messaging" | "calendar"
    pub auth_mode: String, // "cli_login" | "api_key" | "local_no_auth" | "smtp_credentials" | "usb_hardware"
    pub version: String,
    #[serde(default)]
    pub cli_binary: String,
    #[serde(default)]
    pub endpoint_url: String,
    #[serde(default)]
    pub default_model: String,
    #[serde(default)]
    pub config_fields: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub github_path: String,
}

/// Validate a downloaded or custom service connector manifest.
/// Allows localhost ONLY for `ai_local` / `messaging` self-hosted gateways (`Ollama`, `OpenWA`),
/// and strictly enforces `https://` for every remote cloud endpoint.
fn is_strict_local_or_tailscale_url(u: &str) -> bool {
    let rest = if u.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://")) {
        &u[7..]
    } else if u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        &u[8..]
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port_opt) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else { return false };
        let port = if tail.is_empty() { None } else if let Some(p) = tail.strip_prefix(':') { Some(p) } else { return false };
        (ipv6, port)
    } else {
        authority.split_once(':').map_or((authority, None), |(h, p)| (h, Some(p)))
    };
    if let Some(p) = port_opt && (p.is_empty() || p.parse::<u16>().is_err()) {
        return false;
    }
    if host == "127.0.0.1" || host == "::1" || host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::Ipv4Addr>()
        .is_ok_and(|ip| ip.octets()[0] == 100 && (ip.octets()[1] & 0xC0) == 64)
}

pub fn validate_service_manifest(m: &ServiceConnectorManifest) -> Result<(), String> {
    if m.slug.trim().is_empty()
        || !m
            .slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("Service slug must contain only [a-z0-9-]".to_owned());
    }
    if m.name.trim().is_empty() {
        return Err("Service name is required".to_owned());
    }
    let u = m.endpoint_url.trim();
    if !u.is_empty() {
        let local_allowed = m.category == "ai_local" || m.slug == "openwa-whatsapp";
        if local_allowed && is_strict_local_or_tailscale_url(u) {
            // Permitted loopback / Tailscale self-hosted gateway (http or https)
        } else if u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
            let norm = format!("https://{}", &u[8..]);
            crate::delivery::validate_custom_delivery_endpoint(&norm)
                .map_err(|e| format!("endpoint_url '{u}' failed SSRF validation: {e}"))?;
        } else {
            return Err(format!(
                "endpoint_url '{u}' must use strict https:// (http(s)://127.0.0.1, [::1], or Tailscale 100.64/10 only for Ollama/OpenWA)"
            ));
        }
    }
    if !m.cli_binary.is_empty()
        && !m
            .cli_binary
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("cli_binary must be a bare executable name (no path separators or shell chars)".to_owned());
    }
    Ok(())
}

#[expect(clippy::too_many_arguments, reason = "compact static service catalog builder")]
fn svc(
    slug: &str,
    name: &str,
    category: &str,
    auth_mode: &str,
    cli_binary: &str,
    endpoint_url: &str,
    default_model: &str,
    fields: &[&str],
    notes: &str,
) -> ServiceConnectorManifest {
    ServiceConnectorManifest {
        slug: slug.to_owned(),
        name: name.to_owned(),
        category: category.to_owned(),
        auth_mode: auth_mode.to_owned(),
        version: "1.0.0".to_owned(),
        cli_binary: cli_binary.to_owned(),
        endpoint_url: endpoint_url.to_owned(),
        default_model: default_model.to_owned(),
        config_fields: fields.iter().map(|s| (*s).to_owned()).collect(),
        notes: notes.to_owned(),
        github_path: format!("cartridges/services/{slug}/service.toml"),
    }
}

/// Built-in catalog of 16 swappable service & BYO-AI mini-modules (matching `cartridges/services/*/service.toml`).
pub fn builtin_service_connectors() -> Vec<ServiceConnectorManifest> {
    vec![
        svc(
            "ai-claude-cli",
            "Claude Code CLI (Your Subscription)",
            "ai_cli",
            "cli_login",
            "claude",
            "",
            "sonnet",
            &["model"],
            "Runs on your own signed-in `claude` CLI login ($0 extra API fees). Draft-only bounded by Statera's agent safety guard.",
        ),
        svc(
            "ai-gemini-cli",
            "Gemini CLI (Your Google Subscription)",
            "ai_cli",
            "cli_login",
            "gemini",
            "",
            "gemini-2.5-pro",
            &["model"],
            "Runs on your own signed-in `gemini` CLI login ($0 extra API fees). Draft-only bounded by Statera's agent safety guard.",
        ),
        svc(
            "ai-codex-cli",
            "OpenAI Codex CLI (Your ChatGPT Login)",
            "ai_cli",
            "cli_login",
            "codex",
            "",
            "o4-mini",
            &["model"],
            "Runs on your own signed-in `codex` CLI login. Draft-only bounded by Statera's agent safety guard.",
        ),
        svc(
            "ai-ollama-local",
            "Ollama Local LLM (100% DSGVO On-Prem)",
            "ai_local",
            "local_no_auth",
            "ollama",
            "http://127.0.0.1:11434/api/generate",
            "qwen2.5:7b",
            &["endpoint_url", "model"],
            "Zero cloud egress — runs locally on your own GPU or CPU for total DSGVO data residency.",
        ),
        svc(
            "ai-anthropic-api",
            "Anthropic Claude API (BYO Key)",
            "ai_api",
            "api_key",
            "",
            "https://api.anthropic.com/v1/messages",
            "claude-sonnet-4-20250514",
            &["api_key", "model"],
            "Plug in your own Anthropic API key (stored in 0600 vault file, never plaintext SQLite).",
        ),
        svc(
            "ai-gemini-api",
            "Google Gemini API (BYO Key)",
            "ai_api",
            "api_key",
            "",
            "https://generativelanguage.googleapis.com/v1beta",
            "gemini-2.5-flash",
            &["api_key", "model"],
            "Plug in your own Google AI Studio / Gemini API key.",
        ),
        svc(
            "ai-openai-compat",
            "OpenAI / OpenRouter / Grok API (BYO Key)",
            "ai_api",
            "api_key",
            "",
            "https://api.openai.com/v1/chat/completions",
            "gpt-4.1-mini",
            &["api_key", "endpoint_url", "model"],
            "Works with OpenAI, OpenRouter, xAI Grok, Mistral, or any self-hosted vLLM endpoint.",
        ),
        svc(
            "pay-stripe",
            "Stripe Payments & Webhooks",
            "payments",
            "api_key",
            "",
            "https://api.stripe.com/v1",
            "",
            &["api_key", "webhook_secret"],
            "Card, Apple Pay, SEPA Instant & 0%-platform-fee event ticket checkout with HMAC webhook verification.",
        ),
        svc(
            "pay-mollie",
            "Mollie EU Payments (SEPA / Giropay / Klarna)",
            "payments",
            "api_key",
            "",
            "https://api.mollie.com/v2",
            "",
            &["api_key", "webhook_secret"],
            "European payment rail ideal for German/DACH online payments, invoices, vouchers, and event ticketing.",
        ),
        svc(
            "tse-fiskaly-v2",
            "Fiskaly Cloud TSE v2 (BSI KassenSichV)",
            "tse",
            "api_key",
            "",
            "https://kassensichv-middleware.fiskaly.com/api/v2",
            "",
            &["api_key", "api_secret", "tss_id"],
            "BSI-certified German Cloud TSE per Kasse with DSFinV-K export.",
        ),
        svc(
            "tse-swissbit-usb",
            "Swissbit USB Hardware TSE (Local Offline)",
            "tse",
            "usb_hardware",
            "",
            "",
            "",
            &["mount_path", "admin_pin"],
            "100% offline USB TSE stick for edge registers — works even when internet drops.",
        ),
        svc(
            "msg-smtp-imap",
            "Native TLS 1.3 SMTP / IMAP Mail",
            "messaging",
            "smtp_credentials",
            "",
            "",
            "",
            &["smtp_host", "smtp_port", "imap_host", "username", "password"],
            "Connect any German mail hoster (IONOS, Strato, All-Inkl, Mailbox.org, Gmail App Password).",
        ),
        svc(
            "msg-gmail-xoauth2",
            "Gmail Workspace & Personal Mail (App Password / TLS 1.3)",
            "messaging",
            "smtp_credentials",
            "",
            "https://gmail.googleapis.com/gmail/v1",
            "",
            &["email_address", "app_password"],
            "First-class Gmail / Google Workspace connector over TLS 1.3 IMAP/SMTP using a Google App Password (sealed in 0600 encrypted vault).",
        ),
        svc(
            "openwa-whatsapp",
            "Self-Hosted WhatsApp Gateway (OpenWA)",
            "messaging",
            "api_key",
            "",
            "http://127.0.0.1:2785/api",
            "",
            &["endpoint_url", "api_key", "session_name"],
            "Unified WhatsApp Business & personal inbox with DSGVO DND + quiet hours enforcement.",
        ),
        svc(
            "msg-sipgate-de",
            "Sipgate DE SIP / IVR / Missed-Call Text-Back",
            "messaging",
            "api_key",
            "",
            "https://api.sipgate.com/v2",
            "",
            &["token_id", "api_key", "caller_id"],
            "German business telephony with automatic 1-per-call missed-call WhatsApp/SMS text-back.",
        ),
        svc(
            "cal-caldav",
            "2-Way CalDAV Calendar Sync",
            "calendar",
            "smtp_credentials",
            "",
            "",
            "",
            &["caldav_url", "username", "password"],
            "2-way sync with Nextcloud, Apple iCloud, Baikal, or Fastmail calendars.",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_manifest_enforces_https_and_safe_cli_names() {
        for m in builtin_service_connectors() {
            assert!(validate_service_manifest(&m).is_ok(), "failed: {}", m.slug);
        }
        let mut bad = builtin_service_connectors()[0].clone();
        bad.cli_binary = "claude; rm -rf /".to_owned();
        assert!(validate_service_manifest(&bad).is_err());

        let mut bad_http = builtin_service_connectors()[4].clone();
        bad_http.endpoint_url = "http://api.anthropic.com/v1/messages".to_owned();
        assert!(validate_service_manifest(&bad_http).is_err());

        let mut bad_loopback = builtin_service_connectors()[3].clone();
        bad_loopback.endpoint_url = "http://127.0.0.1.attacker.example/api".to_owned();
        assert!(validate_service_manifest(&bad_loopback).is_err());
        bad_loopback.endpoint_url = "http://127.0.0.1@169.254.169.254/latest".to_owned();
        assert!(validate_service_manifest(&bad_loopback).is_err());
    }
}

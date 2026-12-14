//! Live 1-click connection health probe for swappable AI & external service connectors.
//!
//! Enforces strict AI CLI allow-listing (`claude`, `gemini`, `codex`), `kill_on_drop(true)`
//! subprocess cleanup, `TLS 1.3 X25519MLKEM768` + SSRF egress validation, and safe USB TSE mount prefixes.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use statera_store::connectors_store::{
    ServiceConnectorStatusRow, read_connector_secret_0600, resolve_cli_path_on_host,
};

use crate::egress::{EgressPolicy, pqc_client_for_url};

pub const ALLOWED_AI_CLIS: [&str; 3] = ["claude", "gemini", "codex"];
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Serialize)]
pub struct ServiceProbeResult {
    pub ok: bool,
    pub slug: String,
    pub check_kind: String,
    pub latency_ms: u64,
    pub summary: String,
    pub detail: String,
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
        "ai_cli" => probe_cli(svc, slug, elapsed).await,
        "ai_local" => probe_local_ollama(svc, slug, elapsed).await,
        _ => probe_vault_or_http(vault_dir, company_id, svc, slug, elapsed).await,
    }
}

async fn probe_cli(
    svc: &ServiceConnectorStatusRow,
    slug: String,
    elapsed: impl Fn() -> u64,
) -> ServiceProbeResult {
    if !ALLOWED_AI_CLIS.contains(&svc.manifest.cli_binary.as_str()) {
        return ServiceProbeResult {
            ok: false,
            slug,
            check_kind: "host_cli".to_owned(),
            latency_ms: elapsed(),
            summary: format!("CLI '{}' is not in the AI CLI allow-list", svc.manifest.cli_binary),
            detail: "Allowed CLIs: claude, gemini, codex.".to_owned(),
        };
    }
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
    let child = match tokio::process::Command::new(&resolved)
        .arg("--version")
        .env("DISABLE_AUTOUPDATER", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return ServiceProbeResult {
                ok: false,
                slug,
                check_kind: "host_cli".to_owned(),
                latency_ms: elapsed(),
                summary: format!("CLI '{}' launch failed", svc.manifest.cli_binary),
                detail: e.to_string(),
            };
        }
    };
    match tokio::time::timeout(PROBE_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(out)) if out.status.success() => {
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
            summary: format!("CLI '{}' --version probe failed or timed out", svc.manifest.cli_binary),
            detail: "Check executable permissions or run it once interactively to finish login.".to_owned(),
        },
    }
}

async fn probe_local_ollama(
    svc: &ServiceConnectorStatusRow,
    slug: String,
    elapsed: impl Fn() -> u64,
) -> ServiceProbeResult {
    let custom_url = serde_json::from_str::<Value>(&svc.config_public_json)
        .ok()
        .and_then(|v| v.get("target").and_then(Value::as_str).map(str::trim).map(ToOwned::to_owned))
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"));
    let base = if let Some(ref u) = custom_url {
        u.split("/api/").next().unwrap_or("http://127.0.0.1:11434")
    } else if svc.manifest.endpoint_url.is_empty() {
        "http://127.0.0.1:11434"
    } else {
        svc.manifest
            .endpoint_url
            .split("/api/")
            .next()
            .unwrap_or("http://127.0.0.1:11434")
    };
    let tags_url = format!("{}/api/tags", base.trim_end_matches('/'));
    let Ok((client, parsed)) =
        pqc_client_for_url(&tags_url, EgressPolicy::ConnectorOrLocal, PROBE_TIMEOUT).await
    else {
        return ServiceProbeResult {
            ok: false,
            slug,
            check_kind: "local_http".to_owned(),
            latency_ms: elapsed(),
            summary: "Ollama endpoint must be loopback (or in STATERA_EGRESS_ALLOW)".to_owned(),
            detail: tags_url,
        };
    };
    match client.get(parsed).send().await {
        Ok(r) if r.status().is_success() => {
            let v: Value = r.json().await.unwrap_or_default();
            let names: Vec<String> = v["models"].as_array().map_or_else(Vec::new, |arr| {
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

async fn probe_vault_or_http(
    vault_dir: &Path,
    company_id: u64,
    svc: &ServiceConnectorStatusRow,
    slug: String,
    elapsed: impl Fn() -> u64,
) -> ServiceProbeResult {
    let has_vault = read_connector_secret_0600(vault_dir, company_id, &slug).is_some();
    if svc.manifest.auth_mode == "usb_hardware" {
        let cfg: Value = serde_json::from_str(&svc.config_public_json).unwrap_or_default();
        let mp = cfg["mount_path"].as_str().unwrap_or("/mnt/tse");
        let allowed_prefix = mp.starts_with("/mnt/")
            || mp.starts_with("/media/")
            || mp.starts_with("/run/media/");
        if !allowed_prefix || mp.contains("..") {
            return ServiceProbeResult {
                ok: false,
                slug,
                check_kind: "usb_mount".to_owned(),
                latency_ms: elapsed(),
                summary: "USB TSE mount_path must live under /mnt, /media, or /run/media".to_owned(),
                detail: mp.to_owned(),
            };
        }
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
            check_kind: "pq_vault".to_owned(),
            latency_ms: elapsed(),
            summary: "No secret saved in PQ vault yet".to_owned(),
            detail: "Click Plug Key / Plug In and save your own credential (ML-KEM-1024 + X25519 sealed, never in SQLite).".to_owned(),
        };
    }
    if !svc.manifest.endpoint_url.is_empty()
        && let Ok((client, parsed)) = pqc_client_for_url(
            &svc.manifest.endpoint_url,
            EgressPolicy::ConnectorOrLocal,
            PROBE_TIMEOUT,
        )
        .await
    {
        match client.head(parsed).send().await {
            Ok(r) => {
                let status_u16 = r.status().as_u16();
                return ServiceProbeResult {
                    ok: status_u16 < 500,
                    slug,
                    check_kind: "pq_vault_and_tls13".to_owned(),
                    latency_ms: elapsed(),
                    summary: format!(
                        "PQ vault key present · endpoint HTTP {status_u16} (TLS 1.3 X25519MLKEM768)"
                    ),
                    detail: svc.manifest.endpoint_url.clone(),
                };
            }
            Err(e) => {
                return ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "pq_vault_and_tls13".to_owned(),
                    latency_ms: elapsed(),
                    summary: "PQ vault key present, but endpoint unreachable".to_owned(),
                    detail: format!("{}: {e}", svc.manifest.endpoint_url),
                };
            }
        }
    }
    ServiceProbeResult {
        ok: true,
        slug,
        check_kind: "pq_vault".to_owned(),
        latency_ms: elapsed(),
        summary: "PQ-sealed external vault credential verified present".to_owned(),
        detail: "Ready for live transport dispatch.".to_owned(),
    }
}

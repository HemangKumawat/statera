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
use tokio::io::AsyncReadExt as _;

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
    let Ok(_slot) = super::ai_runner::AI_CLI_SLOTS.acquire().await else {
        return ServiceProbeResult {
            ok: false, slug, check_kind: "host_cli".to_owned(), latency_ms: elapsed(),
            summary: format!("CLI '{}' probe semaphore closed", svc.manifest.cli_binary),
            detail: "internal concurrency limiter unavailable".to_owned(),
        };
    };
    let scratch_guard = match super::ai_runner::create_scratch_dir_prefixed("statera-probe") {
        Ok(g) => g,
        Err(detail) => {
            return ServiceProbeResult {
                ok: false, slug, check_kind: "host_cli".to_owned(), latency_ms: elapsed(),
                summary: format!("CLI '{}' scratch init failed", svc.manifest.cli_binary),
                detail,
            };
        }
    };
    let mut cmd = tokio::process::Command::new(&resolved);
    cmd.env_clear()
        .arg("--version")
        .env("DISABLE_AUTOUPDATER", "1")
        .env("NO_COLOR", "1")
        .current_dir(&scratch_guard.0);
    for safe_key in ["PATH", "HOME", "USER", "LANG", "LC_ALL", "TERM", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        if let Ok(val) = std::env::var(safe_key) {
            cmd.env(safe_key, val);
        }
    }
    let mut child = match cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return ServiceProbeResult {
                ok: false, slug, check_kind: "host_cli".to_owned(), latency_ms: elapsed(),
                summary: format!("CLI '{}' launch failed", svc.manifest.cli_binary),
                detail: e.to_string(),
            };
        }
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let run_fut = async {
        let mut out_buf = Vec::new();
        let mut err_buf = Vec::new();
        let read_out = async {
            if let Some(s) = stdout {
                let mut lim = s.take(8192);
                let _ = lim.read_to_end(&mut out_buf).await;
                let mut rest = lim.into_inner();
                let _ = tokio::io::copy(&mut rest, &mut tokio::io::sink()).await;
            }
        };
        let read_err = async {
            if let Some(s) = stderr {
                let mut lim = s.take(8192);
                let _ = lim.read_to_end(&mut err_buf).await;
                let mut rest = lim.into_inner();
                let _ = tokio::io::copy(&mut rest, &mut tokio::io::sink()).await;
            }
        };
        let ((), (), status) = tokio::join!(read_out, read_err, child.wait());
        (status, out_buf, err_buf)
    };
    let res = tokio::time::timeout(PROBE_TIMEOUT, run_fut).await;
    drop(scratch_guard);
    match res {
        Ok((Ok(status), out_buf, err_buf)) if status.success() => {
            let ver = String::from_utf8_lossy(&out_buf).trim().to_owned();
            let detail = if ver.is_empty() {
                String::from_utf8_lossy(&err_buf).trim().to_owned()
            } else {
                ver
            };
            ServiceProbeResult {
                ok: true, slug, check_kind: "host_cli".to_owned(), latency_ms: elapsed(),
                summary: format!("Host CLI '{}' ready", svc.manifest.cli_binary),
                detail,
            }
        }
        _ => ServiceProbeResult {
            ok: false, slug, check_kind: "host_cli".to_owned(), latency_ms: elapsed(),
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
        .and_then(|v| {
            ["endpoint_url", "base_url", "url", "target"]
                .iter()
                .filter_map(|k| v.get(*k).and_then(Value::as_str).map(str::trim))
                .find(|s| {
                    let lc = s.to_ascii_lowercase();
                    lc.starts_with("http://") || lc.starts_with("https://")
                })
                .map(ToOwned::to_owned)
        });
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
        pqc_client_for_url(&tags_url, EgressPolicy::LoopbackOnly, PROBE_TIMEOUT).await
    else {
        return ServiceProbeResult {
            ok: false,
            slug,
            check_kind: "local_http".to_owned(),
            latency_ms: elapsed(),
            summary: "Ollama endpoint must be loopback (127.0.0.1 / localhost / ::1)".to_owned(),
            detail: tags_url,
        };
    };
    match client.get(parsed).send().await {
        Ok(r) if r.status().is_success() => {
            let v: Value = crate::egress::read_response_json_capped(r, 1024 * 1024, "Ollama tags").await.unwrap_or_default();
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
            check_kind: "encrypted_vault".to_owned(),
            latency_ms: elapsed(),
            summary: "No secret saved in encrypted store yet".to_owned(),
            detail: "Click Plug Key / Plug In and save your own credential (sealed locally on disk, never in SQLite).".to_owned(),
        };
    }
    let probe_policy = if svc.manifest.auth_mode == "local_no_auth"
        || svc.manifest.category == "ai_local"
        || svc.manifest.slug == "openwa-whatsapp"
    {
        EgressPolicy::ConnectorOrLocal
    } else {
        EgressPolicy::PublicHttps
    };
    let probe_url = if svc.manifest.slug == "openwa-whatsapp" {
        serde_json::from_str::<Value>(&svc.config_public_json)
            .ok()
            .and_then(|v| {
                ["endpoint_url", "base_url", "url", "target"]
                    .iter()
                    .filter_map(|k| v.get(*k).and_then(Value::as_str).map(str::trim))
                    .find(|s| {
                        let lc = s.to_ascii_lowercase();
                        lc.starts_with("http://") || lc.starts_with("https://")
                    })
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| svc.manifest.endpoint_url.clone())
    } else {
        svc.manifest.endpoint_url.clone()
    };
    if !probe_url.is_empty() {
        let (client, parsed) = match pqc_client_for_url(&probe_url, probe_policy, PROBE_TIMEOUT).await {
            Ok(v) => v,
            Err(e) => {
                return ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "egress_policy".to_owned(),
                    latency_ms: elapsed(),
                    summary: "Endpoint blocked by outbound egress security policy".to_owned(),
                    detail: format!("{probe_url}: {e}"),
                };
            }
        };
        match client.head(parsed).send().await {
            Ok(r) => {
                let status_u16 = r.status().as_u16();
                return ServiceProbeResult {
                    ok: status_u16 < 500,
                    slug,
                    check_kind: "vault_and_tls".to_owned(),
                    latency_ms: elapsed(),
                    summary: format!(
                        "Encrypted key present · endpoint HTTP {status_u16} (TLS 1.3)"
                    ),
                    detail: probe_url,
                };
            }
            Err(e) => {
                return ServiceProbeResult {
                    ok: false,
                    slug,
                    check_kind: "vault_and_tls".to_owned(),
                    latency_ms: elapsed(),
                    summary: "Encrypted key present, but endpoint unreachable".to_owned(),
                    detail: format!("{probe_url}: {e}"),
                };
            }
        }
    }
    ServiceProbeResult {
        ok: true,
        slug,
        check_kind: "encrypted_vault".to_owned(),
        latency_ms: elapsed(),
        summary: "Encrypted external credential verified present".to_owned(),
        detail: "Ready for live transport dispatch.".to_owned(),
    }
}

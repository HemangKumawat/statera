//! In-Built App Store Remote Source Normalizer & PQC-TLS Plugin Fetcher.
//!
//! Supports:
//! - GitHub shorthands (`owner/repo`, `owner/repo/cartridges/pack`)
//! - GitHub repo / `tree` / `blob` / `raw.githubusercontent.com` URLs
//! - Any public HTTPS self-hosted plugin hosting server (`https://plugins.example.de/registry.toml`)
//!
//! Enforces strict SSRF protection (`validate_custom_delivery_endpoint` + DNS-pinned
//! `EgressPolicy::PublicHttps`), Post-Quantum TLS 1.3 (`X25519MLKEM768`), streaming `<= 64 KiB`
//! body cap, and fail-closed `ML-DSA-65` signature verification on signed manifests.

use std::time::Duration;

use statera_core::cartridge_registry::{
    ParsedCartridgeManifest, parse_and_validate_cartridge_manifest,
};
use statera_core::delivery::validate_custom_delivery_endpoint;

const MAX_REMOTE_PLUGIN_BYTES: usize = 65_536;

fn is_valid_github_owner(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_valid_path_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn clean_github_repo(raw: &str) -> Option<&str> {
    if !is_valid_path_segment(raw) {
        return None;
    }
    let repo = raw.strip_suffix(".git").unwrap_or(raw);
    if repo.is_empty() || repo == "." || repo == ".." || !is_valid_path_segment(repo) {
        None
    } else {
        Some(repo)
    }
}

fn append_default_file(base: &str, default_file: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    let has_known_ext = std::path::Path::new(trimmed)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml") || ext.eq_ignore_ascii_case("hex"));
    if has_known_ext || default_file.is_empty() {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/{default_file}")
    }
}

fn split_https_host_and_path(url: &str) -> Option<(String, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host_port, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host_port.split(':').next().unwrap_or("").to_ascii_lowercase();
    Some((host, path))
}

/// Normalize a GitHub shorthand, GitHub repo/tree/blob URL, or public HTTPS self-hosted plugin
/// server URL into a canonical HTTPS URL pointing to `default_file` (e.g. `registry.toml` or `manifest.toml`).
pub fn normalize_plugin_store_url(raw_url: &str, default_file: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Plugin store URL or GitHub repo is required".to_owned());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Plugin URL must not contain whitespace or control characters".to_owned());
    }
    if trimmed.contains(['?', '#', '\\', '%']) {
        return Err("Plugin URLs must not contain query strings, fragments, backslashes, or percent-escapes".to_owned());
    }

    let candidate = if trimmed.contains("://") {
        let lower_prefix = trimmed.get(..8).unwrap_or("").to_ascii_lowercase();
        if lower_prefix != "https://" {
            return Err("Plugin hosting servers must use https:// (plain HTTP and local schemes are blocked)".to_owned());
        }
        format!("https://{}", &trimmed[8..])
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("github.com/") || lower.starts_with("raw.githubusercontent.com/") {
            format!("https://{trimmed}")
        } else {
            if trimmed.starts_with('/') || trimmed.contains([':', '@']) {
                return Err("Use owner/repo, https://github.com/owner/repo, or an https:// plugin server URL".to_owned());
            }
            let parts: Vec<&str> = trimmed.trim_end_matches('/').split('/').collect();
            let repo = parts.get(1).and_then(|r| clean_github_repo(r));
            if parts.len() < 2
                || !is_valid_github_owner(parts[0])
                || repo.is_none()
                || !parts[2..].iter().all(|s| is_valid_path_segment(s))
            {
                return Err("Invalid GitHub shorthand — expected owner/repo or owner/repo/path".to_owned());
            }
            let owner = parts[0];
            let repo = repo.unwrap_or("");
            let tail = if parts.len() > 2 {
                append_default_file(&parts[2..].join("/"), default_file)
            } else {
                default_file.to_owned()
            };
            format!("https://raw.githubusercontent.com/{owner}/{repo}/main/{tail}")
        }
    };

    if candidate.split('/').any(|seg| seg == "." || seg == "..") {
        return Err("Plugin URL must not contain dot traversal segments".to_owned());
    }
    validate_custom_delivery_endpoint(&candidate)?;

    let resolved = if let Some((host, path)) = split_https_host_and_path(&candidate)
        && host == "github.com"
    {
        let parts: Vec<&str> = path.trim_end_matches('/').split('/').filter(|s| !s.is_empty()).collect();
        let repo = parts.get(1).and_then(|r| clean_github_repo(r));
        if parts.len() < 2
            || !is_valid_github_owner(parts[0])
            || repo.is_none()
            || !parts[2..].iter().all(|s| is_valid_path_segment(s))
        {
            return Err("GitHub URL must include valid owner, repository, and safe path segments".to_owned());
        }
        let owner = parts[0];
        let repo = repo.unwrap_or("");
        if parts.len() == 2 {
            format!("https://raw.githubusercontent.com/{owner}/{repo}/main/{default_file}")
        } else if parts.len() >= 5 && parts[2] == "blob" {
            format!("https://raw.githubusercontent.com/{owner}/{repo}/{}", parts[3..].join("/"))
        } else if parts.len() >= 4 && parts[2] == "tree" {
            let sub = parts[3..].join("/");
            append_default_file(&format!("https://raw.githubusercontent.com/{owner}/{repo}/{sub}"), default_file)
        } else {
            append_default_file(&format!("https://raw.githubusercontent.com/{owner}/{repo}/main/{}", parts[2..].join("/")), default_file)
        }
    } else {
        append_default_file(&candidate, default_file)
    };

    if resolved.split('/').any(|seg| seg == "." || seg == "..") {
        return Err("Resolved plugin URL must not contain dot traversal segments".to_owned());
    }
    validate_custom_delivery_endpoint(&resolved)?;
    Ok(resolved)
}

/// Resolve & strictly SSRF/XSS-validate a registry entry's `manifest_url` relative to its HTTPS `registry_url`.
pub fn resolve_registry_entry_manifest_url(
    registry_url: &str,
    raw_manifest_url: &str,
) -> Result<String, String> {
    const LEGACY_REGISTRY_PREFIX: &str = "https://registry.statera-os.org/cartridges/";
    if !registry_url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        return Err("Registry base URL must use https://".to_owned());
    }
    let trimmed = raw_manifest_url.trim();
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
        || trimmed.contains(['?', '#', '\\', '%'])
    {
        return Err("Registry entry manifest_url contains forbidden characters".to_owned());
    }
    let effective = trimmed
        .get(..LEGACY_REGISTRY_PREFIX.len())
        .filter(|p| p.eq_ignore_ascii_case(LEGACY_REGISTRY_PREFIX))
        .map_or(trimmed, |_| &trimmed[LEGACY_REGISTRY_PREFIX.len()..]);
    let candidate = if effective.contains("://") || effective.split('/').next().unwrap_or("").contains(':') {
        if !effective.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
            return Err("Registry entry manifest_url must use https:// or a relative path".to_owned());
        }
        effective.to_owned()
    } else {
        let rel = effective.trim_start_matches("./").trim_start_matches('/');
        if rel.split('/').any(|s| s == "." || s == "..") {
            return Err("Registry entry manifest_url must not contain path traversal".to_owned());
        }
        let base = registry_url
            .rsplit_once('/')
            .map_or(registry_url, |(dir, _)| dir);
        if rel.is_empty() {
            format!("{base}/manifest.toml")
        } else {
            format!("{base}/{rel}")
        }
    };
    normalize_plugin_store_url(&candidate, "manifest.toml")
}

async fn read_capped_utf8(mut resp: reqwest::Response, label: &str) -> Result<String, String> {
    if let Some(cl) = resp.content_length()
        && u64::try_from(MAX_REMOTE_PLUGIN_BYTES).is_ok_and(|max| cl > max)
    {
        return Err(format!("{label} exceeds maximum size ({cl} > {MAX_REMOTE_PLUGIN_BYTES} bytes)"));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("failed reading {label}: {e}"))? {
        if buf.len().saturating_add(chunk.len()) > MAX_REMOTE_PLUGIN_BYTES {
            return Err(format!("{label} exceeds maximum size ({MAX_REMOTE_PLUGIN_BYTES} bytes)"));
        }
        buf.extend_from_slice(&chunk);
    }
    String::from_utf8(buf).map_err(|e| format!("invalid UTF-8 in {label}: {e}"))
}

async fn fetch_url_opt_404(resolved: &str, label: &str) -> Result<Option<String>, String> {
    let (client, pinned_url) = crate::egress::pqc_client_for_url(
        resolved,
        crate::egress::EgressPolicy::PublicHttps,
        Duration::from_secs(8),
    )
    .await?;
    let resp = client
        .get(pinned_url)
        .header("User-Agent", format!("Statera-AppStore/{}", statera_core::ota_update::compiled_release_version()))
        .send()
        .await
        .map_err(|e| format!("{label} download failed: {e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("Remote host returned HTTP {} for {resolved}", resp.status()));
    }
    read_capped_utf8(resp, label).await.map(Some)
}

/// Compute the `cartridges/registry.toml` fallback URL for a GitHub shorthand
/// (`https://raw.githubusercontent.com/<owner>/<repo>/main/registry.toml`).
#[must_use]
pub fn github_cartridges_registry_fallback(resolved: &str) -> Option<String> {
    let rest = resolved.strip_prefix("https://raw.githubusercontent.com/")?;
    let owner_repo = rest.strip_suffix("/main/registry.toml")?;
    let (owner, repo) = owner_repo.split_once('/')?;
    if !owner.is_empty() && !repo.is_empty() && !repo.contains('/') {
        Some(format!("https://raw.githubusercontent.com/{owner}/{repo}/main/cartridges/registry.toml"))
    } else {
        None
    }
}

/// Fetch a UTF-8 TOML document (`<= 64 KiB`) from GitHub or a public HTTPS plugin server over encrypted TLS 1.3.
pub async fn fetch_plugin_text_from_url(
    raw_url: &str,
    default_file: &str,
    label: &str,
) -> Result<(String, String), String> {
    let resolved = normalize_plugin_store_url(raw_url, default_file)?;
    if let Some(text) = fetch_url_opt_404(&resolved, label).await? {
        return Ok((resolved, text));
    }
    if default_file == "registry.toml"
        && let Some(fallback) = github_cartridges_registry_fallback(&resolved)
        && let Some(text) = fetch_url_opt_404(&fallback, label).await?
    {
        return Ok((fallback, text));
    }
    Err(format!("Remote host returned HTTP 404 for {resolved}"))
}

/// Download & validate an extension pack `manifest.toml` from GitHub or a self-hosted HTTPS server.
///
/// - If a sibling `signature.hex` exists, it MUST verify under Statera's pinned release key (denied on mismatch).
/// - If `signature.hex` returns HTTP 404, installation is denied unless `allow_community_unsigned` is
///   explicitly opted in by the Owner (strictly confined to pure declarative `x_*` schema packs).
pub async fn fetch_store_cartridge_manifest(
    raw_url: &str,
    allow_community_unsigned: bool,
) -> Result<(String, String, ParsedCartridgeManifest, bool), String> {
    let (resolved, text) = fetch_plugin_text_from_url(raw_url, "manifest.toml", "cartridge manifest").await?;
    let parsed = parse_and_validate_cartridge_manifest(&text)?;
    let suffix_len = "/manifest.toml".len();
    if !resolved.to_ascii_lowercase().ends_with("/manifest.toml") {
        return Err("Remote cartridge URL must resolve to .../manifest.toml".to_owned());
    }
    let sig_url = format!("{}/signature.hex", &resolved[..resolved.len() - suffix_len]);
    match fetch_url_opt_404(&sig_url, "release signature").await? {
        Some(sig_hex) => {
            if !statera_pqc::verify_pinned_release(text.as_bytes(), sig_hex.trim()).unwrap_or(false) {
                return Err("Remote extension signature.hex failed verification against the pinned release key".to_owned());
            }
            Ok((resolved, text, parsed, true))
        }
        None if allow_community_unsigned => Ok((resolved, text, parsed, false)),
        None => Err("Remote extension pack requires a pinned release signature.hex (or explicit Owner opt-in for unsigned community schema packs)".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_plugin_store_url, resolve_registry_entry_manifest_url};

    #[test]
    fn normalizes_github_shorthand_repo_tree_blob_and_self_hosted_https() {
        assert_eq!(
            normalize_plugin_store_url("example-org/statera", "registry.toml").expect("shorthand"),
            "https://raw.githubusercontent.com/example-org/statera/main/registry.toml"
        );
        assert_eq!(
            normalize_plugin_store_url("https://GITHUB.COM/example-org/statera", "manifest.toml").expect("repo"),
            "https://raw.githubusercontent.com/example-org/statera/main/manifest.toml"
        );
        assert_eq!(
            normalize_plugin_store_url("https://github.com/example-org/statera/tree/main/cartridges/fleet-vehicles", "manifest.toml").expect("tree"),
            "https://raw.githubusercontent.com/example-org/statera/main/cartridges/fleet-vehicles/manifest.toml"
        );
        assert_eq!(
            normalize_plugin_store_url("https://github.com/example-org/statera/blob/main/cartridges/registry.toml", "registry.toml").expect("blob"),
            "https://raw.githubusercontent.com/example-org/statera/main/cartridges/registry.toml"
        );
        assert_eq!(
            normalize_plugin_store_url("https://plugins.myserver.de/statera/", "registry.toml").expect("self-hosted"),
            "https://plugins.myserver.de/statera/registry.toml"
        );
        assert_eq!(
            resolve_registry_entry_manifest_url("https://plugins.myserver.de/statera/registry.toml", "packs/wine/manifest.toml").expect("rel"),
            "https://plugins.myserver.de/statera/packs/wine/manifest.toml"
        );
    }

    #[test]
    fn blocks_ssrf_http_traversal_encoding_idna_and_xss_entry_urls() {
        for bad in [
            "",
            "owner/.git",
            "http://127.0.0.1:8080/registry.toml",
            "https://127.0.0.1/registry.toml",
            "https://10.0.0.5/registry.toml",
            "https://198.18.0.1/registry.toml",
            "https://240.0.0.1/registry.toml",
            "https://[2002:a9fe:a9fe::1]/registry.toml",
            "https://169.254.169.254/latest/meta-data",
            "https://localhost/registry.toml",
            "https://evil.localhost\u{3002}/registry.toml",
            "file:///etc/passwd",
            "https://plugins.myserver.de/registry.toml?token=leak",
            "https://plugins.myserver.de/../../etc/passwd",
            "https://plugins.myserver.de/%2e%2e/secret.toml",
            "../evil/repo",
        ] {
            assert!(normalize_plugin_store_url(bad, "registry.toml").is_err(), "must reject {bad}");
        }
        for bad_entry in [
            "javascript:alert(1)",
            "http://evil.example/manifest.toml",
            "https://127.0.0.1:8080/manifest.toml",
            "../../other-org/evil/manifest.toml",
            "packs/foo/manifest.toml?x=1",
        ] {
            assert!(
                resolve_registry_entry_manifest_url("https://plugins.myserver.de/statera/registry.toml", bad_entry).is_err(),
                "must reject entry manifest_url {bad_entry}"
            );
        }
    }
}

//! Single-source-of-truth Origin, Reverse-Proxy, Cookie-Security, CSRF, and `WebAuthn` RP-ID guards.
//!
//! Centralizes fail-closed origin validation so `auth.rs`, `passkey_routes.rs`,
//! `staff_passkey_api.rs`, and `gutschein_api` never drift on `STATERA_PUBLIC_URL`,
//! `STATERA_ALLOWED_ORIGINS`, `STATERA_TRUST_PROXY`, or `ConnectInfo<SocketAddr>`.

use std::net::SocketAddr;

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::Deserialize;
use statera_store::slice9::FiscalMode;

use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

#[derive(Debug, Default, Deserialize)]
pub struct PublicCompanyQuery {
    #[serde(default, alias = "company_id")]
    pub company: Option<u64>,
}

/// Resolve optional public storefront `?company=<id>` (defaults to `1`) and verify the entity exists.
pub fn resolve_public_company_id(st: &AppState, raw: Option<u64>) -> Result<u64, Response> {
    let cid = raw.unwrap_or(1);
    if cid == 0 {
        return Err(json_err(StatusCode::BAD_REQUEST, "company id must be >= 1"));
    }
    match st.pool.read(|db| db.get_company(cid)) {
        Ok(_) => Ok(cid),
        Err(statera_store::db::StoreError::NotFound(_)) => Err(json_err(StatusCode::NOT_FOUND, format!("company #{cid} not found"))),
        Err(e) => Err(store_err_response(&e)),
    }
}

pub(crate) fn rightmost_header_token(h: &HeaderMap, name: &str) -> String {
    h.get_all(name)
        .iter()
        .next_back()
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub(crate) fn strip_host_port(host: &str) -> String {
    let h = host.trim();
    if let Some(rest) = h.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(h).trim().to_ascii_lowercase();
    }
    if h.matches(':').count() == 1 {
        return h.split(':').next().unwrap_or(h).trim().to_ascii_lowercase();
    }
    h.to_ascii_lowercase()
}

pub(crate) fn configured_public_url() -> Option<reqwest::Url> {
    let raw = std::env::var("STATERA_PUBLIC_URL").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    parsed.host_str()?;
    Some(parsed)
}

pub(crate) fn allowed_origins_list() -> Vec<String> {
    std::env::var("STATERA_ALLOWED_ORIGINS")
        .ok()
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().trim_end_matches('/').to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Strict canonical `scheme://host[:port]` parser: rejects userinfo, non-empty path/query/fragment.
pub(crate) fn parse_canonical_origin(raw: &str) -> Option<reqwest::Url> {
    let trimmed = raw.trim();
    let parsed = reqwest::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !(parsed.path().is_empty() || parsed.path() == "/")
    {
        return None;
    }
    let canonical = parsed.origin().ascii_serialization();
    if canonical.eq_ignore_ascii_case(trimmed.trim_end_matches('/')) {
        Some(parsed)
    } else {
        None
    }
}

fn normalized_authority(url: &reqwest::Url) -> Option<String> {
    let host = url.host_str()?;
    match url.port() {
        Some(p) => Some(format!("{host}:{p}")),
        None => Some(host.to_owned()),
    }
}

fn normalize_host_header(raw: &str, scheme: &str) -> String {
    let t = raw.trim();
    if scheme == "https" {
        t.strip_suffix(":443").unwrap_or(t).to_owned()
    } else if scheme == "http" {
        t.strip_suffix(":80").unwrap_or(t).to_owned()
    } else {
        t.to_owned()
    }
}

/// Pure-Rust IPv4/IPv6 single-IP or CIDR matcher (`172.16.0.0/12`, `10.0.0.0/8`, `fc00::/7`, `127.0.0.1`).
/// Returns `Err` on any malformed token so callers fail closed.
pub fn ip_matches_cidr_spec(ip: std::net::IpAddr, token: &str) -> Result<bool, &'static str> {
    let ip = ip.to_canonical();
    let t = token.trim();
    if let Some((addr_s, prefix_s)) = t.split_once('/') {
        let net = addr_s.parse::<std::net::IpAddr>().map_err(|_| "invalid CIDR network IP")?.to_canonical();
        let prefix: u8 = prefix_s.parse().map_err(|_| "invalid CIDR prefix length")?;
        match (ip, net) {
            (std::net::IpAddr::V4(a), std::net::IpAddr::V4(b)) => {
                if prefix > 32 {
                    return Err("IPv4 CIDR prefix must be <= 32");
                }
                let mask = if prefix == 0 { 0_u32 } else { u32::MAX << (32 - prefix) };
                Ok((u32::from(a) & mask) == (u32::from(b) & mask))
            }
            (std::net::IpAddr::V6(a), std::net::IpAddr::V6(b)) => {
                if prefix > 128 {
                    return Err("IPv6 CIDR prefix must be <= 128");
                }
                let mask = if prefix == 0 { 0_u128 } else { u128::MAX << (128 - prefix) };
                Ok((u128::from(a) & mask) == (u128::from(b) & mask))
            }
            _ => Ok(false),
        }
    } else {
        let parsed = t.parse::<std::net::IpAddr>().map_err(|_| "invalid trusted proxy IP")?.to_canonical();
        Ok(ip == parsed)
    }
}

/// True when the TCP peer IP is loopback OR an RFC1918 / IPv6 ULA container-bridge peer
/// (e.g. Docker/Podman NAT forwarding `-p 127.0.0.1:8432:8080` arriving from `172.17.0.1` or `10.88.0.1`).
#[must_use]
pub fn is_loopback_or_private_bridge_ip(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        std::net::IpAddr::V6(v6) => v6.is_loopback() || ((v6.segments()[0] & 0xfe00) == 0xfc00),
    }
}

/// SEC-06 bind guard: in `de_prod`, refuse non-loopback plain HTTP bind unless native TLS,
/// a trusted reverse proxy (`STATERA_TRUST_PROXY=1`), or an explicit container bridge is configured.
pub fn validate_plain_http_bind_policy(
    host: &str,
    fiscal_mode: FiscalMode,
    tls_enabled: bool,
    trust_proxy: bool,
    container_bridge_allowed: bool,
) -> Result<(), String> {
    if fiscal_mode != FiscalMode::DeProd || tls_enabled || trust_proxy || container_bridge_allowed {
        return Ok(());
    }
    let clean = host.trim().trim_matches(['[', ']']);
    let is_loopback = clean.eq_ignore_ascii_case("localhost")
        || clean.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.to_canonical().is_loopback());
    if is_loopback {
        Ok(())
    } else {
        Err(format!(
            "Refusing non-loopback plain HTTP bind on '{host}' in de_prod without TLS (--tls-cert/--tls-key), STATERA_TRUST_PROXY=1, or STATERA_CONTAINER_HTTP_BRIDGE=1"
        ))
    }
}

/// Unified HTTPS detection for `; Secure` session cookies across password, passkey, and SSO routes.
/// Return `true` ONLY when `STATERA_TRUST_PROXY=1` AND the TCP peer IP is explicitly trusted
/// (loopback by default, or in comma-separated `STATERA_TRUSTED_PROXY_IPS` supporting IPs & CIDRs). Fails closed on `None`.
pub(crate) fn peer_is_trusted_proxy(peer_addr: Option<SocketAddr>) -> bool {
    if std::env::var("STATERA_TRUST_PROXY").as_deref() != Ok("1") {
        return false;
    }
    let Some(addr) = peer_addr else { return false; };
    let ip = addr.ip().to_canonical();
    if let Ok(raw) = std::env::var("STATERA_TRUSTED_PROXY_IPS")
        && !raw.trim().is_empty()
    {
        let mut matched = false;
        let mut any_entry = false;
        for tok in raw.split([',', ';', ' ']).map(str::trim).filter(|s| !s.is_empty()) {
            any_entry = true;
            // Fail closed if ANY configured entry is malformed (prevents silent typo bypass).
            let Ok(hit) = ip_matches_cidr_spec(ip, tok) else { return false; };
            if hit {
                matched = true;
            }
        }
        return any_entry && matched;
    }
    ip.is_loopback()
}

pub(crate) fn request_is_https_with_peer(st: &AppState, h: &HeaderMap, peer_addr: Option<SocketAddr>) -> bool {
    if st.tls_enabled {
        return true;
    }
    if configured_public_url().is_some_and(|u| u.scheme() == "https") {
        return true;
    }
    peer_is_trusted_proxy(peer_addr)
        && rightmost_header_token(h, "x-forwarded-proto").eq_ignore_ascii_case("https")
}

/// Fail-closed CSRF origin check for cookie-authenticated non-safe HTTP requests.
pub fn csrf_origin_matches_host_strict(h: &HeaderMap, proxy_trusted: bool, tls_enabled: bool) -> bool {
    csrf_origin_matches_host_for_mode(h, proxy_trusted, tls_enabled, FiscalMode::DevSandbox, true)
}

/// Mode-aware fail-closed CSRF origin check: in `DeProd`, unset `STATERA_PUBLIC_URL` + empty
/// `STATERA_ALLOWED_ORIGINS` fails closed (except direct loopback `http://localhost` without TLS/proxy).
pub fn csrf_origin_matches_host_for_mode(
    h: &HeaderMap,
    proxy_trusted: bool,
    tls_enabled: bool,
    fiscal_mode: FiscalMode,
    peer_is_loopback: bool,
) -> bool {
    // Sec-Fetch-Site is used strictly as an early reject — NEVER short-circuit allow before
    // enforcing Origin/Referer, https_required, STATERA_ALLOWED_ORIGINS, STATERA_PUBLIC_URL, and DeProd fail-closed checks.
    if let Some(site) = h.get("sec-fetch-site").and_then(|v| v.to_str().ok())
        && !site.trim().eq_ignore_ascii_case("same-origin")
    {
        return false;
    }
    let Some(orig_raw) = h
        .get(header::ORIGIN)
        .or_else(|| h.get(header::REFERER))
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Ok(parsed) = reqwest::Url::parse(orig_raw.trim()) else { return false; };
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let pub_url = configured_public_url();
    let https_required = tls_enabled
        || pub_url.as_ref().is_some_and(|u| u.scheme() == "https")
        || (proxy_trusted && rightmost_header_token(h, "x-forwarded-proto").eq_ignore_ascii_case("https"));
    if https_required && parsed.scheme() != "https" {
        return false;
    }
    let orig_canon = parsed.origin().ascii_serialization();
    let allowed = allowed_origins_list();
    if !allowed.is_empty() {
        return allowed.iter().any(|a| a.eq_ignore_ascii_case(&orig_canon));
    }
    if let Some(ref pu) = pub_url {
        return pu.origin().ascii_serialization().eq_ignore_ascii_case(&orig_canon);
    }
    let Some(orig_auth) = normalized_authority(&parsed) else { return false; };
    let Some(orig_host_bare) = parsed.host_str().map(|s| s.trim_matches(['[', ']'])) else { return false; };
    if fiscal_mode == FiscalMode::DeProd {
        // In DeProd with neither STATERA_PUBLIC_URL nor STATERA_ALLOWED_ORIGINS, allow ONLY direct loopback http://localhost.
        let local_ok = parsed.scheme() == "http"
            && orig_host_bare.eq_ignore_ascii_case("localhost")
            && !tls_enabled
            && !proxy_trusted
            && peer_is_loopback;
        if !local_ok { return false; }
    }
    if proxy_trusted {
        let fwd_hdr = rightmost_header_token(h, "x-forwarded-host");
        if !fwd_hdr.is_empty() {
            let fwd_has_port = if let Some(rest) = fwd_hdr.strip_prefix('[') {
                rest.contains("]:")
            } else {
                fwd_hdr.contains(':')
            };
            let fwd_with_port = if fwd_has_port {
                fwd_hdr
            } else {
                let fwd_port = rightmost_header_token(h, "x-forwarded-port");
                if fwd_port.parse::<u16>().is_ok_and(|p| p > 0) {
                    format!("{fwd_hdr}:{fwd_port}")
                } else {
                    fwd_hdr
                }
            };
            let norm_fwd = normalize_host_header(&fwd_with_port, parsed.scheme());
            return orig_auth.eq_ignore_ascii_case(&norm_fwd);
        }
    }
    let host_hdr = h.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("").trim();
    !host_hdr.is_empty() && orig_auth.eq_ignore_ascii_case(&normalize_host_header(host_hdr, parsed.scheme()))
}

pub(crate) fn validated_webauthn_origin_rp(
    st: &AppState,
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
) -> Result<(Option<String>, Option<String>), Response> {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(|s| s.trim().to_owned());
    let proxy_trusted = peer_is_trusted_proxy(peer_addr);
    let pub_url = configured_public_url();
    let fwd_host = if proxy_trusted {
        let f = rightmost_header_token(headers, "x-forwarded-host");
        (!f.is_empty()).then(|| strip_host_port(&f))
    } else { None };
    let raw_host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).map(strip_host_port).filter(|h| !h.is_empty());
    let host_is_localhost_or_absent = raw_host.as_deref().is_none_or(|h| h.eq_ignore_ascii_case("localhost"));
    let pub_rp = pub_url.as_ref().and_then(|u| u.host_str().map(|s| s.trim_matches(['[', ']']).to_ascii_lowercase()));
    let rp_id = pub_rp.or(fwd_host).or(raw_host);

    let allowed = allowed_origins_list();
    if !allowed.is_empty() {
        let Some(ref o) = origin else {
            return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin header required by STATERA_ALLOWED_ORIGINS"));
        };
        let Some(parsed) = parse_canonical_origin(o) else {
            return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin must be a canonical scheme://host[:port]"));
        };
        let canon = parsed.origin().ascii_serialization();
        if !allowed.iter().any(|a| a.eq_ignore_ascii_case(&canon)) {
            return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin not in STATERA_ALLOWED_ORIGINS"));
        }
    }
    if let Some(ref o) = origin {
        let Some(parsed) = parse_canonical_origin(o) else {
            return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin must be a canonical scheme://host[:port]"));
        };
        let o_host = parsed.host_str().map(|s| s.trim_matches(['[', ']']).to_ascii_lowercase());
        if let Some(ref pu) = pub_url
            && allowed.is_empty()
            && !pu.origin().ascii_serialization().eq_ignore_ascii_case(&parsed.origin().ascii_serialization())
        {
            return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin does not match STATERA_PUBLIC_URL"));
        }
        if let Some(ref rp) = rp_id && o_host.as_deref() != Some(rp.as_str()) {
            return Err(json_err(StatusCode::FORBIDDEN, "WebAuthn Origin host does not match RP ID"));
        }
        if st.fiscal_mode == FiscalMode::DeProd {
            let Some(ref rp) = rp_id else {
                return Err(json_err(StatusCode::FORBIDDEN, "de_prod WebAuthn requires an explicit STATERA_PUBLIC_URL or STATERA_ALLOWED_ORIGINS"));
            };
            if rp.parse::<std::net::IpAddr>().is_ok() {
                return Err(json_err(StatusCode::FORBIDDEN, "Open Statera via https:// or http://localhost (browsers reject IP literals as WebAuthn RP IDs)"));
            }
            let local_http_allowed = parsed.scheme() == "http"
                && o_host.as_deref() == Some("localhost")
                && host_is_localhost_or_absent
                && !st.tls_enabled
                && !proxy_trusted
                && pub_url.as_ref().is_none_or(|u| {
                    u.scheme() == "http"
                        && u.host_str() == Some("localhost")
                        && u.origin().ascii_serialization().eq_ignore_ascii_case(&parsed.origin().ascii_serialization())
                })
                && peer_addr.is_some_and(|a| is_loopback_or_private_bridge_ip(a.ip()));
            if pub_url.is_none() && allowed.is_empty() && !local_http_allowed {
                return Err(json_err(
                    StatusCode::FORBIDDEN,
                    "de_prod WebAuthn requires STATERA_PUBLIC_URL or STATERA_ALLOWED_ORIGINS (unconfigured host fallback is forbidden outside loopback http://localhost)",
                ));
            }
            if parsed.scheme() != "https" && !local_http_allowed {
                return Err(json_err(
                    StatusCode::FORBIDDEN,
                    "de_prod WebAuthn requires https:// Origin (http://localhost is restricted to direct loopback installs without TLS/proxy)",
                ));
            }
        }
    } else if st.fiscal_mode == FiscalMode::DeProd {
        return Err(json_err(
            StatusCode::FORBIDDEN,
            "de_prod WebAuthn requires an explicit canonical https:// or loopback http://localhost Origin header",
        ));
    }
    let effective_origin = origin.or_else(|| pub_url.as_ref().map(|u| u.origin().ascii_serialization()));
    Ok((effective_origin, rp_id))
}

pub(crate) fn extract_rp_for_get(headers: &HeaderMap, peer_addr: Option<SocketAddr>) -> Option<String> {
    if let Some(pu) = configured_public_url()
        && let Some(h) = pu.host_str()
    {
        return Some(h.trim_matches(['[', ']']).to_ascii_lowercase());
    }
    let proxy_trusted = peer_is_trusted_proxy(peer_addr);
    let fwd_host = if proxy_trusted {
        let f = rightmost_header_token(headers, "x-forwarded-host");
        (!f.is_empty()).then(|| strip_host_port(&f))
    } else {
        None
    };
    let raw_host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(strip_host_port)
        .filter(|h| !h.is_empty());
    fwd_host.or(raw_host)
}

/// Safe public base URL for invite links, QR codes, and PSP checkout callbacks.
/// Never blindly reflects raw `Origin` or unvalidated `Host` in `de_prod`.
pub(crate) fn resolve_public_base_url(
    headers: &HeaderMap,
    tls_enabled: bool,
    fiscal_mode: FiscalMode,
    require_configured_in_prod: bool,
) -> Result<String, String> {
    if let Some(pu) = configured_public_url() {
        return Ok(pu.origin().ascii_serialization());
    }
    let allowed = allowed_origins_list();
    let raw_host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let scheme = if tls_enabled { "https" } else { "http" };
    let host_origin = raw_host
        .filter(|h| !h.chars().any(|c| c.is_whitespace() || matches!(c, '/' | '@' | '?' | '#' | '\\')))
        .and_then(|h| parse_canonical_origin(&format!("{scheme}://{h}")))
        .map(|u| u.origin().ascii_serialization());
    if !allowed.is_empty() {
        if let Some(ref ho) = host_origin
            && allowed.iter().any(|a| a.eq_ignore_ascii_case(ho))
        {
            return Ok(ho.clone());
        }
        if let Some(orig) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
            && let Some(pu) = parse_canonical_origin(orig)
        {
            let oc = pu.origin().ascii_serialization();
            if allowed.iter().any(|a| a.eq_ignore_ascii_case(&oc)) {
                return Ok(oc);
            }
        }
        return Ok(allowed[0].clone());
    }
    if require_configured_in_prod && fiscal_mode == FiscalMode::DeProd {
        return Err(
            "STATERA_PUBLIC_URL or STATERA_ALLOWED_ORIGINS must be configured in de_prod before generating external checkout/callback URLs"
                .to_owned(),
        );
    }
    // In sandbox/local mode, only honor Origin if canonical AND matching Host; otherwise use validated Host.
    if let Some(ref ho) = host_origin {
        if let Some(orig) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
            && let Some(pu) = parse_canonical_origin(orig)
            && pu.origin().ascii_serialization().eq_ignore_ascii_case(ho)
        {
            return Ok(pu.origin().ascii_serialization());
        }
        return Ok(ho.clone());
    }
    Ok(format!("{scheme}://localhost:8080"))
}

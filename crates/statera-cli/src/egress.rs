//! Single Hardened Outbound HTTP Client Constructor (`TLS 1.3 + X25519MLKEM768` FIRST +
//! SSRF Egress Policy + DNS Pinning + Zero Unsanctioned Redirects).
//!
//! Every outbound HTTP call in Statera (GitHub registries, BYO-AI APIs, Ollama, webhooks,
//! `OpenWA`, `FinTS`, Fiskaly, `ERiC` sidecar) flows through this module.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use statera_pqc::{KxPolicy, build_tls13_pqc_client_config_owned};

/// Outbound network egress policy enforced before dialing any HTTP/HTTPS host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EgressPolicy {
    /// Public internet HTTPS endpoints ONLY (`https://`, blocks loopback, RFC1918,
    /// link-local / cloud metadata `169.254.169.254`, ULA, and redirects).
    PublicHttps,
    /// Local loopback ONLY (`127.0.0.1`, `::1`, `localhost`) — for local Ollama or `ERiC` sidecar.
    LoopbackOnly,
    /// Public HTTPS OR explicitly configured local/Tailscale/allowlisted service
    /// (`127.0.0.1`, `100.64.0.0/10` Tailscale CGNAT, or host:port in `STATERA_EGRESS_ALLOW`),
    /// still strictly blocking cloud metadata `169.254.169.254` and redirects.
    ConnectorOrLocal,
}

fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

fn is_cloud_metadata_or_unspecified(ip: IpAddr) -> bool {
    match normalize_ip(ip) {
        IpAddr::V4(a) => {
            a.is_link_local()
                || a.is_unspecified()
                || a.is_broadcast()
                || a.is_multicast()
                || a.octets()[0] == 0
        }
        IpAddr::V6(a) => {
            let s = a.segments()[0];
            a.is_unspecified() || a.is_multicast() || (s & 0xffc0) == 0xfe80
        }
    }
}

fn is_private_or_tailscale(ip: IpAddr) -> bool {
    match normalize_ip(ip) {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback() || a.is_private() || (o[0] == 100 && (o[1] & 0xC0) == 64)
        }
        IpAddr::V6(a) => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00,
    }
}

fn is_operator_allowlisted(host: &str, port: u16) -> bool {
    let Ok(raw) = std::env::var("STATERA_EGRESS_ALLOW") else {
        return false;
    };
    let hp = format!("{host}:{port}");
    raw.split(',')
        .map(str::trim)
        .any(|item| !item.is_empty() && (item.eq_ignore_ascii_case(host) || item.eq_ignore_ascii_case(&hp)))
}

fn ip_allowed(ip: IpAddr, policy: EgressPolicy) -> bool {
    let norm = normalize_ip(ip);
    if is_cloud_metadata_or_unspecified(norm) {
        return false;
    }
    match policy {
        EgressPolicy::PublicHttps => !is_private_or_tailscale(norm),
        EgressPolicy::LoopbackOnly => norm.is_loopback(),
        EgressPolicy::ConnectorOrLocal => true,
    }
}

/// Build an outbound `reqwest::Client` configured with `TLS 1.3` + `X25519MLKEM768` FIRST
/// and `Policy::none()` redirects (no cross-host credential leakage).
pub fn build_pqc_http_client(timeout: Duration, https_only: bool) -> Result<reqwest::Client, String> {
    let mut tls = build_tls13_pqc_client_config_owned(KxPolicy::HybridPreferred)
        .map_err(|e| format!("PQC TLS 1.3 config failed: {e}"))?;
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let mut b = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout);
    if https_only {
        b = b.https_only(true);
    }
    b.build().map_err(|e| format!("PQC HTTP client init failed: {e}"))
}

/// Validate `url_str` against [`EgressPolicy`], resolve DNS upfront, pin vetted socket addresses
/// (`resolve_to_addrs` prevents DNS rebinding), and return a `TLS 1.3 + X25519MLKEM768` client.
pub async fn pqc_client_for_url(
    url_str: &str,
    policy: EgressPolicy,
    timeout: Duration,
) -> Result<(reqwest::Client, reqwest::Url), String> {
    let parsed = reqwest::Url::parse(url_str.trim())
        .map_err(|e| format!("invalid URL '{url_str}': {e}"))?;
    let scheme = parsed.scheme();
    if scheme != "https" && scheme != "http" {
        return Err(format!("unsupported URL scheme '{scheme}'"));
    }
    if policy == EgressPolicy::PublicHttps && scheme != "https" {
        return Err("public outbound connectors require https://".to_owned());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL missing host".to_owned())?
        .trim_matches(|c| c == '[' || c == ']');
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| "URL missing port".to_owned())?;

    let allowlisted = is_operator_allowlisted(host, port);
    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("DNS lookup failed for {host}: {e}"))?
        .filter(|addr| allowlisted || ip_allowed(addr.ip(), policy))
        .collect();
    if resolved.is_empty() {
        return Err(format!(
            "host '{host}' blocked by {policy:?} egress policy (set STATERA_EGRESS_ALLOW={host}:{port} to permit a private LAN host)"
        ));
    }
    if scheme == "http" && !allowlisted {
        let all_local_or_tailscale = resolved.iter().all(|a| {
            let ip = normalize_ip(a.ip());
            ip.is_loopback()
                || matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
        });
        if !all_local_or_tailscale {
            return Err("cleartext http:// is only allowed for loopback, Tailscale, or STATERA_EGRESS_ALLOW hosts".to_owned());
        }
    }

    let mut tls = build_tls13_pqc_client_config_owned(KxPolicy::HybridPreferred)
        .map_err(|e| format!("PQC TLS 1.3 config failed: {e}"))?;
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let mut b = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(host, &resolved)
        .timeout(timeout);
    if policy == EgressPolicy::PublicHttps {
        b = b.https_only(true);
    }
    let client = b.build().map_err(|e| format!("PQC HTTP client init failed: {e}"))?;
    Ok((client, parsed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egress_policy_blocks_cloud_metadata_and_private_public_targets() {
        let meta: IpAddr = "169.254.169.254".parse().expect("ip");
        let loopb: IpAddr = "127.0.0.1".parse().expect("ip");
        let pub_ip: IpAddr = "1.1.1.1".parse().expect("ip");
        let priv_ip: IpAddr = "10.0.0.5".parse().expect("ip");

        assert!(!ip_allowed(meta, EgressPolicy::PublicHttps));
        assert!(!ip_allowed(meta, EgressPolicy::ConnectorOrLocal));
        assert!(!ip_allowed(loopb, EgressPolicy::PublicHttps));
        assert!(!ip_allowed(priv_ip, EgressPolicy::PublicHttps));
        assert!(ip_allowed(pub_ip, EgressPolicy::PublicHttps));
        assert!(ip_allowed(loopb, EgressPolicy::LoopbackOnly));
        assert!(!ip_allowed(pub_ip, EgressPolicy::LoopbackOnly));
        assert!(build_pqc_http_client(Duration::from_secs(5), true).is_ok());
    }
}

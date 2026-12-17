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
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return IpAddr::V4(v4);
            }
            let segs = v6.segments();
            // Deprecated IPv4-compatible IPv6 (::a.b.c.d, excluding :: and ::1),
            // RFC 6052 well-known NAT64 (64:ff9b::/96), and SIIT IPv4-translated (::ffff:0:a.b.c.d)
            let is_compat = segs[0..6] == [0; 6] && !(segs[6] == 0 && segs[7] <= 1);
            let is_nat64 = segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0; 4];
            let is_v4_trans = segs[0..4] == [0; 4] && segs[4] == 0xffff && segs[5] == 0;
            if is_compat || is_nat64 || is_v4_trans {
                let [o0, o1] = segs[6].to_be_bytes();
                let [o2, o3] = segs[7].to_be_bytes();
                return IpAddr::V4(std::net::Ipv4Addr::new(o0, o1, o2, o3));
            }
            // RFC 3056 6to4 (2002:aabb:ccdd::/16) embeds IPv4 in segments[1..3]
            if segs[0] == 0x2002 {
                let [o0, o1] = segs[1].to_be_bytes();
                let [o2, o3] = segs[2].to_be_bytes();
                return IpAddr::V4(std::net::Ipv4Addr::new(o0, o1, o2, o3));
            }
            IpAddr::V6(v6)
        }
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

fn is_ipv6_transition_prefix(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V6(v6) => {
            let s = v6.segments();
            let is_compat = s[0..6] == [0; 6] && !(s[6] == 0 && s[7] <= 1);
            let is_nat64 = s[0] == 0x0064 && s[1] == 0xff9b;
            let is_v4_trans = s[0..4] == [0; 4] && s[4] == 0xffff && s[5] == 0;
            let is_6to4 = s[0] == 0x2002;
            is_compat || is_nat64 || is_v4_trans || is_6to4
        }
        IpAddr::V4(_) => false,
    }
}

fn is_cloud_metadata_or_unspecified(ip: IpAddr) -> bool {
    if is_ipv6_transition_prefix(ip) {
        return true;
    }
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
            a.is_unspecified()
                || a.is_multicast()
                || (s & 0xffc0) == 0xfe80 // link-local
                || (s & 0xffc0) == 0xfec0 // deprecated site-local
        }
    }
}

fn is_private_or_tailscale(ip: IpAddr) -> bool {
    match normalize_ip(ip) {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback()
                || a.is_private()
                || (o[0] == 100 && (o[1] & 0xC0) == 64)
                || (o[0] == 198 && (o[1] & 0xfe) == 18)
                || o[0] >= 240
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            a.is_loopback()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] == 0x0064 && s[1] == 0xff9b && s[2] == 0x0001) // RFC 8215 local NAT64
        }
    }
}

pub fn is_egress_allowlisted(host: &str, port: u16) -> bool {
    is_operator_allowlisted(host, port)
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
        EgressPolicy::ConnectorOrLocal => {
            if norm.is_loopback() || !is_private_or_tailscale(norm) {
                return true;
            }
            // Allow Tailscale CGNAT (100.64.0.0/10); arbitrary RFC1918 LAN requires STATERA_EGRESS_ALLOW.
            matches!(norm, IpAddr::V4(v4) if v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
        }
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

/// Synchronous syntax, scheme, and literal-IP validation against [`EgressPolicy`]
/// for configuration save paths (full DNS-pinned enforcement runs in [`pqc_client_for_url`]).
pub fn validate_egress_url(url_str: &str, policy: EgressPolicy) -> Result<reqwest::Url, String> {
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
    let allowlisted = policy == EgressPolicy::ConnectorOrLocal && is_operator_allowlisted(host, port);
    if let Ok(ip) = host.parse::<IpAddr>()
        && (is_cloud_metadata_or_unspecified(ip) || (!allowlisted && !ip_allowed(ip, policy)))
    {
        return Err(format!("host '{host}' blocked by {policy:?} egress policy"));
    }
    Ok(parsed)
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

    let allowlisted = policy == EgressPolicy::ConnectorOrLocal && is_operator_allowlisted(host, port);
    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("DNS lookup failed for {host}: {e}"))?
        .filter(|addr| {
            !is_cloud_metadata_or_unspecified(addr.ip())
                && (allowlisted || ip_allowed(addr.ip(), policy))
        })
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

/// Resolve `host:port`, filter strictly through [`EgressPolicy`] (never permitting cloud metadata
/// or IPv4-compat/NAT64/site-local tunnels), and dial the pinned vetted socket address directly.
pub async fn dial_pinned_tcp(
    host: &str,
    port: u16,
    policy: EgressPolicy,
) -> Result<tokio::net::TcpStream, String> {
    let clean_host = host.trim().trim_matches(|c| c == '[' || c == ']');
    if clean_host.is_empty() || clean_host.chars().any(char::is_control) {
        return Err("invalid target host".to_owned());
    }
    let allowlisted = policy == EgressPolicy::ConnectorOrLocal && is_operator_allowlisted(clean_host, port);
    let resolved: Vec<SocketAddr> = tokio::net::lookup_host((clean_host, port))
        .await
        .map_err(|e| format!("DNS lookup failed for {clean_host}: {e}"))?
        .filter(|addr| {
            !is_cloud_metadata_or_unspecified(addr.ip())
                && (allowlisted || ip_allowed(addr.ip(), policy))
        })
        .collect();
    if resolved.is_empty() {
        return Err(format!(
            "host '{clean_host}:{port}' blocked by {policy:?} egress policy"
        ));
    }
    let mut last_err = String::from("no reachable vetted address");
    for addr in resolved {
        match tokio::time::timeout(Duration::from_secs(15), tokio::net::TcpStream::connect(addr)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last_err = format!("TCP connect failed: {e}"),
            Err(_) => "TCP connect timed out".clone_into(&mut last_err),
        }
    }
    Err(last_err)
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
        let compat_meta: IpAddr = "::169.254.169.254".parse().expect("ip");
        let compat_loop: IpAddr = "::127.0.0.1".parse().expect("ip");
        let nat64_meta: IpAddr = "64:ff9b::169.254.169.254".parse().expect("ip");
        let sitelocal: IpAddr = "fec0::1".parse().expect("ip");

        assert!(!ip_allowed(meta, EgressPolicy::PublicHttps));
        assert!(!ip_allowed(meta, EgressPolicy::ConnectorOrLocal));
        assert!(!ip_allowed(compat_meta, EgressPolicy::ConnectorOrLocal));
        assert!(!ip_allowed(compat_loop, EgressPolicy::PublicHttps));
        assert!(!ip_allowed(nat64_meta, EgressPolicy::ConnectorOrLocal));
        assert!(!ip_allowed(sitelocal, EgressPolicy::ConnectorOrLocal));
        assert!(!ip_allowed(loopb, EgressPolicy::PublicHttps));
        assert!(!ip_allowed(priv_ip, EgressPolicy::PublicHttps));
        assert!(ip_allowed(pub_ip, EgressPolicy::PublicHttps));
        assert!(ip_allowed(loopb, EgressPolicy::LoopbackOnly));
        assert!(!ip_allowed(pub_ip, EgressPolicy::LoopbackOnly));
        assert!(build_pqc_http_client(Duration::from_secs(5), true).is_ok());
    }
}

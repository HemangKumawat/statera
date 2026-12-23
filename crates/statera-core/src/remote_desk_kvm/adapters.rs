//! Frontier open-source Remote Desk & IP-KVM sidecar adapter catalog & config renderers.

use super::RemoteAdapterSpec;

pub const REMOTE_DESK_ADAPTERS: &[RemoteAdapterSpec] = &[
    RemoteAdapterSpec {
        slug: "tailremote",
        name: "TailRemote (0.5 MB Pure-C Browser Host · Tailscale & LAN)",
        tier: "browser_webrtc",
        upstream_repo: "https://github.com/LewisOrton/tailremote",
        license: "AGPL-3.0 (external native sidecar — https://tailremote.com)",
        default_port: 7443,
        supports_hdr10: true,
        supports_yuv444: false,
        supports_av1: false,
        supports_virtual_display: true,
        supports_out_of_band_kvm: false,
        max_refresh_hz: 120,
        audio_channels: "stereo",
        summary: "0.5 MB native C/TailRTC host (Arch/Omarchy Wayland, Ubuntu/Debian, macOS, Windows): 4K 120fps hardware HEVC/H.264, Display P3 & 10-bit HDR10, 48 kHz PipeWire audio, virtual displays, Wake-on-LAN & zero-install browser viewer over Tailscale Serve (:7443) or LAN Direct Mode.",
    },
    RemoteAdapterSpec {
        slug: "apollo",
        name: "Apollo + Virtual Display Driver (Moonlight)",
        tier: "gpu_stream",
        upstream_repo: "https://github.com/ClassicOldSong/Apollo",
        license: "GPL-3.0 (external sidecar)",
        default_port: 47990,
        supports_hdr10: true,
        supports_yuv444: true,
        supports_av1: true,
        supports_virtual_display: true,
        supports_out_of_band_kvm: false,
        max_refresh_hz: 240,
        audio_channels: "7.1",
        summary: "High-refresh low-latency GPU stream: 4K/5K2K 240Hz, 10-bit HDR10 Rec.2020, YUV 4:4:4, AV1/HEVC, automatic per-client virtual displays, 7.1 Opus, stylus & gamepad.",
    },
    RemoteAdapterSpec {
        slug: "sunshine",
        name: "Sunshine + Moonlight-Qt",
        tier: "gpu_stream",
        upstream_repo: "https://github.com/LizardByte/Sunshine",
        license: "GPL-3.0 (external sidecar)",
        default_port: 47990,
        supports_hdr10: true,
        supports_yuv444: true,
        supports_av1: true,
        supports_virtual_display: true,
        supports_out_of_band_kvm: false,
        max_refresh_hz: 240,
        audio_channels: "7.1",
        summary: "Cross-platform NVENC/VA-API/AMF/QSV streaming host with 10-bit HDR10, YUV 4:4:4, AV1/HEVC/H.264, and sub-5ms LAN/Tailscale latency.",
    },
    RemoteAdapterSpec {
        slug: "wolf",
        name: "Wolf (Multi-Seat Linux Wayland GPU Host)",
        tier: "gpu_stream",
        upstream_repo: "https://github.com/games-on-whales/wolf",
        license: "MIT (external sidecar)",
        default_port: 47989,
        supports_hdr10: true,
        supports_yuv444: true,
        supports_av1: true,
        supports_virtual_display: true,
        supports_out_of_band_kvm: false,
        max_refresh_hz: 240,
        audio_channels: "7.1",
        summary: "Containerized multi-session Wayland GPU streamer on Linux (GPU workstations & lab servers) speaking native Moonlight protocol.",
    },
    RemoteAdapterSpec {
        slug: "selkies",
        name: "Selkies WebRTC (Zero-Install Browser)",
        tier: "browser_webrtc",
        upstream_repo: "https://github.com/selkies-project/selkies",
        license: "MPL-2.0 (external sidecar)",
        default_port: 8080,
        supports_hdr10: true,
        supports_yuv444: true,
        supports_av1: true,
        supports_virtual_display: true,
        supports_out_of_band_kvm: false,
        max_refresh_hz: 120,
        audio_channels: "5.1",
        summary: "Zero-install browser WebRTC streaming with hardware NVENC/VA-API, 10-bit/4:4:4, Opus audio, clipboard, and gamepad directly in Chrome/Safari.",
    },
    RemoteAdapterSpec {
        slug: "moonlight_web",
        name: "Moonlight Web Stream (Browser Bridge)",
        tier: "browser_webrtc",
        upstream_repo: "https://github.com/MrCreativ3001/moonlight-web-stream",
        license: "MIT (external sidecar)",
        default_port: 8082,
        supports_hdr10: true,
        supports_yuv444: false,
        supports_av1: true,
        supports_virtual_display: true,
        supports_out_of_band_kvm: false,
        max_refresh_hz: 120,
        audio_channels: "stereo",
        summary: "Zero-install WebCodecs/WebRTC browser client bridging straight into Sunshine/Apollo/Wolf hosts.",
    },
    RemoteAdapterSpec {
        slug: "rustdesk",
        name: "RustDesk Self-Hosted (hbbs/hbbr P2P)",
        tier: "unattended_support",
        upstream_repo: "https://github.com/rustdesk/rustdesk",
        license: "AGPL-3.0 (external sidecar)",
        default_port: 21116,
        supports_hdr10: false,
        supports_yuv444: true,
        supports_av1: true,
        supports_virtual_display: true,
        supports_out_of_band_kvm: false,
        max_refresh_hz: 120,
        audio_channels: "stereo",
        summary: "Self-hosted unattended remote support: rendezvous/relay over Tailscale/WireGuard with backoffice access & file transfer.",
    },
    RemoteAdapterSpec {
        slug: "jetkvm",
        name: "JetKVM (Hardware HDMI/USB-C IP-KVM)",
        tier: "hardware_ipkvm",
        upstream_repo: "https://github.com/jetkvm/kvm",
        license: "MIT (hardware appliance)",
        default_port: 443,
        supports_hdr10: false,
        supports_yuv444: false,
        supports_av1: false,
        supports_virtual_display: false,
        supports_out_of_band_kvm: true,
        max_refresh_hz: 60,
        audio_channels: "stereo",
        summary: "Out-of-band BIOS/dead-OS hardware IP-KVM over WebRTC & Tailscale: HDMI capture, USB HID, ATX power/reset, Virtual Media ISO & serial console.",
    },
    RemoteAdapterSpec {
        slug: "pikvm",
        name: "PiKVM V4 (Hardware HDMI/ATX IP-KVM)",
        tier: "hardware_ipkvm",
        upstream_repo: "https://github.com/pikvm/pikvm",
        license: "GPL-3.0 (hardware appliance)",
        default_port: 443,
        supports_hdr10: false,
        supports_yuv444: false,
        supports_av1: false,
        supports_virtual_display: false,
        supports_out_of_band_kvm: true,
        max_refresh_hz: 60,
        audio_channels: "stereo",
        summary: "Open-source Raspberry Pi / V4 Plus hardware KVM with ATX power/reset, Wake-on-LAN, Mass Storage ISO mounting, and Redfish/IPMI.",
    },
    RemoteAdapterSpec {
        slug: "nanokvm",
        name: "Sipeed NanoKVM (RISC-V PCIe/Cube IP-KVM)",
        tier: "hardware_ipkvm",
        upstream_repo: "https://github.com/sipeed/NanoKVM",
        license: "GPL-3.0 (hardware appliance)",
        default_port: 443,
        supports_hdr10: false,
        supports_yuv444: false,
        supports_av1: false,
        supports_virtual_display: false,
        supports_out_of_band_kvm: true,
        max_refresh_hz: 60,
        audio_channels: "stereo",
        summary: "Ultra-compact RISC-V PCIe/Cube IP-KVM for POS terminals, lab workstations & rack servers with ATX power and Virtual ISO.",
    },
    RemoteAdapterSpec {
        slug: "unifi_kvm",
        name: "UniFi Remote KVM / Console Bridge",
        tier: "hardware_ipkvm",
        upstream_repo: "https://ui.com",
        license: "Proprietary (hardware appliance)",
        default_port: 443,
        supports_hdr10: false,
        supports_yuv444: false,
        supports_av1: false,
        supports_virtual_display: false,
        supports_out_of_band_kvm: true,
        max_refresh_hz: 60,
        audio_channels: "stereo",
        summary: "Hardware console & remote KVM adapter for UniFi-managed sites without vendor cloud lock-in.",
    },
    RemoteAdapterSpec {
        slug: "ipmi_redfish",
        name: "DMTF Redfish / IPMI 2.0 BMC",
        tier: "hardware_ipkvm",
        upstream_repo: "https://www.dmtf.org/standards/redfish",
        license: "Open Standard (BMC firmware)",
        default_port: 443,
        supports_hdr10: false,
        supports_yuv444: false,
        supports_av1: false,
        supports_virtual_display: false,
        supports_out_of_band_kvm: true,
        max_refresh_hz: 60,
        audio_channels: "stereo",
        summary: "Enterprise server BMC control: out-of-band ATX power/chassis control, Serial-over-LAN (SOL), and Virtual Media ISO.",
    },
];

#[must_use]
pub fn find_remote_adapter(slug: &str) -> Option<&'static RemoteAdapterSpec> {
    let clean = slug.trim().to_ascii_lowercase();
    REMOTE_DESK_ADAPTERS.iter().find(|a| a.slug == clean)
}

fn is_blocked_metadata_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_unspecified()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || o[0] == 0
        || o == [100, 100, 100, 200]
}

fn is_blocked_metadata_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_blocked_metadata_ipv4(v4),
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() { return is_blocked_metadata_ipv4(v4); }
            let seg = v6.segments();
            let is_link_local = (seg[0] & 0xffc0) == 0xfe80;
            let is_aws_imds6 = seg == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254];
            let is_nat64 = (seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0)
                || (seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0x0001);
            let is_siit = seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0xffff && seg[5] == 0;
            let is_compat = seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0 && !v6.is_loopback() && !v6.is_unspecified();
            let is_6to4 = seg[0] == 0x2002;
            let is_teredo = seg[0] == 0x2001 && seg[1] == 0x0000;
            v6.is_unspecified() || v6.is_multicast() || is_link_local || is_aws_imds6 || is_nat64 || is_siit || is_compat || is_6to4 || is_teredo
        }
    }
}

fn is_obfuscated_ipv4_host(host: &str) -> bool {
    if host.is_empty() { return true; }
    if host.bytes().all(|b| b.is_ascii_digit()) { return true; }
    let low = host.to_ascii_lowercase();
    if low.starts_with("0x") { return true; }
    let parts: Vec<&str> = low.split('.').collect();
    if (2..=4).contains(&parts.len())
        && parts.iter().all(|p| !p.is_empty() && (p.starts_with("0x") || p.bytes().all(|b| b.is_ascii_digit())))
        && (parts.len() != 4 || parts.iter().any(|p| p.starts_with("0x") || (p.len() > 1 && p.starts_with('0'))))
    {
        return true;
    }
    false
}

/// Validate a remote endpoint address (LAN IP, Tailscale IP/DNS, or safe `http(s)://` URL) and block
/// SSRF, metadata endpoints, disallowed schemes, userinfo spoofing, and shell/config metacharacters.
pub fn validate_remote_endpoint(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 253 {
        return Err("Endpoint address must be 1..253 characters".to_owned());
    }
    if t.chars().any(|c| c.is_control() || matches!(c, ' ' | '\t' | ';' | '|' | '&' | '$' | '`' | '\'' | '"' | '<' | '>' | '@' | '?' | '#' | '\\')) {
        return Err("Endpoint address contains illegal characters".to_owned());
    }
    let rest = if let Some((scheme, after)) = t.split_once("://") {
        if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
            return Err("Only http://, https://, or bare host[:port] endpoints are allowed".to_owned());
        }
        after
    } else {
        t
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err("Endpoint host cannot be empty".to_owned());
    }
    let host_unbracketed = if authority.starts_with('[') {
        let Some(end) = authority.find(']') else { return Err("Unclosed IPv6 bracket in endpoint".to_owned()); };
        let inner = &authority[1..end];
        let tail = &authority[end + 1..];
        if !tail.is_empty() {
            let Some(port_s) = tail.strip_prefix(':') else { return Err("Invalid port suffix after IPv6 literal".to_owned()); };
            if !matches!(port_s.parse::<u16>(), Ok(p) if p > 0) { return Err("Invalid endpoint port".to_owned()); }
        }
        if inner.parse::<std::net::Ipv6Addr>().is_err() { return Err("Invalid bracketed IPv6 literal".to_owned()); }
        inner
    } else if authority.parse::<std::net::Ipv6Addr>().is_ok() {
        authority
    } else if let Some((h, port_s)) = authority.rsplit_once(':') {
        if h.contains(':') { return Err("Invalid endpoint host:port format".to_owned()); }
        if !matches!(port_s.parse::<u16>(), Ok(p) if p > 0) {
            return Err("Disallowed scheme or invalid endpoint port".to_owned());
        }
        h
    } else {
        authority
    };
    let low_host = host_unbracketed.trim_end_matches('.').to_ascii_lowercase();
    if low_host.is_empty() || matches!(low_host.as_str(), "metadata" | "metadata.google" | "metadata.google.internal" | "instance-data") || low_host.ends_with(".metadata.google.internal") {
        return Err("Blocked cloud-metadata endpoint host".to_owned());
    }
    if let Ok(ip) = low_host.parse::<std::net::IpAddr>() {
        if is_blocked_metadata_ip(ip) {
            return Err("Blocked unsafe or cloud-metadata IP address".to_owned());
        }
    } else {
        if is_obfuscated_ipv4_host(&low_host) {
            return Err("Blocked obfuscated numeric/hex/octal IPv4 endpoint".to_owned());
        }
        if !low_host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
            || low_host.starts_with(['-', '.'])
            || low_host.ends_with('-')
            || low_host.contains("..")
        {
            return Err("Invalid endpoint hostname".to_owned());
        }
    }
    Ok(t.to_owned())
}

/// Build safe client launch URI for a host & negotiated profile.
#[must_use]
pub fn build_remote_launch_uri(adapter_slug: &str, endpoint: &str) -> String {
    let ep = endpoint.trim().trim_end_matches('/');
    match adapter_slug {
        "tailremote" => {
            if let Some((scheme, rest)) = ep.split_once("://")
                && (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
            {
                return format!("{}://{rest}", scheme.to_ascii_lowercase());
            }
            let (auth, path) = match ep.find('/') { Some(i) => (&ep[..i], &ep[i..]), None => (ep, "") };
            if auth.parse::<std::net::Ipv6Addr>().is_ok() {
                format!("https://[{auth}]:7443{path}")
            } else if auth.starts_with('[') {
                if auth.ends_with(']') { format!("https://{auth}:7443{path}") } else { format!("https://{auth}{path}") }
            } else if auth.contains(':') {
                format!("https://{auth}{path}")
            } else {
                format!("https://{auth}:7443{path}")
            }
        }
        "apollo" | "sunshine" | "wolf" | "rustdesk" => {
            let proto = if adapter_slug == "rustdesk" { "rustdesk" } else { "moonlight" };
            let stripped = ep.split_once("://").map_or(ep, |(s, r)| {
                if s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http") { r } else { ep }
            });
            let (auth, path) = match stripped.find('/') { Some(i) => (&stripped[..i], &stripped[i..]), None => (stripped, "") };
            if auth.parse::<std::net::Ipv6Addr>().is_ok() {
                format!("{proto}://[{auth}]{path}")
            } else {
                format!("{proto}://{stripped}")
            }
        }
        _ => {
            if let Some((scheme, rest)) = ep.split_once("://") && (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
                format!("{}://{rest}", scheme.to_ascii_lowercase())
            } else {
                let (auth, path) = match ep.find('/') { Some(i) => (&ep[..i], &ep[i..]), None => (ep, "") };
                if auth.parse::<std::net::Ipv6Addr>().is_ok() {
                    format!("https://[{auth}]{path}")
                } else {
                    format!("https://{ep}")
                }
            }
        }
    }
}

fn clean_bundle_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() && !matches!(c, ';' | '|' | '&' | '$' | '`' | '\'' | '"' | '<' | '>' | '\\'))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Render a clean, declarative sidecar deployment config/compose bundle for external execution
/// (keeps Statera 100% MIT/Apache-2.0 with zero GPL/AGPL/MPL linking).
#[must_use]
pub fn render_remote_adapter_bundle(
    adapter_slug: &str,
    host_name: &str,
    endpoint: &str,
) -> (String, String) {
    let adapter_slug = clean_bundle_token(adapter_slug);
    let host_name = clean_bundle_token(host_name);
    let endpoint = clean_bundle_token(endpoint);
    match adapter_slug.as_str() {
        "tailremote" => (
            "tailremote-setup.sh".to_owned(),
            format!(
                "#!/usr/bin/env bash\n\
                 # Statera External Native Sidecar Setup: TailRemote for {host_name}\n\
                 # Upstream: https://tailremote.com | https://github.com/LewisOrton/tailremote (AGPL-3.0, by Lewis Orton)\n\
                 # Zero AGPL code is linked into Statera; TailRemote runs as an independent 0.5 MB native C host on tcp:7443 + ephemeral WebRTC UDP.\n\
                 set -euo pipefail\n\n\
                 # 1. Inspect latest release + SHA256SUMS.txt (verify checksum before installing):\n\
                 #    https://github.com/LewisOrton/tailremote/releases/latest\n\
                 #    - Arch / Omarchy (Wayland Hyprland/Sway): sudo pacman -U tailremote-*.pkg.tar.zst\n\
                 #    - Ubuntu 24.04+ / Debian (Wayland):       sudo apt install ./tailremote*.deb\n\
                 #    - macOS (Apple Silicon) / Windows x64:    signed .dmg / setup.exe\n\n\
                 # 2. Enable & start the Linux user service (pass --headless on monitor-free Hyprland/Sway):\n\
                 systemctl --user enable --now tailremote-host.service\n\n\
                 # 3. Verify direct P2P / Tailscale Serve status & codecs (target endpoint: {endpoint}):\n\
                 tailremote status\n\
                 # Wake sleeping peers over Tailscale HTTPS relay: tailremote wake <peer|mac>\n\
                 # Firewall allowlist on host: tcp:7443 (signaling/UI) + ephemeral peer-to-peer UDP (WebRTC media)\n"
            ),
        ),
        "apollo" | "sunshine" | "wolf" => (
            format!("{adapter_slug}-frontier.conf"),
            format!(
                "# Statera Frontier GPU Stream Config ({adapter_slug}) for {host_name}\n\
                 # Supports 4K/5K2K 120-240Hz, 10-bit HDR10 (Rec.2020), YUV 4:4:4, AV1/HEVC, 7.1 Opus\n\
                 address_family = both\n\
                 upnp = disabled\n\
                 origin_web_ui_allowed = lan\n\
                 channels = 8\n\
                 hevc_mode = 3\n\
                 av1_mode = 3\n\
                 min_threads = 4\n\
                 fec_percentage = 20\n\
                 # Pair over Tailscale/WireGuard endpoint: {endpoint}\n\
                 # Enable Virtual Display Driver (Apollo/VDD) for dynamic per-client resolution & HDR10.\n"
            ),
        ),
        "selkies" | "moonlight_web" => (
            format!("docker-compose.{adapter_slug}.yml"),
            format!(
                "# Statera Zero-Install Browser WebRTC Sidecar ({adapter_slug}) for {host_name}\n\
                 services:\n\
                 \x20 {adapter_slug}:\n\
                 \x20   image: ghcr.io/selkies-project/selkies-gstreamer/gst-web:latest\n\
                 \x20   restart: unless-stopped\n\
                 \x20   network_mode: host\n\
                 \x20   environment:\n\
                 \x20     - SELKIES_ENCODER=nvh264enc\n\
                 \x20     - SELKIES_FRAMERATE=120\n\
                 \x20     - SELKIES_ENABLE_RESIZE=true\n\
                 \x20     - SELKIES_ENABLE_CLIPBOARD=true\n\
                 \x20     - SELKIES_AUDIO_BITRATE=320000\n\
                 # Bind behind Tailscale/LAN TLS at {endpoint}\n"
            ),
        ),
        "rustdesk" => (
            "docker-compose.rustdesk-selfhost.yml".to_owned(),
            format!(
                "# Statera Self-Hosted RustDesk (hbbs/hbbr) over Tailscale/WireGuard for {host_name}\n\
                 services:\n\
                 \x20 hbbs:\n\
                 \x20   image: rustdesk/rustdesk-server:latest\n\
                 \x20   command: hbbs -r {endpoint}:21117 -k _\n\
                 \x20   network_mode: host\n\
                 \x20   volumes: ['./rustdesk-data:/root']\n\
                 \x20   restart: unless-stopped\n\
                 \x20 hbbr:\n\
                 \x20   image: rustdesk/rustdesk-server:latest\n\
                 \x20   command: hbbr -k _\n\
                 \x20   network_mode: host\n\
                 \x20   volumes: ['./rustdesk-data:/root']\n\
                 \x20   restart: unless-stopped\n"
            ),
        ),
        _ => (
            format!("{adapter_slug}-ipkvm-guide.txt"),
            format!(
                "# Statera Out-of-Band Hardware IP-KVM Integration ({adapter_slug}) for {host_name}\n\
                 # Endpoint: {endpoint} (keep on dedicated Mgmt VLAN or Tailscale ACL only)\n\
                 # Capabilities: BIOS/UEFI HDMI capture, USB HID, ATX Power/Reset/WoL, Virtual Media ISO, Serial Console\n\
                 # Policy: Every Statera launch/ATX power action requires WebAuthn passkey step-up and records a signed audit entry.\n"
            ),
        ),
    }
}


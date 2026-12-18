//! Frontier open-source Remote Desk & IP-KVM sidecar adapter catalog & config renderers.

use super::RemoteAdapterSpec;

pub const REMOTE_DESK_ADAPTERS: &[RemoteAdapterSpec] = &[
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
        summary: "Parsec Warp killer: 4K/5K2K 240Hz, 10-bit HDR10 Rec.2020, YUV 4:4:4, AV1/HEVC, automatic per-client virtual displays, 7.1 Opus, stylus & gamepad.",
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
        summary: "Containerized multi-session Wayland GPU streamer on Linux (ROG/lab servers) speaking native Moonlight protocol.",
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
        summary: "TeamViewer & AnyDesk replacement: self-hosted rendezvous/relay over Tailscale/WireGuard with unattended POS/backoffice access & file transfer.",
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

/// Validate a remote endpoint address (LAN IP, Tailscale IP/DNS, or safe hostname) and block
/// SSRF/injection vectors (`169.254.169.254`, `javascript:`, shell metacharacters).
pub fn validate_remote_endpoint(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 253 {
        return Err("Endpoint address must be 1..253 characters".to_owned());
    }
    let low = t.to_ascii_lowercase();
    if low.starts_with("javascript:")
        || low.starts_with("data:")
        || low.starts_with("file:")
        || low.contains("169.254.169.254")
        || low.contains("metadata.google")
    {
        return Err("Blocked unsafe or cloud-metadata endpoint address".to_owned());
    }
    if t.chars()
        .any(|c| c.is_control() || matches!(c, ' ' | ';' | '|' | '&' | '$' | '`' | '\'' | '"' | '<' | '>'))
    {
        return Err("Endpoint address contains illegal characters".to_owned());
    }
    Ok(t.to_owned())
}

/// Build safe client launch URI for a host & negotiated profile.
#[must_use]
pub fn build_remote_launch_uri(adapter_slug: &str, endpoint: &str) -> String {
    let ep = endpoint.trim().trim_end_matches('/');
    match adapter_slug {
        "apollo" | "sunshine" | "wolf" => format!("moonlight://{ep}"),
        "rustdesk" => format!("rustdesk://{ep}"),
        _ => {
            if ep.starts_with("https://") || ep.starts_with("http://") {
                ep.to_owned()
            } else {
                format!("https://{ep}")
            }
        }
    }
}

/// Render a clean, declarative sidecar deployment config/compose bundle for external execution
/// (keeps Statera 100% MIT/Apache-2.0 with zero GPL/AGPL/MPL linking).
#[must_use]
pub fn render_remote_adapter_bundle(
    adapter_slug: &str,
    host_name: &str,
    endpoint: &str,
) -> (String, String) {
    match adapter_slug {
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
                 # Policy: Every Statera launch/ATX power action requires WebAuthn passkey step-up and seals ML-DSA-65 audit.\n"
            ),
        ),
    }
}


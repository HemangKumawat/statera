//! Frontier Edge Ops Remote Desk & Hardware IP-KVM Kernel (`#![forbid(unsafe_code)]`).
//!
//! 1-to-1 mirror of `proof/RemoteDeskKvmSafety.lean` (12 kernel-checked Lean 4 theorems):
//! - Vendor-neutral remote desktop & KVM via vendor-neutral sidecar adapters
//!   (zero GPL/AGPL/MPL linking into Statera's MIT/Apache-2.0 binary):
//!   - **GPU Streaming (4K/5K2K 120-240Hz, 10-bit HDR10 Rec.2020, YUV 4:4:4, AV1/HEVC/H.264,
//!     dynamic virtual displays, 5.1/7.1 Opus, stylus/gamepad):** `Apollo`, `Sunshine`, `Wolf`
//!   - **Zero-Install Browser WebRTC:** `TailRemote` (`tailremote.com`, 0.5 MB pure-C host over Tailscale/LAN `:7443`), `Selkies`, `Moonlight Web`
//!   - **Cross-Platform Unattended Support:** self-hosted `RustDesk` (`hbbs`/`hbbr` over Tailscale/WG)
//!   - **Out-of-Band Hardware IP-KVM (BIOS/Dead OS/ATX/ISO/Serial):** `JetKVM`, `PiKVM`, `NanoKVM`,
//!     `UniFi KVM`, `IPMI/Redfish`


mod adapters;
pub use adapters::{REMOTE_DESK_ADAPTERS, build_remote_launch_uri, find_remote_adapter, render_remote_adapter_bundle, validate_remote_endpoint};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteActionKind {
    ViewStream,
    ControlInput,
    PowerAtx,
    MountVirtualIso,
    SerialConsole,
}

impl RemoteActionKind {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "view_stream" | "view" => Some(Self::ViewStream),
            "control_input" | "control" | "desktop" => Some(Self::ControlInput),
            "power_atx" | "power" | "atx" | "reboot" | "wol" => Some(Self::PowerAtx),
            "mount_virtual_iso" | "iso" | "virtual_media" => Some(Self::MountVirtualIso),
            "serial_console" | "serial" | "sol" => Some(Self::SerialConsole),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ViewStream => "view_stream",
            Self::ControlInput => "control_input",
            Self::PowerAtx => "power_atx",
            Self::MountVirtualIso => "mount_virtual_iso",
            Self::SerialConsole => "serial_console",
        }
    }

    #[must_use]
    pub const fn is_out_of_band(self) -> bool {
        matches!(self, Self::PowerAtx | Self::MountVirtualIso | Self::SerialConsole)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteAccessDecision {
    AllowSession,
    DenyPasskeyRequired,
    DenyHostDisabled,
    DenyRoleForbidden,
    DenyLeaseExpired,
    DenyOutOfBandForbidden,
}

/// 1-to-1 mirror of `Statera.RemoteDeskKvmSafety.evalRemoteDeskAccess`.
#[expect(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "1-to-1 mirror of Statera.RemoteDeskKvmSafety.evalRemoteDeskAccess"
)]
#[must_use]
pub const fn eval_remote_desk_access(
    passkey_verified: bool,
    host_enabled: bool,
    is_owner_or_manager: bool,
    is_tech_with_lease: bool,
    is_out_of_band_hardware: bool,
    action: RemoteActionKind,
    lease_expires_at: u64,
    now_unix: u64,
) -> RemoteAccessDecision {
    if !passkey_verified {
        RemoteAccessDecision::DenyPasskeyRequired
    } else if !host_enabled {
        RemoteAccessDecision::DenyHostDisabled
    } else if !is_owner_or_manager && !is_tech_with_lease {
        RemoteAccessDecision::DenyRoleForbidden
    } else if !is_owner_or_manager && is_tech_with_lease && now_unix >= lease_expires_at {
        RemoteAccessDecision::DenyLeaseExpired
    } else if action.is_out_of_band() && !is_out_of_band_hardware {
        RemoteAccessDecision::DenyOutOfBandForbidden
    } else {
        RemoteAccessDecision::AllowSession
    }
}

/// 1-to-1 mirror of `Statera.RemoteDeskKvmSafety.evalStreamCapabilityBounds`.
#[expect(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "1-to-1 mirror of Statera.RemoteDeskKvmSafety.evalStreamCapabilityBounds"
)]
#[must_use]
pub const fn eval_stream_capability_bounds(
    req_width: u32,
    req_height: u32,
    req_fps: u32,
    req_bit_depth: u8,
    req_hdr: bool,
    req_yuv444: bool,
    host_hdr: bool,
    host_yuv444: bool,
) -> bool {
    let geom_ok = req_width >= 640
        && req_width <= 7680
        && req_height >= 480
        && req_height <= 4320
        && req_fps >= 30
        && req_fps <= 240
        && (req_bit_depth == 8 || req_bit_depth == 10);
    let hdr_ok = !req_hdr || (host_hdr && req_bit_depth == 10);
    let chroma_ok = !req_yuv444 || host_yuv444;
    geom_ok && hdr_ok && chroma_ok
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "explicit remote stream capability toggles matching Moonlight/Apollo/Selkies wire schema"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamProfileSpec {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub bit_depth: u8,
    pub hdr10_rec2020: bool,
    pub yuv_444: bool,
    pub codec: String,          // "av1" | "hevc" | "h264"
    pub audio_channels: String, // "stereo" | "5.1" | "7.1"
    pub virtual_display: bool,
    pub stylus_passthrough: bool,
    pub gamepad_passthrough: bool,
    pub clipboard_sync: bool,
}

impl Default for StreamProfileSpec {
    fn default() -> Self {
        Self {
            width: 3840,
            height: 2160,
            refresh_hz: 120,
            bit_depth: 10,
            hdr10_rec2020: true,
            yuv_444: true,
            codec: "av1".to_owned(),
            audio_channels: "7.1".to_owned(),
            virtual_display: true,
            stylus_passthrough: true,
            gamepad_passthrough: true,
            clipboard_sync: true,
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "explicit adapter hardware/codec capability flags"
)]
#[derive(Debug, Clone, Serialize)]
pub struct RemoteAdapterSpec {
    pub slug: &'static str,
    pub name: &'static str,
    pub tier: &'static str, // "gpu_stream" | "browser_webrtc" | "unattended_support" | "hardware_ipkvm"
    pub upstream_repo: &'static str,
    pub license: &'static str,
    pub default_port: u16,
    pub supports_hdr10: bool,
    pub supports_yuv444: bool,
    pub supports_av1: bool,
    pub supports_virtual_display: bool,
    pub supports_out_of_band_kvm: bool,
    pub max_refresh_hz: u32,
    pub audio_channels: &'static str,
    pub summary: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_desk_kvm_mirrors_all_lean_proofs() {
        assert_eq!(
            eval_remote_desk_access(false, true, true, false, true, RemoteActionKind::ControlInput, 999, 10),
            RemoteAccessDecision::DenyPasskeyRequired
        );
        assert_eq!(
            eval_remote_desk_access(true, false, true, false, true, RemoteActionKind::ControlInput, 999, 10),
            RemoteAccessDecision::DenyHostDisabled
        );
        assert_eq!(
            eval_remote_desk_access(true, true, false, false, true, RemoteActionKind::ControlInput, 999, 10),
            RemoteAccessDecision::DenyRoleForbidden
        );
        assert_eq!(
            eval_remote_desk_access(true, true, false, true, true, RemoteActionKind::ControlInput, 100, 100),
            RemoteAccessDecision::DenyLeaseExpired
        );
        assert_eq!(
            eval_remote_desk_access(true, true, true, false, false, RemoteActionKind::PowerAtx, 0, 10),
            RemoteAccessDecision::DenyOutOfBandForbidden
        );
        assert_eq!(
            eval_remote_desk_access(true, true, true, false, true, RemoteActionKind::PowerAtx, 0, 10),
            RemoteAccessDecision::AllowSession
        );
        assert!(eval_stream_capability_bounds(3840, 2160, 240, 10, true, true, true, true));
        assert!(!eval_stream_capability_bounds(3840, 2160, 240, 8, true, true, true, true));
        assert!(validate_remote_endpoint("100.64.0.10:47990").is_ok());
        assert!(validate_remote_endpoint("fd7a:115c:a1e0::1").is_ok());
        assert!(validate_remote_endpoint("http://169.254.169.254/latest").is_err());
        assert!(validate_remote_endpoint("http://169.254.169.254./latest").is_err());
        assert!(validate_remote_endpoint("169.254.169.254.").is_err());
        assert!(validate_remote_endpoint("169.254.170.2.").is_err());
        assert!(validate_remote_endpoint("100.100.100.200.").is_err());
        assert!(validate_remote_endpoint("169.254.169.254.:80").is_err());
        assert!(validate_remote_endpoint(".example.com").is_err());
        assert!(validate_remote_endpoint("169.254.170.2").is_err());
        assert!(validate_remote_endpoint("[fd00:ec2::254]").is_err());
        assert!(validate_remote_endpoint("100.100.100.200").is_err());
        assert!(validate_remote_endpoint("[::ffff:a9fe:a9fe]").is_err());
        assert!(validate_remote_endpoint("2852039166").is_err());
        assert!(validate_remote_endpoint("0xa9fea9fe").is_err());
        assert!(validate_remote_endpoint("0251.0376.0251.0376").is_err());
        assert!(validate_remote_endpoint("vbscript:alert(1)").is_err());
        assert!(validate_remote_endpoint("smb://evil.host").is_err());
        assert!(validate_remote_endpoint("user@omarchy.ts.net:7443").is_err());
        assert!(find_remote_adapter("apollo").is_some_and(|a| a.supports_hdr10 && a.max_refresh_hz == 240));
        assert!(find_remote_adapter("tailremote").is_some_and(|a| a.default_port == 7443 && a.supports_hdr10 && a.supports_virtual_display && a.max_refresh_hz == 120));
        assert_eq!(build_remote_launch_uri("tailremote", "omarchy-desk.ts.net"), "https://omarchy-desk.ts.net:7443");
        assert_eq!(build_remote_launch_uri("tailremote", "omarchy-desk.ts.net/live"), "https://omarchy-desk.ts.net:7443/live");
        assert_eq!(build_remote_launch_uri("tailremote", "HTTPS://omarchy-desk.ts.net"), "https://omarchy-desk.ts.net");
        assert_eq!(build_remote_launch_uri("tailremote", "fd7a:115c:a1e0::1"), "https://[fd7a:115c:a1e0::1]:7443");
        let (tr_file, tr_bundle) = render_remote_adapter_bundle("tailremote", "Desk\nrm -rf /", "omarchy-desk.ts.net");
        assert_eq!(tr_file, "tailremote-setup.sh");
        assert!(!tr_bundle.contains("\nrm -rf /"));
        assert!(tr_bundle.contains("LewisOrton/tailremote") && tr_bundle.contains("tailremote-host.service") && tr_bundle.contains("SHA256SUMS.txt"));
        assert!(find_remote_adapter("jetkvm").is_some_and(|a| a.supports_out_of_band_kvm));
    }
}

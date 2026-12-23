//! Pure `#![forbid(unsafe_code)]` staff access lease & scoped break-glass diagnostic kernel.
//!
//! Mirrors `proof/StaffAccessAndDiagnostics.lean` 1-to-1 (12 kernel-checked Lean 4 theorems):
//! - Fail-closed auto-expiry for temporary workers, seasonal staff, and external contractors
//! - Opt-in, reason-locked, time-boxed diagnostic grants for external system outages
//! - Strict DSGVO & secret isolation: diagnostic probes NEVER expose raw CCTV video frames,
//!   router passwords / vault keys, payroll, or guest financial PII.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaseDecision {
    Allow,
    DenyRevoked,
    DenyNotYetActive,
    DenyExpired,
    DenyLeaseRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticScope {
    DiagNetworkWifi,
    DiagCctvHealth,
    DiagPosTsePrinters,
    DiagLabInstruments,
    DiagExternalBridges,
    DiagBlackboxLogs,
    DiagRemoteDesk,
    DiagIpKvmPower,
}

impl DiagnosticScope {
    pub const ALL: &'static [Self] = &[
        Self::DiagNetworkWifi,
        Self::DiagCctvHealth,
        Self::DiagPosTsePrinters,
        Self::DiagLabInstruments,
        Self::DiagExternalBridges,
        Self::DiagBlackboxLogs,
        Self::DiagRemoteDesk,
        Self::DiagIpKvmPower,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DiagNetworkWifi => "diag_network_wifi",
            Self::DiagCctvHealth => "diag_cctv_health",
            Self::DiagPosTsePrinters => "diag_pos_tse_printers",
            Self::DiagLabInstruments => "diag_lab_instruments",
            Self::DiagExternalBridges => "diag_external_bridges",
            Self::DiagBlackboxLogs => "diag_blackbox_logs",
            Self::DiagRemoteDesk => "diag_remote_desk",
            Self::DiagIpKvmPower => "diag_ip_kvm_power",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::DiagNetworkWifi => "Wi-Fi / Router / VLAN Telemetry (Zero Passwords)",
            Self::DiagCctvHealth => "CCTV / NVR Health & FPS (ZERO Video Frames — DSGVO)",
            Self::DiagPosTsePrinters => "POS / TSE Fiscal / Printers / EC Terminal (Zero Revenue/PII)",
            Self::DiagLabInstruments => "Lab Microscopes / Ingest NAS / Cryo Sensors (Zero ELN Data)",
            Self::DiagExternalBridges => "External Outages: ISP WAN / Bank / SMTP / Local AI Bridges",
            Self::DiagBlackboxLogs => "PII-Redacted RAM Blackbox Logs",
            Self::DiagRemoteDesk => "Break-Glass Interactive Remote Desk Session",
            Self::DiagIpKvmPower => "Break-Glass Out-of-Band Hardware IP-KVM (Power / ISO / Serial)",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "diag_network_wifi" | "network" | "wifi" => Some(Self::DiagNetworkWifi),
            "diag_cctv_health" | "cctv_health" | "cctv" => Some(Self::DiagCctvHealth),
            "diag_pos_tse_printers" | "pos_tse" | "printers" => Some(Self::DiagPosTsePrinters),
            "diag_lab_instruments" | "lab" | "instruments" => Some(Self::DiagLabInstruments),
            "diag_external_bridges" | "external" | "bridges" | "outages" => {
                Some(Self::DiagExternalBridges)
            }
            "diag_blackbox_logs" | "blackbox" | "logs" => Some(Self::DiagBlackboxLogs),
            "diag_remote_desk" | "remote_desk" => Some(Self::DiagRemoteDesk),
            "diag_ip_kvm_power" | "ip_kvm" | "ip_kvm_power" => Some(Self::DiagIpKvmPower),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagDecision {
    Allow,
    DenyNoGrant,
    DenyRevoked,
    DenyExpired,
    DenyScopeMismatch,
}

/// Mirror of `Statera.StaffAccessAndDiagnostics.evalTempLease`.
#[must_use]
pub const fn eval_temp_lease(
    is_temp_role: bool,
    has_lease: bool,
    revoked: bool,
    now_unix: u64,
    valid_from_unix: u64,
    valid_until_unix: u64,
) -> LeaseDecision {
    if is_temp_role && !has_lease {
        LeaseDecision::DenyLeaseRequired
    } else if !has_lease {
        LeaseDecision::Allow
    } else if revoked {
        LeaseDecision::DenyRevoked
    } else if now_unix < valid_from_unix {
        LeaseDecision::DenyNotYetActive
    } else if now_unix >= valid_until_unix {
        LeaseDecision::DenyExpired
    } else {
        LeaseDecision::Allow
    }
}

/// Mirror of `Statera.StaffAccessAndDiagnostics.evalDiagnosticGrant`.
#[must_use]
pub const fn eval_diagnostic_grant(
    has_grant: bool,
    revoked: bool,
    now_unix: u64,
    valid_until_unix: u64,
    granted_scope: DiagnosticScope,
    requested_scope: DiagnosticScope,
) -> DiagDecision {
    if !has_grant {
        DiagDecision::DenyNoGrant
    } else if revoked {
        DiagDecision::DenyRevoked
    } else if now_unix >= valid_until_unix {
        DiagDecision::DenyExpired
    } else if !matches!(
        (granted_scope, requested_scope),
        (DiagnosticScope::DiagNetworkWifi, DiagnosticScope::DiagNetworkWifi)
            | (DiagnosticScope::DiagCctvHealth, DiagnosticScope::DiagCctvHealth)
            | (DiagnosticScope::DiagPosTsePrinters, DiagnosticScope::DiagPosTsePrinters)
            | (DiagnosticScope::DiagLabInstruments, DiagnosticScope::DiagLabInstruments)
            | (DiagnosticScope::DiagExternalBridges, DiagnosticScope::DiagExternalBridges)
            | (DiagnosticScope::DiagBlackboxLogs, DiagnosticScope::DiagBlackboxLogs)
            | (DiagnosticScope::DiagRemoteDesk, DiagnosticScope::DiagRemoteDesk)
            | (DiagnosticScope::DiagIpKvmPower, DiagnosticScope::DiagIpKvmPower)
    ) {
        DiagDecision::DenyScopeMismatch
    } else {
        DiagDecision::Allow
    }
}

/// Mirror of `Statera.StaffAccessAndDiagnostics.diagAllowsVideoFrames`.
#[must_use]
pub const fn diag_allows_video_frames(_scope: DiagnosticScope) -> bool {
    false
}

/// Mirror of `Statera.StaffAccessAndDiagnostics.diagAllowsSecrets`.
#[must_use]
pub const fn diag_allows_secrets(_scope: DiagnosticScope) -> bool {
    false
}

/// Mirror of `Statera.StaffAccessAndDiagnostics.diagAllowsFinancialPii`.
#[must_use]
pub const fn diag_allows_financial_pii(_scope: DiagnosticScope) -> bool {
    false
}

#[derive(Debug, Clone, Serialize)]
pub struct ExternalSystemSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub diag_scope: &'static str,
    pub offline_fallback: &'static str,
}

/// Canonical external dependencies outside Statera that can go down in real venues/labs.
pub const EXTERNAL_SYSTEM_SPECS: &[ExternalSystemSpec] = &[
    ExternalSystemSpec {
        key: "isp_wan",
        label: "ISP Fiber / WAN Uplink",
        diag_scope: "diag_external_bridges",
        offline_fallback: "Local LAN SQLite WAL stays 100% live; active workflows & records queue offline and auto-sync when WAN recovers.",
    },
    ExternalSystemSpec {
        key: "tse_fiscal",
        label: "German BSI TSE Fiscal Unit",
        diag_scope: "diag_pos_tse_printers",
        offline_fallback: "KassenSichV § 148 AO outage mode: print TSE-Ausfall note on receipts, log incident timestamp & re-sign on recovery.",
    },
    ExternalSystemSpec {
        key: "ec_terminal",
        label: "EC / Girocard Payment Terminal",
        diag_scope: "diag_pos_tse_printers",
        offline_fallback: "Switch checkout to instant 0%-fee SEPA GiroCode QR or Cash register mode while EC terminal reconnects.",
    },
    ExternalSystemSpec {
        key: "pos_printer",
        label: "ESC/POS Thermal Receipt & Kitchen Printer",
        diag_scope: "diag_pos_tse_printers",
        offline_fallback: "Route tickets live to Kitchen KDS browser tablet + digital QR receipt link until paper/network printer returns.",
    },
    ExternalSystemSpec {
        key: "wifi_gateway",
        label: "Site / Campus Wi-Fi Gateway (MikroTik / FRITZ!Box / OpenWrt)",
        diag_scope: "diag_network_wifi",
        offline_fallback: "Verify isolated operations VLAN ethernet switchpath; export dry-run router config for technician recovery.",
    },
    ExternalSystemSpec {
        key: "frigate_nvr",
        label: "Local Frigate OpenVINO NVR & Cameras",
        diag_scope: "diag_cctv_health",
        offline_fallback: "Inspect RTSP heartbeat & SSD wear only (zero video frames exposed); alert technician on stream-loss.",
    },
    ExternalSystemSpec {
        key: "lab_nas",
        label: "Lab Instrument NAS & Auto-Sort Watcher",
        diag_scope: "diag_lab_instruments",
        offline_fallback: "Buffer raw .czi/.lif/.nxs runs on local staging SSD with SHA3-256 queue until NAS mount recovers.",
    },
    ExternalSystemSpec {
        key: "freezer_sensor",
        label: "Cold-Room / -80°C ULT & LN2 Cryo Telemetry",
        diag_scope: "diag_lab_instruments",
        offline_fallback: "Trigger on-call lab technician alert immediately; log manual probe check in Cryo telemetry log.",
    },
    ExternalSystemSpec {
        key: "delivery_webhook",
        label: "Lieferando / Wolt / Uber Eats Aggregator Bridge",
        diag_scope: "diag_external_bridges",
        offline_fallback: "Direct 0%-commission /order storefront remains live; retry webhook queue once aggregator recovers.",
    },
    ExternalSystemSpec {
        key: "ollama_vlm",
        label: "Local Ollama / OpenVINO Inference Node",
        diag_scope: "diag_external_bridges",
        offline_fallback: "Fail-open to deterministic local rule processing with zero cloud egress.",
    },
];

/// Validate and normalize an external system key against `EXTERNAL_SYSTEM_SPECS`, returning its
/// canonical lowercase key and optional required module (fails closed on unknown keys).
#[must_use]
pub fn normalize_external_system_key(raw: &str) -> Option<(&'static str, Option<&'static str>)> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "isp_wan" => Some(("isp_wan", None)),
        "ollama_vlm" => Some(("ollama_vlm", None)),
        "tse_fiscal" => Some(("tse_fiscal", Some("hospitality-pos"))),
        "ec_terminal" => Some(("ec_terminal", Some("hospitality-pos"))),
        "pos_printer" => Some(("pos_printer", Some("hospitality-pos"))),
        "delivery_webhook" => Some(("delivery_webhook", Some("delivery-aggregators"))),
        "frigate_nvr" => Some(("frigate_nvr", Some("venue-edge-ops"))),
        "wifi_gateway" => Some(("wifi_gateway", Some("venue-edge-ops"))),
        "lab_nas" => Some(("lab_nas", Some("science-lab-ops"))),
        "freezer_sensor" => Some(("freezer_sensor", Some("science-lab-ops"))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lean_mirrored_lease_and_diag_invariants_hold() {
        assert_eq!(
            eval_temp_lease(true, false, false, 1_000, 900, 2_000),
            LeaseDecision::DenyLeaseRequired
        );
        assert_eq!(
            eval_temp_lease(true, true, true, 1_000, 900, 2_000),
            LeaseDecision::DenyRevoked
        );
        assert_eq!(
            eval_temp_lease(true, true, false, 800, 900, 2_000),
            LeaseDecision::DenyNotYetActive
        );
        assert_eq!(
            eval_temp_lease(true, true, false, 2_000, 900, 2_000),
            LeaseDecision::DenyExpired
        );
        assert_eq!(
            eval_temp_lease(true, true, false, 1_500, 900, 2_000),
            LeaseDecision::Allow
        );
        assert_eq!(
            eval_diagnostic_grant(
                false,
                false,
                1_000,
                2_000,
                DiagnosticScope::DiagNetworkWifi,
                DiagnosticScope::DiagNetworkWifi
            ),
            DiagDecision::DenyNoGrant
        );
        assert_eq!(
            eval_diagnostic_grant(
                true,
                false,
                1_000,
                2_000,
                DiagnosticScope::DiagNetworkWifi,
                DiagnosticScope::DiagCctvHealth
            ),
            DiagDecision::DenyScopeMismatch
        );
        assert_eq!(
            eval_diagnostic_grant(
                true,
                false,
                2_500,
                2_000,
                DiagnosticScope::DiagNetworkWifi,
                DiagnosticScope::DiagNetworkWifi
            ),
            DiagDecision::DenyExpired
        );
        for s in DiagnosticScope::ALL {
            assert!(!diag_allows_video_frames(*s));
            assert!(!diag_allows_secrets(*s));
            assert!(!diag_allows_financial_pii(*s));
        }
    }
}

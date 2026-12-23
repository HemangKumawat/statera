//! Pure `statera-forge` Maintainer Control Plane domain math (`#![forbid(unsafe_code)]`).
//!
//! 1-to-1 mirror of `proof/ForgeReleaseSafety.lean` (10 theorems, 0 `sorryAx`):
//! - Ring 0 Canary -> Ring 1 Early -> Ring 2 Stable promotion gate
//! - Monotonic release sequence & minimum Core API compatibility enforcement
//! - Unified Ring 0 / Ring 1 / Ring 2 / Bank Driver compatibility matrix builder.

use serde::{Deserialize, Serialize};

use crate::bank_drivers::builtin_german_bank_drivers;
use crate::modules::{BUILTIN_CARTRIDGES, MODULE_CATALOG, ModuleRing};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForgeChannel {
    Ring0Canary,
    Ring1Early,
    Ring2Stable,
}

impl ForgeChannel {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ring0_canary" | "canary" | "ring0" => Self::Ring0Canary,
            "ring1_early" | "early" | "ring1" => Self::Ring1Early,
            _ => Self::Ring2Stable,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ring0Canary => "ring0_canary",
            Self::Ring1Early => "ring1_early",
            Self::Ring2Stable => "ring2_stable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForgeReleaseGate {
    AllowPromotion,
    DenyUnsigned,
    DenyUnverifiedLean,
    DenyVersionRegression,
    DenyIncompatibleApi,
    DenyUnhealthyCanary,
}

/// 1-to-1 mirror of `Statera.ForgeReleaseSafety.evalForgePromotion`.
#[expect(
    clippy::too_many_arguments,
    reason = "1-to-1 mirror of Statera.ForgeReleaseSafety.evalForgePromotion"
)]
#[must_use]
pub const fn eval_forge_promotion(
    signed_ok: bool,
    lean_zero_sorry_ok: bool,
    canary_passed: bool,
    current_seq: u64,
    next_seq: u64,
    min_core_api: u64,
    current_core_api: u64,
    target_channel: ForgeChannel,
) -> ForgeReleaseGate {
    if !signed_ok {
        ForgeReleaseGate::DenyUnsigned
    } else if !lean_zero_sorry_ok {
        ForgeReleaseGate::DenyUnverifiedLean
    } else if next_seq <= current_seq {
        ForgeReleaseGate::DenyVersionRegression
    } else if current_core_api < min_core_api {
        ForgeReleaseGate::DenyIncompatibleApi
    } else if !matches!(target_channel, ForgeChannel::Ring0Canary) && !canary_passed {
        ForgeReleaseGate::DenyUnhealthyCanary
    } else {
        ForgeReleaseGate::AllowPromotion
    }
}

/// 1-to-1 mirror of `Statera.ForgeReleaseSafety.evalModuleCompat`.
#[must_use]
pub const fn eval_module_compat(
    core_major: u32,
    core_minor: u32,
    mod_min_major: u32,
    mod_min_minor: u32,
) -> bool {
    core_major == mod_min_major && core_minor >= mod_min_minor
}

/// Parse `"0.8.3"` / `"v0.9.0-rc1"` into `(major, minor)`.
#[must_use]
pub fn parse_semver_major_minor(raw: &str) -> (u32, u32) {
    let trimmed = raw.trim().trim_start_matches('v');
    let mut parts = trimmed.split('.');
    let maj = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let min = parts
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    (maj, min)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForgeMatrixEntry {
    pub id: String,
    pub name: String,
    pub kind: String, // "ring0_core" | "ring1_module" | "ring2_cartridge" | "bank_driver"
    pub category: String,
    pub version: String,
    pub min_core_version: String,
    pub compatible: bool,
    pub default_enabled: bool,
    pub enabled_in_workspace: bool,
    pub depends_on: Vec<String>,
}

/// Build the unified Ring 0 / Ring 1 / Ring 2 / Bank Driver compatibility matrix for the running core.
#[must_use]
pub fn build_forge_compatibility_matrix(
    core_version: &str,
    enabled_module_ids: &[String],
) -> Vec<ForgeMatrixEntry> {
    let (core_maj, core_min) = parse_semver_major_minor(core_version);
    let mut out = Vec::new();

    for m in MODULE_CATALOG {
        let kind = match m.ring {
            ModuleRing::Ring0Core => "ring0_core",
            ModuleRing::Ring1FirstParty => "ring1_module",
            ModuleRing::Ring2Cartridge => "ring2_cartridge",
        };
        let min_v = "0.8.0";
        let (mm, mn) = parse_semver_major_minor(min_v);
        out.push(ForgeMatrixEntry {
            id: m.id.to_owned(),
            name: m.name.to_owned(),
            kind: kind.to_owned(),
            category: m.category.to_owned(),
            version: core_version.to_owned(),
            min_core_version: min_v.to_owned(),
            compatible: eval_module_compat(core_maj, core_min, mm, mn),
            default_enabled: m.default_enabled,
            enabled_in_workspace: m.ring == ModuleRing::Ring0Core
                || enabled_module_ids.iter().any(|e| e == m.id),
            depends_on: m.depends_on.iter().map(|d| (*d).to_owned()).collect(),
        });
    }

    for c in BUILTIN_CARTRIDGES {
        let min_v = "0.8.0";
        let (mm, mn) = parse_semver_major_minor(min_v);
        out.push(ForgeMatrixEntry {
            id: c.slug.to_owned(),
            name: c.name.to_owned(),
            kind: "ring2_cartridge".to_owned(),
            category: format!("Cartridge ({})", c.provides_model),
            version: core_version.to_owned(),
            min_core_version: min_v.to_owned(),
            compatible: eval_module_compat(core_maj, core_min, mm, mn),
            default_enabled: false,
            enabled_in_workspace: enabled_module_ids.iter().any(|e| e == c.slug),
            depends_on: vec![c.required_module.to_owned()],
        });
    }

    for drv in builtin_german_bank_drivers() {
        let min_v = "0.8.0";
        let (mm, mn) = parse_semver_major_minor(min_v);
        out.push(ForgeMatrixEntry {
            id: format!("bank-{}", drv.slug),
            name: drv.name,
            kind: "bank_driver".to_owned(),
            category: format!("DE Banking ({})", drv.primary_rail),
            version: drv.version,
            min_core_version: min_v.to_owned(),
            compatible: eval_module_compat(core_maj, core_min, mm, mn),
            default_enabled: false,
            enabled_in_workspace: true,
            depends_on: vec!["core-ledger".to_owned()],
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_promotion_and_compat_mirror_lean_proofs() {
        assert_eq!(
            eval_forge_promotion(false, true, true, 1, 2, 1, 1, ForgeChannel::Ring0Canary),
            ForgeReleaseGate::DenyUnsigned
        );
        assert_eq!(
            eval_forge_promotion(true, false, true, 1, 2, 1, 1, ForgeChannel::Ring0Canary),
            ForgeReleaseGate::DenyUnverifiedLean
        );
        assert_eq!(
            eval_forge_promotion(true, true, true, 5, 5, 1, 1, ForgeChannel::Ring0Canary),
            ForgeReleaseGate::DenyVersionRegression
        );
        assert_eq!(
            eval_forge_promotion(true, true, true, 5, 6, 2, 1, ForgeChannel::Ring0Canary),
            ForgeReleaseGate::DenyIncompatibleApi
        );
        assert_eq!(
            eval_forge_promotion(true, true, false, 5, 6, 1, 1, ForgeChannel::Ring2Stable),
            ForgeReleaseGate::DenyUnhealthyCanary
        );
        assert_eq!(
            eval_forge_promotion(true, true, false, 5, 6, 1, 1, ForgeChannel::Ring0Canary),
            ForgeReleaseGate::AllowPromotion
        );
        assert_eq!(
            eval_forge_promotion(true, true, true, 5, 6, 1, 1, ForgeChannel::Ring2Stable),
            ForgeReleaseGate::AllowPromotion
        );
        assert!(!eval_module_compat(1, 0, 0, 8));
        assert!(eval_module_compat(0, 9, 0, 8));
        let matrix = build_forge_compatibility_matrix("0.9.0", &["statera-forge".to_owned()]);
        assert!(matrix.iter().any(|e| e.id == "statera-forge" && e.compatible && e.enabled_in_workspace));
        assert!(matrix.iter().any(|e| e.kind == "bank_driver" && e.compatible));
    }
}

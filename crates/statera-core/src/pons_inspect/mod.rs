//! Pure-Rust static Odoo 19/20 addon analyzer (`statera pons inspect`) and `/json/2/` auth gate
//! mirroring `proof/PonsStaticSafety.lean` and `docs/re/04-pons-orm-views-transpiler.md` §9.

mod scanner;

pub use scanner::{inspect_addon_dir, render_inspect_markdown};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddonLicense {
    Lgpl3,
    Mit,
    Apache2,
    Bsd,
    Agpl3,
    Oeel1,
    Opl1,
    OtherProprietary,
}

impl AddonLicense {
    pub fn parse(raw: &str) -> Self {
        let up = raw.trim().to_ascii_uppercase();
        if up.starts_with("LGPL") {
            Self::Lgpl3
        } else if up == "MIT" {
            Self::Mit
        } else if up.starts_with("APACHE") {
            Self::Apache2
        } else if up.starts_with("BSD") {
            Self::Bsd
        } else if up.starts_with("AGPL") {
            Self::Agpl3
        } else if up.starts_with("OEEL") || up.starts_with("OEL") {
            Self::Oeel1
        } else if up.starts_with("OPL") {
            Self::Opl1
        } else {
            Self::OtherProprietary
        }
    }

    pub fn is_osi_allowed(self) -> bool {
        matches!(
            self,
            Self::Lgpl3 | Self::Mit | Self::Apache2 | Self::Bsd | Self::Agpl3
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectTier {
    RefusedProprietaryLicense,
    Tier1Static,
    Tier2ClosedSubsetCandidate,
    Tier3SidecarBridge,
}

impl InspectTier {
    pub fn tier_number(self) -> u8 {
        match self {
            Self::RefusedProprietaryLicense => 0,
            Self::Tier1Static => 1,
            Self::Tier2ClosedSubsetCandidate => 2,
            Self::Tier3SidecarBridge => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "1-to-1 mirror of Statera.PonsStaticSafety.AddonSignals in proof/PonsStaticSafety.lean"
)]
pub struct AddonSignals {
    pub license: AddonLicense,
    pub has_sql: bool,
    pub has_http_route: bool,
    pub has_eval: bool,
    pub has_init_hooks: bool,
    pub has_external_py: bool,
    pub has_js_assets: bool,
    pub has_py_methods: bool,
}

/// Mirrors `Statera.PonsStaticSafety.classifyServerTier`.
pub fn classify_server_tier(s: AddonSignals) -> InspectTier {
    if !s.license.is_osi_allowed() {
        InspectTier::RefusedProprietaryLicense
    } else if s.has_sql || s.has_http_route || s.has_eval || s.has_init_hooks || s.has_external_py {
        InspectTier::Tier3SidecarBridge
    } else if !s.has_py_methods {
        InspectTier::Tier1Static
    } else {
        InspectTier::Tier2ClosedSubsetCandidate
    }
}

/// Mirrors `Statera.PonsStaticSafety.classifyFullModule`.
pub fn classify_full_module(s: AddonSignals) -> InspectTier {
    match classify_server_tier(s) {
        InspectTier::RefusedProprietaryLicense => InspectTier::RefusedProprietaryLicense,
        InspectTier::Tier3SidecarBridge => InspectTier::Tier3SidecarBridge,
        other => {
            if s.has_js_assets {
                InspectTier::Tier3SidecarBridge
            } else {
                other
            }
        }
    }
}

/// Mirrors `Statera.PonsStaticSafety.coveragePct`.
pub fn coverage_pct(covered: u64, total: u64) -> u64 {
    100_u64
        .saturating_mul(covered)
        .checked_div(total)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Json2AuthDecision {
    Allow,
    DenyUnauthorized,
    DenyReadonlyScope,
}

/// Mirrors `Statera.PonsStaticSafety.checkJson2Auth`.
pub fn check_json2_auth(
    token_valid: bool,
    token_readonly: bool,
    method_mutates: bool,
) -> Json2AuthDecision {
    if !token_valid {
        Json2AuthDecision::DenyUnauthorized
    } else if token_readonly && method_mutates {
        Json2AuthDecision::DenyReadonlyScope
    } else {
        Json2AuthDecision::Allow
    }
}

#[derive(Debug, Error)]
pub enum PonsInspectError {
    #[error("missing or unreadable __manifest__.py in {0}")]
    MissingManifest(String),
    #[error("refused proprietary license '{0}' (clean-room firewall: exit 3)")]
    RefusedProprietaryLicense(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileFinding {
    pub path: String,
    pub tier: u8,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PonsInspectReport {
    pub spec: String,
    pub addon: String,
    pub series: String,
    pub license: String,
    pub module_tier: u8,
    pub server_tier: u8,
    pub auto_coverage_pct: u64,
    pub models_found: Vec<String>,
    pub inherits_found: Vec<String>,
    pub models_constraint_count: u64,
    pub legacy_sql_constraints_count: u64,
    pub api_depends_count: u64,
    pub api_constrains_count: u64,
    pub view_records_count: u64,
    pub acl_rows_count: u64,
    pub reasons: Vec<String>,
    pub files: Vec<FileFinding>,
}

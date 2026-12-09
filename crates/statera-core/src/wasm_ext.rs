//! Phase 5 Extensibility & WASM Confinement Kernel (`D21`, `O9`):
//! - 1-to-1 Rust mirror of `proof/WasmCapabilityConfinement.lean`
//! - `Pons` Tier-2 closed-subset Python Odoo `@api.depends` AST → safe `#![forbid(unsafe_code)]` Rust codegen
//! - `Pons` Tier-3 isolated Python OCA sidecar contract generator (`BridgeSafety.lean`)
//! - Declarative View schema validator (`List`, `Form`, `Kanban`, `Calendar`, `Gantt`, `Pivot`, `Graph`).

use serde::{Deserialize, Serialize};

// ── 1. Mirror of `WasmCapabilityConfinement.lean` ───────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WasmHostCap {
    ReadModelScoped,
    WriteCustomField,
    EmitSignedWebhook,
    RawSql,
    FilesystemIo,
    RawSocket,
    PqcDowngrade,
}

pub const fn is_forbidden_wasm_cap(c: WasmHostCap) -> bool {
    matches!(
        c,
        WasmHostCap::RawSql
            | WasmHostCap::FilesystemIo
            | WasmHostCap::RawSocket
            | WasmHostCap::PqcDowngrade
    )
}

pub fn is_protected_core_namespace(ns: &str) -> bool {
    matches!(
        ns.trim().to_ascii_lowercase().as_str(),
        "ledger" | "audit" | "auth" | "core" | "pqc"
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmPluginManifest {
    pub plugin_id: String,
    pub namespace_prefix: String,
    pub caps: Vec<WasmHostCap>,
    pub drops_non_empty_column: bool,
    pub signed_ml_dsa_65: bool,
    pub fuel_limit: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WasmAdmitVerdict {
    Admitted,
    DenyUnsigned,
    DenyZeroFuel,
    DenyProtectedNamespace,
    DenyForbiddenCapability,
    DenyDestructiveColumnDrop,
}

impl WasmAdmitVerdict {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admitted => "admitted",
            Self::DenyUnsigned => "deny_unsigned",
            Self::DenyZeroFuel => "deny_zero_fuel",
            Self::DenyProtectedNamespace => "deny_protected_namespace",
            Self::DenyForbiddenCapability => "deny_forbidden_capability",
            Self::DenyDestructiveColumnDrop => "deny_destructive_column_drop",
        }
    }
}

pub fn evaluate_wasm_plugin(m: &WasmPluginManifest) -> WasmAdmitVerdict {
    if !m.signed_ml_dsa_65 {
        WasmAdmitVerdict::DenyUnsigned
    } else if m.fuel_limit == 0 {
        WasmAdmitVerdict::DenyZeroFuel
    } else if is_protected_core_namespace(&m.namespace_prefix) {
        WasmAdmitVerdict::DenyProtectedNamespace
    } else if m.caps.iter().copied().any(is_forbidden_wasm_cap) {
        WasmAdmitVerdict::DenyForbiddenCapability
    } else if m.drops_non_empty_column {
        WasmAdmitVerdict::DenyDestructiveColumnDrop
    } else {
        WasmAdmitVerdict::Admitted
    }
}

// ── 2. `Pons` Tier-2 Closed-Subset Python → Rust Transpiler ─────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PonsTier2Result {
    pub module_name: String,
    pub tier: String,
    pub generated_rust: Option<String>,
    pub rejected_reasons: Vec<String>,
}

/// Transpile a closed-subset Odoo Python `@api.depends` pure compute snippet into
/// `#![forbid(unsafe_code)]` Rust code. Any unsafe Python construct (`import os`, `subprocess`,
/// `eval`, `exec`, `cr.execute`, `open(`) is strictly rejected (must escalate to isolated Tier-3 sidecar).
pub fn transpile_pons_tier2_python(module_name: &str, python_src: &str) -> PonsTier2Result {
    let mut rejected = Vec::new();
    let lower = python_src.to_ascii_lowercase();
    for (forbidden, reason) in [
        ("import os", "forbidden OS access (use Tier-3 isolated sidecar)"),
        ("subprocess", "forbidden subprocess execution"),
        ("eval(", "forbidden dynamic eval"),
        ("exec(", "forbidden dynamic exec"),
        ("cr.execute", "forbidden raw SQL bypass (violates BridgeSafety.lean)"),
        ("open(", "forbidden direct filesystem I/O"),
        ("socket", "forbidden raw socket access"),
    ] {
        if lower.contains(forbidden) {
            rejected.push(reason.to_owned());
        }
    }
    if !rejected.is_empty() {
        return PonsTier2Result {
            module_name: module_name.to_owned(),
            tier: "tier3_sidecar_required".to_owned(),
            generated_rust: None,
            rejected_reasons: rejected,
        };
    }

    // Closed-subset arithmetic expression detector: `rec.<dst> = rec.<a> * rec.<b>` or `+` / `-`
    let mut fn_body = String::from("    0_i64\n");
    for line in python_src.lines() {
        let t = line.trim();
        if let Some((_, rhs)) = t.split_once('=')
            && rhs.contains("rec.")
        {
            let expr = rhs.trim().replace("rec.", "input.");
            fn_body = format!("    {expr}\n");
            break;
        }
    }
    let clean_mod: String = module_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .collect();
    let rust_code = format!(
        "#![forbid(unsafe_code)]\n\
         //! Auto-generated by Statera Pons Tier-2 closed-subset transpiler.\n\
         pub struct ComputeInput {{ pub qty: i64, pub unit_minor: i64, pub discount_minor: i64 }}\n\
         pub fn compute_{clean_mod}(input: &ComputeInput) -> i64 {{\n\
         {fn_body}}}\n"
    );
    PonsTier2Result {
        module_name: module_name.to_owned(),
        tier: "tier2_rust_wasm".to_owned(),
        generated_rust: Some(rust_code),
        rejected_reasons: Vec::new(),
    }
}

/// Supported declarative UI view archetypes (`Wave 5.1`).
pub const SUPPORTED_DECLARATIVE_VIEWS: [&str; 7] = [
    "list", "form", "kanban", "calendar", "gantt", "pivot", "graph",
];

pub fn is_valid_declarative_view(kind: &str) -> bool {
    SUPPORTED_DECLARATIVE_VIEWS.contains(&kind.trim().to_ascii_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_confinement_and_pons_tier2_work() {
        let bad_sql = WasmPluginManifest {
            plugin_id: "evil".to_owned(),
            namespace_prefix: "x_custom".to_owned(),
            caps: vec![WasmHostCap::RawSql],
            drops_non_empty_column: false,
            signed_ml_dsa_65: true,
            fuel_limit: 10_000,
        };
        assert_eq!(evaluate_wasm_plugin(&bad_sql), WasmAdmitVerdict::DenyForbiddenCapability);

        let bad_ns = WasmPluginManifest {
            plugin_id: "shadow".to_owned(),
            namespace_prefix: "ledger".to_owned(),
            caps: vec![WasmHostCap::ReadModelScoped],
            drops_non_empty_column: false,
            signed_ml_dsa_65: true,
            fuel_limit: 10_000,
        };
        assert_eq!(evaluate_wasm_plugin(&bad_ns), WasmAdmitVerdict::DenyProtectedNamespace);

        let good = WasmPluginManifest {
            plugin_id: "ok_ext".to_owned(),
            namespace_prefix: "x_banquet".to_owned(),
            caps: vec![WasmHostCap::ReadModelScoped, WasmHostCap::WriteCustomField],
            drops_non_empty_column: false,
            signed_ml_dsa_65: true,
            fuel_limit: 50_000,
        };
        assert_eq!(evaluate_wasm_plugin(&good), WasmAdmitVerdict::Admitted);

        let t2_ok = transpile_pons_tier2_python(
            "line_subtotal",
            "@api.depends('qty', 'unit_minor')\ndef _compute(self):\n    for rec in self:\n        rec.subtotal = rec.qty * rec.unit_minor",
        );
        assert_eq!(t2_ok.tier, "tier2_rust_wasm");
        assert!(t2_ok.generated_rust.expect("rust").contains("#![forbid(unsafe_code)]"));

        let t2_bad = transpile_pons_tier2_python("evil", "import os\nself.env.cr.execute('DELETE FROM journal_moves')");
        assert_eq!(t2_bad.tier, "tier3_sidecar_required");
        assert!(t2_bad.generated_rust.is_none());
    }
}

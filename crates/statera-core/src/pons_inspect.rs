//! Pure-Rust static Odoo 19/20 addon analyzer (`statera pons inspect`) and `/json/2/` auth gate
//! mirroring `proof/PonsStaticSafety.lean` and `docs/re/04-pons-orm-views-transpiler.md` §9.
//!
//! Zero Python execution, zero database writes, strict clean-room license firewall (`OEEL-1` /
//! `OPL-1` / proprietary addons are refused immediately).

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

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

fn extract_manifest_string(src: &str, key: &str) -> Option<String> {
    for pat in [format!("'{key}'"), format!("\"{key}\"")] {
        let mut search_from = 0;
        while let Some(idx) = src[search_from..].find(&pat) {
            let after_key = &src[search_from + idx + pat.len()..];
            let trimmed = after_key.trim_start();
            if let Some(after_colon) = trimmed.strip_prefix(':') {
                let val = after_colon.trim_start();
                if let Some(rest) = val.strip_prefix('\'')
                    && let Some((inner, _)) = rest.split_once('\'')
                {
                    return Some(inner.to_owned());
                }
                if let Some(rest) = val.strip_prefix('"')
                    && let Some((inner, _)) = rest.split_once('"')
                {
                    return Some(inner.to_owned());
                }
            }
            search_from += idx + pat.len();
        }
    }
    None
}

fn extract_quoted_rhs(line: &str) -> Option<String> {
    let (_, rhs) = line.split_once('=')?;
    let v = rhs.trim();
    if let Some(rest) = v.strip_prefix('\'')
        && let Some((inner, _)) = rest.split_once('\'')
    {
        return Some(inner.to_owned());
    }
    if let Some(rest) = v.strip_prefix('"')
        && let Some((inner, _)) = rest.split_once('"')
    {
        return Some(inner.to_owned());
    }
    None
}

fn collect_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), std::io::Error> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if path.is_dir() {
            if name_s == "tests" || name_s == "__pycache__" || name_s == ".git" {
                continue;
            }
            collect_files(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

/// Statically inspect an Odoo 19.0/20.0 addon directory cleanly in pure Rust.
pub fn inspect_addon_dir(addon_dir: &Path) -> Result<PonsInspectReport, PonsInspectError> {
    let manifest_path = addon_dir.join("__manifest__.py");
    if !manifest_path.is_file() {
        return Err(PonsInspectError::MissingManifest(
            addon_dir.display().to_string(),
        ));
    }
    let manifest_src = fs::read_to_string(&manifest_path)?;
    let raw_license = extract_manifest_string(&manifest_src, "license")
        .unwrap_or_else(|| "LGPL-3".to_owned());
    let license = AddonLicense::parse(&raw_license);
    if !license.is_osi_allowed() {
        return Err(PonsInspectError::RefusedProprietaryLicense(raw_license));
    }

    let version = extract_manifest_string(&manifest_src, "version").unwrap_or_default();
    let series = if version.starts_with("19.") {
        "19.0".to_owned()
    } else if version.starts_with("18.") {
        "18.0".to_owned()
    } else {
        "20.0".to_owned()
    };

    let has_init_hooks = manifest_src.contains("pre_init_hook")
        || manifest_src.contains("post_init_hook")
        || manifest_src.contains("uninstall_hook");
    let has_external_py = manifest_src.contains("external_dependencies")
        && manifest_src.contains("python");

    let mut all_paths = Vec::new();
    collect_files(addon_dir, &mut all_paths)?;
    all_paths.sort();

    let mut signals = AddonSignals {
        license,
        has_sql: false,
        has_http_route: false,
        has_eval: false,
        has_init_hooks,
        has_external_py,
        has_js_assets: false,
        has_py_methods: false,
    };

    let mut models_found = Vec::new();
    let mut inherits_found = Vec::new();
    let mut models_constraint_count = 0_u64;
    let mut legacy_sql_constraints_count = 0_u64;
    let mut api_depends_count = 0_u64;
    let mut api_constrains_count = 0_u64;
    let mut view_records_count = 0_u64;
    let mut acl_rows_count = 0_u64;
    let mut files = Vec::new();
    let mut total_scanned = 0_u64;
    let mut covered_files = 0_u64;

    for path in all_paths {
        let rel = path
            .strip_prefix(addon_dir)
            .unwrap_or(&path)
            .display()
            .to_string();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();

        if ext == "js" {
            signals.has_js_assets = true;
            files.push(FileFinding {
                path: rel,
                tier: 3,
                reasons: vec!["js".to_owned()],
            });
            continue;
        }
        if file_name == "__manifest__.py" || file_name == "__init__.py" {
            continue;
        }
        if !matches!(ext.as_str(), "py" | "xml" | "csv") {
            continue;
        }
        total_scanned += 1;
        let txt = fs::read_to_string(&path).unwrap_or_default();
        let mut freasons = Vec::new();

        match ext.as_str() {
            "py" => {
                let mut f_has_def = false;
                let mut f_t3 = false;
                for line in txt.lines() {
                    let t = line.trim();
                    if t.starts_with("_name") && t.contains('=')
                        && let Some(m) = extract_quoted_rhs(t)
                        && !models_found.contains(&m)
                    {
                        models_found.push(m);
                    }
                    if t.starts_with("_inherit") && t.contains('=')
                        && let Some(m) = extract_quoted_rhs(t)
                        && !inherits_found.contains(&m)
                    {
                        inherits_found.push(m);
                    }
                    if t.starts_with("def ") {
                        f_has_def = true;
                        signals.has_py_methods = true;
                    }
                }
                models_constraint_count += u64::try_from(txt.matches("models.Constraint(").count()).unwrap_or(0);
                legacy_sql_constraints_count += u64::try_from(txt.matches("_sql_constraints").count()).unwrap_or(0);
                api_depends_count += u64::try_from(txt.matches("@api.depends").count()).unwrap_or(0);
                api_constrains_count += u64::try_from(txt.matches("@api.constrains").count()).unwrap_or(0);

                if txt.contains("cr.execute") || txt.contains(".env.cr") || txt.contains("SQL(") {
                    signals.has_sql = true;
                    f_t3 = true;
                    freasons.push("sql".to_owned());
                }
                if txt.contains("@http.route") || txt.contains("http.Controller") {
                    signals.has_http_route = true;
                    f_t3 = true;
                    freasons.push("http".to_owned());
                }
                if txt.contains("safe_eval(") || txt.contains(" eval(") {
                    signals.has_eval = true;
                    f_t3 = true;
                    freasons.push("eval".to_owned());
                }

                let ftier = if f_t3 {
                    3
                } else if f_has_def {
                    2
                } else {
                    1
                };
                if ftier <= 2 {
                    covered_files += 1;
                }
                files.push(FileFinding {
                    path: rel,
                    tier: ftier,
                    reasons: freasons,
                });
            }
            "xml" => {
                view_records_count += u64::try_from(txt.matches("model=\"ir.ui.view\"").count()).unwrap_or(0);
                covered_files += 1;
                files.push(FileFinding {
                    path: rel,
                    tier: 1,
                    reasons: Vec::new(),
                });
            }
            "csv" => {
                if file_name == "ir.model.access.csv" || file_name == "ir.access.csv" {
                    let rows = txt.lines().filter(|l| !l.trim().is_empty()).count().saturating_sub(1);
                    acl_rows_count += u64::try_from(rows).unwrap_or(0);
                }
                covered_files += 1;
                files.push(FileFinding {
                    path: rel,
                    tier: 1,
                    reasons: Vec::new(),
                });
            }
            _ => {}
        }
    }

    let mut reasons = Vec::new();
    if signals.has_sql {
        reasons.push("sql".to_owned());
    }
    if signals.has_http_route {
        reasons.push("http".to_owned());
    }
    if signals.has_eval {
        reasons.push("eval".to_owned());
    }
    if signals.has_init_hooks {
        reasons.push("hooks".to_owned());
    }
    if signals.has_external_py {
        reasons.push("external_python".to_owned());
    }
    if signals.has_js_assets {
        reasons.push("js".to_owned());
    }
    if legacy_sql_constraints_count > 0 {
        reasons.push("legacy_sql_constraints".to_owned());
    }

    let server_tier = classify_server_tier(signals).tier_number();
    let module_tier = classify_full_module(signals).tier_number();
    let addon = addon_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("addon")
        .to_owned();

    Ok(PonsInspectReport {
        spec: "statera.pons.inspect/1".to_owned(),
        addon,
        series,
        license: raw_license,
        module_tier,
        server_tier,
        auto_coverage_pct: coverage_pct(covered_files, total_scanned),
        models_found,
        inherits_found,
        models_constraint_count,
        legacy_sql_constraints_count,
        api_depends_count,
        api_constrains_count,
        view_records_count,
        acl_rows_count,
        reasons,
        files,
    })
}

pub fn render_inspect_markdown(r: &PonsInspectReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Pons Inspect Report — `{}`", r.addon);
    let _ = writeln!(
        out,
        "\n- **Series:** {} · **License:** `{}` · **Module Tier:** {} · **Server Tier:** {} · **Auto Coverage:** {}%",
        r.series, r.license, r.module_tier, r.server_tier, r.auto_coverage_pct
    );
    let _ = writeln!(
        out,
        "- **Models:** {} · **Inherits:** {} · **`models.Constraint`:** {} · **`@api.depends`:** {} · **`@api.constrains`:** {} · **Views:** {} · **ACLs:** {}",
        r.models_found.len(),
        r.inherits_found.len(),
        r.models_constraint_count,
        r.api_depends_count,
        r.api_constrains_count,
        r.view_records_count,
        r.acl_rows_count
    );
    if !r.reasons.is_empty() {
        let _ = writeln!(out, "- **Tier-3 / Gate Reasons:** `{}`", r.reasons.join(", "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firewall_refuses_oeel_and_classifies_static_vs_tier3() {
        let oeel = AddonSignals {
            license: AddonLicense::Oeel1,
            has_sql: false,
            has_http_route: false,
            has_eval: false,
            has_init_hooks: false,
            has_external_py: false,
            has_js_assets: false,
            has_py_methods: false,
        };
        assert_eq!(
            classify_full_module(oeel),
            InspectTier::RefusedProprietaryLicense
        );

        let static_mod = AddonSignals {
            license: AddonLicense::Lgpl3,
            ..oeel
        };
        assert_eq!(classify_full_module(static_mod), InspectTier::Tier1Static);

        let js_mod = AddonSignals {
            has_js_assets: true,
            ..static_mod
        };
        assert_eq!(classify_full_module(js_mod), InspectTier::Tier3SidecarBridge);

        assert_eq!(
            check_json2_auth(true, true, true),
            Json2AuthDecision::DenyReadonlyScope
        );
        assert_eq!(check_json2_auth(true, true, false), Json2AuthDecision::Allow);
        assert_eq!(coverage_pct(4, 5), 80);

        // Adversarial single-line manifest parsing must catch OEEL-1 anywhere on the line!
        let single_line = "{'name': 'Proprietary', 'version': '19.0.1.0', 'license': 'OEEL-1'}";
        assert_eq!(
            extract_manifest_string(single_line, "license").as_deref(),
            Some("OEEL-1")
        );
        assert_eq!(
            AddonLicense::parse(extract_manifest_string(single_line, "license").as_deref().unwrap_or("")),
            AddonLicense::Oeel1
        );
    }
}

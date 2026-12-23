//! Phase 5 Extensibility & WASM Confinement Kernel (`D21`, `O9`):
//! - 1-to-1 Rust mirror of `proof/WasmCapabilityConfinement.lean`
//! - `Pons` Tier-2 closed-subset Python `@api.depends` AST → safe `#![forbid(unsafe_code)]` Rust codegen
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
    let Some(rest) = ns.strip_prefix("x_") else {
        return true;
    };
    rest.is_empty()
        || !rest.chars().any(|c| c.is_ascii_alphanumeric())
        || !rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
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

/// Hard upper bound on WASM plugin execution fuel (prevents unbounded CPU-DoS loops).
pub const MAX_WASM_FUEL: u64 = 10_000_000;
/// Hard upper bound on WASM plugin module bytecode size (2 MiB).
pub const MAX_WASM_BYTES: usize = 2 * 1024 * 1024;

pub fn evaluate_wasm_plugin(m: &WasmPluginManifest) -> WasmAdmitVerdict {
    if !m.signed_ml_dsa_65 {
        WasmAdmitVerdict::DenyUnsigned
    } else if m.fuel_limit == 0 || m.fuel_limit > MAX_WASM_FUEL {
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

/// Maximum linear memory pages permitted for a WASM extension (`256 * 64 KiB = 16 MiB`).
pub const MAX_WASM_MEMORY_PAGES: u32 = 256;

fn read_leb128_u32(bytes: &[u8], pos: &mut usize) -> Result<u32, &'static str> {
    let mut val = 0_u32;
    let mut shift = 0_u32;
    for _ in 0..5 {
        let b = *bytes.get(*pos).ok_or("truncated WASM LEB128 integer")?;
        *pos += 1;
        if shift == 28 && b > 0x0f {
            return Err("non-canonical WASM LEB128 u32 overflow");
        }
        val |= u32::from(b & 0x7f).checked_shl(shift).ok_or("WASM LEB128 overflow")?;
        if (b & 0x80) == 0 {
            if shift > 0 && b == 0 {
                return Err("non-canonical zero-padded WASM LEB128 integer");
            }
            return Ok(val);
        }
        shift += 7;
    }
    Err("overlong WASM LEB128 integer")
}

/// Wasm 2.0 §5.5.2 standard section order: `DataCount` (12) sits between Element (9) and Code (10).
const fn wasm_section_order(sec_id: u8) -> Option<u8> {
    match sec_id {
        1..=9 => Some(sec_id),
        12 => Some(10),
        10 => Some(11),
        11 => Some(12),
        _ => None,
    }
}

/// Structural WebAssembly 2.0 binary validator (`#![forbid(unsafe_code)]`, zero deps):
/// checks bytecode cap, magic/version, well-formed Wasm 2.0 strictly-ordered sections to EOF,
/// canonical minimal LEB128, ZERO imports (empty Linker), at most 1 linear memory with explicit
/// upper bound `<= MAX_WASM_MEMORY_PAGES` (16 MiB), and zero trailing section garbage.
pub fn validate_wasm_binary_structure(wasm_bytes: &[u8]) -> Result<(), String> {
    if wasm_bytes.len() > MAX_WASM_BYTES {
        return Err(format!("WASM module exceeds {MAX_WASM_BYTES} byte cap"));
    }
    if wasm_bytes.len() < 8 || &wasm_bytes[0..4] != b"\0asm" || &wasm_bytes[4..8] != b"\x01\0\0\0" {
        return Err("invalid WebAssembly 1.0 magic/version header".to_owned());
    }
    let mut pos = 8_usize;
    let mut prev_order = 0_u8;
    while pos < wasm_bytes.len() {
        let sec_id = wasm_bytes[pos];
        pos += 1;
        if sec_id != 0 {
            let ord = wasm_section_order(sec_id)
                .ok_or_else(|| format!("unsupported WebAssembly section id {sec_id}"))?;
            if ord <= prev_order {
                return Err(format!("duplicate or out-of-order WebAssembly section id {sec_id}"));
            }
            prev_order = ord;
        }
        let sec_len = usize::try_from(read_leb128_u32(wasm_bytes, &mut pos).map_err(str::to_owned)?)
            .map_err(|_| "WASM section length overflow".to_owned())?;
        let end = pos.checked_add(sec_len).ok_or("WASM section length overflow")?;
        if end > wasm_bytes.len() {
            return Err("truncated WebAssembly section".to_owned());
        }
        let sec = &wasm_bytes[pos..end];
        if sec_id == 2 {
            let mut p = 0_usize;
            let import_count = read_leb128_u32(sec, &mut p).map_err(str::to_owned)?;
            if import_count > 0 {
                return Err(format!("WASM module declares {import_count} forbidden host import(s)"));
            }
            if p != sec.len() {
                return Err("trailing garbage bytes in WebAssembly Import section".to_owned());
            }
        } else if sec_id == 5 {
            let mut p = 0_usize;
            let mem_count = read_leb128_u32(sec, &mut p).map_err(str::to_owned)?;
            if mem_count > 1 {
                return Err(format!("WASM multi-memory forbidden ({mem_count} memories declared)"));
            }
            if mem_count == 1 {
                let flags = *sec.get(p).ok_or("truncated WASM memory limits")?;
                p += 1;
                if flags != 1 {
                    return Err(format!("WASM memory MUST declare an explicit max page limit (flags=1, got {flags})"));
                }
                let min_pages = read_leb128_u32(sec, &mut p).map_err(str::to_owned)?;
                if min_pages > MAX_WASM_MEMORY_PAGES {
                    return Err(format!("WASM initial memory {min_pages} pages exceeds {MAX_WASM_MEMORY_PAGES}-page (16 MiB) cap"));
                }
                let max_pages = read_leb128_u32(sec, &mut p).map_err(str::to_owned)?;
                if max_pages < min_pages || max_pages > MAX_WASM_MEMORY_PAGES {
                    return Err(format!("WASM max memory {max_pages} pages invalid or exceeds {MAX_WASM_MEMORY_PAGES}-page cap"));
                }
            }
            if p != sec.len() {
                return Err("trailing garbage bytes in WebAssembly Memory section".to_owned());
            }
        }
        pos = end;
    }
    Ok(())
}

// ── 2. `Pons` Tier-2 Closed-Subset Python → Rust Transpiler ─────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PonsTier2Result {
    pub module_name: String,
    pub tier: String,
    pub generated_rust: Option<String>,
    pub rejected_reasons: Vec<String>,
}

/// Transpile a closed-subset Python `@api.depends` pure compute snippet into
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
        ("cr.execute", "forbidden raw SQL bypass"),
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

    // Closed-subset arithmetic expression detector with strict allowlist lexer:
    // ONLY `rec.qty`, `rec.unit_minor`, `rec.discount_minor`, unsigned integer literals, `(`, `)`, `+`, `-`, `*`.
    let mut fn_body: Option<String> = None;
    for line in python_src.lines() {
        let t = line.trim();
        if let Some((_, rhs)) = t.split_once('=')
            && rhs.contains("rec.")
        {
            let mut safe_expr = String::new();
            let mut paren_depth: i32 = 0;
            let mut expect_operand = true;
            let mut chars = rhs.trim().chars().peekable();
            while let Some(&ch) = chars.peek() {
                if ch.is_ascii_whitespace() {
                    chars.next();
                    safe_expr.push(' ');
                } else if ch == '(' {
                    if !expect_operand {
                        return PonsTier2Result { module_name: module_name.to_owned(), tier: "tier3_sidecar_required".to_owned(), generated_rust: None, rejected_reasons: vec!["unexpected '(' in Tier-2 arithmetic expression".to_owned()] };
                    }
                    paren_depth += 1;
                    chars.next();
                    safe_expr.push(ch);
                } else if ch == ')' {
                    if expect_operand || paren_depth <= 0 {
                        return PonsTier2Result { module_name: module_name.to_owned(), tier: "tier3_sidecar_required".to_owned(), generated_rust: None, rejected_reasons: vec!["unbalanced ')' in Tier-2 arithmetic expression".to_owned()] };
                    }
                    paren_depth -= 1;
                    chars.next();
                    safe_expr.push(ch);
                } else if matches!(ch, '+' | '-' | '*') {
                    if expect_operand && ch != '-' {
                        return PonsTier2Result { module_name: module_name.to_owned(), tier: "tier3_sidecar_required".to_owned(), generated_rust: None, rejected_reasons: vec![format!("malformed operator '{ch}' in Tier-2 arithmetic expression")] };
                    }
                    expect_operand = true;
                    chars.next();
                    safe_expr.push(ch);
                } else if ch.is_ascii_digit() {
                    if !expect_operand {
                        return PonsTier2Result { module_name: module_name.to_owned(), tier: "tier3_sidecar_required".to_owned(), generated_rust: None, rejected_reasons: vec!["missing operator before literal in Tier-2 expression".to_owned()] };
                    }
                    while let Some(&d) = chars.peek() {
                        if d.is_ascii_digit() { safe_expr.push(d); chars.next(); } else { break; }
                    }
                    expect_operand = false;
                } else if ch.is_ascii_alphabetic() || ch == '_' {
                    if !expect_operand {
                        return PonsTier2Result { module_name: module_name.to_owned(), tier: "tier3_sidecar_required".to_owned(), generated_rust: None, rejected_reasons: vec!["missing operator before identifier in Tier-2 expression".to_owned()] };
                    }
                    let mut ident = String::new();
                    while let Some(&c) = chars.peek() {
                        if c.is_ascii_alphanumeric() || c == '_' || c == '.' { ident.push(c); chars.next(); } else { break; }
                    }
                    match ident.as_str() {
                        "rec.qty" => safe_expr.push_str("input.qty"),
                        "rec.unit_minor" => safe_expr.push_str("input.unit_minor"),
                        "rec.discount_minor" => safe_expr.push_str("input.discount_minor"),
                        _ => {
                            return PonsTier2Result {
                                module_name: module_name.to_owned(),
                                tier: "tier3_sidecar_required".to_owned(),
                                generated_rust: None,
                                rejected_reasons: vec![format!("unsupported identifier '{ident}' outside closed-subset Tier-2 compute")],
                            };
                        }
                    }
                    expect_operand = false;
                } else {
                    return PonsTier2Result {
                        module_name: module_name.to_owned(),
                        tier: "tier3_sidecar_required".to_owned(),
                        generated_rust: None,
                        rejected_reasons: vec![format!("illegal token '{ch}' outside closed-subset Tier-2 arithmetic")],
                    };
                }
            }
            if paren_depth != 0 || expect_operand || safe_expr.trim().is_empty() {
                return PonsTier2Result {
                    module_name: module_name.to_owned(),
                    tier: "tier3_sidecar_required".to_owned(),
                    generated_rust: None,
                    rejected_reasons: vec!["unbalanced parentheses or incomplete arithmetic expression".to_owned()],
                };
            }
            fn_body = Some(format!("    {}\n", safe_expr.trim()));
            break;
        }
    }
    let Some(fn_body) = fn_body else {
        return PonsTier2Result {
            module_name: module_name.to_owned(),
            tier: "tier3_sidecar_required".to_owned(),
            generated_rust: None,
            rejected_reasons: vec!["no closed-subset rec.* arithmetic assignment found for Tier-2 transpilation".to_owned()],
        };
    };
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

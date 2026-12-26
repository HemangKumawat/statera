//! Declarative Community Cartridge Registry (`cartridges/registry.toml`) & Ring-2 Manifest
//! Parser/Validator (zero new dependencies, strict Ring-2 `x_*` confinement).

use serde::{Deserialize, Serialize};

/// Canonical public cartridge registry URL derived from `Cargo.toml` (`override via STATERA_REGISTRY_URL`).
pub fn default_registry_url() -> String {
    format!(
        "https://raw.githubusercontent.com/{}/main/cartridges/registry.toml",
        crate::ota_update::default_github_repo_slug()
    )
}

/// Offline-bundled copy of Statera's official `cartridges/registry.toml`.
pub const BUNDLED_REGISTRY_TOML: &str = include_str!("../../../cartridges/registry.toml");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub slug: String,
    pub name: String,
    pub source_suite: String,
    pub category: String,
    pub profile: String,
    pub provides_model: String,
    pub required_module: String,
    pub chart: String,
    pub license: String,
    pub verified_official: bool,
    pub manifest_url: String,
    pub summary: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedCartridgeManifest {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub ring: u8,
    pub source_suite: String,
    pub summary: String,
    pub profile: Option<String>,
    pub provides_model: String,
    pub chart_of_accounts: Vec<String>,
    pub custom_objects: Vec<String>,
    pub fields: Vec<String>,
}

pub fn default_cartridge_fields() -> Vec<String> {
    vec!["title".to_owned(), "status".to_owned(), "notes".to_owned()]
}

fn validate_fields(fields: &[String]) -> Result<Vec<String>, String> {
    if fields.is_empty() {
        return Ok(default_cartridge_fields());
    }
    if fields.len() > 24 {
        return Err("Cartridge manifest 'fields' cannot exceed 24 columns".to_owned());
    }
    let mut out = Vec::with_capacity(fields.len());
    for raw in fields {
        let clean = raw.trim().to_ascii_lowercase();
        if clean.is_empty()
            || clean.len() > 48
            || !clean
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            return Err(format!(
                "Cartridge field '{raw}' must be 1..=48 ASCII [a-z0-9_] chars"
            ));
        }
        if !out.contains(&clean) {
            out.push(clean);
        }
    }
    Ok(out)
}

/// Secondary `custom_objects` declared by official bundled cartridges (`ngo-verein-de`,
/// `university-lab-de`, `science-lab-eln`, etc.) protected from community shadowing.
pub const OFFICIAL_SECONDARY_MODELS: &[&str] = &[
    "x_community.commitment", "x_community.consent_record", "x_community.live_idea",
    "x_community.meeting_request", "x_community.outreach_venue", "x_community.reimbursement",
    "x_ngo.ad_grant", "x_ngo.aeo_article", "x_ngo.chapter", "x_ngo.course", "x_ngo.donation",
    "x_ngo.field_device", "x_ngo.grant", "x_ngo.legal_review", "x_ngo.media_approval",
    "x_ngo.member", "x_ngo.outreach_org", "x_ngo.partner_checkin", "x_ngo.promo_drop",
    "x_ngo.social_channel", "x_ngo.stipend", "x_ngo.target_group", "x_ngo.verified_quote",
    "x_ngo.watch_item", "x_ngo.zpp_packet",
    "x_sci.archive_bag", "x_sci.booking_usage", "x_sci.chemical_lot", "x_sci.dataset_run",
    "x_sci.experiment", "x_sci.hpc_run", "x_sci.sample_aliquot",
    "x_uni.grant", "x_uni.hiwi_contract", "x_uni.instrument",
];

/// Case-insensitive anti-shadowing check covering built-in cartridges, `registry.toml`,
/// and every official secondary `custom_objects` model.
#[must_use]
pub fn is_official_reserved_model(model: &str, reg_entries: &[RegistryEntry]) -> bool {
    let m = model.trim();
    crate::modules::BUILTIN_CARTRIDGES.iter().any(|b| b.provides_model.eq_ignore_ascii_case(m))
        || reg_entries.iter().any(|r| r.provides_model.eq_ignore_ascii_case(m))
        || OFFICIAL_SECONDARY_MODELS.iter().any(|o| o.eq_ignore_ascii_case(m))
}

fn toml_str(tbl: &toml::Table, key: &str) -> Option<String> {
    tbl.get(key).and_then(toml::Value::as_str).map(ToOwned::to_owned)
}

fn toml_str_list(tbl: &toml::Table, key: &str) -> Result<Vec<String>, String> {
    let Some(val) = tbl.get(key) else { return Ok(Vec::new()); };
    let Some(arr) = val.as_array() else { return Err(format!("TOML field '{key}' must be an array of strings")); };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str() else { return Err(format!("TOML array '{key}' must contain only strings")); };
        let t = s.trim();
        if !t.is_empty() { out.push(t.to_owned()); }
    }
    Ok(out)
}

fn validate_cartridge_capability(cap: &str) -> Result<(), String> {
    let c = cap.trim().to_ascii_lowercase();
    if matches!(
        c.as_str(),
        "read_model_scoped" | "write_custom_field" | "emit_signed_webhook" | "read_company_profile" | "ui_panel_render"
    ) {
        Ok(())
    } else {
        Err(format!("Extension cartridge capability '{cap}' is not in the safe extension allowlist"))
    }
}

/// Parse `[[cartridge]]` entries from a Statera `registry.toml` using a strict RFC-compliant TOML parser.
#[must_use]
pub fn parse_registry_toml(raw: &str) -> Vec<RegistryEntry> {
    let Ok(doc) = toml::from_str::<toml::Table>(raw) else { return Vec::new(); };
    let Some(arr) = doc.get("cartridge").and_then(toml::Value::as_array) else { return Vec::new(); };
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let Some(t) = entry.as_table() else { continue; };
        let slug = toml_str(t, "slug").or_else(|| toml_str(t, "id")).unwrap_or_default();
        if slug.trim().is_empty() { continue; }
        let mut fields = toml_str_list(t, "fields").unwrap_or_default();
        if fields.is_empty() { fields = default_cartridge_fields(); }
        out.push(RegistryEntry {
            slug: slug.trim().to_owned(),
            name: toml_str(t, "name").unwrap_or_default(),
            source_suite: toml_str(t, "source_suite").unwrap_or_else(|| "Statera Vertical".to_owned()),
            category: toml_str(t, "category").unwrap_or_else(|| "Community".to_owned()),
            profile: toml_str(t, "profile").unwrap_or_default(),
            provides_model: toml_str(t, "provides_model").unwrap_or_default(),
            required_module: toml_str(t, "required_module").unwrap_or_else(|| "core-ledger".to_owned()),
            chart: toml_str(t, "chart").unwrap_or_else(|| "SKR03".to_owned()),
            license: toml_str(t, "license").unwrap_or_else(|| "MIT OR Apache-2.0".to_owned()),
            verified_official: t.get("verified_official").and_then(toml::Value::as_bool).unwrap_or(false),
            manifest_url: toml_str(t, "manifest_url").unwrap_or_default(),
            summary: toml_str(t, "summary").unwrap_or_default(),
            fields,
        });
    }
    out
}

/// Lookup an entry by slug (case-insensitive).
#[must_use]
pub fn find_registry_entry(entries: &[RegistryEntry], slug: &str) -> Option<RegistryEntry> {
    let want = slug.trim().to_ascii_lowercase();
    entries.iter().find(|e| e.slug.eq_ignore_ascii_case(&want)).cloned()
}

/// Filter registry entries by case-insensitive keyword across slug, name, suite, category, model, chart & summary.
#[must_use]
pub fn search_registry(entries: &[RegistryEntry], query: &str) -> Vec<RegistryEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .filter(|e| {
            e.slug.to_ascii_lowercase().contains(&q)
                || e.name.to_ascii_lowercase().contains(&q)
                || e.source_suite.to_ascii_lowercase().contains(&q)
                || e.category.to_ascii_lowercase().contains(&q)
                || e.provides_model.to_ascii_lowercase().contains(&q)
                || e.chart.to_ascii_lowercase().contains(&q)
                || e.summary.to_ascii_lowercase().contains(&q)
        })
        .cloned()
        .collect()
}

/// Render a clean, self-contained, re-uploadable Ring-2 `manifest.toml` for a registry entry or custom pack.
#[must_use]
pub fn render_cartridge_manifest_toml(
    slug: &str,
    name: &str,
    source_suite: &str,
    summary: &str,
    provides_model: &str,
    fields: &[String],
) -> String {
    let safe_fields: Vec<String> = if fields.is_empty() {
        default_cartridge_fields()
    } else {
        fields.to_vec()
    };
    let fields_toml = safe_fields
        .iter()
        .map(|f| format!("\"{}\"", f.replace('"', "")))
        .collect::<Vec<_>>()
        .join(", ");
    let ver = crate::ota_update::compiled_release_version();
    format!(
        "id = \"{}\"\nname = \"{}\"\nversion = \"{ver}\"\nlicense = \"MIT OR Apache-2.0\"\nring = 2\nsource_suite = \"{}\"\nsummary = \"{}\"\nprovides_model = \"{}\"\ncustom_objects = [\"{}\"]\nfields = [{}]\ncapabilities = [\"read_model_scoped\", \"write_custom_field\", \"emit_signed_webhook\"]\n",
        slug.replace('"', ""),
        name.replace('"', ""),
        source_suite.replace('"', ""),
        summary.replace('"', "'"),
        provides_model.replace('"', ""),
        provides_model.replace('"', ""),
        fields_toml,
    )
}

/// Parse and enforce strict extension-layer confinement on a declarative cartridge `manifest.toml`
/// or an exported `kind = "openui_miniapp"` mini-app `.toml`.
/// Uses strict RFC-compliant TOML parsing (no nested-table flattening, quote-safe arrays/comments)
/// and rejects invalid slugs/fields, unknown capabilities, or non-`x_*` models.
pub fn parse_and_validate_cartridge_manifest(raw: &str) -> Result<ParsedCartridgeManifest, String> {
    let doc = toml::from_str::<toml::Table>(raw).map_err(|e| format!("Invalid cartridge manifest TOML: {e}"))?;
    if toml_str(&doc, "kind").is_some_and(|k| k.trim().eq_ignore_ascii_case("openui_miniapp")) {
        return parse_openui_miniapp_manifest(&doc);
    }
    let slug = toml_str(&doc, "id").or_else(|| toml_str(&doc, "slug")).unwrap_or_default().trim().to_ascii_lowercase();
    let mut name = toml_str(&doc, "name").unwrap_or_default().trim().to_owned();
    let version = toml_str(&doc, "version").unwrap_or_else(|| crate::ota_update::compiled_release_version().to_owned());
    let source_suite = toml_str(&doc, "source_suite").unwrap_or_else(|| "Community".to_owned());
    let summary = toml_str(&doc, "summary").unwrap_or_default();
    let profile = toml_str(&doc, "profile").map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let provides_model = toml_str(&doc, "provides_model").unwrap_or_default();
    let chart_of_accounts = toml_str_list(&doc, "chart_of_accounts")?;
    let custom_objects = toml_str_list(&doc, "custom_objects")?;
    let raw_fields = toml_str_list(&doc, "fields")?;
    for cap in toml_str_list(&doc, "capabilities")? {
        validate_cartridge_capability(&cap)?;
    }
    let ring = match doc.get("ring") {
        Some(toml::Value::Integer(2)) => 2_u8,
        Some(toml::Value::Integer(other)) => {
            return Err(format!("Cartridge manifest must declare ring = 2 (got ring = {other}); core layer mutation forbidden"));
        }
        Some(_) => return Err("manifest 'ring' must be an integer (2)".to_owned()),
        None => return Err("Cartridge manifest must explicitly declare 'ring = 2'".to_owned()),
    };
    if slug.is_empty() || slug.len() > 64 || !slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("Cartridge manifest 'id'/'slug' must be 1..=64 ASCII [a-z0-9-] chars".to_owned());
    }
    if crate::modules::find_module(&slug).is_some() {
        return Err(format!("Extension cartridge slug '{slug}' collides with a built-in workspace module ID"));
    }
    if name.is_empty() {
        name.clone_from(&slug);
    }
    let valid_x_model = |m: &str| {
        m.strip_prefix("x_").is_some_and(|rest| !rest.is_empty() && rest.chars().any(|c| c.is_ascii_alphanumeric()))
            && m.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    };
    let custom_objects: Vec<String> = custom_objects.into_iter().map(|s| s.trim().to_owned()).collect();
    for obj in &custom_objects {
        if !valid_x_model(obj) {
            return Err(format!("Extension custom object '{obj}' must be namespaced under 'x_*' with [A-Za-z0-9_.]"));
        }
    }
    let mut provides_model = provides_model.trim().to_owned();
    if provides_model.is_empty() {
        provides_model = custom_objects
            .first()
            .cloned()
            .unwrap_or_else(|| format!("x_{}.record", slug.replace('-', "_")));
    }
    if !valid_x_model(&provides_model) {
        return Err(format!("Extension provides_model '{provides_model}' must start with 'x_' with [A-Za-z0-9_.]"));
    }
    let fields = validate_fields(&raw_fields)?;
    Ok(ParsedCartridgeManifest {
        slug,
        name,
        version,
        ring,
        source_suite,
        summary,
        profile,
        provides_model,
        chart_of_accounts,
        custom_objects,
        fields,
    })
}

fn parse_openui_miniapp_manifest(doc: &toml::Table) -> Result<ParsedCartridgeManifest, String> {
    if let Some(ring_val) = doc.get("ring")
        && ring_val != &toml::Value::Integer(2)
    {
        return Err("OpenUI mini-app cartridge cannot mutate core layers (ring must be omitted or 2)".to_owned());
    }
    let meta = doc
        .get("cartridge")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "OpenUI mini-app TOML requires a [cartridge] table".to_owned())?;
    let openui = doc
        .get("openui")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| "OpenUI mini-app TOML requires an [openui] table".to_owned())?;
    let code = toml_str(openui, "code").unwrap_or_default();
    if code.trim().is_empty() || code.len() > 24_000 || !code.contains("Surface(") {
        return Err("OpenUI mini-app [openui].code must contain a valid Surface(...) definition (<= 24 KiB)".to_owned());
    }
    let slug = toml_str(meta, "slug")
        .or_else(|| toml_str(meta, "id"))
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if slug.is_empty() || slug.len() > 64 || !slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("OpenUI mini-app [cartridge].slug must be 1..=64 ASCII [a-z0-9-] chars".to_owned());
    }
    if crate::modules::find_module(&slug).is_some() {
        return Err(format!("OpenUI mini-app slug '{slug}' collides with a built-in workspace module ID"));
    }
    let mut name = toml_str(meta, "name").unwrap_or_default().trim().to_owned();
    if name.is_empty() {
        name.clone_from(&slug);
    }
    let version = toml_str(meta, "version")
        .unwrap_or_else(|| crate::ota_update::compiled_release_version().to_owned());
    let summary = toml_str(meta, "description")
        .or_else(|| toml_str(meta, "summary"))
        .unwrap_or_else(|| "Imported OpenUI Mini-App".to_owned());
    let provides_model = format!("x_miniapp_{}.entry", slug.replace('-', "_"));
    let raw_fields = toml_str_list(meta, "fields")?;
    let fields = validate_fields(&raw_fields)?;
    Ok(ParsedCartridgeManifest {
        slug,
        name,
        version,
        ring: 2,
        source_suite: "OpenUI Mini-App".to_owned(),
        summary,
        profile: None,
        provides_model: provides_model.clone(),
        chart_of_accounts: Vec::new(),
        custom_objects: vec![provides_model],
        fields,
    })
}

fn scan_toml_for_forbidden_keys(val: &toml::Value, forbidden: &[&str]) -> Result<(), String> {
    match val {
        toml::Value::Table(tbl) => {
            for (k, v) in tbl {
                if forbidden.iter().any(|f| k.eq_ignore_ascii_case(f)) {
                    return Err(format!("Unsigned community packs must be pure declarative schemas (forbidden key '{k}')"));
                }
                scan_toml_for_forbidden_keys(v, forbidden)?;
            }
        }
        toml::Value::Array(arr) => {
            for item in arr {
                scan_toml_for_forbidden_keys(item, forbidden)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Verify that an unsigned community extension pack is strictly pure-declarative `x_*` schema-only
/// (zero executable code keys at any nesting depth and zero shadowing of any built-in or official slug/model).
pub fn validate_unsigned_community_manifest(raw: &str, parsed: &ParsedCartridgeManifest) -> Result<(), String> {
    const FORBIDDEN_EXEC_KEYS: &[&str] = &[
        "wasm", "wasm_path", "wasm_base64", "wasm_url", "wasm_bytes", "binary", "exec", "command", "script",
    ];
    let doc = toml::from_str::<toml::Value>(raw).map_err(|e| format!("Invalid community manifest TOML: {e}"))?;
    scan_toml_for_forbidden_keys(&doc, FORBIDDEN_EXEC_KEYS)?;
    let clean_slug = parsed.slug.trim().to_ascii_lowercase();
    let reg_all = parse_registry_toml(BUNDLED_REGISTRY_TOML);
    let shadows_slug = crate::modules::find_builtin_cartridge(&clean_slug).is_some()
        || find_registry_entry(&reg_all, &clean_slug).is_some();
    let shadows_model = std::iter::once(parsed.provides_model.as_str())
        .chain(parsed.custom_objects.iter().map(String::as_str))
        .any(|m| is_official_reserved_model(m, &reg_all));
    if shadows_slug || shadows_model {
        return Err(format!("Unsigned community pack cannot shadow official cartridge slug or model ('{clean_slug}')"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_registry_contains_verticals_and_extra_feature_packs() {
        let all = parse_registry_toml(BUNDLED_REGISTRY_TOML);
        assert!(all.len() >= 28, "expected 8 verticals + 20 extra packs, got {}", all.len());
        assert!(search_registry(&all, "ngo").iter().any(|e| e.slug == "ngo-verein-de"));
        assert!(search_registry(&all, "university").iter().any(|e| e.slug == "university-lab-de"));
        assert!(search_registry(&all, "plm").iter().any(|e| e.slug == "addon-plm"));
        assert!(search_registry(&all, "hotel").iter().any(|e| e.slug == "addon-hotel-pms"));
        assert!(search_registry(&all, "courses").iter().any(|e| e.slug == "addon-courses-portal"));
        assert!(search_registry(&all, "vouchers").iter().any(|e| e.slug == "addon-vouchers-loyalty"));
        let pms = find_registry_entry(&all, "addon-hotel-pms").expect("pms");
        assert!(pms.fields.iter().any(|f| f == "room_no"));
        let toml = render_cartridge_manifest_toml(&pms.slug, &pms.name, &pms.source_suite, &pms.summary, &pms.provides_model, &pms.fields);
        let parsed = parse_and_validate_cartridge_manifest(&toml).expect("round-trip manifest");
        assert_eq!(parsed.slug, "addon-hotel-pms");
        assert_eq!(parsed.fields, pms.fields);
    }

    #[test]
    fn ring0_and_non_namespaced_manifests_are_rejected() {
        assert!(parse_and_validate_cartridge_manifest("id = \"evil\"\nring = 0\n").is_err());
        assert!(
            parse_and_validate_cartridge_manifest(
                "id = \"evil\"\nring = 2\nprovides_model = \"account.move\"\n"
            )
            .is_err()
        );
        let ok = parse_and_validate_cartridge_manifest(
            "id = \"my-clinic\"\nname = \"Clinic Pack\"\nring = 2\ncustom_objects = [\"x_clinic.patient\"]\n",
        )
        .expect("valid manifest");
        assert_eq!(ok.provides_model, "x_clinic.patient");
    }
}

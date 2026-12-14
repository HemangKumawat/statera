//! Declarative Community Cartridge Registry (`cartridges/registry.toml`) & Ring-2 Manifest
//! Parser/Validator (zero new dependencies, strict Ring-2 `x_*` confinement).

use serde::{Deserialize, Serialize};

/// Canonical public GitHub raw registry URL (git-auditable, PR-submittable, zero hosted server).
pub const DEFAULT_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/HemangKumawat/statera/main/cartridges/registry.toml";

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

fn unquote(raw: &str) -> String {
    raw.trim().trim_matches('"').trim_matches('\'').to_owned()
}

fn parse_string_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim().trim_start_matches('[').trim_end_matches(']');
    trimmed
        .split(',')
        .map(unquote)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Parse line-oriented `[[cartridge]]` entries from a Statera `registry.toml`.
#[must_use]
pub fn parse_registry_toml(raw: &str) -> Vec<RegistryEntry> {
    let mut out = Vec::new();
    let mut cur: Option<RegistryEntry> = None;
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t == "[[cartridge]]" {
            if let Some(item) = cur.take()
                && !item.slug.is_empty()
            {
                out.push(item);
            }
            cur = Some(RegistryEntry {
                slug: String::new(),
                name: String::new(),
                source_suite: "Statera Vertical".to_owned(),
                category: "Community".to_owned(),
                profile: String::new(),
                provides_model: String::new(),
                required_module: "core-ledger".to_owned(),
                chart: "SKR03".to_owned(),
                license: "MIT OR Apache-2.0".to_owned(),
                verified_official: false,
                manifest_url: String::new(),
                summary: String::new(),
                fields: Vec::new(),
            });
            continue;
        }
        if let Some(ref mut item) = cur
            && let Some((k, v)) = t.split_once('=')
        {
            match k.trim() {
                "slug" | "id" => item.slug = unquote(v),
                "name" => item.name = unquote(v),
                "source_suite" => item.source_suite = unquote(v),
                "category" => item.category = unquote(v),
                "profile" => item.profile = unquote(v),
                "provides_model" => item.provides_model = unquote(v),
                "required_module" => item.required_module = unquote(v),
                "chart" => item.chart = unquote(v),
                "license" => item.license = unquote(v),
                "verified_official" => item.verified_official = v.trim() == "true",
                "manifest_url" => item.manifest_url = unquote(v),
                "summary" => item.summary = unquote(v),
                "fields" => item.fields = parse_string_list(v),
                _ => {}
            }
        }
    }
    if let Some(item) = cur
        && !item.slug.is_empty()
    {
        out.push(item);
    }
    for item in &mut out {
        if item.fields.is_empty() {
            item.fields = default_cartridge_fields();
        }
    }
    out
}

/// Lookup an entry by slug (case-insensitive).
#[must_use]
pub fn find_registry_entry(entries: &[RegistryEntry], slug: &str) -> Option<RegistryEntry> {
    let want = slug.trim().to_ascii_lowercase();
    entries.iter().find(|e| e.slug == want).cloned()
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
    format!(
        "id = \"{}\"\nname = \"{}\"\nversion = \"0.4.0\"\nlicense = \"MIT OR Apache-2.0\"\nring = 2\nsource_suite = \"{}\"\nsummary = \"{}\"\nprovides_model = \"{}\"\ncustom_objects = [\"{}\"]\nfields = [{}]\ncapabilities = [\"read_model_scoped\", \"write_custom_field\", \"emit_signed_webhook\"]\n",
        slug.replace('"', ""),
        name.replace('"', ""),
        source_suite.replace('"', ""),
        summary.replace('"', "'"),
        provides_model.replace('"', ""),
        provides_model.replace('"', ""),
        fields_toml,
    )
}

/// Parse and enforce strict Ring-2 confinement on a declarative cartridge `manifest.toml`.
/// Rejects `ring != 2`, invalid slugs, invalid fields, or any non-namespaced model (`!starts_with("x_")`).
pub fn parse_and_validate_cartridge_manifest(raw: &str) -> Result<ParsedCartridgeManifest, String> {
    let mut slug = String::new();
    let mut name = String::new();
    let mut version = env!("CARGO_PKG_VERSION").to_owned();
    let mut ring: u8 = 2;
    let mut source_suite = "Community".to_owned();
    let mut summary = String::new();
    let mut profile: Option<String> = None;
    let mut provides_model = String::new();
    let mut chart_of_accounts = Vec::new();
    let mut custom_objects = Vec::new();
    let mut raw_fields = Vec::new();

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            match k.trim() {
                "id" | "slug" => slug = unquote(v).to_ascii_lowercase(),
                "name" => name = unquote(v),
                "version" => version = unquote(v),
                "source_suite" => source_suite = unquote(v),
                "summary" => summary = unquote(v),
                "ring" => {
                    ring = v
                        .trim()
                        .parse::<u8>()
                        .map_err(|_| "manifest 'ring' must be an integer (2)".to_owned())?;
                }
                "profile" => {
                    let p = unquote(v);
                    if !p.is_empty() {
                        profile = Some(p);
                    }
                }
                "provides_model" => provides_model = unquote(v),
                "chart_of_accounts" => chart_of_accounts = parse_string_list(v),
                "custom_objects" => custom_objects = parse_string_list(v),
                "fields" => raw_fields = parse_string_list(v),
                _ => {}
            }
        }
    }

    if ring != 2 {
        return Err(format!("Cartridge manifest must declare ring = 2 (got ring = {ring}); Ring 0/1 mutation forbidden"));
    }
    if slug.is_empty() || slug.len() > 64 || !slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        return Err("Cartridge manifest 'id'/'slug' must be 1..=64 ASCII [a-z0-9-] chars".to_owned());
    }
    if name.is_empty() {
        name.clone_from(&slug);
    }
    let valid_x_model = |m: &str| {
        m.starts_with("x_") && m.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    };
    let custom_objects: Vec<String> = custom_objects.into_iter().map(|s| s.trim().to_owned()).collect();
    for obj in &custom_objects {
        if !valid_x_model(obj) {
            return Err(format!("Ring-2 custom object '{obj}' must be namespaced under 'x_*' with [A-Za-z0-9_.]"));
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
        return Err(format!("Ring-2 provides_model '{provides_model}' must start with 'x_' with [A-Za-z0-9_.]"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_registry_contains_verticals_and_extra_feature_packs() {
        let all = parse_registry_toml(BUNDLED_REGISTRY_TOML);
        assert!(all.len() >= 28, "expected 8 verticals + 20 extra packs, got {}", all.len());
        assert!(search_registry(&all, "ngo").iter().any(|e| e.slug == "ngo-verein-de"));
        assert!(search_registry(&all, "university").iter().any(|e| e.slug == "university-lab-de"));
        assert!(search_registry(&all, "odoo").iter().any(|e| e.slug == "extra-odoo-plm"));
        assert!(search_registry(&all, "starlight").iter().any(|e| e.slug == "extra-starlight-hotel-pms"));
        assert!(search_registry(&all, "gohighlevel").iter().any(|e| e.slug == "extra-ghl-courses-portal"));
        assert!(search_registry(&all, "zenchef").iter().any(|e| e.slug == "extra-zenchef-vouchers-loyalty"));
        let pms = find_registry_entry(&all, "extra-starlight-hotel-pms").expect("pms");
        assert!(pms.fields.iter().any(|f| f == "room_no"));
        let toml = render_cartridge_manifest_toml(&pms.slug, &pms.name, &pms.source_suite, &pms.summary, &pms.provides_model, &pms.fields);
        let parsed = parse_and_validate_cartridge_manifest(&toml).expect("round-trip manifest");
        assert_eq!(parsed.slug, "extra-starlight-hotel-pms");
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

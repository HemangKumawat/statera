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
    pub category: String,
    pub profile: String,
    pub provides_model: String,
    pub required_module: String,
    pub chart: String,
    pub license: String,
    pub verified_official: bool,
    pub manifest_url: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedCartridgeManifest {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub ring: u8,
    pub profile: Option<String>,
    pub provides_model: String,
    pub chart_of_accounts: Vec<String>,
    pub custom_objects: Vec<String>,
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
                category: "Community".to_owned(),
                profile: String::new(),
                provides_model: String::new(),
                required_module: "core-ledger".to_owned(),
                chart: "SKR03".to_owned(),
                license: "MIT OR Apache-2.0".to_owned(),
                verified_official: false,
                manifest_url: String::new(),
                summary: String::new(),
            });
            continue;
        }
        if let Some(ref mut item) = cur
            && let Some((k, v)) = t.split_once('=')
        {
            match k.trim() {
                "slug" | "id" => item.slug = unquote(v),
                "name" => item.name = unquote(v),
                "category" => item.category = unquote(v),
                "profile" => item.profile = unquote(v),
                "provides_model" => item.provides_model = unquote(v),
                "required_module" => item.required_module = unquote(v),
                "chart" => item.chart = unquote(v),
                "license" => item.license = unquote(v),
                "verified_official" => item.verified_official = v.trim() == "true",
                "manifest_url" => item.manifest_url = unquote(v),
                "summary" => item.summary = unquote(v),
                _ => {}
            }
        }
    }
    if let Some(item) = cur
        && !item.slug.is_empty()
    {
        out.push(item);
    }
    out
}

/// Filter registry entries by case-insensitive keyword across slug, name, category, chart & summary.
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
                || e.category.to_ascii_lowercase().contains(&q)
                || e.chart.to_ascii_lowercase().contains(&q)
                || e.summary.to_ascii_lowercase().contains(&q)
        })
        .cloned()
        .collect()
}

/// Parse and enforce strict Ring-2 confinement on a declarative cartridge `manifest.toml`.
/// Rejects `ring != 2`, invalid slugs, or any non-namespaced model (`!starts_with("x_")`).
pub fn parse_and_validate_cartridge_manifest(raw: &str) -> Result<ParsedCartridgeManifest, String> {
    let mut slug = String::new();
    let mut name = String::new();
    let mut version = "0.4.0".to_owned();
    let mut ring: u8 = 2;
    let mut profile: Option<String> = None;
    let mut provides_model = String::new();
    let mut chart_of_accounts = Vec::new();
    let mut custom_objects = Vec::new();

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
    for obj in &custom_objects {
        if !obj.starts_with("x_") {
            return Err(format!("Ring-2 custom object '{obj}' must be namespaced under 'x_*'"));
        }
    }
    if provides_model.is_empty() {
        provides_model = custom_objects
            .first()
            .cloned()
            .unwrap_or_else(|| format!("x_{}.record", slug.replace('-', "_")));
    }
    if !provides_model.starts_with("x_") {
        return Err(format!("Ring-2 provides_model '{provides_model}' must start with 'x_'"));
    }
    Ok(ParsedCartridgeManifest {
        slug,
        name,
        version,
        ring,
        profile,
        provides_model,
        chart_of_accounts,
        custom_objects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_registry_contains_hospitality_ngo_and_university() {
        let all = parse_registry_toml(BUNDLED_REGISTRY_TOML);
        assert!(all.len() >= 8);
        assert!(search_registry(&all, "ngo").iter().any(|e| e.slug == "ngo-verein-de"));
        assert!(search_registry(&all, "university").iter().any(|e| e.slug == "university-lab-de"));
        assert!(search_registry(&all, "skr42").iter().any(|e| e.chart == "SKR42"));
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

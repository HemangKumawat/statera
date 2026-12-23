//! DHH + Omarchy Modularity Persistence:
//! Per-company Ring-0 / Ring-1 module toggles (dependency-checked, zero data loss),
//! 1-click vertical profile switches, and Ring-2 signed cartridge install / remove.

use std::collections::{BTreeMap, HashMap};

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::cartridge_registry::{
    BUNDLED_REGISTRY_TOML, default_cartridge_fields, find_registry_entry,
    parse_and_validate_cartridge_manifest, parse_registry_toml,
};
use statera_core::modules::{
    BUILTIN_CARTRIDGES, MODULE_CATALOG, ModuleRing, VERTICAL_PROFILES, find_builtin_cartridge,
    find_module, find_profile, required_dependencies, route_labels_for_profile,
    validate_disable_module,
};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyModuleState {
    pub id: String, pub name: String, pub ring: ModuleRing, pub category: String, pub summary: String,
    pub routes: Vec<String>, pub depends_on: Vec<String>, pub enabled: bool, pub locked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledCartridgeRow {
    pub slug: String, pub name: String, pub version: String, pub summary: String,
    pub provides_model: String, pub required_module: String, pub installed: bool,
    pub manifest_sha3_hex: String, pub installed_at: String,
}

#[derive(Debug, Clone, Copy)]
pub struct CartridgeInstallRequest<'a> {
    pub profile_slug: Option<&'a str>,
    pub slug: &'a str,
    pub name: Option<&'a str>,
    pub model: Option<&'a str>,
    pub manifest_text: Option<&'a str>,
    pub enable_dependencies: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleOverview {
    pub company_id: CompanyId, pub active_profile: Option<String>,
    pub route_labels: BTreeMap<String, String>, pub modules: Vec<CompanyModuleState>,
    pub cartridges: Vec<InstalledCartridgeRow>, pub enabled_ids: Vec<String>, pub allowed_routes: Vec<String>,
}

impl StateraDb {
    fn raw_module_overrides(&self, company_id: CompanyId) -> Result<HashMap<String, bool>, StoreError> {
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT module_id, enabled FROM company_modules WHERE company_id = ?1")?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (id, en) = row?;
            map.insert(id, en);
        }
        Ok(map)
    }

    pub fn is_module_enabled(&self, company_id: CompanyId, module_id: &str) -> Result<bool, StoreError> {
        let Some(spec) = find_module(module_id) else {
            return Ok(false);
        };
        if spec.ring == ModuleRing::Ring0Core {
            return Ok(true);
        }
        let ov = self.raw_module_overrides(company_id)?;
        Ok(ov.get(module_id).copied().unwrap_or(spec.default_enabled))
    }

    pub fn list_company_modules(&self, company_id: CompanyId) -> Result<ModuleOverview, StoreError> {
        let overrides = self.raw_module_overrides(company_id)?;
        let mut modules = Vec::with_capacity(MODULE_CATALOG.len());
        let mut enabled_ids = Vec::new();
        let mut allowed_routes = Vec::new();
        for spec in MODULE_CATALOG {
            let enabled = if spec.ring == ModuleRing::Ring0Core {
                true
            } else {
                overrides.get(spec.id).copied().unwrap_or(spec.default_enabled)
            };
            if enabled {
                enabled_ids.push(spec.id.to_owned());
                for r in spec.routes {
                    let rs = (*r).to_owned();
                    if !allowed_routes.contains(&rs) {
                        allowed_routes.push(rs);
                    }
                }
            }
            modules.push(CompanyModuleState {
                id: spec.id.to_owned(),
                name: spec.name.to_owned(),
                ring: spec.ring,
                category: spec.category.to_owned(),
                summary: spec.summary.to_owned(),
                routes: spec.routes.iter().map(|s| (*s).to_owned()).collect(),
                depends_on: spec.depends_on.iter().map(|s| (*s).to_owned()).collect(),
                enabled,
                locked: spec.ring == ModuleRing::Ring0Core,
            });
        }
        let active_profile = overrides
            .iter()
            .find_map(|(k, &on)| if on { k.strip_prefix("profile:").map(ToOwned::to_owned) } else { None })
            .or_else(|| {
                VERTICAL_PROFILES
                    .iter()
                    .find(|p| p.enabled_modules.len() == enabled_ids.len() && p.enabled_modules.iter().all(|m| enabled_ids.iter().any(|e| e == m)))
                    .map(|p| p.slug.to_owned())
            });
        let route_labels = route_labels_for_profile(active_profile.as_deref());
        let cartridges = self.list_cartridges_status(company_id)?;
        Ok(ModuleOverview {
            company_id,
            active_profile,
            route_labels,
            modules,
            cartridges,
            enabled_ids,
            allowed_routes,
        })
    }

    /// Enable or disable a Ring-1 module with DAG dependency enforcement.
    /// Enabling automatically activates prerequisite modules; disabling refuses if dependents are active
    /// (unless `cascade = true`, which cleanly disables active dependents too).
    pub fn set_company_module(
        &mut self,
        company_id: CompanyId,
        module_id: &str,
        enable: bool,
        cascade: bool,
    ) -> Result<ModuleOverview, StoreError> {
        let overview = self.list_company_modules(company_id)?;
        let now = Utc::now().to_rfc3339();
        if enable {
            let deps = required_dependencies(module_id).map_err(StoreError::Integrity)?;
            let tx = self
                .conn_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "DELETE FROM company_modules WHERE company_id = ?1 AND module_id LIKE 'profile:%'",
                params![to_i64(company_id)?],
            )?;
            for dep in deps {
                tx.execute(
                    "INSERT INTO company_modules (company_id, module_id, enabled, updated_at)
                     VALUES (?1, ?2, 1, ?3)
                     ON CONFLICT(company_id, module_id) DO UPDATE SET enabled = 1, updated_at = excluded.updated_at",
                    params![to_i64(company_id)?, dep, now],
                )?;
            }
            tx.commit()?;
        } else {
            let Some(spec) = find_module(module_id) else {
                return Err(StoreError::NotFound(format!("module '{module_id}'")));
            };
            if spec.ring == ModuleRing::Ring0Core {
                return Err(StoreError::Forbidden(format!(
                    "Core module '{module_id}' cannot be disabled"
                )));
            }
            let mut to_disable = vec![module_id.to_owned()];
            if cascade {
                let mut changed = true;
                while changed {
                    changed = false;
                    for m in MODULE_CATALOG {
                        if !to_disable.iter().any(|x| x == m.id)
                            && m.depends_on.iter().any(|d| to_disable.iter().any(|x| x == d))
                        {
                            to_disable.push(m.id.to_owned());
                            changed = true;
                        }
                    }
                }
            } else {
                validate_disable_module(module_id, &overview.enabled_ids)
                    .map_err(StoreError::Conflict)?;
            }
            let tx = self
                .conn_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "DELETE FROM company_modules WHERE company_id = ?1 AND module_id LIKE 'profile:%'",
                params![to_i64(company_id)?],
            )?;
            for mid in to_disable {
                tx.execute(
                    "INSERT INTO company_modules (company_id, module_id, enabled, updated_at)
                     VALUES (?1, ?2, 0, ?3)
                     ON CONFLICT(company_id, module_id) DO UPDATE SET enabled = 0, updated_at = excluded.updated_at",
                    params![to_i64(company_id)?, mid, now],
                )?;
            }
            tx.commit()?;
        }
        self.list_company_modules(company_id)
    }

    /// Apply a 1-click Omarchy/DHH vertical profile (`hospitality-de`, `agency-crm`, `retail-pos`, etc.).
    pub fn apply_vertical_profile(
        &mut self,
        company_id: CompanyId,
        profile_slug: &str,
    ) -> Result<ModuleOverview, StoreError> {
        let Some(profile) = find_profile(profile_slug) else {
            let names: Vec<&str> = VERTICAL_PROFILES.iter().map(|p| p.slug).collect();
            return Err(StoreError::NotFound(format!(
                "profile '{profile_slug}' (available: {})",
                names.join(", ")
            )));
        };
        let now = Utc::now().to_rfc3339();
        // Atomic across company_modules, chart preset seeding, and recommended cartridges via SQLite SAVEPOINT.
        self.conn_ref().execute_batch("SAVEPOINT apply_vertical_profile")?;
        let apply_res: Result<(), StoreError> = (|| {
            for spec in MODULE_CATALOG {
                let on = spec.ring == ModuleRing::Ring0Core || profile.enabled_modules.contains(&spec.id);
                self.conn_ref().execute(
                    "INSERT INTO company_modules (company_id, module_id, enabled, updated_at)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(company_id, module_id) DO UPDATE SET enabled = excluded.enabled, updated_at = excluded.updated_at",
                    params![to_i64(company_id)?, spec.id, i64::from(on), now],
                )?;
            }
            self.conn_ref().execute(
                "DELETE FROM company_modules WHERE company_id = ?1 AND module_id LIKE 'profile:%'",
                params![to_i64(company_id)?],
            )?;
            self.conn_ref().execute(
                "INSERT INTO company_modules (company_id, module_id, enabled, updated_at)
                 VALUES (?1, ?2, 1, ?3)",
                params![to_i64(company_id)?, format!("profile:{}", profile.slug), now],
            )?;
            if !profile.default_chart_preset.is_empty() {
                let posted: i64 = self.conn_ref().query_row("SELECT COUNT(*) FROM journal_moves WHERE company_id = ?1 AND state = 'posted'", params![to_i64(company_id)?], |r| r.get(0))?;
                if posted == 0 { self.seed_chart_preset(company_id, profile.default_chart_preset)?; }
            }
            for cart in profile.recommended_cartridges {
                self.install_cartridge(company_id, cart, None, None, None)?;
            }
            Ok(())
        })();
        if let Err(e) = apply_res {
            let _ = self.conn_ref().execute_batch("ROLLBACK TO SAVEPOINT apply_vertical_profile; RELEASE SAVEPOINT apply_vertical_profile");
            return Err(e);
        }
        self.conn_ref().execute_batch("RELEASE SAVEPOINT apply_vertical_profile")?;
        self.list_company_modules(company_id)
    }

    pub fn list_cartridges_status(&self, company_id: CompanyId) -> Result<Vec<InstalledCartridgeRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT slug, name, version, provides_model, manifest_sha3_hex, status, installed_at
             FROM installed_cartridges WHERE company_id = ?1 ORDER BY slug ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?))
        })?;
        let mut installed_map: HashMap<String, (String, String, String, String, String, String)> = HashMap::new();
        for row in rows {
            let (slug, name, ver, model, sha, st, ts) = row?;
            if st == "installed" { installed_map.insert(slug, (name, ver, model, sha, st, ts)); }
        }
        let mut out = Vec::new();
        for b in BUILTIN_CARTRIDGES {
            let entry = installed_map.remove(b.slug);
            out.push(InstalledCartridgeRow {
                slug: b.slug.to_owned(), name: b.name.to_owned(), version: statera_core::ota_update::compiled_release_version().to_owned(),
                summary: b.summary.to_owned(), provides_model: b.provides_model.to_owned(),
                required_module: b.required_module.to_owned(), installed: entry.is_some(),
                manifest_sha3_hex: entry.as_ref().map_or_else(String::new, |e| e.3.clone()),
                installed_at: entry.as_ref().map_or_else(String::new, |e| e.5.clone()),
            });
        }
        let bundled = parse_registry_toml(BUNDLED_REGISTRY_TOML);
        for (slug, (name, version, provides_model, manifest_sha3_hex, _, installed_at)) in installed_map {
            let reg = find_registry_entry(&bundled, &slug);
            out.push(InstalledCartridgeRow {
                slug, name, version,
                summary: reg.as_ref().map_or_else(|| "Installed custom extension cartridge".to_owned(), |r| format!("[{}] {}", r.source_suite, r.summary)),
                provides_model,
                required_module: reg.map_or_else(|| "core-ledger".to_owned(), |r| r.required_module),
                installed: true, manifest_sha3_hex, installed_at,
            });
        }
        Ok(out)
    }

    fn enable_module_deps_inline(&self, company_id: CompanyId, module_id: &str, now: &str) -> Result<(), StoreError> {
        for dep in required_dependencies(module_id).map_err(StoreError::Integrity)? {
            self.conn_ref().execute(
                "INSERT INTO company_modules (company_id, module_id, enabled, updated_at) VALUES (?1, ?2, 1, ?3)
                 ON CONFLICT(company_id, module_id) DO UPDATE SET enabled = 1, updated_at = excluded.updated_at",
                params![to_i64(company_id)?, dep, now],
            )?;
        }
        Ok(())
    }

    /// Install a Ring-2 cartridge (built-in catalog or custom declarative pack) without touching Ring-0 tables.
    pub fn install_cartridge(
        &mut self, company_id: CompanyId, slug: &str, custom_name: Option<&str>, custom_model: Option<&str>, manifest_text: Option<&str>,
    ) -> Result<InstalledCartridgeRow, StoreError> {
        self.install_cartridge_opt_deps(company_id, slug, custom_name, custom_model, manifest_text, false)
    }

    /// Install a Ring-2 cartridge, optionally auto-enabling its required Ring-1 module atomically.
    pub fn install_cartridge_opt_deps(
        &mut self, company_id: CompanyId, slug: &str, custom_name: Option<&str>, custom_model: Option<&str>, manifest_text: Option<&str>, enable_dependencies: bool,
    ) -> Result<InstalledCartridgeRow, StoreError> {
        let clean_slug = slug.trim().to_ascii_lowercase();
        if clean_slug.is_empty() || !clean_slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(StoreError::Integrity("Cartridge slug must contain only [a-z0-9-_]".to_owned()));
        }
        if statera_core::modules::find_module(&clean_slug).is_some() {
            return Err(StoreError::Forbidden(format!("Extension cartridge slug '{clean_slug}' collides with a built-in workspace module ID")));
        }
        let parsed_manifest = match manifest_text.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => {
                let pm = parse_and_validate_cartridge_manifest(raw).map_err(StoreError::Forbidden)?;
                if pm.slug != clean_slug { return Err(StoreError::Forbidden(format!("Manifest slug '{}' does not match requested slug '{clean_slug}'", pm.slug))); }
                Some(pm)
            }
            None => None,
        };
        let reg_all = parse_registry_toml(BUNDLED_REGISTRY_TOML);
        let reg_entry = find_registry_entry(&reg_all, &clean_slug);
        let is_official = find_builtin_cartridge(&clean_slug).is_some() || reg_entry.is_some();
        let (name, version, summary, provides_model, required_module) = if let Some(b) = find_builtin_cartridge(&clean_slug) {
            (b.name.to_owned(), statera_core::ota_update::compiled_release_version().to_owned(), b.summary.to_owned(), b.provides_model.to_owned(), b.required_module.to_owned())
        } else if let Some(ref r) = reg_entry {
            // Official bundled registry cartridges cannot be shadowed by caller-supplied name/model/objects.
            (r.name.clone(), statera_core::ota_update::compiled_release_version().to_owned(), format!("[{}] {}", r.source_suite, r.summary), r.provides_model.clone(), r.required_module.clone())
        } else if let Some(ref pm) = parsed_manifest {
            let model = custom_model.filter(|s| !s.trim().is_empty()).map_or_else(|| format!("x_{}.record", clean_slug.replace('-', "_")), str::to_owned);
            let sum = if pm.summary.is_empty() { "Installed custom extension cartridge".to_owned() } else { pm.summary.clone() };
            (custom_name.unwrap_or(&clean_slug).trim().to_owned(), pm.version.clone(), sum, model, "core-ledger".to_owned())
        } else {
            return Err(StoreError::Forbidden(format!("Unknown cartridge '{clean_slug}': install a built-in/registry cartridge or upload a signed manifest.toml")));
        };
        let provides_model_raw = provides_model.trim();
        let valid_x = |m: &str| {
            let rest = m.strip_prefix("x_").unwrap_or("");
            m.starts_with("x_") && !rest.is_empty() && rest.chars().any(|c| c.is_ascii_alphanumeric())
                && m.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        };
        let is_official_model = |m: &str| {
            statera_core::cartridge_registry::is_official_reserved_model(m, &reg_all)
        };
        if !valid_x(provides_model_raw) {
            return Err(StoreError::Forbidden(format!("Extension cartridges may only register non-empty namespaced x_* models with [A-Za-z0-9_.] (got '{provides_model_raw}')")));
        }
        let provides_model = provides_model_raw.to_ascii_lowercase();
        if !is_official && is_official_model(&provides_model) {
            return Err(StoreError::Forbidden(format!("custom cartridge '{clean_slug}' may not hijack official extension model '{provides_model}'")));
        }
        let fields = if is_official {
            reg_entry.as_ref().map_or_else(default_cartridge_fields, |r| r.fields.clone())
        } else {
            parsed_manifest.as_ref().map_or_else(default_cartridge_fields, |m| m.fields.clone())
        };
        let now = Utc::now().to_rfc3339();
        let sha = sha3_256_hex(manifest_text.unwrap_or(&format!("{clean_slug}|{version}|{provides_model}")).as_bytes());
        let ns_prefix = provides_model.split('.').next().unwrap_or("x_ext").to_owned();
        if !enable_dependencies && !self.is_module_enabled(company_id, &required_module)? {
            return Err(StoreError::Conflict(format!("Cartridge '{clean_slug}' requires module '{required_module}' to be enabled first")));
        }
        self.conn_ref().execute_batch("SAVEPOINT install_cartridge")?;
        let ins_res: Result<(), StoreError> = (|| {
            if enable_dependencies && !self.is_module_enabled(company_id, &required_module)? {
                self.conn_ref().execute("DELETE FROM company_modules WHERE company_id = ?1 AND module_id LIKE 'profile:%'", params![to_i64(company_id)?])?;
                self.enable_module_deps_inline(company_id, &required_module, &now)?;
            }
            let check_not_hijacked = |m: &str| -> Result<(), StoreError> {
                let owner: Option<String> = self.conn_ref().query_row(
                    "SELECT m.slug FROM installed_cartridge_models m JOIN installed_cartridges c ON c.company_id = m.company_id AND c.slug = m.slug WHERE m.company_id = ?1 AND LOWER(m.model_name) = LOWER(?2) AND c.status = 'installed' AND LOWER(m.slug) != LOWER(?3)
                     UNION SELECT slug FROM installed_cartridges WHERE company_id = ?1 AND LOWER(provides_model) = LOWER(?2) AND status = 'installed' AND LOWER(slug) != LOWER(?3) LIMIT 1",
                    params![to_i64(company_id)?, m, clean_slug], |r| r.get(0),
                ).optional()?;
                if let Some(other) = owner { return Err(StoreError::Forbidden(format!("extension model '{m}' is already owned by installed cartridge '{other}'"))); }
                Ok(())
            };
            check_not_hijacked(&provides_model)?;
            self.upsert_custom_object(company_id, &ns_prefix, &provides_model, &name, &fields)?;
            let mut owned_models: Vec<String> = vec![provides_model.clone()];
            if !is_official && let Some(ref pm) = parsed_manifest {
                for extra_raw in pm.custom_objects.iter().filter(|e| !e.eq_ignore_ascii_case(&provides_model)) {
                    if !valid_x(extra_raw.trim()) { return Err(StoreError::Forbidden(format!("custom_object '{extra_raw}' must be a non-empty x_* model"))); }
                    let extra = extra_raw.trim().to_ascii_lowercase();
                    if is_official_model(&extra) { return Err(StoreError::Forbidden(format!("custom cartridge may not overwrite official extension model '{extra}'"))); }
                    check_not_hijacked(&extra)?;
                    self.upsert_custom_object(company_id, extra.split('.').next().unwrap_or("x_ext"), &extra, &name, &fields)?;
                    owned_models.push(extra);
                }
            }
            let prev_models: Vec<String> = self.conn_ref().prepare("SELECT model_name FROM installed_cartridge_models WHERE company_id = ?1 AND slug = ?2")?
                .query_map(params![to_i64(company_id)?, clean_slug], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            self.conn_ref().execute("DELETE FROM installed_cartridge_models WHERE company_id = ?1 AND slug = ?2", params![to_i64(company_id)?, clean_slug])?;
            for m in &owned_models { self.conn_ref().execute("INSERT OR IGNORE INTO installed_cartridge_models (company_id, slug, model_name) VALUES (?1, ?2, ?3)", params![to_i64(company_id)?, clean_slug, m])?; }
            for old_m in prev_models.iter().filter(|m| !owned_models.iter().any(|o| o.eq_ignore_ascii_case(m))) {
                let refs: i64 = self.conn_ref().query_row("SELECT COUNT(*) FROM installed_cartridge_models m JOIN installed_cartridges c ON c.company_id = m.company_id AND c.slug = m.slug WHERE m.company_id = ?1 AND LOWER(m.model_name) = LOWER(?2) AND c.status = 'installed'", params![to_i64(company_id)?, old_m], |r| r.get(0))?;
                let legacy_refs: i64 = self.conn_ref().query_row("SELECT COUNT(*) FROM installed_cartridges WHERE company_id = ?1 AND slug != ?2 AND LOWER(provides_model) = LOWER(?3) AND status = 'installed'", params![to_i64(company_id)?, clean_slug, old_m], |r| r.get(0))?;
                if refs == 0 && legacy_refs == 0 { self.conn_ref().execute("DELETE FROM custom_objects WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2)", params![to_i64(company_id)?, old_m])?; }
            }
            self.conn_ref().execute(
                "INSERT INTO installed_cartridges (company_id, slug, name, version, provides_model, manifest_sha3_hex, status, installed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'installed', ?7)
                 ON CONFLICT(company_id, slug) DO UPDATE SET name = excluded.name, version = excluded.version, provides_model = excluded.provides_model, manifest_sha3_hex = excluded.manifest_sha3_hex, status = 'installed', installed_at = excluded.installed_at",
                params![to_i64(company_id)?, clean_slug, name, version, provides_model, sha, now],
            )?;
            Ok(())
        })();
        if let Err(e) = ins_res { let _ = self.conn_ref().execute_batch("ROLLBACK TO SAVEPOINT install_cartridge; RELEASE SAVEPOINT install_cartridge"); return Err(e); }
        self.conn_ref().execute_batch("RELEASE SAVEPOINT install_cartridge")?;
        Ok(InstalledCartridgeRow { slug: clean_slug, name, version, summary, provides_model, required_module, installed: true, manifest_sha3_hex: sha, installed_at: now })
    }

    /// Resolve the required Ring-1 module for a Ring-2 `x_*` cartridge model (case-insensitive, checking official catalog first).
    pub fn required_module_for_cartridge_model(&self, company_id: CompanyId, model_name: &str) -> Result<Option<String>, StoreError> {
        if let Some(b) = BUILTIN_CARTRIDGES.iter().find(|c| c.provides_model.eq_ignore_ascii_case(model_name)) { return Ok(Some(b.required_module.to_owned())); }
        if let Some(r) = parse_registry_toml(BUNDLED_REGISTRY_TOML).into_iter().find(|r| r.provides_model.eq_ignore_ascii_case(model_name)) { return Ok(Some(r.required_module)); }
        let all = self.list_cartridges_status(company_id)?;
        if let Some(c) = all.iter().find(|c| c.provides_model.eq_ignore_ascii_case(model_name)) { return Ok(Some(c.required_module.clone())); }
        let sec_slug: Option<String> = self.conn_ref().query_row(
            "SELECT m.slug FROM installed_cartridge_models m JOIN installed_cartridges c ON c.company_id = m.company_id AND c.slug = m.slug WHERE m.company_id = ?1 AND LOWER(m.model_name) = LOWER(?2) AND c.status = 'installed' LIMIT 1",
            params![to_i64(company_id)?, model_name], |r| r.get(0),
        ).optional()?;
        Ok(sec_slug.and_then(|slug| all.into_iter().find(|c| c.slug == slug).map(|c| c.required_module)))
    }

    pub fn remove_cartridge(&mut self, company_id: CompanyId, slug: &str) -> Result<(), StoreError> {
        let (clean, cid) = (slug.trim().to_ascii_lowercase(), to_i64(company_id)?);
        let tx = self.conn_mut().savepoint()?;
        let Some(pm) = tx.query_row("SELECT provides_model FROM installed_cartridges WHERE company_id = ?1 AND slug = ?2 AND status = 'installed'", params![cid, clean], |r| r.get::<_, String>(0)).optional()? else {
            return Err(StoreError::NotFound(format!("installed cartridge '{slug}'")));
        };
        tx.execute("UPDATE installed_cartridges SET status = 'removed' WHERE company_id = ?1 AND slug = ?2 AND status = 'installed'", params![cid, clean])?;
        let mut owned: Vec<String> = tx.prepare("SELECT model_name FROM installed_cartridge_models WHERE company_id = ?1 AND slug = ?2")?
            .query_map(params![cid, clean], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        if !pm.trim().is_empty() && !owned.contains(&pm) { owned.push(pm); }
        tx.execute("DELETE FROM installed_cartridge_models WHERE company_id = ?1 AND slug = ?2", params![cid, clean])?;
        for m in owned {
            let refs: i64 = tx.query_row("SELECT COUNT(*) FROM installed_cartridge_models m JOIN installed_cartridges c ON c.company_id = m.company_id AND c.slug = m.slug WHERE m.company_id = ?1 AND LOWER(m.model_name) = LOWER(?2) AND c.status = 'installed'", params![cid, m], |r| r.get(0))?;
            let legacy_refs: i64 = tx.query_row("SELECT COUNT(*) FROM installed_cartridges WHERE company_id = ?1 AND LOWER(provides_model) = LOWER(?2) AND status = 'installed'", params![cid, m], |r| r.get(0))?;
            if refs == 0 && legacy_refs == 0 { tx.execute("DELETE FROM custom_objects WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2)", params![cid, m])?; }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn cartridge_workspace_schema(&self, company_id: CompanyId, slug: &str) -> Result<(String, String, Vec<String>), StoreError> {
        let clean = slug.trim().to_ascii_lowercase();
        let (name, model): (String, String) = self.conn_ref().query_row(
            "SELECT name, provides_model FROM installed_cartridges WHERE company_id = ?1 AND slug = ?2 AND status = 'installed'",
            params![to_i64(company_id)?, clean], |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?.ok_or_else(|| StoreError::NotFound(format!("installed cartridge '{clean}'")))?;
        let fields_json: Option<String> = self.conn_ref().query_row("SELECT fields_json FROM custom_objects WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2)", params![to_i64(company_id)?, model], |r| r.get(0)).optional()?;
        let fields = fields_json.and_then(|j| serde_json::from_str::<Vec<String>>(&j).ok()).filter(|v| !v.is_empty()).unwrap_or_else(default_cartridge_fields);
        Ok((name, model, fields))
    }

    pub fn apply_profile_and_install_cartridge(&mut self, company_id: CompanyId, profile_slug: Option<&str>, slug: &str, name: Option<&str>, model: Option<&str>, manifest_text: Option<&str>) -> Result<InstalledCartridgeRow, StoreError> {
        self.apply_cartridge_install(company_id, CartridgeInstallRequest { profile_slug, slug, name, model, manifest_text, enable_dependencies: false })
    }

    pub fn apply_cartridge_install(&mut self, company_id: CompanyId, req: CartridgeInstallRequest<'_>) -> Result<InstalledCartridgeRow, StoreError> {
        self.conn_ref().execute_batch("SAVEPOINT apply_profile_install_cartridge")?;
        let res = (|| {
            if let Some(prof) = req.profile_slug { self.apply_vertical_profile(company_id, prof)?; }
            self.install_cartridge_opt_deps(company_id, req.slug, req.name, req.model, req.manifest_text, req.enable_dependencies)
        })();
        match res {
            Ok(row) => { self.conn_ref().execute_batch("RELEASE SAVEPOINT apply_profile_install_cartridge")?; Ok(row) }
            Err(e) => { let _ = self.conn_ref().execute_batch("ROLLBACK TO SAVEPOINT apply_profile_install_cartridge; RELEASE SAVEPOINT apply_profile_install_cartridge"); Err(e) }
        }
    }
}

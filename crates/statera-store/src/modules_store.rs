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
                    "Ring-0 core module '{module_id}' cannot be disabled"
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
            if !profile.default_chart_preset.is_empty() && profile.default_chart_preset != "de_skr03" {
                self.seed_chart_preset(company_id, profile.default_chart_preset)?;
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
                slug: b.slug.to_owned(), name: b.name.to_owned(), version: b.version.to_owned(),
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
                summary: reg.as_ref().map_or_else(|| "Installed custom Ring-2 extension cartridge".to_owned(), |r| format!("[{}] {}", r.source_suite, r.summary)),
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
        let parsed_manifest = match manifest_text {
            Some(raw) if !raw.trim().is_empty() => {
                Some(parse_and_validate_cartridge_manifest(raw).map_err(StoreError::Forbidden)?)
            }
            _ => None,
        };
        let reg_entry = find_registry_entry(&parse_registry_toml(BUNDLED_REGISTRY_TOML), &clean_slug);
        let is_official = find_builtin_cartridge(&clean_slug).is_some() || reg_entry.is_some();
        let (name, version, summary, provides_model, required_module) = if let Some(b) = find_builtin_cartridge(&clean_slug) {
            (b.name.to_owned(), b.version.to_owned(), b.summary.to_owned(), b.provides_model.to_owned(), b.required_module.to_owned())
        } else if let Some(ref r) = reg_entry {
            // Official bundled registry cartridges cannot be shadowed by caller-supplied name/model/objects.
            (
                r.name.clone(),
                env!("CARGO_PKG_VERSION").to_owned(),
                format!("[{}] {}", r.source_suite, r.summary),
                r.provides_model.clone(),
                r.required_module.clone(),
            )
        } else if parsed_manifest.is_some() {
            let model = custom_model
                .filter(|s| !s.trim().is_empty())
                .map_or_else(|| format!("x_{}.record", clean_slug.replace('-', "_")), str::to_owned);
            (
                custom_name.unwrap_or(&clean_slug).trim().to_owned(),
                parsed_manifest.as_ref().map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |m| m.version.clone()),
                parsed_manifest.as_ref().filter(|m| !m.summary.is_empty()).map_or_else(|| "Installed custom Ring-2 extension cartridge".to_owned(), |m| m.summary.clone()),
                model,
                "core-ledger".to_owned(),
            )
        } else {
            return Err(StoreError::Forbidden(format!(
                "Unknown cartridge '{clean_slug}': install a built-in/registry cartridge or upload a signed manifest.toml"
            )));
        };
        let provides_model = provides_model.trim().to_owned();
        if !provides_model.starts_with("x_")
            || !provides_model
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            return Err(StoreError::Forbidden(format!(
                "Ring-2 cartridges may only register namespaced x_* custom models with [A-Za-z0-9_.] (got '{provides_model}')"
            )));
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
            self.upsert_custom_object(company_id, &ns_prefix, &provides_model, &name, &fields)?;
            if !is_official && let Some(ref pm) = parsed_manifest {
                for extra in &pm.custom_objects {
                    if extra != &provides_model {
                        let pfx = extra.split('.').next().unwrap_or("x_ext");
                        self.upsert_custom_object(company_id, pfx, extra, &name, &fields)?;
                    }
                }
            }
            self.conn_ref().execute(
                "INSERT INTO installed_cartridges (company_id, slug, name, version, provides_model, manifest_sha3_hex, status, installed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'installed', ?7)
                 ON CONFLICT(company_id, slug) DO UPDATE SET
                   name = excluded.name, version = excluded.version, provides_model = excluded.provides_model,
                   manifest_sha3_hex = excluded.manifest_sha3_hex, status = 'installed', installed_at = excluded.installed_at",
                params![to_i64(company_id)?, clean_slug, name, version, provides_model, sha, now],
            )?;
            Ok(())
        })();
        if let Err(e) = ins_res {
            let _ = self.conn_ref().execute_batch("ROLLBACK TO SAVEPOINT install_cartridge; RELEASE SAVEPOINT install_cartridge");
            return Err(e);
        }
        self.conn_ref().execute_batch("RELEASE SAVEPOINT install_cartridge")?;
        Ok(InstalledCartridgeRow {
            slug: clean_slug, name, version, summary, provides_model, required_module,
            installed: true, manifest_sha3_hex: sha, installed_at: now,
        })
    }

    /// Cleanly uninstall a Ring-2 cartridge (deactivates registration; `GoBD` historical records stay preserved).
    pub fn remove_cartridge(&mut self, company_id: CompanyId, slug: &str) -> Result<(), StoreError> {
        let changed = self.conn_ref().execute(
            "UPDATE installed_cartridges SET status = 'removed' WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, slug.trim().to_ascii_lowercase()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("installed cartridge '{slug}'")));
        }
        Ok(())
    }

    /// Resolve an installed cartridge's live `x_*` schema (`(name, model, fields)`) for the dynamic workspace.
    pub fn cartridge_workspace_schema(&self, company_id: CompanyId, slug: &str) -> Result<(String, String, Vec<String>), StoreError> {
        let clean = slug.trim().to_ascii_lowercase();
        let row: Option<(String, String)> = self.conn_ref().query_row(
            "SELECT name, provides_model FROM installed_cartridges WHERE company_id = ?1 AND slug = ?2 AND status = 'installed'",
            params![to_i64(company_id)?, clean], |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        let (name, model) = row.ok_or_else(|| StoreError::NotFound(format!("installed cartridge '{clean}'")))?;
        let fields_json: Option<String> = self.conn_ref().query_row(
            "SELECT fields_json FROM custom_objects WHERE company_id = ?1 AND model_name = ?2",
            params![to_i64(company_id)?, model], |r| r.get(0),
        ).optional()?;
        let fields = fields_json.and_then(|j| serde_json::from_str::<Vec<String>>(&j).ok()).filter(|v| !v.is_empty()).unwrap_or_else(default_cartridge_fields);
        Ok((name, model, fields))
    }

    /// Atomically apply an optional vertical profile AND install a Ring-2 cartridge under a single SQLite SAVEPOINT.
    pub fn apply_profile_and_install_cartridge(
        &mut self, company_id: CompanyId, profile_slug: Option<&str>, slug: &str, name: Option<&str>, model: Option<&str>, manifest_text: Option<&str>,
    ) -> Result<InstalledCartridgeRow, StoreError> {
        self.apply_cartridge_install(company_id, CartridgeInstallRequest { profile_slug, slug, name, model, manifest_text, enable_dependencies: false })
    }

    pub fn apply_cartridge_install(
        &mut self, company_id: CompanyId, req: CartridgeInstallRequest<'_>,
    ) -> Result<InstalledCartridgeRow, StoreError> {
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

#[cfg(test)]
mod tests {
    use crate::db::{StateraDb, StoreError};
    #[test]
    fn dhh_omarchy_module_toggles_profiles_and_cartridge_install_remove() {
        let mut db = StateraDb::open_in_memory().expect("db");
        db.init_company("ModTest GmbH", "DE", "skr03", "DE123456789").expect("init");
        assert!(matches!(db.set_company_module(1, "core-ledger", false, false), Err(StoreError::Forbidden(_))));
        let ov0 = db.list_company_modules(1).expect("ov0");
        assert_eq!(ov0.enabled_ids, vec!["core-ledger", "inbox-crm"]);
        assert!(!ov0.enabled_ids.iter().any(|m| m == "science-lab-ops" || m == "venue-edge-ops"));
        db.set_company_module(1, "banquet-events", true, false).expect("enable banquet");
        assert!(matches!(db.set_company_module(1, "inbox-crm", false, false), Err(StoreError::Conflict(_))));
        let agency = db.apply_vertical_profile(1, "agency-crm").expect("agency");
        assert!(!agency.enabled_ids.iter().any(|m| m == "hospitality-pos") && agency.enabled_ids.iter().any(|m| m == "growth-automation"));
        assert!(!agency.allowed_routes.iter().any(|r| r == "pos") && agency.allowed_routes.iter().any(|r| r == "marketing"));
        assert!(matches!(db.install_cartridge(1, "haccp-temp-log", None, None, None), Err(StoreError::Conflict(_))));
        let fleet = db.install_cartridge(1, "fleet-vehicles", None, None, None).expect("fleet");
        assert!(fleet.installed);
        db.remove_cartridge(1, "fleet-vehicles").expect("remove");
        assert!(!db.list_cartridges_status(1).expect("list").iter().find(|c| c.slug == "fleet-vehicles").expect("f").installed);
    }
}

//! Fail-closed Ring-1 module & installed-cartridge confinement for Ring-2 `x_*` models.

use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::cartridge_registry::{BUNDLED_REGISTRY_TOML, parse_registry_toml};
use statera_core::modules::BUILTIN_CARTRIDGES;

use crate::db::{StateraDb, StoreError, to_i64};

impl StateraDb {
    /// Enforce fail-closed Ring-1 module & installed-cartridge confinement for any `x_*` model.
    pub fn check_x_model_access(&self, company_id: CompanyId, model_name: &str) -> Result<(), StoreError> {
        let clean = model_name.trim();
        let rest = clean.strip_prefix("x_").unwrap_or("");
        if !clean.starts_with("x_")
            || rest.is_empty()
            || !rest.chars().any(|c| c.is_ascii_alphanumeric())
            || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            return Err(StoreError::Forbidden(format!(
                "invalid x_* custom extension model '{model_name}'"
            )));
        }
        // 1. Official catalog models MUST have their required Ring-1 module enabled AND be explicitly installed.
        let official_req_mod = BUILTIN_CARTRIDGES
            .iter()
            .find(|c| c.provides_model.eq_ignore_ascii_case(clean))
            .map(|c| c.required_module.to_owned())
            .or_else(|| {
                parse_registry_toml(BUNDLED_REGISTRY_TOML)
                    .into_iter()
                    .find(|r| r.provides_model.eq_ignore_ascii_case(clean))
                    .map(|r| r.required_module)
            });
        if let Some(ref req_mod) = official_req_mod
            && !self.is_module_enabled(company_id, req_mod)?
        {
            return Err(StoreError::Forbidden(format!(
                "Module '{req_mod}' is disabled for company #{company_id}; cannot access '{clean}'"
            )));
        }
        // 2. Check installed_cartridges + installed_cartridge_models (including status='removed' so uninstalling
        // blocks BOTH primary provides_model AND all secondary custom_objects declared by the cartridge).
        let db_row: Option<(String, String)> = self
            .conn_ref()
            .query_row(
                "SELECT ic.slug, ic.status FROM installed_cartridges ic
                 WHERE ic.company_id = ?1
                   AND (LOWER(ic.provides_model) = LOWER(?2)
                        OR EXISTS (SELECT 1 FROM installed_cartridge_models m
                                   WHERE m.company_id = ic.company_id AND m.slug = ic.slug AND LOWER(m.model_name) = LOWER(?2)))
                 ORDER BY (ic.status = 'installed') DESC, ic.installed_at DESC, ic.slug ASC LIMIT 1",
                params![to_i64(company_id)?, clean],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((slug, status)) = db_row {
            if status != "installed" {
                return Err(StoreError::Forbidden(format!(
                    "Cartridge '{slug}' is removed; model '{clean}' is disabled"
                )));
            }
            if let Some(req_mod) = self.required_module_for_cartridge_model(company_id, clean)?
                && !self.is_module_enabled(company_id, &req_mod)?
            {
                return Err(StoreError::Forbidden(format!(
                    "Module '{req_mod}' is disabled for company #{company_id}; cannot access '{clean}'"
                )));
            }
            return Ok(());
        }
        // 3. Official catalog models cannot be accessed until their cartridge is installed.
        if official_req_mod.is_some() {
            return Err(StoreError::Forbidden(format!(
                "Official cartridge for model '{clean}' is not installed for company #{company_id}"
            )));
        }
        // 4. Non-official custom x_* models MUST have an explicit registered schema in custom_objects (fail closed).
        let registered: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM custom_objects WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2)",
            params![to_i64(company_id)?, clean],
            |r| r.get(0),
        )?;
        if registered == 0 {
            return Err(StoreError::Forbidden(format!(
                "Custom extension model '{clean}' is not registered for company #{company_id}"
            )));
        }
        Ok(())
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
        assert!(db.check_x_model_access(1, "x_fleet.vehicle").is_ok());
        assert!(matches!(db.check_x_model_access(1, "x_"), Err(StoreError::Forbidden(_))));
        db.remove_cartridge(1, "fleet-vehicles").expect("remove");
        assert!(!db.list_cartridges_status(1).expect("list").iter().find(|c| c.slug == "fleet-vehicles").expect("f").installed);
        assert!(matches!(db.check_x_model_access(1, "x_fleet.vehicle"), Err(StoreError::Forbidden(_))));
        for prof in statera_core::modules::VERTICAL_PROFILES {
            db.apply_vertical_profile(1, prof.slug).unwrap_or_else(|e| panic!("profile '{}' failed: {e}", prof.slug));
        }
    }
}

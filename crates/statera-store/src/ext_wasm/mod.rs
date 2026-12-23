//! Wave 5.1 & 5.2 Extensibility (`statera.extension/1`), Declarative Views,
//! Ring-2 `fleet` & `repairs` Cartridges, `Pons` Tier-2/3 Sidecar Registry,
//! and capability-confined WebAssembly (`--features wasm` `wasmi` fuel-metered sandbox).

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use statera_core::CompanyId;
use statera_core::wasm_ext::{
    WasmAdmitVerdict, WasmPluginManifest, evaluate_wasm_plugin, is_protected_core_namespace,
    is_valid_declarative_view,
};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomObjectRow {
    pub id: u64, pub namespace_prefix: String, pub model_name: String,
    pub label: String, pub fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FleetVehicleRow {
    pub id: u64, pub plate: String, pub model_name: String,
    pub odometer_km: u64, pub driver_name: String, pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepairOrderRow {
    pub id: u64, pub order_ref: String, pub asset_name: String, pub issue_summary: String,
    pub parts_cost_minor: u64, pub labor_cost_minor: u64, pub under_warranty: bool, pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WasmExecResult {
    pub plugin_id: String, pub verdict: WasmAdmitVerdict,
    pub executed_runtime: bool, pub output_i32: Option<i32>,
}

/// Structural WASM 1.0 verification: size cap, section parsing, zero imports, single memory,
/// plus defense-in-depth forbidden host-symbol scan.
fn static_verify_wasm_bytecode(wasm_bytes: &[u8]) -> Result<(), StoreError> {
    statera_core::wasm_ext::validate_wasm_binary_structure(wasm_bytes).map_err(StoreError::Forbidden)?;
    let lossy = String::from_utf8_lossy(wasm_bytes).to_ascii_lowercase();
    for forbidden in [
        "wasi_snapshot_preview1", "wasi:filesystem", "wasi:sockets", "path_open", "sock_open", "raw_sql", "exec_sql",
    ] {
        if lossy.contains(forbidden) {
            return Err(StoreError::Forbidden(format!("WASM bytecode attempted forbidden host import '{forbidden}'")));
        }
    }
    Ok(())
}

#[cfg(feature = "wasm")]
static ACTIVE_WASM_WORKERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "wasm")]
const MAX_CONCURRENT_WASM_WORKERS: usize = 4;

#[cfg(feature = "wasm")]
struct WasmWorkerSlot;
#[cfg(feature = "wasm")]
impl Drop for WasmWorkerSlot {
    fn drop(&mut self) {
        ACTIVE_WASM_WORKERS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

#[cfg(feature = "wasm")]
fn run_wasm_i32_pair(wasm_bytes: &[u8], export_fn: &str, a: i32, b: i32, fuel: u64) -> Result<i32, StoreError> {
    use std::sync::atomic::Ordering;
    let mut cur = ACTIVE_WASM_WORKERS.load(Ordering::Acquire);
    loop {
        if cur >= MAX_CONCURRENT_WASM_WORKERS {
            return Err(StoreError::Conflict("WASM worker pool saturated (max 4 concurrent invocations)".to_owned()));
        }
        match ACTIVE_WASM_WORKERS.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
    let slot = WasmWorkerSlot;
    let bounded_fuel = fuel.min(statera_core::wasm_ext::MAX_WASM_FUEL);
    let owned_bytes = wasm_bytes.to_vec();
    let owned_fn = export_fn.to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _slot = slot; // Released ONLY when the worker thread finishes, preventing thread leaks on timeout.
        let res = (|| -> Result<i32, StoreError> {
            let mut cfg = wasmi::Config::default();
            cfg.consume_fuel(true);
            cfg.wasm_multi_memory(false);
            let engine = wasmi::Engine::new(&cfg);
            let module = wasmi::Module::new(&engine, &owned_bytes).map_err(|e| StoreError::Conflict(format!("wasmi module compile: {e}")))?;
            let limits = wasmi::StoreLimitsBuilder::new().memory_size(16 * 1024 * 1024).memories(1).instances(2).tables(4).table_elements(10_000).build();
            let mut store = wasmi::Store::new(&engine, limits);
            store.limiter(|lim| lim);
            store.set_fuel(bounded_fuel).map_err(|e| StoreError::Conflict(format!("wasmi fuel: {e}")))?;
            // Empty linker: ZERO filesystem, ZERO socket, ZERO SQL host functions exposed!
            let linker = <wasmi::Linker<wasmi::StoreLimits>>::new(&engine);
            let inst = linker.instantiate(&mut store, &module).map_err(|e| StoreError::Forbidden(format!("wasmi instantiate blocked: {e}")))?
                .start(&mut store).map_err(|e| StoreError::Conflict(format!("wasmi start: {e}")))?;
            let func = inst.get_typed_func::<(i32, i32), i32>(&store, &owned_fn).map_err(|e| StoreError::Conflict(format!("wasmi export '{owned_fn}': {e}")))?;
            func.call(&mut store, (a, b)).map_err(|e| StoreError::Conflict(format!("wasmi call trapped: {e}")))
        })();
        let _ = tx.send(res);
    });
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .map_err(|_| StoreError::Conflict("WASM plugin exceeded 5s execution timeout".to_owned()))?
}

#[cfg(not(feature = "wasm"))]
fn run_wasm_i32_pair(_wasm_bytes: &[u8], _export_fn: &str, _a: i32, _b: i32, _fuel: u64) -> Result<i32, StoreError> {
    Err(StoreError::Conflict(
        "WASM runtime requires building with --features wasm".to_owned(),
    ))
}

impl StateraDb {
    /// Register or evolve a runtime Custom Object (`statera.extension/1`).
    /// Strictly enforces `ExtensionSafety.lean` & `WasmCapabilityConfinement.lean`:
    /// - Rejects protected namespaces (`ledger`, `audit`, `auth`, `core`, `pqc`),
    /// - Rejects dropping any column when records already exist for that model.
    pub fn upsert_custom_object(
        &self,
        company_id: CompanyId,
        namespace_prefix: &str,
        model_name: &str,
        label: &str,
        fields: &[String],
    ) -> Result<CustomObjectRow, StoreError> {
        let ns = namespace_prefix;
        if is_protected_core_namespace(ns) {
            return Err(StoreError::Forbidden(format!(
                "custom object '{model_name}' in namespace '{ns}' violates core namespace isolation"
            )));
        }
        let model = Self::require_x_model(model_name)?;
        let existing: Option<(i64, String)> = self
            .conn
            .query_row(
                "SELECT id, fields_json FROM custom_objects WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2)",
                params![to_i64(company_id)?, model],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((_, old_fields_json)) = existing {
            let old_fields: Vec<String> = serde_json::from_str(&old_fields_json).unwrap_or_default();
            let dropped = old_fields.iter().any(|f| !fields.contains(f));
            if dropped {
                let rec_count: i64 = self.conn.query_row(
                    "SELECT COUNT(*) FROM custom_object_records WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2)",
                    params![to_i64(company_id)?, model],
                    |r| r.get(0),
                )?;
                if rec_count > 0 {
                    return Err(StoreError::Forbidden(format!(
                        "refusing destructive column drop on non-empty custom object '{model}' ({rec_count} records)"
                    )));
                }
            }
        }
        let fields_json = serde_json::to_string(fields)?;
        self.conn.execute(
            "INSERT INTO custom_objects (company_id, namespace_prefix, model_name, label, fields_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, model_name) DO UPDATE SET label = excluded.label, fields_json = excluded.fields_json",
            params![
                to_i64(company_id)?,
                ns,
                model,
                label,
                fields_json,
                Utc::now().to_rfc3339(),
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM custom_objects WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2)",
            params![to_i64(company_id)?, model],
            |r| r.get(0),
        )?;
        Ok(CustomObjectRow {
            id: to_u64(id)?,
            namespace_prefix: ns.to_owned(),
            model_name: model,
            label: label.to_owned(),
            fields: fields.to_vec(),
        })
    }

    fn require_x_model(model_name: &str) -> Result<String, StoreError> {
        let clean = model_name.trim();
        let rest = clean.strip_prefix("x_").unwrap_or("");
        if !clean.starts_with("x_")
            || rest.is_empty()
            || !rest.chars().any(|c| c.is_ascii_alphanumeric())
            || !clean
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        {
            return Err(StoreError::Forbidden(format!(
                "custom object records may only access non-empty namespaced x_* models (got '{model_name}')"
            )));
        }
        Ok(clean.to_ascii_lowercase())
    }

    pub fn create_custom_record(
        &self,
        company_id: CompanyId,
        model_name: &str,
        data: &Value,
    ) -> Result<u64, StoreError> {
        let model = Self::require_x_model(model_name)?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO custom_object_records (company_id, model_name, data_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![to_i64(company_id)?, model, data.to_string(), now],
        )?;
        to_u64(self.conn.last_insert_rowid())
    }

    pub fn update_custom_record(
        &self,
        company_id: CompanyId,
        model_name: &str,
        id: u64,
        patch: &Value,
    ) -> Result<bool, StoreError> {
        let model = Self::require_x_model(model_name)?;
        let cur: Option<String> = self
            .conn
            .query_row(
                "SELECT data_json FROM custom_object_records WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2) AND id = ?3",
                params![to_i64(company_id)?, model, to_i64(id)?],
                |r| r.get(0),
            )
            .optional()?;
        let Some(raw) = cur else { return Ok(false) };
        let mut obj: Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
        if let (Some(dst), Some(src)) = (obj.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        self.conn.execute(
            "UPDATE custom_object_records SET data_json = ?1, updated_at = ?2 WHERE company_id = ?3 AND LOWER(model_name) = LOWER(?4) AND id = ?5",
            params![obj.to_string(), Utc::now().to_rfc3339(), to_i64(company_id)?, model, to_i64(id)?],
        )?;
        Ok(true)
    }

    pub fn delete_custom_record(&self, company_id: CompanyId, model_name: &str, id: u64) -> Result<bool, StoreError> {
        let model = Self::require_x_model(model_name)?;
        let n = self.conn.execute(
            "DELETE FROM custom_object_records WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2) AND id = ?3",
            params![to_i64(company_id)?, model, to_i64(id)?],
        )?;
        Ok(n > 0)
    }

    pub fn list_custom_records(&self, company_id: CompanyId, model_name: &str) -> Result<Vec<Value>, StoreError> {
        let model = Self::require_x_model(model_name)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, data_json FROM custom_object_records WHERE company_id = ?1 AND LOWER(model_name) = LOWER(?2) ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, model], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, raw) = r?;
            let mut v: Value = serde_json::from_str(&raw).unwrap_or_else(|_| serde_json::json!({}));
            if let Some(m) = v.as_object_mut() {
                m.insert("id".to_owned(), serde_json::json!(id));
            }
            out.push(v);
        }
        Ok(out)
    }

    /// Register a declarative view (`list`, `form`, `kanban`, `calendar`, `gantt`, `pivot`, `graph`).
    pub fn upsert_declarative_view(
        &self,
        company_id: CompanyId,
        model_name: &str,
        view_kind: &str,
        spec_json: &str,
    ) -> Result<(), StoreError> {
        let clean_model = Self::require_x_model(model_name)?;
        if !is_valid_declarative_view(view_kind) {
            return Err(StoreError::Conflict(format!("unsupported view kind '{view_kind}'")));
        }
        self.conn.execute(
            "INSERT INTO declarative_views (company_id, model_name, view_kind, spec_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(company_id, model_name, view_kind) DO UPDATE SET spec_json = excluded.spec_json",
            params![to_i64(company_id)?, clean_model, view_kind, spec_json, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// Sign a WASM plugin manifest + bytecode with `ML-DSA-65` for admission (binds caps, fuel, and drop flag).
    pub fn sign_wasm_plugin(&self, m: &WasmPluginManifest, wasm_bytes: &[u8]) -> Result<String, StoreError> {
        if wasm_bytes.len() > statera_core::wasm_ext::MAX_WASM_BYTES {
            return Err(StoreError::Forbidden("WASM plugin exceeds maximum bytecode size cap".to_owned()));
        }
        let sha3 = sha3_256_hex(wasm_bytes);
        let caps_json = serde_json::to_string(&m.caps)?;
        let payload = format!(
            "statera.wasm/2|{}|{}|{}|{}|{}|{sha3}",
            m.plugin_id, m.namespace_prefix, caps_json, m.fuel_limit, m.drops_non_empty_column
        );
        let kp = self.active_audit_keypair()?;
        Ok(statera_pqc::sign_detached_in(statera_pqc::SigDomain::WasmPlugin, &kp, payload.as_bytes())?)
    }

    /// Admit and (when `--features wasm` is enabled) execute a sandboxed WebAssembly plugin.
    #[expect(clippy::too_many_arguments, reason = "WASM admission takes manifest, bytes, signature, and invocation args")]
    pub fn admit_and_run_wasm_plugin(
        &self,
        company_id: CompanyId,
        manifest: &WasmPluginManifest,
        wasm_bytes: &[u8],
        signature_hex: &str,
        export_fn: &str,
        arg_a: i32,
        arg_b: i32,
    ) -> Result<WasmExecResult, StoreError> {
        if wasm_bytes.len() > statera_core::wasm_ext::MAX_WASM_BYTES {
            return Err(StoreError::Forbidden("WASM plugin exceeds maximum bytecode size cap".to_owned()));
        }
        let sha3 = sha3_256_hex(wasm_bytes);
        let caps_json = serde_json::to_string(&manifest.caps)?;
        let payload = format!(
            "statera.wasm/2|{}|{}|{}|{}|{}|{sha3}",
            manifest.plugin_id, manifest.namespace_prefix, caps_json, manifest.fuel_limit, manifest.drops_non_empty_column
        );
        let kp = self.active_audit_keypair()?;
        let sig_ok = statera_pqc::verify_detached_in(statera_pqc::SigDomain::WasmPlugin, &kp.public_key_hex, payload.as_bytes(), signature_hex).unwrap_or(false);
        let mut checked = manifest.clone();
        checked.signed_ml_dsa_65 = manifest.signed_ml_dsa_65 && sig_ok;
        let verdict = evaluate_wasm_plugin(&checked);
        if verdict != WasmAdmitVerdict::Admitted {
            return Err(StoreError::Forbidden(format!(
                "WASM plugin '{}' rejected by capability confinement policy: {}",
                manifest.plugin_id,
                verdict.as_str()
            )));
        }
        static_verify_wasm_bytecode(wasm_bytes)?;
        let (executed_runtime, output_i32, status_str) = if cfg!(feature = "wasm") {
            let val = run_wasm_i32_pair(wasm_bytes, export_fn, arg_a, arg_b, manifest.fuel_limit)?;
            (true, Some(val), "admitted")
        } else {
            (false, None, "verified_static_only")
        };
        self.conn.execute(
            "INSERT INTO wasm_plugins (company_id, plugin_id, namespace_prefix, caps_json, fuel_limit, wasm_sha3_hex, signature_hex, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(company_id, plugin_id) DO UPDATE SET namespace_prefix = excluded.namespace_prefix, caps_json = excluded.caps_json, fuel_limit = excluded.fuel_limit, wasm_sha3_hex = excluded.wasm_sha3_hex, signature_hex = excluded.signature_hex, status = excluded.status",
            params![
                to_i64(company_id)?, &manifest.plugin_id, &manifest.namespace_prefix, caps_json,
                to_i64(manifest.fuel_limit)?, sha3, signature_hex, status_str, Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(WasmExecResult {
            plugin_id: manifest.plugin_id.clone(),
            verdict,
            executed_runtime,
            output_i32,
        })
    }

    /// Ring-2 `fleet` cartridge CRUD (`fleet.vehicle`).
    pub fn upsert_fleet_vehicle(
        &self,
        company_id: CompanyId,
        plate: &str,
        model_name: &str,
        odometer_km: u64,
        driver_name: &str,
    ) -> Result<FleetVehicleRow, StoreError> {
        self.conn.execute(
            "INSERT INTO fleet_vehicles (company_id, plate, model_name, odometer_km, driver_name, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'active', ?6)
             ON CONFLICT(company_id, plate) DO UPDATE SET odometer_km = excluded.odometer_km, driver_name = excluded.driver_name",
            params![to_i64(company_id)?, plate, model_name, to_i64(odometer_km)?, driver_name, Utc::now().to_rfc3339()],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM fleet_vehicles WHERE company_id = ?1 AND plate = ?2",
            params![to_i64(company_id)?, plate],
            |r| r.get(0),
        )?;
        Ok(FleetVehicleRow {
            id: to_u64(id)?,
            plate: plate.to_owned(),
            model_name: model_name.to_owned(),
            odometer_km,
            driver_name: driver_name.to_owned(),
            status: "active".to_owned(),
        })
    }

    pub fn list_fleet_vehicles(&self, company_id: CompanyId) -> Result<Vec<FleetVehicleRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, plate, model_name, odometer_km, driver_name, status FROM fleet_vehicles WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok(FleetVehicleRow {
                id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                plate: r.get(1)?,
                model_name: r.get(2)?,
                odometer_km: to_u64(r.get::<_, i64>(3)?).unwrap_or(0),
                driver_name: r.get(4)?,
                status: r.get(5)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// Ring-2 `repairs` cartridge CRUD (`repair.order`).
    #[expect(clippy::too_many_arguments, reason = "repair order fields map 1:1 to schema columns")]
    pub fn upsert_repair_order(
        &self,
        company_id: CompanyId,
        order_ref: &str,
        asset_name: &str,
        issue_summary: &str,
        parts_cost_minor: u64,
        labor_cost_minor: u64,
        under_warranty: bool,
    ) -> Result<RepairOrderRow, StoreError> {
        self.conn.execute(
            "INSERT INTO repair_orders
                (company_id, order_ref, asset_name, issue_summary, parts_cost_minor, labor_cost_minor, under_warranty, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'confirmed', ?8)
             ON CONFLICT(company_id, order_ref) DO UPDATE SET parts_cost_minor = excluded.parts_cost_minor, labor_cost_minor = excluded.labor_cost_minor",
            params![
                to_i64(company_id)?,
                order_ref,
                asset_name,
                issue_summary,
                to_i64(parts_cost_minor)?,
                to_i64(labor_cost_minor)?,
                i64::from(under_warranty),
                Utc::now().to_rfc3339(),
            ],
        )?;
        let id: i64 = self.conn.query_row("SELECT id FROM repair_orders WHERE company_id = ?1 AND order_ref = ?2", params![to_i64(company_id)?, order_ref], |r| r.get(0))?;
        Ok(RepairOrderRow {
            id: to_u64(id)?, order_ref: order_ref.to_owned(), asset_name: asset_name.to_owned(),
            issue_summary: issue_summary.to_owned(), parts_cost_minor, labor_cost_minor, under_warranty, state: "confirmed".to_owned(),
        })
    }

    pub fn list_repair_orders(&self, company_id: CompanyId) -> Result<Vec<RepairOrderRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, order_ref, asset_name, issue_summary, parts_cost_minor, labor_cost_minor, under_warranty, state
             FROM repair_orders WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok(RepairOrderRow {
                id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0), order_ref: r.get(1)?, asset_name: r.get(2)?, issue_summary: r.get(3)?,
                parts_cost_minor: to_u64(r.get::<_, i64>(4)?).unwrap_or(0), labor_cost_minor: to_u64(r.get::<_, i64>(5)?).unwrap_or(0),
                under_warranty: r.get::<_, i64>(6)? != 0, state: r.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// Register an isolated `Pons` Tier-3 Python OCA Sidecar contract (`/json/2/` + `statera.thread/1`).
    pub fn register_pons_sidecar(
        &self, company_id: CompanyId, addon_name: &str, tier: &str, token_prefix: &str, webhook_source: &str, allowed_models: &[&str],
    ) -> Result<u64, StoreError> {
        self.conn.execute(
            "INSERT INTO pons_sidecars (company_id, addon_name, tier, json2_token_prefix, webhook_source, allowed_models_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(company_id, addon_name) DO UPDATE SET tier = excluded.tier, allowed_models_json = excluded.allowed_models_json",
            params![to_i64(company_id)?, addon_name, tier, token_prefix, webhook_source, serde_json::to_string(allowed_models)?, Utc::now().to_rfc3339()],
        )?;
        let id: i64 = self.conn.query_row("SELECT id FROM pons_sidecars WHERE company_id = ?1 AND addon_name = ?2", params![to_i64(company_id)?, addon_name], |r| r.get(0))?;
        to_u64(id)
    }
}

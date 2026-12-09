//! Wave 3.2 `BoM` & Kitchen Recipe Engineering (`Wareneinsatzquote`), Work Orders,
//! Routing, By-Products, Subcontracting, HACCP Quality Checks, & Equipment Maintenance.

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::valuation::split_mrp_byproduct_cost;
use statera_core::{CompanyId, MinorUnits, ProductId, Qty};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeComponent {
    pub ingredient_name: String,
    pub qty_grams: u64,
    pub unit_cost_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecipeEngineeringResult {
    pub recipe_id: u64,
    pub name: String,
    pub total_ingredient_cost_minor: MinorUnits,
    pub cost_per_portion_minor: MinorUnits,
    pub selling_price_minor: MinorUnits,
    pub wareneinsatz_bps: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkOrderResult {
    pub work_order_id: u64,
    pub finished_cost_minor: MinorUnits,
    pub byproduct_cost_minor: MinorUnits,
    pub gl_move_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HaccpCheckRow {
    pub id: u64,
    pub venue_name: String,
    pub checkpoint: String,
    pub temp_decideg_c: i64,
    pub passed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceRow {
    pub id: u64,
    pub asset_name: String,
    pub kind: String,
    pub state: String,
    pub scheduled_date: String,
}

impl StateraDb {
    /// Create/update a `BoM` or Kitchen Recipe and compute its `Wareneinsatzquote` (food-cost bps).
    #[expect(clippy::too_many_arguments, reason = "recipe BoM fields map 1:1 to schema columns")]
    pub fn upsert_recipe_bom(
        &self,
        company_id: CompanyId,
        finished_product_id: ProductId,
        name: &str,
        yield_qty: Qty,
        selling_price_minor: MinorUnits,
        components: &[RecipeComponent],
        byproduct_share_bps: u64,
        routing_json: &str,
        subcontract_vendor: &str,
    ) -> Result<RecipeEngineeringResult, StoreError> {
        let comp_json = serde_json::to_string(components)
            .map_err(|e| StoreError::Conflict(format!("recipe components json: {e}")))?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO recipes_bom
                (company_id, finished_product_id, name, yield_qty, selling_price_minor, components_json, byproduct_share_bps, routing_json, subcontract_vendor, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(company_id, name) DO UPDATE SET
                yield_qty = excluded.yield_qty,
                selling_price_minor = excluded.selling_price_minor,
                components_json = excluded.components_json,
                byproduct_share_bps = excluded.byproduct_share_bps",
            params![
                to_i64(company_id)?,
                to_i64(finished_product_id)?,
                name,
                to_i64(yield_qty.max(1))?,
                to_i64(selling_price_minor)?,
                comp_json,
                to_i64(byproduct_share_bps.min(10_000))?,
                routing_json,
                subcontract_vendor,
                now,
            ],
        )?;
        let recipe_id: i64 = self.conn.query_row(
            "SELECT id FROM recipes_bom WHERE company_id = ?1 AND name = ?2",
            params![to_i64(company_id)?, name],
            |r| r.get(0),
        )?;
        let total_cost: MinorUnits = components
            .iter()
            .fold(0_u64, |acc, c| acc.saturating_add(c.unit_cost_minor));
        let per_portion = total_cost / yield_qty.max(1);
        let wareneinsatz_bps = if selling_price_minor == 0 {
            0
        } else {
            u64::try_from((u128::from(per_portion) * 10_000) / u128::from(selling_price_minor))
                .unwrap_or(10_000)
        };
        Ok(RecipeEngineeringResult {
            recipe_id: to_u64(recipe_id)?,
            name: name.to_owned(),
            total_ingredient_cost_minor: total_cost,
            cost_per_portion_minor: per_portion,
            selling_price_minor,
            wareneinsatz_bps,
        })
    }

    /// Execute a Work Order for a recipe/BoM, splitting cost across finished goods & by-products and posting balanced GL.
    pub fn execute_work_order(
        &mut self,
        company_id: CompanyId,
        recipe_id: u64,
        batches: Qty,
    ) -> Result<WorkOrderResult, StoreError> {
        let (name, comp_json, byp_bps): (String, String, i64) = self.conn.query_row(
            "SELECT name, components_json, byproduct_share_bps FROM recipes_bom WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(recipe_id)?],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let comps: Vec<RecipeComponent> = serde_json::from_str(&comp_json).unwrap_or_default();
        let batch_cost: MinorUnits = comps.iter().fold(0_u64, |a, c| a.saturating_add(c.unit_cost_minor));
        let total_input = batch_cost.saturating_mul(batches.max(1));
        let (fin_cost, byp_cost) = split_mrp_byproduct_cost(total_input, to_u64(byp_bps)?);
        for (acct, nm, kd) in [
            (3980_u64, "Warenbestand (Raw)", "asset"),
            (7050_u64, "Fertige Erzeugnisse", "asset"),
            (7060_u64, "Nebenprodukte / By-Products", "asset"),
        ] {
            self.conn.execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, ?3, ?3, ?4)",
                params![to_i64(company_id)?, to_i64(acct)?, nm, kd],
            )?;
        }
        let mut lines = vec![
            JournalLine { company_id, account_id: 7050, debit: fin_cost, credit: 0, label: format!("WO finished {name}") },
            JournalLine { company_id, account_id: 3980, debit: 0, credit: total_input, label: format!("WO raw consumed {name}") },
        ];
        if byp_cost > 0 {
            lines.push(JournalLine { company_id, account_id: 7060, debit: byp_cost, credit: 0, label: format!("WO byproduct {name}") });
        }
        let mv = self.post_journal_move(&(format!("WO-{recipe_id}-{batches}")), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("WO-{recipe_id}-{batches}"),
            lines,
        })?;
        self.conn.execute(
            "INSERT INTO work_orders (company_id, recipe_id, target_qty, status, actual_cost_minor, byproduct_cost_minor, gl_move_id, created_at)
             VALUES (?1, ?2, ?3, 'done', ?4, ?5, ?6, ?7)",
            params![
                to_i64(company_id)?,
                to_i64(recipe_id)?,
                to_i64(batches.max(1))?,
                to_i64(fin_cost)?,
                to_i64(byp_cost)?,
                to_i64(mv.move_id.unwrap_or(0))?,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(WorkOrderResult {
            work_order_id: to_u64(self.conn.last_insert_rowid())?,
            finished_cost_minor: fin_cost,
            byproduct_cost_minor: byp_cost,
            gl_move_id: mv.move_id.unwrap_or(0),
        })
    }

    /// Log an HACCP food-safety temperature checkpoint (in tenths of °C, e.g. `42` = 4.2 °C).
    #[expect(clippy::too_many_arguments, reason = "HACCP checkpoint fields map 1:1 to columns")]
    pub fn record_haccp_check(
        &self,
        company_id: CompanyId,
        venue_name: &str,
        checkpoint: &str,
        temp_decideg_c: i64,
        min_decideg_c: i64,
        max_decideg_c: i64,
        recorded_by: &str,
    ) -> Result<HaccpCheckRow, StoreError> {
        let passed = temp_decideg_c >= min_decideg_c && temp_decideg_c <= max_decideg_c;
        self.conn.execute(
            "INSERT INTO haccp_checks (company_id, venue_name, checkpoint, temp_decideg_c, min_decideg_c, max_decideg_c, passed, recorded_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                to_i64(company_id)?,
                venue_name,
                checkpoint,
                temp_decideg_c,
                min_decideg_c,
                max_decideg_c,
                i64::from(passed),
                recorded_by,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(HaccpCheckRow {
            id: to_u64(self.conn.last_insert_rowid())?,
            venue_name: venue_name.to_owned(),
            checkpoint: checkpoint.to_owned(),
            temp_decideg_c,
            passed,
        })
    }

    /// Schedule or complete a preventive/corrective equipment maintenance work request.
    pub fn schedule_maintenance(
        &self,
        company_id: CompanyId,
        asset_name: &str,
        kind: &str,
        scheduled_date: &str,
    ) -> Result<MaintenanceRow, StoreError> {
        self.conn.execute(
            "INSERT INTO maintenance_requests (company_id, asset_name, kind, state, scheduled_date, created_at)
             VALUES (?1, ?2, ?3, 'scheduled', ?4, ?5)",
            params![to_i64(company_id)?, asset_name, kind, scheduled_date, Utc::now().to_rfc3339()],
        )?;
        Ok(MaintenanceRow {
            id: to_u64(self.conn.last_insert_rowid())?,
            asset_name: asset_name.to_owned(),
            kind: kind.to_owned(),
            state: "scheduled".to_owned(),
            scheduled_date: scheduled_date.to_owned(),
        })
    }
}

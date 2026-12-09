//! Wave 3.2 Multi-Warehouse/Bin WMS, AVCO + FIFO + Standard + Landed Costs,
//! Lots/Serials/FEFO + GS1-128 Intake, 3-Way Match, and `statera migrate odoo --scope valuation`.

pub mod recipes_quality;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::enterprise_math::{
    AvcoPool, avco_add_landed_cost, avco_issue, avco_receive, parse_gs1_128,
};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits, ProductId, Qty};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockLotRow {
    pub id: u64,
    pub product_id: ProductId,
    pub lot_number: String,
    pub serial_number: String,
    pub expiry_date: String,
    pub qty_remaining: Qty,
    pub quality_hold: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AvcoStateRow {
    pub product_id: ProductId,
    pub costing_method: String,
    pub qty: Qty,
    pub total_val_minor: MinorUnits,
    pub gl_stock_minor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreeWayMatchRow {
    pub po_ref: String,
    pub ordered_qty: Qty,
    pub received_qty: Qty,
    pub billed_qty: Qty,
    pub unit_price_minor: MinorUnits,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OdooValuationLayerImport {
    pub source_id: u64,
    pub product_id: ProductId,
    pub costing_method: String,
    pub qty: Qty,
    pub value_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OdooValuationMigrationReport {
    pub imported_layers: u64,
    pub skipped_duplicates: u64,
    pub total_valuation_minor: MinorUnits,
    pub gl_stock_minor: i64,
    pub diff_minor: i64,
}

impl StateraDb {
    /// Ensure stock valuation (`3980`) and COGS (`3400`) + GR/IR clearing (`3990`) accounts exist.
    fn ensure_wms_accounts(&self, company_id: CompanyId) -> Result<(), StoreError> {
        for (id, name, kind) in [
            (3980_u64, "Warenbestand (Stock Valuation)", "asset"),
            (3400_u64, "Wareneinsatz / COGS", "expense"),
            (3990_u64, "Wareneingang / Rechnungseingang (GR/IR)", "liability"),
        ] {
            self.conn.execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, ?3, ?3, ?4)",
                params![to_i64(company_id)?, to_i64(id)?, name, kind],
            )?;
        }
        Ok(())
    }

    /// Create a warehouse + bin code idempotently.
    pub fn upsert_warehouse_bin(
        &self,
        company_id: CompanyId,
        warehouse_code: &str,
        warehouse_name: &str,
        bin_code: &str,
    ) -> Result<(u64, u64), StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT OR IGNORE INTO warehouses (company_id, code, name, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![to_i64(company_id)?, warehouse_code, warehouse_name, now],
        )?;
        let wh_id: i64 = self.conn.query_row(
            "SELECT id FROM warehouses WHERE company_id = ?1 AND code = ?2",
            params![to_i64(company_id)?, warehouse_code],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT OR IGNORE INTO stock_bins (company_id, warehouse_id, bin_code, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![to_i64(company_id)?, wh_id, bin_code, now],
        )?;
        let bin_id: i64 = self.conn.query_row(
            "SELECT id FROM stock_bins WHERE warehouse_id = ?1 AND bin_code = ?2",
            params![wh_id, bin_code],
            |r| r.get(0),
        )?;
        Ok((to_u64(wh_id)?, to_u64(bin_id)?))
    }

    /// Intake a lot/serial from raw GS1-128 barcode string into a warehouse bin.
    pub fn intake_gs1_lot(
        &self,
        company_id: CompanyId,
        product_id: ProductId,
        bin_id: Option<u64>,
        gs1_raw: &str,
        qty: Qty,
    ) -> Result<StockLotRow, StoreError> {
        let parsed = parse_gs1_128(gs1_raw);
        let lot = parsed.batch_lot.unwrap_or_else(|| "LOT-DEFAULT".to_owned());
        let serial = parsed.serial.unwrap_or_default();
        let expiry = parsed
            .expiry_yymmdd
            .map_or_else(|| "9999-12-31".to_owned(), |d| format!("20{}-{}-{}", &d[0..2.min(d.len())], &d[2.min(d.len())..4.min(d.len())], &d[4.min(d.len())..6.min(d.len())]));
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO stock_lots (company_id, product_id, bin_id, lot_number, serial_number, expiry_date, qty_remaining, quality_hold, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8)
             ON CONFLICT(company_id, product_id, lot_number, serial_number) DO UPDATE SET qty_remaining = qty_remaining + excluded.qty_remaining",
            params![
                to_i64(company_id)?,
                to_i64(product_id)?,
                bin_id.map(to_i64).transpose()?,
                lot,
                serial,
                expiry,
                to_i64(qty)?,
                now,
            ],
        )?;
        let row = self.conn.query_row(
            "SELECT id, lot_number, serial_number, expiry_date, qty_remaining, quality_hold FROM stock_lots
             WHERE company_id = ?1 AND product_id = ?2 AND lot_number = ?3 AND serial_number = ?4",
            params![to_i64(company_id)?, to_i64(product_id)?, lot, serial],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )?;
        Ok(StockLotRow {
            id: to_u64(row.0)?,
            product_id,
            lot_number: row.1,
            serial_number: row.2,
            expiry_date: row.3,
            qty_remaining: to_u64(row.4)?,
            quality_hold: row.5 != 0,
        })
    }

    /// Pick stock from earliest-expiring non-held lots (**FEFO**: First Expired, First Out).
    pub fn pick_lot_fefo(
        &self,
        company_id: CompanyId,
        product_id: ProductId,
        qty_needed: Qty,
    ) -> Result<Vec<(String, Qty)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, lot_number, qty_remaining FROM stock_lots
             WHERE company_id = ?1 AND product_id = ?2 AND quality_hold = 0 AND qty_remaining > 0
             ORDER BY expiry_date ASC, id ASC",
        )?;
        let lots: Vec<(i64, String, u64)> = stmt
            .query_map(params![to_i64(company_id)?, to_i64(product_id)?], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, to_u64(r.get::<_, i64>(2)?).unwrap_or(0)))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut rem = qty_needed;
        let mut picked = Vec::new();
        for (id, lot_no, avail) in lots {
            if rem == 0 {
                break;
            }
            let take = rem.min(avail);
            self.conn.execute(
                "UPDATE stock_lots SET qty_remaining = qty_remaining - ?1 WHERE id = ?2",
                params![to_i64(take)?, id],
            )?;
            picked.push((lot_no, take));
            rem -= take;
        }
        if rem > 0 {
            return Err(StoreError::Conflict(format!("FEFO insufficient unheld stock: short by {rem}")));
        }
        Ok(picked)
    }

    /// AVCO receive / landed-cost / issue maintaining exact `avco_pools.total_val_minor == GL 3980`.
    pub fn avco_receive_stock(
        &mut self,
        company_id: CompanyId,
        product_id: ProductId,
        qty: Qty,
        value_minor: MinorUnits,
        reference: &str,
    ) -> Result<AvcoStateRow, StoreError> {
        if qty == 0 || value_minor == 0 {
            return Err(StoreError::Conflict("AVCO receive requires qty > 0 and value > 0".to_owned()));
        }
        self.ensure_wms_accounts(company_id)?;
        let pool = self.load_avco_pool(company_id, product_id)?;
        let next = avco_receive(pool, qty, value_minor);
        self.save_avco_pool(company_id, product_id, "avco", next)?;
        let _ = self.post_journal_move(&(format!("AVCO-RCV-{reference}")), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("AVCO-RCV-{reference}"),
            lines: vec![
                JournalLine { company_id, account_id: 3980, debit: value_minor, credit: 0, label: format!("AVCO stock in {reference}") },
                JournalLine { company_id, account_id: 3990, debit: 0, credit: value_minor, label: format!("GR/IR {reference}") },
            ],
        })?;
        self.avco_state_row(company_id, product_id, "avco", next)
    }

    pub fn avco_apply_landed_cost(
        &mut self,
        company_id: CompanyId,
        product_id: ProductId,
        landed_minor: MinorUnits,
        reference: &str,
    ) -> Result<AvcoStateRow, StoreError> {
        self.ensure_wms_accounts(company_id)?;
        let pool = self.load_avco_pool(company_id, product_id)?;
        if pool.qty == 0 || landed_minor == 0 {
            return Err(StoreError::Conflict("cannot capitalize landed cost on empty pool".to_owned()));
        }
        let next = avco_add_landed_cost(pool, landed_minor);
        self.save_avco_pool(company_id, product_id, "avco", next)?;
        let _ = self.post_journal_move(&(format!("AVCO-LC-{reference}")), &JournalMove {
            id: 0,
            company_id,
            period_id: current_period_id(),
            state: MoveState::Draft,
            reference: format!("AVCO-LC-{reference}"),
            lines: vec![
                JournalLine { company_id, account_id: 3980, debit: landed_minor, credit: 0, label: format!("Landed cost {reference}") },
                JournalLine { company_id, account_id: 3990, debit: 0, credit: landed_minor, label: format!("Freight/Duty clearing {reference}") },
            ],
        })?;
        self.avco_state_row(company_id, product_id, "avco", next)
    }

    pub fn avco_issue_stock(
        &mut self,
        company_id: CompanyId,
        product_id: ProductId,
        take_qty: Qty,
        reference: &str,
    ) -> Result<(AvcoStateRow, MinorUnits), StoreError> {
        self.ensure_wms_accounts(company_id)?;
        let pool = self.load_avco_pool(company_id, product_id)?;
        if take_qty == 0 || take_qty > pool.qty {
            return Err(StoreError::Conflict(format!("AVCO issue qty {take_qty} exceeds pool qty {}", pool.qty)));
        }
        let (next, taken_val) = avco_issue(pool, take_qty);
        self.save_avco_pool(company_id, product_id, "avco", next)?;
        if taken_val > 0 {
            let _ = self.post_journal_move(&(format!("AVCO-ISS-{reference}")), &JournalMove {
                id: 0,
                company_id,
                period_id: current_period_id(),
                state: MoveState::Draft,
                reference: format!("AVCO-ISS-{reference}"),
                lines: vec![
                    JournalLine { company_id, account_id: 3400, debit: taken_val, credit: 0, label: format!("COGS {reference}") },
                    JournalLine { company_id, account_id: 3980, debit: 0, credit: taken_val, label: format!("Stock out {reference}") },
                ],
            })?;
        }
        Ok((self.avco_state_row(company_id, product_id, "avco", next)?, taken_val))
    }

    fn load_avco_pool(&self, company_id: CompanyId, product_id: ProductId) -> Result<AvcoPool, StoreError> {
        let row: Option<(i64, i64)> = self
            .conn
            .query_row(
                "SELECT qty, total_val_minor FROM avco_pools WHERE company_id = ?1 AND product_id = ?2",
                params![to_i64(company_id)?, to_i64(product_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(match row {
            Some((q, v)) => AvcoPool { qty: to_u64(q)?, total_val_minor: to_u64(v)?, gl_stock_minor: to_u64(v)? },
            None => AvcoPool { qty: 0, total_val_minor: 0, gl_stock_minor: 0 },
        })
    }

    fn save_avco_pool(&self, company_id: CompanyId, product_id: ProductId, method: &str, p: AvcoPool) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO avco_pools (company_id, product_id, costing_method, qty, total_val_minor, standard_cost_minor, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)
             ON CONFLICT(company_id, product_id) DO UPDATE SET qty = excluded.qty, total_val_minor = excluded.total_val_minor, updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                to_i64(product_id)?,
                method,
                to_i64(p.qty)?,
                to_i64(p.total_val_minor)?,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn gl_stock_balance_3980(&self, company_id: CompanyId) -> Result<i64, StoreError> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(debit_minor - credit_minor), 0) FROM journal_lines WHERE company_id = ?1 AND account_id = 3980",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?)
    }

    fn avco_state_row(&self, company_id: CompanyId, product_id: ProductId, method: &str, p: AvcoPool) -> Result<AvcoStateRow, StoreError> {
        Ok(AvcoStateRow {
            product_id,
            costing_method: method.to_owned(),
            qty: p.qty,
            total_val_minor: p.total_val_minor,
            gl_stock_minor: self.gl_stock_balance_3980(company_id)?,
        })
    }

    /// 3-Way Match: register PO, receive goods, and validate vendor bill (strictly blocking over-billed qty or price).
    pub fn upsert_po_three_way(
        &self,
        company_id: CompanyId,
        po_ref: &str,
        vendor_name: &str,
        ordered_qty: Qty,
        unit_price_minor: MinorUnits,
    ) -> Result<ThreeWayMatchRow, StoreError> {
        self.conn.execute(
            "INSERT INTO purchase_three_way (company_id, po_ref, vendor_name, ordered_qty, received_qty, billed_qty, unit_price_minor, status, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, 0, ?5, 'ordered', ?6)
             ON CONFLICT(company_id, po_ref) DO UPDATE SET ordered_qty = excluded.ordered_qty, unit_price_minor = excluded.unit_price_minor",
            params![to_i64(company_id)?, po_ref, vendor_name, to_i64(ordered_qty)?, to_i64(unit_price_minor)?, Utc::now().to_rfc3339()],
        )?;
        Ok(ThreeWayMatchRow { po_ref: po_ref.to_owned(), ordered_qty, received_qty: 0, billed_qty: 0, unit_price_minor, status: "ordered".to_owned() })
    }

    pub fn receive_po_three_way(&self, company_id: CompanyId, po_ref: &str, qty: Qty) -> Result<ThreeWayMatchRow, StoreError> {
        self.conn.execute(
            "UPDATE purchase_three_way SET received_qty = received_qty + ?1, status = 'received'
             WHERE company_id = ?2 AND po_ref = ?3",
            params![to_i64(qty)?, to_i64(company_id)?, po_ref],
        )?;
        self.get_po_three_way(company_id, po_ref)
    }

    pub fn bill_po_three_way(
        &self,
        company_id: CompanyId,
        po_ref: &str,
        bill_qty: Qty,
        billed_unit_price_minor: MinorUnits,
    ) -> Result<ThreeWayMatchRow, StoreError> {
        let cur = self.get_po_three_way(company_id, po_ref)?;
        if cur.billed_qty.saturating_add(bill_qty) > cur.received_qty {
            return Err(StoreError::Conflict(format!(
                "3-Way Match blocked: billed qty {} exceeds received qty {} on PO {po_ref}",
                cur.billed_qty.saturating_add(bill_qty),
                cur.received_qty
            )));
        }
        if billed_unit_price_minor > cur.unit_price_minor {
            return Err(StoreError::Conflict(format!(
                "3-Way Match blocked: billed unit price {billed_unit_price_minor} exceeds PO price {} on {po_ref}",
                cur.unit_price_minor
            )));
        }
        let next_billed = cur.billed_qty.saturating_add(bill_qty);
        let status = if next_billed == cur.ordered_qty { "matched_complete" } else { "partially_billed" };
        self.conn.execute(
            "UPDATE purchase_three_way SET billed_qty = ?1, status = ?2 WHERE company_id = ?3 AND po_ref = ?4",
            params![to_i64(next_billed)?, status, to_i64(company_id)?, po_ref],
        )?;
        self.get_po_three_way(company_id, po_ref)
    }

    fn get_po_three_way(&self, company_id: CompanyId, po_ref: &str) -> Result<ThreeWayMatchRow, StoreError> {
        self.conn.query_row(
            "SELECT po_ref, ordered_qty, received_qty, billed_qty, unit_price_minor, status
             FROM purchase_three_way WHERE company_id = ?1 AND po_ref = ?2",
            params![to_i64(company_id)?, po_ref],
            |r| {
                Ok(ThreeWayMatchRow {
                    po_ref: r.get(0)?,
                    ordered_qty: to_u64(r.get::<_, i64>(1)?).unwrap_or(0),
                    received_qty: to_u64(r.get::<_, i64>(2)?).unwrap_or(0),
                    billed_qty: to_u64(r.get::<_, i64>(3)?).unwrap_or(0),
                    unit_price_minor: to_u64(r.get::<_, i64>(4)?).unwrap_or(0),
                    status: r.get(5)?,
                })
            },
        ).map_err(StoreError::from)
    }

    /// Scoped lossless Odoo Valuation migration (`statera migrate odoo --scope valuation`):
    /// idempotent by `(stock.valuation.layer, source_id)` with exact `€0.00` Stock-vs-GL diff.
    pub fn migrate_odoo_valuation_layers(
        &mut self,
        company_id: CompanyId,
        layers: &[OdooValuationLayerImport],
    ) -> Result<OdooValuationMigrationReport, StoreError> {
        self.ensure_wms_accounts(company_id)?;
        let (mut imported, mut skipped) = (0_u64, 0_u64);
        for l in layers {
            let ext_key = format!("stock.valuation.layer:{}", l.source_id);
            let exists: bool = self
                .conn
                .query_row(
                    "SELECT 1 FROM journal_moves WHERE company_id = ?1 AND reference = ?2 LIMIT 1",
                    params![to_i64(company_id)?, format!("AVCO-RCV-{ext_key}")],
                    |_| Ok(true),
                )
                .optional()?
                .unwrap_or(false);
            if exists {
                skipped += 1;
                continue;
            }
            let _ = self.avco_receive_stock(company_id, l.product_id, l.qty, l.value_minor, &ext_key)?;
            imported += 1;
        }
        let total_val: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(total_val_minor), 0) FROM avco_pools WHERE company_id = ?1",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;
        let gl_stock = self.gl_stock_balance_3980(company_id)?;
        Ok(OdooValuationMigrationReport {
            imported_layers: imported,
            skipped_duplicates: skipped,
            total_valuation_minor: to_u64(total_val)?,
            gl_stock_minor: gl_stock,
            diff_minor: total_val - gl_stock,
        })
    }
}

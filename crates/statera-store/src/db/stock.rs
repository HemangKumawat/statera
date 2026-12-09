//! Double-entry stock quant seeding, atomic conservation-checked transfers, and listing.

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::idempotency::ApplyOutcome;
use statera_core::inventory::{StockMove, StockMoveState, TwoLocState, finalize_move};
use statera_core::{CompanyId, LocationId, ProductId, Qty};

use super::{PostResult, StateraDb, StoreError, to_i64, to_u64};

impl StateraDb {
    pub fn seed_stock_quant(
        &mut self,
        company_id: CompanyId,
        product_id: ProductId,
        location_id: LocationId,
        qty: Qty,
    ) -> Result<(), StoreError> {
        let signer = self.audit_signer()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO stock_quants (company_id, product_id, location_id, qty)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, product_id, location_id) DO UPDATE SET qty = qty + excluded.qty",
            params![
                to_i64(company_id)?,
                to_i64(product_id)?,
                to_i64(location_id)?,
                to_i64(qty)?
            ],
        )?;
        let payload =
            format!("stock.seed|company={company_id}|prod={product_id}|loc={location_id}|qty={qty}");
        signer.append_tx(&tx, "stock.seed", payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Execute a double-entry stock transfer atomically with Lean-proved conservation and idempotency.
    pub fn execute_stock_move(
        &mut self,
        idempotency_key: &str,
        company_id: CompanyId,
        product_id: ProductId,
        src_loc: LocationId,
        dest_loc: LocationId,
        qty: Qty,
    ) -> Result<PostResult, StoreError> {
        let signer = self.audit_signer()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT result_id FROM seen_commands WHERE idempotency_key = ?1",
                params![idempotency_key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prev_id) = existing {
            return Ok(PostResult {
                outcome: ApplyOutcome::DuplicateNoop,
                move_id: Some(to_u64(prev_id)?),
                audit_seq: None,
            });
        }

        let src_qty: u64 = tx
            .query_row(
                "SELECT qty FROM stock_quants WHERE company_id = ?1 AND product_id = ?2 AND location_id = ?3",
                params![to_i64(company_id)?, to_i64(product_id)?, to_i64(src_loc)?],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64)
            .transpose()?
            .unwrap_or(0);
        let dest_qty: u64 = tx
            .query_row(
                "SELECT qty FROM stock_quants WHERE company_id = ?1 AND product_id = ?2 AND location_id = ?3",
                params![to_i64(company_id)?, to_i64(product_id)?, to_i64(dest_loc)?],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(to_u64)
            .transpose()?
            .unwrap_or(0);

        let st = TwoLocState {
            company_id,
            src_loc,
            dest_loc,
            src_qty,
            dest_qty,
        };
        let mv = StockMove {
            id: 0,
            company_id,
            product_id,
            src_loc,
            dest_loc,
            qty,
            state: StockMoveState::Assigned,
        };
        let (st2, done_mv) = finalize_move(st, &mv)?;

        tx.execute(
            "INSERT INTO stock_quants (company_id, product_id, location_id, qty)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, product_id, location_id) DO UPDATE SET qty = excluded.qty",
            params![
                to_i64(company_id)?,
                to_i64(product_id)?,
                to_i64(src_loc)?,
                to_i64(st2.src_qty)?
            ],
        )?;
        tx.execute(
            "INSERT INTO stock_quants (company_id, product_id, location_id, qty)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, product_id, location_id) DO UPDATE SET qty = excluded.qty",
            params![
                to_i64(company_id)?,
                to_i64(product_id)?,
                to_i64(dest_loc)?,
                to_i64(st2.dest_qty)?
            ],
        )?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO stock_moves (company_id, product_id, src_loc, dest_loc, qty, state, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'done', ?6)",
            params![
                to_i64(company_id)?,
                to_i64(product_id)?,
                to_i64(src_loc)?,
                to_i64(dest_loc)?,
                to_i64(qty)?,
                now
            ],
        )?;
        let move_id = to_u64(tx.last_insert_rowid())?;
        tx.execute(
            "INSERT INTO seen_commands (idempotency_key, kind, result_id, created_at)
             VALUES (?1, 'stock.move', ?2, ?3)",
            params![idempotency_key, to_i64(move_id)?, now],
        )?;
        let audit_payload = serde_json::to_vec(&done_mv)?;
        let seq = signer.append_tx(&tx, "stock.move", &audit_payload)?;
        tx.commit()?;
        Ok(PostResult {
            outcome: ApplyOutcome::Committed,
            move_id: Some(move_id),
            audit_seq: Some(seq),
        })
    }

    pub fn list_stock_quants(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<(ProductId, LocationId, Qty)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT product_id, location_id, qty FROM stock_quants WHERE company_id = ?1 ORDER BY product_id, location_id",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (p, l, q) = r?;
            out.push((to_u64(p)?, to_u64(l)?, to_u64(q)?));
        }
        Ok(out)
    }
}

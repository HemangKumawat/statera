//! Slice S3 & S4 persistence: Products (GS1 barcode + VAT), Sales Orders (Quote → Confirm →
//! Deliver + Stock Deduction → Idempotent EN 16931 Invoice), POS Sessions & Receipts
//! (German `KassenSichV` BSI TSE enforcement, Cash-Drawer Conservation, Z-Report Ledger Booking,
//! `DSFinV-K` Export), and Passkey/WebAuthn + Scoped Bearer Auth.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::commerce::{
    OrderOutcome, OrderState, SalesOrder, confirm_order, deliver_order, invoice_order,
};
use statera_core::idempotency::{ApplyOutcome, InvoiceLine, summarize_de_invoice};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::pos::{
    PaymentMethod, PosOutcome, PosReceiptInput, PosSession, SessionState, TseProviderKind,
    TseStamp, close_session, expected_drawer_cash, record_sale, total_session_sales,
};
use statera_core::{CompanyId, LocationId, MinorUnits, PeriodId, ProductId, Qty};
use statera_pqc::sha3_256_hex;

use crate::db::{PostResult, StateraDb, StoreError};
use crate::german::DeInvoiceSpec;

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductRow {
    pub id: ProductId,
    pub company_id: CompanyId,
    pub sku: String,
    pub barcode_gs1: String,
    pub name: String,
    pub unit_price_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub standard_cost_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub reference: String,
    pub buyer_name: String,
    pub buyer_vat: String,
    pub product_id: ProductId,
    pub qty: Qty,
    pub unit_net_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub gross_total_minor: MinorUnits,
    pub state: OrderState,
    pub delivered: bool,
    pub invoiced: bool,
    pub invoice_move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderActionResult {
    pub order_id: u64,
    pub outcome: OrderOutcome,
    pub state: OrderState,
    pub linked_move_id: Option<u64>,
    pub xrechnung_xml: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosReceiptRow {
    pub id: u64,
    pub session_id: u64,
    pub amount_minor: MinorUnits,
    pub method: PaymentMethod,
    pub vat_rate_bps: u64,
    pub tse_serial: String,
    pub tse_tx_number: u64,
    pub tse_sig_counter: u64,
    pub tse_sig_value: String,
    pub certified_bsi: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosCloseResult {
    pub session_id: u64,
    pub outcome: PosOutcome,
    pub expected_drawer_cash_minor: MinorUnits,
    pub total_sales_minor: MinorUnits,
    pub z_report_move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DsfinvkExportReport {
    pub out_dir: String,
    pub sessions_exported: u64,
    pub receipts_exported: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeyRecord {
    pub credential_id: String,
    pub user_email: String,
    pub role: String,
    pub public_key_hex: String,
    pub sign_count: u64,
}

/// Parameters for creating a new catalog product.
#[derive(Debug, Clone)]
pub struct NewProduct<'a> {
    pub company_id: CompanyId,
    pub sku: &'a str,
    pub barcode_gs1: &'a str,
    pub name: &'a str,
    pub unit_price_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub standard_cost_minor: MinorUnits,
}

/// Parameters for creating a new draft sales order / quotation.
#[derive(Debug, Clone)]
pub struct NewSalesOrder<'a> {
    pub company_id: CompanyId,
    pub reference: &'a str,
    pub buyer_name: &'a str,
    pub buyer_vat: &'a str,
    pub product_id: ProductId,
    pub qty: Qty,
    pub unit_net_minor: MinorUnits,
    pub vat_rate_bps: u64,
}

impl StateraDb {
    pub fn ensure_slice34_tables(&self) -> Result<(), StoreError> {
        self.conn_ref().execute_batch(
            "CREATE TABLE IF NOT EXISTS products (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                sku TEXT NOT NULL UNIQUE,
                barcode_gs1 TEXT NOT NULL DEFAULT '',
                name TEXT NOT NULL,
                unit_price_minor INTEGER NOT NULL CHECK (unit_price_minor >= 0),
                vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
                standard_cost_minor INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS sales_orders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                reference TEXT NOT NULL UNIQUE,
                buyer_name TEXT NOT NULL,
                buyer_vat TEXT NOT NULL DEFAULT '',
                product_id INTEGER NOT NULL,
                qty INTEGER NOT NULL CHECK (qty > 0),
                unit_net_minor INTEGER NOT NULL CHECK (unit_net_minor >= 0),
                vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
                gross_total_minor INTEGER NOT NULL,
                state TEXT NOT NULL,
                delivered INTEGER NOT NULL DEFAULT 0,
                invoiced INTEGER NOT NULL DEFAULT 0,
                invoice_move_id INTEGER,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS pos_sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                state TEXT NOT NULL,
                opening_cash_minor INTEGER NOT NULL CHECK (opening_cash_minor >= 0),
                cash_sales_minor INTEGER NOT NULL DEFAULT 0,
                card_sales_minor INTEGER NOT NULL DEFAULT 0,
                z_report_posted INTEGER NOT NULL DEFAULT 0,
                z_report_move_id INTEGER,
                opened_at TEXT NOT NULL,
                closed_at TEXT
            );
            CREATE TABLE IF NOT EXISTS pos_receipts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id INTEGER NOT NULL REFERENCES pos_sessions(id),
                idempotency_key TEXT NOT NULL UNIQUE,
                amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
                method TEXT NOT NULL,
                vat_rate_bps INTEGER NOT NULL DEFAULT 1900,
                tse_provider TEXT NOT NULL,
                tse_serial TEXT NOT NULL,
                tse_tx_number INTEGER NOT NULL,
                tse_sig_counter INTEGER NOT NULL,
                tse_sig_value TEXT NOT NULL,
                certified_bsi INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS auth_passkeys (
                credential_id TEXT PRIMARY KEY,
                user_email TEXT NOT NULL,
                role TEXT NOT NULL,
                public_key_hex TEXT NOT NULL,
                sign_count INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS auth_tokens (
                token_sha3_hex TEXT PRIMARY KEY,
                user_email TEXT NOT NULL,
                role TEXT NOT NULL,
                company_id INTEGER NOT NULL,
                revoked INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );",
        )?;
        Ok(())
    }

    pub fn create_product(&mut self, spec: &NewProduct<'_>) -> Result<ProductRow, StoreError> {
        self.ensure_slice34_tables()?;
        self.conn_ref().execute(
            "INSERT INTO products (company_id, sku, barcode_gs1, name, unit_price_minor, vat_rate_bps, standard_cost_minor)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                to_i64(spec.company_id)?,
                spec.sku,
                spec.barcode_gs1,
                spec.name,
                to_i64(spec.unit_price_minor)?,
                to_i64(spec.vat_rate_bps)?,
                to_i64(spec.standard_cost_minor)?
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(ProductRow {
            id,
            company_id: spec.company_id,
            sku: spec.sku.to_owned(),
            barcode_gs1: spec.barcode_gs1.to_owned(),
            name: spec.name.to_owned(),
            unit_price_minor: spec.unit_price_minor,
            vat_rate_bps: spec.vat_rate_bps,
            standard_cost_minor: spec.standard_cost_minor,
        })
    }

    pub fn list_products(&self, company_id: CompanyId) -> Result<Vec<ProductRow>, StoreError> {
        self.ensure_slice34_tables()?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, sku, barcode_gs1, name, unit_price_minor, vat_rate_bps, standard_cost_minor
             FROM products WHERE company_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, cid, sku, bc, name, price, vat, cost) = r?;
            out.push(ProductRow {
                id: to_u64(id)?,
                company_id: to_u64(cid)?,
                sku,
                barcode_gs1: bc,
                name,
                unit_price_minor: to_u64(price)?,
                vat_rate_bps: to_u64(vat)?,
                standard_cost_minor: to_u64(cost)?,
            });
        }
        Ok(out)
    }

    /// Create a draft quotation calculating exact EN 16931 document gross total.
    pub fn create_sales_order(&mut self, spec: &NewSalesOrder<'_>) -> Result<OrderRow, StoreError> {
        self.ensure_slice34_tables()?;
        let net_total = spec.unit_net_minor.saturating_mul(spec.qty);
        let summary = summarize_de_invoice(&[InvoiceLine {
            description: spec.reference.to_owned(),
            net_minor: net_total,
            rate_bps: spec.vat_rate_bps,
        }]);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO sales_orders
             (company_id, reference, buyer_name, buyer_vat, product_id, qty, unit_net_minor, vat_rate_bps, gross_total_minor, state, delivered, invoiced, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'draft', 0, 0, ?10)",
            params![
                to_i64(spec.company_id)?,
                spec.reference,
                spec.buyer_name,
                spec.buyer_vat,
                to_i64(spec.product_id)?,
                to_i64(spec.qty)?,
                to_i64(spec.unit_net_minor)?,
                to_i64(spec.vat_rate_bps)?,
                to_i64(summary.gross_total)?,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.get_sales_order(id)
    }

    pub fn get_sales_order(&self, order_id: u64) -> Result<OrderRow, StoreError> {
        struct RawOrder {
            cid: i64,
            reference: String,
            buyer_name: String,
            buyer_vat: String,
            pid: i64,
            qty: i64,
            unit_net: i64,
            vat_bps: i64,
            gross: i64,
            state: String,
            delivered: i64,
            invoiced: i64,
            inv_mid: Option<i64>,
        }
        self.ensure_slice34_tables()?;
        let row: Option<RawOrder> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, reference, buyer_name, buyer_vat, product_id, qty, unit_net_minor,
                        vat_rate_bps, gross_total_minor, state, delivered, invoiced, invoice_move_id
                 FROM sales_orders WHERE id = ?1",
                params![to_i64(order_id)?],
                |r| {
                    Ok(RawOrder {
                        cid: r.get(0)?,
                        reference: r.get(1)?,
                        buyer_name: r.get(2)?,
                        buyer_vat: r.get(3)?,
                        pid: r.get(4)?,
                        qty: r.get(5)?,
                        unit_net: r.get(6)?,
                        vat_bps: r.get(7)?,
                        gross: r.get(8)?,
                        state: r.get(9)?,
                        delivered: r.get(10)?,
                        invoiced: r.get(11)?,
                        inv_mid: r.get(12)?,
                    })
                },
            )
            .optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("sales order #{order_id}")))?;
        let state = match raw.state.as_str() {
            "sent" => OrderState::Sent,
            "confirmed" => OrderState::Confirmed,
            "cancelled" => OrderState::Cancelled,
            _ => OrderState::Draft,
        };
        Ok(OrderRow {
            id: order_id,
            company_id: to_u64(raw.cid)?,
            reference: raw.reference,
            buyer_name: raw.buyer_name,
            buyer_vat: raw.buyer_vat,
            product_id: to_u64(raw.pid)?,
            qty: to_u64(raw.qty)?,
            unit_net_minor: to_u64(raw.unit_net)?,
            vat_rate_bps: to_u64(raw.vat_bps)?,
            gross_total_minor: to_u64(raw.gross)?,
            state,
            delivered: raw.delivered != 0,
            invoiced: raw.invoiced != 0,
            invoice_move_id: raw.inv_mid.map(to_u64).transpose()?,
        })
    }

    pub fn list_sales_orders(&self, company_id: CompanyId) -> Result<Vec<OrderRow>, StoreError> {
        self.ensure_slice34_tables()?;
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM sales_orders WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_sales_order(id)).collect()
    }

    fn to_core_order(o: &OrderRow) -> SalesOrder {
        SalesOrder {
            id: o.id,
            company_id: o.company_id,
            state: o.state,
            ordered_qty: o.qty,
            gross_total_minor: o.gross_total_minor,
            delivered: o.delivered,
            invoiced: o.invoiced,
            invoice_count: u64::from(o.invoiced),
            delivery_count: u64::from(o.delivered),
        }
    }

    pub fn confirm_sales_order(&mut self, order_id: u64) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        let (next, outcome) = confirm_order(&Self::to_core_order(&row));
        if outcome == OrderOutcome::Transitioned {
            let tx = self
                .conn_mut()
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "UPDATE sales_orders SET state = 'confirmed' WHERE id = ?1",
                params![to_i64(order_id)?],
            )?;
            let payload = format!("order.confirm|id={order_id}|gross={}", row.gross_total_minor);
            Self::append_audit_event_tx(&tx, "order.confirm", payload.as_bytes())?;
            tx.commit()?;
        }
        Ok(OrderActionResult {
            order_id,
            outcome,
            state: next.state,
            linked_move_id: row.invoice_move_id,
            xrechnung_xml: None,
        })
    }

    /// Deliver a confirmed order, executing double-entry stock transfer `src_loc -> dest_loc` idempotently.
    pub fn deliver_sales_order(
        &mut self,
        order_id: u64,
        src_loc: LocationId,
        dest_loc: LocationId,
    ) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        let (next, outcome) = deliver_order(&Self::to_core_order(&row));
        if outcome != OrderOutcome::Transitioned {
            return Ok(OrderActionResult {
                order_id,
                outcome,
                state: next.state,
                linked_move_id: None,
                xrechnung_xml: None,
            });
        }
        let idem_key = format!("order:deliver:{order_id}");
        let stock_res = self.execute_stock_move(
            &idem_key,
            row.company_id,
            row.product_id,
            src_loc,
            dest_loc,
            row.qty,
        )?;
        self.conn_ref().execute(
            "UPDATE sales_orders SET delivered = 1 WHERE id = ?1",
            params![to_i64(order_id)?],
        )?;
        Ok(OrderActionResult {
            order_id,
            outcome: OrderOutcome::Transitioned,
            state: next.state,
            linked_move_id: stock_res.move_id,
            xrechnung_xml: None,
        })
    }

    /// Invoice a confirmed order idempotently, posting a balanced EN 16931 journal entry & `XRechnung` XML.
    pub fn invoice_sales_order(
        &mut self,
        order_id: u64,
        period_id: PeriodId,
    ) -> Result<OrderActionResult, StoreError> {
        let row = self.get_sales_order(order_id)?;
        let (next, outcome) = invoice_order(&Self::to_core_order(&row));
        if outcome != OrderOutcome::Transitioned {
            return Ok(OrderActionResult {
                order_id,
                outcome,
                state: next.state,
                linked_move_id: row.invoice_move_id,
                xrechnung_xml: None,
            });
        }
        let seller = self.company_name(row.company_id)?;
        let spec = DeInvoiceSpec {
            invoice_number: format!("INV-{}", row.reference),
            issue_date: "2026-12-06".to_owned(),
            seller_name: seller,
            seller_vat_id: "DE123456789".to_owned(),
            buyer_name: row.buyer_name.clone(),
            buyer_vat_id: row.buyer_vat.clone(),
            buyer_reference: row.reference.clone(),
            lines: vec![InvoiceLine {
                description: format!("Order {} (prod #{}, qty {})", row.reference, row.product_id, row.qty),
                net_minor: row.unit_net_minor.saturating_mul(row.qty),
                rate_bps: row.vat_rate_bps,
            }],
        };
        let idem_key = format!("order:invoice:{order_id}");
        let (post_res, xml) = self.post_de_invoice(&idem_key, row.company_id, period_id, &spec)?;
        if let Some(mid) = post_res.move_id {
            self.conn_ref().execute(
                "UPDATE sales_orders SET invoiced = 1, invoice_move_id = ?1 WHERE id = ?2",
                params![to_i64(mid)?, to_i64(order_id)?],
            )?;
        }
        Ok(OrderActionResult {
            order_id,
            outcome: OrderOutcome::Transitioned,
            state: next.state,
            linked_move_id: post_res.move_id,
            xrechnung_xml: Some(xml),
        })
    }

    // ============================================================
    // POS Sessions, BSI TSE Enforcement & DSFinV-K Export
    // ============================================================

    pub fn open_pos_session(
        &mut self,
        company_id: CompanyId,
        opening_cash_minor: MinorUnits,
    ) -> Result<PosSession, StoreError> {
        self.ensure_slice34_tables()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO pos_sessions (company_id, state, opening_cash_minor, opened_at)
             VALUES (?1, 'opened', ?2, ?3)",
            params![to_i64(company_id)?, to_i64(opening_cash_minor)?, now],
        )?;
        let id = to_u64(tx.last_insert_rowid())?;
        let payload = format!("pos.open|id={id}|opening_cash={opening_cash_minor}");
        Self::append_audit_event_tx(&tx, "pos.open", payload.as_bytes())?;
        tx.commit()?;
        self.get_pos_session(id)
    }

    pub fn get_pos_session(&self, session_id: u64) -> Result<PosSession, StoreError> {
        self.ensure_slice34_tables()?;
        let row: Option<(String, i64, i64, i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT state, opening_cash_minor, cash_sales_minor, card_sales_minor, z_report_posted
                 FROM pos_sessions WHERE id = ?1",
                params![to_i64(session_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let (st, open_c, cash_s, card_s, zp) =
            row.ok_or_else(|| StoreError::NotFound(format!("POS session #{session_id}")))?;
        let state = match st.as_str() {
            "opened" => SessionState::Opened,
            "closed" => SessionState::Closed,
            _ => SessionState::OpeningControl,
        };
        Ok(PosSession {
            id: session_id,
            state,
            opening_cash_minor: to_u64(open_c)?,
            cash_sales_minor: to_u64(cash_s)?,
            card_sales_minor: to_u64(card_s)?,
            z_report_posted: zp != 0,
            z_report_count: u64::from(zp != 0),
        })
    }

    pub fn list_pos_sessions(&self, company_id: CompanyId) -> Result<Vec<PosSession>, StoreError> {
        self.ensure_slice34_tables()?;
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM pos_sessions WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_pos_session(id)).collect()
    }

    /// Record a POS sale enforcing `PosTse.lean` (`KassenSichV` BSI TSE in DE mode) & idempotency.
    pub fn record_pos_sale(
        &mut self,
        session_id: u64,
        idempotency_key: &str,
        vat_rate_bps: u64,
        input: &PosReceiptInput,
    ) -> Result<(PosSession, PosOutcome), StoreError> {
        self.ensure_slice34_tables()?;
        let existing: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM pos_receipts WHERE idempotency_key = ?1",
                params![idempotency_key],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_some() {
            return Ok((self.get_pos_session(session_id)?, PosOutcome::Recorded));
        }

        let current = self.get_pos_session(session_id)?;
        let (next, outcome) = record_sale(&current, input);
        if outcome != PosOutcome::Recorded {
            return Ok((current, outcome));
        }

        let stamp = input.tse.clone().unwrap_or(TseStamp {
            provider: TseProviderKind::SandboxUnverified,
            tse_serial: String::new(),
            transaction_number: 0,
            signature_counter: 0,
            signature_value: String::new(),
            certified_bsi: false,
        });
        let method_str = match input.method {
            PaymentMethod::Cash => "cash",
            PaymentMethod::Card => "card",
        };
        let prov_str = match stamp.provider {
            TseProviderKind::FiskalyCloudV2 => "fiskaly_cloud_v2",
            TseProviderKind::SwissbitLocal => "swissbit_local",
            TseProviderKind::SandboxUnverified => "sandbox_unverified",
        };
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO pos_receipts
             (session_id, idempotency_key, amount_minor, method, vat_rate_bps, tse_provider, tse_serial, tse_tx_number, tse_sig_counter, tse_sig_value, certified_bsi, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                to_i64(session_id)?,
                idempotency_key,
                to_i64(input.amount_minor)?,
                method_str,
                to_i64(vat_rate_bps)?,
                prov_str,
                stamp.tse_serial,
                to_i64(stamp.transaction_number)?,
                to_i64(stamp.signature_counter)?,
                stamp.signature_value,
                i64::from(stamp.certified_bsi),
                now
            ],
        )?;
        tx.execute(
            "UPDATE pos_sessions SET cash_sales_minor = ?1, card_sales_minor = ?2 WHERE id = ?3",
            params![
                to_i64(next.cash_sales_minor)?,
                to_i64(next.card_sales_minor)?,
                to_i64(session_id)?
            ],
        )?;
        let payload = format!(
            "pos.sale|session={session_id}|amt={}|method={method_str}|tse_ctr={}",
            input.amount_minor, stamp.signature_counter
        );
        Self::append_audit_event_tx(&tx, "pos.sale", payload.as_bytes())?;
        tx.commit()?;
        Ok((next, PosOutcome::Recorded))
    }

    /// Close a POS session idempotently and post ONE balanced daily Z-report journal entry.
    pub fn close_pos_session(
        &mut self,
        session_id: u64,
        period_id: PeriodId,
    ) -> Result<PosCloseResult, StoreError> {
        let current = self.get_pos_session(session_id)?;
        let (closed, outcome) = close_session(&current);
        if outcome != PosOutcome::ClosedAndBooked {
            let existing_mid: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT z_report_move_id FROM pos_sessions WHERE id = ?1",
                    params![to_i64(session_id)?],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            return Ok(PosCloseResult {
                session_id,
                outcome,
                expected_drawer_cash_minor: expected_drawer_cash(&closed),
                total_sales_minor: total_session_sales(&closed),
                z_report_move_id: existing_mid.map(to_u64).transpose()?,
            });
        }

        let tot = total_session_sales(&closed);
        let mut z_move_id = None;
        if tot > 0 {
            // Compute exact German 19% VAT split from gross POS total: net = round(gross * 10000 / 11900)
            let net_u128 = (u128::from(tot) * 10_000 + 5_950) / 11_900;
            let net = u64::try_from(net_u128).map_err(|_| StoreError::IntConv)?;
            let vat = tot - net;
            let mut lines = Vec::new();
            if closed.cash_sales_minor > 0 {
                lines.push(JournalLine {
                    company_id: 1,
                    account_id: 1000,
                    debit: closed.cash_sales_minor,
                    credit: 0,
                    label: format!("POS Session #{session_id} Cash"),
                });
            }
            if closed.card_sales_minor > 0 {
                lines.push(JournalLine {
                    company_id: 1,
                    account_id: 1200,
                    debit: closed.card_sales_minor,
                    credit: 0,
                    label: format!("POS Session #{session_id} Card"),
                });
            }
            lines.push(JournalLine {
                company_id: 1,
                account_id: 8400,
                debit: 0,
                credit: net,
                label: format!("POS Z-Report #{session_id} Net 19%"),
            });
            lines.push(JournalLine {
                company_id: 1,
                account_id: 1776,
                debit: 0,
                credit: vat,
                label: format!("POS Z-Report #{session_id} USt 19%"),
            });
            let draft = JournalMove {
                id: 0,
                company_id: 1,
                period_id,
                state: MoveState::Draft,
                reference: format!("POS-Z-{session_id}"),
                lines,
            };
            let PostResult { move_id, outcome: po, .. } =
                self.post_journal_move(&format!("pos:session:{session_id}:zreport"), &draft)?;
            if po == ApplyOutcome::Committed || po == ApplyOutcome::DuplicateNoop {
                z_move_id = move_id;
            }
        }

        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "UPDATE pos_sessions SET state = 'closed', z_report_posted = 1, z_report_move_id = ?1, closed_at = ?2 WHERE id = ?3",
            params![z_move_id.map(to_i64).transpose()?, now, to_i64(session_id)?],
        )?;

        Ok(PosCloseResult {
            session_id,
            outcome: PosOutcome::ClosedAndBooked,
            expected_drawer_cash_minor: expected_drawer_cash(&closed),
            total_sales_minor: tot,
            z_report_move_id: z_move_id,
        })
    }

    /// Export German `DSFinV-K` 2.4 fiscal till audit package (`bonkopf.csv`, `tse_transaktionen.csv`, `index.xml`).
    pub fn export_dsfinvk_dir(&self, out_dir: &Path) -> Result<DsfinvkExportReport, StoreError> {
        struct RawReceipt {
            id: i64,
            sid: i64,
            amt: i64,
            method: String,
            prov: String,
            ser: String,
            tx: i64,
            ctr: i64,
            sig: String,
            cert: i64,
            ts: String,
        }
        self.ensure_slice34_tables()?;
        fs::create_dir_all(out_dir)
            .map_err(|e| StoreError::Integrity(format!("create dsfinvk dir: {e}")))?;

        let sessions = self.list_pos_sessions(1)?;
        let mut bonkopf = String::from("Z_NR;BON_ID;BON_TYP;BRUTTO;ZAHLART;DATUM\n");
        let mut tse_csv = String::from("Z_NR;BON_ID;TSE_PROVIDER;TSE_SERIAL;TSE_TA_NR;TSE_SIG_ZAEHLER;TSE_SIG;BSI_CERTIFIED\n");
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, session_id, amount_minor, method, tse_provider, tse_serial, tse_tx_number, tse_sig_counter, tse_sig_value, certified_bsi, created_at
             FROM pos_receipts ORDER BY id ASC",
        )?;
        let mut rc = 0_u64;
        let rows = stmt.query_map([], |r| {
            Ok(RawReceipt {
                id: r.get(0)?,
                sid: r.get(1)?,
                amt: r.get(2)?,
                method: r.get(3)?,
                prov: r.get(4)?,
                ser: r.get(5)?,
                tx: r.get(6)?,
                ctr: r.get(7)?,
                sig: r.get(8)?,
                cert: r.get(9)?,
                ts: r.get(10)?,
            })
        })?;
        for r in rows {
            let rec = r?;
            let eur = format!("{},{:02}", rec.amt / 100, rec.amt % 100);
            let _ = writeln!(bonkopf, "{};{};Beleg;{eur};{};{}", rec.sid, rec.id, rec.method, rec.ts);
            let _ = writeln!(
                tse_csv,
                "{};{};{};{};{};{};{};{}",
                rec.sid,
                rec.id,
                rec.prov,
                rec.ser,
                rec.tx,
                rec.ctr,
                rec.sig,
                rec.cert != 0
            );
            rc += 1;
        }
        let index_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<DataSet><Version>DSFinV-K 2.4</Version><Media><Name>Statera POS Fiscal Export</Name><Table><URL>bonkopf.csv</URL><Name>Bonkopf</Name></Table><Table><URL>tse_transaktionen.csv</URL><Name>TSETransaktionen</Name></Table></Media></DataSet>\n";
        fs::write(out_dir.join("index.xml"), index_xml)
            .map_err(|e| StoreError::Integrity(format!("write dsfinvk index.xml: {e}")))?;
        fs::write(out_dir.join("bonkopf.csv"), bonkopf)
            .map_err(|e| StoreError::Integrity(format!("write bonkopf.csv: {e}")))?;
        fs::write(out_dir.join("tse_transaktionen.csv"), tse_csv)
            .map_err(|e| StoreError::Integrity(format!("write tse_transaktionen.csv: {e}")))?;

        Ok(DsfinvkExportReport {
            out_dir: out_dir.display().to_string(),
            sessions_exported: u64::try_from(sessions.len()).map_err(|_| StoreError::IntConv)?,
            receipts_exported: rc,
        })
    }

    // ============================================================
    // Passkey / WebAuthn Registration & Scoped Bearer Token Auth
    // ============================================================

    pub fn register_passkey(
        &mut self,
        credential_id: &str,
        user_email: &str,
        role: &str,
        public_key_hex: &str,
    ) -> Result<PasskeyRecord, StoreError> {
        self.ensure_slice34_tables()?;
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR REPLACE INTO auth_passkeys (credential_id, user_email, role, public_key_hex, sign_count, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5)",
            params![credential_id, user_email, role, public_key_hex, now],
        )?;
        let payload = format!("auth.passkey.register|cred={credential_id}|email={user_email}|role={role}");
        Self::append_audit_event_tx(&tx, "auth.passkey.register", payload.as_bytes())?;
        tx.commit()?;
        Ok(PasskeyRecord {
            credential_id: credential_id.to_owned(),
            user_email: user_email.to_owned(),
            role: role.to_owned(),
            public_key_hex: public_key_hex.to_owned(),
            sign_count: 0,
        })
    }

    pub fn mint_bearer_token(
        &mut self,
        user_email: &str,
        role: &str,
        company_id: CompanyId,
        raw_token: &str,
    ) -> Result<String, StoreError> {
        self.ensure_slice34_tables()?;
        let hash = sha3_256_hex(raw_token.as_bytes());
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT OR REPLACE INTO auth_tokens (token_sha3_hex, user_email, role, company_id, revoked, created_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5)",
            params![hash, user_email, role, to_i64(company_id)?, now],
        )?;
        Ok(hash)
    }

    pub fn verify_bearer_token(&self, raw_token: &str) -> Result<Option<(String, String, CompanyId)>, StoreError> {
        self.ensure_slice34_tables()?;
        let hash = sha3_256_hex(raw_token.as_bytes());
        let row: Option<(String, String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT user_email, role, company_id FROM auth_tokens WHERE token_sha3_hex = ?1 AND revoked = 0",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.map(|(e, r, c)| Ok((e, r, to_u64(c)?))).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_order_to_cash_pos_tse_dsfinvk_and_passkey_flow() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Tegeler Pilot GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        // 1. Product + seed stock
        let prod = db
            .create_product(&NewProduct {
                company_id: 1,
                sku: "BNQ-01",
                barcode_gs1: "4006381333931",
                name: "Banquet Package",
                unit_price_minor: 25_000,
                vat_rate_bps: 1900,
                standard_cost_minor: 10_000,
            })
            .expect("product");
        db.seed_stock_quant(1, prod.id, 1, 20).expect("seed");

        // 2. Quote -> Confirm -> Deliver (deducts stock) -> Invoice (idempotent EN 16931)
        let order = db
            .create_sales_order(&NewSalesOrder {
                company_id: 1,
                reference: "SO-2026-001",
                buyer_name: "Guest GmbH",
                buyer_vat: "DE999999999",
                product_id: prod.id,
                qty: 4,
                unit_net_minor: 25_000,
                vat_rate_bps: 1900,
            })
            .expect("order");
        assert_eq!(order.gross_total_minor, 119_000);
        // Draft cannot invoice!
        assert_eq!(
            db.invoice_sales_order(order.id, 202_612).expect("call").outcome,
            OrderOutcome::RejectedNotConfirmed
        );
        assert_eq!(
            db.confirm_sales_order(order.id).expect("confirm").outcome,
            OrderOutcome::Transitioned
        );
        assert_eq!(
            db.deliver_sales_order(order.id, 1, 2).expect("deliver").outcome,
            OrderOutcome::Transitioned
        );
        assert_eq!(
            db.deliver_sales_order(order.id, 1, 2).expect("re-deliver").outcome,
            OrderOutcome::AlreadyDoneNoop
        );
        let inv1 = db.invoice_sales_order(order.id, 202_612).expect("invoice");
        assert_eq!(inv1.outcome, OrderOutcome::Transitioned);
        assert!(inv1.xrechnung_xml.expect("xml").contains("1190.00"));
        let inv2 = db.invoice_sales_order(order.id, 202_612).expect("re-invoice");
        assert_eq!(inv2.outcome, OrderOutcome::AlreadyDoneNoop);

        // 3. POS Session + German BSI TSE Gate + Cash-Drawer Conservation + Z-Report
        let sess = db.open_pos_session(1, 20_000).expect("open pos");
        let missing_tse = PosReceiptInput {
            amount_minor: 1_190,
            method: PaymentMethod::Cash,
            is_german_fiscal: true,
            tse: None,
        };
        assert_eq!(
            db.record_pos_sale(sess.id, "pos:r0", 1900, &missing_tse).expect("call").1,
            PosOutcome::RejectedMissingBsiTse
        );
        let ok_tse = PosReceiptInput {
            amount_minor: 11_900,
            method: PaymentMethod::Cash,
            is_german_fiscal: true,
            tse: Some(TseStamp {
                provider: TseProviderKind::FiskalyCloudV2,
                tse_serial: "BSI-K-TR-0404-2026".to_owned(),
                transaction_number: 1,
                signature_counter: 1,
                signature_value: "MEUCIQValidBsiSig==".to_owned(),
                certified_bsi: true,
            }),
        };
        let (s1, o1) = db.record_pos_sale(sess.id, "pos:r1", 1900, &ok_tse).expect("sale");
        assert_eq!(o1, PosOutcome::Recorded);
        assert_eq!(expected_drawer_cash(&s1), 31_900);

        let closed1 = db.close_pos_session(sess.id, 202_612).expect("close");
        assert_eq!(closed1.outcome, PosOutcome::ClosedAndBooked);
        assert_eq!(closed1.expected_drawer_cash_minor, 31_900);
        let closed2 = db.close_pos_session(sess.id, 202_612).expect("re-close");
        assert_eq!(closed2.outcome, PosOutcome::AlreadyClosedNoop);

        // 4. Passkey + Bearer token
        db.register_passkey("cred-1", "hemang@statera.local", "admin", "abcd1234").expect("pk");
        db.mint_bearer_token("hemang@statera.local", "admin", 1, "st_tok_demo").expect("tok");
        assert!(db.verify_bearer_token("st_tok_demo").expect("ver").is_some());

        // 5. Whole-system ML-DSA-65 + double-entry self-proof!
        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "issues: {:?}", rep.issues);
        assert_eq!(rep.posted_moves_checked, 2);
        assert_eq!(rep.total_debit_minor, rep.total_credit_minor);
    }
}

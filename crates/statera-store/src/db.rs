//! Single-writer `SQLite` WAL persistence with atomic idempotency, `GoBD` audit chain,
//! double-entry ledger, double-entry stock, and self-verifying `verify_all()`.

use std::path::Path;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::idempotency::ApplyOutcome;
use statera_core::inventory::{StockError, StockMove, StockMoveState, TwoLocState, finalize_move};
use statera_core::ledger::{
    JournalLine, JournalMove, MoveState, PostError, build_reversal_draft, is_balanced, post_move,
    total_credit, total_debit,
};
use statera_core::security::{CryptoProfile, SigAlg, admit_crypto_profile};
use statera_core::{CompanyId, LocationId, PeriodId, ProductId, Qty};
use statera_pqc::{
    AuditKeypair, PqcError, SignedAuditEntry, evaluate_live_pqc_profile,
    generate_ml_dsa_65_keypair, sign_audit_entry, verify_audit_chain,
};
use thiserror::Error;

use crate::german::{
    Camt053Entry, DeInvoiceSpec, build_de_invoice_move, clean_room_de_skr03_accounts,
    render_xrechnung_ubl_xml,
};

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("ledger rule rejected posting: {0}")]
    Ledger(#[from] PostError),
    #[error("inventory rule rejected move: {0}")]
    Stock(#[from] StockError),
    #[error("post-quantum crypto error: {0}")]
    Pqc(#[from] PqcError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("integrity failure: {0}")]
    Integrity(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("integer conversion error")]
    IntConv,
}

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::IntConv)
}

fn to_u64(v: i64) -> Result<u64, StoreError> {
    u64::try_from(v).map_err(|_| StoreError::IntConv)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialBalanceRow {
    pub account_id: u64,
    pub code: u64,
    pub name: String,
    pub debit_minor: u64,
    pub credit_minor: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationReport {
    pub ok: bool,
    pub company_count: u64,
    pub posted_moves_checked: u64,
    pub total_debit_minor: u128,
    pub total_credit_minor: u128,
    pub audit_entries_verified: u64,
    pub stock_quants_checked: u64,
    pub pqc_profile: CryptoProfile,
    pub pqc_admitted: bool,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostResult {
    pub outcome: ApplyOutcome,
    pub move_id: Option<u64>,
    pub audit_seq: Option<u64>,
}

pub struct StateraDb {
    conn: Connection,
}

impl std::fmt::Debug for StateraDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StateraDb").finish_non_exhaustive()
    }
}

impl StateraDb {
    pub(crate) fn conn_ref(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub(crate) fn append_audit_event_tx(
        tx: &rusqlite::Transaction<'_>,
        event_type: &str,
        payload: &[u8],
    ) -> Result<u64, StoreError> {
        Self::append_audit_tx(tx, event_type, payload)
    }

    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let db = Self { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS companies (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL UNIQUE,
                country TEXT NOT NULL,
                preset TEXT NOT NULL,
                vat_id TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS accounts (
                company_id INTEGER NOT NULL,
                code INTEGER NOT NULL,
                parent_code INTEGER,
                name_en TEXT NOT NULL,
                name_de TEXT NOT NULL,
                kind TEXT NOT NULL,
                PRIMARY KEY (company_id, code)
            );
            CREATE TABLE IF NOT EXISTS locked_periods (
                company_id INTEGER NOT NULL,
                period_id INTEGER NOT NULL,
                locked_at TEXT NOT NULL,
                PRIMARY KEY (company_id, period_id)
            );
            CREATE TABLE IF NOT EXISTS journal_moves (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                period_id INTEGER NOT NULL,
                state TEXT NOT NULL,
                reference TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS journal_lines (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                move_id INTEGER NOT NULL REFERENCES journal_moves(id),
                company_id INTEGER NOT NULL,
                account_id INTEGER NOT NULL,
                debit_minor INTEGER NOT NULL CHECK (debit_minor >= 0),
                credit_minor INTEGER NOT NULL CHECK (credit_minor >= 0),
                label TEXT NOT NULL,
                CHECK (debit_minor = 0 OR credit_minor = 0)
            );
            CREATE TABLE IF NOT EXISTS stock_quants (
                company_id INTEGER NOT NULL,
                product_id INTEGER NOT NULL,
                location_id INTEGER NOT NULL,
                qty INTEGER NOT NULL CHECK (qty >= 0),
                PRIMARY KEY (company_id, product_id, location_id)
            );
            CREATE TABLE IF NOT EXISTS stock_moves (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                product_id INTEGER NOT NULL,
                src_loc INTEGER NOT NULL,
                dest_loc INTEGER NOT NULL,
                qty INTEGER NOT NULL CHECK (qty > 0),
                state TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS seen_commands (
                idempotency_key TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                result_id INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS audit_keys (
                key_id TEXT PRIMARY KEY,
                alg TEXT NOT NULL,
                public_key_hex TEXT NOT NULL,
                secret_key_hex TEXT NOT NULL,
                created_at TEXT NOT NULL,
                prev_key_id TEXT
            );
            CREATE TABLE IF NOT EXISTS audit_chain (
                seq INTEGER PRIMARY KEY,
                key_id TEXT NOT NULL,
                prev_hash_hex TEXT NOT NULL,
                payload_hash_hex TEXT NOT NULL,
                entry_hash_hex TEXT NOT NULL,
                sig_alg TEXT NOT NULL,
                signature_hex TEXT NOT NULL,
                event_type TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS partners (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                company_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                vat_id TEXT NOT NULL DEFAULT '',
                tax_number TEXT NOT NULL DEFAULT '',
                peppol_id TEXT NOT NULL DEFAULT '',
                email TEXT NOT NULL DEFAULT ''
            );",
        )?;
        Ok(())
    }

    /// Initialize a new German/EU company with SKR03 accounts and a fresh `ML-DSA-65` audit key.
    pub fn init_company(
        &mut self,
        name: &str,
        country: &str,
        preset: &str,
        vat_id: &str,
    ) -> Result<(CompanyId, String), StoreError> {
        let now = Utc::now().to_rfc3339();
        let kp = generate_ml_dsa_65_keypair()?;
        let key_id = format!("mldsa65-{}", &kp.public_key_hex[..16]);

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO companies (id, name, country, preset, vat_id, created_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            params![name, country, preset, vat_id, now],
        )?;
        for acc in clean_room_de_skr03_accounts() {
            let code_i = to_i64(acc.code)?;
            let parent_i = acc.parent_code.map(to_i64).transpose()?;
            tx.execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
                 VALUES (1, ?1, ?2, ?3, ?4, ?5)",
                params![code_i, parent_i, acc.name_en, acc.name_de, acc.kind],
            )?;
        }
        let existing_key: Option<String> = tx
            .query_row("SELECT key_id FROM audit_keys LIMIT 1", [], |r| r.get(0))
            .optional()?;
        let active_key_id = if let Some(k) = existing_key {
            k
        } else {
            tx.execute(
                "INSERT INTO audit_keys (key_id, alg, public_key_hex, secret_key_hex, created_at)
                 VALUES (?1, 'ml_dsa_65', ?2, ?3, ?4)",
                params![key_id, kp.public_key_hex, kp.secret_key_hex, now],
            )?;
            let genesis_payload = format!("company.init|id=1|name={name}|country={country}");
            let entry = sign_audit_entry(&kp, 0, &"0".repeat(64), genesis_payload.as_bytes())?;
            tx.execute(
                "INSERT INTO audit_chain
                 (seq, key_id, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg, signature_hex, event_type, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'ml_dsa_65', ?6, 'company.init', ?7)",
                params![
                    to_i64(entry.seq)?,
                    key_id,
                    entry.prev_hash_hex,
                    entry.payload_hash_hex,
                    entry.entry_hash_hex,
                    entry.signature_hex,
                    now
                ],
            )?;
            key_id
        };
        tx.commit()?;
        Ok((1, active_key_id))
    }

    fn load_active_key_tx(tx: &rusqlite::Transaction<'_>) -> Result<(String, AuditKeypair), StoreError> {
        let row: Option<(String, String, String)> = tx
            .query_row(
                "SELECT key_id, public_key_hex, secret_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (key_id, public_key_hex, secret_key_hex) =
            row.ok_or_else(|| StoreError::NotFound("no ML-DSA-65 audit key initialized".to_owned()))?;
        Ok((
            key_id,
            AuditKeypair {
                public_key_hex,
                secret_key_hex,
            },
        ))
    }

    fn append_audit_tx(
        tx: &rusqlite::Transaction<'_>,
        event_type: &str,
        payload: &[u8],
    ) -> Result<u64, StoreError> {
        let (key_id, kp) = Self::load_active_key_tx(tx)?;
        let tip: Option<(i64, String)> = tx
            .query_row(
                "SELECT seq, entry_hash_hex FROM audit_chain ORDER BY seq DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (next_seq, prev_hash) = match tip {
            Some((s, h)) => (to_u64(s)? + 1, h),
            None => (0, "0".repeat(64)),
        };
        let entry = sign_audit_entry(&kp, next_seq, &prev_hash, payload)?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO audit_chain
             (seq, key_id, prev_hash_hex, payload_hash_hex, entry_hash_hex, sig_alg, signature_hex, event_type, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'ml_dsa_65', ?6, ?7, ?8)",
            params![
                to_i64(entry.seq)?,
                key_id,
                entry.prev_hash_hex,
                entry.payload_hash_hex,
                entry.entry_hash_hex,
                entry.signature_hex,
                event_type,
                now
            ],
        )?;
        Ok(entry.seq)
    }

    pub fn lock_period(&mut self, company_id: CompanyId, period_id: PeriodId) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO locked_periods (company_id, period_id, locked_at) VALUES (?1, ?2, ?3)",
            params![to_i64(company_id)?, to_i64(period_id)?, now],
        )?;
        let payload = format!("period.lock|company={company_id}|period={period_id}");
        Self::append_audit_tx(&tx, "period.lock", payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    /// Post a double-entry journal move atomically with idempotency and PQ audit signing.
    pub fn post_journal_move(
        &mut self,
        idempotency_key: &str,
        draft: &JournalMove,
    ) -> Result<PostResult, StoreError> {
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

        let mut stmt = tx.prepare("SELECT period_id FROM locked_periods WHERE company_id = ?1")?;
        let locked_rows = stmt.query_map(params![to_i64(draft.company_id)?], |r| r.get::<_, i64>(0))?;
        let mut locked = Vec::new();
        for p in locked_rows {
            locked.push(to_u64(p?)?);
        }
        drop(stmt);

        let posted = post_move(&locked, draft)?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO journal_moves (company_id, period_id, state, reference, created_at)
             VALUES (?1, ?2, 'posted', ?3, ?4)",
            params![
                to_i64(posted.company_id)?,
                to_i64(posted.period_id)?,
                posted.reference,
                now
            ],
        )?;
        let move_id = to_u64(tx.last_insert_rowid())?;
        for line in &posted.lines {
            tx.execute(
                "INSERT INTO journal_lines (move_id, company_id, account_id, debit_minor, credit_minor, label)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    to_i64(move_id)?,
                    to_i64(line.company_id)?,
                    to_i64(line.account_id)?,
                    to_i64(line.debit)?,
                    to_i64(line.credit)?,
                    line.label
                ],
            )?;
        }
        tx.execute(
            "INSERT INTO seen_commands (idempotency_key, kind, result_id, created_at)
             VALUES (?1, 'ledger.post', ?2, ?3)",
            params![idempotency_key, to_i64(move_id)?, now],
        )?;
        let audit_payload = serde_json::to_vec(&posted)?;
        let seq = Self::append_audit_tx(&tx, "ledger.post", &audit_payload)?;
        tx.commit()?;
        Ok(PostResult {
            outcome: ApplyOutcome::Committed,
            move_id: Some(move_id),
            audit_seq: Some(seq),
        })
    }

    /// Issue & post a German EN 16931 invoice, returning both its `PostResult` and `XRechnung` XML.
    pub fn post_de_invoice(
        &mut self,
        idempotency_key: &str,
        company_id: CompanyId,
        period_id: PeriodId,
        spec: &DeInvoiceSpec,
    ) -> Result<(PostResult, String), StoreError> {
        let (draft, _) = build_de_invoice_move(0, company_id, period_id, spec);
        let xml = render_xrechnung_ubl_xml(spec);
        let res = self.post_journal_move(idempotency_key, &draft)?;
        Ok((res, xml))
    }

    /// Create and post a balanced reversal for an existing posted move (`GoBD`-compliant correction).
    pub fn reverse_journal_move(
        &mut self,
        idempotency_key: &str,
        original_move_id: u64,
    ) -> Result<PostResult, StoreError> {
        let orig = self.get_journal_move(original_move_id)?;
        let rev_draft = build_reversal_draft(0, &orig)?;
        self.post_journal_move(idempotency_key, &rev_draft)
    }

    /// Import CAMT.053 bank entries idempotently using `bank_tx_id` as the external command key.
    pub fn import_camt053_entries(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        entries: &[Camt053Entry],
    ) -> Result<(u64, u64), StoreError> {
        let mut committed = 0_u64;
        let mut duplicates = 0_u64;
        for e in entries {
            let key = format!("camt053:{company_id}:{}", e.bank_tx_id);
            let lines = if e.is_credit {
                vec![
                    JournalLine {
                        company_id,
                        account_id: 1200,
                        debit: e.amount_minor,
                        credit: 0,
                        label: format!("Bank CRDT {}", e.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: 1400,
                        debit: 0,
                        credit: e.amount_minor,
                        label: format!("Clear AR {}", e.remittance_info),
                    },
                ]
            } else {
                vec![
                    JournalLine {
                        company_id,
                        account_id: 1600,
                        debit: e.amount_minor,
                        credit: 0,
                        label: format!("Clear AP {}", e.remittance_info),
                    },
                    JournalLine {
                        company_id,
                        account_id: 1200,
                        debit: 0,
                        credit: e.amount_minor,
                        label: format!("Bank DBIT {}", e.remittance_info),
                    },
                ]
            };
            let draft = JournalMove {
                id: 0,
                company_id,
                period_id,
                state: MoveState::Draft,
                reference: e.bank_tx_id.clone(),
                lines,
            };
            let res = self.post_journal_move(&key, &draft)?;
            match res.outcome {
                ApplyOutcome::Committed => committed += 1,
                ApplyOutcome::DuplicateNoop => duplicates += 1,
                ApplyOutcome::RejectedUnbalanced => {}
            }
        }
        Ok((committed, duplicates))
    }

    pub fn seed_stock_quant(
        &mut self,
        company_id: CompanyId,
        product_id: ProductId,
        location_id: LocationId,
        qty: Qty,
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO stock_quants (company_id, product_id, location_id, qty)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, product_id, location_id) DO UPDATE SET qty = qty + excluded.qty",
            params![to_i64(company_id)?, to_i64(product_id)?, to_i64(location_id)?, to_i64(qty)?],
        )?;
        let payload = format!("stock.seed|company={company_id}|prod={product_id}|loc={location_id}|qty={qty}");
        Self::append_audit_tx(&tx, "stock.seed", payload.as_bytes())?;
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
            params![to_i64(company_id)?, to_i64(product_id)?, to_i64(src_loc)?, to_i64(st2.src_qty)?],
        )?;
        tx.execute(
            "INSERT INTO stock_quants (company_id, product_id, location_id, qty)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, product_id, location_id) DO UPDATE SET qty = excluded.qty",
            params![to_i64(company_id)?, to_i64(product_id)?, to_i64(dest_loc)?, to_i64(st2.dest_qty)?],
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
        let seq = Self::append_audit_tx(&tx, "stock.move", &audit_payload)?;
        tx.commit()?;
        Ok(PostResult {
            outcome: ApplyOutcome::Committed,
            move_id: Some(move_id),
            audit_seq: Some(seq),
        })
    }

    pub fn get_journal_move(&self, move_id: u64) -> Result<JournalMove, StoreError> {
        let header: Option<(i64, i64, String, String)> = self
            .conn
            .query_row(
                "SELECT company_id, period_id, state, reference FROM journal_moves WHERE id = ?1",
                params![to_i64(move_id)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (company_id, period_id, state_str, reference) =
            header.ok_or_else(|| StoreError::NotFound(format!("journal move #{move_id}")))?;
        let state = match state_str.as_str() {
            "draft" => MoveState::Draft,
            "posted" => MoveState::Posted,
            _ => MoveState::Cancelled,
        };
        let mut stmt = self.conn.prepare(
            "SELECT company_id, account_id, debit_minor, credit_minor, label
             FROM journal_lines WHERE move_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(move_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut lines = Vec::new();
        for r in rows {
            let (cid, aid, deb, cred, label) = r?;
            lines.push(JournalLine {
                company_id: to_u64(cid)?,
                account_id: to_u64(aid)?,
                debit: to_u64(deb)?,
                credit: to_u64(cred)?,
                label,
            });
        }
        Ok(JournalMove {
            id: move_id,
            company_id: to_u64(company_id)?,
            period_id: to_u64(period_id)?,
            state,
            reference,
            lines,
        })
    }

    pub fn list_journal_moves(&self, company_id: CompanyId) -> Result<Vec<JournalMove>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM journal_moves WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_journal_move(id)).collect()
    }

    pub fn trial_balance(&self, company_id: CompanyId) -> Result<Vec<TrialBalanceRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT l.account_id, COALESCE(a.name_en, 'Account ' || l.account_id),
                    SUM(l.debit_minor), SUM(l.credit_minor)
             FROM journal_lines l
             JOIN journal_moves m ON m.id = l.move_id
             LEFT JOIN accounts a ON a.company_id = l.company_id AND a.code = l.account_id
             WHERE m.company_id = ?1 AND m.state = 'posted'
             GROUP BY l.account_id
             ORDER BY l.account_id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (aid, name, deb, cred) = r?;
            let code = to_u64(aid)?;
            out.push(TrialBalanceRow {
                account_id: code,
                code,
                name,
                debit_minor: to_u64(deb)?,
                credit_minor: to_u64(cred)?,
            });
        }
        Ok(out)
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

    pub fn active_audit_keypair(&self) -> Result<AuditKeypair, StoreError> {
        let (public_key_hex, secret_key_hex): (String, String) = self.conn.query_row(
            "SELECT public_key_hex, secret_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(AuditKeypair {
            public_key_hex,
            secret_key_hex,
        })
    }

    /// Take an online consistent `SQLite` snapshot to `dest_path` (`VACUUM INTO`, ONCE-safe).
    pub fn snapshot_consistent(&self, dest_path: &Path) -> Result<(), StoreError> {
        if dest_path.exists() {
            std::fs::remove_file(dest_path)
                .map_err(|e| StoreError::Integrity(format!("remove old snapshot: {e}")))?;
        }
        let escaped = dest_path.to_string_lossy().replace('\'', "''");
        self.conn.execute(&format!("VACUUM INTO '{escaped}'"), [])?;
        Ok(())
    }

    /// Full self-proving runtime check (`statera verify`):
    /// 1. Every posted journal move is balanced (`sum(debits) == sum(credits)`).
    /// 2. Global ledger trial balance is conserved.
    /// 3. Every `ML-DSA-65` signature and `SHA3-256` link in `audit_chain` verifies.
    /// 4. Live `rustls` + `aws-lc-rs` exposes `X25519MLKEM768` and passes `IWinter` PQC policy.
    pub fn verify_all(&self) -> Result<VerificationReport, StoreError> {
        let mut issues = Vec::new();
        let company_count = to_u64(self.conn.query_row("SELECT COUNT(*) FROM companies", [], |r| r.get::<_, i64>(0))?)?;

        let mut mv_stmt = self.conn.prepare("SELECT id FROM journal_moves WHERE state = 'posted' ORDER BY id ASC")?;
        let move_ids: Vec<u64> = mv_stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;

        let mut total_deb: u128 = 0;
        let mut total_cred: u128 = 0;
        for id in &move_ids {
            let mv = self.get_journal_move(*id)?;
            if !is_balanced(&mv.lines)? {
                issues.push(format!("posted move #{id} violates double-entry balance"));
            }
            total_deb += total_debit(&mv.lines)?;
            total_cred += total_credit(&mv.lines)?;
        }
        if total_deb != total_cred {
            issues.push(format!(
                "global trial balance mismatch: debit={total_deb} credit={total_cred}"
            ));
        }

        let pk_opt: Option<String> = self
            .conn
            .query_row(
                "SELECT public_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let mut a_stmt = self.conn.prepare(
            "SELECT seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, signature_hex
             FROM audit_chain ORDER BY seq ASC",
        )?;
        let entries: Vec<SignedAuditEntry> = a_stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(|(seq, prev_hash_hex, payload_hash_hex, entry_hash_hex, signature_hex)| {
                Ok(SignedAuditEntry {
                    seq: to_u64(seq)?,
                    prev_hash_hex,
                    payload_hash_hex,
                    entry_hash_hex,
                    sig_alg: SigAlg::MlDsa65,
                    signature_hex,
                })
            })
            .collect::<Result<Vec<_>, StoreError>>()?;

        let audit_count = u64::try_from(entries.len()).map_err(|_| StoreError::IntConv)?;
        if let Some(pk) = pk_opt {
            if let Err(e) = verify_audit_chain(&pk, &entries) {
                issues.push(format!("ML-DSA-65 audit chain verification failed: {e}"));
            }
        } else if !entries.is_empty() {
            issues.push("audit entries exist without ML-DSA-65 public key".to_owned());
        }

        let stock_quants_checked = to_u64(
            self.conn
                .query_row("SELECT COUNT(*) FROM stock_quants", [], |r| r.get::<_, i64>(0))?,
        )?;
        let pqc_profile = evaluate_live_pqc_profile(true);
        let pqc_admitted = admit_crypto_profile(pqc_profile);
        if !pqc_admitted {
            issues.push("live PQC profile rejected by IWinter policy".to_owned());
        }

        let ok = issues.is_empty();
        Ok(VerificationReport {
            ok,
            company_count,
            posted_moves_checked: u64::try_from(move_ids.len()).map_err(|_| StoreError::IntConv)?,
            total_debit_minor: total_deb,
            total_credit_minor: total_cred,
            audit_entries_verified: audit_count,
            stock_quants_checked,
            pqc_profile,
            pqc_admitted,
            issues,
        })
    }

    pub fn company_name(&self, company_id: CompanyId) -> Result<String, StoreError> {
        let name: Option<String> = self
            .conn
            .query_row(
                "SELECT name FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| r.get(0),
            )
            .optional()?;
        Ok(name.unwrap_or_else(|| "Statera Company".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::idempotency::InvoiceLine;

    #[test]
    fn full_german_invoice_idempotency_reversal_stock_and_pqc_verify() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Statera Berlin GmbH", "DE", "hospitality", "DE123456789")
            .expect("init");

        let spec = DeInvoiceSpec {
            invoice_number: "RE-2026-0001".to_owned(),
            issue_date: "2026-12-06".to_owned(),
            seller_name: "Statera Berlin GmbH".to_owned(),
            seller_vat_id: "DE123456789".to_owned(),
            buyer_name: "Neumanns GmbH".to_owned(),
            buyer_vat_id: "DE987654321".to_owned(),
            buyer_reference: "LEITWEG-01".to_owned(),
            lines: vec![
                InvoiceLine {
                    description: "Event Hall 19%".to_owned(),
                    net_minor: 100_000,
                    rate_bps: 1900,
                },
                InvoiceLine {
                    description: "Food 7%".to_owned(),
                    net_minor: 50_000,
                    rate_bps: 700,
                },
            ],
        };
        let (r1, xml) = db
            .post_de_invoice("inv:DE123456789:RE-2026-0001", 1, 202_612, &spec)
            .expect("post invoice");
        assert_eq!(r1.outcome, ApplyOutcome::Committed);
        assert!(xml.contains("1725.00"));

        // Replay exact same idempotency key -> DuplicateNoop (Fable invariant!)
        let (r2, _) = db
            .post_de_invoice("inv:DE123456789:RE-2026-0001", 1, 202_612, &spec)
            .expect("replay");
        assert_eq!(r2.outcome, ApplyOutcome::DuplicateNoop);
        assert_eq!(r2.move_id, r1.move_id);

        // Reversal preserves balance
        let rev = db
            .reverse_journal_move("rev:RE-2026-0001", r1.move_id.expect("id"))
            .expect("reverse");
        assert_eq!(rev.outcome, ApplyOutcome::Committed);

        // Stock conservation + idempotency
        db.seed_stock_quant(1, 42, 1, 100).expect("seed");
        let sm1 = db
            .execute_stock_move("stock:mv-1", 1, 42, 1, 2, 35)
            .expect("move");
        assert_eq!(sm1.outcome, ApplyOutcome::Committed);
        let sm2 = db
            .execute_stock_move("stock:mv-1", 1, 42, 1, 2, 35)
            .expect("replay stock");
        assert_eq!(sm2.outcome, ApplyOutcome::DuplicateNoop);

        // Full ML-DSA-65 + trial-balance + PQC verification
        let report = db.verify_all().expect("verify");
        assert!(report.ok, "issues: {:?}", report.issues);
        assert_eq!(report.posted_moves_checked, 2);
        assert_eq!(report.total_debit_minor, report.total_credit_minor);
        assert!(report.audit_entries_verified >= 4);
    }
}

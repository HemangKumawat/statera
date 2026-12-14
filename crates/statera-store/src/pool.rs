//! Persistent `SQLite` WAL connection pool (`1` serialized writer + `N` concurrent read-only readers).
//!
//! Opened ONCE at server startup so HTTP handlers execute zero per-request `Connection::open()`
//! and zero per-request DDL (`D16`).
//! - `read()` sweeps idle readers via `try_lock()` first (eliminates head-of-line blocking).
//! - Recovers cleanly from poisoned mutexes so one panicked handler can never disable the pool.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use crate::db::{StateraDb, StoreError};

/// Bounded persistent WAL pool safe to share across Axum handlers (`Clone` via `Arc`).
#[derive(Clone, Debug)]
pub struct DbPool {
    db_path: Arc<PathBuf>,
    writer: Arc<Mutex<StateraDb>>,
    readers: Arc<Vec<Mutex<StateraDb>>>,
    rr_cursor: Arc<std::sync::atomic::AtomicUsize>,
}

impl DbPool {
    /// Open one WAL writer (running canonical migrations once) plus `reader_count` read-only readers.
    pub fn open(path: &Path, reader_count: usize) -> Result<Self, StoreError> {
        let writer_db = StateraDb::open(path)?;
        let count = reader_count.clamp(1, 16);
        let mut readers = Vec::with_capacity(count);
        for _ in 0..count {
            readers.push(Mutex::new(StateraDb::open_readonly(path)?));
        }
        Ok(Self {
            db_path: Arc::new(path.to_path_buf()),
            writer: Arc::new(Mutex::new(writer_db)),
            readers: Arc::new(readers),
            rr_cursor: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        })
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Execute a read-only query on any idle persistent WAL reader (falls back to blocking on start).
    pub fn read<T, F>(&self, f: F) -> Result<T, StoreError>
    where
        F: FnOnce(&StateraDb) -> Result<T, StoreError>,
    {
        let n = self.readers.len();
        let start = self
            .rr_cursor
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        for offset in 0..n {
            let idx = start.wrapping_add(offset) % n;
            match self.readers[idx].try_lock() {
                Ok(guard) => return f(&guard),
                Err(TryLockError::Poisoned(p)) => return f(&p.into_inner()),
                Err(TryLockError::WouldBlock) => {}
            }
        }
        let guard = self.readers[start % n]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        f(&guard)
    }

    /// Execute a read-write transaction on the single serialized WAL writer connection.
    pub fn write<T, F>(&self, f: F) -> Result<T, StoreError>
    where
        F: FnOnce(&mut StateraDb) -> Result<T, StoreError>,
    {
        let mut guard = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Clean up any dangling transaction left by a panicked closure before starting new work.
        let _ = guard.conn_ref().execute_batch("ROLLBACK");
        let res = f(&mut guard);
        guard.flush_committed_anchors();
        res
    }

    /// Non-blocking liveness probe for `GET /up` to verify writer mutex is not wedged.
    pub fn writer_try_ok(&self) -> bool {
        matches!(
            self.writer.try_lock(),
            Ok(_) | Err(TryLockError::WouldBlock)
        )
    }
}

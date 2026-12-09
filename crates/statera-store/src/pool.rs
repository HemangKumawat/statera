//! Persistent `SQLite` WAL connection pool (`1` serialized writer + `N` concurrent read-only readers).
//!
//! Opened ONCE at server startup so HTTP handlers execute zero per-request `Connection::open()`
//! and zero per-request DDL (`D16`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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

    /// Execute a read-only query on a persistent WAL reader connection (no writer lock needed).
    pub fn read<T, F>(&self, f: F) -> Result<T, StoreError>
    where
        F: FnOnce(&StateraDb) -> Result<T, StoreError>,
    {
        let idx = self
            .rr_cursor
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            % self.readers.len();
        let guard = self.readers[idx]
            .lock()
            .map_err(|_| StoreError::Integrity("WAL reader mutex poisoned".to_owned()))?;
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
            .map_err(|_| StoreError::Integrity("WAL writer mutex poisoned".to_owned()))?;
        f(&mut guard)
    }
}

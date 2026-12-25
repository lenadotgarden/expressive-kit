//! [`Tx`]: one SQLite transaction on the writer connection, for everything that must commit together.
//!
//! `Store::write(|tx| ...)` is how an app allocates a number from its own series table and appends the sealed op
//! that carries it atomically, updates its projections, stores a blob, writes the idempotency record and queues
//! the side effects: all or nothing. The closure runs while the writer lock is held; keep it short and do no IO
//! other than SQL in it.

use crate::confirm::{self, Confirmation, NewConfirmation};
use crate::error::{Error, Result};
use crate::outbox;
use crate::store::{AppendResult, IdempotencyEntry, insert_ops};
use kit_oplog::{Op, OpPayload};
use kit_registry::SideEffect;
use rusqlite::{Connection, OptionalExtension, params};

/// A transaction. Dereferences to [`rusqlite::Connection`] so apps can run their own SQL
/// (`tx.execute(..)`, `tx.query_row(..)`).
pub struct Tx<'c> {
    pub(crate) inner: rusqlite::Transaction<'c>,
}

impl std::ops::Deref for Tx<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.inner
    }
}

/// An identifier that is safe to splice into SQL (letters, digits, underscore; not starting with a digit).
fn ident(s: &str) -> Result<&str> {
    let ok = !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(s)
    } else {
        Err(Error::Invalid(format!(
            "`{s}` is not a plain SQL identifier"
        )))
    }
}

impl Tx<'_> {
    /// Append ops (plain `INSERT` after an existence check, see [`crate::Store::append`]).
    pub fn append_ops<P: OpPayload>(&mut self, ops: &[Op<P>]) -> Result<AppendResult> {
        insert_ops(&self.inner, ops)
    }

    /// Store an idempotency record (replaces an older one for the same token and key).
    pub fn idempotency_put(&self, e: &IdempotencyEntry) -> Result<()> {
        self.inner.execute(
            "INSERT OR REPLACE INTO idempotency (token_id, key, request_hash, response, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![e.token_id, e.key, e.request_hash, e.response, e.now],
        )?;
        Ok(())
    }

    /// Queue a side effect (once per key). Returns whether a row was added.
    pub fn outbox_enqueue(&self, effect: &SideEffect, now: i64) -> Result<bool> {
        outbox::enqueue(&self.inner, effect, now)
    }

    /// Store a confirmation.
    pub fn confirmation_create(&self, n: &NewConfirmation) -> Result<Confirmation> {
        confirm::create(&self.inner, n)
    }

    /// Consume a confirmation (see [`crate::ConfirmationStore::consume`]).
    pub fn confirmation_consume(
        &self,
        id: &str,
        command: &str,
        input_hash: Option<&str>,
        now: i64,
    ) -> Result<Confirmation> {
        confirm::consume(&self.inner, id, command, input_hash, now)
    }

    /// Append a row to the append-only `access_log` (triggers forbid update and delete).
    pub fn access_log_append(
        &self,
        at: i64,
        token_id: Option<i64>,
        command: &str,
        entity: Option<&str>,
        outcome: &str,
    ) -> Result<()> {
        self.inner.execute(
            "INSERT INTO access_log (at, token_id, command, entity, outcome) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![at, token_id, command, entity, outcome],
        )?;
        Ok(())
    }

    /// Read a meta value inside the transaction.
    pub fn meta_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .inner
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Write a meta value inside the transaction.
    pub fn meta_set(&self, key: &str, value: &str) -> Result<()> {
        self.inner.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Make `table` immutable where `predicate` holds: a `BEFORE UPDATE` and a `BEFORE DELETE` trigger abort with
    /// `message`. `predicate` is SQL over `OLD` (for example `OLD.sealed = 1`, or `1` for always); it is spliced into
    /// the trigger, so it must come from code, never from input. Idempotent (`IF NOT EXISTS`).
    pub fn create_abort_triggers(&self, table: &str, predicate: &str, message: &str) -> Result<()> {
        let t = ident(table)?;
        let msg = message.replace('\'', "''");
        for ev in ["UPDATE", "DELETE"] {
            self.inner.execute_batch(&format!(
                "CREATE TRIGGER IF NOT EXISTS {t}_abort_{ev_l} BEFORE {ev} ON {t} \
                 FOR EACH ROW WHEN ({predicate}) BEGIN SELECT RAISE(ABORT, '{msg}'); END;",
                ev_l = ev.to_ascii_lowercase()
            ))?;
        }
        Ok(())
    }

    /// Make `table` append only (no update, no delete, ever).
    pub fn create_append_only(&self, table: &str) -> Result<()> {
        self.create_abort_triggers(table, "1", &format!("{table} is append only"))
    }
}

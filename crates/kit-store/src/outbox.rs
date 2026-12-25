//! The outbox: requests for the outside world, queued in the same transaction as the facts that caused
//! them and executed afterwards with retry and backoff.
//!
//! The store only keeps the queue; the executor and the backoff policy live in `kit-server`. One row per
//! idempotency key: enqueueing the same effect twice (a retried command) queues it once.

use crate::error::Result;
use kit_registry::SideEffect;
use rusqlite::{Connection, params};
use serde_json::Value;

/// A queued effect.
#[derive(Debug, Clone, PartialEq)]
pub struct OutboxItem {
    /// Row id.
    pub id: i64,
    /// The request.
    pub effect: SideEffect,
    /// Failed attempts so far.
    pub attempts: i64,
    /// Not before this instant (ms).
    pub next_at: i64,
    /// Queued at (ms).
    pub created_at: i64,
    /// Last failure message.
    pub last_error: Option<String>,
}

/// Counts per state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutboxStats {
    /// Waiting (new or scheduled for retry).
    pub pending: i64,
    /// Executed.
    pub done: i64,
    /// Gave up (needs a person).
    pub dead: i64,
}

pub(crate) fn enqueue(c: &Connection, e: &SideEffect, now: i64) -> Result<bool> {
    let n = c.execute(
        "INSERT INTO outbox (kind, key, payload, next_at, created_at) VALUES (?1, ?2, ?3, ?4, ?4) \
         ON CONFLICT(key) DO NOTHING",
        params![e.kind, e.key, e.payload.to_string(), now],
    )?;
    Ok(n == 1)
}

pub(crate) fn due(c: &Connection, now: i64, limit: usize) -> Result<Vec<OutboxItem>> {
    let mut st = c.prepare_cached(
        "SELECT id, kind, key, payload, attempts, next_at, created_at, last_error FROM outbox \
         WHERE state = 'pending' AND next_at <= ?1 ORDER BY next_at, id LIMIT ?2",
    )?;
    let rows = st.query_map(
        params![now, i64::try_from(limit).unwrap_or(i64::MAX)],
        |r| {
            let payload: String = r.get(3)?;
            Ok(OutboxItem {
                id: r.get(0)?,
                effect: SideEffect {
                    kind: r.get(1)?,
                    key: r.get(2)?,
                    payload: serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null),
                },
                attempts: r.get(4)?,
                next_at: r.get(5)?,
                created_at: r.get(6)?,
                last_error: r.get(7)?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub(crate) fn done(c: &Connection, id: i64, now: i64) -> Result<()> {
    c.execute(
        "UPDATE outbox SET state = 'done', done_at = ?2, last_error = NULL WHERE id = ?1",
        params![id, now],
    )?;
    Ok(())
}

pub(crate) fn retry(c: &Connection, id: i64, next_at: i64, error: &str) -> Result<()> {
    c.execute(
        "UPDATE outbox SET attempts = attempts + 1, next_at = ?2, last_error = ?3 WHERE id = ?1",
        params![id, next_at, error],
    )?;
    Ok(())
}

pub(crate) fn dead(c: &Connection, id: i64, error: &str) -> Result<()> {
    c.execute(
        "UPDATE outbox SET state = 'dead', attempts = attempts + 1, last_error = ?2 WHERE id = ?1",
        params![id, error],
    )?;
    Ok(())
}

pub(crate) fn requeue(c: &Connection, id: i64, now: i64) -> Result<bool> {
    Ok(c.execute(
        "UPDATE outbox SET state = 'pending', next_at = ?2, attempts = 0 WHERE id = ?1 AND state = 'dead'",
        params![id, now],
    )? == 1)
}

pub(crate) fn stats(c: &Connection) -> Result<OutboxStats> {
    let mut s = OutboxStats::default();
    let mut st = c.prepare_cached("SELECT state, COUNT(*) FROM outbox GROUP BY state")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    for r in rows {
        let (state, n) = r?;
        match state.as_str() {
            "pending" => s.pending = n,
            "done" => s.done = n,
            _ => s.dead = n,
        }
    }
    Ok(s)
}

pub(crate) fn purge_done(c: &Connection, before: i64) -> Result<usize> {
    Ok(c.execute(
        "DELETE FROM outbox WHERE state = 'done' AND done_at < ?1",
        [before],
    )?)
}

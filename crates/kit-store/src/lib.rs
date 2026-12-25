//! # kit-store
//!
//! SQLite persistence for the app (rusqlite, WAL, STRICT tables, migrations).
//!
//! * `ops`: the append-only op log; `seq` is the server-assigned monotonic cursor.
//! * `tokens`: bearer tokens (SHA-256 only), scopes, usage and revocation.
//! * `idempotency`: stored responses of retried mutating calls, with a TTL.
//! * `push_subscriptions` / `push_sent`: Web Push devices and per-day delivery marks.
//! * `meta`: small key/value facts (server device id, ...).
//! * `snapshots`: opaque app snapshots by cursor (fast restart, compaction).
//! * sealed ops keep their hash-chain link in `seal_*` columns; [`Store::verify_chain`] re-verifies it.
//!
//! One writer connection sits behind a mutex; a few read-only connections serve
//! queries. All calls are blocking: async callers use `spawn_blocking`.

mod error;
mod migrations;
mod store;
pub mod tokens;

pub use error::{Error, Result};
pub use store::{
    AppendResult, BackupReport, IDEMPOTENCY_TTL_MS, IdempotencyEntry, IdempotencyRecord,
    PushSubscription, Store, StoredOp, TokenRecord, entity_of, verify_backup_file,
};

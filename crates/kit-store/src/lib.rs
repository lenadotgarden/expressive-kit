//! # kit-store
//!
//! SQLite persistence for the app (rusqlite, WAL, STRICT tables, migrations).
//!
//! * `ops`: the append-only op log; `seq` is the server-assigned monotonic cursor.
//! * `tokens`: bearer tokens (SHA-256 only), scopes, usage and revocation.
//! * `idempotency`: stored responses of retried mutating calls, with a TTL.
//! * `push_subscriptions` / `push_sent`: Web Push devices and per-day delivery marks.
//! * `meta`: small key/value facts (server device id, ...).
//! * `snapshots`: opaque app snapshots by cursor with metadata (fast restart, compaction).
//! * `confirmations`: stored previews of two phase actions (single use, ten minutes, bound to the input hash).
//! * `outbox`: side effects queued in the transaction that caused them, retried with backoff.
//! * `access_log`: append only audit trail (triggers forbid update and delete).
//! * [`Store::write`] and [`Tx`]: one transaction for ops plus the app's own tables; [`StoreExt`]: the app's migrations.
//! * sealed ops keep their hash-chain link in `seal_*` columns; [`Store::verify_chain`] re-verifies it.
//!
//! One writer connection sits behind a mutex; a few read-only connections serve
//! queries. All calls are blocking: async callers use `spawn_blocking`.

pub mod confirm;
mod error;
pub mod ext;
pub mod key;
mod migrations;
pub mod outbox;
mod store;
pub mod tokens;
pub mod tx;

pub use confirm::{
    CONFIRMATION_TTL_MS, ConfirmError, Confirmation, ConfirmationStore, NewConfirmation,
};
pub use error::{Error, Result};
pub use ext::{NoExt, StoreExt, StoreOptions};
pub use key::KeySource;
pub use outbox::{OutboxItem, OutboxStats};
pub use store::{
    AppendResult, BackupReport, IDEMPOTENCY_TTL_MS, IdempotencyEntry, IdempotencyRecord, NewToken,
    PushSubscription, Snapshot, SnapshotMeta, Store, StoredOp, TokenRecord, entity_of,
    verify_backup_file,
};
pub use tx::Tx;

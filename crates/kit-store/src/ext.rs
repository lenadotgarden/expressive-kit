//! Extension of the schema by the app: [`StoreExt`] migrations that run after the kit's.
//!
//! The kit's own migrations are numbered by `PRAGMA user_version` (managed by `rusqlite_migration`). The app's are
//! a separate list tracked in the table `app_migrations(idx, sha256, applied_at)`, so the two histories never
//! collide and a kit upgrade cannot renumber an app's migrations. Rules, enforced here:
//!
//! * migrations run in order, each in its own transaction, after the kit's;
//! * a migration that was applied must never change: its SHA-256 is recorded and compared at every open;
//! * only append to the list.

use crate::error::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

/// What an app adds to the database.
pub trait StoreExt {
    /// SQL scripts, oldest first. Append only.
    const MIGRATIONS: &'static [&'static str];
}

/// The "no extension" extension.
pub struct NoExt;
impl StoreExt for NoExt {
    const MIGRATIONS: &'static [&'static str] = &[];
}

/// Options of [`crate::Store::open_with`].
#[derive(Debug, Clone, Default)]
pub struct StoreOptions {
    /// SQLCipher key: 64 hex characters (raw key) or a passphrase. Needs the `sqlcipher` cargo feature; without it
    /// a key is refused rather than silently ignored.
    pub key: Option<String>,
    /// The app's migrations (see [`StoreExt`]).
    pub app_migrations: &'static [&'static str],
}

fn digest(sql: &str) -> String {
    Sha256::digest(sql.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Run the app's pending migrations.
pub(crate) fn run(c: &mut Connection, migrations: &[&str]) -> Result<()> {
    if migrations.is_empty() {
        return Ok(());
    }
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS app_migrations (
            idx        INTEGER PRIMARY KEY,
            sha256     TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        ) STRICT;",
    )?;
    let applied: i64 = c.query_row("SELECT COUNT(*) FROM app_migrations", [], |r| r.get(0))?;
    for (i, sql) in migrations.iter().enumerate() {
        let idx = i64::try_from(i).unwrap_or(i64::MAX);
        let hash = digest(sql);
        if idx < applied {
            let stored: Option<String> = c
                .query_row(
                    "SELECT sha256 FROM app_migrations WHERE idx = ?1",
                    [idx],
                    |r| r.get(0),
                )
                .optional()?;
            if stored.as_deref() != Some(hash.as_str()) {
                return Err(Error::Invalid(format!(
                    "app migration {i} was changed after it was applied; never edit a shipped migration, append a new one"
                )));
            }
            continue;
        }
        let tx = c.transaction()?;
        tx.execute_batch(sql)
            .map_err(|e| Error::Invalid(format!("app migration {i} failed: {e}")))?;
        tx.execute(
            "INSERT INTO app_migrations (idx, sha256, applied_at) VALUES (?1, ?2, CAST(strftime('%s','now') AS INTEGER) * 1000)",
            params![idx, hash],
        )?;
        tx.commit()?;
    }
    if applied > i64::try_from(migrations.len()).unwrap_or(i64::MAX) {
        return Err(Error::Invalid(
            "the database has more app migrations than this build knows: refusing to open a database from a newer version"
                .into(),
        ));
    }
    Ok(())
}

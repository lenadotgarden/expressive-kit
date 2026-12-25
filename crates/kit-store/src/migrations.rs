//! Schema migrations (`PRAGMA user_version` is managed by `rusqlite_migration`).

use rusqlite_migration::{M, Migrations};

/// All migrations, oldest first. Never edit a shipped migration: append.
pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(
            "
        CREATE TABLE ops (
            seq           INTEGER PRIMARY KEY AUTOINCREMENT,
            id            TEXT NOT NULL UNIQUE,
            device        TEXT NOT NULL,
            hlc           TEXT NOT NULL,
            kind          TEXT NOT NULL,
            entity_id     TEXT,
            payload       TEXT NOT NULL,
            occurred_at   INTEGER NOT NULL,
            recorded_at   INTEGER NOT NULL,
            tz_offset_min INTEGER NOT NULL,
            local_date    TEXT NOT NULL,
            v             INTEGER NOT NULL
        ) STRICT;
        CREATE INDEX ops_hlc ON ops(hlc);
        CREATE INDEX ops_entity ON ops(entity_id) WHERE entity_id IS NOT NULL;
        CREATE INDEX ops_kind ON ops(kind);

        CREATE TABLE tokens (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            name         TEXT NOT NULL,
            scope        TEXT NOT NULL CHECK (scope IN ('read', 'write', 'admin')),
            sha256       TEXT NOT NULL UNIQUE,
            created_at   INTEGER NOT NULL,
            last_used_at INTEGER,
            revoked_at   INTEGER
        ) STRICT;

        CREATE TABLE meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        ) STRICT;

        CREATE TABLE idempotency (
            token_id     INTEGER NOT NULL,
            key          TEXT NOT NULL,
            request_hash TEXT NOT NULL,
            response     TEXT NOT NULL,
            created_at   INTEGER NOT NULL,
            PRIMARY KEY (token_id, key)
        ) STRICT, WITHOUT ROWID;
        CREATE INDEX idempotency_created ON idempotency(created_at);
        ",
        ),
        M::up(
            "
        CREATE TABLE pairing_codes (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            sha256     TEXT NOT NULL UNIQUE,
            created_by INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            expires_at INTEGER NOT NULL,
            used_at    INTEGER
        ) STRICT;
        CREATE INDEX pairing_expires ON pairing_codes(expires_at);
        ",
        ),
        M::up(
            "
        CREATE TABLE push_subscriptions (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            token_id   INTEGER NOT NULL,
            endpoint   TEXT NOT NULL UNIQUE,
            p256dh     TEXT NOT NULL,
            auth       TEXT NOT NULL,
            label      TEXT NOT NULL DEFAULT '',
            prefs      TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            last_ok_at INTEGER,
            fail_count INTEGER NOT NULL DEFAULT 0
        ) STRICT;
        CREATE TABLE push_sent (
            sub_id  INTEGER NOT NULL,
            key     TEXT NOT NULL,
            sent_at INTEGER NOT NULL,
            PRIMARY KEY (sub_id, key)
        ) STRICT, WITHOUT ROWID;
        ",
        ),
        // kit additions: sealed ops (hash chain columns) and snapshots. Lilac's databases stop at migration 3,
        // so a Lilac file is upgraded in place by these two.
        M::up(
            "
        ALTER TABLE ops ADD COLUMN seal_seq  INTEGER;
        ALTER TABLE ops ADD COLUMN seal_prev TEXT;
        ALTER TABLE ops ADD COLUMN seal_hash TEXT;
        CREATE UNIQUE INDEX ops_seal_seq ON ops(seal_seq) WHERE seal_seq IS NOT NULL;
        ",
        ),
        M::up(
            "
        CREATE TABLE snapshots (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            up_to_seq  INTEGER NOT NULL,
            format     INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            data       BLOB NOT NULL
        ) STRICT;
        CREATE INDEX snapshots_seq ON snapshots(up_to_seq);
        ",
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        migrations().validate().expect("valid migrations");
    }
}

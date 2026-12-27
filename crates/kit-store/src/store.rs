//! The [`Store`]: one writer connection, a few readers.

use crate::confirm::{self, Confirmation, ConfirmationStore, NewConfirmation};
use crate::error::{Error, Result};
use crate::ext::{self, StoreExt, StoreOptions};
use crate::migrations::migrations;
use crate::outbox::{self, OutboxItem, OutboxStats};
use crate::tx::Tx;
use kit_hlc::Id;
use kit_oplog::OpWire;
use kit_oplog::{Op, OpPayload};
use kit_registry::{CallerKind, Scope, SideEffect};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How long a stored idempotent response stays valid (24 h).
pub const IDEMPOTENCY_TTL_MS: i64 = 24 * 60 * 60 * 1000;
const READERS: usize = 4;

/// An op together with its server sequence number.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredOp<P> {
    /// Server-assigned monotonic sequence (the sync cursor).
    pub seq: i64,
    /// The op.
    pub op: Op<P>,
}

/// Outcome of [`Store::append`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppendResult {
    /// Ops that were new, in input order.
    pub accepted: Vec<Id>,
    /// Ops whose id was already stored (ignored).
    pub duplicates: Vec<Id>,
    /// Highest `seq` after the append.
    pub cursor: i64,
}

/// A bearer token row (never contains the secret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenRecord {
    /// Row id (used by `token revoke`).
    pub id: i64,
    /// Human label.
    pub name: String,
    /// Granted scope.
    pub scope: Scope,
    /// Creation time (ms since the epoch).
    pub created_at: i64,
    /// Last successful use (ms), if any.
    pub last_used_at: Option<i64>,
    /// Revocation time (ms), if revoked.
    pub revoked_at: Option<i64>,
    /// Human, agent or integration.
    pub kind: CallerKind,
    /// May run commit tier commands.
    pub can_commit: bool,
    /// Entities the token is limited to (empty = all).
    pub entities: Vec<String>,
    /// Integration capabilities.
    pub capabilities: Vec<String>,
    /// Expiry (ms); the token stops working at this instant.
    pub expires_at: Option<i64>,
    /// Client addresses allowed (exact IPs or CIDR blocks); empty = any.
    pub ip_allowlist: Vec<String>,
}

/// What to store for a new token (`Store::create_token_with`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewToken {
    /// Human label.
    pub name: String,
    /// Scope.
    pub scope: Scope,
    /// SHA-256 of the secret (hex).
    pub sha256: String,
    /// Creation time (ms).
    pub now: i64,
    /// Principal kind.
    pub kind: CallerKind,
    /// May commit.
    pub can_commit: bool,
    /// Entity limit.
    pub entities: Vec<String>,
    /// Capabilities.
    pub capabilities: Vec<String>,
    /// Expiry (ms).
    pub expires_at: Option<i64>,
    /// Address allow-list.
    pub ip_allowlist: Vec<String>,
}

impl NewToken {
    /// A human token that may commit, unrestricted: what `create_token` always made.
    pub fn human(name: &str, scope: Scope, sha256: &str, now: i64) -> Self {
        NewToken {
            name: name.to_owned(),
            scope,
            sha256: sha256.to_owned(),
            now,
            kind: CallerKind::Human,
            can_commit: true,
            entities: Vec::new(),
            capabilities: Vec::new(),
            expires_at: None,
            ip_allowlist: Vec::new(),
        }
    }
}

/// A Web Push subscription of one device (the secrets are the `p256dh` key and the `auth` secret).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushSubscription {
    /// Row id.
    pub id: i64,
    /// Token that registered it (its owner).
    pub token_id: i64,
    /// Push service URL.
    pub endpoint: String,
    /// Receiver public key (base64url, uncompressed P-256 point).
    pub p256dh: String,
    /// Receiver auth secret (base64url, 16 bytes).
    pub auth: String,
    /// Human label of the device.
    pub label: String,
    /// Preferences as JSON (times, quiet hours, language).
    pub prefs: String,
    /// Creation time (ms).
    pub created_at: i64,
    /// Last accepted delivery (ms).
    pub last_ok_at: Option<i64>,
    /// Consecutive failed deliveries.
    pub fail_count: i64,
}

/// A stored response of a mutating call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotencyRecord {
    /// Hash of the request that first used the key.
    pub request_hash: String,
    /// The response body to replay.
    pub response: String,
    /// When it was stored (ms).
    pub created_at: i64,
}

/// What to remember about an appended batch so a retry can replay it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotencyEntry {
    /// Owning token.
    pub token_id: i64,
    /// Client-chosen key.
    pub key: String,
    /// Hash of the request.
    pub request_hash: String,
    /// Response body to replay.
    pub response: String,
    /// Now (ms).
    pub now: i64,
}

/// Outcome of [`Store::backup_verified`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupReport {
    /// The backup file.
    pub path: PathBuf,
    /// Its size in bytes.
    pub bytes: u64,
    /// Ops in the copy.
    pub ops: i64,
    /// Sealed ops in the copy.
    pub sealed: i64,
}

/// Metadata stored with a snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotMeta {
    /// App format number (a snapshot of another format is ignored by the app).
    pub format: u32,
    /// Creation time (ms).
    pub created_at: i64,
    /// Free form app data (for example the chain head the snapshot was taken at).
    pub extra: serde_json::Value,
}

/// A stored snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// The last op `seq` folded into it.
    pub seq: i64,
    /// Opaque bytes.
    pub bytes: Vec<u8>,
    /// Its metadata.
    pub meta: SnapshotMeta,
}

/// Open `path` read-only and run `PRAGMA integrity_check`; returns `(ops, sealed ops)`.
/// Works on any backup produced by [`Store::backup_to`] (not for SQLCipher files, which need the key).
pub fn verify_backup_file(path: impl AsRef<Path>) -> Result<(i64, i64)> {
    let c = Connection::open_with_flags(
        path.as_ref(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.pragma_update(None, "trusted_schema", "OFF")?;
    let check: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(Error::Integrity(check));
    }
    let ops = c.query_row("SELECT COUNT(*) FROM ops", [], |r| r.get(0))?;
    let sealed = c.query_row(
        "SELECT COUNT(*) FROM ops WHERE seal_seq IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    Ok((ops, sealed))
}

/// SQLite-backed op log, tokens and idempotency keys.
pub struct Store {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("path", &self.path)
            .field("readers", &self.readers.len())
            .finish_non_exhaustive()
    }
}

/// Restrict a path to its owner (0600 for files, 0700 for directories). No-op off Unix.
#[cfg(unix)]
pub(crate) fn restrict(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
pub(crate) fn restrict(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Ok(())
}

/// Create `dir` (and parents); directories this call creates are private (0700).
pub(crate) fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    if dir.exists() {
        return Ok(());
    }
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        create_private_dir(parent)?;
    }
    std::fs::create_dir(dir)?;
    restrict(dir, 0o700)
}

/// Apply the SQLCipher key (must be the first statement on a connection). No-op without a key.
#[cfg(feature = "sqlcipher")]
fn apply_key(c: &Connection, key: Option<&str>) -> rusqlite::Result<()> {
    if let Some(k) = key {
        c.pragma_update(None, "key", crate::key::pragma_value(k))?;
    }
    Ok(())
}

#[cfg(not(feature = "sqlcipher"))]
#[allow(clippy::unnecessary_wraps)]
fn apply_key(_c: &Connection, _key: Option<&str>) -> rusqlite::Result<()> {
    Ok(())
}

fn configure(c: &Connection) -> rusqlite::Result<()> {
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    // A restored or foreign database file must not be able to run SQL functions from its own
    // schema (views, triggers, generated columns) with our privileges.
    c.pragma_update(None, "trusted_schema", "OFF")?;
    c.pragma_update(None, "foreign_keys", "ON")?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

/// Entity an op is about (best effort, used for the `entity_id` index only): the payload's `id`, else
/// the first string field whose name ends in `_id`, else `target`, `key` or `feature`. Lilac listed its own
/// field names here; the generic rule finds the same entities for Lilac's payloads (`habit_id`, `event_id`,
/// `counter_id`, `pause_id`, `log_id`, `achievement_id`) and is purely an index hint.
pub fn entity_of(payload: &serde_json::Value) -> Option<String> {
    let o = payload.as_object()?;
    if let Some(v) = o.get("id").and_then(|v| v.as_str()) {
        return Some(v.to_owned());
    }
    let mut ids: Vec<(&String, &str)> = o
        .iter()
        .filter(|(k, _)| k.ends_with("_id"))
        .filter_map(|(k, v)| v.as_str().map(|s| (k, s)))
        .collect();
    ids.sort_by(|a, b| a.0.cmp(b.0));
    if let Some((_, v)) = ids.first() {
        return Some((*v).to_owned());
    }
    ["target", "key", "feature"]
        .iter()
        .find_map(|k| o.get(*k).and_then(|v| v.as_str()))
        .map(str::to_owned)
}

fn scope_str(s: Scope) -> &'static str {
    s.as_str()
}

fn parse_scope(s: &str) -> Result<Scope> {
    match s {
        "read" => Ok(Scope::Read),
        "write" => Ok(Scope::Write),
        "admin" => Ok(Scope::Admin),
        other => Err(Error::Invalid(format!("unknown scope `{other}`"))),
    }
}

fn row_to_stored(r: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, String, RawOp)> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        RawOp {
            device: r.get(2)?,
            hlc: r.get(3)?,
            kind: r.get(4)?,
            payload: r.get(5)?,
            occurred_at: r.get(6)?,
            recorded_at: r.get(7)?,
            tz_offset_min: r.get(8)?,
            local_date: r.get(9)?,
            v: r.get(10)?,
            seal_seq: r.get(11)?,
            seal_prev: r.get(12)?,
            seal_hash: r.get(13)?,
            seal_number: r.get(14)?,
            env_entity: r.get(15)?,
        },
    ))
}

struct RawOp {
    device: String,
    hlc: String,
    kind: String,
    payload: String,
    occurred_at: i64,
    recorded_at: i64,
    tz_offset_min: i64,
    local_date: String,
    v: i64,
    seal_seq: Option<i64>,
    seal_prev: Option<String>,
    seal_hash: Option<String>,
    seal_number: Option<String>,
    env_entity: Option<String>,
}

const OP_COLS: &str = "seq, id, device, hlc, kind, payload, occurred_at, recorded_at, \
                       tz_offset_min, local_date, v, seal_seq, seal_prev, seal_hash, seal_number, env_entity";

fn decode<P: OpPayload>(seq: i64, id: &str, raw: RawOp) -> Result<StoredOp<P>> {
    let bad = |reason: String| Error::Corrupt {
        id: id.to_owned(),
        reason,
    };
    let wire = OpWire {
        id: id.parse().map_err(|e| bad(format!("id: {e}")))?,
        device: raw
            .device
            .parse()
            .map_err(|e| bad(format!("device: {e}")))?,
        hlc: raw.hlc.parse().map_err(|e| bad(format!("hlc: {e}")))?,
        recorded_at: raw.recorded_at,
        occurred_at: raw.occurred_at,
        tz_offset_min: i16::try_from(raw.tz_offset_min).map_err(|e| bad(e.to_string()))?,
        local_date: raw
            .local_date
            .parse()
            .map_err(|e| bad(format!("local_date: {e}")))?,
        kind: raw.kind,
        payload: serde_json::from_str(&raw.payload).map_err(|e| bad(format!("payload: {e}")))?,
        v: u16::try_from(raw.v).map_err(|e| bad(e.to_string()))?,
        seal: match (raw.seal_seq, raw.seal_prev, raw.seal_hash) {
            (Some(seq), Some(prev_hash), Some(hash)) => Some(kit_oplog::Seal {
                seq: u64::try_from(seq).map_err(|e| bad(e.to_string()))?,
                prev_hash,
                hash,
                number: raw.seal_number,
            }),
            (None, None, None) => None,
            _ => return Err(bad("incomplete seal columns".into())),
        },
        entity_id: raw
            .env_entity
            .map(|e| e.parse().map_err(|err| bad(format!("entity_id: {err}"))))
            .transpose()?,
    };
    let op = Op::from_wire(wire).map_err(|e| bad(e.to_string()))?;
    Ok(StoredOp { seq, op })
}

/// Insert ops on `c` (inside a transaction). Existence check first, then a plain `INSERT`.
pub(crate) fn insert_ops<P: OpPayload>(c: &Connection, ops: &[Op<P>]) -> Result<AppendResult> {
    let mut res = AppendResult::default();
    {
        let mut ins = c.prepare_cached(
            "INSERT INTO ops (id, device, hlc, kind, entity_id, payload, \
             occurred_at, recorded_at, tz_offset_min, local_date, v, \
             seal_seq, seal_prev, seal_hash, class, seal_number, env_entity) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        )?;
        let mut seen = c.prepare_cached("SELECT 1 FROM ops WHERE id = ?1")?;
        for op in ops {
            let w = op.to_wire();
            // Check first (an ignored INSERT would still burn an AUTOINCREMENT value). Plain INSERT, not OR IGNORE: a clash
            // on another unique index (a sealed chain position) must fail loudly, never look like a duplicate id.
            if seen.exists([w.id.to_string()])? {
                res.duplicates.push(op.id);
                continue;
            }
            let explicit = w.entity_id.map(|e| e.to_string());
            let n = ins.execute(params![
                w.id.to_string(),
                w.device.to_string(),
                w.hlc.to_string(),
                w.kind,
                explicit.clone().or_else(|| entity_of(&w.payload)),
                w.payload.to_string(),
                w.occurred_at,
                w.recorded_at,
                i64::from(w.tz_offset_min),
                w.local_date.to_string(),
                i64::from(w.v),
                w.seal
                    .as_ref()
                    .map(|s| i64::try_from(s.seq).unwrap_or(i64::MAX)),
                w.seal.as_ref().map(|s| s.prev_hash.as_str()),
                w.seal.as_ref().map(|s| s.hash.as_str()),
                if w.seal.is_some() { "sealed" } else { "draft" },
                w.seal.as_ref().and_then(|s| s.number.as_deref()),
                explicit,
            ])?;
            if n == 1 {
                res.accepted.push(op.id);
            } else {
                res.duplicates.push(op.id);
            }
        }
    }
    res.cursor = c.query_row("SELECT COALESCE(MAX(seq), 0) FROM ops", [], |r| r.get(0))?;
    Ok(res)
}

impl Store {
    /// Open (creating if needed) the database at `path`, run migrations and a
    /// quick integrity check.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_inner(path.as_ref(), None, &[])
    }

    /// [`Store::open`] with the app's own migrations ([`StoreExt`]): they run after the kit's, once, and a
    /// shipped one must never change.
    pub fn open_ext<E: StoreExt>(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_inner(path.as_ref(), None, E::MIGRATIONS)
    }

    /// [`Store::open`] with every option: key (SQLCipher builds) and app migrations.
    pub fn open_with(path: impl AsRef<Path>, options: &StoreOptions) -> Result<Self> {
        #[cfg(not(feature = "sqlcipher"))]
        if options.key.is_some() {
            return Err(Error::Invalid(
                "a database key was configured but this build has no SQLCipher (build kit-store with the `sqlcipher` feature)"
                    .into(),
            ));
        }
        Self::open_inner(
            path.as_ref(),
            options.key.as_deref(),
            options.app_migrations,
        )
    }

    /// Like [`Store::open`] for a SQLCipher database: `key` is applied (`PRAGMA key`) on every connection
    /// before anything else. Needs the `sqlcipher` cargo feature (not built on the dev host, see the crate docs).
    #[cfg(feature = "sqlcipher")]
    pub fn open_encrypted(path: impl AsRef<Path>, key: &str) -> Result<Self> {
        Self::open_inner(path.as_ref(), Some(key), &[])
    }

    /// Change the SQLCipher key of the open database (`PRAGMA rekey`). The readers keep working (they re-read
    /// the file header on the next transaction only after reopening: restart the process to be safe).
    #[cfg(feature = "sqlcipher")]
    pub fn rekey(&self, new_key: &str) -> Result<()> {
        self.with_writer(|c| {
            c.pragma_update(None, "rekey", crate::key::pragma_value(new_key))?;
            Ok(())
        })
    }

    #[cfg_attr(not(feature = "sqlcipher"), allow(unused_variables))]
    fn open_inner(path: &Path, key: Option<&str>, app_migrations: &[&str]) -> Result<Self> {
        let path = path.to_path_buf();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            create_private_dir(dir)?;
        }
        let mut writer = Connection::open(&path)?;
        apply_key(&writer, key)?;
        configure(&writer)?;
        let mode: String =
            writer.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::Invalid(format!("could not enable WAL (got {mode})")));
        }
        migrations().to_latest(&mut writer)?;
        ext::run(&mut writer, app_migrations)?;
        // The data is personal: owner only. SQLite gives -wal and -shm the mode of the main file.
        restrict(&path, 0o600)?;
        for suffix in ["-wal", "-shm"] {
            let mut side = path.clone().into_os_string();
            side.push(suffix);
            let _ = restrict(Path::new(&side), 0o600);
        }
        let check: String = writer.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(Error::Integrity(check));
        }
        let mut readers = Vec::with_capacity(READERS);
        for _ in 0..READERS {
            let c = Connection::open_with_flags(
                &path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            apply_key(&c, key)?;
            c.busy_timeout(std::time::Duration::from_secs(5))?;
            c.pragma_update(None, "trusted_schema", "OFF")?;
            readers.push(Mutex::new(c));
        }
        let store = Store {
            path,
            writer: Mutex::new(writer),
            readers,
            next_reader: AtomicUsize::new(0),
        };
        Ok(store)
    }

    /// Path of the database file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn with_writer<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut g = self
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut g)
    }

    pub(crate) fn with_reader<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let start = self.next_reader.fetch_add(1, Ordering::Relaxed);
        for i in 0..self.readers.len() {
            if let Ok(g) = self.readers[(start + i) % self.readers.len()].try_lock() {
                return f(&g);
            }
        }
        let g = self.readers[start % self.readers.len()]
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&g)
    }

    /// `PRAGMA user_version` (number of applied migrations).
    pub fn schema_version(&self) -> Result<i64> {
        self.with_reader(|c| Ok(c.query_row("PRAGMA user_version", [], |r| r.get(0))?))
    }

    /// Whether SQLite lets the schema call unsafe functions (always `false`: we switch it off).
    pub fn trusted_schema(&self) -> Result<bool> {
        let on: i64 =
            self.with_writer(|c| Ok(c.query_row("PRAGMA trusted_schema", [], |r| r.get(0))?))?;
        Ok(on != 0)
    }

    /// Run `PRAGMA quick_check`; `Ok(())` when the database is sound.
    pub fn quick_check(&self) -> Result<()> {
        self.with_reader(|c| {
            let r: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
            if r == "ok" {
                Ok(())
            } else {
                Err(Error::Integrity(r))
            }
        })
    }

    // ---- ops ---------------------------------------------------------------

    /// Append ops (`INSERT OR IGNORE` by op id) in one transaction.
    pub fn append<P: OpPayload>(&self, ops: &[Op<P>]) -> Result<AppendResult> {
        self.append_with(ops, |_| None)
    }

    /// Like [`Store::append`]; `idem` is called inside the transaction with the
    /// result so an idempotency record can be stored atomically with the ops.
    pub fn append_with<P: OpPayload>(
        &self,
        ops: &[Op<P>],
        idem: impl FnOnce(&AppendResult) -> Option<IdempotencyEntry>,
    ) -> Result<AppendResult> {
        self.write(|tx| {
            let res = tx.append_ops(ops)?;
            if let Some(e) = idem(&res) {
                tx.idempotency_put(&e)?;
            }
            Ok::<_, Error>(res)
        })
    }

    /// Run `f` in one transaction on the writer connection: everything it does through the [`Tx`] (ops, the
    /// app's own tables, idempotency record, outbox, confirmations) commits together or not at all. `Ok`
    /// commits, `Err` rolls back. The writer lock is held for the duration: keep `f` short and SQL only.
    ///
    /// ```ignore
    /// store.write(|tx| {
    ///     let n: i64 = tx.query_row("UPDATE series SET next = next + 1 RETURNING next - 1", [], |r| r.get(0))?;
    ///     tx.append_ops(&[sealed_op_with_number(n)])?;
    ///     Ok::<_, kit_store::Error>(n)
    /// })?;
    /// ```
    pub fn write<T, E: From<Error>>(
        &self,
        f: impl FnOnce(&mut Tx<'_>) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let mut g = self
            .writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let inner = g.transaction().map_err(|e| E::from(Error::from(e)))?;
        let mut tx = Tx { inner };
        match f(&mut tx) {
            Ok(v) => {
                tx.inner.commit().map_err(|e| E::from(Error::from(e)))?;
                Ok(v)
            }
            Err(e) => Err(e), // dropping `tx` rolls back
        }
    }

    /// Run read only SQL on a reader connection (the app's own queries and projections).
    pub fn read<T, E: From<Error>>(
        &self,
        f: impl FnOnce(&Connection) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let start = self.next_reader.fetch_add(1, Ordering::Relaxed);
        for i in 0..self.readers.len() {
            if let Ok(g) = self.readers[(start + i) % self.readers.len()].try_lock() {
                return f(&g);
            }
        }
        let g = self.readers[start % self.readers.len()]
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&g)
    }

    /// Ops with `seq > after`, ascending, at most `limit`.
    pub fn ops_after<P: OpPayload>(&self, after: i64, limit: usize) -> Result<Vec<StoredOp<P>>> {
        self.with_reader(|c| {
            let mut st = c.prepare_cached(&format!(
                "SELECT {OP_COLS} FROM ops WHERE seq > ?1 ORDER BY seq LIMIT ?2"
            ))?;
            let rows = st.query_map(
                params![after, i64::try_from(limit).unwrap_or(i64::MAX)],
                row_to_stored,
            )?;
            let mut out = Vec::new();
            for r in rows {
                let (seq, id, raw) = r?;
                out.push(decode(seq, &id, raw)?);
            }
            Ok(out)
        })
    }

    /// Stream every op in `seq` order (used to fold the state at startup).
    pub fn for_each_op<P: OpPayload>(
        &self,
        mut f: impl FnMut(StoredOp<P>) -> Result<()>,
    ) -> Result<()> {
        self.with_reader(|c| {
            let mut st = c.prepare(&format!("SELECT {OP_COLS} FROM ops ORDER BY seq"))?;
            let rows = st.query_map([], row_to_stored)?;
            for r in rows {
                let (seq, id, raw) = r?;
                f(decode(seq, &id, raw)?)?;
            }
            Ok(())
        })
    }

    /// Every op in `seq` order.
    pub fn all_ops<P: OpPayload>(&self) -> Result<Vec<StoredOp<P>>> {
        let mut out = Vec::new();
        self.for_each_op(|o| {
            out.push(o);
            Ok(())
        })?;
        Ok(out)
    }

    /// Number of stored ops.
    pub fn op_count(&self) -> Result<i64> {
        self.with_reader(|c| Ok(c.query_row("SELECT COUNT(*) FROM ops", [], |r| r.get(0))?))
    }

    /// Highest `seq` (0 when empty).
    pub fn cursor(&self) -> Result<i64> {
        self.with_reader(|c| {
            Ok(c.query_row("SELECT COALESCE(MAX(seq), 0) FROM ops", [], |r| r.get(0))?)
        })
    }

    // ---- meta --------------------------------------------------------------

    /// Read a meta value.
    pub fn meta_get(&self, key: &str) -> Result<Option<String>> {
        self.with_reader(|c| {
            Ok(
                c.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                    .optional()?,
            )
        })
    }

    /// Write a meta value.
    pub fn meta_set(&self, key: &str, value: &str) -> Result<()> {
        self.with_writer(|c| {
            c.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [key, value],
            )?;
            Ok(())
        })
    }

    /// Read a meta value, storing `make()` first if absent (atomic).
    pub fn meta_get_or_init(&self, key: &str, make: impl FnOnce() -> String) -> Result<String> {
        self.with_writer(|c| {
            let tx = c.transaction()?;
            let found: Option<String> = tx
                .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
                .optional()?;
            let v = if let Some(v) = found {
                v
            } else {
                let v = make();
                tx.execute("INSERT INTO meta (key, value) VALUES (?1, ?2)", [key, &v])?;
                v
            };
            tx.commit()?;
            Ok(v)
        })
    }

    // ---- tokens ------------------------------------------------------------

    /// Store a new token by hash: a human token that may commit, unrestricted. Fails if the hash already exists.
    pub fn create_token(
        &self,
        name: &str,
        scope: Scope,
        sha256: &str,
        now: i64,
    ) -> Result<TokenRecord> {
        self.create_token_with(&NewToken::human(name, scope, sha256, now))
    }

    /// Store a new token with the full model (kind, commit right, entity limit, capabilities, expiry, address
    /// allow-list).
    pub fn create_token_with(&self, t: &NewToken) -> Result<TokenRecord> {
        let list = |v: &Vec<String>| serde_json::to_string(v).unwrap_or_else(|_| "[]".into());
        self.with_writer(|c| {
            c.execute(
                "INSERT INTO tokens (name, scope, sha256, created_at, kind, can_commit, entities, capabilities, \
                 expires_at, ip_allowlist) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    t.name,
                    scope_str(t.scope),
                    t.sha256,
                    t.now,
                    t.kind.as_str(),
                    i64::from(t.can_commit),
                    list(&t.entities),
                    list(&t.capabilities),
                    t.expires_at,
                    list(&t.ip_allowlist),
                ],
            )?;
            Ok(TokenRecord {
                id: c.last_insert_rowid(),
                name: t.name.clone(),
                scope: t.scope,
                created_at: t.now,
                last_used_at: None,
                revoked_at: None,
                kind: t.kind,
                can_commit: t.can_commit,
                entities: t.entities.clone(),
                capabilities: t.capabilities.clone(),
                expires_at: t.expires_at,
                ip_allowlist: t.ip_allowlist.clone(),
            })
        })
    }

    /// Insert a token by hash unless that hash is already known (even revoked).
    /// Returns whether a row was created.
    pub fn ensure_token(&self, name: &str, scope: Scope, sha256: &str, now: i64) -> Result<bool> {
        self.with_writer(|c| {
            let n = c.execute(
                "INSERT OR IGNORE INTO tokens (name, scope, sha256, created_at) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![name, scope_str(scope), sha256, now],
            )?;
            Ok(n == 1)
        })
    }

    const TOKEN_COLS: &'static str = "id, name, scope, created_at, last_used_at, revoked_at, kind, can_commit, \
                                      entities, capabilities, expires_at, ip_allowlist";

    fn token_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TokenRecord> {
        let scope: String = r.get(2)?;
        let kind: String = r.get(6)?;
        let list = |i: usize| -> rusqlite::Result<Vec<String>> {
            let t: String = r.get(i)?;
            Ok(serde_json::from_str(&t).unwrap_or_default())
        };
        Ok(TokenRecord {
            id: r.get(0)?,
            name: r.get(1)?,
            // an unreadable scope or kind never widens access: they fall back to the least privilege
            scope: parse_scope(&scope).unwrap_or(Scope::Read),
            created_at: r.get(3)?,
            last_used_at: r.get(4)?,
            revoked_at: r.get(5)?,
            kind: CallerKind::parse(&kind).unwrap_or(CallerKind::Integration),
            can_commit: r.get::<_, i64>(7)? != 0,
            entities: list(8)?,
            capabilities: list(9)?,
            expires_at: r.get(10)?,
            ip_allowlist: list(11)?,
        })
    }

    /// Look a token up by the SHA-256 of its secret (revoked rows included).
    /// The stored hash is compared with the presented one in constant time.
    pub fn find_token(&self, sha256: &str) -> Result<Option<TokenRecord>> {
        self.with_reader(|c| {
            let row = c
                .query_row(
                    &format!(
                        "SELECT {}, sha256 FROM tokens WHERE sha256 = ?1",
                        Self::TOKEN_COLS
                    ),
                    [sha256],
                    |r| Ok((Self::token_from_row(r)?, r.get::<_, String>(12)?)),
                )
                .optional()?;
            match row {
                Some((t, stored)) if crate::tokens::hashes_equal(&stored, sha256) => Ok(Some(t)),
                _ => Ok(None),
            }
        })
    }

    /// One token by row id (revoked rows included).
    pub fn token_by_id(&self, id: i64) -> Result<Option<TokenRecord>> {
        self.with_reader(|c| {
            Ok(c.query_row(
                &format!("SELECT {} FROM tokens WHERE id = ?1", Self::TOKEN_COLS),
                [id],
                Self::token_from_row,
            )
            .optional()?)
        })
    }

    /// All tokens, oldest first.
    pub fn list_tokens(&self) -> Result<Vec<TokenRecord>> {
        self.with_reader(|c| {
            let mut st = c.prepare(&format!(
                "SELECT {} FROM tokens ORDER BY id",
                Self::TOKEN_COLS
            ))?;
            let rows = st.query_map([], Self::token_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Record a use of the token, at most once per `min_interval_ms`.
    pub fn touch_token(&self, id: i64, now: i64, min_interval_ms: i64) -> Result<()> {
        self.with_writer(|c| {
            c.execute(
                "UPDATE tokens SET last_used_at = ?2 \
                 WHERE id = ?1 AND (last_used_at IS NULL OR last_used_at <= ?3)",
                params![id, now, now - min_interval_ms],
            )?;
            Ok(())
        })
    }

    /// Whether the token row exists and is not revoked (used to end long-lived streams).
    pub fn token_active(&self, id: i64) -> Result<bool> {
        self.with_reader(|c| {
            let revoked: Option<Option<i64>> = c
                .query_row("SELECT revoked_at FROM tokens WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?;
            Ok(matches!(revoked, Some(None)))
        })
    }

    /// Revoke every token that is still active (after restoring a backup of uncertain provenance: the devices pair
    /// again). Returns how many.
    pub fn revoke_all_tokens(&self, now: i64) -> Result<usize> {
        self.with_writer(|c| {
            Ok(c.execute(
                "UPDATE tokens SET revoked_at = ?1 WHERE revoked_at IS NULL",
                [now],
            )?)
        })
    }

    /// Revoke a token. Returns `false` when it does not exist or was already revoked.
    pub fn revoke_token(&self, id: i64, now: i64) -> Result<bool> {
        self.with_writer(|c| {
            let n = c.execute(
                "UPDATE tokens SET revoked_at = ?2 WHERE id = ?1 AND revoked_at IS NULL",
                params![id, now],
            )?;
            Ok(n == 1)
        })
    }

    /// Replace the capabilities of an active token (operator tooling). Returns `false` when it does not exist or is
    /// revoked. The token secret and every other field stay as they are.
    pub fn set_token_capabilities(&self, id: i64, capabilities: &[String]) -> Result<bool> {
        self.with_writer(|c| {
            let n = c.execute(
                "UPDATE tokens SET capabilities = ?2 WHERE id = ?1 AND revoked_at IS NULL",
                params![
                    id,
                    serde_json::to_string(capabilities).unwrap_or_else(|_| "[]".into())
                ],
            )?;
            Ok(n == 1)
        })
    }

    // ---- pairing codes -----------------------------------------------------

    /// Store a one-time pairing code by hash (valid until `expires_at`).
    pub fn create_pairing(
        &self,
        sha256: &str,
        created_by: i64,
        now: i64,
        expires_at: i64,
    ) -> Result<()> {
        self.with_writer(|c| {
            c.execute(
                "INSERT INTO pairing_codes (sha256, created_by, created_at, expires_at) \
                 VALUES (?1, ?2, ?3, ?4)",
                params![sha256, created_by, now, expires_at],
            )?;
            Ok(())
        })
    }

    /// Consume a pairing code: true exactly once, while it exists, is unused and not expired.
    pub fn claim_pairing(&self, sha256: &str, now: i64) -> Result<bool> {
        self.with_writer(|c| {
            let n = c.execute(
                "UPDATE pairing_codes SET used_at = ?2 \
                 WHERE sha256 = ?1 AND used_at IS NULL AND expires_at > ?2",
                params![sha256, now],
            )?;
            Ok(n == 1)
        })
    }

    /// [`Store::claim_pairing`] that also returns the id of the token that created the code (the claimed token
    /// inherits at most its rights).
    pub fn claim_pairing_by(&self, sha256: &str, now: i64) -> Result<Option<i64>> {
        self.with_writer(|c| {
            Ok(c.query_row(
                "UPDATE pairing_codes SET used_at = ?2 \
                 WHERE sha256 = ?1 AND used_at IS NULL AND expires_at > ?2 RETURNING created_by",
                params![sha256, now],
                |r| r.get::<_, i64>(0),
            )
            .optional()?)
        })
    }

    /// The creator (token id, 0 for the operator) of a code that can still be claimed, without consuming it.
    pub fn pairing_creator(&self, sha256: &str, now: i64) -> Result<Option<i64>> {
        self.with_reader(|c| {
            Ok(c.query_row(
                "SELECT created_by FROM pairing_codes \
                 WHERE sha256 = ?1 AND used_at IS NULL AND expires_at > ?2",
                params![sha256, now],
                |r| r.get::<_, i64>(0),
            )
            .optional()?)
        })
    }

    /// Codes that can still be claimed (bounds what one token may leave lying around).
    pub fn pairing_active(&self, now: i64) -> Result<i64> {
        self.with_reader(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM pairing_codes WHERE used_at IS NULL AND expires_at > ?1",
                [now],
                |r| r.get(0),
            )?)
        })
    }

    /// Delete codes that expired more than a day ago or were used; returns how many.
    pub fn purge_pairing(&self, now: i64) -> Result<usize> {
        self.with_writer(|c| {
            Ok(c.execute(
                "DELETE FROM pairing_codes WHERE used_at IS NOT NULL OR expires_at <= ?1",
                [now - 24 * 60 * 60 * 1000],
            )?)
        })
    }

    // ---- web push ------------------------------------------------------------

    /// Register or refresh a subscription (the endpoint is the identity). Returns its row id.
    #[allow(clippy::too_many_arguments)]
    pub fn push_upsert(
        &self,
        token_id: i64,
        endpoint: &str,
        p256dh: &str,
        auth: &str,
        label: &str,
        prefs: &str,
        now: i64,
    ) -> Result<i64> {
        self.with_writer(|c| {
            c.execute(
                "INSERT INTO push_subscriptions (token_id, endpoint, p256dh, auth, label, prefs, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                 ON CONFLICT(endpoint) DO UPDATE SET token_id = ?1, p256dh = ?3, auth = ?4, label = ?5, \
                   prefs = ?6, fail_count = 0",
                params![token_id, endpoint, p256dh, auth, label, prefs, now],
            )?;
            Ok(c.query_row(
                "SELECT id FROM push_subscriptions WHERE endpoint = ?1",
                [endpoint],
                |r| r.get(0),
            )?)
        })
    }

    fn push_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PushSubscription> {
        Ok(PushSubscription {
            id: r.get(0)?,
            token_id: r.get(1)?,
            endpoint: r.get(2)?,
            p256dh: r.get(3)?,
            auth: r.get(4)?,
            label: r.get(5)?,
            prefs: r.get(6)?,
            created_at: r.get(7)?,
            last_ok_at: r.get(8)?,
            fail_count: r.get(9)?,
        })
    }

    /// Every subscription, oldest first.
    pub fn push_list(&self) -> Result<Vec<PushSubscription>> {
        self.with_reader(|c| {
            let mut st = c.prepare(
                "SELECT id, token_id, endpoint, p256dh, auth, label, prefs, created_at, last_ok_at, fail_count \
                 FROM push_subscriptions ORDER BY id",
            )?;
            let rows = st.query_map([], Self::push_from_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// One subscription by endpoint.
    pub fn push_get(&self, endpoint: &str) -> Result<Option<PushSubscription>> {
        self.with_reader(|c| {
            Ok(c.query_row(
                "SELECT id, token_id, endpoint, p256dh, auth, label, prefs, created_at, last_ok_at, fail_count \
                 FROM push_subscriptions WHERE endpoint = ?1",
                [endpoint],
                Self::push_from_row,
            )
            .optional()?)
        })
    }

    /// Replace the preferences of a subscription; false when it does not exist.
    pub fn push_set_prefs(&self, endpoint: &str, prefs: &str) -> Result<bool> {
        self.with_writer(|c| {
            Ok(c.execute(
                "UPDATE push_subscriptions SET prefs = ?2 WHERE endpoint = ?1",
                params![endpoint, prefs],
            )? == 1)
        })
    }

    /// Delete a subscription and its delivery marks; false when it does not exist.
    pub fn push_delete(&self, endpoint: &str) -> Result<bool> {
        self.with_writer(|c| {
            c.execute(
                "DELETE FROM push_sent WHERE sub_id IN (SELECT id FROM push_subscriptions WHERE endpoint = ?1)",
                [endpoint],
            )?;
            Ok(c.execute("DELETE FROM push_subscriptions WHERE endpoint = ?1", [endpoint])? == 1)
        })
    }

    /// Delete a subscription by row id (the push service said it is gone).
    pub fn push_delete_id(&self, id: i64) -> Result<bool> {
        self.with_writer(|c| {
            c.execute("DELETE FROM push_sent WHERE sub_id = ?1", [id])?;
            Ok(c.execute("DELETE FROM push_subscriptions WHERE id = ?1", [id])? == 1)
        })
    }

    /// Record a delivery outcome; returns the consecutive failure count.
    pub fn push_mark(&self, id: i64, ok: bool, now: i64) -> Result<i64> {
        self.with_writer(|c| {
            if ok {
                c.execute(
                    "UPDATE push_subscriptions SET last_ok_at = ?2, fail_count = 0 WHERE id = ?1",
                    params![id, now],
                )?;
                Ok(0)
            } else {
                c.execute(
                    "UPDATE push_subscriptions SET fail_count = fail_count + 1 WHERE id = ?1",
                    [id],
                )?;
                Ok(c.query_row(
                    "SELECT fail_count FROM push_subscriptions WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0))
            }
        })
    }

    /// Claim the right to send one reminder (`key` = day + kind): true exactly once.
    pub fn push_claim(&self, sub_id: i64, key: &str, now: i64) -> Result<bool> {
        self.with_writer(|c| {
            Ok(c.execute(
                "INSERT OR IGNORE INTO push_sent (sub_id, key, sent_at) VALUES (?1, ?2, ?3)",
                params![sub_id, key, now],
            )? == 1)
        })
    }

    /// Give a claim back (the delivery failed and may be retried).
    pub fn push_unclaim(&self, sub_id: i64, key: &str) -> Result<()> {
        self.with_writer(|c| {
            c.execute(
                "DELETE FROM push_sent WHERE sub_id = ?1 AND key = ?2",
                params![sub_id, key],
            )?;
            Ok(())
        })
    }

    /// Forget delivery marks older than `before` (ms).
    pub fn push_purge_sent(&self, before: i64) -> Result<usize> {
        self.with_writer(|c| Ok(c.execute("DELETE FROM push_sent WHERE sent_at < ?1", [before])?))
    }

    // ---- idempotency -------------------------------------------------------

    /// Stored response for `(token, key)` if it is younger than the TTL.
    pub fn idempotency_get(
        &self,
        token_id: i64,
        key: &str,
        now: i64,
    ) -> Result<Option<IdempotencyRecord>> {
        self.with_reader(|c| {
            Ok(c.query_row(
                "SELECT request_hash, response, created_at FROM idempotency \
                 WHERE token_id = ?1 AND key = ?2 AND created_at > ?3",
                params![token_id, key, now - IDEMPOTENCY_TTL_MS],
                |r| {
                    Ok(IdempotencyRecord {
                        request_hash: r.get(0)?,
                        response: r.get(1)?,
                        created_at: r.get(2)?,
                    })
                },
            )
            .optional()?)
        })
    }

    /// Number of stored idempotency records.
    pub fn idempotency_count(&self) -> Result<i64> {
        self.with_reader(|c| Ok(c.query_row("SELECT COUNT(*) FROM idempotency", [], |r| r.get(0))?))
    }

    /// Keep at most `max` idempotency records by deleting the oldest ones; returns how many
    /// were deleted. Bounds the table whatever a client does within the 24 h TTL.
    pub fn trim_idempotency(&self, max: usize) -> Result<usize> {
        let max = i64::try_from(max).unwrap_or(i64::MAX);
        self.with_writer(|c| {
            Ok(c.execute(
                "DELETE FROM idempotency WHERE (token_id, key) IN \
                 (SELECT token_id, key FROM idempotency ORDER BY created_at DESC LIMIT -1 OFFSET ?1)",
                [max],
            )?)
        })
    }

    /// Delete expired idempotency rows; returns how many.
    pub fn purge_idempotency(&self, now: i64) -> Result<usize> {
        self.with_writer(|c| {
            Ok(c.execute(
                "DELETE FROM idempotency WHERE created_at <= ?1",
                [now - IDEMPOTENCY_TTL_MS],
            )?)
        })
    }

    // ---- backup ------------------------------------------------------------

    /// Write a consistent, compacted copy of the database to `dest` using
    /// `VACUUM INTO` (safe while the server keeps writing). Returns its size.
    pub fn backup_to(&self, dest: impl AsRef<Path>) -> Result<u64> {
        let dest = dest.as_ref();
        if dest.exists() {
            return Err(Error::Exists(dest.display().to_string()));
        }
        if let Some(dir) = dest.parent().filter(|d| !d.as_os_str().is_empty()) {
            create_private_dir(dir)?;
        }
        let d = dest
            .to_str()
            .ok_or_else(|| Error::Invalid("backup path is not valid UTF-8".into()))?;
        self.with_reader(|c| {
            c.execute("VACUUM INTO ?1", [d])?;
            Ok(())
        })?;
        restrict(dest, 0o600)?;
        Ok(std::fs::metadata(dest)?.len())
    }

    /// [`Store::backup_to`] followed by a full integrity check of the copy (`PRAGMA integrity_check`
    /// on a read-only connection, op and sealed-link counts). A copy that fails the check is deleted and
    /// reported as [`Error::Integrity`], so a rotation never keeps a corrupt file as its only backup.
    pub fn backup_verified(&self, dest: impl AsRef<Path>) -> Result<BackupReport> {
        let dest = dest.as_ref();
        let bytes = self.backup_to(dest)?;
        match verify_backup_file(dest) {
            Ok((ops, sealed)) => Ok(BackupReport {
                path: dest.to_path_buf(),
                bytes,
                ops,
                sealed,
            }),
            Err(e) => {
                let _ = std::fs::remove_file(dest);
                Err(e)
            }
        }
    }

    // ---- snapshots ----------------------------------------------------------

    /// Store a snapshot (opaque bytes chosen by the app, for example the serialised derived state or
    /// the compacted op set) taken at cursor `up_to_seq`. `format` is the app's own version number so a
    /// code change can ignore an old snapshot. Returns the snapshot id.
    pub fn snapshot_put(&self, up_to_seq: i64, format: u32, now: i64, data: &[u8]) -> Result<i64> {
        self.with_writer(|c| {
            c.execute(
                "INSERT INTO snapshots (up_to_seq, format, created_at, data) VALUES (?1, ?2, ?3, ?4)",
                params![up_to_seq, i64::from(format), now, data],
            )?;
            Ok(c.last_insert_rowid())
        })
    }

    /// The newest snapshot of `format` as `(up_to_seq, data)`.
    pub fn snapshot_latest(&self, format: u32) -> Result<Option<(i64, Vec<u8>)>> {
        self.with_reader(|c| {
            Ok(c.query_row(
                "SELECT up_to_seq, data FROM snapshots WHERE format = ?1 \
                 ORDER BY up_to_seq DESC, id DESC LIMIT 1",
                [i64::from(format)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
        })
    }

    /// Keep the newest `keep` snapshots, delete the rest; returns how many were deleted.
    pub fn snapshot_prune(&self, keep: usize) -> Result<usize> {
        self.with_writer(|c| {
            Ok(c.execute(
                "DELETE FROM snapshots WHERE id NOT IN \
                 (SELECT id FROM snapshots ORDER BY up_to_seq DESC, id DESC LIMIT ?1)",
                [i64::try_from(keep).unwrap_or(i64::MAX)],
            )?)
        })
    }

    /// Store a snapshot with metadata (the app's format number, creation time, free form extras).
    pub fn put_snapshot(&self, seq: i64, bytes: &[u8], meta: &SnapshotMeta) -> Result<i64> {
        self.with_writer(|c| {
            c.execute(
                "INSERT INTO snapshots (up_to_seq, format, created_at, data, meta) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![seq, i64::from(meta.format), meta.created_at, bytes, meta.extra.to_string()],
            )?;
            Ok(c.last_insert_rowid())
        })
    }

    /// The newest snapshot whatever its format (the app compares `meta.format` and ignores stale ones).
    pub fn latest_snapshot(&self) -> Result<Option<Snapshot>> {
        self.with_reader(|c| {
            Ok(c.query_row(
                "SELECT up_to_seq, data, format, created_at, meta FROM snapshots \
                 ORDER BY up_to_seq DESC, id DESC LIMIT 1",
                [],
                |r| {
                    let meta: String = r.get(4)?;
                    Ok(Snapshot {
                        seq: r.get(0)?,
                        bytes: r.get(1)?,
                        meta: SnapshotMeta {
                            format: u32::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
                            created_at: r.get(3)?,
                            extra: serde_json::from_str(&meta).unwrap_or_default(),
                        },
                    })
                },
            )
            .optional()?)
        })
    }

    // ---- outbox ----------------------------------------------------------------

    /// Queue a side effect outside of a transaction (see [`Tx::outbox_enqueue`] for the atomic form).
    pub fn outbox_enqueue(&self, e: &SideEffect, now: i64) -> Result<bool> {
        self.with_writer(|c| outbox::enqueue(c, e, now))
    }

    /// Pending effects that are due (`next_at <= now`), oldest first.
    pub fn outbox_due(&self, now: i64, limit: usize) -> Result<Vec<OutboxItem>> {
        self.with_reader(|c| outbox::due(c, now, limit))
    }

    /// Mark an effect executed.
    pub fn outbox_done(&self, id: i64, now: i64) -> Result<()> {
        self.with_writer(|c| outbox::done(c, id, now))
    }

    /// Schedule another attempt at `next_at`.
    pub fn outbox_retry(&self, id: i64, next_at: i64, error: &str) -> Result<()> {
        self.with_writer(|c| outbox::retry(c, id, next_at, error))
    }

    /// Give up on an effect (it stays in the table, state `dead`).
    pub fn outbox_dead(&self, id: i64, error: &str) -> Result<()> {
        self.with_writer(|c| outbox::dead(c, id, error))
    }

    /// Put a dead effect back in the queue; false when it is not dead.
    pub fn outbox_requeue(&self, id: i64, now: i64) -> Result<bool> {
        self.with_writer(|c| outbox::requeue(c, id, now))
    }

    /// Counts per state.
    pub fn outbox_stats(&self) -> Result<OutboxStats> {
        self.with_reader(outbox::stats)
    }

    /// Delete executed effects older than `before` (ms).
    pub fn outbox_purge_done(&self, before: i64) -> Result<usize> {
        self.with_writer(|c| outbox::purge_done(c, before))
    }

    // ---- access log ----------------------------------------------------------------

    /// Append to the append only access log.
    pub fn access_log_append(
        &self,
        at: i64,
        token_id: Option<i64>,
        command: &str,
        entity: Option<&str>,
        outcome: &str,
    ) -> Result<()> {
        self.write(|tx| tx.access_log_append(at, token_id, command, entity, outcome))
    }

    /// Number of access log rows.
    pub fn access_log_count(&self) -> Result<i64> {
        self.with_reader(|c| Ok(c.query_row("SELECT COUNT(*) FROM access_log", [], |r| r.get(0))?))
    }

    // ---- sealed chain -------------------------------------------------------

    /// Re-verify the hash chain of every sealed op in the database (see `kit_oplog::verify_chain`).
    pub fn verify_chain<P: OpPayload>(&self) -> Result<kit_oplog::ChainReport> {
        let mut sealed: Vec<Op<P>> = Vec::new();
        self.for_each_op::<P>(|so| {
            if so.op.seal.is_some() {
                sealed.push(so.op);
            }
            Ok(())
        })?;
        kit_oplog::verify_chain(sealed.iter()).map_err(|e| Error::Integrity(e.to_string()))
    }

    /// The head of the sealed chain stored in the database (`seq` 0 and the genesis hash when empty).
    pub fn chain_head(&self) -> Result<kit_oplog::ChainHead> {
        self.with_reader(|c| {
            let row: Option<(i64, String)> = c
                .query_row(
                    "SELECT seal_seq, seal_hash FROM ops WHERE seal_seq IS NOT NULL \
                     ORDER BY seal_seq DESC LIMIT 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            Ok(match row {
                Some((seq, hash)) => kit_oplog::ChainHead {
                    seq: u64::try_from(seq).unwrap_or(0),
                    hash,
                },
                None => kit_oplog::ChainHead::genesis(),
            })
        })
    }

    /// Fold WAL content into the main file and refresh planner stats (call on shutdown).
    pub fn optimize(&self) -> Result<()> {
        self.with_writer(|c| {
            c.execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(TRUNCATE);")?;
            Ok(())
        })
    }
}

impl ConfirmationStore for Store {
    fn create(&self, new: &NewConfirmation) -> Result<Confirmation> {
        self.with_writer(|c| confirm::create(c, new))
    }
    fn peek(&self, id: &str) -> Result<Option<Confirmation>> {
        self.with_reader(|c| confirm::peek(c, id))
    }
    fn consume(
        &self,
        id: &str,
        command: &str,
        input_hash: Option<&str>,
        now: i64,
    ) -> Result<Confirmation> {
        self.with_writer(|c| confirm::consume(c, id, command, input_hash, now))
    }
    fn purge(&self, before: i64) -> Result<usize> {
        self.with_writer(|c| confirm::purge(c, before))
    }
}

//! The application core shared by REST, MCP, sync and the CLI.
//!
//! [`AppState`] owns the SQLite [`Store`] and the in-memory [`OpLog`] (a fold of every op).
//! Invariant: after any public call returns, the log equals the fold of the ops with
//! `seq <= applied_cursor`, and every op in the database is eventually applied (also ops written by
//! another process, see [`Inner::catch_up_locked`]). A stored op that does not extend the sealed hash
//! chain stops the server at startup: tampering must never be served.

use crate::auth::AuthInfo;
use crate::config::Config;
use crate::domain::{Payload, ServerApp};
use crate::error::{ApiError, ApiResult};
use crate::guard::{AuthGuard, StreamLimits};
use kit_hlc::Id;
use kit_oplog::limits::{check_op, check_raw_envelope};
use kit_oplog::{Applied, CoreError, Domain, Op, OpClass, OpLog, Origin};
use kit_registry::{Catalog, CommandSet, CtxEnv, ExecOpts, Registry, Scope};
use kit_store::tokens::hash_token;
use kit_store::{IdempotencyEntry, Store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use tokio::sync::watch;

pub use kit_oplog::limits::{
    MAX_HLC_FUTURE_MS, MAX_KIND_LEN, MAX_PAYLOAD_BYTES, MAX_TZ_OFFSET_MIN,
};
pub use kit_registry::{CommandMeta, normalize_schema};

/// Most ops accepted in one push/import call.
pub const MAX_OPS_PER_CALL: usize = 20_000;
/// Concurrent SSE streams in total.
pub const MAX_STREAMS: usize = 64;
/// Concurrent SSE streams per token.
pub const MAX_STREAMS_PER_TOKEN: usize = 8;
/// Idempotency records kept at most (the 24 h TTL alone does not bound the table).
pub const IDEMPOTENCY_MAX_ROWS: usize = 50_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// Millisecond clock (injectable for tests).
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// Id source for command contexts (injectable for deterministic tests).
pub type IdGen = Arc<dyn Fn() -> Id + Send + Sync>;

/// The wall clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    })
}

/// Result of running a registry command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Executed {
    /// The command output (matches the command's output schema).
    #[schema(value_type = Object)]
    pub output: Value,
    /// Ids of the ops that were appended.
    pub ops_applied: Vec<String>,
    /// Server cursor after the call.
    pub cursor: i64,
}

/// One op that could not be accepted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Rejected {
    /// Op id when it could be read.
    pub id: Option<String>,
    /// Stable code (`invalid_op`, `op_conflict`, `hlc_in_future`, `sealed_forbidden`).
    pub code: String,
    /// Explanation.
    pub reason: String,
}

/// Result of ingesting ops (sync push, import).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, utoipa::ToSchema)]
pub struct IngestReport {
    /// New ops stored.
    pub accepted: Vec<String>,
    /// Ops already known.
    pub duplicates: Vec<String>,
    /// Ops refused.
    pub rejected: Vec<Rejected>,
    /// Server cursor after the call (including system ops).
    pub cursor: i64,
    /// Number of system ops the domain's `after_ingest` hook added.
    pub system_ops: usize,
}

/// Shared state; clone freely.
pub struct AppState<D: ServerApp>(pub Arc<Inner<D>>);

impl<D: ServerApp> Clone for AppState<D> {
    fn clone(&self) -> Self {
        AppState(self.0.clone())
    }
}

/// Everything behind [`AppState`].
pub struct Inner<D: ServerApp> {
    /// Configuration.
    pub config: Config,
    store: Store,
    log: RwLock<OpLog<D::Domain>>,
    gate: Mutex<()>,
    applied: AtomicI64,
    cursor_tx: watch::Sender<i64>,
    shutdown_tx: watch::Sender<bool>,
    device: Id,
    tz: jiff::tz::TimeZone,
    clock: Clock,
    ids: IdGen,
    /// Failed-authentication limiter (per client address).
    pub auth_guard: AuthGuard,
    /// Wrong pairing code limiter (per client address).
    pub pair_guard: AuthGuard,
    /// Concurrent SSE stream accounting.
    pub streams: Arc<StreamLimits>,
    push_log: Mutex<VecDeque<(i64, usize)>>,
    /// Web Push identity (None when push is off or the key could not be stored).
    pub vapid: Option<Arc<crate::push::Vapid>>,
    /// Commands with schemas.
    pub catalog: Catalog,
    /// Milliseconds the startup fold took.
    pub fold_ms: u128,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A fresh UUIDv7 as a core id.
pub fn new_id() -> Id {
    Id::from_u128(uuid::Uuid::now_v7().as_u128())
}

fn canonical(v: &Value, out: &mut String) {
    out.push_str(&kit_oplog::canonical_json(v));
}

/// Hash of a request (command name + canonical input) for idempotency checks.
pub fn request_hash(name: &str, input: &Value) -> String {
    let mut s = String::from(name);
    s.push('\0');
    canonical(input, &mut s);
    hash_token(&s)
}

type DOp<D> = Op<Payload<D>>;

impl<D: ServerApp> AppState<D> {
    /// Open the database in `config.data_dir`, fold all ops and create the bootstrap token if configured.
    pub fn open(config: Config, clock: Clock) -> anyhow::Result<Self> {
        Self::open_with(config, clock, Arc::new(new_id))
    }

    /// Like [`AppState::open`] with an explicit id source.
    pub fn open_with(config: Config, clock: Clock, ids: IdGen) -> anyhow::Result<Self> {
        use anyhow::Context;
        crate::error::set_problem_namespace(D::NAME);
        let tz = jiff::tz::TimeZone::get(&config.timezone)
            .with_context(|| format!("unknown time zone `{}`", config.timezone))?;
        anyhow::ensure!(
            (0..24).contains(&config.backup_hour),
            "backup hour must be 0-23"
        );
        let store = Store::open(config.db_path_for(D::NAME)).context("opening the database")?;
        let device_str = store.meta_get_or_init("device_id", || ids().to_string())?;
        let device: Id = device_str
            .parse()
            .map_err(|e| anyhow::anyhow!("stored device id is invalid: {e}"))?;
        let now = clock();
        if let Some(secret) = config.bootstrap_token.as_deref() {
            anyhow::ensure!(
                secret.len() >= 32,
                "{}_BOOTSTRAP_TOKEN must be at least 32 characters",
                D::ENV_PREFIX
            );
            if store.ensure_token("bootstrap", Scope::Admin, &hash_token(secret), now)? {
                tracing::info!("bootstrap admin token registered");
            }
        }
        let t0 = std::time::Instant::now();
        let mut log = OpLog::<D::Domain>::new();
        let mut last = 0_i64;
        let mut chain_error: Option<String> = None;
        store.for_each_op::<Payload<D>>(|so| {
            last = so.seq;
            match log.apply(so.op, Origin::Replica) {
                Ok(_) => {}
                Err(e @ (CoreError::ChainBroken(_) | CoreError::SealedForbidden(_))) => {
                    chain_error.get_or_insert_with(|| format!("seq {}: {e}", so.seq));
                }
                Err(e) => {
                    tracing::error!(seq = so.seq, error = %e, "skipping op that does not fold");
                }
            }
            Ok(())
        })?;
        if let Some(e) = chain_error {
            anyhow::bail!("the sealed op chain in the database is broken ({e}); refusing to start");
        }
        let fold_ms = t0.elapsed().as_millis();
        tracing::info!(
            ops = log.op_count(),
            sealed = log.chain_head().seq,
            fold_ms = u64::try_from(fold_ms).unwrap_or(u64::MAX),
            "state folded"
        );
        match store.purge_idempotency(now) {
            Ok(n) if n > 0 => tracing::info!(purged = n, "expired idempotency keys removed"),
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "idempotency purge failed"),
        }
        let vapid = if config.no_push {
            None
        } else {
            match crate::push::Vapid::load_or_create(&config.data_dir) {
                Ok(v) => Some(Arc::new(v)),
                Err(e) => {
                    tracing::warn!(error = %e, "Web Push disabled: no VAPID key");
                    None
                }
            }
        };
        let config_fails = config.auth_fails_per_minute;
        let (cursor_tx, _) = watch::channel(last);
        let (shutdown_tx, _) = watch::channel(false);
        Ok(AppState(Arc::new(Inner {
            config,
            store,
            log: RwLock::new(log),
            gate: Mutex::new(()),
            applied: AtomicI64::new(last),
            cursor_tx,
            shutdown_tx,
            device,
            tz,
            clock,
            ids,
            auth_guard: AuthGuard::new(config_fails),
            pair_guard: AuthGuard::new(config_fails),
            streams: StreamLimits::new(MAX_STREAMS, MAX_STREAMS_PER_TOKEN),
            push_log: Mutex::new(VecDeque::new()),
            vapid,
            catalog: Catalog::build::<D::Domain>(),
            fold_ms,
        })))
    }

    /// The store (blocking API).
    pub fn store(&self) -> &Store {
        &self.0.store
    }

    /// Current time in ms.
    pub fn now(&self) -> i64 {
        (self.0.clock)()
    }

    /// Server device id.
    pub fn device(&self) -> Id {
        self.0.device
    }

    /// Latest cursor the in-memory state has seen.
    pub fn cursor(&self) -> i64 {
        self.0.applied.load(Ordering::SeqCst)
    }

    /// Subscribe to cursor changes (SSE).
    pub fn subscribe(&self) -> watch::Receiver<i64> {
        self.0.cursor_tx.subscribe()
    }

    /// Subscribe to the shutdown signal.
    pub fn shutdown_signal(&self) -> watch::Receiver<bool> {
        self.0.shutdown_tx.subscribe()
    }

    /// Tell long-lived streams to finish.
    pub fn begin_shutdown(&self) {
        self.0.shutdown_tx.send_replace(true);
    }

    /// Number of ops in memory.
    pub fn op_count(&self) -> usize {
        self.0.read_log().op_count()
    }

    /// Run `f` against the in-memory op log (read lock).
    pub fn with_log<T>(&self, f: impl FnOnce(&OpLog<D::Domain>) -> T) -> T {
        f(&self.0.read_log())
    }

    /// Run a registry command (async wrapper; the work happens on a blocking thread).
    pub async fn execute(
        &self,
        auth: &AuthInfo,
        name: &str,
        input: Value,
        idempotency_key: Option<String>,
    ) -> ApiResult<Executed> {
        self.execute_with(auth, name, input, idempotency_key, false)
            .await
    }

    /// [`AppState::execute`] with the caller's explicit confirmation flag (REST `X-Confirm: true`,
    /// MCP `confirm` argument), required by commands flagged `needs_confirmation`.
    pub async fn execute_with(
        &self,
        auth: &AuthInfo,
        name: &str,
        input: Value,
        idempotency_key: Option<String>,
        confirmed: bool,
    ) -> ApiResult<Executed> {
        let inner = self.0.clone();
        let auth = auth.clone();
        let name = name.to_owned();
        tokio::task::spawn_blocking(move || {
            inner.execute_sync(&auth, &name, input, idempotency_key.as_deref(), confirmed)
        })
        .await
        .map_err(|e| ApiError::internal(&e))?
    }

    /// Ingest raw ops from an administrator (import, CLI): no daily budget.
    pub async fn ingest(&self, raw_ops: Vec<Value>) -> ApiResult<IngestReport> {
        let inner = self.0.clone();
        tokio::task::spawn_blocking(move || inner.ingest_sync(raw_ops, false))
            .await
            .map_err(|e| ApiError::internal(&e))?
    }

    /// Ingest ops pushed by a device: counts against the rolling daily budget.
    pub async fn ingest_pushed(&self, raw_ops: Vec<Value>) -> ApiResult<IngestReport> {
        let inner = self.0.clone();
        tokio::task::spawn_blocking(move || inner.ingest_sync(raw_ops, true))
            .await
            .map_err(|e| ApiError::internal(&e))?
    }

    /// Pick up ops written by another process (CLI import, restore tooling).
    pub async fn catch_up(&self) -> ApiResult<()> {
        let inner = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let _g = lock(&inner.gate);
            inner.catch_up_locked().map(|_| ())
        })
        .await
        .map_err(|e| ApiError::internal(&e))?
    }

    /// Run blocking store work off the async threads.
    pub async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Inner<D>) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let inner = self.0.clone();
        tokio::task::spawn_blocking(move || f(&inner))
            .await
            .map_err(|e| ApiError::internal(&e))?
    }
}

impl<D: ServerApp> Inner<D> {
    /// The store.
    pub fn store(&self) -> &Store {
        &self.store
    }

    fn read_log(&self) -> std::sync::RwLockReadGuard<'_, OpLog<D::Domain>> {
        self.log.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_log(&self) -> std::sync::RwLockWriteGuard<'_, OpLog<D::Domain>> {
        self.log.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Current time in ms.
    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    /// The configured time zone.
    pub fn timezone(&self) -> &jiff::tz::TimeZone {
        &self.tz
    }

    /// Time zone and local hour of the nightly backup.
    pub fn backup_schedule(&self) -> (jiff::tz::TimeZone, i8) {
        (self.tz.clone(), self.config.backup_hour)
    }

    /// Run `f` against the in-memory log.
    pub fn with_log<T>(&self, f: impl FnOnce(&OpLog<D::Domain>) -> T) -> T {
        f(&self.read_log())
    }

    fn tz_offset_min(&self, now: i64) -> i16 {
        jiff::Timestamp::from_millisecond(now)
            .map(|ts| self.tz.to_offset(ts).seconds() / 60)
            .ok()
            .and_then(|m| i16::try_from(m).ok())
            .unwrap_or(0)
    }

    fn env(&self, now: i64) -> CtxEnv {
        CtxEnv {
            now,
            tz_offset_min: self.tz_offset_min(now),
            device: self.device,
            id_base: (self.ids)(),
        }
    }

    /// Fold every op in the database that the state has not seen yet.
    /// The caller must hold `gate`. Returns how many ops were new to the state.
    pub fn catch_up_locked(&self) -> ApiResult<usize> {
        let mut folded = 0;
        loop {
            let after = self.applied.load(Ordering::SeqCst);
            let batch = self.store.ops_after::<Payload<D>>(after, 2000)?;
            let Some(last) = batch.last().map(|o| o.seq) else {
                break;
            };
            {
                let mut log = self.write_log();
                for so in batch {
                    match log.apply(so.op, Origin::Replica) {
                        Ok(Applied::New) => folded += 1,
                        Ok(Applied::Duplicate) => {}
                        Err(e) => {
                            tracing::error!(seq = so.seq, error = %e, "stored op does not fold");
                        }
                    }
                }
            }
            self.applied.store(last, Ordering::SeqCst);
        }
        let now_cursor = self.applied.load(Ordering::SeqCst);
        self.cursor_tx.send_if_modified(|c| {
            if *c == now_cursor {
                false
            } else {
                *c = now_cursor;
                true
            }
        });
        Ok(folded)
    }

    /// Background reconciliation entry point.
    pub fn reconcile(&self) -> ApiResult<usize> {
        let _g = lock(&self.gate);
        self.catch_up_locked()
    }

    /// Give sealed ops of a freshly minted batch their chain links (server authority). Drafts pass through.
    fn seal_batch(&self, ops: Vec<DOp<D>>) -> Vec<DOp<D>> {
        let mut head = self.read_log().chain_head().clone();
        ops.into_iter()
            .map(|op| {
                if <D::Domain as Domain>::class(&op.kind) == OpClass::Sealed && op.seal.is_none() {
                    let sealed = head.seal(op);
                    head.advance(&sealed);
                    sealed
                } else {
                    op
                }
            })
            .collect()
    }

    /// Run one command (see [`AppState::execute`]).
    pub fn execute_sync(
        &self,
        auth: &AuthInfo,
        name: &str,
        input: Value,
        idem: Option<&str>,
        confirmed: bool,
    ) -> ApiResult<Executed> {
        let def = Registry::<D::Domain>::get(name)
            .ok_or_else(|| CoreError::UnknownCommand(name.to_owned()))?;
        Registry::<D::Domain>::check(
            def,
            auth.scope,
            ExecOpts {
                confirmed,
                has_idempotency_key: idem.is_some(),
            },
        )?;
        if !def.is_mutation() {
            let log = self.read_log();
            let ctx = <D::Domain as CommandSet>::ctx_from_env(&log, self.env(self.now()));
            let out = Registry::<D::Domain>::dispatch(&log, &ctx, name, input)?;
            return Ok(Executed {
                output: out.output,
                ops_applied: vec![],
                cursor: self.applied.load(Ordering::SeqCst),
            });
        }

        let _g = lock(&self.gate);
        self.catch_up_locked()?;
        self.ensure_room(1)?;
        let now = self.now();
        let hash = request_hash(name, &input);
        if let Some(key) = idem
            && let Some(rec) = self.store.idempotency_get(auth.token_id, key, now)?
        {
            if rec.request_hash != hash {
                return Err(ApiError::new(
                    axum::http::StatusCode::CONFLICT,
                    "idempotency_conflict",
                    "this Idempotency-Key was already used with a different request",
                ));
            }
            return serde_json::from_str(&rec.response).map_err(|e| ApiError::internal(&e));
        }
        let outcome = {
            let log = self.read_log();
            let ctx = <D::Domain as CommandSet>::ctx_from_env(&log, self.env(now));
            Registry::<D::Domain>::dispatch(&log, &ctx, name, input)?
        };
        let ops = self.seal_batch(outcome.ops);
        let ids: Vec<String> = ops.iter().map(|o| o.id.to_string()).collect();
        let output = outcome.output;
        let res = self.store.append_with(&ops, |r| {
            let key = idem?;
            let executed = Executed {
                output: output.clone(),
                ops_applied: ids.clone(),
                cursor: r.cursor,
            };
            Some(IdempotencyEntry {
                token_id: auth.token_id,
                key: key.to_owned(),
                request_hash: hash.clone(),
                response: serde_json::to_string(&executed).unwrap_or_default(),
                now,
            })
        })?;
        self.catch_up_locked()?;
        Ok(Executed {
            output,
            ops_applied: ids,
            cursor: res.cursor,
        })
    }

    /// Fail with 507 when storing `extra` more ops would pass `max_ops`.
    fn ensure_room(&self, extra: usize) -> ApiResult<()> {
        let have = self.read_log().op_count();
        if have.saturating_add(extra) > self.config.max_ops {
            return Err(ApiError::new(
                axum::http::StatusCode::INSUFFICIENT_STORAGE,
                "storage_full",
                format!(
                    "the op log holds {have} ops, the configured maximum is {} ({}_MAX_OPS)",
                    self.config.max_ops,
                    D::ENV_PREFIX
                ),
            ));
        }
        Ok(())
    }

    /// Reserve `n` ops of the rolling 24 h push budget (429 when it would be exceeded).
    fn charge_push_budget(&self, n: usize, now: i64) -> ApiResult<()> {
        let limit = self.config.max_push_ops_per_day;
        let mut log = lock(&self.push_log);
        while log.front().is_some_and(|(t, _)| *t <= now - DAY_MS) {
            log.pop_front();
        }
        let used: usize = log.iter().map(|(_, c)| c).sum();
        if used.saturating_add(n) > limit {
            let wait = log.front().map_or(60, |(t, _)| {
                ((t + DAY_MS - now).max(1000) / 1000).unsigned_abs()
            });
            let mut e = ApiError::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "ingest_budget_exceeded",
                format!(
                    "at most {limit} new ops per 24 h can be pushed ({}_MAX_PUSH_OPS_PER_DAY); {used} were already accepted",
                    D::ENV_PREFIX
                ),
            );
            if let Ok(v) = axum::http::HeaderValue::from_str(&wait.to_string()) {
                e.headers.push((axum::http::header::RETRY_AFTER, v));
            }
            return Err(e);
        }
        if n > 0 {
            log.push_back((now, n));
        }
        Ok(())
    }

    /// Validate, store and fold raw ops, then run the domain's `after_ingest` hook (system ops).
    /// `budgeted` ops come from a device push and count against the daily budget. Devices (and imports)
    /// can never append sealed ops: they are rejected with `sealed_forbidden`.
    pub fn ingest_sync(&self, raw_ops: Vec<Value>, budgeted: bool) -> ApiResult<IngestReport> {
        if raw_ops.len() > MAX_OPS_PER_CALL {
            return Err(ApiError::new(
                axum::http::StatusCode::PAYLOAD_TOO_LARGE,
                "too_many_ops",
                format!("at most {MAX_OPS_PER_CALL} ops per call"),
            ));
        }
        let _g = lock(&self.gate);
        self.catch_up_locked()?;
        let now = self.now();
        let mut report = IngestReport::default();
        let mut fresh: Vec<DOp<D>> = Vec::new();
        let mut in_batch: HashMap<Id, usize> = HashMap::new();
        {
            let log = self.read_log();
            for raw in raw_ops {
                let id_hint = raw.get("id").and_then(Value::as_str).map(str::to_owned);
                let mut reject = |id: Option<String>, code: &str, reason: String| {
                    report.rejected.push(Rejected {
                        id,
                        code: code.into(),
                        reason,
                    });
                };
                if let Err(reason) = check_raw_envelope(&raw) {
                    reject(id_hint, "invalid_op", reason);
                    continue;
                }
                let op: DOp<D> = match serde_json::from_value(raw) {
                    Ok(op) => op,
                    Err(e) => {
                        reject(id_hint, "invalid_op", e.to_string());
                        continue;
                    }
                };
                let sid = Some(op.id.to_string());
                if let Err((code, reason)) = check_op(&op, now) {
                    reject(sid, code, reason);
                    continue;
                }
                if <D::Domain as Domain>::class(&op.kind) == OpClass::Sealed || op.seal.is_some() {
                    reject(
                        sid,
                        "sealed_forbidden",
                        "sealed ops can only be appended by the server".into(),
                    );
                    continue;
                }
                let known = log
                    .op(&op.id)
                    .or_else(|| in_batch.get(&op.id).map(|i| &fresh[*i]));
                match known {
                    Some(existing) if *existing == op => {
                        report.duplicates.push(op.id.to_string());
                    }
                    Some(_) => reject(
                        sid,
                        "op_conflict",
                        "an op with this id exists with different content".into(),
                    ),
                    None => {
                        if let Err(e) = <D::Domain as Domain>::validate(&log, &op, Origin::Client) {
                            reject(sid, e.code(), e.to_string());
                            continue;
                        }
                        in_batch.insert(op.id, fresh.len());
                        fresh.push(op);
                    }
                }
            }
        }
        self.ensure_room(fresh.len())?;
        if budgeted {
            self.charge_push_budget(fresh.len(), now)?;
        }
        let res = self.store.append(&fresh)?;
        report.accepted = res.accepted.iter().map(ToString::to_string).collect();
        report
            .duplicates
            .extend(res.duplicates.iter().map(ToString::to_string));
        self.catch_up_locked()?;
        report.cursor = res.cursor;

        if !fresh.is_empty() {
            let system = {
                let log = self.read_log();
                D::after_ingest(&log, &fresh, self.env(now))?
            };
            if !system.is_empty() {
                let system = self.seal_batch(system);
                let r = self.store.append(&system)?;
                self.catch_up_locked()?;
                report.system_ops = r.accepted.len();
                report.cursor = r.cursor;
            }
        }
        Ok(report)
    }

    /// Verify the sealed hash chain of the in-memory log: `(links, head hash)`.
    pub fn verify_chain(&self) -> ApiResult<(u64, String)> {
        let log = self.read_log();
        let r = kit_oplog::verify_chain(log.ops())?;
        Ok((r.len, r.head.hash))
    }
}

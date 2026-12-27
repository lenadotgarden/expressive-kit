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
use crate::guard::{AuthGuard, StreamLimits, TierLimiter};
use crate::metrics::Metrics;
use crate::options::ServerOptions;
use crate::scheduler::{Job, JobStat};
use kit_hlc::Id;
use kit_oplog::limits::{check_op, check_raw_envelope};
use kit_oplog::{Applied, CoreError, Domain, Op, OpClass, OpLog, Origin};
use kit_registry::{Catalog, CommandSet, CtxEnv, ExecOpts, Registry, Scope, Tier};
use kit_store::tokens::hash_token;
use kit_store::{
    CONFIRMATION_TTL_MS, ConfirmationStore, IdempotencyEntry, NewConfirmation, SnapshotMeta, Store,
    StoreOptions,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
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
    /// Runtime options (see [`ServerOptions`]).
    pub options: ServerOptions<D>,
    /// Prometheus metrics.
    pub metrics: Metrics,
    /// Every job the scheduler runs (the kit's and the app's).
    pub jobs: Vec<Job<D>>,
    /// What the scheduler knows about each job.
    pub job_stats: Mutex<BTreeMap<String, JobStat>>,
    /// Wakes the outbox runner when a command queued effects.
    pub outbox_wake: Arc<tokio::sync::Notify>,
    backup_pending: Mutex<Option<(i64, String)>>,
    tier_limiter: TierLimiter,
    snapshot_seq: AtomicI64,
    started_ms: i64,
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

/// Hash of a command input alone (what a confirmation is bound to).
pub fn input_hash(input: &Value) -> String {
    hash_token(&kit_oplog::canonical_json(input))
}

type DOp<D> = Op<Payload<D>>;

impl<D: ServerApp> AppState<D> {
    /// Open the database in `config.data_dir`, fold all ops and create the bootstrap token if configured.
    pub fn open(config: Config, clock: Clock) -> anyhow::Result<Self> {
        Self::open_with(config, clock, Arc::new(new_id))
    }

    /// Like [`AppState::open`] with an explicit id source.
    pub fn open_with(config: Config, clock: Clock, ids: IdGen) -> anyhow::Result<Self> {
        Self::open_with_options(config, clock, ids, ServerOptions::default())
    }

    /// Like [`AppState::open_with`] with the app's [`ServerOptions`] (what `ServerBuilder` collects).
    pub fn open_with_options(
        config: Config,
        clock: Clock,
        ids: IdGen,
        options: ServerOptions<D>,
    ) -> anyhow::Result<Self> {
        use anyhow::Context;
        if D::PROBLEM_URN_PREFIX.is_empty() {
            crate::error::set_problem_namespace(D::NAME);
        } else {
            crate::error::set_problem_prefix(D::PROBLEM_URN_PREFIX);
        }
        kit_oplog::set_status_mapper(<D::Domain as Domain>::http_status);
        let tz = jiff::tz::TimeZone::get(&config.timezone)
            .with_context(|| format!("unknown time zone `{}`", config.timezone))?;
        anyhow::ensure!(
            (0..24).contains(&config.backup_hour),
            "backup hour must be 0-23"
        );
        let store = open_store::<D>(&config, &config.db_path_for(D::NAME))?;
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
        let mut snapshot_seq = 0_i64;
        if <D::Domain as Domain>::SNAPSHOT_FORMAT != 0 {
            match load_snapshot::<D>(&store) {
                Ok(Some((l, seq))) => {
                    tracing::info!(seq, "state restored from a snapshot");
                    log = l;
                    last = seq;
                    snapshot_seq = seq;
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "ignoring the snapshot, replaying the whole log");
                }
            }
        }
        let mut chain_error: Option<String> = None;
        loop {
            let batch = store.ops_after::<Payload<D>>(last, 5_000)?;
            let Some(top) = batch.last().map(|o| o.seq) else {
                break;
            };
            for so in batch {
                match log.apply(so.op, Origin::Replica) {
                    Ok(_) => {}
                    Err(e @ (CoreError::ChainBroken(_) | CoreError::SealedForbidden(_))) => {
                        chain_error.get_or_insert_with(|| format!("seq {}: {e}", so.seq));
                    }
                    Err(e) => {
                        tracing::error!(seq = so.seq, error = %e, "skipping op that does not fold");
                    }
                }
            }
            last = top;
        }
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
        let mut options = options;
        if options.rotation.is_none() && config.backup_monthly > 0 {
            options.rotation = Some(crate::backup::RotationPolicy::new(
                config.backup_keep,
                config.backup_monthly,
            ));
        }
        let mut jobs = crate::jobs::builtin::<D>(&config);
        jobs.extend(options.jobs.iter().cloned());
        let names: std::collections::BTreeSet<&str> =
            jobs.iter().map(|j| j.name.as_str()).collect();
        anyhow::ensure!(names.len() == jobs.len(), "two jobs share a name");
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
            tier_limiter: TierLimiter::new(options.tier_budgets),
            options,
            metrics: Metrics::default(),
            jobs,
            job_stats: Mutex::new(BTreeMap::new()),
            outbox_wake: Arc::new(tokio::sync::Notify::new()),
            backup_pending: Mutex::new(None),
            snapshot_seq: AtomicI64::new(snapshot_seq),
            started_ms: now,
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

    /// Ingest ops pushed by a device: counts against the rolling daily budget. The caller's token is checked op by
    /// op: entity limits and the app's [`ServerApp::check_pushed_op`] policy (which kinds this token may produce).
    pub async fn ingest_pushed(
        &self,
        auth: &AuthInfo,
        raw_ops: Vec<Value>,
    ) -> ApiResult<IngestReport> {
        let inner = self.0.clone();
        let auth = auth.clone();
        tokio::task::spawn_blocking(move || inner.ingest_sync_as(raw_ops, true, Some(&auth)))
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

    /// Run a job by name once, now, and record the result (what the scheduler does at each tick; also for tests
    /// and operator tooling). Returns the job's own error.
    pub async fn run_job(&self, name: &str) -> anyhow::Result<()> {
        let job = self
            .0
            .jobs
            .iter()
            .find(|j| j.name == name)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no job named `{name}`"))?;
        let started = self.now();
        let t = std::time::Instant::now();
        let res = (job.run)(self.clone()).await;
        self.0.record_job(name, started, t.elapsed(), &res);
        res
    }

    /// What the scheduler knows about each job.
    pub fn job_stats(&self) -> BTreeMap<String, JobStat> {
        lock(&self.0.job_stats).clone()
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

    /// Whether the application encrypts the database file: `sqlcipher` when a key is configured (a build without
    /// SQLCipher refuses to open with one), else `plaintext`.
    pub fn at_rest(&self) -> &'static str {
        if self.config.key_file.is_some() || self.config.key_credential.is_some() {
            "sqlcipher"
        } else {
            "plaintext"
        }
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
        self.env_for(now, kit_registry::Actor::default())
    }

    fn env_for(&self, now: i64, actor: kit_registry::Actor) -> CtxEnv {
        CtxEnv {
            actor,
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
        self.publish_cursor();
        Ok(folded)
    }

    /// Tell SSE subscribers where the cursor is now.
    fn publish_cursor(&self) {
        let now_cursor = self.applied.load(Ordering::SeqCst);
        self.cursor_tx.send_if_modified(|c| {
            if *c == now_cursor {
                false
            } else {
                *c = now_cursor;
                true
            }
        });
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

    /// Run one command (see [`AppState::execute`]): the whole policy of the registry (scope, tier, capability,
    /// confirmation, entity scope, idempotency), then the read, prepare or commit path.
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
        let caller = auth.caller(ExecOpts {
            confirmed,
            has_idempotency_key: idem.is_some(),
        });
        let entity = input
            .get("entity_id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let res = self.execute_checked(def, &caller, auth, input, idem);
        let outcome = match &res {
            Ok(_) => "ok",
            Err(e) if e.status == axum::http::StatusCode::FORBIDDEN => "denied",
            Err(_) => "error",
        };
        self.metrics.inc(
            "kit_commands_total",
            "Commands run, by command, tier and outcome.",
            &[
                ("command", name),
                ("tier", def.tier.as_str()),
                ("outcome", outcome),
            ],
        );
        if self.options.access_log && def.tier != Tier::Read {
            let now = self.now();
            if let Err(e) = self.store.access_log_append(
                now,
                Some(auth.token_id),
                name,
                entity.as_deref(),
                outcome,
            ) {
                tracing::warn!(error = %e, "access log write failed");
            }
        }
        res
    }

    fn execute_checked(
        &self,
        def: &kit_registry::CommandDef<D::Domain, <D::Domain as CommandSet>::Ctx>,
        caller: &kit_registry::Caller,
        auth: &AuthInfo,
        input: Value,
        idem: Option<&str>,
    ) -> ApiResult<Executed> {
        let name = def.name;
        Registry::<D::Domain>::check_caller(def, caller)?;
        // a commit that consumes a confirmation names only its id: the entity is checked on the prepared input below
        if !def.consumes_confirmation {
            self.check_entities(def, caller, &input)?;
        }
        self.charge_tier(auth.token_id, def.tier)?;
        if def.tier == Tier::Prepare {
            return self.prepare(def, caller, auth, input);
        }
        if def.tier == Tier::Read || !def.is_mutation() {
            let log = self.read_log();
            let ctx = <D::Domain as CommandSet>::ctx_from_env(
                &log,
                self.env_for(self.now(), actor_of(auth)),
            );
            let mut out = Registry::<D::Domain>::dispatch(&log, &ctx, name, input)?;
            if !caller.entities.is_empty() {
                <D::Domain as CommandSet>::filter_output(name, &caller.entities, &mut out.output);
            }
            return Ok(Executed {
                output: out.output,
                ops_applied: vec![],
                cursor: self.applied.load(Ordering::SeqCst),
            });
        }

        let mut confirmation: Option<(String, Option<String>)> = None;
        // what the client sent: the idempotency record is about this, not about the prepared input merged into it
        let sent_hash = request_hash(name, &input);
        let input = if def.consumes_confirmation {
            let (merged, id, hash) = self.confirmation_input(name, &input)?;
            // the stored input names the entity the confirmation is about: the caller must be allowed to use it
            self.check_entities(def, caller, &merged)?;
            confirmation = Some((id, hash));
            merged
        } else {
            input
        };

        let _g = lock(&self.gate);
        self.catch_up_locked()?;
        self.ensure_room(1)?;
        let now = self.now();
        let hash = sent_hash;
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
            let ctx =
                <D::Domain as CommandSet>::ctx_from_env(&log, self.env_for(now, actor_of(auth)));
            Registry::<D::Domain>::dispatch(&log, &ctx, name, input)?
        };
        let effects = outcome.effects;
        let ops = self.seal_batch(outcome.ops);
        let sealed_any = ops.iter().any(|o| o.seal.is_some());
        let ids: Vec<String> = ops.iter().map(|o| o.id.to_string()).collect();
        let output = outcome.output;

        // 1. fold into memory through the undo log: a batch the domain refuses (or a chain that does not extend)
        //    fails here, before anything is stored, and leaves the state exactly as it was.
        let mut log = self.write_log();
        let mut cp = log.checkpoint();
        for op in &ops {
            if let Err(e) = log.apply_tracked(op.clone(), Origin::Server, &mut cp) {
                log.rollback(cp);
                return Err(e.into());
            }
        }
        // 2. persist ops, confirmation use, idempotency record and effects in one transaction
        let stored = self.store.write(|tx| {
            if let Some((id, hash)) = &confirmation {
                tx.confirmation_consume(id, name, hash.as_deref(), now)?;
            }
            let r = tx.append_ops(&ops)?;
            if let Some(key) = idem {
                let executed = Executed {
                    output: output.clone(),
                    ops_applied: ids.clone(),
                    cursor: r.cursor,
                };
                tx.idempotency_put(&IdempotencyEntry {
                    token_id: auth.token_id,
                    key: key.to_owned(),
                    request_hash: hash.clone(),
                    response: serde_json::to_string(&executed).unwrap_or_default(),
                    now,
                })?;
            }
            for e in &effects {
                tx.outbox_enqueue(e, now)?;
            }
            Ok::<_, kit_store::Error>(r)
        });
        let res = match stored {
            Ok(r) => r,
            Err(e) => {
                // 3. the database refused: take the batch back out of memory
                log.rollback(cp);
                return Err(e.into());
            }
        };
        drop(cp); // committed: keep the folded state
        let expected =
            self.applied.load(Ordering::SeqCst) + i64::try_from(res.accepted.len()).unwrap_or(0);
        drop(log);
        if res.cursor == expected {
            self.applied.store(res.cursor, Ordering::SeqCst);
            self.publish_cursor();
        } else {
            // another process wrote to the database in between: fold what we have not seen
            self.catch_up_locked()?;
        }
        self.metrics.add(
            "kit_ops_appended_total",
            "Ops appended by commands.",
            &[],
            res.accepted.len() as f64,
        );
        if !effects.is_empty() {
            self.outbox_wake.notify_one();
        }
        if sealed_any {
            self.backup_soon("sealed ops written");
        }
        Ok(Executed {
            output,
            ops_applied: ids,
            cursor: res.cursor,
        })
    }

    /// Entity scope of one call (see [`CommandSet::entity_access`]).
    fn check_entities(
        &self,
        def: &kit_registry::CommandDef<D::Domain, <D::Domain as CommandSet>::Ctx>,
        caller: &kit_registry::Caller,
        input: &Value,
    ) -> ApiResult<()> {
        if caller.entities.is_empty() {
            return Ok(());
        }
        let log = self.read_log();
        Registry::<D::Domain>::check_entity_in(&log, def, caller, input)?;
        Ok(())
    }

    /// The input of a commit command that consumes a confirmation: the prepared input plus the id, after checking
    /// that anything the caller sent besides the id is exactly what was prepared. Returns the merged input, the id
    /// and the hash to verify at consumption.
    fn confirmation_input(
        &self,
        command: &str,
        input: &Value,
    ) -> ApiResult<(Value, String, Option<String>)> {
        let bad =
            |m: &str| ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "bad_input", m);
        let obj = input
            .as_object()
            .ok_or_else(|| bad("the input must be a JSON object"))?;
        let id = obj
            .get("confirmation_id")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("`confirmation_id` is required"))?
            .to_owned();
        let conf = self
            .store
            .peek(&id)?
            .filter(|c| c.command == command)
            .ok_or_else(|| {
                ApiError::from(kit_store::Error::Confirmation(
                    kit_store::ConfirmError::NotFound,
                ))
            })?;
        let mut extra = obj.clone();
        extra.remove("confirmation_id");
        let hash = (!extra.is_empty()).then(|| input_hash(&Value::Object(extra)));
        let mut merged = conf.input.as_object().cloned().unwrap_or_default();
        merged.insert("confirmation_id".into(), Value::String(id.clone()));
        Ok((Value::Object(merged), id, hash))
    }

    /// Run a `Prepare` command: dispatch it, store the confirmation (ten minutes, bound to the input) and add
    /// it to the output; callers who cannot commit also get an `approval_url`.
    fn prepare(
        &self,
        def: &kit_registry::CommandDef<D::Domain, <D::Domain as CommandSet>::Ctx>,
        caller: &kit_registry::Caller,
        auth: &AuthInfo,
        input: Value,
    ) -> ApiResult<Executed> {
        let commit = def.prepares.ok_or_else(|| {
            ApiError::internal(&format!(
                "prepare command `{}` names no commit command",
                def.name
            ))
        })?;
        let now = self.now();
        let out = {
            let log = self.read_log();
            let ctx =
                <D::Domain as CommandSet>::ctx_from_env(&log, self.env_for(now, actor_of(auth)));
            Registry::<D::Domain>::dispatch(&log, &ctx, def.name, input.clone())?
        };
        if !out.ops.is_empty() {
            return Err(ApiError::internal(&format!(
                "prepare command `{}` produced ops; a prepare changes nothing",
                def.name
            )));
        }
        let id = (self.ids)().to_string();
        let conf = self.store.create(&NewConfirmation {
            id,
            command: commit.to_owned(),
            input_hash: input_hash(&input),
            input,
            preview: out.output.clone(),
            token_id: auth.token_id,
            now,
            ttl_ms: CONFIRMATION_TTL_MS,
        })?;
        let mut info = json!({
            "id": conf.id,
            "command": commit,
            "expires_at": conf.expires_at,
            "input_hash": conf.input_hash,
        });
        if !caller.can_commit {
            info["approval_url"] = Value::String(D::approval_url(
                &conf.id,
                self.config.public_https_url.as_deref(),
            ));
        }
        let output = match out.output {
            Value::Object(mut m) => {
                if !caller.can_commit {
                    m.insert("approval_url".into(), info["approval_url"].clone());
                    m.insert("expires_at".into(), json!(conf.expires_at));
                }
                m.insert("confirmation".into(), info);
                Value::Object(m)
            }
            other => json!({"preview": other, "confirmation": info}),
        };
        Ok(Executed {
            output,
            ops_applied: vec![],
            cursor: self.applied.load(Ordering::SeqCst),
        })
    }

    /// Per tier rate budget of the token (`429` with `Retry-After` when used up).
    pub fn charge_tier(&self, token_id: i64, tier: Tier) -> ApiResult<()> {
        self.tier_limiter
            .check(token_id, tier, self.now())
            .map_err(|wait| rate_limited(wait, "too many calls of this kind"))
    }

    /// The export budget of the token.
    pub fn charge_export(&self, token_id: i64) -> ApiResult<()> {
        self.tier_limiter
            .check_export(token_id, self.now())
            .map_err(|wait| rate_limited(wait, "exports are limited"))
    }

    /// Ask for a backup soon: coalesces every request inside the debounce window into one backup run by the
    /// `backup_soon` job (event driven backups after sealed facts).
    pub fn backup_soon(&self, reason: &str) {
        if self.config.no_backup {
            return;
        }
        let mut p = lock(&self.backup_pending);
        if p.is_none() {
            *p = Some((
                self.now() + self.options.backup_debounce_ms,
                reason.to_owned(),
            ));
        }
    }

    /// When the pending event driven backup is due, and why.
    pub fn backup_pending(&self) -> Option<(i64, String)> {
        lock(&self.backup_pending).clone()
    }

    /// Take the pending backup request if it is due (the job calls it).
    pub fn take_due_backup(&self) -> Option<String> {
        let mut p = lock(&self.backup_pending);
        match p.as_ref() {
            Some((due, _)) if *due <= self.now() => p.take().map(|(_, r)| r),
            _ => None,
        }
    }

    /// Write a snapshot of the folded state now (domains with `SNAPSHOT_FORMAT != 0`). Returns the cursor it covers.
    pub fn snapshot_now(&self) -> ApiResult<Option<i64>> {
        if <D::Domain as Domain>::SNAPSHOT_FORMAT == 0 {
            return Ok(None);
        }
        let _g = lock(&self.gate);
        self.catch_up_locked()?;
        let seq = self.applied.load(Ordering::SeqCst);
        let (bytes, head) = {
            let log = self.read_log();
            (log.snapshot()?, log.chain_head().clone())
        };
        self.store.put_snapshot(
            seq,
            &bytes,
            &SnapshotMeta {
                format: <D::Domain as Domain>::SNAPSHOT_FORMAT,
                created_at: self.now(),
                extra: json!({"chain_seq": head.seq, "chain_hash": head.hash}),
            },
        )?;
        self.store.snapshot_prune(3)?;
        self.snapshot_seq.store(seq, Ordering::SeqCst);
        Ok(Some(seq))
    }

    /// Write a snapshot when enough ops arrived since the last one.
    pub fn snapshot_if_due(&self) -> ApiResult<Option<i64>> {
        let since = self.applied.load(Ordering::SeqCst) - self.snapshot_seq.load(Ordering::SeqCst);
        if since >= i64::try_from(self.options.snapshot_every_ops).unwrap_or(i64::MAX) {
            self.snapshot_now()
        } else {
            Ok(None)
        }
    }

    /// Routine cleaning: expired idempotency keys, pairing codes, confirmations, executed effects.
    pub fn housekeeping(&self) -> ApiResult<()> {
        let now = self.now();
        self.store.purge_idempotency(now)?;
        self.store.trim_idempotency(IDEMPOTENCY_MAX_ROWS)?;
        self.store.purge_pairing(now)?;
        self.store.purge(now - DAY_MS)?;
        self.store.outbox_purge_done(now - 7 * DAY_MS)?;
        Ok(())
    }

    /// Set the gauges and render the Prometheus text.
    pub fn render_metrics(&self) -> String {
        let m = &self.metrics;
        m.set(
            "kit_ops",
            "Ops held in memory.",
            &[],
            self.read_log().op_count() as f64,
        );
        m.set(
            "kit_cursor",
            "Highest op sequence applied.",
            &[],
            self.applied.load(Ordering::SeqCst) as f64,
        );
        m.set(
            "kit_chain_seq",
            "Length of the sealed chain.",
            &[],
            self.read_log().chain_head().seq as f64,
        );
        m.set(
            "kit_fold_milliseconds",
            "Duration of the startup fold.",
            &[],
            self.fold_ms as f64,
        );
        m.set(
            "kit_uptime_seconds",
            "Seconds since the server opened its database.",
            &[],
            ((self.now() - self.started_ms) / 1000) as f64,
        );
        if let Ok(st) = self.store.outbox_stats() {
            for (state, n) in [
                ("pending", st.pending),
                ("done", st.done),
                ("dead", st.dead),
            ] {
                m.set(
                    "kit_outbox_rows",
                    "Outbox rows by state.",
                    &[("state", state)],
                    n as f64,
                );
            }
        }
        for (name, st) in lock(&self.job_stats).iter() {
            m.set(
                "kit_job_last_run_timestamp_seconds",
                "Start of the last run of a job.",
                &[("job", name)],
                st.last_run_ms.unwrap_or(0) as f64 / 1000.0,
            );
        }
        m.render()
    }

    /// Record the result of one job run (stats, metrics, log line).
    pub fn record_job(
        &self,
        name: &str,
        started_ms: i64,
        took: std::time::Duration,
        res: &anyhow::Result<()>,
    ) {
        let mut stats = lock(&self.job_stats);
        let st = stats.entry(name.to_owned()).or_default();
        st.runs += 1;
        st.last_run_ms = Some(started_ms);
        st.last_duration_ms = Some(u64::try_from(took.as_millis()).unwrap_or(u64::MAX));
        match res {
            Ok(()) => {
                st.last_ok = Some(true);
                st.last_error = None;
            }
            Err(e) => {
                st.failures += 1;
                st.last_ok = Some(false);
                st.last_error = Some(format!("{e:#}"));
            }
        }
        drop(stats);
        let outcome = if res.is_ok() { "ok" } else { "error" };
        self.metrics.inc(
            "kit_job_runs_total",
            "Scheduled job runs by outcome.",
            &[("job", name), ("outcome", outcome)],
        );
        match res {
            Ok(()) => tracing::debug!(
                job = name,
                ms = u64::try_from(took.as_millis()).unwrap_or(0),
                "job done"
            ),
            Err(e) => tracing::warn!(job = name, error = %format!("{e:#}"), "job failed"),
        }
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
        self.ingest_sync_as(raw_ops, budgeted, None)
    }

    /// [`Inner::ingest_sync`] on behalf of a token: every op must also pass the token's entity limit and
    /// [`ServerApp::check_pushed_op`] (`None` = the operator: import, CLI).
    pub fn ingest_sync_as(
        &self,
        raw_ops: Vec<Value>,
        budgeted: bool,
        caller: Option<&AuthInfo>,
    ) -> ApiResult<IngestReport> {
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
                        D::SEALED_REJECT_CODE,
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
                        if let Some(who) = caller
                            && let Err(e) = push_allowed::<D>(&log, &op, who)
                        {
                            reject(sid, e.code(), e.to_string());
                            continue;
                        }
                        if let Err(e) = <D::Domain as Domain>::validate(&log, &op, Origin::Client)
                            .and_then(|()| {
                                <D::Domain as Domain>::validate_op(log.state(), &op, OpClass::Draft)
                            })
                        {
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

/// The database options of an app: key from the configured file or credential, the app's migrations.
pub fn store_options<D: ServerApp>(config: &Config) -> anyhow::Result<StoreOptions> {
    use kit_store::KeySource;
    let source = match (&config.key_file, &config.key_credential) {
        (Some(f), _) => Some(KeySource::File(f.clone())),
        (None, Some(c)) => Some(KeySource::Credential(c.clone())),
        (None, None) => None,
    };
    let key = source
        .map(|s| kit_store::key::read_key(&s))
        .transpose()
        .map_err(|e| anyhow::anyhow!("reading the database key: {e}"))?;
    Ok(StoreOptions {
        key,
        app_migrations: D::store_migrations(),
    })
}

/// Open the database at `path` the way the server does (key, app migrations).
pub fn open_store<D: ServerApp>(config: &Config, path: &std::path::Path) -> anyhow::Result<Store> {
    use anyhow::Context;
    Store::open_with(path, &store_options::<D>(config)?).context("opening the database")
}

fn load_snapshot<D: ServerApp>(store: &Store) -> anyhow::Result<Option<(OpLog<D::Domain>, i64)>> {
    let Some(snap) = store.latest_snapshot()? else {
        return Ok(None);
    };
    if snap.meta.format != <D::Domain as Domain>::SNAPSHOT_FORMAT || snap.seq > store.cursor()? {
        return Ok(None);
    }
    // the snapshot must be anchored in this database: the sealed link it was taken at has to be there
    let seq = snap.meta.extra["chain_seq"].as_i64().unwrap_or(0);
    if seq > 0 {
        let want = snap.meta.extra["chain_hash"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let have: Option<String> = store.read(|c| {
            use rusqlite::OptionalExtension;
            Ok::<_, kit_store::Error>(
                c.query_row(
                    "SELECT seal_hash FROM ops WHERE seal_seq = ?1",
                    [seq],
                    |r| r.get(0),
                )
                .optional()?,
            )
        })?;
        if have.as_deref() != Some(want.as_str()) {
            anyhow::bail!("the snapshot does not match the sealed chain of this database");
        }
    }
    let log = OpLog::<D::Domain>::from_snapshot(&snap.bytes)?;
    Ok(Some((log, snap.seq)))
}

/// What a token may push: ops of its entities only (an op with no entity is refused to a limited token), then the
/// app's own policy per op kind.
fn push_allowed<D: ServerApp>(
    log: &OpLog<D::Domain>,
    op: &DOp<D>,
    who: &AuthInfo,
) -> Result<(), CoreError> {
    if !who.entities.is_empty() && !op.entity_id.is_some_and(|e| who.entities.contains(&e)) {
        return Err(CoreError::new(
            "forbidden_entity",
            "this token is limited to other entities than the one of this op",
        ));
    }
    D::check_pushed_op(log, op, who)
}

fn rate_limited(wait_s: u64, what: &str) -> ApiError {
    let mut e = ApiError::new(
        axum::http::StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        format!("{what}, retry in {wait_s}s"),
    );
    if let Ok(v) = axum::http::HeaderValue::from_str(&wait_s.max(1).to_string()) {
        e.headers.push((axum::http::header::RETRY_AFTER, v));
    }
    e
}

/// The principal handlers see (`OpCtx::actor`).
fn actor_of(auth: &AuthInfo) -> kit_registry::Actor {
    kit_registry::Actor {
        kind: auth.kind,
        token_id: auth.token_id,
    }
}

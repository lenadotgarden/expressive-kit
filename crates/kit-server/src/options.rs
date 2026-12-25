//! [`ServerBuilder`]: everything an app can change about the server besides the [`ServerApp`] constants.
//!
//! ```ignore
//! kit_server::ServerBuilder::<MyApp>::new()
//!     .embedded(web_assets)
//!     .authed_routes(|| Router::new().route("/ext/events", post(ingest)))
//!     .command(extra_clap_command(), |cfg, m| Box::pin(async move { Ok(()) }))
//!     .tier_budgets(TierBudgets::standard())
//!     .ready_check("rules", |app| Ok(()))
//!     .job(Job::every("poll", Duration::from_secs(600), |app| async move { Ok(()) }))
//!     .backup_policy(RotationPolicy::new(30, 12))
//!     .artifact_encryptor(Arc::new(MyAge))
//!     .redactor(my_redactor())
//!     .run()
//!     .await
//! ```

use crate::app::{AppState, Clock, IdGen, system_clock};
use crate::backup::{ArtifactEncryptor, RotationPolicy};
use crate::config::Config;
use crate::domain::ServerApp;
use crate::effects::BackoffPolicy;
use crate::redact::Redactor;
use crate::scheduler::Job;
use crate::web::EmbeddedGet;
use axum::Router;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// One rate budget: at most `limit` calls per `window_ms` per token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// Calls allowed per window.
    pub limit: u32,
    /// Window length (ms).
    pub window_ms: i64,
}

impl Budget {
    /// `n` calls per second.
    pub const fn per_second(n: u32) -> Self {
        Budget {
            limit: n,
            window_ms: 1_000,
        }
    }
    /// `n` calls per minute.
    pub const fn per_minute(n: u32) -> Self {
        Budget {
            limit: n,
            window_ms: 60_000,
        }
    }
}

/// Per tier rate budgets (per token), on top of the global per-token limiter. `None` = no extra limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TierBudgets {
    /// Read tier commands.
    pub read: Option<Budget>,
    /// Draft tier commands.
    pub draft: Option<Budget>,
    /// Prepare and commit tier commands together.
    pub prepare_commit: Option<Budget>,
    /// Admin and external tier commands.
    pub admin: Option<Budget>,
    /// `GET /export`.
    pub export: Option<Budget>,
}

impl TierBudgets {
    /// 20 reads per second, 5 drafts per second, 1 prepare or commit per second, 1 export per minute.
    pub const fn standard() -> Self {
        TierBudgets {
            read: Some(Budget::per_second(20)),
            draft: Some(Budget::per_second(5)),
            prepare_commit: Some(Budget::per_second(1)),
            admin: Some(Budget::per_second(5)),
            export: Some(Budget::per_minute(1)),
        }
    }
}

/// A readiness check: `Err(reason)` makes `GET /readyz` answer 503.
pub type ReadyFn<D> = fn(&AppState<D>) -> Result<(), String>;

/// Where an extra subcommand runs.
pub type ExtraRun =
    fn(Config, clap::ArgMatches) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send>>;

/// An extra CLI subcommand (`rules check`, `verify`, `fec`).
#[derive(Clone)]
pub struct ExtraCommand {
    /// The clap command (its name is the subcommand).
    pub command: clap::Command,
    /// What it does.
    pub run: ExtraRun,
}

/// Runtime options of the server, filled by [`ServerBuilder`].
pub struct ServerOptions<D: ServerApp> {
    /// The app's compiled in web files.
    pub embedded: Option<EmbeddedGet>,
    /// Routes behind authentication and the rate limiter (`/api/v1/ext/...`).
    pub authed_routes: Option<fn() -> Router<AppState<D>>>,
    /// Routes without bearer authentication (an ICS feed with its own token in the query string).
    pub public_routes: Option<fn() -> Router<AppState<D>>>,
    /// Extra CLI subcommands.
    pub commands: Vec<ExtraCommand>,
    /// Per tier rate budgets.
    pub tier_budgets: TierBudgets,
    /// Extra readiness checks (name and function).
    pub ready_checks: Vec<(&'static str, ReadyFn<D>)>,
    /// The app's recurring jobs.
    pub jobs: Vec<Job<D>>,
    /// Encrypts backup files after they were verified (age).
    pub encryptor: Option<Arc<dyn ArtifactEncryptor>>,
    /// Backup retention. Default: the newest `backup_keep` days, no monthly set.
    pub rotation: Option<RotationPolicy>,
    /// Log redaction hook, applied after the kit's token redaction.
    pub redactor: Option<Redactor>,
    /// Outbox retry schedule.
    pub backoff: BackoffPolicy,
    /// Coalescing window of `backup_soon` (ms).
    pub backup_debounce_ms: i64,
    /// Write every command call to the append-only `access_log`.
    pub access_log: bool,
    /// Take a snapshot after this many ops since the last one (domains with `SNAPSHOT_FORMAT != 0`).
    pub snapshot_every_ops: usize,
}

impl<D: ServerApp> Default for ServerOptions<D> {
    fn default() -> Self {
        ServerOptions {
            embedded: None,
            authed_routes: None,
            public_routes: None,
            commands: Vec::new(),
            tier_budgets: TierBudgets::default(),
            ready_checks: Vec::new(),
            jobs: Vec::new(),
            encryptor: None,
            rotation: None,
            redactor: None,
            backoff: BackoffPolicy::default(),
            backup_debounce_ms: 60_000,
            access_log: false,
            snapshot_every_ops: 5_000,
        }
    }
}

impl<D: ServerApp> Clone for ServerOptions<D> {
    fn clone(&self) -> Self {
        ServerOptions {
            embedded: self.embedded,
            authed_routes: self.authed_routes,
            public_routes: self.public_routes,
            commands: self.commands.clone(),
            tier_budgets: self.tier_budgets,
            ready_checks: self.ready_checks.clone(),
            jobs: self.jobs.clone(),
            encryptor: self.encryptor.clone(),
            rotation: self.rotation,
            redactor: self.redactor.clone(),
            backoff: self.backoff,
            backup_debounce_ms: self.backup_debounce_ms,
            access_log: self.access_log,
            snapshot_every_ops: self.snapshot_every_ops,
        }
    }
}

/// Builder of a server: collects [`ServerOptions`], then runs it or builds an [`AppState`] for tests.
pub struct ServerBuilder<D: ServerApp> {
    opts: ServerOptions<D>,
}

impl<D: ServerApp> Default for ServerBuilder<D> {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: ServerApp> ServerBuilder<D> {
    /// A builder with the defaults (what `cli::run` uses).
    pub fn new() -> Self {
        ServerBuilder {
            opts: ServerOptions::default(),
        }
    }

    /// The compiled in web files.
    pub fn embedded(mut self, e: Option<EmbeddedGet>) -> Self {
        self.opts.embedded = e;
        self
    }
    /// Extra routes behind authentication (bearer token, scope checks are the handler's job through
    /// `AuthInfo`).
    pub fn authed_routes(mut self, f: fn() -> Router<AppState<D>>) -> Self {
        self.opts.authed_routes = Some(f);
        self
    }
    /// Extra routes that do their own authentication.
    pub fn public_routes(mut self, f: fn() -> Router<AppState<D>>) -> Self {
        self.opts.public_routes = Some(f);
        self
    }
    /// Add a CLI subcommand.
    pub fn command(mut self, command: clap::Command, run: ExtraRun) -> Self {
        self.opts.commands.push(ExtraCommand { command, run });
        self
    }
    /// Per tier rate budgets.
    pub fn tier_budgets(mut self, b: TierBudgets) -> Self {
        self.opts.tier_budgets = b;
        self
    }
    /// A readiness check shown at `/readyz`.
    pub fn ready_check(mut self, name: &'static str, f: ReadyFn<D>) -> Self {
        self.opts.ready_checks.push((name, f));
        self
    }
    /// A recurring job.
    pub fn job(mut self, job: Job<D>) -> Self {
        self.opts.jobs.push(job);
        self
    }
    /// Encrypt verified backups with `e` (the plain file is removed after encryption).
    pub fn artifact_encryptor(mut self, e: Arc<dyn ArtifactEncryptor>) -> Self {
        self.opts.encryptor = Some(e);
        self
    }
    /// Backup retention policy.
    pub fn backup_policy(mut self, p: RotationPolicy) -> Self {
        self.opts.rotation = Some(p);
        self
    }
    /// Log redaction rules (the kit's own token redaction always applies).
    pub fn redactor(mut self, r: Redactor) -> Self {
        self.opts.redactor = Some(r);
        self
    }
    /// Outbox retry schedule.
    pub fn backoff(mut self, b: BackoffPolicy) -> Self {
        self.opts.backoff = b;
        self
    }
    /// Coalescing window of `backup_soon`.
    pub fn backup_debounce(mut self, d: std::time::Duration) -> Self {
        self.opts.backup_debounce_ms = i64::try_from(d.as_millis()).unwrap_or(i64::MAX);
        self
    }
    /// Record every command call in the append-only access log.
    pub fn access_log(mut self, on: bool) -> Self {
        self.opts.access_log = on;
        self
    }
    /// Snapshot cadence in ops.
    pub fn snapshot_every(mut self, ops: usize) -> Self {
        self.opts.snapshot_every_ops = ops.max(1);
        self
    }

    /// The collected options.
    pub fn options(self) -> ServerOptions<D> {
        self.opts
    }

    /// Open the application state (tests, embedding).
    pub fn open(self, config: Config, clock: Clock, ids: IdGen) -> anyhow::Result<AppState<D>> {
        AppState::open_with_options(config, clock, ids, self.opts)
    }

    /// Run the whole server binary: parse the command line, run the subcommand (the body of `main`).
    pub async fn run(self) -> anyhow::Result<()> {
        crate::cli::run_with::<D>(self.opts, std::env::args_os()).await
    }

    /// [`ServerBuilder::run`] with explicit arguments (tests).
    pub async fn run_from(
        self,
        args: impl IntoIterator<Item = std::ffi::OsString>,
    ) -> anyhow::Result<()> {
        crate::cli::run_with::<D>(self.opts, args).await
    }

    /// Open with the wall clock and random ids.
    pub fn open_default(self, config: Config) -> anyhow::Result<AppState<D>> {
        self.open(config, system_clock(), Arc::new(crate::app::new_id))
    }
}

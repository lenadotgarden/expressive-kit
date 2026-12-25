//! The command line: `serve` (default), `token`, `pair`, `backup`, `restore`, `export`, `import`, `openapi`,
//! `verify`, `healthcheck`. [`run`] is the whole `main` of an app's server binary.

use crate::api::{PAIR_TTL_ADMIN_MAX_S, export_doc};
use crate::app::{AppState, system_clock};
use crate::backup;
use crate::config::{Config, from_matches, options_as_args};
use crate::domain::{Payload, ServerApp};
use crate::options::ServerOptions;
use anyhow::{Context, Result, bail};
use clap::{Arg, ArgAction, Command};
use kit_registry::Scope;
use kit_store::Store;
use kit_store::tokens::{generate_pairing_code, generate_token, hash_token};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn fmt_ms(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(
        |_| ms.to_string(),
        |t| t.strftime("%Y-%m-%d %H:%M:%SZ").to_string(),
    )
}

/// Parse `read|write|admin`.
pub fn parse_scope(s: &str) -> Result<Scope> {
    Scope::parse(s).with_context(|| format!("unknown scope `{s}` (expected read, write or admin)"))
}

/// What `token create` was asked for.
#[derive(Debug, Clone)]
pub struct TokenRequest {
    /// Label.
    pub name: String,
    /// Scope.
    pub scope: Scope,
    /// Principal kind.
    pub kind: kit_registry::CallerKind,
    /// Commit right; `None` = humans may commit, agents and integrations may not.
    pub can_commit: Option<bool>,
    /// Entity limit.
    pub entities: Vec<String>,
    /// Integration capabilities.
    pub capabilities: Vec<String>,
    /// Lifetime in days.
    pub expires_in_days: Option<u32>,
    /// Address allow-list (IPs or CIDR blocks).
    pub ip_allowlist: Vec<String>,
}

impl TokenRequest {
    /// A plain human token with the scope, like before the token model grew.
    pub fn simple(name: &str, scope: Scope) -> Self {
        TokenRequest {
            name: name.to_owned(),
            scope,
            kind: kit_registry::CallerKind::Human,
            can_commit: None,
            entities: Vec::new(),
            capabilities: Vec::new(),
            expires_in_days: None,
            ip_allowlist: Vec::new(),
        }
    }
}

/// `token create`: prints the secret on stdout (once), details on stderr.
pub fn token_create<D: ServerApp>(cfg: &Config, name: &str, scope: Scope) -> Result<()> {
    token_create_with::<D>(cfg, &TokenRequest::simple(name, scope))
}

/// [`token_create`] with the whole token model.
pub fn token_create_with<D: ServerApp>(cfg: &Config, r: &TokenRequest) -> Result<()> {
    anyhow::ensure!(
        !r.name.trim().is_empty() && r.name.chars().count() <= 80,
        "name must be 1-80 characters"
    );
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    let secret = generate_token(D::TOKEN_PREFIX);
    let now = system_clock()();
    let mut t = kit_store::NewToken::human(r.name.trim(), r.scope, &hash_token(&secret), now);
    t.kind = r.kind;
    t.can_commit = r
        .can_commit
        .unwrap_or(r.kind == kit_registry::CallerKind::Human);
    t.entities.clone_from(&r.entities);
    t.capabilities.clone_from(&r.capabilities);
    t.ip_allowlist.clone_from(&r.ip_allowlist);
    t.expires_at = r.expires_in_days.map(|d| now + i64::from(d) * 86_400_000);
    let rec = store.create_token_with(&t)?;
    eprintln!(
        "token #{} `{}` ({}, {}, commit {}) created. It is shown only once; only its SHA-256 is stored.",
        rec.id,
        rec.name,
        rec.scope.as_str(),
        rec.kind.as_str(),
        if rec.can_commit { "allowed" } else { "denied" }
    );
    println!("{secret}");
    Ok(())
}

/// `token list`.
pub fn token_list<D: ServerApp>(cfg: &Config) -> Result<()> {
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    println!(
        "{:<4} {:<20} {:<6} {:<21} {:<21} STATUS",
        "ID", "NAME", "SCOPE", "CREATED", "LAST USED"
    );
    for t in store.list_tokens()? {
        println!(
            "{:<4} {:<20} {:<6} {:<21} {:<21} {}",
            t.id,
            t.name,
            t.scope.as_str(),
            fmt_ms(t.created_at),
            t.last_used_at.map_or_else(|| "never".to_owned(), fmt_ms),
            t.revoked_at
                .map_or_else(|| "active".to_owned(), |r| format!("revoked {}", fmt_ms(r)))
        );
    }
    Ok(())
}

/// `token revoke <id>`.
pub fn token_revoke<D: ServerApp>(cfg: &Config, id: i64) -> Result<()> {
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    if store.revoke_token(id, system_clock()())? {
        eprintln!("token #{id} revoked");
        Ok(())
    } else {
        bail!("no active token with id {id}")
    }
}

/// `pair`: create a one-time pairing code straight in the database (no token needed, the
/// operator owns the data directory). Prints the link on stdout.
pub fn pair<D: ServerApp>(cfg: &Config, ttl_seconds: u32, origin: Option<&str>) -> Result<()> {
    anyhow::ensure!(
        (1..=PAIR_TTL_ADMIN_MAX_S).contains(&ttl_seconds),
        "ttl must be between 1 and {PAIR_TTL_ADMIN_MAX_S} seconds"
    );
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    let now = system_clock()();
    let code = generate_pairing_code();
    // created_by 0: the operator, not a token
    store.create_pairing(
        &hash_token(&code),
        0,
        now,
        now + i64::from(ttl_seconds) * 1000,
    )?;
    eprintln!("valid for {ttl_seconds} s, single use; the new device gets a write token");
    match origin {
        Some(o) => println!("{}/#pair={code}", o.trim_end_matches('/')),
        None => println!("#pair={code}"),
    }
    Ok(())
}

/// `backup [--out file]`: a verified copy (integrity check) and rotation.
pub fn backup_now<D: ServerApp>(cfg: &Config, out: Option<&Path>) -> Result<()> {
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    let now = system_clock()();
    if let Some(p) = out {
        let r = store.backup_verified(p)?;
        println!(
            "{} ({} bytes, {} ops, {} sealed)",
            p.display(),
            r.bytes,
            r.ops,
            r.sealed
        );
    } else {
        let dir = cfg.backup_path();
        let p = dir.join(backup::backup_file_name(D::NAME, now));
        let r = store.backup_verified(&p)?;
        let (kept, pruned) = backup::rotate(&dir, D::NAME, cfg.backup_keep)?;
        println!(
            "{} ({} bytes, {} ops, {} sealed; {kept} kept, {pruned} pruned)",
            p.display(),
            r.bytes,
            r.ops,
            r.sealed
        );
    }
    Ok(())
}

/// `restore <file> [--force]`: replace the database with a verified backup. The server must be stopped.
pub fn restore<D: ServerApp>(cfg: &Config, file: &Path, force: bool) -> Result<()> {
    anyhow::ensure!(file.is_file(), "{} is not a file", file.display());
    std::fs::create_dir_all(&cfg.data_dir)?;
    let db = cfg.db_path_for(D::NAME);
    let staging = cfg.data_dir.join(format!("{}.db.restoring", D::NAME));
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", staging.display()));
    }
    std::fs::copy(file, &staging).with_context(|| format!("copying {}", file.display()))?;
    let ops = {
        let s = Store::open(&staging).context("the backup does not open cleanly")?;
        let n = s.op_count()?;
        s.quick_check()?;
        let chain = s
            .verify_chain::<Payload<D>>()
            .context("the sealed chain of the backup does not verify")?;
        eprintln!("sealed chain of the backup: {} links verified", chain.len);
        s.optimize()?;
        n
    };
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", staging.display()));
    }
    if db.exists() {
        if !force {
            let _ = std::fs::remove_file(&staging);
            bail!(
                "{} exists; pass --force to replace it (the old file is kept aside)",
                db.display()
            );
        }
        let aside = cfg
            .data_dir
            .join(format!("{}.db.pre-restore-{}", D::NAME, system_clock()()));
        std::fs::rename(&db, &aside)?;
        eprintln!("previous database kept as {}", aside.display());
    }
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", db.display()));
    }
    std::fs::rename(&staging, &db)?;
    println!("restored {ops} ops into {}", db.display());
    Ok(())
}

/// `export [--out file]`.
pub fn export<D: ServerApp>(cfg: &Config, out: Option<&Path>) -> Result<()> {
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    let device = store.meta_get("device_id")?.unwrap_or_default();
    let doc =
        export_doc::<D>(&store, &device, system_clock()()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let text = serde_json::to_string(&doc)?;
    match out {
        Some(p) => std::fs::write(p, text)?,
        None => println!("{text}"),
    }
    Ok(())
}

/// `import <file>`: ingest an export document (known ops are skipped).
pub async fn import<D: ServerApp>(cfg: &Config, file: &Path) -> Result<()> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&text)?;
    let ops = match doc {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(mut m) => match m.remove("ops") {
            Some(serde_json::Value::Array(a)) => a,
            _ => bail!("expected an export document with an `ops` array"),
        },
        _ => bail!("expected an export document with an `ops` array"),
    };
    let app = AppState::<D>::open(cfg.clone(), system_clock())?;
    let mut total = crate::app::IngestReport::default();
    for chunk in ops.chunks(crate::app::MAX_OPS_PER_CALL) {
        let r = app
            .ingest(chunk.to_vec())
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        total.accepted.extend(r.accepted);
        total.duplicates.extend(r.duplicates);
        total.rejected.extend(r.rejected);
        total.system_ops += r.system_ops;
        total.cursor = r.cursor;
    }
    println!(
        "imported: {} new, {} already known, {} rejected, {} system ops; cursor {}",
        total.accepted.len(),
        total.duplicates.len(),
        total.rejected.len(),
        total.system_ops,
        total.cursor
    );
    for r in total.rejected.iter().take(10) {
        eprintln!("rejected {:?}: {} ({})", r.id, r.code, r.reason);
    }
    Ok(())
}

/// `verify`: re-verify the database (integrity check and the sealed hash chain). Exit code 1 on failure.
pub fn verify<D: ServerApp>(cfg: &Config) -> Result<()> {
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    store.quick_check()?;
    let r = store
        .verify_chain::<Payload<D>>()
        .context("sealed chain verification failed")?;
    println!(
        "ok: {} ops, {} sealed links, head {}",
        store.op_count()?,
        r.len,
        r.head.hash
    );
    Ok(())
}

/// `healthcheck`: GET /healthz on the configured address (for container HEALTHCHECK).
pub async fn healthcheck(cfg: &Config, addr: Option<&str>) -> Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let target = addr.map_or_else(
        || {
            let l = cfg.listen.as_str();
            let (host, port) = l.rsplit_once(':').unwrap_or(("127.0.0.1", "3160"));
            let host = match host {
                "0.0.0.0" | "[::]" | "::" | "" => "127.0.0.1",
                h => h,
            };
            format!("{host}:{port}")
        },
        str::to_owned,
    );
    let work = async {
        let mut s = tokio::net::TcpStream::connect(&target).await?;
        s.write_all(
            format!("GET /healthz HTTP/1.1\r\nHost: {target}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&buf).into_owned())
    };
    let resp = tokio::time::timeout(Duration::from_secs(3), work)
        .await
        .map_err(|_| anyhow::anyhow!("healthcheck timed out ({target})"))??;
    if resp.starts_with("HTTP/1.1 200") {
        Ok(())
    } else {
        bail!(
            "unhealthy: {}",
            resp.lines().next().unwrap_or("no response")
        )
    }
}

fn init_logging<D: ServerApp>(json: bool, extra: Option<crate::redact::Redactor>) {
    use crate::redact::{RedactingWriter, Redactor, compose, redact_tokens};
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let prefix = D::TOKEN_PREFIX;
    let tokens: Redactor = std::sync::Arc::new(move |l: &str| redact_tokens(prefix, l));
    let mut rules = vec![tokens];
    rules.extend(extra);
    let writer = RedactingWriter::new(std::io::stderr, compose(rules));
    let b = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer);
    if json {
        let _ = b.json().try_init();
    } else {
        let _ = b.try_init();
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { () = ctrl_c => {}, () = term => {} }
}

/// Run the server until SIGINT/SIGTERM: router, reconciler, nightly backup, push scheduler, graceful
/// shutdown (idle keep-alive connections closed, running ones drained for 10 s, WAL checkpointed).
/// `embedded` is the app's compiled-in web files (`Assets::from_rust_embed`), if any.
pub async fn serve<D: ServerApp>(
    cfg: Config,
    embedded: Option<crate::web::EmbeddedGet>,
) -> Result<()> {
    let opts = ServerOptions {
        embedded,
        ..ServerOptions::default()
    };
    serve_with::<D>(cfg, opts).await
}

/// [`serve`] with the app's [`ServerOptions`].
pub async fn serve_with<D: ServerApp>(cfg: Config, opts: ServerOptions<D>) -> Result<()> {
    let embedded = opts.embedded;
    let app = AppState::<D>::open_with_options(
        cfg.clone(),
        system_clock(),
        std::sync::Arc::new(crate::app::new_id),
        opts,
    )?;
    let router = crate::build_router_with(app.clone(), embedded);
    let listener = tokio::net::TcpListener::bind(&cfg.listen)
        .await
        .with_context(|| format!("binding {}", cfg.listen))?;
    tracing::info!(
        listen = %listener.local_addr()?,
        version = env!("CARGO_PKG_VERSION"),
        data_dir = %cfg.data_dir.display(),
        web_dir = ?cfg.web_dir,
        ops = app.op_count(),
        "{}-server started",
        D::NAME
    );
    crate::jobs::startup_backup(&app).await;
    let jobs = crate::scheduler::spawn(&app);
    let pusher = app
        .0
        .vapid
        .is_some()
        .then(|| crate::push::spawn_scheduler(app.clone()));
    let signal_app = app.clone();
    crate::serve::serve(
        listener,
        router,
        async move {
            shutdown_signal().await;
            tracing::info!("shutting down");
            signal_app.begin_shutdown();
        },
        Duration::from_secs(10),
        crate::serve::HEADER_READ_TIMEOUT,
    )
    .await?;
    for j in jobs {
        j.abort();
    }
    if let Some(r) = pusher {
        r.abort();
    }
    if let Err(e) = app.blocking(|i| Ok(i.store().optimize()?)).await {
        tracing::warn!(error = %e, "could not checkpoint the database on shutdown");
    }
    tracing::info!("stopped");
    Ok(())
}

/// The `clap` command of an app's server binary.
pub fn command<D: ServerApp>() -> Command {
    command_with::<D>(&[])
}

/// [`command`] plus the app's extra subcommands.
pub fn command_with<D: ServerApp>(extra: &[crate::options::ExtraCommand]) -> Command {
    let name: &'static str = Box::leak(format!("{}-server", D::NAME).into_boxed_str());
    let mut cmd = Command::new(name)
        .version(env!("CARGO_PKG_VERSION"))
        .about(format!("{} backend: REST + OpenAPI, MCP, sync, backups, static web", D::TITLE))
        .args(options_as_args(D::ENV_PREFIX))
        .subcommand(Command::new("serve").about("Run the server (default)"))
        .subcommand(
            Command::new("token")
                .about("Manage API tokens")
                .subcommand_required(true)
                .subcommand(
                    Command::new("create")
                        .about("Create a token; the secret is printed once on stdout")
                        .arg(Arg::new("name").long("name").required(true))
                        .arg(Arg::new("scope").long("scope").default_value("write").help("read, write or admin"))
                        .arg(Arg::new("kind").long("kind").default_value("human").help("human, agent or integration"))
                        .arg(Arg::new("can-commit").long("can-commit").value_parser(clap::builder::BoolishValueParser::new()).help("may run commit tier commands (default: yes for humans, no otherwise)"))
                        .arg(Arg::new("entities").long("entities").value_delimiter(',').help("limit the token to these entity ids"))
                        .arg(Arg::new("capabilities").long("capabilities").value_delimiter(',').help("integration capabilities"))
                        .arg(Arg::new("expires-in-days").long("expires-in-days").value_parser(clap::value_parser!(u32)))
                        .arg(Arg::new("ip-allow").long("ip-allow").value_delimiter(',').help("allowed client addresses (IP or CIDR)")),
                )
                .subcommand(Command::new("list").about("List tokens"))
                .subcommand(
                    Command::new("revoke")
                        .about("Revoke a token by id")
                        .arg(Arg::new("id").required(true).value_parser(clap::value_parser!(i64))),
                ),
        )
        .subcommand(
            Command::new("pair")
                .about("Create a one-time pairing link for a new device (prints it on stdout)")
                .arg(Arg::new("ttl").long("ttl").default_value("300").value_parser(clap::value_parser!(u32)).help("Lifetime in seconds (max 86400)"))
                .arg(Arg::new("url").long("url").help("Public origin of the app, e.g. http://100.95.31.43:3170")),
        )
        .subcommand(
            Command::new("backup")
                .about("Write a verified backup now (VACUUM INTO + integrity check) and rotate old ones")
                .arg(Arg::new("out").long("out").value_parser(clap::value_parser!(PathBuf))),
        )
        .subcommand(
            Command::new("restore")
                .about("Replace the database with a verified backup (stop the server first)")
                .arg(Arg::new("file").required(true).value_parser(clap::value_parser!(PathBuf)))
                .arg(Arg::new("force").long("force").action(ArgAction::SetTrue)),
        )
        .subcommand(
            Command::new("export")
                .about("Export every op as JSON")
                .arg(Arg::new("out").long("out").value_parser(clap::value_parser!(PathBuf))),
        )
        .subcommand(
            Command::new("import")
                .about("Import ops from an export file (known ops are skipped)")
                .arg(Arg::new("file").required(true).value_parser(clap::value_parser!(PathBuf))),
        )
        .subcommand(Command::new("openapi").about("Print the OpenAPI 3.1 document"))
        .subcommand(Command::new("verify").about("Verify the database integrity and the sealed hash chain"))
        .subcommand(
            Command::new("healthcheck")
                .about("Exit 0 when the server answers /healthz (container HEALTHCHECK)")
                .arg(Arg::new("addr").long("addr").help("host:port to probe (default: the configured listen address)")),
        );
    for c in extra {
        cmd = cmd.subcommand(c.command.clone());
    }
    cmd
}

/// The whole `main` of an app's server binary: parse the command line, run the subcommand.
/// Call it from `#[tokio::main] async fn main()`.
pub async fn run<D: ServerApp>(embedded: Option<crate::web::EmbeddedGet>) -> Result<()> {
    run_from::<D>(embedded, std::env::args_os()).await
}

/// [`run`] with explicit arguments (tests).
pub async fn run_from<D: ServerApp>(
    embedded: Option<crate::web::EmbeddedGet>,
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Result<()> {
    let opts = ServerOptions {
        embedded,
        ..ServerOptions::default()
    };
    run_with::<D>(opts, args).await
}

/// [`run_from`] with the app's [`ServerOptions`] (what `ServerBuilder::run` calls).
pub async fn run_with<D: ServerApp>(
    opts: ServerOptions<D>,
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Result<()> {
    let m = command_with::<D>(&opts.commands).get_matches_from(args);
    let config = from_matches(&m).map_err(|e| anyhow::anyhow!(e))?;
    init_logging::<D>(config.log_json, opts.redactor.clone());
    match m.subcommand() {
        None | Some(("serve", _)) => serve_with::<D>(config, opts).await,
        Some(("token", t)) => match t.subcommand() {
            Some(("create", a)) => token_create_with::<D>(&config, &token_request(a)?),
            Some(("list", _)) => token_list::<D>(&config),
            Some(("revoke", a)) => {
                token_revoke::<D>(&config, *a.get_one::<i64>("id").unwrap_or(&0))
            }
            _ => Ok(()),
        },
        Some(("pair", a)) => pair::<D>(
            &config,
            *a.get_one::<u32>("ttl").unwrap_or(&300),
            a.get_one::<String>("url").map(String::as_str),
        ),
        Some(("backup", a)) => {
            backup_now::<D>(&config, a.get_one::<PathBuf>("out").map(PathBuf::as_path))
        }
        Some(("restore", a)) => restore::<D>(
            &config,
            a.get_one::<PathBuf>("file")
                .map_or(Path::new(""), PathBuf::as_path),
            a.get_flag("force"),
        ),
        Some(("export", a)) => {
            export::<D>(&config, a.get_one::<PathBuf>("out").map(PathBuf::as_path))
        }
        Some(("import", a)) => {
            import::<D>(
                &config,
                a.get_one::<PathBuf>("file")
                    .map_or(Path::new(""), PathBuf::as_path),
            )
            .await
        }
        Some(("openapi", _)) => {
            print!(
                "{}",
                crate::openapi::pretty::<D>(&kit_registry::Catalog::build::<D::Domain>())
            );
            Ok(())
        }
        Some(("verify", _)) => verify::<D>(&config),
        Some(("healthcheck", a)) => {
            healthcheck(&config, a.get_one::<String>("addr").map(String::as_str)).await
        }
        Some((other, sub)) => {
            let Some(c) = opts.commands.iter().find(|c| c.command.get_name() == other) else {
                bail!("unknown command `{other}`");
            };
            (c.run)(config, sub.clone()).await
        }
    }
}

fn token_request(a: &clap::ArgMatches) -> Result<TokenRequest> {
    let list = |k: &str| -> Vec<String> {
        a.get_many::<String>(k)
            .map(|v| v.cloned().collect())
            .unwrap_or_default()
    };
    let kind = a.get_one::<String>("kind").map_or("human", String::as_str);
    Ok(TokenRequest {
        name: a.get_one::<String>("name").cloned().unwrap_or_default(),
        scope: parse_scope(a.get_one::<String>("scope").map_or("write", String::as_str))?,
        kind: kit_registry::CallerKind::parse(kind).with_context(|| {
            format!("unknown kind `{kind}` (expected human, agent or integration)")
        })?,
        can_commit: a.get_one::<bool>("can-commit").copied(),
        entities: list("entities"),
        capabilities: list("capabilities"),
        expires_in_days: a.get_one::<u32>("expires-in-days").copied(),
        ip_allowlist: list("ip-allow"),
    })
}

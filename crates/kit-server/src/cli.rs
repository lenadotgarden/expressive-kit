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

/// `token update --name <n>`: change the capabilities of one active token in place (the secret does not change).
/// `add` are added to the current ones, `remove` are dropped. Writes an access log row (`token_update`).
pub fn token_update<D: ServerApp>(
    cfg: &Config,
    name: &str,
    add: &[String],
    remove: &[String],
) -> Result<()> {
    for c in add.iter().chain(remove) {
        anyhow::ensure!(
            !c.is_empty()
                && c.len() <= 40
                && c.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b":_-".contains(&b)),
            "a capability is 1-40 characters of a-z, 0-9, ':', '_' or '-'"
        );
    }
    let store = crate::app::open_store::<D>(cfg, &cfg.db_path_for(D::NAME))?;
    let mut hits: Vec<_> = store
        .list_tokens()?
        .into_iter()
        .filter(|t| t.revoked_at.is_none() && t.name == name)
        .collect();
    anyhow::ensure!(
        hits.len() == 1,
        "expected exactly one active token named `{name}`, found {}",
        hits.len()
    );
    let t = hits.remove(0);
    let mut caps = t.capabilities.clone();
    caps.retain(|c| !remove.contains(c));
    for c in add {
        if !caps.contains(c) {
            caps.push(c.clone());
        }
    }
    caps.sort();
    if !store.set_token_capabilities(t.id, &caps)? {
        bail!("token #{} vanished", t.id);
    }
    store.access_log_append(system_clock()(), Some(t.id), "token_update", None, "ok")?;
    eprintln!(
        "token #{} `{}` ({}) capabilities now: [{}]",
        t.id,
        t.name,
        t.kind.as_str(),
        caps.join(", ")
    );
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
/// What a restore is checked against besides the sealed chain (AUD-16: a backup can be an older one, a shorter one, or
/// one a person who only writes the offsite folder made).
#[derive(Debug, Clone, Default)]
pub struct RestoreOpts {
    /// Refuse a backup whose generation is lower (the operator noted the last one: the nightly job logs it).
    pub min_generation: Option<u64>,
    /// Refuse a backup whose sealed chain has fewer links.
    pub min_chain_len: Option<u64>,
    /// Secret that signs backup anchors (`backup-mac-key-file`): the MAC must be present and right.
    pub mac_key_file: Option<PathBuf>,
    /// Replace a database that holds more sealed links or a later generation than the backup.
    pub allow_rollback: bool,
    /// Revoke every token of the restored database (devices pair again): for a backup of uncertain provenance.
    pub revoke_tokens: bool,
}

/// `restore <file> [--force]` with the default checks (warnings only for what needs the operator's notes).
pub fn restore<D: ServerApp>(cfg: &Config, file: &Path, force: bool) -> Result<()> {
    restore_with::<D>(cfg, file, force, &RestoreOpts::default())
}

/// Parse the anchor stamped into a backup: `generation|chain_seq|chain_hash`.
fn parse_anchor(a: &str) -> Option<(u64, u64, String)> {
    let mut p = a.splitn(3, '|');
    Some((
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.to_owned(),
    ))
}

/// [`restore`] with the rollback, truncation and authenticity checks of [`RestoreOpts`].
pub fn restore_with<D: ServerApp>(
    cfg: &Config,
    file: &Path,
    force: bool,
    opts: &RestoreOpts,
) -> Result<()> {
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
        let generation = s
            .meta_get("backup_generation")?
            .and_then(|g| g.parse::<u64>().ok());
        let anchor = s.meta_get("backup_anchor")?;
        eprintln!(
            "backup generation {}; chain head {} ({} links)",
            generation.map_or("unknown (a backup of an older version)".to_owned(), |g| g
                .to_string()),
            chain.head.hash,
            chain.len
        );
        if let Some(min) = opts.min_generation {
            anyhow::ensure!(
                generation.is_some_and(|g| g >= min),
                "this backup is older than generation {min}: refusing a rollback"
            );
        }
        if let Some(min) = opts.min_chain_len {
            anyhow::ensure!(
                chain.len >= min,
                "the sealed chain of this backup has {} links, {min} expected: refusing a truncated backup",
                chain.len
            );
        }
        // the anchor says how long the chain was when the backup was made: a chain cut after that is a forgery
        match anchor.as_deref().and_then(parse_anchor) {
            Some((g, seq, hash)) => {
                anyhow::ensure!(
                    Some(g) == generation,
                    "the anchor and the generation of this backup disagree"
                );
                anyhow::ensure!(
                    chain.len >= seq,
                    "the sealed chain has {} links but the backup recorded {seq}: the backup was truncated",
                    chain.len
                );
                let have: Option<String> = s.read(|c| {
                    use rusqlite::OptionalExtension;
                    Ok::<_, kit_store::Error>(
                        c.query_row(
                            "SELECT seal_hash FROM ops WHERE seal_seq = ?1",
                            [i64::try_from(seq).unwrap_or(i64::MAX)],
                            |r| r.get(0),
                        )
                        .optional()?,
                    )
                })?;
                anyhow::ensure!(
                    seq == 0 || have.as_deref() == Some(hash.as_str()),
                    "the link {seq} of the chain is not the one the backup recorded: the backup was edited"
                );
            }
            None => eprintln!(
                "warning: this backup carries no anchor (written before backup generations): rollback and truncation cannot be detected"
            ),
        }
        let mac = s.meta_get("backup_mac")?.filter(|m| !m.is_empty());
        match (&opts.mac_key_file, mac, anchor) {
            (Some(f), Some(m), Some(a)) => {
                let key = std::fs::read(f).with_context(|| format!("reading {}", f.display()))?;
                anyhow::ensure!(
                    kit_store::tokens::hashes_equal(
                        &kit_store::tokens::hmac_sha256_hex(key.trim_ascii(), &a),
                        &m
                    ),
                    "the signature of this backup is wrong: it was not made by this server (or the key is not the right one)"
                );
                eprintln!("backup signature verified");
            }
            (Some(_), _, _) => {
                bail!("a MAC key was given but this backup is not signed: refusing it")
            }
            (None, Some(_), _) => {
                eprintln!("warning: this backup is signed; pass --mac-key-file to verify it");
            }
            (None, None, _) => eprintln!(
                "warning: this backup is not signed (no backup-mac-key-file was set where it was made): its origin is not authenticated"
            ),
        }
        if opts.revoke_tokens {
            let k = s.revoke_all_tokens(system_clock()())?;
            eprintln!("{k} tokens revoked: pair the devices again");
        }
        s.optimize()?;
        (n, generation, chain.len)
    };
    let (ops, generation, chain_len) = ops;
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", staging.display()));
    }
    if db.exists()
        && !opts.allow_rollback
        && let Ok(old) = crate::app::open_store::<D>(cfg, &db)
    {
        {
            let old_gen = old
                .meta_get("backup_generation")
                .ok()
                .flatten()
                .and_then(|g| g.parse::<u64>().ok());
            let old_len = old.verify_chain::<Payload<D>>().map(|c| c.len).ok();
            if old_len.is_some_and(|o| chain_len < o)
                || old_gen.zip(generation).is_some_and(|(o, n)| n < o)
            {
                let _ = std::fs::remove_file(&staging);
                bail!(
                    "the database in place is further on than this backup (chain {old_len:?} links, generation {old_gen:?}): restoring would roll the books back; pass --allow-rollback if that is the intent"
                );
            }
        }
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

/// Whether a `host:port` listen address is a loopback one.
fn listens_on_loopback(listen: &str) -> bool {
    listen.parse::<std::net::SocketAddr>().map_or_else(
        |_| listen.starts_with("localhost:"),
        |a| a.ip().is_loopback(),
    )
}

fn init_logging<D: ServerApp>(json: bool, extra: Option<crate::redact::Redactor>) {
    use crate::redact::{RedactingWriter, Redactor, compose, redact_tokens};
    let mut filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // The MCP and HTTP libraries log whole requests and results (invoice text, amounts, names) at TRACE: whatever
    // RUST_LOG says for everything else, they stay at info. `RUST_LOG=rmcp=trace` is not honoured either; a person
    // debugging the transport edits this line.
    for t in ["rmcp=info", "hyper=info", "hyper_util=info", "h2=info"] {
        if let Ok(d) = t.parse() {
            filter = filter.add_directive(d);
        }
    }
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
    anyhow::ensure!(
        !cfg.allowed_hosts.iter().all(|h| h.trim().is_empty()) || listens_on_loopback(&cfg.listen),
        "refusing to listen on {} without an allowed host list ({}_ALLOWED_HOSTS): name the Host values clients use",
        cfg.listen,
        D::ENV_PREFIX
    );
    if app.0.at_rest() == "plaintext" {
        tracing::warn!(
            "the database is not encrypted by the application (no SQLCipher key): its protection is the host disk encryption and file permissions"
        );
    }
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
                    Command::new("update")
                        .about("Change the capabilities of an active token in place (its secret stays)")
                        .arg(Arg::new("name").long("name").required(true))
                        .arg(Arg::new("capability").long("capability").value_delimiter(',').help("capability to add"))
                        .arg(Arg::new("remove-capability").long("remove-capability").value_delimiter(',').help("capability to remove")),
                )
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
                .arg(Arg::new("force").long("force").action(ArgAction::SetTrue))
                .arg(Arg::new("min-generation").long("min-generation").value_parser(clap::value_parser!(u64)).help("refuse a backup of a lower generation"))
                .arg(Arg::new("min-chain").long("min-chain").value_parser(clap::value_parser!(u64)).help("refuse a backup whose sealed chain is shorter"))
                .arg(Arg::new("mac-key-file").long("mac-key-file").value_parser(clap::value_parser!(PathBuf)).help("verify the signature of the backup anchor"))
                .arg(Arg::new("allow-rollback").long("allow-rollback").action(ArgAction::SetTrue).help("replace a database that is further on than the backup"))
                .arg(Arg::new("revoke-tokens").long("revoke-tokens").action(ArgAction::SetTrue).help("revoke every token of the restored database")),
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
            Some(("update", a)) => {
                let list = |k: &str| -> Vec<String> {
                    a.get_many::<String>(k)
                        .map(|v| v.cloned().collect())
                        .unwrap_or_default()
                };
                let name = a.get_one::<String>("name").cloned().unwrap_or_default();
                token_update::<D>(
                    &config,
                    &name,
                    &list("capability"),
                    &list("remove-capability"),
                )
            }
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
        Some(("restore", a)) => restore_with::<D>(
            &config,
            a.get_one::<PathBuf>("file")
                .map_or(Path::new(""), PathBuf::as_path),
            a.get_flag("force"),
            &RestoreOpts {
                min_generation: a.get_one::<u64>("min-generation").copied(),
                min_chain_len: a.get_one::<u64>("min-chain").copied(),
                mac_key_file: a.get_one::<PathBuf>("mac-key-file").cloned(),
                allow_rollback: a.get_flag("allow-rollback"),
                revoke_tokens: a.get_flag("revoke-tokens"),
            },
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

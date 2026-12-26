//! Configuration: flags and `<PREFIX>_*` environment variables (precedence: flag, env, default).
//!
//! Lilac declared these with `clap` derive and literal `LILAC_*` names. A shared crate cannot know the
//! app's prefix at compile time, so the options are a table: [`OPTIONS`] feeds both the command line
//! ([`options_as_args`]) and the environment ([`Config::from_env`]) with the same names and help texts.

use std::path::PathBuf;

/// Server configuration.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)] // one switch per flag
pub struct Config {
    /// Directory holding `<name>.db` (created if missing).
    pub data_dir: PathBuf,
    /// Address to listen on.
    pub listen: String,
    /// IANA time zone used to compute "today" for commands.
    pub timezone: String,
    /// Directory of the built web app to serve (SPA fallback to index.html).
    pub web_dir: Option<PathBuf>,
    /// Directory of nightly backups (default `<data-dir>/backups`).
    pub backup_dir: Option<PathBuf>,
    /// Number of backups to keep.
    pub backup_keep: usize,
    /// Local hour (0-23, in the configured time zone) of the nightly backup.
    pub backup_hour: i8,
    /// Disable the nightly backup task.
    pub no_backup: bool,
    /// Allowed CORS origins. Empty = CORS closed (the native shell origin `tauri://localhost` is always allowed).
    pub cors_origins: Vec<String>,
    /// Emit logs as JSON lines.
    pub log_json: bool,
    /// Admin token created (hashed) at startup, for container deployments (at least 32 characters).
    pub bootstrap_token: Option<String>,
    /// Sustained requests per second allowed per token.
    pub rate_per_second: u64,
    /// Burst size of the per-token rate limit.
    pub rate_burst: u32,
    /// Most ops the database may hold; writes and pushes beyond it fail with 507.
    pub max_ops: usize,
    /// Most new ops `sync/push` accepts per rolling 24 hours (all tokens together).
    pub max_push_ops_per_day: usize,
    /// Failed authentications one client address may make per minute before it is blocked.
    pub auth_fails_per_minute: u32,
    /// Turn the Web Push endpoints and the notification scheduler off.
    pub no_push: bool,
    /// Contact sent to push services in the VAPID claims (`mailto:` or `https:`).
    pub push_contact: String,
    /// Seconds between two passes of the notification scheduler.
    pub push_tick_seconds: u64,
    /// Accept any push endpoint URL (tests only: by default only the browsers' https push services).
    pub push_allow_any_endpoint: bool,
    /// Host header allow-list (DNS rebinding guard). Empty = loopback names only (`127.0.0.1`, `localhost`, `[::1]`). Applies to every route except `/healthz`.
    pub allowed_hosts: Vec<String>,
    /// The https address of this same server, advertised in `GET /api/v1/meta`.
    pub public_https_url: Option<String>,
    /// File holding the SQLCipher key (64 hex characters). Needs a build with the `sqlcipher` feature.
    pub key_file: Option<PathBuf>,
    /// File holding the secret that signs the anchor stamped into every backup (`backup-mac-key-file`).
    pub backup_mac_key_file: Option<PathBuf>,
    /// Name of a systemd credential holding the SQLCipher key (`$CREDENTIALS_DIRECTORY/<name>`).
    pub key_credential: Option<String>,
    /// Months of backups to keep one of (0 = only the newest `backup-keep`).
    pub backup_monthly: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("./data"),
            listen: "127.0.0.1:3160".into(),
            timezone: "Europe/Paris".into(),
            web_dir: None,
            backup_dir: None,
            backup_keep: 30,
            backup_hour: 3,
            no_backup: false,
            cors_origins: Vec::new(),
            log_json: false,
            bootstrap_token: None,
            rate_per_second: 50,
            rate_burst: 200,
            max_ops: 5_000_000,
            max_push_ops_per_day: 200_000,
            auth_fails_per_minute: 30,
            allowed_hosts: Vec::new(),
            public_https_url: None,
            key_file: None,
            backup_mac_key_file: None,
            key_credential: None,
            backup_monthly: 0,
            no_push: false,
            push_contact: "mailto:admin@example.invalid".into(),
            push_tick_seconds: 60,
            push_allow_any_endpoint: false,
        }
    }
}

/// How an option is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One value.
    Value,
    /// Boolean switch (flag present, or env var `1/true/yes/on`).
    Switch,
    /// Comma separated list.
    List,
    /// Secret value (never echoed in `--help`).
    Secret,
}

/// One configuration option.
#[derive(Debug, Clone, Copy)]
pub struct Opt {
    /// Flag name without dashes (`data-dir`), also the id in lookups.
    pub name: &'static str,
    /// Environment suffix (`DATA_DIR`), prefixed by the app (`TULIP_DATA_DIR`).
    pub env: &'static str,
    /// How it is read.
    pub kind: Kind,
    /// Help text.
    pub help: &'static str,
}

/// Every option, in help order.
pub const OPTIONS: &[Opt] = &[
    Opt {
        name: "data-dir",
        env: "DATA_DIR",
        kind: Kind::Value,
        help: "Directory holding the database (created if missing) [default: ./data]",
    },
    Opt {
        name: "listen",
        env: "LISTEN",
        kind: Kind::Value,
        help: "Address to listen on [default: 127.0.0.1:3160]",
    },
    Opt {
        name: "timezone",
        env: "TIMEZONE",
        kind: Kind::Value,
        help: "IANA time zone used to compute 'today' for commands [default: Europe/Paris]",
    },
    Opt {
        name: "web-dir",
        env: "WEB_DIR",
        kind: Kind::Value,
        help: "Directory of the built web app to serve (SPA fallback to index.html)",
    },
    Opt {
        name: "backup-dir",
        env: "BACKUP_DIR",
        kind: Kind::Value,
        help: "Directory of nightly backups [default: <data-dir>/backups]",
    },
    Opt {
        name: "backup-keep",
        env: "BACKUP_KEEP",
        kind: Kind::Value,
        help: "Number of backups to keep [default: 30]",
    },
    Opt {
        name: "backup-hour",
        env: "BACKUP_HOUR",
        kind: Kind::Value,
        help: "Local hour (0-23) of the nightly backup [default: 3]",
    },
    Opt {
        name: "no-backup",
        env: "NO_BACKUP",
        kind: Kind::Switch,
        help: "Disable the nightly backup task",
    },
    Opt {
        name: "cors-origins",
        env: "CORS_ORIGINS",
        kind: Kind::List,
        help: "Allowed CORS origins (comma separated). Empty = CORS closed",
    },
    Opt {
        name: "log-json",
        env: "LOG_JSON",
        kind: Kind::Switch,
        help: "Emit logs as JSON lines",
    },
    Opt {
        name: "bootstrap-token",
        env: "BOOTSTRAP_TOKEN",
        kind: Kind::Secret,
        help: "Admin token created (hashed) at startup, at least 32 characters",
    },
    Opt {
        name: "rate-per-second",
        env: "RATE_PER_SECOND",
        kind: Kind::Value,
        help: "Sustained requests per second per token [default: 50]",
    },
    Opt {
        name: "rate-burst",
        env: "RATE_BURST",
        kind: Kind::Value,
        help: "Burst size of the per-token rate limit [default: 200]",
    },
    Opt {
        name: "max-ops",
        env: "MAX_OPS",
        kind: Kind::Value,
        help: "Most ops the database may hold (507 beyond) [default: 5000000]",
    },
    Opt {
        name: "max-push-ops-per-day",
        env: "MAX_PUSH_OPS_PER_DAY",
        kind: Kind::Value,
        help: "Most new ops sync/push accepts per rolling 24 h [default: 200000]",
    },
    Opt {
        name: "auth-fails-per-minute",
        env: "AUTH_FAILS_PER_MINUTE",
        kind: Kind::Value,
        help: "Failed authentications per client address per minute before it is blocked [default: 30]",
    },
    Opt {
        name: "no-push",
        env: "NO_PUSH",
        kind: Kind::Switch,
        help: "Turn Web Push and the notification scheduler off",
    },
    Opt {
        name: "push-contact",
        env: "PUSH_CONTACT",
        kind: Kind::Value,
        help: "VAPID contact (mailto: or https:)",
    },
    Opt {
        name: "push-tick-seconds",
        env: "PUSH_TICK_SECONDS",
        kind: Kind::Value,
        help: "Seconds between two scheduler passes [default: 60]",
    },
    Opt {
        name: "push-allow-any-endpoint",
        env: "PUSH_ALLOW_ANY_ENDPOINT",
        kind: Kind::Switch,
        help: "Accept any push endpoint URL (tests only)",
    },
    Opt {
        name: "allowed-hosts",
        env: "ALLOWED_HOSTS",
        kind: Kind::List,
        help: "Host header allow-list (comma separated). Empty = any Host",
    },
    Opt {
        name: "public-https-url",
        env: "PUBLIC_HTTPS_URL",
        kind: Kind::Value,
        help: "The https address of this same server, advertised in /api/v1/meta",
    },
    Opt {
        name: "key-file",
        env: "KEY_FILE",
        kind: Kind::Value,
        help: "File holding the SQLCipher key, 64 hex characters (sqlcipher builds)",
    },
    Opt {
        name: "backup-mac-key-file",
        env: "BACKUP_MAC_KEY_FILE",
        kind: Kind::Value,
        help: "File holding a secret that signs each backup's anchor (generation, sealed chain head); restore --mac-key-file verifies it",
    },
    Opt {
        name: "key-credential",
        env: "KEY_CREDENTIAL",
        kind: Kind::Value,
        help: "Name of the systemd credential holding the SQLCipher key (sqlcipher builds)",
    },
    Opt {
        name: "backup-monthly",
        env: "BACKUP_MONTHLY",
        kind: Kind::Value,
        help: "Months of backups to keep one of, besides the newest --backup-keep [default: 0]",
    },
];

fn truthy(v: &str) -> bool {
    matches!(
        v.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on" | "y" | "t"
    )
}

fn list(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Config {
    /// Read from the environment variables `<prefix>_<NAME>` only.
    pub fn from_env(prefix: &str) -> Result<Self, String> {
        Self::from_lookup(|o| std::env::var(format!("{prefix}_{}", o.env)).ok())
    }

    /// Build from any source of option values (`lookup` returns the raw string of an option; for switches
    /// any value is parsed as a boolean). The command line uses it with `flag value, else env value`.
    pub fn from_lookup(lookup: impl Fn(&Opt) -> Option<String>) -> Result<Self, String> {
        let mut c = Config::default();
        for o in OPTIONS {
            let Some(raw) = lookup(o) else { continue };
            let bad = |what: &str| format!("--{} / {}: {what} (got `{raw}`)", o.name, o.env);
            match o.name {
                "data-dir" => c.data_dir = PathBuf::from(&raw),
                "listen" => c.listen.clone_from(&raw),
                "timezone" => c.timezone.clone_from(&raw),
                "web-dir" => {
                    c.web_dir = Some(PathBuf::from(&raw)).filter(|p| !p.as_os_str().is_empty());
                }
                "backup-dir" => {
                    c.backup_dir = Some(PathBuf::from(&raw)).filter(|p| !p.as_os_str().is_empty());
                }
                "backup-keep" => {
                    c.backup_keep = raw.parse().map_err(|_| bad("expected a number"))?;
                }
                "backup-hour" => c.backup_hour = raw.parse().map_err(|_| bad("expected 0-23"))?,
                "no-backup" => c.no_backup = truthy(&raw),
                "cors-origins" => c.cors_origins = list(&raw),
                "log-json" => c.log_json = truthy(&raw),
                "bootstrap-token" => {
                    c.bootstrap_token = Some(raw.clone()).filter(|s| !s.is_empty());
                }
                "rate-per-second" => {
                    c.rate_per_second = raw.parse().map_err(|_| bad("expected a number"))?;
                }
                "rate-burst" => c.rate_burst = raw.parse().map_err(|_| bad("expected a number"))?,
                "max-ops" => c.max_ops = raw.parse().map_err(|_| bad("expected a number"))?,
                "max-push-ops-per-day" => {
                    c.max_push_ops_per_day = raw.parse().map_err(|_| bad("expected a number"))?;
                }
                "auth-fails-per-minute" => {
                    c.auth_fails_per_minute = raw.parse().map_err(|_| bad("expected a number"))?;
                }
                "no-push" => c.no_push = truthy(&raw),
                "push-contact" => c.push_contact.clone_from(&raw),
                "push-tick-seconds" => {
                    c.push_tick_seconds = raw.parse().map_err(|_| bad("expected a number"))?;
                }
                "push-allow-any-endpoint" => c.push_allow_any_endpoint = truthy(&raw),
                "allowed-hosts" => c.allowed_hosts = list(&raw),
                "public-https-url" => {
                    c.public_https_url = Some(raw.clone()).filter(|s| !s.is_empty());
                }
                "key-file" => {
                    c.key_file = Some(PathBuf::from(&raw)).filter(|p| !p.as_os_str().is_empty());
                }
                "backup-mac-key-file" => {
                    c.backup_mac_key_file =
                        Some(PathBuf::from(&raw)).filter(|p| !p.as_os_str().is_empty());
                }
                "key-credential" => {
                    c.key_credential = Some(raw.clone()).filter(|s| !s.is_empty());
                }
                "backup-monthly" => {
                    c.backup_monthly = raw.parse().map_err(|_| bad("expected a number"))?;
                }
                _ => {}
            }
        }
        Ok(c)
    }

    /// Path of the SQLite file for the app called `name`.
    pub fn db_path_for(&self, name: &str) -> PathBuf {
        self.data_dir.join(format!("{name}.db"))
    }

    /// Where backups go.
    pub fn backup_path(&self) -> PathBuf {
        self.backup_dir
            .clone()
            .unwrap_or_else(|| self.data_dir.join("backups"))
    }
}

/// The options as `clap` arguments, with env names prefixed by `prefix` (the strings are leaked once:
/// the command line is built once per process).
pub fn options_as_args(prefix: &str) -> Vec<clap::Arg> {
    OPTIONS
        .iter()
        .map(|o| {
            let env: &'static str = Box::leak(format!("{prefix}_{}", o.env).into_boxed_str());
            let mut a = clap::Arg::new(o.name)
                .long(o.name)
                .help(o.help)
                .global(true)
                .env(env);
            match o.kind {
                Kind::Switch => {
                    a = a
                        .action(clap::ArgAction::SetTrue)
                        .value_parser(clap::builder::FalseyValueParser::new());
                }
                Kind::Secret => a = a.hide_env_values(true),
                Kind::List => a = a.value_delimiter(','),
                Kind::Value => {}
            }
            a
        })
        .collect()
}

/// Build a [`Config`] from parsed arguments (`clap` already merged flags and env).
pub fn from_matches(m: &clap::ArgMatches) -> Result<Config, String> {
    Config::from_lookup(|o| match o.kind {
        Kind::Switch => m.get_flag(o.name).then(|| "1".to_owned()),
        Kind::List => m
            .get_many::<String>(o.name)
            .map(|v| v.cloned().collect::<Vec<_>>().join(",")),
        _ => m.get_one::<String>(o.name).cloned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<Config, String> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(|o| m.get(o.env).cloned())
    }

    #[test]
    fn defaults_match_lilac() {
        let c = cfg(&[]).unwrap();
        assert_eq!(c.listen, "127.0.0.1:3160");
        assert_eq!((c.rate_per_second, c.rate_burst), (50, 200));
        assert_eq!(c.max_ops, 5_000_000);
        assert_eq!(c.auth_fails_per_minute, 30);
    }

    #[test]
    fn values_lists_switches_and_errors() {
        let c = cfg(&[
            ("LISTEN", "0.0.0.0:9"),
            ("ALLOWED_HOSTS", "a.ts.net, 127.0.0.1:9 ,"),
            ("NO_PUSH", "true"),
            ("NO_BACKUP", "0"),
            ("BACKUP_HOUR", "4"),
        ])
        .unwrap();
        assert_eq!(c.listen, "0.0.0.0:9");
        assert_eq!(c.allowed_hosts, vec!["a.ts.net", "127.0.0.1:9"]);
        assert!(c.no_push && !c.no_backup);
        assert_eq!(c.backup_hour, 4);
        assert!(
            cfg(&[("RATE_BURST", "lots")])
                .unwrap_err()
                .contains("rate-burst")
        );
    }

    #[test]
    fn every_option_is_handled_by_the_loader() {
        // a typo in OPTIONS or in the match would silently drop an option
        for o in OPTIONS {
            let v = match o.kind {
                Kind::Switch => "1",
                Kind::List => "x",
                _ if o.name.contains("rate")
                    || o.name.contains("max")
                    || o.name.contains("keep")
                    || o.name.contains("monthly")
                    || o.name.contains("hour")
                    || o.name.contains("seconds")
                    || o.name.contains("fails") =>
                {
                    "7"
                }
                _ => "x",
            };
            let base = Config::default();
            let c = cfg(&[(o.env, v)]).unwrap();
            let changed = format!("{c:?}") != format!("{base:?}");
            assert!(changed, "option {} is not read", o.name);
        }
    }

    #[test]
    fn clap_builds_with_a_prefix() {
        let cmd = clap::Command::new("x").args(options_as_args("DEMO"));
        let m = cmd
            .try_get_matches_from(["x", "--listen", "1.2.3.4:5", "--no-push"])
            .unwrap();
        let c = from_matches(&m).unwrap();
        assert_eq!(c.listen, "1.2.3.4:5");
        assert!(c.no_push);
    }
}

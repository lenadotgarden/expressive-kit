//! The kit's own scheduled jobs. Registered by `AppState::open`; an app adds its own next to them.
//!
//! | name | when | what |
//! | --- | --- | --- |
//! | `reconcile` | every 2 s | fold ops another process wrote to the database (CLI import, restore tooling) |
//! | `housekeeping` | every minute | expired idempotency keys, pairing codes, confirmations, executed outbox rows |
//! | `outbox` | every 5 s and when a command queued effects | run due side effects with retry and backoff |
//! | `backup_soon` | every 5 s | run the event driven backup once its debounce window elapsed |
//! | `backup_nightly` | cron at the configured hour (server time zone) | verified backup and rotation |
//! | `snapshot` | every 5 minutes | write a snapshot when enough ops arrived (domains with snapshots) |

use crate::app::AppState;
use crate::backup;
use crate::config::Config;
use crate::domain::ServerApp;
use crate::effects::run_outbox;
use crate::scheduler::{Job, Schedule};
use kit_oplog::Domain;
use std::time::Duration;

/// The kit's jobs for this configuration.
pub fn builtin<D: ServerApp>(cfg: &Config) -> Vec<Job<D>> {
    let mut jobs = vec![
        Job::every(
            "reconcile",
            Duration::from_secs(2),
            |app: AppState<D>| async move {
                let before = app.cursor();
                let seen = app
                    .blocking(|i| Ok(i.store().cursor()?))
                    .await
                    .unwrap_or(before);
                if seen != before {
                    app.catch_up().await.map_err(|e| anyhow::anyhow!("{e}"))?;
                }
                Ok(())
            },
        ),
        Job::every(
            "housekeeping",
            Duration::from_secs(60),
            |app: AppState<D>| async move {
                app.blocking(crate::app::Inner::housekeeping)
                    .await
                    .map_err(|e| anyhow::anyhow!("{e}"))
            },
        ),
    ];
    let mut outbox = Job::every(
        "outbox",
        Duration::from_secs(5),
        |app: AppState<D>| async move {
            run_outbox(&app)
                .await
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!("{e}"))
        },
    );
    outbox.wake_on_outbox = true;
    jobs.push(outbox);
    if !cfg.no_backup {
        jobs.push(Job::every(
            "backup_soon",
            Duration::from_secs(5),
            |app: AppState<D>| async move {
                if let Some(reason) = app.0.take_due_backup() {
                    tracing::info!(reason, "event driven backup");
                    app.blocking(|i| backup::run_backup::<D>(i).map(|_| ()))
                        .await
                        .map_err(|e| anyhow::anyhow!("{e}"))?;
                }
                Ok(())
            },
        ));
        let hour = cfg.backup_hour;
        if let Ok(schedule) = Schedule::cron(&format!("0 {hour} * * *")) {
            jobs.push(Job {
                name: "backup_nightly".into(),
                schedule,
                run_at_start: false,
                wake_on_outbox: false,
                run: std::sync::Arc::new(|app: AppState<D>| {
                    Box::pin(async move {
                        app.blocking(|i| backup::run_backup::<D>(i).map(|_| ()))
                            .await
                            .map_err(|e| anyhow::anyhow!("{e}"))
                    })
                }),
            });
        }
    }
    if <D::Domain as Domain>::SNAPSHOT_FORMAT != 0 {
        jobs.push(Job::every(
            "snapshot",
            Duration::from_secs(300),
            |app: AppState<D>| async move {
                app.blocking(|i| i.snapshot_if_due().map(|_| ()))
                    .await
                    .map_err(|e| anyhow::anyhow!("{e}"))
            },
        ));
    }
    jobs
}

/// Take a catch-up backup when the newest one is missing or older than 26 hours (called once at startup).
pub async fn startup_backup<D: ServerApp>(app: &AppState<D>) {
    if app.0.config.no_backup {
        return;
    }
    let stale = app
        .blocking(|i| Ok(backup::backup_is_stale::<D>(i)))
        .await
        .unwrap_or(false);
    if stale
        && let Err(e) = app
            .blocking(|i| backup::run_backup::<D>(i).map(|_| ()))
            .await
    {
        tracing::warn!(error = %e, "startup backup failed");
    }
}

//! Backups: `VACUUM INTO` snapshots verified with `PRAGMA integrity_check`, rotation and the nightly task.

use crate::app::{AppState, Inner};
use crate::domain::ServerApp;
use crate::error::{ApiError, ApiResult};
use serde::Serialize;
use std::path::Path;
use std::time::Duration;
use utoipa::ToSchema;

/// A backup that was written.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct BackupInfo {
    /// File path on the server.
    pub path: String,
    /// Size in bytes.
    pub bytes: u64,
    /// Creation time (ms since epoch).
    pub created_at: i64,
    /// Backups kept after rotation.
    pub kept: usize,
    /// Backups deleted by rotation.
    pub pruned: usize,
}

/// File name of a backup made at `now_ms` (UTC, sorts chronologically).
pub fn backup_file_name(prefix: &str, now_ms: i64) -> String {
    let ts = jiff::Timestamp::from_millisecond(now_ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    format!(
        "{prefix}-{}-{:03}.db",
        ts.strftime("%Y%m%d-%H%M%S"),
        now_ms.rem_euclid(1000)
    )
}

/// Delete the oldest `<prefix>-*.db` files so that at most `keep` remain.
/// Returns `(kept, pruned)`.
pub fn rotate(dir: &Path, prefix: &str, keep: usize) -> std::io::Result<(usize, usize)> {
    let mut names: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            n.starts_with(&format!("{prefix}-"))
                && Path::new(n)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("db"))
        })
        .collect();
    names.sort();
    let keep = keep.max(1);
    let excess = names.len().saturating_sub(keep);
    for n in &names[..excess] {
        std::fs::remove_file(dir.join(n))?;
    }
    Ok((names.len() - excess, excess))
}

/// Write one backup and rotate (blocking).
pub fn run_backup<D: ServerApp>(inner: &Inner<D>) -> ApiResult<BackupInfo> {
    let dir = inner.config.backup_path();
    let created_at = inner.now();
    let path = dir.join(backup_file_name(D::NAME, created_at));
    let bytes = inner.store().backup_verified(&path)?.bytes;
    let (kept, pruned) =
        rotate(&dir, D::NAME, inner.config.backup_keep).map_err(|e| ApiError::internal(&e))?;
    tracing::info!(path = %path.display(), bytes, kept, pruned, "backup written");
    Ok(BackupInfo {
        path: path.display().to_string(),
        bytes,
        created_at,
        kept,
        pruned,
    })
}

/// Next occurrence of `hour:00` local time strictly after `now_ms` (ms since epoch).
pub fn next_backup_at(now_ms: i64, tz: &jiff::tz::TimeZone, hour: i8) -> Option<i64> {
    let now = jiff::Timestamp::from_millisecond(now_ms)
        .ok()?
        .to_zoned_datetime(tz.clone());
    let today = tz.to_zoned_datetime(now.date().at(hour, 0, 0, 0)).ok()?;
    let next = if today.timestamp() > now.timestamp() {
        today
    } else {
        tz.to_zoned_datetime(now.date().tomorrow().ok()?.at(hour, 0, 0, 0))
            .ok()?
    };
    Some(next.timestamp().as_millisecond())
}

/// Newest backup file modification age in ms, if any backup exists.
fn newest_backup_age_ms(dir: &Path, prefix: &str, now_ms: i64) -> Option<i64> {
    let newest = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(&format!("{prefix}-"))
        })
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()?;
    let ms = newest
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    Some(now_ms - i64::try_from(ms).ok()?)
}

/// Spawn the nightly backup loop. Also takes a catch-up backup at startup when
/// the newest one is older than 26 hours (or missing).
pub fn spawn_nightly<D: ServerApp>(app: AppState<D>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut shutdown = app.shutdown_signal();
        let startup = app.clone();
        let stale = startup
            .blocking(|i| {
                let age = newest_backup_age_ms(&i.config.backup_path(), D::NAME, i.now());
                Ok(age.is_none_or(|a| a > 26 * 3_600_000))
            })
            .await
            .unwrap_or(false);
        if stale && let Err(e) = app.blocking(|i| run_backup::<D>(i).map(|_| ())).await {
            tracing::warn!(error = %e, "startup backup failed");
        }
        loop {
            let now = app.now();
            let Some(at) = app
                .blocking(|i| Ok(i.backup_schedule()))
                .await
                .ok()
                .and_then(|(tz, h)| next_backup_at(now, &tz, h))
            else {
                tracing::error!("cannot compute the next backup time; nightly backups disabled");
                return;
            };
            let wait = Duration::from_millis(u64::try_from((at - now).max(1000)).unwrap_or(1000));
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                _ = shutdown.wait_for(|s| *s) => return,
            }
            match app.blocking(|i| run_backup::<D>(i).map(|_| ())).await {
                Ok(()) => {}
                Err(e) => tracing::error!(error = %e, "nightly backup failed"),
            }
            let now = app.now();
            let _ = app
                .blocking(move |i| Ok(i.store().purge_idempotency(now)?))
                .await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_sort_chronologically() {
        let a = backup_file_name("demo", 1_766_102_400_000);
        let b = backup_file_name("demo", 1_766_102_400_001);
        let c = backup_file_name("demo", 1_766_188_800_000);
        assert_eq!(a, "demo-20251219-000000-000.db");
        assert!(a < b && b < c);
    }

    #[test]
    fn next_run_is_the_coming_local_hour() {
        let tz = jiff::tz::TimeZone::get("Europe/Paris").unwrap();
        // 2026-12-19 12:00 UTC = 13:00 Paris -> next 03:00 Paris is 2026-12-20 02:00 UTC
        let now = "2026-12-19T12:00:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond();
        let next = next_backup_at(now, &tz, 3).unwrap();
        let t = jiff::Timestamp::from_millisecond(next).unwrap();
        assert_eq!(t.to_string(), "2026-12-20T02:00:00Z");
        // before 03:00 local the same day
        let now2 = "2026-12-19T00:30:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_millisecond();
        let t2 = jiff::Timestamp::from_millisecond(next_backup_at(now2, &tz, 3).unwrap()).unwrap();
        assert_eq!(t2.to_string(), "2026-12-19T02:00:00Z");
    }

    #[test]
    fn rotation_keeps_the_newest() {
        let d = std::env::temp_dir().join(format!("demo-rot-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in [
            "demo-20260101-000000-000.db",
            "demo-20260102-000000-000.db",
            "demo-20260103-000000-000.db",
            "other.db",
        ] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        let (kept, pruned) = rotate(&d, "demo", 2).unwrap();
        assert_eq!((kept, pruned), (2, 1));
        assert!(!d.join("demo-20260101-000000-000.db").exists());
        assert!(d.join("demo-20260103-000000-000.db").exists());
        assert!(d.join("other.db").exists(), "foreign files are untouched");
        std::fs::remove_dir_all(&d).unwrap();
    }
}

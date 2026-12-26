//! Backups: `VACUUM INTO` snapshots verified with `PRAGMA integrity_check`, rotation and the nightly task.

use crate::app::Inner;
use crate::domain::ServerApp;
use crate::error::{ApiError, ApiResult};
use serde::Serialize;
use std::path::{Path, PathBuf};
use utoipa::ToSchema;

/// Turns a verified backup into the artifact that leaves the machine (age encryption, for example). The kit only
/// defines the seam: the app (or a crate it trusts) supplies the implementation, so the kit carries no crypto
/// dependency it does not need.
pub trait ArtifactEncryptor: Send + Sync {
    /// Suffix appended to the backup file name (`age` gives `name.db.age`).
    fn suffix(&self) -> &str;
    /// Write the encrypted form of `plain` to `out`. Must not leave a partial `out` on failure.
    fn encrypt_file(&self, plain: &Path, out: &Path) -> std::io::Result<()>;
}

/// Retention of backups: the newest backup of each of the last `daily` days, plus the newest of each of the last
/// `monthly` months, plus every tagged backup (a tag in the file name, `+closed-2026`) when `keep_tagged`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RotationPolicy {
    /// Days to keep one backup of.
    pub daily: usize,
    /// Months to keep one backup of (0 = none).
    pub monthly: usize,
    /// Never delete a tagged backup.
    pub keep_tagged: bool,
}

impl RotationPolicy {
    /// `daily` days and `monthly` months, tagged backups kept for ever.
    pub const fn new(daily: usize, monthly: usize) -> Self {
        RotationPolicy {
            daily,
            monthly,
            keep_tagged: true,
        }
    }
}

/// The parts of a backup file name made by [`backup_file_name_tagged`]: `(day YYYYMMDD, tag)`.
fn parse_name<'a>(name: &'a str, prefix: &str) -> Option<(&'a str, Option<&'a str>)> {
    let rest = name.strip_prefix(prefix)?.strip_prefix('-')?;
    // YYYYMMDD-HHMMSS-mmm[+tag].db[.suffix]
    let day = rest
        .get(..8)
        .filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
    let (stem, _ext) = rest.split_once(".db")?;
    let tag = stem.split_once('+').map(|(_, t)| t);
    Some((day, tag))
}

/// The unit of rotation: the file name up to and including `.db` (so `x.db` and `x.db.age` rotate together).
fn stem_of(name: &str) -> &str {
    name.split_once(".db")
        .map_or(name, |(a, _)| &name[..a.len() + 3])
}

/// Apply a [`RotationPolicy`] to the `<prefix>-*` backups in `dir`. Returns `(kept, pruned)` counted in
/// backups (an encrypted file and its plain twin count once).
pub fn rotate_policy(
    dir: &Path,
    prefix: &str,
    policy: &RotationPolicy,
) -> std::io::Result<(usize, usize)> {
    let mut files: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| parse_name(n, prefix).is_some())
        .collect();
    files.sort();
    let mut stems: Vec<&str> = files.iter().map(|f| stem_of(f)).collect();
    stems.dedup();
    let mut keep: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let (mut days, mut months): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    for stem in stems.iter().rev() {
        let name = files
            .iter()
            .find(|f| stem_of(f) == *stem)
            .map_or("", String::as_str);
        let Some((day, tag)) = parse_name(name, prefix) else {
            continue;
        };
        if tag.is_some() {
            if policy.keep_tagged {
                keep.insert(stem);
            }
            continue;
        }
        if !days.contains(&day) && days.len() < policy.daily {
            days.push(day);
            keep.insert(stem);
        }
        let month = &day[..6];
        if !months.contains(&month) && months.len() < policy.monthly {
            months.push(month);
            keep.insert(stem);
        }
    }
    let mut pruned = 0;
    for stem in &stems {
        if !keep.contains(stem) {
            for f in files.iter().filter(|f| stem_of(f) == *stem) {
                std::fs::remove_file(dir.join(f))?;
            }
            pruned += 1;
        }
    }
    Ok((keep.len(), pruned))
}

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
    backup_file_name_tagged(prefix, now_ms, None)
}

/// [`backup_file_name`] with an optional tag (`+closed-2026`) that exempts the file from rotation. A tag is
/// letters, digits and dashes; anything else is replaced by a dash.
pub fn backup_file_name_tagged(prefix: &str, now_ms: i64, tag: Option<&str>) -> String {
    let ts = jiff::Timestamp::from_millisecond(now_ms).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    let tag = tag
        .map(|t| {
            t.chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect::<String>()
        })
        .filter(|t| !t.is_empty())
        .map_or_else(String::new, |t| format!("+{t}"));
    format!(
        "{prefix}-{}-{:03}{tag}.db",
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
                && !n.contains('+')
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

/// The anchor of a backup: its generation (monotonic, one more for every backup this database wrote), the length and
/// head hash of the sealed chain at that moment. Stored in `meta` so that it travels inside the backup; a restore
/// checks the backup against it (a truncated chain, an older generation than expected) and, when the operator keeps a
/// secret (`backup-mac-key-file`), against a MAC of it that someone who can only write the offsite folder cannot make.
fn stamp<D: ServerApp>(inner: &Inner<D>) -> ApiResult<()> {
    let store = inner.store();
    let generation = store
        .meta_get("backup_generation")?
        .and_then(|g| g.parse::<u64>().ok())
        .unwrap_or(0)
        + 1;
    let (seq, hash) = inner.with_log(|l| {
        let h = l.chain_head();
        (h.seq, h.hash.clone())
    });
    let anchor = format!("{generation}|{seq}|{hash}");
    store.meta_set("backup_generation", &generation.to_string())?;
    store.meta_set("backup_anchor", &anchor)?;
    let mac = match &inner.config.backup_mac_key_file {
        Some(f) => {
            let key = std::fs::read(f)
                .map_err(|e| ApiError::internal(&format!("reading the backup MAC key: {e}")))?;
            kit_store::tokens::hmac_sha256_hex(key.trim_ascii(), &anchor)
        }
        None => String::new(),
    };
    store.meta_set("backup_mac", &mac)?;
    Ok(())
}

/// Write one backup and rotate (blocking).
pub fn run_backup<D: ServerApp>(inner: &Inner<D>) -> ApiResult<BackupInfo> {
    run_backup_tagged(inner, None)
}

/// [`run_backup`] with a tag in the file name that exempts it from rotation (`period close`, `pre-deploy`).
pub fn run_backup_tagged<D: ServerApp>(
    inner: &Inner<D>,
    tag: Option<&str>,
) -> ApiResult<BackupInfo> {
    let dir = inner.config.backup_path();
    let created_at = inner.now();
    stamp(inner)?;
    let mut path = dir.join(backup_file_name_tagged(D::NAME, created_at, tag));
    let mut bytes = inner.store().backup_verified(&path)?.bytes;
    if let Some(enc) = &inner.options.encryptor {
        let mut out: PathBuf = path.clone().into_os_string().into();
        let mut name = out
            .file_name()
            .map(std::ffi::OsString::from)
            .unwrap_or_default();
        name.push(format!(".{}", enc.suffix().trim_start_matches('.')));
        out.set_file_name(name);
        if let Err(e) = enc.encrypt_file(&path, &out) {
            let _ = std::fs::remove_file(&out);
            let _ = std::fs::remove_file(&path);
            return Err(ApiError::internal(&format!(
                "backup encryption failed: {e}"
            )));
        }
        std::fs::remove_file(&path).map_err(|e| ApiError::internal(&e))?;
        bytes = std::fs::metadata(&out)
            .map_err(|e| ApiError::internal(&e))?
            .len();
        path = out;
    }
    let (kept, pruned) = match &inner.options.rotation {
        Some(p) => rotate_policy(&dir, D::NAME, p),
        None => rotate(&dir, D::NAME, inner.config.backup_keep),
    }
    .map_err(|e| ApiError::internal(&e))?;
    inner
        .metrics
        .inc("kit_backups_total", "Backups written.", &[]);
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

/// Whether the newest backup is missing or older than 26 hours (the scheduler takes a catch-up backup at startup).
pub fn backup_is_stale<D: ServerApp>(inner: &Inner<D>) -> bool {
    newest_backup_age_ms(&inner.config.backup_path(), D::NAME, inner.now())
        .is_none_or(|a| a > 26 * 3_600_000)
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

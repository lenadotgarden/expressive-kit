//! The scheduler: named recurring jobs inside the server process.
//!
//! Single process, leader-less: every job is a task that sleeps until its next run, runs once, records the result
//! (tracing, the `kit_job_*` metrics, [`JobStat`]) and sleeps again. A job never overlaps itself (the next sleep
//! starts when the run ends). The kit registers its own jobs (`reconcile`, `housekeeping`, `backup_nightly`,
//! `backup_soon`, `outbox`, `snapshot`); an app adds its recurring work with `ServerBuilder::job` (recurring
//! drafts, intake polling, a nightly verification).
//!
//! A schedule is an interval or a five field cron expression evaluated in the server's configured time zone
//! (`minute hour day-of-month month day-of-week`; `*`, lists, ranges and steps; day of week 0 or 7 is Sunday; when
//! both day fields are restricted a day matches if either does, as in Vixie cron).

use crate::app::AppState;
use crate::domain::ServerApp;
use anyhow::{Context, Result, bail};
use jiff::civil::DateTime;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// When a job runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schedule {
    /// Every `Duration` after the previous run ended.
    Every(Duration),
    /// A cron expression in the server's time zone.
    Cron(CronExpr),
}

/// A parsed five field cron expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronExpr {
    minutes: u64,
    hours: u64,
    dom: u64,
    months: u64,
    dow: u64,
    dom_star: bool,
    dow_star: bool,
    source: String,
}

fn parse_field(s: &str, min: u32, max: u32, name: &str) -> Result<(u64, bool)> {
    let mut bits = 0u64;
    let star = s == "*";
    for part in s.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, st)) => (
                r,
                st.parse::<u32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .with_context(|| format!("bad step `{st}` in {name}"))?,
            ),
            None => (part, 1),
        };
        let (lo, hi) = if range == "*" {
            (min, max)
        } else if let Some((a, b)) = range.split_once('-') {
            (
                a.parse::<u32>()
                    .with_context(|| format!("bad {name} `{a}`"))?,
                b.parse::<u32>()
                    .with_context(|| format!("bad {name} `{b}`"))?,
            )
        } else {
            let v = range
                .parse::<u32>()
                .with_context(|| format!("bad {name} `{range}`"))?;
            // `5/10` means from 5 to the end in steps
            if part.contains('/') { (v, max) } else { (v, v) }
        };
        if lo < min || hi > max || lo > hi {
            bail!("{name} `{part}` is outside {min}-{max}");
        }
        let mut v = lo;
        while v <= hi {
            bits |= 1 << v;
            v += step;
        }
    }
    Ok((bits, star))
}

impl CronExpr {
    /// Parse `m h dom mon dow`.
    pub fn parse(expr: &str) -> Result<Self> {
        let f: Vec<&str> = expr.split_whitespace().collect();
        if f.len() != 5 {
            bail!(
                "a cron expression has 5 fields (minute hour day-of-month month day-of-week), got {}",
                f.len()
            );
        }
        let (minutes, _) = parse_field(f[0], 0, 59, "minute")?;
        let (hours, _) = parse_field(f[1], 0, 23, "hour")?;
        let (dom, dom_star) = parse_field(f[2], 1, 31, "day of month")?;
        let (months, _) = parse_field(f[3], 1, 12, "month")?;
        let (mut dow, dow_star) = parse_field(f[4], 0, 7, "day of week")?;
        if dow & (1 << 7) != 0 {
            dow = (dow & !(1 << 7)) | 1;
        }
        Ok(CronExpr {
            minutes,
            hours,
            dom,
            months,
            dow,
            dom_star,
            dow_star,
            source: expr.trim().to_owned(),
        })
    }

    /// The expression as written.
    pub fn as_str(&self) -> &str {
        &self.source
    }

    fn day_matches(&self, d: jiff::civil::Date) -> bool {
        if self.months & (1 << d.month()) == 0 {
            return false;
        }
        let dom = self.dom & (1 << d.day()) != 0;
        let dow = self.dow & (1 << d.weekday().to_sunday_zero_offset()) != 0;
        match (self.dom_star, self.dow_star) {
            (true, true) => true,
            (false, true) => dom,
            (true, false) => dow,
            (false, false) => dom || dow,
        }
    }

    /// The first instant strictly after `after_ms` that matches, in `tz` (ms since the epoch). `None` when nothing
    /// matches in the next five years (an impossible date such as 31 February).
    pub fn next_after(&self, after_ms: i64, tz: &jiff::tz::TimeZone) -> Option<i64> {
        let start = jiff::Timestamp::from_millisecond(after_ms)
            .ok()?
            .to_zoned_datetime(tz.clone())
            .datetime();
        // the next whole minute
        let start = DateTime::new(
            start.year(),
            start.month(),
            start.day(),
            start.hour(),
            start.minute(),
            0,
            0,
        )
        .ok()?
        .checked_add(jiff::Span::new().minutes(1))
        .ok()?;
        let mut day = start.date();
        for n in 0..(366 * 5) {
            if self.day_matches(day) {
                let (h0, m0) = if n == 0 {
                    (
                        u32::from(start.hour().unsigned_abs()),
                        u32::from(start.minute().unsigned_abs()),
                    )
                } else {
                    (0, 0)
                };
                for h in h0..24 {
                    if self.hours & (1 << h) == 0 {
                        continue;
                    }
                    let from = if h == h0 { m0 } else { 0 };
                    for m in from..60 {
                        if self.minutes & (1 << m) == 0 {
                            continue;
                        }
                        let dt = day.at(i8::try_from(h).ok()?, i8::try_from(m).ok()?, 0, 0);
                        if let Ok(z) = tz.to_zoned_datetime(dt) {
                            let t = z.timestamp().as_millisecond();
                            if t > after_ms {
                                return Some(t);
                            }
                        }
                    }
                }
            }
            day = day.tomorrow().ok()?;
        }
        None
    }
}

impl Schedule {
    /// A cron schedule from text.
    pub fn cron(expr: &str) -> Result<Self> {
        Ok(Schedule::Cron(CronExpr::parse(expr)?))
    }

    /// Milliseconds from `now_ms` until the next run.
    pub fn wait_ms(&self, now_ms: i64, tz: &jiff::tz::TimeZone) -> Option<i64> {
        match self {
            Schedule::Every(d) => Some(i64::try_from(d.as_millis()).unwrap_or(i64::MAX).max(1)),
            Schedule::Cron(c) => c.next_after(now_ms, tz).map(|t| (t - now_ms).max(1)),
        }
    }
}

/// The future a job returns.
pub type JobFuture = Pin<Box<dyn Future<Output = Result<()>> + Send + 'static>>;
/// The body of a job.
pub type JobFn<D> = Arc<dyn Fn(AppState<D>) -> JobFuture + Send + Sync>;

/// A named recurring job.
pub struct Job<D: ServerApp> {
    /// Unique name: the label of its metrics and log lines, and the argument of `AppState::run_job`.
    pub name: String,
    /// When it runs.
    pub schedule: Schedule,
    /// Also run it right after the server started.
    pub run_at_start: bool,
    /// Also run it when the outbox is told there is new work (the outbox runner uses it).
    pub wake_on_outbox: bool,
    /// What it does.
    pub run: JobFn<D>,
}

impl<D: ServerApp> Clone for Job<D> {
    fn clone(&self) -> Self {
        Job {
            name: self.name.clone(),
            schedule: self.schedule.clone(),
            run_at_start: self.run_at_start,
            wake_on_outbox: self.wake_on_outbox,
            run: self.run.clone(),
        }
    }
}

impl<D: ServerApp> std::fmt::Debug for Job<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("name", &self.name)
            .field("schedule", &self.schedule)
            .finish_non_exhaustive()
    }
}

impl<D: ServerApp> Job<D> {
    /// A job that runs every `every`.
    pub fn every<F, Fut>(name: &str, every: Duration, f: F) -> Self
    where
        F: Fn(AppState<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Job {
            name: name.to_owned(),
            schedule: Schedule::Every(every),
            run_at_start: false,
            wake_on_outbox: false,
            run: Arc::new(move |app| Box::pin(f(app))),
        }
    }

    /// A job on a cron schedule (server time zone).
    pub fn cron<F, Fut>(name: &str, expr: &str, f: F) -> Result<Self>
    where
        F: Fn(AppState<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        Ok(Job {
            name: name.to_owned(),
            schedule: Schedule::cron(expr)?,
            run_at_start: false,
            wake_on_outbox: false,
            run: Arc::new(move |app| Box::pin(f(app))),
        })
    }

    /// Run it once right after startup too.
    pub fn at_start(mut self) -> Self {
        self.run_at_start = true;
        self
    }
}

/// What the scheduler knows about a job.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobStat {
    /// Runs so far.
    pub runs: u64,
    /// Failed runs so far.
    pub failures: u64,
    /// Start of the last run (ms since the epoch).
    pub last_run_ms: Option<i64>,
    /// Whether the last run succeeded.
    pub last_ok: Option<bool>,
    /// Error of the last failed run.
    pub last_error: Option<String>,
    /// Duration of the last run (ms).
    pub last_duration_ms: Option<u64>,
}

/// Start one task per job. They stop when the app's shutdown signal fires.
pub fn spawn<D: ServerApp>(app: &AppState<D>) -> Vec<tokio::task::JoinHandle<()>> {
    let tz = app.0.timezone().clone();
    app.0
        .jobs
        .iter()
        .map(|job| {
            let (app, job, tz) = (app.clone(), job.clone(), tz.clone());
            tokio::spawn(async move {
                let mut shutdown = app.shutdown_signal();
                if job.run_at_start {
                    let _ = app.run_job(&job.name).await;
                }
                loop {
                    let Some(wait) = job.schedule.wait_ms(app.now(), &tz) else {
                        tracing::error!(job = job.name, "no next run time; the job is stopped");
                        return;
                    };
                    let wait = Duration::from_millis(u64::try_from(wait).unwrap_or(1));
                    let wake = app.0.outbox_wake.clone();
                    tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        () = async {
                            if job.wake_on_outbox { wake.notified().await } else { std::future::pending().await }
                        } => {}
                        _ = shutdown.wait_for(|s| *s) => return,
                    }
                    let _ = app.run_job(&job.name).await;
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tz(n: &str) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get(n).unwrap()
    }
    fn ms(ts: &str) -> i64 {
        ts.parse::<jiff::Timestamp>().unwrap().as_millisecond()
    }
    fn at(ts: i64) -> String {
        jiff::Timestamp::from_millisecond(ts).unwrap().to_string()
    }

    #[test]
    fn daily_job_follows_the_local_clock_across_dst() {
        let c = CronExpr::parse("0 3 * * *").unwrap();
        let paris = tz("Europe/Paris");
        // winter: 03:00 Paris = 02:00 UTC
        assert_eq!(
            at(c.next_after(ms("2026-12-19T12:00:00Z"), &paris).unwrap()),
            "2026-12-20T02:00:00Z"
        );
        // before 03:00 the same day
        assert_eq!(
            at(c.next_after(ms("2026-12-19T00:30:00Z"), &paris).unwrap()),
            "2026-12-19T02:00:00Z"
        );
        // strictly after: at exactly 03:00 the next run is tomorrow
        assert_eq!(
            at(c.next_after(ms("2026-12-19T02:00:00Z"), &paris).unwrap()),
            "2026-12-20T02:00:00Z"
        );
        // summer: 03:00 Paris = 01:00 UTC
        assert_eq!(
            at(c.next_after(ms("2026-07-01T00:00:00Z"), &paris).unwrap()),
            "2026-07-01T01:00:00Z"
        );
    }

    #[test]
    fn steps_lists_ranges_and_weekdays() {
        let utc = tz("UTC");
        let c = CronExpr::parse("*/15 9-10 * * 1-5").unwrap();
        // 2026-12-19 is a Saturday: next match is Monday the 21st 09:00
        assert_eq!(
            at(c.next_after(ms("2026-12-19T08:00:00Z"), &utc).unwrap()),
            "2026-12-21T09:00:00Z"
        );
        assert_eq!(
            at(c.next_after(ms("2026-12-21T09:00:00Z"), &utc).unwrap()),
            "2026-12-21T09:15:00Z"
        );
        assert_eq!(
            at(c.next_after(ms("2026-12-21T10:45:00Z"), &utc).unwrap()),
            "2026-12-22T09:00:00Z"
        );
        let l = CronExpr::parse("5,35 * * * *").unwrap();
        assert_eq!(
            at(l.next_after(ms("2026-12-19T08:05:30Z"), &utc).unwrap()),
            "2026-12-19T08:35:00Z"
        );
        // Sunday is 0 and 7
        let sun0 = CronExpr::parse("0 0 * * 0").unwrap();
        let sun7 = CronExpr::parse("0 0 * * 7").unwrap();
        assert_eq!(
            sun0.next_after(ms("2026-12-19T00:00:00Z"), &utc),
            sun7.next_after(ms("2026-12-19T00:00:00Z"), &utc)
        );
        assert_eq!(
            at(sun0.next_after(ms("2026-12-19T00:00:00Z"), &utc).unwrap()),
            "2026-12-20T00:00:00Z"
        );
    }

    #[test]
    fn both_day_fields_restricted_means_either() {
        let utc = tz("UTC");
        let c = CronExpr::parse("0 0 13 * 5").unwrap(); // the 13th or any Friday
        assert_eq!(
            at(c.next_after(ms("2026-12-01T00:00:00Z"), &utc).unwrap()),
            "2026-12-04T00:00:00Z"
        ); // Friday
        assert_eq!(
            at(c.next_after(ms("2026-12-11T00:00:00Z"), &utc).unwrap()),
            "2026-12-13T00:00:00Z"
        ); // the 13th
    }

    #[test]
    fn impossible_and_malformed_expressions() {
        assert!(
            CronExpr::parse("0 0 31 2 *")
                .unwrap()
                .next_after(0, &tz("UTC"))
                .is_none()
        );
        for bad in [
            "",
            "* * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "*/0 * * * *",
            "a * * * *",
            "5-1 * * * *",
        ] {
            assert!(CronExpr::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(
            CronExpr::parse("  0 3 * * * ").unwrap().as_str(),
            "0 3 * * *"
        );
    }

    #[test]
    fn interval_schedule_waits_the_interval() {
        let s = Schedule::Every(Duration::from_secs(5));
        assert_eq!(s.wait_ms(123, &tz("UTC")), Some(5_000));
        let c = Schedule::cron("*/10 * * * *").unwrap();
        assert_eq!(
            c.wait_ms(ms("2026-12-19T08:00:01Z"), &tz("UTC")),
            Some(599_000)
        );
    }
}

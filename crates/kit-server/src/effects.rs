//! The outbox runner: executes queued side effects after their transaction committed.
//!
//! Commands queue [`SideEffect`]s (`OpCtx::effect`); the server stores them in the `outbox` table in the same
//! transaction as the command's ops. This module drains the table: it calls [`ServerApp::run_effect`] for each due
//! row, marks it done, schedules a retry with exponential backoff on a transient failure, or parks it as `dead`
//! when the failure is permanent or the attempts are used up. A row is claimed by its key, so a crash between
//! "executed" and "marked done" repeats the call with the same key: executors must deduplicate on it.

use crate::app::AppState;
use crate::domain::{EffectError, ServerApp};
use crate::error::ApiResult;

/// Retry schedule of the outbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackoffPolicy {
    /// Delay after the first failure (ms).
    pub base_ms: i64,
    /// Upper bound of the delay (ms).
    pub max_ms: i64,
    /// After this many failed attempts the effect is parked as `dead`.
    pub max_attempts: i64,
}

impl Default for BackoffPolicy {
    fn default() -> Self {
        BackoffPolicy {
            base_ms: 5_000,
            max_ms: 3_600_000,
            max_attempts: 8,
        }
    }
}

impl BackoffPolicy {
    /// Delay before the next try after `failures` failed attempts (1 = the first failure): `base * 2^(n-1)`, capped.
    pub fn delay_ms(&self, failures: i64) -> i64 {
        let shift = u32::try_from((failures - 1).clamp(0, 30)).unwrap_or(30);
        self.base_ms.saturating_mul(1_i64 << shift).min(self.max_ms)
    }
}

/// What one pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutboxReport {
    /// Executed successfully.
    pub done: usize,
    /// Scheduled for another try.
    pub retried: usize,
    /// Given up.
    pub dead: usize,
}

/// Run every due effect once.
pub async fn run_outbox<D: ServerApp>(app: &AppState<D>) -> ApiResult<OutboxReport> {
    let now = app.now();
    let due = app
        .blocking(move |i| Ok(i.store().outbox_due(now, 50)?))
        .await?;
    let mut report = OutboxReport::default();
    let policy = app.0.options.backoff;
    for item in due {
        let kind = item.effect.kind.clone();
        let res = D::run_effect(item.effect.clone()).await;
        let now = app.now();
        let id = item.id;
        let failures = item.attempts + 1;
        match res {
            Ok(()) => {
                app.blocking(move |i| Ok(i.store().outbox_done(id, now)?))
                    .await?;
                report.done += 1;
                app.0.metrics.inc(
                    "kit_outbox_effects_total",
                    "Side effects by outcome.",
                    &[("kind", &kind), ("outcome", "done")],
                );
            }
            Err(EffectError::Transient(msg)) if failures < policy.max_attempts => {
                let at = now + policy.delay_ms(failures);
                tracing::warn!(kind, attempt = failures, error = %msg, "side effect failed, will retry");
                app.blocking(move |i| Ok(i.store().outbox_retry(id, at, &msg)?))
                    .await?;
                report.retried += 1;
                app.0.metrics.inc(
                    "kit_outbox_effects_total",
                    "Side effects by outcome.",
                    &[("kind", &kind), ("outcome", "retry")],
                );
            }
            Err(e) => {
                let msg = e.to_string();
                tracing::error!(kind, attempt = failures, error = %msg, "side effect given up");
                app.blocking(move |i| Ok(i.store().outbox_dead(id, &msg)?))
                    .await?;
                report.dead += 1;
                app.0.metrics.inc(
                    "kit_outbox_effects_total",
                    "Side effects by outcome.",
                    &[("kind", &kind), ("outcome", "dead")],
                );
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_is_capped() {
        let p = BackoffPolicy {
            base_ms: 1_000,
            max_ms: 10_000,
            max_attempts: 5,
        };
        let d: Vec<i64> = (1..=6).map(|n| p.delay_ms(n)).collect();
        assert_eq!(d, vec![1_000, 2_000, 4_000, 8_000, 10_000, 10_000]);
        assert_eq!(p.delay_ms(0), 1_000, "never negative or zero");
        assert_eq!(p.delay_ms(500), 10_000, "no overflow");
    }
}

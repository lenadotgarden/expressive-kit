//! # counter-server
//!
//! The counter app behind [`kit_server`]: a marker type, three consts, the REST aliases and the MCP
//! resource. Everything else (auth, sync, SSE, pairing, push, backups, OpenAPI, MCP) is the kit.

use counter_domain::Counter;
use kit_oplog::OpLog;
use kit_server::{
    Alias, EffectError, EffectFuture, Job, LocalNow, McpPrompt, McpResource, Notification,
    ServerApp, ServerBuilder, SideEffect, TierBudgets, Verb,
};
use serde_json::Value;

/// The server-side description of the counter app.
pub struct CounterApp;

const fn alias(
    verb: Verb,
    path: &'static str,
    command: &'static str,
    id_field: Option<&'static str>,
    summary: &'static str,
) -> Alias {
    Alias {
        verb,
        path,
        command,
        id_field,
        summary,
    }
}

static ALIASES: &[Alias] = &[
    alias(
        Verb::Get,
        "/counters",
        "counter_list",
        None,
        "List counters",
    ),
    alias(
        Verb::Post,
        "/counters",
        "counter_create",
        None,
        "Create a counter",
    ),
    alias(
        Verb::Get,
        "/counters/{id}",
        "counter_get",
        Some("counter_id"),
        "One counter",
    ),
    alias(
        Verb::Put,
        "/counters/{id}",
        "counter_rename",
        Some("counter_id"),
        "Rename a counter",
    ),
    alias(
        Verb::Post,
        "/counters/{id}/incr",
        "counter_incr",
        Some("counter_id"),
        "Add to a counter",
    ),
    alias(
        Verb::Post,
        "/counters/{id}/undo",
        "counter_undo",
        Some("counter_id"),
        "Undo the latest increment",
    ),
    alias(
        Verb::Delete,
        "/counters/{id}",
        "counter_delete",
        Some("counter_id"),
        "Delete a counter (needs X-Confirm)",
    ),
    alias(
        Verb::Post,
        "/periods",
        "period_close",
        None,
        "Close a period (sealed)",
    ),
    alias(Verb::Get, "/periods", "period_list", None, "Closed periods"),
];

static RESOURCES: &[McpResource] = &[McpResource {
    uri: "counter://all",
    name: "counters",
    description: "All counters with their totals.",
    command: "counter_list",
}];

static PROMPTS: &[McpPrompt] = &[McpPrompt {
    name: "daily_tally",
    description: "Walk through today's counters and record increments.",
    text: "Read `counter://all`, ask which counters moved today and record the answers with `counter_incr`. Use `counter_undo` if a number was wrong.",
}];

impl ServerApp for CounterApp {
    type Domain = Counter;
    const NAME: &'static str = "counter";
    const ENV_PREFIX: &'static str = "COUNTER";
    const TOKEN_PREFIX: &'static str = "cnt_";
    const TITLE: &'static str = "Counter API";
    const DESCRIPTION: &'static str = "Counter is the expressive-kit example app: named counters you increment, undo and close into a hash-chained ledger. Tools mirror the app; `period_close` is sealed and cannot be undone.";
    const DEFAULT_PORT: u16 = 3160;

    fn aliases() -> &'static [Alias] {
        ALIASES
    }
    fn mcp_resources() -> &'static [McpResource] {
        RESOURCES
    }
    fn mcp_prompts() -> &'static [McpPrompt] {
        PROMPTS
    }

    fn run_effect(effect: SideEffect) -> EffectFuture {
        Box::pin(async move {
            match effect.kind.as_str() {
                "period_closed" => deliver(&effect),
                other => Err(EffectError::Permanent(format!("no executor for `{other}`"))),
            }
        })
    }

    fn validate_push_prefs(prefs: &Value) -> Result<Value, String> {
        let min = prefs
            .get("remind_at_min")
            .and_then(Value::as_i64)
            .unwrap_or(540);
        if !(0..1440).contains(&min) {
            return Err("remind_at_min must be 0-1439".into());
        }
        Ok(serde_json::json!({"remind_at_min": min}))
    }

    /// One reminder per day once the configured minute has passed and nothing was counted today.
    fn due_notifications(log: &OpLog<Counter>, prefs: &Value, now: &LocalNow) -> Vec<Notification> {
        let at = prefs
            .get("remind_at_min")
            .and_then(Value::as_i64)
            .unwrap_or(540);
        let counted_today = log
            .state()
            .incrs
            .iter()
            .any(|(id, r)| r.date.to_string() == now.date && !log.is_voided(id));
        if i64::from(now.minutes) >= at && !counted_today {
            vec![Notification {
                id: format!("daily:{}", now.date),
                kind: "daily".into(),
                title: "Counter".into(),
                body: "Nothing counted yet today.".into(),
                url: "/".into(),
            }]
        } else {
            Vec::new()
        }
    }
}

/// What the `period_closed` effect delivered (the example's stand-in for a webhook): `(key, payload)`.
/// Also appended to the file named by `COUNTER_EFFECT_LOG` when set.
pub fn delivered() -> Vec<(String, Value)> {
    DELIVERED.lock().map(|d| d.clone()).unwrap_or_default()
}

static DELIVERED: std::sync::Mutex<Vec<(String, Value)>> = std::sync::Mutex::new(Vec::new());

fn deliver(effect: &SideEffect) -> Result<(), EffectError> {
    let label = effect.payload["label"].as_str().unwrap_or_default();
    // a label starting with `flaky` fails once per key: the outbox retries it with backoff
    if label.starts_with("flaky") {
        static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let mut seen = SEEN
            .lock()
            .map_err(|e| EffectError::Permanent(e.to_string()))?;
        if !seen.contains(&effect.key) {
            seen.push(effect.key.clone());
            return Err(EffectError::Transient("the webhook answered 503".into()));
        }
    }
    if label.starts_with("dead") {
        return Err(EffectError::Permanent(
            "the webhook refused the call".into(),
        ));
    }
    let mut d = DELIVERED
        .lock()
        .map_err(|e| EffectError::Permanent(e.to_string()))?;
    if !d.iter().any(|(k, _)| *k == effect.key) {
        d.push((effect.key.clone(), effect.payload.clone()));
    }
    if let Ok(path) = std::env::var("COUNTER_EFFECT_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{} {}", effect.key, effect.payload);
        }
    }
    Ok(())
}

/// The nightly audit job: re-verify the sealed chain; a broken chain fails the job (visible in `/metrics`).
pub fn ledger_audit_job() -> Job<CounterApp> {
    Job::every(
        "ledger_audit",
        std::time::Duration::from_secs(6 * 3600),
        |app| async move {
            let (len, head) = app
                .blocking(kit_server::app::Inner::verify_chain)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            tracing::info!(len, head, "ledger audit ok");
            Ok(())
        },
    )
}

/// The server as the counter binary runs it.
pub fn builder() -> ServerBuilder<CounterApp> {
    ServerBuilder::<CounterApp>::new()
        .job(ledger_audit_job())
        .tier_budgets(TierBudgets::standard())
        .access_log(true)
}

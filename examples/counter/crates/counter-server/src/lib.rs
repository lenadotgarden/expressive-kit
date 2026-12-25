//! # counter-server
//!
//! The counter app behind [`kit_server`]: a marker type, three consts, the REST aliases and the MCP
//! resource. Everything else (auth, sync, SSE, pairing, push, backups, OpenAPI, MCP) is the kit.

use counter_domain::Counter;
use kit_oplog::OpLog;
use kit_server::{Alias, LocalNow, McpPrompt, McpResource, Notification, ServerApp, Verb};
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

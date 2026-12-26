//! Security regressions found by the independent audit (docs/reviews/security.md).

use super::common::*;
use axum::http::Method;
use serde_json::{Value, json};

const DEV: &str = "00000000-0000-7000-8000-0000000000a1";

fn env(n: u32, over: Value) -> Value {
    let mut o = json!({
        "id": format!("0190bbbb-0000-7000-8000-{n:012}"), "device": DEV,
        "hlc": format!("{:015}-00000-{DEV}", NOW),
        "recorded_at": NOW, "occurred_at": NOW, "tz_offset_min": 60, "local_date": "2026-12-19",
        "kind": "counter.incr", "payload": {"counter_id": "00000000-0000-7000-8000-0000000000c1", "by": 1}, "v": 1
    });
    for (k, v) in over.as_object().unwrap() {
        o[k] = v.clone();
    }
    o
}

async fn push(h: &Harness, ops: Vec<Value>) -> Resp {
    h.post(
        "/api/v1/sync/push",
        &h.write,
        json!({"device_id": DEV, "ops": ops}),
    )
    .await
}

fn rejected(r: &Resp) -> usize {
    r.json()["rejected"].as_array().map_or(0, Vec::len)
}

#[tokio::test]
async fn failed_auth_limiter_blocks_then_recovers() {
    let h = Harness::with(|c| c.auth_fails_per_minute = 5);
    for _ in 0..5 {
        let r = h.get("/api/v1/counters", "cnt_wrong").await;
        assert_eq!(r.status, 401);
    }
    // over the budget a bad token is refused with a retry hint ...
    let r = h.get("/api/v1/counters", "cnt_wrong").await;
    assert_eq!(r.status, 429, "{}", r.text());
    assert!(!r.header("retry-after").is_empty());
    // ... but a valid token is still served (0.1.1: someone else's guesses do not lock the owner out)
    assert_eq!(h.get("/api/v1/counters", &h.write).await.status, 200);
    // the window passes
    h.clock
        .fetch_add(61_000, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(h.get("/api/v1/counters", "cnt_wrong").await.status, 401);
}

#[tokio::test]
async fn failure_messages_do_not_echo_the_secret() {
    let h = Harness::new();
    let r = h.get("/api/v1/counters", "cnt_SECRETSECRET").await;
    assert_eq!(r.status, 401);
    assert!(!r.text().contains("SECRETSECRET"));
    assert_eq!(r.header("cache-control"), "no-store");
}

#[tokio::test]
async fn push_rejects_hostile_envelopes() {
    let h = Harness::new();
    let long = "k".repeat(65);
    let big = "x".repeat(20_000);
    let bad = vec![
        env(1, json!({"kind": long})),
        env(2, json!({"kind": "../etc"})),
        env(3, json!({"kind": ""})),
        env(4, json!({"payload": {"feature": big}})),
        env(5, json!({"tz_offset_min": 30_000})),
        env(
            6,
            json!({"hlc": format!("{:015}-00000-00000000-0000-7000-8000-0000000000b2", NOW)}),
        ),
    ];
    let r = push(&h, bad).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(rejected(&r), 6, "{}", r.text());
    assert_eq!(r.json()["accepted"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn daily_push_budget_and_storage_cap() {
    let h = Harness::with(|c| {
        c.max_push_ops_per_day = 3;
        c.max_ops = 100;
    });
    let r = push(&h, (1..=3).map(|n| env(n, json!({}))).collect()).await;
    assert_eq!(r.status, 200, "{}", r.text());
    let r = push(&h, vec![env(10, json!({}))]).await;
    assert_eq!(r.status, 429, "{}", r.text());
    assert!(!r.header("retry-after").is_empty());
    // a replay of known ops costs nothing
    assert_eq!(push(&h, vec![env(1, json!({}))]).await.status, 200);
    // the budget is rolling
    h.clock
        .fetch_add(25 * 3_600_000, std::sync::atomic::Ordering::SeqCst);
    let o = env(
        11,
        json!({"hlc": format!("{:015}-00000-{DEV}", NOW + 25 * 3_600_000)}),
    );
    assert_eq!(push(&h, vec![o]).await.status, 200);

    let h = Harness::with(|c| c.max_ops = 2);
    let r = push(&h, (1..=5).map(|n| env(n, json!({}))).collect()).await;
    assert_eq!(r.status, 507, "{}", r.text());
    // REST writes stop at the cap too
    for _ in 0..3 {
        let _ = h
            .post(
                "/api/v1/commands/counter_create",
                &h.write,
                json!({"name": "h", "kind": "boolean", "schedule": {"type": "daily"}}),
            )
            .await;
    }
    let r = h
        .post(
            "/api/v1/commands/counter_create",
            &h.write,
            json!({"name": "z", "kind": "boolean", "schedule": {"type": "daily"}}),
        )
        .await;
    assert_eq!(r.status, 507, "{}", r.text());
}

#[tokio::test]
async fn mcp_validates_origin_and_host() {
    let h = Harness::with(|c| c.allowed_hosts = vec!["localhost:3160".into()]);
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    let accept = ("accept", "application/json, text/event-stream");
    let send = |origin: Option<&'static str>, host: &'static str| {
        let mut extra = vec![accept, ("host", host)];
        if let Some(o) = origin {
            extra.push(("origin", o));
        }
        let (h, body) = (&h, body.clone());
        async move {
            h.send(Method::POST, "/mcp", Some(&h.read), Some(body), &extra)
                .await
        }
    };
    assert_eq!(
        send(Some("https://evil.example"), "localhost:3160")
            .await
            .status,
        403
    );
    assert_eq!(send(None, "evil.example").await.status, 403);
    assert_eq!(
        send(Some("http://localhost:3160"), "localhost:3160")
            .await
            .status,
        200
    );
    assert_eq!(send(None, "localhost:3160").await.status, 200);
    // healthz stays reachable for probes whatever the Host
    let r = h
        .send(Method::GET, "/healthz", None, None, &[("host", "10.0.0.1")])
        .await;
    assert_eq!(r.status, 200);
}

#[tokio::test]
async fn static_serving_hides_dotfiles_and_symlinks() {
    let dir = TmpDir::new("web");
    let web = dir.path().join("web");
    std::fs::create_dir_all(web.join("assets")).unwrap();
    std::fs::write(web.join("index.html"), "<html>app</html>").unwrap();
    std::fs::write(web.join(".env"), "SECRET").unwrap();
    std::fs::write(dir.path().join("outside.txt"), "OUTSIDE").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("outside.txt"), web.join("assets/link.txt"))
        .unwrap();
    let w = web.clone();
    let h = Harness::with(move |c| c.web_dir = Some(w));
    for p in [
        "/.env",
        "/%2eenv",
        "/assets/link.txt",
        "/..%2foutside.txt",
        "/%2e%2e/outside.txt",
        "/a%00b",
    ] {
        let r = h.send(Method::GET, p, None, None, &[]).await;
        let t = r.text();
        assert!(
            !t.contains("SECRET") && !t.contains("OUTSIDE"),
            "{p}: {} {t}",
            r.status
        );
    }
    // SPA fallback never swallows API or MCP paths
    for p in ["/api/v1/nope", "/mcp/x"] {
        let r = h.send(Method::GET, p, Some(&h.read), None, &[]).await;
        assert!(!r.text().contains("<html"), "{p}: {}", r.text());
    }
}

#[tokio::test]
async fn store_files_are_private() {
    let h = Harness::new();
    h.out(
        "counter_create",
        json!({"name": "p", "kind": "boolean", "schedule": {"type": "daily"}}),
    )
    .await;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let data = h.dir.path().join("data");
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700);
        for e in std::fs::read_dir(&data).unwrap().flatten() {
            if e.file_type().unwrap().is_file() {
                assert_eq!(mode(&e.path()), 0o600, "{:?}", e.path());
            }
        }
    }
    assert!(!h.app.store().trusted_schema().unwrap());
}

#[tokio::test]
async fn idempotency_table_is_trimmed() {
    let h = Harness::new();
    for i in 0..5 {
        let r = h
            .send(
                Method::POST,
                "/api/v1/commands/counter_create",
                Some(&h.write),
                Some(json!({"name": format!("h{i}"), "kind": "boolean", "schedule": {"type": "daily"}})),
                &[("idempotency-key", &format!("key-{i}"))],
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.text());
        h.clock.fetch_add(1000, std::sync::atomic::Ordering::SeqCst);
    }
    assert_eq!(h.app.store().idempotency_count().unwrap(), 5);
    assert_eq!(h.app.store().trim_idempotency(2).unwrap(), 3);
    assert_eq!(h.app.store().idempotency_count().unwrap(), 2);
}

#[tokio::test]
async fn sse_is_authenticated_and_capped_per_token() {
    let h = Harness::new();
    let r = h
        .send(Method::GET, "/api/v1/sync/events", None, None, &[])
        .await;
    assert_eq!(r.status, 401);
    let mut held = Vec::new();
    for _ in 0..kit_server::app::MAX_STREAMS_PER_TOKEN {
        let req = axum::http::Request::builder()
            .uri("/api/v1/sync/events")
            .header("authorization", format!("Bearer {}", h.read))
            .body(axum::body::Body::empty())
            .unwrap();
        let res = tower::ServiceExt::oneshot(h.router.clone(), req)
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        held.push(res);
    }
    let r = h.get("/api/v1/sync/events", &h.read).await;
    assert_eq!(r.status, 429, "{}", r.text());
    drop(held);
    assert_eq!(h.app.0.streams.open_count(), 0);
}

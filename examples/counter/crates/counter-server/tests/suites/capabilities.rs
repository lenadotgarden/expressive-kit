//! The kit capabilities the counter example exercises end to end: sealed command, prepare and commit with a
//! confirmation, an outbox side effect with retry, a scheduled job, tier aware MCP, metrics and readiness.

use crate::common::{Harness, NOW};
use axum::http::Method;
use kit_registry::{CallerKind, Scope};
use kit_store::NewToken;
use kit_store::tokens::{generate_token, hash_token};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

/// An admin token that is an agent and may not commit.
fn agent(h: &Harness) -> String {
    let s = generate_token("cnt_");
    let mut t = NewToken::human("agent", Scope::Admin, &hash_token(&s), NOW);
    t.kind = CallerKind::Agent;
    t.can_commit = false;
    h.app.store().create_token_with(&t).unwrap();
    s
}

async fn prepare(h: &Harness, token: &str, label: &str) -> Value {
    let r = h
        .post(
            "/api/v1/commands/period_close_prepare",
            token,
            json!({"label": label}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()["output"].clone()
}

async fn approve(h: &Harness, token: &str, id: &str, extra: Value) -> crate::common::Resp {
    let mut body = json!({"confirmation_id": id});
    if let (Some(b), Some(e)) = (body.as_object_mut(), extra.as_object()) {
        b.extend(e.clone());
    }
    h.send(
        Method::POST,
        "/api/v1/commands/period_close_approved",
        Some(token),
        Some(body),
        &[],
    )
    .await
}

#[tokio::test]
async fn agent_prepares_person_commits_once_with_the_prepared_input() {
    let h = Harness::new();
    h.out("counter_create", json!({"name": "a"})).await;
    let agent = agent(&h);
    let before = h.app.op_count();

    let out = prepare(&h, &agent, "2026-prep").await;
    assert_eq!(h.app.op_count(), before, "a prepare writes nothing");
    let id = out["confirmation"]["id"].as_str().unwrap().to_owned();
    assert!(
        out["approval_url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/approve/{id}")),
        "an agent that cannot commit gets an approval url: {out}"
    );

    // the agent cannot commit
    let r = approve(&h, &agent, &id, json!({})).await;
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(r.json()["code"], "needs_confirmation");

    // a person cannot swap the input
    let r = approve(&h, &h.admin, &id, json!({"label": "2026-other"})).await;
    assert!(r.status.is_client_error(), "{}", r.text());
    assert_eq!(r.json()["code"], "confirmation_mismatch");

    // the person commits: sealed, chained
    let r = approve(&h, &h.admin, &id, json!({})).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["output"]["label"], "2026-prep");
    let v = h.out("ledger_verify", json!({})).await;
    assert_eq!(v["ok"], true);
    assert_eq!(v["len"], 1);

    // single use
    let r = approve(&h, &h.admin, &id, json!({})).await;
    assert!(r.status.is_client_error());
    assert_eq!(r.json()["code"], "confirmation_consumed");
}

#[tokio::test]
async fn a_confirmation_expires_after_ten_minutes() {
    let h = Harness::new();
    let out = prepare(&h, &h.admin, "2026-late").await;
    let id = out["confirmation"]["id"].as_str().unwrap().to_owned();
    h.clock.fetch_add(10 * 60_000 + 1, Ordering::SeqCst);
    let r = approve(&h, &h.admin, &id, json!({})).await;
    assert!(r.status.is_client_error());
    assert_eq!(r.json()["code"], "confirmation_expired");
}

#[tokio::test]
async fn mcp_hides_commit_tools_from_callers_that_cannot_commit() {
    let h = Harness::new();
    let agent = agent(&h);
    let names = |v: &Value| -> Vec<String> {
        v["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let a = h.rpc(&agent, "tools/list", json!({})).await;
    let a_names = names(&a);
    assert!(a_names.contains(&"period_close_prepare".to_owned()));
    assert!(!a_names.contains(&"period_close_approved".to_owned()));
    let p = h.rpc(&h.admin, "tools/list", json!({})).await;
    assert!(names(&p).contains(&"period_close_approved".to_owned()));
    // annotations follow the tier
    let list = a["result"]["tools"].as_array().unwrap();
    let tool = |n: &str| list.iter().find(|t| t["name"] == n).unwrap();
    assert_eq!(tool("counter_list")["annotations"]["readOnlyHint"], true);
    assert_eq!(tool("counter_list")["annotations"]["idempotentHint"], true);
    assert_eq!(tool("counter_incr")["annotations"]["readOnlyHint"], false);
}

#[tokio::test]
async fn closing_a_period_runs_its_side_effect_through_the_outbox_with_retry() {
    let h = Harness::new();
    h.out("counter_create", json!({"name": "a"})).await;
    let r = h
        .send(
            Method::POST,
            "/api/v1/commands/period_close",
            Some(&h.admin),
            Some(json!({"label": "flaky-1"})),
            &[("idempotency-key", "k-flaky")],
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let key = "period:flaky-1";
    let sent = || counter_server::delivered().iter().any(|(k, _)| k == key);
    // the row is stored with the ops, nothing has gone out yet
    assert_eq!(h.app.store().outbox_stats().unwrap().pending, 1);
    assert!(!sent());
    // first try fails transiently and is scheduled for later
    h.app.run_job("outbox").await.unwrap();
    assert!(!sent());
    assert_eq!(h.app.store().outbox_stats().unwrap().pending, 1);
    // not due yet: nothing happens
    h.app.run_job("outbox").await.unwrap();
    assert!(!sent());
    // after the backoff it goes out once
    h.clock.fetch_add(10_000, Ordering::SeqCst);
    h.app.run_job("outbox").await.unwrap();
    assert!(sent());
    assert_eq!(h.app.store().outbox_stats().unwrap().done, 1);
    h.clock.fetch_add(10_000, Ordering::SeqCst);
    h.app.run_job("outbox").await.unwrap();
    assert_eq!(
        counter_server::delivered()
            .iter()
            .filter(|(k, _)| k == key)
            .count(),
        1
    );
}

#[tokio::test]
async fn a_permanently_failing_effect_is_parked_as_dead() {
    let h = Harness::new();
    let r = h
        .send(
            Method::POST,
            "/api/v1/commands/period_close",
            Some(&h.admin),
            Some(json!({"label": "dead-1"})),
            &[("idempotency-key", "k-dead")],
        )
        .await;
    assert_eq!(r.status, 200);
    h.app.run_job("outbox").await.unwrap();
    let st = h.app.store().outbox_stats().unwrap();
    assert_eq!((st.pending, st.dead), (0, 1));
}

#[tokio::test]
async fn named_jobs_run_report_and_show_in_metrics_and_readiness() {
    let h = Harness::new();
    h.out("counter_create", json!({"name": "a"})).await;
    h.app.run_job("ledger_audit").await.unwrap();
    assert!(h.app.run_job("no_such_job").await.is_err());
    let stats = h.app.job_stats();
    assert_eq!(stats["ledger_audit"].last_ok, Some(true));

    // /metrics needs an admin token
    let r = h.get("/metrics", &h.write).await;
    assert_eq!(r.status, 403);
    let r = h.get("/metrics", &h.admin).await;
    assert_eq!(r.status, 200);
    assert!(r.header("content-type").starts_with("text/plain"));
    let t = r.text();
    assert!(t.contains("kit_commands_total{"), "{t}");
    assert!(
        t.contains("kit_job_last_run_timestamp_seconds{job=\"ledger_audit\"}"),
        "{t}"
    );
    assert!(!t.contains(&h.admin), "metrics never carry secrets");

    // liveness and readiness are open
    let r = h.send(Method::GET, "/healthz", None, None, &[]).await;
    assert_eq!(r.status, 200);
    let r = h.send(Method::GET, "/readyz", None, None, &[]).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.json()["status"], "ready");
}

#[tokio::test]
async fn commands_other_than_reads_land_in_the_append_only_access_log() {
    let h = Harness::new();
    h.out("counter_create", json!({"name": "a"})).await;
    h.out("counter_list", json!({})).await;
    let n: i64 = h
        .app
        .store()
        .read(|c| {
            c.query_row("SELECT COUNT(*) FROM access_log", [], |r| r.get(0))
                .map_err(kit_store::Error::from)
        })
        .unwrap();
    assert_eq!(n, 1, "the read is not logged, the write is");
    let e = h
        .app
        .store()
        .write(|tx| {
            tx.execute_batch("DELETE FROM access_log")
                .map_err(kit_store::Error::from)
        })
        .unwrap_err();
    assert!(e.to_string().to_lowercase().contains("append"), "{e}");
}

// ---- backups: debounce after sealed facts, encryption hook, rotation -------------------------------

struct Rot13File;
impl kit_server::ArtifactEncryptor for Rot13File {
    fn suffix(&self) -> &str {
        "enc"
    }
    fn encrypt_file(&self, plain: &std::path::Path, out: &std::path::Path) -> std::io::Result<()> {
        // a stand-in for age: not encryption, only proves the hook runs on the verified file
        let bytes = std::fs::read(plain)?;
        let mut v = b"ENC1".to_vec();
        v.extend(bytes);
        std::fs::write(out, v)
    }
}

fn backups(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

#[tokio::test]
async fn a_sealed_fact_triggers_one_debounced_encrypted_backup() {
    let dir = crate::common::TmpDir::new("backup");
    let bdir = dir.path().join("backups");
    let b2 = bdir.clone();
    let h = Harness::built(
        dir,
        move |c| {
            c.no_backup = false;
            c.backup_dir = Some(b2);
        },
        |b| {
            b.artifact_encryptor(std::sync::Arc::new(Rot13File))
                .backup_debounce(std::time::Duration::from_secs(60))
        },
    );
    // two sealed facts inside the window...
    for label in ["2026-b1", "2026-b2"] {
        let r = h
            .send(
                Method::POST,
                "/api/v1/commands/period_close",
                Some(&h.admin),
                Some(json!({"label": label})),
                &[("idempotency-key", label)],
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.text());
    }
    assert!(h.app.0.backup_pending().is_some());
    // ...nothing runs before the window is over
    h.app.run_job("backup_soon").await.unwrap();
    assert!(backups(&bdir).is_empty(), "{:?}", backups(&bdir));
    h.clock.fetch_add(61_000, Ordering::SeqCst);
    h.app.run_job("backup_soon").await.unwrap();
    let files = backups(&bdir);
    assert_eq!(files.len(), 1, "one backup for both facts: {files:?}");
    assert!(files[0].ends_with(".enc"), "{files:?}");
    assert!(
        std::fs::read(bdir.join(&files[0]))
            .unwrap()
            .starts_with(b"ENC1")
    );
    assert!(h.app.0.backup_pending().is_none());
}

#[tokio::test]
async fn tokens_with_an_expiry_stop_working() {
    let h = Harness::new();
    let s = generate_token("cnt_");
    let mut t = NewToken::human("short", Scope::Read, &hash_token(&s), NOW);
    t.expires_at = Some(NOW + 60_000);
    h.app.store().create_token_with(&t).unwrap();
    assert_eq!(h.get("/api/v1/meta", &s).await.status, 200);
    h.clock.fetch_add(61_000, Ordering::SeqCst);
    assert_eq!(h.get("/api/v1/meta", &s).await.status, 401);
}

// ---- builder options: tier budgets, readiness checks, extra subcommands, problem urn ------------------

#[tokio::test]
async fn per_tier_budgets_answer_429_with_retry_after_and_reset_with_the_window() {
    let dir = crate::common::TmpDir::new("budget");
    let h = Harness::built(
        dir,
        |_| {},
        |b| {
            b.tier_budgets(kit_server::TierBudgets {
                draft: Some(kit_server::Budget::per_second(2)),
                ..Default::default()
            })
        },
    );
    for n in 0..2 {
        let r = h
            .post(
                "/api/v1/commands/counter_create",
                &h.write,
                json!({"name": format!("c{n}")}),
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.text());
    }
    let r = h
        .post(
            "/api/v1/commands/counter_create",
            &h.write,
            json!({"name": "c3"}),
        )
        .await;
    assert_eq!(r.status, 429);
    assert!(!r.header("retry-after").is_empty());
    // reads have no budget in this configuration
    assert_eq!(
        h.post("/api/v1/commands/counter_list", &h.write, json!({}))
            .await
            .status,
        200
    );
    h.clock.fetch_add(1_100, Ordering::SeqCst);
    let r = h
        .post(
            "/api/v1/commands/counter_create",
            &h.write,
            json!({"name": "c4"}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
}

#[tokio::test]
async fn an_extra_readiness_check_turns_readyz_into_503() {
    let dir = crate::common::TmpDir::new("ready");
    let h = Harness::built(
        dir,
        |_| {},
        |b| b.ready_check("rules", |_| Err("rules not loaded".into())),
    );
    let r = h.send(Method::GET, "/readyz", None, None, &[]).await;
    assert_eq!(r.status, 503);
    let body = r.json();
    assert_eq!(body["status"], "unavailable");
    assert!(body["checks"].to_string().contains("rules not loaded"));
    // liveness is unaffected
    assert_eq!(
        h.send(Method::GET, "/healthz", None, None, &[])
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn an_app_subcommand_runs_with_the_parsed_config() {
    use std::sync::atomic::AtomicBool;
    static RAN: AtomicBool = AtomicBool::new(false);
    let dir = crate::common::TmpDir::new("cmd");
    let data = dir.path().join("data");
    let b = counter_server::builder().command(
        clap::Command::new("hello").about("an app command"),
        |cfg, _m| {
            Box::pin(async move {
                RAN.store(cfg.listen.contains(':'), Ordering::SeqCst);
                Ok(())
            })
        },
    );
    b.run_from([
        "counter-server".into(),
        "--data-dir".into(),
        data.into_os_string(),
        "hello".into(),
    ])
    .await
    .unwrap();
    assert!(RAN.load(Ordering::SeqCst));
}

#[tokio::test]
async fn problem_documents_carry_the_apps_urn_prefix() {
    let h = Harness::new();
    let r = h.get("/api/v1/commands/no_such_command", &h.write).await;
    assert!(r.status.is_client_error());
    assert!(
        r.json()["type"]
            .as_str()
            .unwrap()
            .starts_with("urn:counter:problem:"),
        "{}",
        r.text()
    );
}

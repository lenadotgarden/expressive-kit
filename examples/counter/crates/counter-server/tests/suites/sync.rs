//! Sync endpoints: push/pull, idempotency, conflicts, clock guards, sealed ops, SSE, convergence of two devices.

use super::common::*;
use axum::http::Method;
use counter_domain::Counter;
use kit_registry::engine::Engine;
use serde_json::{Value, json};

const A: &str = "00000000-0000-7000-8000-0000000000a1";
const B: &str = "00000000-0000-7000-8000-0000000000b2";
const C1: &str = "00000000-0000-7000-8000-0000000000c1";

async fn push(h: &Harness, dev: &str, ops: Vec<Value>) -> Value {
    let r = h
        .post(
            "/api/v1/sync/push",
            &h.write,
            json!({"device_id": dev, "ops": ops}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    r.json()
}

async fn pull_all(h: &Harness) -> Vec<Value> {
    let r = h.get("/api/v1/sync/pull?after=0&limit=2000", &h.read).await;
    assert_eq!(r.status, 200);
    r.json()["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["op"].clone())
        .collect()
}

fn create(n: u32, dev: &str, t: u64) -> Value {
    wire_op(
        n,
        dev,
        t,
        "counter.create",
        json!({"id": C1, "name": "water"}),
    )
}
fn incr(n: u32, dev: &str, t: u64, by: i64) -> Value {
    wire_op(
        n,
        dev,
        t,
        "counter.incr",
        json!({"counter_id": C1, "by": by}),
    )
}

#[tokio::test]
async fn push_is_idempotent_and_cursor_is_gap_free() {
    let h = Harness::new();
    let ops = vec![create(1, A, NOW as u64), incr(2, A, NOW as u64 + 1, 2)];
    let r = push(&h, A, ops.clone()).await;
    assert_eq!(r["accepted"].as_array().unwrap().len(), 2);
    assert_eq!(r["server_cursor"], 2);
    // the response was lost: the same batch again is all duplicates, the cursor does not move
    let r = push(&h, A, ops.clone()).await;
    assert_eq!(r["accepted"].as_array().unwrap().len(), 0);
    assert_eq!(r["duplicates"].as_array().unwrap().len(), 2);
    assert_eq!(r["server_cursor"], 2);
    let r = push(&h, A, vec![incr(3, A, NOW as u64 + 2, 1)]).await;
    assert_eq!(r["server_cursor"], 3, "no seq burnt by duplicates");
    let seqs: Vec<i64> = h.get("/api/v1/sync/pull?after=0", &h.read).await.json()["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["seq"].as_i64().unwrap())
        .collect();
    assert_eq!(seqs, vec![1, 2, 3]);
}

#[tokio::test]
async fn same_id_with_other_content_is_rejected_and_the_first_stays() {
    let h = Harness::new();
    push(&h, A, vec![create(1, A, NOW as u64)]).await;
    let mut changed = create(1, A, NOW as u64);
    changed["payload"]["name"] = json!("other");
    let r = push(&h, A, vec![changed]).await;
    assert_eq!(r["rejected"][0]["code"], "op_conflict");
    let out = h.out("counter_list", json!({})).await;
    assert_eq!(out["counters"][0]["name"], "water");
}

#[tokio::test]
async fn bad_ops_are_rejected_one_by_one_and_the_rest_is_stored() {
    let h = Harness::new();
    let future = incr(2, A, NOW as u64 + 25 * 3_600_000, 1);
    let wrong_device = incr(3, B, NOW as u64, 1); // pushed claiming HLC of A below
    let mut mismatch = wrong_device.clone();
    mismatch["hlc"] = json!(format!("{:015}-00000-{A}", NOW));
    let bad_payload = wire_op(
        4,
        A,
        NOW as u64,
        "counter.incr",
        json!({"counter_id": "nope"}),
    );
    let long_kind = wire_op(5, A, NOW as u64, &"k".repeat(65), json!({}));
    let unknown = wire_op(6, A, NOW as u64, "future.thing", json!({"x": [1, 2]}));
    let sealed = wire_op(
        7,
        A,
        NOW as u64,
        "period.close",
        json!({"label": "x", "grand_total": 0, "counters": []}),
    );
    let r = push(
        &h,
        A,
        vec![
            create(1, A, NOW as u64),
            future,
            mismatch,
            bad_payload,
            long_kind,
            unknown,
            sealed,
        ],
    )
    .await;
    let codes: Vec<&str> = r["rejected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "hlc_in_future",
            "invalid_op",
            "invalid_op",
            "invalid_op",
            "sealed_forbidden"
        ]
    );
    assert_eq!(
        r["accepted"].as_array().unwrap().len(),
        2,
        "the good op and the unknown kind are stored"
    );
    // unknown kinds come back verbatim
    let ops = pull_all(&h).await;
    assert!(
        ops.iter()
            .any(|o| o["kind"] == "future.thing" && o["payload"] == json!({"x": [1, 2]}))
    );
}

#[tokio::test]
async fn a_device_cannot_forge_a_seal() {
    let h = Harness::new();
    let mut forged = wire_op(
        9,
        A,
        NOW as u64,
        "counter.create",
        json!({"id": C1, "name": "x"}),
    );
    forged["seal"] = json!({"seq": 1, "prev_hash": "0".repeat(64), "hash": "f".repeat(64)});
    let r = push(&h, A, vec![forged]).await;
    assert_eq!(r["rejected"][0]["code"], "sealed_forbidden");
}

#[tokio::test]
async fn pull_pages_and_has_more() {
    let h = Harness::new();
    let mut ops = vec![create(1, A, NOW as u64)];
    for i in 2..=7 {
        ops.push(incr(i, A, NOW as u64 + u64::from(i), 1));
    }
    push(&h, A, ops).await;
    let r = h
        .get("/api/v1/sync/pull?after=0&limit=3", &h.read)
        .await
        .json();
    assert_eq!(r["ops"].as_array().unwrap().len(), 3);
    assert_eq!(r["has_more"], true);
    assert_eq!(r["next_cursor"], 3);
    let r = h
        .get("/api/v1/sync/pull?after=6&limit=3", &h.read)
        .await
        .json();
    assert_eq!(r["ops"].as_array().unwrap().len(), 1);
    assert_eq!(r["has_more"], false);
}

/// The headline guarantee: two offline devices with concurrent edits end up with the same state as the
/// server, whatever the order in which they exchange ops, through the real endpoints and the WASM engine.
#[tokio::test]
async fn two_devices_converge_to_identical_state() {
    let h = Harness::new();
    let t = NOW as u64;
    // device A: create + incr, then renames "A name" at t+10; device B (offline): incr and renames "B name" at t+20
    let a_ops = vec![
        create(1, A, t),
        incr(2, A, t + 1, 2),
        wire_op(
            3,
            A,
            t + 10,
            "counter.rename",
            json!({"id": C1, "name": "A name"}),
        ),
    ];
    let b_ops = vec![
        incr(4, B, t + 2, 5),
        wire_op(
            5,
            B,
            t + 20,
            "counter.rename",
            json!({"id": C1, "name": "B name"}),
        ),
        incr(6, B, t + 21, -1),
    ];
    push(&h, A, a_ops.clone()).await;
    push(&h, B, b_ops.clone()).await;
    let server = h.out("counter_list", json!({})).await;
    assert_eq!(
        server["counters"][0]["name"], "B name",
        "last writer wins by HLC"
    );
    assert_eq!(server["grand_total"], 6);
    // each device pulls everything (its own ops too) and folds it with the same code the server runs
    let all = pull_all(&h).await;
    let ctx = json!({"now": NOW, "tz_offset_min": 60, "device": A, "id_base": "0190bbbb-0000-7000-8000-000000000001"}).to_string();
    for order in [all.clone(), all.iter().rev().cloned().collect::<Vec<_>>()] {
        let mut e = Engine::<Counter>::new();
        e.apply_ops(&Value::Array(order).to_string()).unwrap();
        let q = e
            .snapshot_queries(r#"[{"name":"counter_list"}]"#, &ctx)
            .unwrap();
        assert_eq!(serde_json::from_str::<Value>(&q).unwrap()[0], server);
    }
}

#[tokio::test]
async fn undo_syncs_as_a_void_op_and_converges() {
    let h = Harness::new();
    let c = h.out("counter_create", json!({"name": "a"})).await;
    let id = c["id"].clone();
    let i = h
        .out("counter_incr", json!({"counter_id": id, "by": 3}))
        .await;
    h.out("counter_undo", json!({"counter_id": id})).await;
    assert_eq!(
        h.out("counter_get", json!({"counter_id": id})).await["total"],
        0
    );
    let ops = pull_all(&h).await;
    let void = ops.iter().find(|o| o["kind"] == "void").unwrap();
    assert_eq!(void["payload"]["target"], i["op_id"]);
}

#[tokio::test]
async fn sse_first_event_carries_the_cursor() {
    use futures::StreamExt;
    let h = Harness::new();
    push(&h, A, vec![create(1, A, NOW as u64)]).await;
    let req = axum::http::Request::builder()
        .method(Method::GET)
        .uri("/api/v1/sync/events")
        .header("authorization", format!("Bearer {}", h.read))
        .body(axum::body::Body::empty())
        .unwrap();
    let res = tower::ServiceExt::oneshot(h.router.clone(), req)
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert!(
        res.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let mut body = res.into_body().into_data_stream();
    let first = tokio::time::timeout(std::time::Duration::from_secs(5), body.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let text = String::from_utf8_lossy(&first).into_owned();
    assert!(text.contains("event: ops-available"), "{text}");
    assert!(text.contains("\"cursor\":1"), "{text}");
}

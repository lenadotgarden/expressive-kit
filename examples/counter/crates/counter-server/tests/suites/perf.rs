//! Write latency of the commit path at scale. Ignored by default: run with
//! `cargo test --release -p counter-server --test api perf -- --ignored --nocapture`.
//!
//! The numbers are printed (`PERF ...` lines) and recorded in `docs/PERFORMANCE.md`.

use super::common::*;
use kit_registry::Scope;
use kit_server::auth::AuthInfo;
use serde_json::json;
use std::time::Instant;

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

/// Fill the log with `n` increment ops spread over 20 counters, straight into SQLite.
async fn prefill(h: &Harness, n: usize) -> Vec<String> {
    let mut ids = Vec::new();
    for i in 0..20 {
        let o = h
            .out("counter_create", json!({"name": format!("c{i}")}))
            .await;
        ids.push(o["id"].as_str().unwrap().to_owned());
    }
    let dev = "0190aaaa-0000-7000-8000-000000000001";
    let mut batch = Vec::new();
    for k in 0..n {
        let w = wire_op(
            u32::try_from(k + 1).unwrap(),
            dev,
            1_700_000_000_000 + k as u64,
            "counter.incr",
            json!({"counter_id": ids[k % ids.len()], "by": 1}),
        );
        batch.push(serde_json::from_value::<kit_oplog::Op<counter_domain::CounterOp>>(w).unwrap());
        if batch.len() == 5000 {
            h.app.store().append(&batch).unwrap();
            batch.clear();
        }
    }
    h.app.store().append(&batch).unwrap();
    h.app.catch_up().await.unwrap();
    ids
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
async fn write_latency_at_scale() {
    for n in [10_000_usize, 50_000, 100_000] {
        let h = Harness::new();
        let ids = prefill(&h, n).await;
        let auth = AuthInfo::new(1, "bench", Scope::Admin);
        let app = h.app.clone();
        let samples = tokio::task::spawn_blocking(move || {
            let mut t = Vec::new();
            for i in 0..65 {
                let start = Instant::now();
                app.0
                    .execute_sync(
                        &auth,
                        "counter_incr",
                        json!({"counter_id": ids[i % ids.len()], "by": 1}),
                        None,
                        false,
                    )
                    .unwrap();
                if i >= 5 {
                    t.push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
            t
        })
        .await
        .unwrap();
        let mut s = samples;
        println!(
            "PERF write ops={n} p50={:.2}ms p95={:.2}ms max={:.2}ms",
            pct(&mut s, 0.5),
            pct(&mut s, 0.95),
            pct(&mut s, 1.0)
        );
    }
}

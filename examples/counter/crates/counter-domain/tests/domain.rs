//! Domain tests: commands through the JSON engine (what WASM runs), convergence of the fold under any
//! delivery order (property tests), undo/delete semantics and the sealed period close.

use counter_domain::{COMMANDS, Counter, CounterOp, view};
use kit_hlc::{CivilDate, Hlc, Id};
use kit_oplog::testkit::assert_converges;
use kit_oplog::{Op, OpLog, Origin};
use kit_registry::engine::Engine;
use kit_registry::{CommandSet, ExecOpts, Registry, Scope};
use proptest::prelude::*;
use serde_json::{Value, json};

const DEVICE: &str = "0190aaaa-0000-7000-8000-0000000000d1";
const NOON: i64 = 1_797_681_600_000; // 2026-12-19 12:00 UTC

fn ctx(now: i64, n: u32) -> String {
    json!({"now": now, "tz_offset_min": 60, "device": DEVICE,
           "id_base": format!("0190bbbb-0000-7000-8000-{n:04x}00000000")})
    .to_string()
}

fn run(e: &mut Engine<Counter>, name: &str, input: &Value, n: u32) -> Value {
    let text = e
        .dispatch_apply(name, &input.to_string(), &ctx(NOON, n))
        .unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["output"].clone()
}

fn fail(e: &mut Engine<Counter>, name: &str, input: &Value, n: u32) -> String {
    e.dispatch_apply(name, &input.to_string(), &ctx(NOON, n))
        .unwrap_err()
        .code
        .to_owned()
}

#[test]
fn create_incr_undo_through_the_engine() {
    let mut e = Engine::<Counter>::new();
    let c = run(&mut e, "counter_create", &json!({"name": "  Water  "}), 1);
    assert_eq!(c["name"], "Water", "names are trimmed");
    let id = c["id"].clone();
    run(&mut e, "counter_incr", &json!({"counter_id": id}), 2);
    let r = run(
        &mut e,
        "counter_incr",
        &json!({"counter_id": id, "by": 4}),
        3,
    );
    assert_eq!(r["counter"]["total"], 5);
    let u = run(&mut e, "counter_undo", &json!({"counter_id": id}), 4);
    assert_eq!(u["undone"], r["op_id"], "undo targets the latest increment");
    assert_eq!(
        run(&mut e, "counter_get", &json!({"counter_id": id}), 5)["total"],
        1
    );
    // undoing again takes the first one; a third undo has nothing to undo
    run(&mut e, "counter_undo", &json!({"counter_id": id}), 6);
    assert!(run(&mut e, "counter_undo", &json!({"counter_id": id}), 7)["undone"].is_null());
    assert_eq!(run(&mut e, "counter_list", &json!({}), 8)["grand_total"], 0);
}

#[test]
fn validation_and_not_found_have_stable_codes() {
    let mut e = Engine::<Counter>::new();
    assert_eq!(
        fail(&mut e, "counter_create", &json!({"name": " "}), 1),
        "invalid_value"
    );
    assert_eq!(fail(&mut e, "counter_create", &json!({}), 2), "bad_input");
    assert_eq!(
        fail(&mut e, "counter_incr", &json!({"counter_id": DEVICE}), 3),
        "not_found"
    );
    let id = run(&mut e, "counter_create", &json!({"name": "a"}), 4)["id"].clone();
    assert_eq!(
        fail(
            &mut e,
            "counter_incr",
            &json!({"counter_id": id, "by": 0}),
            5
        ),
        "invalid_value"
    );
    assert_eq!(
        fail(
            &mut e,
            "counter_incr",
            &json!({"counter_id": id, "by": 2_000_000}),
            6
        ),
        "invalid_value"
    );
    assert_eq!(fail(&mut e, "nope", &json!({}), 7), "unknown_command");
}

#[test]
fn delete_is_a_tombstone_and_voiding_it_restores() {
    let mut e = Engine::<Counter>::new();
    let id = run(&mut e, "counter_create", &json!({"name": "a"}), 1)["id"].clone();
    run(
        &mut e,
        "counter_incr",
        &json!({"counter_id": id, "by": 3}),
        2,
    );
    let d = run(&mut e, "counter_delete", &json!({"counter_id": id}), 3);
    assert!(d["op_id"].is_string());
    assert_eq!(
        run(&mut e, "counter_list", &json!({}), 4)["counters"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        fail(&mut e, "counter_get", &json!({"counter_id": id}), 5),
        "not_found"
    );
    // deleting again is a no-op
    assert!(run(&mut e, "counter_delete", &json!({"counter_id": id}), 6)["op_id"].is_null());
    // voiding the delete op brings everything back, including the increments
    let ops: Vec<Value> = serde_json::from_str(&e.export_ops()).unwrap();
    assert!(ops.iter().any(|o| o["kind"] == "counter.delete"));
    let void = json!({
        "id": "0190cccc-0000-7000-8000-000000000001", "device": DEVICE,
        "hlc": format!("{:015}-00000-{DEVICE}", NOON + 10_000), "recorded_at": NOON, "occurred_at": NOON,
        "tz_offset_min": 60, "local_date": "2026-12-19", "kind": "void",
        "payload": {"target": d["op_id"]}, "v": 1
    });
    e.apply_ops(&json!([void]).to_string()).unwrap();
    assert_eq!(
        run(&mut e, "counter_get", &json!({"counter_id": id}), 7)["total"],
        3
    );
}

#[test]
fn scopes_and_flags_of_the_table() {
    let by = |n: &str| COMMANDS.iter().find(|c| c.name == n).unwrap();
    assert_eq!(by("counter_list").scope, Scope::Read);
    assert!(by("counter_delete").needs_confirmation);
    assert_eq!(by("period_close").scope, Scope::Admin);
    let log = OpLog::<Counter>::new();
    let c = Counter::ctx_from_env(&log, serde_json::from_str(&ctx(NOON, 1)).unwrap());
    let e = Registry::<Counter>::dispatch_checked(
        &log,
        &c,
        Scope::Write,
        ExecOpts {
            confirmed: true,
            has_idempotency_key: true,
        },
        "period_close",
        json!({"label": "x"}),
    )
    .unwrap_err();
    assert_eq!(e.code(), "forbidden");
}

#[test]
fn a_period_close_minted_on_a_device_is_not_accepted_as_a_replica_fact() {
    // Sealed commands are server only: the WASM engine can compute the preview but its unsealed op does
    // not extend the chain, so applying it fails loudly instead of forking the ledger.
    let mut e = Engine::<Counter>::new();
    run(&mut e, "counter_create", &json!({"name": "a"}), 1);
    let text = e
        .dispatch("period_close", r#"{"label":"2026-12"}"#, &ctx(NOON, 2))
        .unwrap();
    let ops = serde_json::from_str::<Value>(&text).unwrap()["ops"].clone();
    let r: Value = serde_json::from_str(&e.apply_ops(&ops.to_string()).unwrap()).unwrap();
    assert_eq!(r["errors"][0]["code"], "chain_broken");
    assert!(e.verify_chain().contains("\"ok\":true"));
}

#[test]
fn a_sealed_close_is_listed_verified_and_never_undone() {
    let mut log = OpLog::<Counter>::new();
    let env: kit_registry::CtxEnv = serde_json::from_str(&ctx(NOON, 9)).unwrap();
    let c = Counter::ctx_from_env(&log, env);
    let out =
        Registry::<Counter>::dispatch(&log, &c, "counter_create", json!({"name": "a"})).unwrap();
    for op in out.ops {
        log.apply(op, Origin::Client).unwrap();
    }
    let c = Counter::ctx_from_env(&log, serde_json::from_str(&ctx(NOON, 10)).unwrap());
    let out = Registry::<Counter>::dispatch(&log, &c, "period_close", json!({"label": "2026-12"}))
        .unwrap();
    let sealed = log.seal(out.ops[0].clone());
    let id = sealed.id;
    log.apply(sealed, Origin::Server).unwrap();
    let c = Counter::ctx_from_env(&log, serde_json::from_str(&ctx(NOON, 11)).unwrap());
    let l = Registry::<Counter>::dispatch(&log, &c, "period_list", json!({}))
        .unwrap()
        .output;
    assert_eq!(l["periods"][0]["seq"], 1);
    assert_eq!(l["periods"][0]["label"], "2026-12");
    assert_eq!(
        Registry::<Counter>::dispatch(&log, &c, "ledger_verify", json!({}))
            .unwrap()
            .output["ok"],
        true
    );
    // a void aimed at the sealed op is refused
    let void = Op {
        id: Id::from_u128(0x99),
        device: Id::from_u128(0xd1),
        hlc: Hlc::new(NOON as u64 + 1, 0, Id::from_u128(0xd1)),
        recorded_at: NOON,
        occurred_at: NOON,
        tz_offset_min: 0,
        local_date: CivilDate::from_epoch_days(20_000),
        kind: CounterOp::Void(counter_domain::ops::Void { target: id }),
        v: 1,
        seal: None,
        entity_id: None,
    };
    assert_eq!(
        log.apply(void, Origin::Client).unwrap_err().code(),
        "conflict"
    );
}

// ---- property: convergence of the real domain under random concurrent histories ---------------------

#[derive(Debug, Clone)]
enum Act {
    Incr(u8, i8),
    Rename(u8, u8),
    Undo(u8),
    Delete(u8),
    VoidDelete,
}

fn arb() -> impl Strategy<Value = Act> {
    prop_oneof![
        (0..3u8, (-5..6i8).prop_filter("non zero", |n| *n != 0)).prop_map(|(c, n)| Act::Incr(c, n)),
        (0..3u8, 0..9u8).prop_map(|(c, n)| Act::Rename(c, n)),
        (0..3u8).prop_map(Act::Undo),
        (0..3u8).prop_map(Act::Delete),
        Just(Act::VoidDelete),
    ]
}

fn history(acts: &[Act]) -> Vec<Op<CounterOp>> {
    use counter_domain::ops::{CounterCreate, CounterDelete, CounterIncr, CounterRename, Void};
    let dev = |d: u128| Id::from_u128(0xd0 + d);
    let mk = |n: usize, d: u128, t: u64, kind: CounterOp| Op {
        id: Id::from_u128(0x1000 + n as u128),
        device: dev(d),
        hlc: Hlc::new(t, 0, dev(d)),
        recorded_at: 0,
        occurred_at: 0,
        tz_offset_min: 0,
        local_date: CivilDate::from_epoch_days(20_000),
        kind,
        v: 1,
        seal: None,
        entity_id: None,
    };
    let cid = |c: u8| Id::from_u128(0x50 + u128::from(c));
    let mut ops: Vec<Op<CounterOp>> = (0..3u8)
        .map(|c| {
            mk(
                c as usize,
                0,
                1,
                CounterOp::Create(CounterCreate {
                    id: cid(c),
                    name: format!("c{c}"),
                }),
            )
        })
        .collect();
    let mut incr_ids = Vec::new();
    let mut delete_ids = Vec::new();
    for (i, a) in acts.iter().enumerate() {
        let n = 10 + i;
        let t = 2 + i as u64;
        let d = (i % 3) as u128;
        let op = match a {
            Act::Incr(c, by) => {
                incr_ids.push(Id::from_u128(0x1000 + n as u128));
                mk(
                    n,
                    d,
                    t,
                    CounterOp::Incr(CounterIncr {
                        counter_id: cid(*c),
                        by: i64::from(*by),
                    }),
                )
            }
            Act::Rename(c, k) => mk(
                n,
                d,
                t,
                CounterOp::Rename(CounterRename {
                    id: cid(*c),
                    name: format!("n{k}"),
                }),
            ),
            Act::Undo(c) => {
                let target = incr_ids
                    .get(usize::from(*c) % incr_ids.len().max(1))
                    .copied()
                    .unwrap_or(Id::from_u128(7));
                mk(n, d, t, CounterOp::Void(Void { target }))
            }
            Act::Delete(c) => {
                delete_ids.push(Id::from_u128(0x1000 + n as u128));
                mk(n, d, t, CounterOp::Delete(CounterDelete { id: cid(*c) }))
            }
            Act::VoidDelete => {
                let target = delete_ids.first().copied().unwrap_or(Id::from_u128(8));
                mk(n, d, t, CounterOp::Void(Void { target }))
            }
        };
        ops.push(op);
    }
    ops
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn the_counter_fold_converges_under_any_delivery_order(acts in prop::collection::vec(arb(), 1..30), seed in 1u64..u64::MAX) {
        let ops = history(&acts);
        assert_converges::<Counter, _>(&ops, 6, seed, |log| format!("{:?}", view(log)));
    }
}

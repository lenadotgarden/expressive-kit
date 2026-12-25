//! K2, K3, K4, K6, K13 of the Tulip expectations, proven on a toy domain: open error codes, optional
//! envelope fields in the hash, the domain trait shape (seal policy, state validation, snapshots) and the
//! undo log (rollback equals the pristine log, speculation does not clone the state).

use kit_hlc::{CivilDate, Hlc, Id};
use kit_oplog::testkit::Rng;
use kit_oplog::{
    Applied, ChainHead, CoreError, Domain, LwwMap, Op, OpClass, OpLog, Origin, Result, SealPolicy,
    Undo, op_kinds, verify_chain,
};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Create {
    id: Id,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Rename {
    id: Id,
    name: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Add {
    id: Id,
    n: i64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Void {
    target: Id,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Close {
    total: i64,
}

op_kinds! {
    /// Toy payloads.
    enum Toy {
        "item.create" => Create(Create),
        "item.rename" => Rename(Rename),
        "item.add" => Add(Add),
        "void" => Void(Void),
        "period.close" => Close(Close),
    }
}

#[derive(Default, Clone, PartialEq, Debug)]
struct ToyState {
    created: BTreeMap<Id, Hlc>,
    names: LwwMap<Id, String>,
    adds: BTreeMap<Id, (Id, i64)>,
    closed_upto: Option<CivilDate>,
}

/// Same domain twice: `Fast` records undo steps, `Slow` relies on the default clone-based `apply_undoable`.
fn fold_op(s: &mut ToyState, op: &Op<Toy>) {
    match &op.kind {
        Toy::Create(c) => {
            let e = s.created.entry(c.id).or_insert(op.hlc);
            *e = (*e).min(op.hlc);
        }
        Toy::Rename(r) => {
            s.names.set(r.id, op.hlc, r.name.clone());
        }
        Toy::Add(a) => {
            s.adds.insert(op.id, (a.id, a.n));
        }
        Toy::Close(_) => s.closed_upto = Some(op.local_date),
        _ => {}
    }
}

struct Fast;
impl Domain for Fast {
    const NAME: &'static str = "fast";
    type Payload = Toy;
    type State = ToyState;
    const SNAPSHOT_FORMAT: u32 = 1;

    fn apply(s: &mut ToyState, op: &Op<Toy>) -> Result<()> {
        fold_op(s, op);
        Ok(())
    }

    fn apply_undoable(s: &mut ToyState, op: &Op<Toy>, undo: &mut Undo<ToyState>) -> Result<()> {
        match &op.kind {
            Toy::Create(c) => {
                let id = c.id;
                let prev = s.created.get(&id).copied();
                let prev_name = s.names.register(&id);
                undo.record(move |s| {
                    match prev {
                        Some(h) => s.created.insert(id, h),
                        None => s.created.remove(&id),
                    };
                    s.names.restore(id, prev_name);
                });
            }
            Toy::Rename(r) => {
                let id = r.id;
                let prev = s.names.register(&id);
                undo.record(move |s| s.names.restore(id, prev));
            }
            Toy::Add(_) => {
                let id = op.id;
                undo.record(move |s| {
                    s.adds.remove(&id);
                });
            }
            Toy::Close(_) => {
                let prev = s.closed_upto;
                undo.record(move |s| s.closed_upto = prev);
            }
            _ => {}
        }
        fold_op(s, op);
        Ok(())
    }

    fn seal_policy() -> SealPolicy {
        SealPolicy {
            sealed_kinds: &["period.close"],
        }
    }

    fn tombstone_target(p: &Toy) -> Option<Id> {
        match p {
            Toy::Void(v) => Some(v.target),
            _ => None,
        }
    }

    fn validate_op(s: &ToyState, op: &Op<Toy>, class: OpClass) -> Result<()> {
        if class == OpClass::Draft
            && let Some(upto) = s.closed_upto
            && op.local_date <= upto
        {
            return Err(CoreError::new(
                "period_closed",
                format!("{} is inside a closed period", op.local_date),
            ));
        }
        Ok(())
    }

    fn http_status(code: &str) -> Option<u16> {
        (code == "period_closed").then_some(423)
    }

    fn snapshot_encode(s: &ToyState) -> Result<Vec<u8>> {
        let v = serde_json::json!({
            "created": s.created.iter().map(|(k, h)| (k.to_string(), h.to_string())).collect::<Vec<_>>(),
            "names": s.names.iter().map(|(k, n)| (k.to_string(), n.clone(), s.names.stamp(k).map(|h| h.to_string()))).collect::<Vec<_>>(),
            "adds": s.adds.iter().map(|(k, (i, n))| (k.to_string(), i.to_string(), *n)).collect::<Vec<_>>(),
            "closed": s.closed_upto.map(|d| d.to_string()),
        });
        Ok(v.to_string().into_bytes())
    }

    fn snapshot_decode(b: &[u8]) -> Result<ToyState> {
        let bad = |e: &dyn std::fmt::Display| CoreError::Internal(e.to_string());
        let v: serde_json::Value = serde_json::from_slice(b).map_err(|e| bad(&e))?;
        let mut s = ToyState::default();
        for e in v["created"].as_array().unwrap() {
            s.created.insert(
                e[0].as_str().unwrap().parse().map_err(|e| bad(&e))?,
                e[1].as_str().unwrap().parse().map_err(|e| bad(&e))?,
            );
        }
        for e in v["names"].as_array().unwrap() {
            s.names.set(
                e[0].as_str().unwrap().parse().map_err(|e| bad(&e))?,
                e[2].as_str().unwrap().parse().map_err(|e| bad(&e))?,
                e[1].as_str().unwrap().to_owned(),
            );
        }
        for e in v["adds"].as_array().unwrap() {
            s.adds.insert(
                e[0].as_str().unwrap().parse().map_err(|e| bad(&e))?,
                (
                    e[1].as_str().unwrap().parse().map_err(|e| bad(&e))?,
                    e[2].as_i64().unwrap(),
                ),
            );
        }
        s.closed_upto = v["closed"].as_str().map(|d| d.parse().unwrap());
        Ok(s)
    }
}

struct Slow;
impl Domain for Slow {
    type Payload = Toy;
    type State = ToyState;
    fn apply(s: &mut ToyState, op: &Op<Toy>) -> Result<()> {
        fold_op(s, op);
        Ok(())
    }
    fn tombstone_target(p: &Toy) -> Option<Id> {
        Fast::tombstone_target(p)
    }
}

fn op(n: u128, t: u64, day: i32, kind: Toy) -> Op<Toy> {
    let dev = Id::from_u128(0xa);
    Op {
        id: Id::from_u128(n),
        device: dev,
        hlc: Hlc::new(t, u16::try_from(n % 60_000).unwrap_or(0), dev),
        recorded_at: t as i64,
        occurred_at: t as i64,
        tz_offset_min: 0,
        local_date: CivilDate::from_epoch_days(day),
        kind,
        v: 1,
        seal: None,
        entity_id: None,
    }
}

fn item(i: u128) -> Id {
    Id::from_u128(0x1000 + i)
}

fn random_ops(seed: u64, n: usize, first: u128) -> Vec<Op<Toy>> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::new();
    let mut adds: Vec<Id> = Vec::new();
    for k in 0..n {
        let id = first + k as u128;
        let t = 1_000 + id as u64;
        let it = item(u128::from(rng.next_u64() % 4));
        let o = match rng.next_u64() % 4 {
            0 => op(id, t, 20_000, Toy::Create(Create { id: it })),
            1 => op(
                id,
                t,
                20_000,
                Toy::Rename(Rename {
                    id: it,
                    name: format!("n{}", rng.next_u64() % 9),
                }),
            ),
            2 => {
                let o = op(id, t, 20_000, Toy::Add(Add { id: it, n: 1 }));
                adds.push(o.id);
                o
            }
            _ => {
                let target = adds
                    .get((rng.next_u64() as usize) % adds.len().max(1))
                    .copied()
                    .unwrap_or_else(|| Id::from_u128(1));
                op(id, t, 20_000, Toy::Void(Void { target }))
            }
        };
        out.push(o);
    }
    out
}

fn fingerprint<D: Domain<State = ToyState, Payload = Toy>>(
    l: &OpLog<D>,
) -> (ToyState, usize, ChainHead, Hlc, usize) {
    (
        l.state().clone(),
        l.op_count(),
        l.chain_head().clone(),
        l.max_hlc(),
        l.tombstones().len(),
    )
}

// ---------------------------------------------------------------------------------------------- K6

proptest! {
    #[test]
    fn rollback_restores_the_pristine_log_fast(seed in any::<u64>(), pre in 0usize..40, batch in 1usize..30) {
        let mut log = OpLog::<Fast>::new();
        for o in random_ops(seed, pre, 1) { log.apply(o, Origin::Replica).unwrap(); }
        let before = fingerprint(&log);
        let mut cp = log.checkpoint();
        for o in random_ops(seed ^ 0xff, batch, 1_000) { log.apply_tracked(o, Origin::Replica, &mut cp).unwrap(); }
        prop_assert!(log.op_count() >= before.1);
        log.rollback(cp);
        prop_assert_eq!(fingerprint(&log), before);
    }

    #[test]
    fn rollback_restores_the_pristine_log_default_clone_fallback(seed in any::<u64>(), pre in 0usize..30, batch in 1usize..20) {
        let mut log = OpLog::<Slow>::new();
        for o in random_ops(seed, pre, 1) { log.apply(o, Origin::Replica).unwrap(); }
        let before = fingerprint(&log);
        let mut cp = log.checkpoint();
        for o in random_ops(seed ^ 0xaa, batch, 1_000) { log.apply_tracked(o, Origin::Replica, &mut cp).unwrap(); }
        log.rollback(cp);
        prop_assert_eq!(fingerprint(&log), before);
    }

    #[test]
    fn tracked_apply_equals_plain_apply(seed in any::<u64>(), n in 0usize..50) {
        let ops = random_ops(seed, n, 1);
        let mut plain = OpLog::<Fast>::new();
        for o in ops.clone() { plain.apply(o, Origin::Replica).unwrap(); }
        let mut tracked = OpLog::<Fast>::new();
        let mut cp = tracked.checkpoint();
        for o in ops { tracked.apply_tracked(o, Origin::Replica, &mut cp).unwrap(); }
        prop_assert_eq!(fingerprint(&plain), fingerprint(&tracked));
    }
}

#[test]
fn speculation_shows_the_future_and_leaves_no_trace() {
    let mut log = OpLog::<Fast>::new();
    log.apply(
        op(1, 10, 20_000, Toy::Create(Create { id: item(0) })),
        Origin::Replica,
    )
    .unwrap();
    let before = fingerprint(&log);
    let total = log
        .speculate(
            [
                op(2, 11, 20_000, Toy::Add(Add { id: item(0), n: 5 })),
                op(3, 12, 20_000, Toy::Add(Add { id: item(0), n: 7 })),
            ],
            Origin::Replica,
            |l| l.state().adds.values().map(|(_, n)| n).sum::<i64>(),
        )
        .unwrap();
    assert_eq!(total, 12);
    assert_eq!(fingerprint(&log), before);
}

#[test]
fn apply_all_is_atomic_when_a_sealed_op_does_not_extend_the_chain() {
    let mut log = OpLog::<Fast>::new();
    let before = fingerprint(&log);
    let good = op(1, 10, 20_000, Toy::Add(Add { id: item(0), n: 1 }));
    // sealed kind without a seal: the chain check rejects it after `good` was applied
    let bad = op(2, 11, 20_000, Toy::Close(Close { total: 1 }));
    let err = log.apply_all([good, bad], Origin::Server).unwrap_err();
    assert!(matches!(err, CoreError::ChainBroken(_)), "{err}");
    assert_eq!(fingerprint(&log), before, "nothing of the batch survives");
}

#[test]
fn sealed_ops_and_voids_roll_back_with_the_chain_head() {
    let mut log = OpLog::<Fast>::new();
    let add = op(1, 10, 20_000, Toy::Add(Add { id: item(0), n: 1 }));
    log.apply(add.clone(), Origin::Replica).unwrap();
    let before = fingerprint(&log);
    let mut cp = log.checkpoint();
    let close = log.seal(op(2, 11, 20_000, Toy::Close(Close { total: 1 })));
    log.apply_tracked(close, Origin::Server, &mut cp).unwrap();
    log.apply_tracked(
        op(3, 12, 20_000, Toy::Void(Void { target: add.id })),
        Origin::Replica,
        &mut cp,
    )
    .unwrap();
    assert!(log.is_voided(&add.id));
    assert_eq!(log.chain_head().seq, 1);
    log.rollback(cp);
    assert!(!log.is_voided(&add.id));
    assert_eq!(fingerprint(&log), before);
    // and the same seal can be minted again: the head went back to genesis
    let again = log.seal(op(2, 11, 20_000, Toy::Close(Close { total: 1 })));
    assert_eq!(again.seal.as_ref().unwrap().seq, 1);
}

// ---------------------------------------------------------------------------------------------- K4

#[test]
fn seal_policy_decides_the_default_class() {
    assert_eq!(
        Fast::class(&Toy::Close(Close { total: 0 })),
        OpClass::Sealed
    );
    assert_eq!(
        Fast::class(&Toy::Add(Add { id: item(0), n: 1 })),
        OpClass::Draft
    );
    assert_eq!(
        Slow::class(&Toy::Close(Close { total: 0 })),
        OpClass::Draft,
        "empty policy"
    );
    assert_eq!(Fast::NAME, "fast");
}

#[test]
fn state_based_validation_runs_with_the_class_in_ingest() {
    let mut log = OpLog::<Fast>::new();
    let close = log.seal(op(1, 10, 20_000, Toy::Close(Close { total: 0 })));
    log.ingest(close, Origin::Server, 1_000_000).unwrap();
    // a draft dated inside the closed period is refused with the app's own code
    let late = op(2, 11, 19_999, Toy::Add(Add { id: item(0), n: 1 }));
    let e = log.ingest(late, Origin::Client, 1_000_000).unwrap_err();
    assert_eq!(e.code(), "period_closed");
    let fresh = op(3, 12, 20_001, Toy::Add(Add { id: item(0), n: 1 }));
    assert_eq!(
        log.ingest(fresh, Origin::Client, 1_000_000).unwrap(),
        Applied::New
    );
}

// ---------------------------------------------------------------------------------------------- K2

#[test]
fn open_codes_map_to_the_domain_status_then_to_the_kits_own() {
    kit_oplog::set_status_mapper(Fast::http_status);
    let e = CoreError::new("period_closed", "closed");
    assert_eq!(e.code(), "period_closed");
    assert_eq!(e.http_status(), 423, "domain mapping");
    assert_eq!(e.to_string(), "closed");
    assert_eq!(
        CoreError::new("needs_confirmation", "x").http_status(),
        403,
        "kit builtin"
    );
    assert_eq!(
        CoreError::new("unmapped_code", "x").http_status(),
        422,
        "default"
    );
    assert_eq!(CoreError::new("period_closed", "a"), e.clone().into_same());
}

trait IntoSame {
    fn into_same(self) -> Self;
}
impl IntoSame for CoreError {
    fn into_same(self) -> Self {
        match self {
            CoreError::Coded { code, .. } => CoreError::new(code, "a"),
            o => o,
        }
    }
}

// ---------------------------------------------------------------------------------------------- K3

#[test]
fn entity_id_and_number_are_covered_by_the_seal_and_optional_on_the_wire() {
    let head = ChainHead::genesis();
    let plain = head.seal(op(1, 10, 20_000, Toy::Close(Close { total: 1 })));
    let mut with_entity = op(1, 10, 20_000, Toy::Close(Close { total: 1 }));
    with_entity.entity_id = Some(item(9));
    let with_entity = head.seal(with_entity);
    let numbered = head.seal_numbered(
        op(1, 10, 20_000, Toy::Close(Close { total: 1 })),
        Some("2026-0001".into()),
    );
    let hashes = [&plain, &with_entity, &numbered].map(|o| o.seal.as_ref().unwrap().hash.clone());
    assert_eq!(
        hashes
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        3
    );
    // the optional fields are on the wire only when set
    let w = serde_json::to_value(&plain).unwrap();
    assert!(w.get("entity_id").is_none() && w["seal"].get("number").is_none());
    let w2 = serde_json::to_value(&numbered).unwrap();
    assert_eq!(w2["seal"]["number"], "2026-0001");
    let w3 = serde_json::to_value(&with_entity).unwrap();
    assert_eq!(w3["entity_id"], item(9).to_string());
    // and survive a round trip and chain verification
    let back: Op<Toy> = serde_json::from_value(w2).unwrap();
    assert_eq!(back, numbered);
    verify_chain([&numbered]).unwrap();
    // tampering with the number or entity breaks the chain
    let mut t = numbered.clone();
    t.seal.as_mut().unwrap().number = Some("2026-0002".into());
    assert!(verify_chain([&t]).is_err());
    let mut t = with_entity.clone();
    t.entity_id = Some(item(8));
    assert!(verify_chain([&t]).is_err());
}

#[test]
fn unknown_kinds_keep_kind_and_payload_verbatim() {
    let wire = serde_json::json!({
        "id": Id::from_u128(7).to_string(), "device": Id::from_u128(0xa).to_string(),
        "hlc": Hlc::new(5, 0, Id::from_u128(0xa)).to_string(), "recorded_at": 5, "occurred_at": 5,
        "tz_offset_min": 0, "local_date": "2024-01-01", "kind": "future.kind",
        "payload": {"x": [1, {"y": null}]}, "v": 3
    });
    let o: Op<Toy> = serde_json::from_value(wire.clone()).unwrap();
    assert!(matches!(o.kind, Toy::Unknown { .. }));
    assert_eq!(serde_json::to_value(&o).unwrap(), wire);
}

// --------------------------------------------------------------------------------------------- K13

#[test]
fn snapshot_plus_tail_replay_equals_a_full_replay() {
    let ops = random_ops(42, 120, 1);
    let mut full = OpLog::<Fast>::new();
    for o in ops.clone() {
        full.apply(o, Origin::Replica).unwrap();
    }
    // a sealed op in the middle, so the chain and sealed ids are part of the snapshot
    let mut head_log = OpLog::<Fast>::new();
    for o in &ops[..60] {
        head_log.apply(o.clone(), Origin::Replica).unwrap();
    }
    let close = head_log.seal(op(900, 5_000, 20_001, Toy::Close(Close { total: 3 })));
    head_log.apply(close.clone(), Origin::Server).unwrap();
    let bytes = head_log.snapshot().unwrap();

    let mut restored = OpLog::<Fast>::from_snapshot(&bytes).unwrap();
    assert_eq!(restored.op_count(), 61);
    assert_eq!(restored.chain_head(), head_log.chain_head());
    assert_eq!(restored.state(), head_log.state());
    // the tail applies on top; a second snapshot of the result matches a log that never restarted
    let mut straight = head_log.clone();
    for o in &ops[60..] {
        restored.apply(o.clone(), Origin::Replica).unwrap();
        straight.apply(o.clone(), Origin::Replica).unwrap();
    }
    assert_eq!(restored.state(), straight.state());
    assert_eq!(restored.op_count(), straight.op_count());
    assert_eq!(restored.chain_head(), straight.chain_head());
    assert_eq!(restored.max_hlc(), straight.max_hlc());
    // sealed ops stay unvoidable after a restore
    let e = restored
        .apply(
            op(901, 9_000, 20_000, Toy::Void(Void { target: close.id })),
            Origin::Replica,
        )
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    // wrong format or garbage is refused, never half loaded
    assert!(OpLog::<Slow>::from_snapshot(&bytes).is_err());
    assert!(OpLog::<Fast>::from_snapshot(b"no header").is_err());
}

// ------------------------------------------------------------------------------------- benchmark

/// "Validate a write against the state it would produce": the Lilac way (clone, apply to the clone) against the
/// undo log. Run: `cargo test --release -p kit-oplog --test undo_log bench -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark"]
fn bench_clone_versus_undo_log() {
    use std::time::Instant;
    for n in [10_000_usize, 50_000, 100_000] {
        let mut log = OpLog::<Fast>::new();
        for k in 0..n {
            let o = op(
                k as u128 + 1,
                1_000 + k as u64,
                20_000,
                Toy::Add(Add {
                    id: item(k as u128 % 20),
                    n: 1,
                }),
            );
            log.apply(o, Origin::Replica).unwrap();
        }
        let extra = |k: u128| {
            op(
                1_000_000 + k,
                9_000_000 + k as u64,
                20_000,
                Toy::Add(Add { id: item(1), n: 1 }),
            )
        };
        let runs = 15;
        let mut clone_ms = Vec::new();
        let mut undo_ms = Vec::new();
        for r in 0..runs {
            let t = Instant::now();
            let mut c = log.clone();
            c.apply(extra(r), Origin::Replica).unwrap();
            let total: i64 = c.state().adds.values().map(|(_, n)| n).sum();
            std::hint::black_box(total);
            clone_ms.push(t.elapsed().as_secs_f64() * 1000.0);
            let t = Instant::now();
            let total = log
                .speculate([extra(r)], Origin::Replica, |l| l.state().adds.len())
                .unwrap();
            std::hint::black_box(total);
            undo_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let med = |v: &mut Vec<f64>| {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v[v.len() / 2]
        };
        println!(
            "PERF speculate ops={n} clone_median={:.3}ms undo_median={:.3}ms",
            med(&mut clone_ms),
            med(&mut undo_ms)
        );
    }
}

#[test]
fn a_restored_log_verifies_its_tail_against_the_snapshot_head() {
    let mut log = OpLog::<Fast>::new();
    let c1 = log.seal(op(1, 10, 20_000, Toy::Close(Close { total: 1 })));
    log.apply(c1, Origin::Server).unwrap();
    let mut restored = OpLog::<Fast>::from_snapshot(&log.snapshot().unwrap()).unwrap();
    let c2 = restored.seal(op(2, 11, 20_001, Toy::Close(Close { total: 2 })));
    restored.apply(c2, Origin::Server).unwrap();
    let r = restored.verify_chain().unwrap();
    assert_eq!((r.len, r.head.seq), (2, 2));
    // the plain function, which starts at genesis, cannot see the first link any more
    assert!(verify_chain(restored.ops()).is_err());
}

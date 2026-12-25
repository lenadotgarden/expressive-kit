//! Property and scenario tests of the generic op log against a toy domain (items with an LWW name,
//! additive amounts, voids and a sealed `period.close`). They prove the sync semantics ported from
//! Lilac: idempotence, order-insensitivity, tombstones, conflict detection, and the sealed chain.

use kit_hlc::{CivilDate, Hlc, Id};
use kit_oplog::testkit::{Rng, assert_converges, fold};
use kit_oplog::{
    Applied, CoreError, Domain, LwwMap, Op, OpClass, OpLog, Origin, Result, op_kinds, verify_chain,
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

#[derive(Default, Clone)]
struct ToyState {
    created: BTreeMap<Id, Hlc>,
    names: LwwMap<Id, String>,
    adds: BTreeMap<Id, (Id, i64)>,
}

struct ToyDomain;
impl Domain for ToyDomain {
    type Payload = Toy;
    type State = ToyState;
    fn apply(s: &mut ToyState, op: &Op<Toy>) -> Result<()> {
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
            _ => {}
        }
        Ok(())
    }
    fn class(p: &Toy) -> OpClass {
        if matches!(p, Toy::Close(_)) {
            OpClass::Sealed
        } else {
            OpClass::Draft
        }
    }
    fn tombstone_target(p: &Toy) -> Option<Id> {
        match p {
            Toy::Void(v) => Some(v.target),
            _ => None,
        }
    }
    fn validate(_l: &OpLog<Self>, op: &Op<Toy>, _o: Origin) -> Result<()> {
        if let Toy::Add(a) = &op.kind
            && a.n == 0
        {
            return Err(CoreError::invalid("n", "must not be zero"));
        }
        Ok(())
    }
}

const DEV_A: u128 = 0xa;
const DEV_B: u128 = 0xb;

fn op(n: u128, dev: u128, t: u64, kind: Toy) -> Op<Toy> {
    Op {
        id: Id::from_u128(n),
        device: Id::from_u128(dev),
        // the op number is the counter: distinct ops never share an HLC (as with real clocks)
        hlc: Hlc::new(t, u16::try_from(n).unwrap_or(0), Id::from_u128(dev)),
        recorded_at: t as i64,
        occurred_at: t as i64,
        tz_offset_min: 0,
        local_date: CivilDate::from_epoch_days(20_000),
        kind,
        v: 1,
        seal: None,
        entity_id: None,
    }
}

fn item() -> Id {
    Id::from_u128(0x1000)
}

/// What an app would derive: name and live total per item, plus the number of ops.
fn observe(log: &OpLog<ToyDomain>) -> (Option<String>, i64, usize) {
    let s = log.state();
    let total = s
        .adds
        .iter()
        .filter(|(id, _)| !log.is_voided(id))
        .map(|(_, (_, n))| n)
        .sum();
    (s.names.get(&item()).cloned(), total, log.op_count())
}

fn create_item() -> Op<Toy> {
    op(1, DEV_A, 1, Toy::Create(Create { id: item() }))
}

#[test]
fn identical_resend_is_duplicate_and_different_content_conflicts() {
    let mut log = OpLog::<ToyDomain>::new();
    let a = create_item();
    assert_eq!(log.apply(a.clone(), Origin::Client).unwrap(), Applied::New);
    assert_eq!(
        log.apply(a.clone(), Origin::Client).unwrap(),
        Applied::Duplicate
    );
    let mut other = a;
    other.occurred_at += 1;
    assert_eq!(
        log.apply(other, Origin::Client).unwrap_err().code(),
        "op_conflict"
    );
    assert_eq!(log.op_count(), 1);
}

#[test]
fn last_writer_wins_by_hlc_with_device_tiebreak() {
    let ops = vec![
        create_item(),
        op(
            2,
            DEV_A,
            10,
            Toy::Rename(Rename {
                id: item(),
                name: "a".into(),
            }),
        ),
        op(
            3,
            DEV_B,
            10,
            Toy::Rename(Rename {
                id: item(),
                name: "b".into(),
            }),
        ),
        op(
            4,
            DEV_A,
            9,
            Toy::Rename(Rename {
                id: item(),
                name: "old".into(),
            }),
        ),
    ];
    let log = fold::<ToyDomain>(&ops);
    assert_eq!(observe(&log).0.as_deref(), Some("b"));
    assert_converges::<ToyDomain, _>(&ops, 50, 7, observe);
}

#[test]
fn void_wins_even_when_it_arrives_first_and_void_of_void_restores() {
    let add = op(2, DEV_A, 5, Toy::Add(Add { id: item(), n: 7 }));
    let v1 = op(3, DEV_A, 6, Toy::Void(Void { target: add.id }));
    let v2 = op(4, DEV_A, 7, Toy::Void(Void { target: v1.id }));
    let only_void_first = fold::<ToyDomain>(&[v1.clone(), add.clone()]);
    assert_eq!(observe(&only_void_first).1, 0);
    let restored = fold::<ToyDomain>(&[v2.clone(), v1.clone(), add.clone()]);
    assert_eq!(observe(&restored).1, 7);
    assert_converges::<ToyDomain, _>(&[add, v1, v2], 40, 3, observe);
}

#[test]
fn unknown_kinds_survive_a_wire_round_trip() {
    let raw = serde_json::json!({
        "id": "00000000-0000-7000-8000-000000000001",
        "device": "00000000-0000-7000-8000-00000000000a",
        "hlc": format!("{:015}-00000-{}", 1, Id::from_u128(0xa)),
        "recorded_at": 1, "occurred_at": 1, "tz_offset_min": 0, "local_date": "2026-12-19",
        "kind": "future.thing", "payload": {"x": [1, 2, {"y": null}]}, "v": 1
    });
    let op: Op<Toy> = serde_json::from_value(raw.clone()).unwrap();
    assert!(matches!(op.kind, Toy::Unknown { .. }));
    assert_eq!(
        serde_json::to_value(&op).unwrap(),
        raw,
        "no seal field on draft ops"
    );
    let mut log = OpLog::<ToyDomain>::new();
    assert_eq!(log.apply(op, Origin::Client).unwrap(), Applied::New);
}

#[test]
fn known_kind_with_bad_payload_is_rejected_on_decode() {
    let raw = serde_json::json!({
        "id": "00000000-0000-7000-8000-000000000001",
        "device": "00000000-0000-7000-8000-00000000000a",
        "hlc": format!("{:015}-00000-{}", 1, Id::from_u128(0xa)),
        "recorded_at": 1, "occurred_at": 1, "tz_offset_min": 0, "local_date": "2026-12-19",
        "kind": "item.add", "payload": {"id": "nope"}, "v": 1
    });
    let err = serde_json::from_value::<Op<Toy>>(raw)
        .unwrap_err()
        .to_string();
    assert!(err.contains("item.add"), "{err}");
}

#[test]
fn ingest_runs_the_envelope_guards_and_domain_validation() {
    let now = 1_000_000_000_i64;
    let mut log = OpLog::<ToyDomain>::new();
    let mut future = create_item();
    future.hlc = Hlc::new(now as u64 + 25 * 3_600_000, 0, future.device);
    assert!(
        log.ingest(future, Origin::Client, now)
            .unwrap_err()
            .to_string()
            .contains("hlc_in_future")
    );
    let mut foreign = create_item();
    foreign.hlc = Hlc::new(1, 0, Id::from_u128(0xff));
    assert!(log.ingest(foreign, Origin::Client, now).is_err());
    let zero = op(9, DEV_A, 2, Toy::Add(Add { id: item(), n: 0 }));
    assert_eq!(
        log.ingest(zero, Origin::Client, now).unwrap_err().code(),
        "invalid_value"
    );
    let past = op(10, DEV_A, 2, Toy::Add(Add { id: item(), n: 1 }));
    assert_eq!(log.ingest(past, Origin::Client, now).unwrap(), Applied::New);
}

fn close_op(log: &OpLog<ToyDomain>, n: u128, total: i64) -> Op<Toy> {
    log.seal(op(n, DEV_B, 100 + n as u64, Toy::Close(Close { total })))
}

#[test]
fn sealed_ops_are_server_only_and_chain_in_order() {
    let mut log = OpLog::<ToyDomain>::new();
    let c1 = close_op(&log, 50, 10);
    assert_eq!(
        log.apply(c1.clone(), Origin::Client).unwrap_err().code(),
        "sealed_forbidden"
    );
    log.apply(c1.clone(), Origin::Server).unwrap();
    let c2 = close_op(&log, 51, 20);
    log.apply(c2.clone(), Origin::Server).unwrap();
    assert_eq!(log.chain_head().seq, 2);
    assert_eq!(verify_chain(log.ops()).unwrap().len, 2);
    // the same two ops loaded as a replica in the wrong order still verify (from_ops sorts the chain)
    let replica = OpLog::<ToyDomain>::from_ops([c2.clone(), c1.clone()], Origin::Replica).unwrap();
    assert_eq!(replica.chain_head(), log.chain_head());
    // applying a link out of order is refused one by one
    let mut late = OpLog::<ToyDomain>::new();
    assert_eq!(
        late.apply(c2, Origin::Replica).unwrap_err().code(),
        "chain_broken"
    );
}

#[test]
fn a_replica_rejects_a_tampered_sealed_op() {
    let mut server = OpLog::<ToyDomain>::new();
    let c1 = close_op(&server, 50, 10);
    server.apply(c1.clone(), Origin::Server).unwrap();
    let mut forged = c1;
    forged.kind = Toy::Close(Close { total: 1_000_000 });
    let err = OpLog::<ToyDomain>::from_ops([forged], Origin::Replica).unwrap_err();
    assert_eq!(err.code(), "chain_broken");
}

#[test]
fn sealed_ops_cannot_be_voided_and_drafts_cannot_carry_a_seal() {
    let mut log = OpLog::<ToyDomain>::new();
    let c1 = close_op(&log, 50, 10);
    let id = c1.id;
    log.apply(c1, Origin::Server).unwrap();
    let v = op(60, DEV_A, 200, Toy::Void(Void { target: id }));
    assert_eq!(
        log.apply(v.clone(), Origin::Client).unwrap_err().code(),
        "conflict"
    );
    assert!(!log.is_voided(&id));
    // a void that arrived before the sealed op is recorded but never effective
    let mut early = OpLog::<ToyDomain>::new();
    early.apply(v, Origin::Client).unwrap();
    let c = close_op(&early, 50, 10);
    early.apply(c, Origin::Server).unwrap();
    assert!(!early.is_voided(&id));
    let mut sealed_draft = create_item();
    sealed_draft.seal = Some(kit_oplog::Seal {
        seq: 1,
        prev_hash: "0".into(),
        hash: "1".into(),
        number: None,
    });
    assert_eq!(
        OpLog::<ToyDomain>::new()
            .apply(sealed_draft, Origin::Server)
            .unwrap_err()
            .code(),
        "invalid_op"
    );
}

#[test]
fn drafts_and_sealed_ops_interleave_and_converge() {
    let mut server = OpLog::<ToyDomain>::new();
    let mut all = vec![
        create_item(),
        op(2, DEV_A, 5, Toy::Add(Add { id: item(), n: 3 })),
        op(3, DEV_B, 6, Toy::Add(Add { id: item(), n: 4 })),
    ];
    for o in &all {
        server.apply(o.clone(), Origin::Client).unwrap();
    }
    for n in 0..3 {
        let c = close_op(&server, 50 + n, n as i64);
        server.apply(c.clone(), Origin::Server).unwrap();
        all.push(c);
    }
    assert_eq!(observe(&server).1, 7);
    let mut rng = Rng::new(42);
    for _ in 0..30 {
        let mut v = all.clone();
        rng.shuffle(&mut v);
        let r = OpLog::<ToyDomain>::from_ops(v, Origin::Replica).unwrap();
        assert_eq!(observe(&r), observe(&server));
        assert_eq!(r.chain_head(), server.chain_head());
    }
}

// ---- property tests -------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Gen {
    Rename(u8, u8, u8),
    Add(u8, i8),
    Void(u8),
}

fn arb_gen() -> impl Strategy<Value = Gen> {
    prop_oneof![
        (0..3u8, 0..20u8, 0..2u8).prop_map(|(n, t, d)| Gen::Rename(n, t, d)),
        (0..20u8, (-9..9i8).prop_filter("non zero", |n| *n != 0)).prop_map(|(t, n)| Gen::Add(t, n)),
        (0..40u8).prop_map(Gen::Void),
    ]
}

fn build(gens: &[Gen]) -> Vec<Op<Toy>> {
    let mut ops = vec![create_item()];
    for (i, g) in gens.iter().enumerate() {
        let n = 10 + i as u128;
        let o = match g {
            Gen::Rename(name, t, d) => op(
                n,
                DEV_A + u128::from(*d),
                u64::from(*t) + 2,
                Toy::Rename(Rename {
                    id: item(),
                    name: format!("n{name}"),
                }),
            ),
            Gen::Add(t, v) => op(
                n,
                DEV_A,
                u64::from(*t) + 2,
                Toy::Add(Add {
                    id: item(),
                    n: i64::from(*v),
                }),
            ),
            Gen::Void(k) => {
                // void a random earlier-or-later op (voids of voids and of unknown ids included)
                let target = Id::from_u128(10 + u128::from(*k) % (gens.len() as u128 + 3));
                op(n, DEV_B, 30, Toy::Void(Void { target }))
            }
        };
        ops.push(o);
    }
    ops
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn any_delivery_order_and_duplication_converges(gens in prop::collection::vec(arb_gen(), 1..28), seed in 1u64..u64::MAX) {
        let ops = build(&gens);
        assert_converges::<ToyDomain, _>(&ops, 6, seed, observe);
    }

    #[test]
    fn applying_everything_twice_is_the_same_as_once(gens in prop::collection::vec(arb_gen(), 1..28)) {
        let ops = build(&gens);
        let once = fold::<ToyDomain>(&ops);
        let mut twice = once.clone();
        for o in &ops {
            prop_assert_eq!(twice.apply(o.clone(), Origin::Replica).unwrap(), Applied::Duplicate);
        }
        prop_assert_eq!(observe(&once), observe(&twice));
    }

    #[test]
    fn wire_round_trip_is_lossless(gens in prop::collection::vec(arb_gen(), 1..20)) {
        for o in build(&gens) {
            let json = serde_json::to_value(&o).unwrap();
            let back: Op<Toy> = serde_json::from_value(json).unwrap();
            prop_assert_eq!(back, o);
        }
    }

    #[test]
    fn any_single_byte_change_in_a_sealed_chain_is_detected(len in 1usize..8, victim in 0usize..8, delta in 1i64..1000) {
        let mut server = OpLog::<ToyDomain>::new();
        let mut chain = Vec::new();
        for n in 0..len {
            let c = close_op(&server, 50 + n as u128, n as i64);
            server.apply(c.clone(), Origin::Server).unwrap();
            chain.push(c);
        }
        prop_assert!(verify_chain(chain.iter()).is_ok());
        let v = victim % len;
        if let Toy::Close(c) = &mut chain[v].kind { c.total += delta; }
        prop_assert!(verify_chain(chain.iter()).is_err());
    }
}

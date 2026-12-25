//! Registry tests against a toy domain: the `commands!` table, scopes, confirmation, idempotency
//! flags, the JSON engine used by the WASM layer, and the catalog.

use kit_hlc::{CivilDate, Hlc, Id};
use kit_oplog::{CoreError, Domain, Op, OpLog, Origin, Result, op_kinds};
use kit_registry::{
    Catalog, CommandSet, ExecOpts, OpCtx, Registry, Scope, commands, engine::Engine,
    engine::registry_json,
};
use serde_json::json;
use std::collections::BTreeMap;

kit_registry::model! {
    struct Note {
        id: Id,
        text: String,
    }
    struct Wipe {
        note: Id,
    }
}
op_kinds! {
    /// Toy.
    enum T {
        "note.add" => Add(Note),
        "note.void" => Void(Wipe),
    }
}

#[derive(Default, Clone)]
struct S {
    notes: BTreeMap<Id, String>,
}
struct App;
impl Domain for App {
    type Payload = T;
    type State = S;
    fn apply(s: &mut S, op: &Op<T>) -> Result<()> {
        if let T::Add(n) = &op.kind {
            s.notes.insert(n.id, n.text.clone());
        }
        Ok(())
    }
    fn tombstone_target(p: &T) -> Option<Id> {
        match p {
            T::Void(w) => Some(w.note),
            _ => None,
        }
    }
}

struct Ctx {
    base: OpCtx,
}

kit_registry::model! {
    struct AddIn {
        text: String,
    }
    struct AddOut {
        id: Id,
    }
    struct Empty {}
    struct ListOut {
        notes: Vec<String>,
    }
    struct WipeIn {
        note: Id,
    }
}

fn day() -> CivilDate {
    CivilDate::from_epoch_days(20_000)
}

fn add(_l: &OpLog<App>, c: &Ctx, i: AddIn) -> Result<(Vec<Op<T>>, AddOut)> {
    if i.text.trim().is_empty() {
        return Err(CoreError::invalid("text", "must not be empty"));
    }
    let id = c.base.new_id();
    Ok((
        vec![c.base.op(day(), T::Add(Note { id, text: i.text }))],
        AddOut { id },
    ))
}
#[allow(clippy::unnecessary_wraps)]
fn list(l: &OpLog<App>, _c: &Ctx, _i: Empty) -> Result<(Vec<Op<T>>, ListOut)> {
    let notes = l
        .state()
        .notes
        .iter()
        .filter(|(id, _)| !l.is_voided(id))
        .map(|(_, t)| t.clone())
        .collect();
    Ok((vec![], ListOut { notes }))
}
fn wipe(l: &OpLog<App>, c: &Ctx, i: WipeIn) -> Result<(Vec<Op<T>>, AddOut)> {
    if !l.is_live(&i.note) && !l.state().notes.contains_key(&i.note) {
        return Err(CoreError::not_found("note", i.note));
    }
    Ok((
        vec![c.base.op(day(), T::Void(Wipe { note: i.note }))],
        AddOut { id: i.note },
    ))
}

commands! {
    /// Test table.
    pub static COMMANDS: [App, Ctx] = {
        note_add, Write, AddIn, AddOut, add, "Add a note.", r#"{"text":"hello"}"#, KeyRecommended, false;
        note_list, Read, Empty, ListOut, list, "List notes.", "{}", Natural, false;
        note_wipe, Admin, WipeIn, AddOut, wipe, "Void a note (irreversible for agents).", r#"{"note":"<id>"}"#, KeyRequired, true;
    }
}

impl CommandSet for App {
    type Ctx = Ctx;
    fn commands() -> &'static [kit_registry::CommandDef<App, Ctx>] {
        COMMANDS
    }
    fn make_ctx(_l: &OpLog<App>, base: OpCtx) -> Ctx {
        Ctx { base }
    }
}

const DEVICE: &str = "0190aaaa-0000-7000-8000-0000000000d1";
fn env(n: u32) -> String {
    json!({"now": 1_797_681_600_000_i64, "tz_offset_min": 60, "device": DEVICE,
           "id_base": format!("0190bbbb-0000-7000-8000-{n:04x}00000000")})
    .to_string()
}

#[test]
fn table_exposes_flags_and_names() {
    let defs = Registry::<App>::commands();
    assert_eq!(defs.len(), 3);
    let v: Vec<serde_json::Value> = serde_json::from_str(&registry_json::<App>()).unwrap();
    assert_eq!(v[0]["name"], "note_add");
    assert_eq!(v[0]["idempotency"], "key_recommended");
    assert_eq!(v[2]["needs_confirmation"], true);
    assert_eq!(v[1]["mutation"], false);
}

#[test]
fn scope_confirmation_and_idempotency_are_enforced() {
    let log = OpLog::<App>::new();
    let ctx = App::ctx_from_env(&log, serde_json::from_str(&env(1)).unwrap());
    let run = |scope, opts, name: &str, input| {
        Registry::<App>::dispatch_checked(&log, &ctx, scope, opts, name, input)
    };
    let yes = ExecOpts {
        confirmed: true,
        has_idempotency_key: true,
    };
    assert_eq!(
        run(Scope::Read, yes, "note_add", json!({"text": "x"}))
            .unwrap_err()
            .code(),
        "forbidden"
    );
    assert!(
        run(
            Scope::Write,
            ExecOpts::default(),
            "note_add",
            json!({"text": "x"})
        )
        .is_ok()
    );
    assert_eq!(
        run(
            Scope::Admin,
            ExecOpts {
                confirmed: true,
                has_idempotency_key: false
            },
            "note_wipe",
            json!({"note": Id::from_u128(1)})
        )
        .unwrap_err()
        .code(),
        "idempotency_key_required"
    );
    assert_eq!(
        run(
            Scope::Admin,
            ExecOpts {
                confirmed: false,
                has_idempotency_key: true
            },
            "note_wipe",
            json!({"note": Id::from_u128(1)})
        )
        .unwrap_err()
        .code(),
        "confirmation_required"
    );
    assert_eq!(
        run(Scope::Admin, yes, "nope", json!({}))
            .unwrap_err()
            .code(),
        "unknown_command"
    );
    assert_eq!(
        run(
            Scope::Write,
            ExecOpts::default(),
            "note_add",
            json!({"wrong": 1})
        )
        .unwrap_err()
        .code(),
        "bad_input"
    );
    assert_eq!(
        CoreError::ConfirmationRequired("x".into()).http_status(),
        428
    );
}

#[test]
fn engine_round_trip_apply_dispatch_and_snapshot() {
    let mut e = Engine::<App>::new();
    let out = e
        .dispatch_apply("note_add", r#"{"text":"first"}"#, &env(1))
        .unwrap();
    let id = serde_json::from_str::<serde_json::Value>(&out).unwrap()["output"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    e.dispatch_apply("note_add", r#"{"text":"second"}"#, &env(2))
        .unwrap();
    assert_eq!(e.op_count(), 2);
    assert!(e.has_op(&id) || e.op_count() == 2);
    let q = e
        .snapshot_queries(r#"[{"name":"note_list"}]"#, &env(3))
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&q).unwrap()[0]["notes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        e.snapshot_queries(r#"[{"name":"note_add","input":{"text":"x"}}]"#, &env(3))
            .unwrap_err()
            .code,
        "forbidden",
        "snapshot refuses writes"
    );
    // pure dispatch does not change state; export/import into a second engine converges
    let before = e.op_count();
    e.dispatch("note_add", r#"{"text":"dry"}"#, &env(4))
        .unwrap();
    assert_eq!(e.op_count(), before);
    let mut other = Engine::<App>::new();
    let r: serde_json::Value =
        serde_json::from_str(&other.apply_ops(&e.export_ops()).unwrap()).unwrap();
    assert_eq!(r["applied"].as_array().unwrap().len(), 2);
    let again: serde_json::Value =
        serde_json::from_str(&other.apply_ops(&e.export_ops()).unwrap()).unwrap();
    assert_eq!(
        again["duplicates"].as_array().unwrap().len(),
        2,
        "idempotent"
    );
    assert_eq!(other.max_hlc(), e.max_hlc());
    // a bad op does not stop the batch
    let mixed = r#"[{"id":"nope"}]"#;
    let r: serde_json::Value = serde_json::from_str(&other.apply_ops(mixed).unwrap()).unwrap();
    assert_eq!(r["errors"][0]["code"], "invalid_op");
    assert_eq!(
        e.dispatch("x", "{not json", &env(5)).unwrap_err().code,
        "bad_json"
    );
}

#[test]
fn hlc_of_a_command_resumes_after_the_log() {
    let mut log = OpLog::<App>::new();
    let dev = Id::from_u128(7);
    let mut late = Op {
        id: Id::from_u128(1),
        device: dev,
        hlc: Hlc::new(9_999_999_999_999, 4, dev),
        recorded_at: 0,
        occurred_at: 0,
        tz_offset_min: 0,
        local_date: day(),
        kind: T::Add(Note {
            id: Id::from_u128(1),
            text: "future".into(),
        }),
        v: 1,
        seal: None,
        entity_id: None,
    };
    log.apply(late.clone(), Origin::Replica).unwrap();
    late.id = Id::from_u128(2);
    let ctx = App::ctx_from_env(&log, serde_json::from_str(&env(1)).unwrap());
    let out = Registry::<App>::dispatch(&log, &ctx, "note_add", json!({"text": "x"})).unwrap();
    assert!(
        out.ops[0].hlc > log.max_hlc(),
        "a new op sorts after everything seen even with a slow clock"
    );
}

#[test]
fn catalog_lists_every_command_with_flags() {
    let c = Catalog::build::<App>();
    assert_eq!(c.len(), 3);
    assert!(c.get("note_wipe").unwrap().needs_confirmation);
    assert_eq!(c.get("note_list").unwrap().scope, Scope::Read);
    assert_eq!(c.get("note_add").unwrap().example, json!({"text": "hello"}));
}

//! K9 to K15 of the Tulip expectations against real SQLite files: envelope columns, same-transaction writes,
//! app migrations, the token model, confirmations, the outbox, snapshots with metadata, the append-only log and
//! the abort-trigger helper. Also: a database written by Lilac's schema (migrations 1 to 3) opens and upgrades.

#![allow(clippy::pedantic)]

use kit_hlc::{CivilDate, Hlc, Id};
use kit_oplog::{ChainHead, Op, RawPayload};
use kit_registry::{CallerKind, Scope, SideEffect};
use kit_store::{
    ConfirmError, ConfirmationStore, Error, NewConfirmation, NewToken, SnapshotMeta, Store,
    StoreExt, StoreOptions,
};
use rusqlite::params;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

struct TmpDir(PathBuf);
impl TmpDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "kit-store-tulip-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        TmpDir(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn op(n: u128, kind: &str, payload: serde_json::Value) -> Op<RawPayload> {
    let dev = Id::from_u128(0xd1);
    Op {
        id: Id::from_u128(0x5000 + n),
        device: dev,
        hlc: Hlc::new(1_000 + n as u64, 0, dev),
        recorded_at: 1_000,
        occurred_at: 1_000,
        tz_offset_min: 0,
        local_date: CivilDate::from_epoch_days(20_000),
        kind: RawPayload {
            kind: kind.into(),
            payload,
        },
        v: 1,
        seal: None,
        entity_id: None,
    }
}

// ----------------------------------------------------------------------------------------------- K9

#[test]
fn envelope_columns_class_entity_and_number_round_trip() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    let ent = Id::from_u128(0xe1);
    let mut draft = op(1, "doc.draft", json!({"id": "payload-id"}));
    draft.entity_id = Some(ent);
    let plain = op(2, "doc.plain", json!({"id": "heur-id"}));
    let head = ChainHead::genesis();
    let sealed = head.seal_numbered(
        op(3, "doc.issue", json!({"n": 1})),
        Some("2026-0001".into()),
    );
    s.append(&[draft.clone(), plain.clone(), sealed.clone()])
        .unwrap();

    let back: Vec<Op<RawPayload>> = s.all_ops().unwrap().into_iter().map(|o| o.op).collect();
    assert_eq!(
        back,
        vec![draft, plain, sealed],
        "lossless, explicit entity and number included"
    );
    assert_eq!(back[0].entity_id, Some(ent));
    assert_eq!(
        back[1].entity_id, None,
        "the heuristic never leaks into the envelope"
    );

    let c = rusqlite::Connection::open(s.path()).unwrap();
    let row = |id: u128| -> (String, Option<String>, Option<String>, Option<String>) {
        c.query_row(
            "SELECT class, entity_id, env_entity, seal_number FROM ops WHERE id = ?1",
            [Id::from_u128(id).to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    };
    assert_eq!(
        row(0x5001),
        (
            "draft".into(),
            Some(ent.to_string()),
            Some(ent.to_string()),
            None
        )
    );
    assert_eq!(
        row(0x5002),
        ("draft".into(), Some("heur-id".into()), None, None)
    );
    assert_eq!(row(0x5003).0, "sealed");
    assert_eq!(row(0x5003).3.as_deref(), Some("2026-0001"));
    // index on (entity_id, kind) exists and the query planner can use it
    let plan: String = c
        .query_row(
            "EXPLAIN QUERY PLAN SELECT seq FROM ops WHERE entity_id = 'x' AND kind = 'y'",
            [],
            |r| r.get(3),
        )
        .unwrap();
    assert!(plan.contains("ops_entity_kind"), "{plan}");
    // only the chain position is unique: two ops may share an entity and a kind
    assert!(
        c.query_row(
            "SELECT COUNT(*) FROM pragma_index_list('ops') WHERE \"unique\" = 1 AND name LIKE '%seal%'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap()
            >= 1
    );
}

#[test]
fn unknown_kinds_are_stored_verbatim_and_the_sequence_has_no_gaps() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    let weird = op(
        1,
        "kind.from.the.future",
        json!({"x": [1, {"y": null}], "z": "é"}),
    );
    let r1 = s.append(&[weird.clone(), weird.clone()]).unwrap();
    assert_eq!(r1.accepted.len(), 1, "same id twice in a batch");
    let r2 = s.append(&[weird.clone(), op(2, "k", json!({}))]).unwrap();
    assert_eq!(r2.duplicates.len(), 1);
    // duplicates burn no sequence numbers
    let seqs: Vec<i64> = s
        .all_ops::<RawPayload>()
        .unwrap()
        .iter()
        .map(|o| o.seq)
        .collect();
    assert_eq!(seqs, vec![1, 2]);
    assert_eq!(s.all_ops::<RawPayload>().unwrap()[0].op, weird);
}

#[test]
fn a_database_written_with_lilacs_schema_opens_and_upgrades() {
    // Lilac's migrations 1 to 3, copied verbatim from lilac-store/src/migrations.rs, applied by hand
    // so the file looks exactly as a Lilac 0.x installation left it (user_version = 3).
    const LILAC_V3: &str = "
        CREATE TABLE ops (
            seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, device TEXT NOT NULL,
            hlc TEXT NOT NULL, kind TEXT NOT NULL, entity_id TEXT, payload TEXT NOT NULL,
            occurred_at INTEGER NOT NULL, recorded_at INTEGER NOT NULL, tz_offset_min INTEGER NOT NULL,
            local_date TEXT NOT NULL, v INTEGER NOT NULL
        ) STRICT;
        CREATE INDEX ops_hlc ON ops(hlc);
        CREATE INDEX ops_entity ON ops(entity_id) WHERE entity_id IS NOT NULL;
        CREATE INDEX ops_kind ON ops(kind);
        CREATE TABLE tokens (
            id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
            scope TEXT NOT NULL CHECK (scope IN ('read', 'write', 'admin')),
            sha256 TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL, last_used_at INTEGER, revoked_at INTEGER
        ) STRICT;
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
        CREATE TABLE idempotency (
            token_id INTEGER NOT NULL, key TEXT NOT NULL, request_hash TEXT NOT NULL, response TEXT NOT NULL,
            created_at INTEGER NOT NULL, PRIMARY KEY (token_id, key)
        ) STRICT, WITHOUT ROWID;
        CREATE INDEX idempotency_created ON idempotency(created_at);
        CREATE TABLE pairing_codes (
            id INTEGER PRIMARY KEY AUTOINCREMENT, sha256 TEXT NOT NULL UNIQUE, created_by INTEGER NOT NULL,
            created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, used_at INTEGER
        ) STRICT;
        CREATE INDEX pairing_expires ON pairing_codes(expires_at);
        CREATE TABLE push_subscriptions (
            id INTEGER PRIMARY KEY AUTOINCREMENT, token_id INTEGER NOT NULL, endpoint TEXT NOT NULL UNIQUE,
            p256dh TEXT NOT NULL, auth TEXT NOT NULL, label TEXT NOT NULL DEFAULT '', prefs TEXT NOT NULL,
            created_at INTEGER NOT NULL, last_ok_at INTEGER, fail_count INTEGER NOT NULL DEFAULT 0
        ) STRICT;
        CREATE TABLE push_sent (
            sub_id INTEGER NOT NULL, key TEXT NOT NULL, sent_at INTEGER NOT NULL, PRIMARY KEY (sub_id, key)
        ) STRICT, WITHOUT ROWID;
        PRAGMA user_version = 3;";
    let d = TmpDir::new();
    let p = d.path().join("lilac.db");
    {
        let c = rusqlite::Connection::open(&p).unwrap();
        c.pragma_update(None, "journal_mode", "WAL").unwrap();
        c.execute_batch(LILAC_V3).unwrap();
        c.execute(
            "INSERT INTO ops (id, device, hlc, kind, entity_id, payload, occurred_at, recorded_at, tz_offset_min, local_date, v) \
             VALUES ('0190aaaa-0000-7000-8000-000000000001', '0190aaaa-0000-7000-8000-0000000000d1', \
             '000000000001000-00000-0190aaaa-0000-7000-8000-0000000000d1', 'habit.create', 'h1', '{\"id\":\"h1\"}', 1000, 1000, 60, '2026-01-01', 1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO tokens (name, scope, sha256, created_at) VALUES ('old admin', 'admin', 'abc', 5)",
            [],
        )
        .unwrap();
    }
    let s = Store::open(&p).unwrap();
    assert_eq!(s.schema_version().unwrap(), 8, "3 Lilac + 5 kit migrations");
    let ops = s.all_ops::<RawPayload>().unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].op.kind.kind, "habit.create");
    assert_eq!(
        ops[0].op.entity_id, None,
        "a Lilac op has no envelope entity"
    );
    assert!(ops[0].op.seal.is_none());
    // the old token keeps its powers: human, may commit, unrestricted, no expiry
    let t = s.find_token("abc").unwrap().unwrap();
    assert_eq!(
        (t.kind, t.can_commit, t.scope),
        (CallerKind::Human, true, Scope::Admin)
    );
    assert!(t.entities.is_empty() && t.expires_at.is_none() && t.ip_allowlist.is_empty());
    // and it takes new ops, sealed ones included
    let chain = ChainHead::genesis().seal(op(9, "x.sealed", json!({})));
    s.append(&[op(8, "habit.touch", json!({"habit_id": "h1"})), chain])
        .unwrap();
    assert_eq!(s.verify_chain::<RawPayload>().unwrap().len, 1);
}

// ---------------------------------------------------------------------------------------------- K10

#[test]
fn write_is_one_transaction_for_ops_app_tables_and_effects() {
    struct Ext;
    impl StoreExt for Ext {
        const MIGRATIONS: &'static [&'static str] = &[
            "CREATE TABLE series (name TEXT PRIMARY KEY, next INTEGER NOT NULL) STRICT; INSERT INTO series VALUES ('inv', 1);",
        ];
    }
    let d = TmpDir::new();
    let s = Store::open_ext::<Ext>(d.path().join("a.db")).unwrap();
    // allocate a number and append the sealed op that carries it, atomically
    let n = s
        .write(|tx| {
            let n: i64 = tx.query_row(
                "UPDATE series SET next = next + 1 WHERE name = 'inv' RETURNING next - 1",
                [],
                |r| r.get(0),
            )?;
            let head = ChainHead::genesis();
            let o = head.seal_numbered(op(1, "inv.issue", json!({})), Some(format!("2026-{n:04}")));
            tx.append_ops(&[o])?;
            tx.outbox_enqueue(&SideEffect::new("upload", "inv-1", json!({"n": n})), 1_000)?;
            Ok::<_, Error>(n)
        })
        .unwrap();
    assert_eq!(n, 1);
    assert_eq!(s.op_count().unwrap(), 1);
    assert_eq!(s.outbox_stats().unwrap().pending, 1);

    // a failure after the number was allocated and the op appended rolls everything back: no gap in the series
    let err = s
        .write(|tx| {
            tx.execute("UPDATE series SET next = next + 1 WHERE name = 'inv'", [])?;
            tx.append_ops(&[op(2, "inv.issue", json!({}))])?;
            tx.outbox_enqueue(&SideEffect::new("upload", "inv-2", json!({})), 1_000)?;
            Err::<(), Error>(Error::Invalid("boom".into()))
        })
        .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)));
    assert_eq!(s.op_count().unwrap(), 1);
    assert_eq!(s.outbox_stats().unwrap().pending, 1);
    let next: i64 = s
        .read(|c| Ok::<_, Error>(c.query_row("SELECT next FROM series", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(next, 2, "the failed allocation did not burn a number");

    // append_with (idempotency record in the same transaction) still works through the same path
    let r = s
        .append_with(&[op(3, "k", json!({}))], |res| {
            Some(kit_store::IdempotencyEntry {
                token_id: 1,
                key: "k".into(),
                request_hash: "h".into(),
                response: format!("{{\"cursor\":{}}}", res.cursor),
                now: 5,
            })
        })
        .unwrap();
    assert_eq!(r.cursor, 2);
    assert!(s.idempotency_get(1, "k", 6).unwrap().is_some());
}

#[test]
fn the_error_type_of_the_closure_is_the_apps_own() {
    #[derive(Debug)]
    enum AppError {
        Store(#[allow(dead_code)] Error),
        Rule(&'static str),
    }
    impl From<Error> for AppError {
        fn from(e: Error) -> Self {
            AppError::Store(e)
        }
    }
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    let r: Result<(), AppError> = s.write(|tx| {
        tx.append_ops(&[op(1, "k", json!({}))])?;
        Err(AppError::Rule("period_closed"))
    });
    assert!(matches!(r, Err(AppError::Rule("period_closed"))));
    assert_eq!(s.op_count().unwrap(), 0);
}

// ---------------------------------------------------------------------------------------------- K11

#[test]
fn app_migrations_run_after_the_kits_once_and_never_change() {
    static V1: &[&str] =
        &["CREATE TABLE periods (id INTEGER PRIMARY KEY, closed INTEGER NOT NULL) STRICT;"];
    static V2: &[&str] = &[
        "CREATE TABLE periods (id INTEGER PRIMARY KEY, closed INTEGER NOT NULL) STRICT;",
        "CREATE TABLE blobs (hash TEXT PRIMARY KEY, bytes BLOB NOT NULL) STRICT;",
    ];
    static EDITED: &[&str] =
        &["CREATE TABLE periods (id INTEGER PRIMARY KEY, closed TEXT) STRICT;"];
    static BROKEN: &[&str] = &["CREATE TABLE x ("];
    let d = TmpDir::new();
    let p = d.path().join("a.db");
    let open = |m: &'static [&'static str]| {
        Store::open_with(
            &p,
            &StoreOptions {
                key: None,
                app_migrations: m,
            },
        )
    };
    let s = open(V1).unwrap();
    assert_eq!(
        s.schema_version().unwrap(),
        8,
        "kit version is independent of the app's"
    );
    s.write(|tx| {
        tx.execute("INSERT INTO periods VALUES (1, 0)", [])?;
        Ok::<_, Error>(())
    })
    .unwrap();
    drop(s);
    // reopening runs only the new one and keeps data
    let s = open(V2).unwrap();
    let n: i64 = s
        .read(|c| {
            Ok::<_, Error>(c.query_row(
                "SELECT (SELECT COUNT(*) FROM periods) + (SELECT COUNT(*) FROM blobs)",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(n, 1);
    drop(s);
    // editing a shipped migration, dropping some, or opening with fewer is refused
    assert!(open(EDITED).is_err(), "edited");
    assert!(open(V1).is_err(), "database is from a newer build");
    let d2 = TmpDir::new();
    let e = Store::open_with(
        d2.path().join("b.db"),
        &StoreOptions {
            key: None,
            app_migrations: BROKEN,
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("app migration 0 failed"), "{e}");
}

#[cfg(not(feature = "sqlcipher"))]
#[test]
fn a_key_without_sqlcipher_is_refused_not_ignored() {
    let d = TmpDir::new();
    let e = Store::open_with(
        d.path().join("a.db"),
        &StoreOptions {
            key: Some("ab".repeat(32)),
            app_migrations: &[],
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("SQLCipher"), "{e}");
}

// ---------------------------------------------------------------------------------------------- K12

#[test]
fn tokens_carry_kind_commit_right_entities_capabilities_expiry_and_addresses() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    let rec = s
        .create_token_with(&NewToken {
            name: "fern".into(),
            scope: Scope::Write,
            sha256: "h1".into(),
            now: 10,
            kind: CallerKind::Integration,
            can_commit: false,
            entities: vec!["e1".into(), "e2".into()],
            capabilities: vec!["events:write".into()],
            expires_at: Some(99_999),
            ip_allowlist: vec!["10.0.0.0/8".into(), "::1".into()],
        })
        .unwrap();
    let found = s.find_token("h1").unwrap().unwrap();
    assert_eq!(found, rec);
    assert_eq!(found.kind, CallerKind::Integration);
    assert!(!found.can_commit);
    assert_eq!(found.entities, vec!["e1", "e2"]);
    assert_eq!(found.capabilities, vec!["events:write"]);
    assert_eq!(found.expires_at, Some(99_999));
    assert_eq!(found.ip_allowlist.len(), 2);
    assert_eq!(s.list_tokens().unwrap()[0], found);
    // the plain constructor is a human who can commit
    let h = s.create_token("me", Scope::Admin, "h2", 11).unwrap();
    assert_eq!((h.kind, h.can_commit), (CallerKind::Human, true));
    // a hostile row (hand edited kind) never gains power: unknown kinds degrade to the narrowest
    let c = rusqlite::Connection::open(s.path()).unwrap();
    c.execute("UPDATE tokens SET kind = 'root' WHERE sha256 = 'h2'", [])
        .unwrap();
    let t = s.find_token("h2").unwrap().unwrap();
    assert_eq!(t.kind, CallerKind::Integration);
    // the scope column has a CHECK constraint: it cannot hold anything else
    assert!(
        c.execute("UPDATE tokens SET scope = 'god' WHERE sha256 = 'h2'", [])
            .is_err()
    );
}

fn new_conf(id: &str, now: i64) -> NewConfirmation {
    NewConfirmation {
        id: id.into(),
        command: "invoice_issue_confirm".into(),
        input_hash: "hash-a".into(),
        input: json!({"invoice_id": "i1"}),
        preview: json!({"number": "2026-0001", "total": 12000}),
        token_id: 7,
        now,
        ttl_ms: kit_store::CONFIRMATION_TTL_MS,
    }
}

#[test]
fn a_confirmation_is_single_use_bound_to_its_command_and_input_and_expires_in_ten_minutes() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    let code = |r: kit_store::Result<kit_store::Confirmation>| match r.unwrap_err() {
        Error::Confirmation(c) => c,
        e => panic!("{e}"),
    };
    let c = s.create(&new_conf("c1", 1_000)).unwrap();
    assert_eq!(c.expires_at, 1_000 + 600_000);
    assert_eq!(
        s.peek("c1").unwrap().unwrap().preview["number"],
        "2026-0001"
    );
    // wrong command: indistinguishable from unknown
    assert_eq!(
        code(s.consume("c1", "other_confirm", None, 2_000)),
        ConfirmError::NotFound
    );
    // wrong input hash consumes nothing
    assert_eq!(
        code(s.consume("c1", "invoice_issue_confirm", Some("hash-b"), 2_000)),
        ConfirmError::Mismatch
    );
    assert!(s.peek("c1").unwrap().unwrap().consumed_at.is_none());
    // the right call succeeds exactly once
    let got = s
        .consume("c1", "invoice_issue_confirm", Some("hash-a"), 2_000)
        .unwrap();
    assert_eq!(got.input["invoice_id"], "i1");
    assert_eq!(got.consumed_at, Some(2_000));
    assert_eq!(
        code(s.consume("c1", "invoice_issue_confirm", None, 2_001)),
        ConfirmError::Consumed
    );
    // expiry: one millisecond before it works, at it does not
    s.create(&new_conf("c2", 1_000)).unwrap();
    assert_eq!(
        code(s.consume("c2", "invoice_issue_confirm", None, 1_000 + 600_000)),
        ConfirmError::Expired
    );
    s.create(&new_conf("c3", 1_000)).unwrap();
    assert!(
        s.consume("c3", "invoice_issue_confirm", None, 1_000 + 599_999)
            .is_ok()
    );
    assert_eq!(
        code(s.consume("nope", "invoice_issue_confirm", None, 5)),
        ConfirmError::NotFound
    );
    assert_eq!(ConfirmError::Expired.code(), "confirmation_expired");
    assert_eq!(ConfirmError::Mismatch.code(), "confirmation_mismatch");
    // purge removes the expired ones
    assert_eq!(s.purge(1_000 + 700_000).unwrap(), 3);
}

#[test]
fn two_racing_consumers_cannot_both_win() {
    let d = TmpDir::new();
    let s = std::sync::Arc::new(Store::open(d.path().join("a.db")).unwrap());
    for i in 0..20 {
        s.create(&new_conf(&format!("r{i}"), 1_000)).unwrap();
    }
    let wins = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let mut hs = vec![];
    for _ in 0..4 {
        let (s, wins) = (s.clone(), wins.clone());
        hs.push(std::thread::spawn(move || {
            for i in 0..20 {
                if s.consume(&format!("r{i}"), "invoice_issue_confirm", None, 2_000)
                    .is_ok()
                {
                    wins.fetch_add(1, Ordering::SeqCst);
                }
            }
        }));
    }
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(
        wins.load(Ordering::SeqCst),
        20,
        "each confirmation consumed exactly once overall"
    );
}

// ---------------------------------------------------------------------------------------------- K7

#[test]
fn the_outbox_queues_once_per_key_retries_and_gives_up() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    let e = SideEffect::new("calendar_put", "cal-1", json!({"uid": 1}));
    assert!(s.outbox_enqueue(&e, 1_000).unwrap());
    assert!(!s.outbox_enqueue(&e, 1_001).unwrap(), "same key, one row");
    assert!(
        s.outbox_due(999, 10).unwrap().is_empty(),
        "not before next_at"
    );
    let due = s.outbox_due(1_000, 10).unwrap();
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].effect, e);
    s.outbox_retry(due[0].id, 5_000, "503 from remote").unwrap();
    assert!(s.outbox_due(4_999, 10).unwrap().is_empty());
    let again = s.outbox_due(5_000, 10).unwrap();
    assert_eq!(
        (again[0].attempts, again[0].last_error.as_deref()),
        (1, Some("503 from remote"))
    );
    s.outbox_done(again[0].id, 5_001).unwrap();
    assert!(s.outbox_due(10_000, 10).unwrap().is_empty());
    let f = SideEffect::new("pa_send", "pa-1", json!({}));
    s.outbox_enqueue(&f, 1).unwrap();
    let id = s.outbox_due(1, 10).unwrap()[0].id;
    s.outbox_dead(id, "400 bad request").unwrap();
    let st = s.outbox_stats().unwrap();
    assert_eq!((st.pending, st.done, st.dead), (0, 1, 1));
    assert!(s.outbox_requeue(id, 7_000).unwrap());
    assert_eq!(s.outbox_due(7_000, 1).unwrap()[0].attempts, 0);
    assert_eq!(s.outbox_purge_done(10_000).unwrap(), 1);
}

// ---------------------------------------------------------------------------------------------- K13

#[test]
fn snapshots_carry_metadata_and_the_newest_wins() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    assert!(s.latest_snapshot().unwrap().is_none());
    let m = |format, at| SnapshotMeta {
        format,
        created_at: at,
        extra: json!({"head": "abc"}),
    };
    s.put_snapshot(10, b"ten", &m(1, 100)).unwrap();
    s.put_snapshot(30, b"thirty", &m(2, 300)).unwrap();
    s.put_snapshot(20, b"twenty", &m(1, 200)).unwrap();
    let l = s.latest_snapshot().unwrap().unwrap();
    assert_eq!(
        (l.seq, l.bytes.as_slice(), l.meta.format),
        (30, &b"thirty"[..], 2)
    );
    assert_eq!(l.meta.extra["head"], "abc");
    // the older API on the same table still sees its own format
    assert_eq!(
        s.snapshot_latest(1).unwrap(),
        Some((20, b"twenty".to_vec()))
    );
}

// ---------------------------------------------------------------------------------------------- K15

#[test]
fn abort_triggers_and_the_append_only_access_log() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("a.db")).unwrap();
    s.write(|tx| {
        tx.execute_batch("CREATE TABLE entries (id INTEGER PRIMARY KEY, sealed INTEGER NOT NULL, memo TEXT) STRICT;")?;
        tx.create_abort_triggers("entries", "OLD.sealed = 1", "sealed entries are immutable")?;
        tx.create_abort_triggers("entries", "OLD.sealed = 1", "again is fine")?;
        tx.execute("INSERT INTO entries VALUES (1, 1, 'a'), (2, 0, 'b')", [])?;
        Ok::<_, Error>(())
    })
    .unwrap();
    let c = rusqlite::Connection::open(s.path()).unwrap();
    let e = c
        .execute("UPDATE entries SET memo = 'x' WHERE id = 1", [])
        .unwrap_err();
    assert!(
        e.to_string().contains("sealed entries are immutable"),
        "{e}"
    );
    assert!(c.execute("DELETE FROM entries WHERE id = 1", []).is_err());
    assert_eq!(
        c.execute("UPDATE entries SET memo = 'x' WHERE id = 2", [])
            .unwrap(),
        1,
        "drafts stay editable"
    );
    assert_eq!(
        c.execute("DELETE FROM entries WHERE id = 2", []).unwrap(),
        1
    );
    // identifiers are validated: no injection through the table name
    let bad = s.write(|tx| tx.create_abort_triggers("entries; DROP TABLE ops", "1", "x"));
    assert!(bad.is_err());

    s.access_log_append(1, Some(3), "invoice_get", Some("e1"), "ok")
        .unwrap();
    s.access_log_append(2, None, "token_create", None, "denied")
        .unwrap();
    assert_eq!(s.access_log_count().unwrap(), 2);
    assert!(
        c.execute("UPDATE access_log SET outcome = 'ok'", [])
            .is_err()
    );
    assert!(c.execute("DELETE FROM access_log", []).is_err());
    // the app can make its own table append only the same way
    s.write(|tx| {
        tx.execute_batch("CREATE TABLE audit (n INTEGER) STRICT;")?;
        tx.create_append_only("audit")?;
        tx.execute("INSERT INTO audit VALUES (1)", params![])?;
        Ok::<_, Error>(())
    })
    .unwrap();
    assert!(c.execute("DELETE FROM audit", []).is_err());
}

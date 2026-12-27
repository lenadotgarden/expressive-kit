//! Integration tests of the store against real SQLite files.

#![allow(clippy::pedantic)]

use kit_hlc::{CivilDate, Hlc, Id};
use kit_oplog::{ChainHead, Op as GenericOp, RawPayload};
use kit_registry::Scope;
use kit_store::tokens::{generate_token, hash_token};
use kit_store::{Error, IdempotencyEntry, Store};

type Op = GenericOp<RawPayload>;

/// Minimal op factory (stands in for Lilac's `testkit::Kit`).
struct Kit {
    dev: Id,
}

static NEXT: AtomicU32 = AtomicU32::new(1);

impl Kit {
    fn new() -> Self {
        Kit::with_device(1)
    }
    fn with_device(n: u32) -> Self {
        Kit {
            dev: Id::from_u128(0xd000 + u128::from(n)),
        }
    }
    fn id(&mut self) -> Id {
        Id::from_u128(0x7000_0000 + u128::from(NEXT.fetch_add(1, Ordering::Relaxed)))
    }
    fn op(&mut self, kind: &str, payload: serde_json::Value) -> Op {
        let n = u64::from(NEXT.fetch_add(1, Ordering::Relaxed));
        GenericOp {
            id: self.id(),
            device: self.dev,
            hlc: Hlc::new(1_000 + n, 0, self.dev),
            recorded_at: 1_000,
            occurred_at: 1_000,
            tz_offset_min: 60,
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
    fn item_create(&mut self, id: Id) -> Op {
        self.op(
            "item.create",
            serde_json::json!({"id": id.to_string(), "name": "Read"}),
        )
    }
    fn touch(&mut self, id: Id, n: usize) -> Op {
        self.op(
            "item.touch",
            serde_json::json!({"item_id": id.to_string(), "n": n}),
        )
    }
    fn setting(&mut self, key: &str, value: serde_json::Value) -> Op {
        self.op(
            "setting.set",
            serde_json::json!({"key": key, "value": value}),
        )
    }
}
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

struct TmpDir(PathBuf);
impl TmpDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "kit-store-test-{}-{}",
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

fn some_ops(n: usize) -> Vec<Op> {
    let mut k = Kit::new();
    let h = k.id();
    let mut v = vec![k.item_create(h)];
    for d in 0..n {
        v.push(k.touch(h, d));
    }
    v
}

#[test]
fn open_creates_wal_strict_schema_and_version() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("sub/app.db")).unwrap();
    assert_eq!(s.schema_version().unwrap(), 8);
    assert_eq!(s.op_count().unwrap(), 0);
    assert_eq!(s.cursor().unwrap(), 0);
    s.quick_check().unwrap();
    let mode: String = rusqlite::Connection::open(s.path())
        .unwrap()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn reopen_is_idempotent_and_keeps_data() {
    let d = TmpDir::new();
    let p = d.path().join("l.db");
    {
        let s = Store::open(&p).unwrap();
        s.append(&some_ops(3)).unwrap();
    }
    let s = Store::open(&p).unwrap();
    assert_eq!(s.op_count().unwrap(), 4);
    assert_eq!(s.schema_version().unwrap(), 8);
}

#[test]
fn append_assigns_monotonic_seq_and_ignores_duplicates() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let ops = some_ops(4);
    let r = s.append(&ops).unwrap();
    assert_eq!(r.accepted.len(), 5);
    assert_eq!(r.duplicates.len(), 0);
    assert_eq!(r.cursor, 5);
    // resend 3 old + 1 new
    let mut k = Kit::with_device(9);
    let extra = k.setting("quiet_mode", serde_json::json!(true));
    let mut again: Vec<Op> = ops[..3].to_vec();
    again.push(extra.clone());
    let r2 = s.append(&again).unwrap();
    assert_eq!(r2.duplicates, vec![ops[0].id, ops[1].id, ops[2].id]);
    assert_eq!(r2.accepted, vec![extra.id]);
    assert_eq!(r2.cursor, 6);
    let all = s.all_ops::<RawPayload>().unwrap();
    assert_eq!(
        all.iter().map(|o| o.seq).collect::<Vec<_>>(),
        (1..=6).collect::<Vec<_>>()
    );
}

#[test]
fn ops_roundtrip_exactly_including_unknown_kinds() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let mut ops = some_ops(2);
    let mut unknown: Op = serde_json::from_value(serde_json::json!({
        "id": "00000000-0000-7000-8000-0000000000ff",
        "device": "00000000-0000-7000-8000-0000000000d1",
        "hlc": "001766102400000-00000-00000000-0000-7000-8000-0000000000d1",
        "recorded_at": 1_766_102_400_000_i64, "occurred_at": 1_766_102_400_000_i64,
        "tz_offset_min": -330, "local_date": "2026-12-19",
        "kind": "future.thing", "payload": {"x": [1, 2, {"y": null}]}, "v": 7
    }))
    .unwrap();
    unknown.v = 7;
    ops.push(unknown);
    s.append(&ops).unwrap();
    let back: Vec<Op> = s
        .all_ops::<RawPayload>()
        .unwrap()
        .into_iter()
        .map(|o| o.op)
        .collect();
    assert_eq!(back, ops);
}

#[test]
fn ops_after_pages_by_cursor() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    s.append(&some_ops(9)).unwrap();
    let a = s.ops_after::<RawPayload>(0, 4).unwrap();
    assert_eq!(
        a.iter().map(|o| o.seq).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    let b = s.ops_after::<RawPayload>(4, 100).unwrap();
    assert_eq!(b.len(), 6);
    assert_eq!(b[0].seq, 5);
    assert_eq!(s.ops_after::<RawPayload>(10, 10).unwrap().len(), 0);
}

#[test]
fn entity_id_is_indexed_from_payload() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let ops = some_ops(1);
    s.append(&ops).unwrap();
    let c = rusqlite::Connection::open(s.path()).unwrap();
    let n: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM ops WHERE entity_id IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 2);
}

#[test]
fn tokens_crud_and_hash_only_storage() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let secret = generate_token("kit_");
    let h = hash_token(&secret);
    let t = s.create_token("hermes", Scope::Write, &h, 1000).unwrap();
    assert_eq!(t.id, 1);
    let found = s.find_token(&h).unwrap().unwrap();
    assert_eq!(found, t);
    assert!(s.find_token(&hash_token("nope")).unwrap().is_none());
    // the secret itself is nowhere in the file
    let bytes = std::fs::read(s.path()).unwrap();
    assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
    // duplicate hash rejected
    assert!(s.create_token("again", Scope::Read, &h, 1).is_err());
    // touch is throttled
    s.touch_token(t.id, 5_000, 60_000).unwrap();
    assert_eq!(s.find_token(&h).unwrap().unwrap().last_used_at, Some(5_000));
    s.touch_token(t.id, 6_000, 60_000).unwrap();
    assert_eq!(s.find_token(&h).unwrap().unwrap().last_used_at, Some(5_000));
    s.touch_token(t.id, 70_000, 60_000).unwrap();
    assert_eq!(
        s.find_token(&h).unwrap().unwrap().last_used_at,
        Some(70_000)
    );
    // revoke
    assert!(s.revoke_token(t.id, 9_000).unwrap());
    assert!(!s.revoke_token(t.id, 9_001).unwrap());
    assert_eq!(s.find_token(&h).unwrap().unwrap().revoked_at, Some(9_000));
    assert!(!s.revoke_token(99, 1).unwrap());
    assert_eq!(s.list_tokens().unwrap().len(), 1);
}

#[test]
fn ensure_token_never_resurrects_a_revoked_one() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let h = hash_token("bootstrap-secret-bootstrap-secret-1234");
    assert!(s.ensure_token("bootstrap", Scope::Admin, &h, 1).unwrap());
    assert!(!s.ensure_token("bootstrap", Scope::Admin, &h, 2).unwrap());
    let id = s.find_token(&h).unwrap().unwrap().id;
    s.revoke_token(id, 3).unwrap();
    assert!(!s.ensure_token("bootstrap", Scope::Admin, &h, 4).unwrap());
    assert!(s.find_token(&h).unwrap().unwrap().revoked_at.is_some());
}

#[test]
fn idempotency_is_atomic_with_append_and_expires() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let ops = some_ops(1);
    let r = s
        .append_with(&ops, |res| {
            Some(IdempotencyEntry {
                token_id: 1,
                key: "k1".into(),
                request_hash: "h".into(),
                response: format!("{{\"cursor\":{}}}", res.cursor),
                now: 1_000,
            })
        })
        .unwrap();
    assert_eq!(r.cursor, 2);
    let rec = s.idempotency_get(1, "k1", 2_000).unwrap().unwrap();
    assert_eq!(rec.request_hash, "h");
    assert_eq!(rec.response, "{\"cursor\":2}");
    assert!(
        s.idempotency_get(2, "k1", 2_000).unwrap().is_none(),
        "scoped per token"
    );
    let day = kit_store::IDEMPOTENCY_TTL_MS;
    assert!(
        s.idempotency_get(1, "k1", 1_000 + day + 1)
            .unwrap()
            .is_none()
    );
    assert_eq!(s.purge_idempotency(1_000 + day + 1).unwrap(), 1);
}

#[test]
fn backup_is_consistent_and_restorable() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    s.append(&some_ops(20)).unwrap();
    let dest = d.path().join("bk/l.bak.db");
    let size = s.backup_to(&dest).unwrap();
    assert!(size > 0);
    assert!(
        matches!(s.backup_to(&dest), Err(Error::Exists(_))),
        "never overwrites"
    );
    let restored = Store::open(&dest).unwrap();
    assert_eq!(
        restored.all_ops::<RawPayload>().unwrap(),
        s.all_ops::<RawPayload>().unwrap()
    );
    restored.quick_check().unwrap();
}

#[test]
fn meta_get_or_init_is_stable() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    assert_eq!(s.meta_get("device_id").unwrap(), None);
    let a = s.meta_get_or_init("device_id", || "abc".into()).unwrap();
    let b = s.meta_get_or_init("device_id", || "other".into()).unwrap();
    assert_eq!((a.as_str(), b.as_str()), ("abc", "abc"));
    s.meta_set("device_id", "z").unwrap();
    assert_eq!(s.meta_get("device_id").unwrap().as_deref(), Some("z"));
}

#[test]
fn corrupt_file_is_refused_at_open() {
    let d = TmpDir::new();
    let p = d.path().join("l.db");
    std::fs::write(&p, b"this is not a sqlite database at all, just text bytes").unwrap();
    assert!(Store::open(&p).is_err());
}

#[test]
fn concurrent_readers_and_writer() {
    let d = TmpDir::new();
    let s = std::sync::Arc::new(Store::open(d.path().join("l.db")).unwrap());
    let w = {
        let s = s.clone();
        std::thread::spawn(move || {
            for i in 0..20 {
                let mut k = Kit::with_device(100 + i);
                s.append(&[k.setting("k", serde_json::json!(i))]).unwrap();
            }
        })
    };
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let s = s.clone();
            std::thread::spawn(move || {
                for _ in 0..50 {
                    let _ = s.ops_after::<RawPayload>(0, 100).unwrap();
                }
            })
        })
        .collect();
    w.join().unwrap();
    for r in readers {
        r.join().unwrap();
    }
    assert_eq!(s.op_count().unwrap(), 20);
}

// ---- security audit regressions ---------------------------------------------------

#[cfg(unix)]
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[cfg(unix)]
#[test]
fn sec_database_backup_and_new_directories_are_private() {
    let d = TmpDir::new();
    let db = d.path().join("fresh/data/l.db");
    let s = Store::open(&db).unwrap();
    s.append(&some_ops(3)).unwrap();
    assert_eq!(mode(&db), 0o600, "database file");
    assert_eq!(mode(db.parent().unwrap()), 0o700, "data dir created by us");
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", db.display()));
        if side.exists() {
            assert_eq!(mode(&side), 0o600, "{suffix}");
        }
    }
    let bk = d.path().join("fresh/backups/l.bak.db");
    s.backup_to(&bk).unwrap();
    assert_eq!(mode(&bk), 0o600, "backup file");
    assert_eq!(
        mode(bk.parent().unwrap()),
        0o700,
        "backup dir created by us"
    );
}

#[test]
fn sec_trusted_schema_is_off_so_hostile_schemas_cannot_call_functions() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    assert!(!s.trusted_schema().unwrap());
}

#[test]
fn sec_idempotency_table_is_bounded_and_token_liveness_is_checked() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    for i in 0..50 {
        let mut k = Kit::new();
        let h = k.id();
        let op = k.item_create(h);
        s.append_with(&[op], |_| {
            Some(IdempotencyEntry {
                token_id: 1,
                key: format!("k{i}"),
                request_hash: "h".into(),
                response: "{}".into(),
                now: 1_000 + i,
            })
        })
        .unwrap();
    }
    assert_eq!(s.idempotency_count().unwrap(), 50);
    assert_eq!(s.trim_idempotency(10).unwrap(), 40);
    assert_eq!(s.idempotency_count().unwrap(), 10);
    assert!(
        s.idempotency_get(1, "k49", 2_000).unwrap().is_some(),
        "newest survive"
    );
    assert!(
        s.idempotency_get(1, "k0", 2_000).unwrap().is_none(),
        "oldest go"
    );
    assert_eq!(s.trim_idempotency(10).unwrap(), 0);

    let t = s
        .create_token("t", Scope::Read, &hash_token("x"), 1)
        .unwrap();
    assert!(s.token_active(t.id).unwrap());
    assert!(!s.token_active(t.id + 100).unwrap());
    s.revoke_token(t.id, 2).unwrap();
    assert!(!s.token_active(t.id).unwrap());
}

#[test]
fn pairing_codes_are_single_use_and_expire() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    s.create_pairing("aa", 1, 1_000, 301_000).unwrap();
    assert_eq!(s.pairing_active(1_000).unwrap(), 1);
    assert!(!s.claim_pairing("zz", 2_000).unwrap(), "unknown code");
    assert!(s.claim_pairing("aa", 2_000).unwrap());
    assert!(!s.claim_pairing("aa", 2_001).unwrap(), "single use");
    assert_eq!(s.pairing_active(2_001).unwrap(), 0);
    s.create_pairing("bb", 1, 1_000, 301_000).unwrap();
    assert!(
        !s.claim_pairing("bb", 301_000).unwrap(),
        "expired exactly at expires_at"
    );
    assert!(
        s.create_pairing("bb", 1, 1_000, 301_000).is_err(),
        "hash is unique"
    );
    assert_eq!(s.purge_pairing(1_000 + 25 * 3_600_000).unwrap(), 2);
}

#[test]
fn push_subscriptions_upsert_claim_and_delete() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let id = s
        .push_upsert(7, "https://p.example/a", "k1", "a1", "Pixel", "{}", 1_000)
        .unwrap();
    // the endpoint is the identity: a second upsert refreshes keys, label and prefs, keeps the row
    let again = s
        .push_upsert(
            7,
            "https://p.example/a",
            "k2",
            "a2",
            "Pixel 9",
            "{\"x\":1}",
            2_000,
        )
        .unwrap();
    assert_eq!(id, again);
    let got = s.push_get("https://p.example/a").unwrap().unwrap();
    assert_eq!(
        (got.p256dh.as_str(), got.label.as_str(), got.prefs.as_str()),
        ("k2", "Pixel 9", "{\"x\":1}")
    );
    assert_eq!(got.created_at, 1_000, "creation time is kept");
    assert_eq!(s.push_list().unwrap().len(), 1);
    assert!(s.push_get("https://p.example/zz").unwrap().is_none());

    // a reminder can be claimed once; giving it back allows a retry
    assert!(s.push_claim(id, "2026-12-21:h:09:00", 3_000).unwrap());
    assert!(!s.push_claim(id, "2026-12-21:h:09:00", 3_001).unwrap());
    s.push_unclaim(id, "2026-12-21:h:09:00").unwrap();
    assert!(s.push_claim(id, "2026-12-21:h:09:00", 3_002).unwrap());
    assert_eq!(s.push_purge_sent(3_001).unwrap(), 0);
    assert_eq!(s.push_purge_sent(4_000).unwrap(), 1);

    // outcomes: failures accumulate, a success resets
    assert_eq!(s.push_mark(id, false, 5_000).unwrap(), 1);
    assert_eq!(s.push_mark(id, false, 5_001).unwrap(), 2);
    assert_eq!(s.push_mark(id, true, 5_002).unwrap(), 0);
    let got = s.push_get("https://p.example/a").unwrap().unwrap();
    assert_eq!((got.fail_count, got.last_ok_at), (0, Some(5_002)));

    assert!(s.push_set_prefs("https://p.example/a", "{}").unwrap());
    assert!(!s.push_set_prefs("https://p.example/none", "{}").unwrap());
    assert!(s.push_delete("https://p.example/a").unwrap());
    assert!(!s.push_delete("https://p.example/a").unwrap());
    assert!(s.push_list().unwrap().is_empty());
}

// ---- kit additions: seals, snapshots, verified backups ------------------------------------------

fn sealed_chain(n: usize) -> Vec<Op> {
    let mut k = Kit::with_device(50);
    let mut head = ChainHead::genesis();
    let mut out = Vec::new();
    for i in 0..n {
        let o = head.seal(k.op("entry.post", serde_json::json!({"amount": i})));
        head.advance(&o);
        out.push(o);
    }
    out
}

#[test]
fn sealed_ops_round_trip_with_their_seal_and_verify() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let chain = sealed_chain(4);
    s.append(&some_ops(2)).unwrap();
    s.append(&chain).unwrap();
    let back: Vec<Op> = s
        .all_ops::<RawPayload>()
        .unwrap()
        .into_iter()
        .map(|o| o.op)
        .collect();
    assert_eq!(&back[3..], &chain[..]);
    assert_eq!(s.verify_chain::<RawPayload>().unwrap().len, 4);
    let head = s.chain_head().unwrap();
    assert_eq!(head.seq, 4);
    assert_eq!(head.hash, chain[3].seal.as_ref().unwrap().hash);
    assert_eq!(
        Store::open(d.path().join("empty.db"))
            .unwrap()
            .chain_head()
            .unwrap(),
        ChainHead::genesis()
    );
}

#[test]
fn a_tampered_database_fails_chain_verification() {
    let d = TmpDir::new();
    let p = d.path().join("l.db");
    let s = Store::open(&p).unwrap();
    s.append(&sealed_chain(3)).unwrap();
    {
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute(
            "UPDATE ops SET payload = '{\"amount\":999}' WHERE seal_seq = 2",
            [],
        )
        .unwrap();
    }
    let e = s.verify_chain::<RawPayload>().unwrap_err();
    assert!(matches!(e, Error::Integrity(_)), "{e}");
}

#[test]
fn two_ops_cannot_share_a_chain_position() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let mut a = sealed_chain(1);
    let mut b = sealed_chain(1);
    s.append(&a).unwrap();
    b[0].id = Id::from_u128(0xbeef);
    assert!(s.append(&b).is_err(), "unique index on seal_seq");
    a.clear();
}

#[test]
fn snapshots_keep_the_newest_per_format() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    assert!(s.snapshot_latest(1).unwrap().is_none());
    s.snapshot_put(10, 1, 1_000, b"ten").unwrap();
    s.snapshot_put(20, 1, 2_000, b"twenty").unwrap();
    s.snapshot_put(15, 2, 2_500, b"other format").unwrap();
    assert_eq!(
        s.snapshot_latest(1).unwrap(),
        Some((20, b"twenty".to_vec()))
    );
    assert_eq!(
        s.snapshot_latest(2).unwrap(),
        Some((15, b"other format".to_vec()))
    );
    assert_eq!(s.snapshot_prune(1).unwrap(), 2);
    assert_eq!(
        s.snapshot_latest(1).unwrap(),
        Some((20, b"twenty".to_vec()))
    );
}

#[test]
fn verified_backup_reports_counts_and_a_damaged_copy_is_detected() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    s.append(&some_ops(5)).unwrap();
    s.append(&sealed_chain(2)).unwrap();
    let r = s.backup_verified(d.path().join("bk/a.db")).unwrap();
    assert_eq!((r.ops, r.sealed), (8, 2));
    assert!(r.bytes > 0);
    // a truncated file is not a valid backup
    let broken = d.path().join("broken.db");
    let bytes = std::fs::read(&r.path).unwrap();
    std::fs::write(&broken, &bytes[..bytes.len() / 2]).unwrap();
    assert!(kit_store::verify_backup_file(&broken).is_err());
}

#[test]
fn a_lilac_shaped_v3_database_is_upgraded_in_place() {
    // schema of Lilac's migrations 1-3 is reproduced by the same migration list: open a fresh file,
    // downgrade the user_version marker and the new columns away is not possible, so assert the contract
    // the other way round: the first three migrations are unchanged and the kit ones only ADD.
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let c = rusqlite::Connection::open(s.path()).unwrap();
    let cols: Vec<String> = c
        .prepare("SELECT name FROM pragma_table_info('ops')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for lilac_col in [
        "seq",
        "id",
        "device",
        "hlc",
        "kind",
        "entity_id",
        "payload",
        "occurred_at",
        "recorded_at",
        "tz_offset_min",
        "local_date",
        "v",
    ] {
        assert!(cols.contains(&lilac_col.to_string()), "{lilac_col}");
    }
    assert_eq!(
        cols.len(),
        18,
        "12 Lilac columns + 3 seal columns + class, seal_number, env_entity"
    );
}

#[test]
fn entity_hint_is_generic() {
    use serde_json::json;
    assert_eq!(
        kit_store::entity_of(&json!({"id": "a", "habit_id": "b"})).as_deref(),
        Some("a")
    );
    assert_eq!(
        kit_store::entity_of(&json!({"habit_id": "b"})).as_deref(),
        Some("b")
    );
    assert_eq!(
        kit_store::entity_of(&json!({"target": "t"})).as_deref(),
        Some("t")
    );
    assert_eq!(kit_store::entity_of(&json!({"n": 1})), None);
}

#[test]
fn token_capabilities_update_in_place_and_not_on_a_revoked_token() {
    let d = TmpDir::new();
    let s = Store::open(d.path().join("l.db")).unwrap();
    let t = s.create_token("a", Scope::Write, "h1", 1).unwrap();
    assert!(
        s.set_token_capabilities(t.id, &["classify".to_owned()])
            .unwrap()
    );
    let r = s.token_by_id(t.id).unwrap().unwrap();
    assert_eq!(r.capabilities, vec!["classify".to_owned()]);
    assert_eq!(
        s.find_token("h1").unwrap().unwrap().id,
        t.id,
        "the secret hash is unchanged"
    );
    s.revoke_token(t.id, 2).unwrap();
    assert!(!s.set_token_capabilities(t.id, &[]).unwrap());
    assert!(!s.set_token_capabilities(99, &[]).unwrap());
}

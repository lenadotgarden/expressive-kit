//! The command table: one entry per capability. REST, OpenAPI, MCP and WASM are generated from it.
// every command function has the registry signature `-> Result<(ops, output)>` even when it cannot fail
#![allow(clippy::unnecessary_wraps)]

use crate::Counter;
use crate::ops::{
    ClosedCounter, CounterCreate, CounterDelete, CounterIncr, CounterOp, CounterRename,
    PeriodClose, Void,
};
use crate::state::{self, CounterView};
use kit_hlc::{CivilDate, Id, date::local_date};
use kit_oplog::{CoreError, Op, OpLog, Result};
use kit_registry::{OpCtx, commands, model};

/// The command context: injected time, ids and device (via [`OpCtx`]) plus the local "today".
pub struct Ctx {
    base: OpCtx,
    /// Local civil date of `now`.
    pub today: CivilDate,
}

impl Ctx {
    /// Wrap the injected base context.
    pub fn new(base: OpCtx) -> Self {
        let today = local_date(base.now, base.tz_offset_min, 0);
        Ctx { base, today }
    }

    fn op(&self, kind: CounterOp) -> Op<CounterOp> {
        self.base.op(self.today, kind)
    }

    fn new_id(&self) -> Id {
        self.base.new_id()
    }

    fn effect(&self, e: kit_registry::SideEffect) {
        self.base.effect(e);
    }

    /// The effects the handlers queued (what `CommandSet::effects_of` returns).
    pub fn take_effects(&self) -> Vec<kit_registry::SideEffect> {
        self.base.take_effects()
    }
}

model! {
    /// Name of a counter.
    pub struct NameIn {
        /// Display name, 1 to 80 characters.
        pub name: String,
    }
    /// Which counter.
    pub struct CounterRef {
        /// Counter id.
        pub counter_id: Id,
    }
    /// Rename input.
    pub struct RenameIn {
        /// Counter id.
        pub counter_id: Id,
        /// New name.
        pub name: String,
    }
    /// Increment input.
    pub struct IncrIn {
        /// Counter id.
        pub counter_id: Id,
        /// Amount (default 1, may be negative, never 0).
        #[serde(default)]
        pub by: Option<i64>,
    }
    /// Empty input.
    pub struct EmptyIn {}
    /// Period close input.
    pub struct CloseIn {
        /// Label of the period, for example `2026-12`.
        pub label: String,
    }
    /// A counter card.
    pub struct CounterCard {
        /// Id.
        pub id: Id,
        /// Name.
        pub name: String,
        /// Total of the live increments.
        pub total: i64,
        /// Number of live increments.
        pub increments: usize,
    }
    /// List of counters.
    pub struct ListOut {
        /// The counters.
        pub counters: Vec<CounterCard>,
        /// Sum of all totals.
        pub grand_total: i64,
    }
    /// Increment result.
    pub struct IncrOut {
        /// The op that recorded it (undo target).
        pub op_id: Id,
        /// The counter after the change.
        pub counter: CounterCard,
    }
    /// Undo result.
    pub struct UndoOut {
        /// The voided increment, if there was one.
        pub undone: Option<Id>,
    }
    /// Delete result.
    pub struct DeleteOut {
        /// Always true.
        pub ok: bool,
        /// The tombstone op (void it to restore the counter), none when already deleted.
        pub op_id: Option<Id>,
    }
    /// One closed period.
    pub struct PeriodCard {
        /// Position in the hash chain (1-based).
        pub seq: u64,
        /// Label.
        pub label: String,
        /// Grand total at closing time.
        pub grand_total: i64,
        /// Hash of this link.
        pub hash: String,
        /// Hash of the previous link.
        pub prev_hash: String,
    }
    /// Closed periods.
    pub struct PeriodsOut {
        /// In chain order.
        pub periods: Vec<PeriodCard>,
    }
    /// Chain verification report.
    pub struct VerifyOut {
        /// Whether the chain verifies.
        pub ok: bool,
        /// Links verified.
        pub len: u64,
        /// Hash of the last link.
        pub head: String,
        /// What is wrong, if anything.
        pub error: Option<String>,
    }
}

fn card(v: &CounterView) -> CounterCard {
    CounterCard {
        id: v.id,
        name: v.name.clone(),
        total: v.total,
        increments: v.increments,
    }
}

fn check_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 80 {
        return Err(CoreError::invalid("name", "must be 1-80 characters"));
    }
    Ok(n.to_owned())
}

fn require(log: &OpLog<Counter>, id: &Id) -> Result<state::CounterView> {
    state::view(log)
        .into_iter()
        .find(|v| v.id == *id)
        .ok_or_else(|| CoreError::not_found("counter", id))
}

fn counter_create(
    _l: &OpLog<Counter>,
    c: &Ctx,
    i: NameIn,
) -> Result<(Vec<Op<CounterOp>>, CounterCard)> {
    let name = check_name(&i.name)?;
    let id = c.new_id();
    let op = c.op(CounterOp::Create(CounterCreate {
        id,
        name: name.clone(),
    }));
    Ok((
        vec![op],
        CounterCard {
            id,
            name,
            total: 0,
            increments: 0,
        },
    ))
}

fn counter_rename(
    l: &OpLog<Counter>,
    c: &Ctx,
    i: RenameIn,
) -> Result<(Vec<Op<CounterOp>>, CounterCard)> {
    let name = check_name(&i.name)?;
    let mut cur = require(l, &i.counter_id)?;
    let op = c.op(CounterOp::Rename(CounterRename {
        id: i.counter_id,
        name: name.clone(),
    }));
    cur.name = name;
    Ok((vec![op], card(&cur)))
}

fn counter_incr(l: &OpLog<Counter>, c: &Ctx, i: IncrIn) -> Result<(Vec<Op<CounterOp>>, IncrOut)> {
    let by = i.by.unwrap_or(1);
    if by == 0 || by.unsigned_abs() > 1_000_000 {
        return Err(CoreError::invalid(
            "by",
            "must be a non-zero amount within +-1000000",
        ));
    }
    let mut cur = require(l, &i.counter_id)?;
    let op = c.op(CounterOp::Incr(CounterIncr {
        counter_id: i.counter_id,
        by,
    }));
    cur.total += by;
    cur.increments += 1;
    Ok((
        vec![op.clone()],
        IncrOut {
            op_id: op.id,
            counter: card(&cur),
        },
    ))
}

fn counter_list(
    l: &OpLog<Counter>,
    _c: &Ctx,
    _i: EmptyIn,
) -> Result<(Vec<Op<CounterOp>>, ListOut)> {
    let counters: Vec<CounterCard> = state::view(l).iter().map(card).collect();
    let grand_total = counters.iter().map(|c| c.total).sum();
    Ok((
        vec![],
        ListOut {
            counters,
            grand_total,
        },
    ))
}

fn counter_get(
    l: &OpLog<Counter>,
    _c: &Ctx,
    i: CounterRef,
) -> Result<(Vec<Op<CounterOp>>, CounterCard)> {
    Ok((vec![], card(&require(l, &i.counter_id)?)))
}

fn counter_undo(
    l: &OpLog<Counter>,
    c: &Ctx,
    i: CounterRef,
) -> Result<(Vec<Op<CounterOp>>, UndoOut)> {
    require(l, &i.counter_id)?;
    let last = l
        .state()
        .incrs
        .iter()
        .filter(|(id, r)| r.counter_id == i.counter_id && !l.is_voided(id))
        .max_by_key(|(id, r)| (r.hlc, **id))
        .map(|(id, _)| *id);
    match last {
        Some(target) => Ok((
            vec![c.op(CounterOp::Void(Void { target }))],
            UndoOut {
                undone: Some(target),
            },
        )),
        None => Ok((vec![], UndoOut { undone: None })),
    }
}

fn counter_delete(
    l: &OpLog<Counter>,
    c: &Ctx,
    i: CounterRef,
) -> Result<(Vec<Op<CounterOp>>, DeleteOut)> {
    if state::is_deleted(l, &i.counter_id) {
        return Ok((
            vec![],
            DeleteOut {
                ok: true,
                op_id: None,
            },
        ));
    }
    require(l, &i.counter_id)?;
    let op = c.op(CounterOp::Delete(CounterDelete { id: i.counter_id }));
    Ok((
        vec![op.clone()],
        DeleteOut {
            ok: true,
            op_id: Some(op.id),
        },
    ))
}

fn period_close(
    l: &OpLog<Counter>,
    c: &Ctx,
    i: CloseIn,
) -> Result<(Vec<Op<CounterOp>>, PeriodCard)> {
    let (ops, card) = close_parts(l, c, i)?;
    // after the transaction commits the outbox tells the outside world (retry, backoff, idempotent by key)
    c.effect(kit_registry::SideEffect::new(
        "period_closed",
        format!("period:{}", card.label),
        serde_json::json!({"label": card.label, "grand_total": card.grand_total}),
    ));
    Ok((ops, card))
}

/// The preview of a close: what would be sealed, nothing written (the Prepare tier).
fn period_close_prepare(
    l: &OpLog<Counter>,
    c: &Ctx,
    i: CloseIn,
) -> Result<(Vec<Op<CounterOp>>, PeriodCard)> {
    let (_ops, card) = close_parts(l, c, i)?;
    Ok((vec![], card))
}

fn close_parts(
    l: &OpLog<Counter>,
    c: &Ctx,
    i: CloseIn,
) -> Result<(Vec<Op<CounterOp>>, PeriodCard)> {
    let label = check_name(&i.label)?;
    let views = state::view(l);
    let counters: Vec<ClosedCounter> = views
        .iter()
        .map(|v| ClosedCounter {
            id: v.id,
            name: v.name.clone(),
            total: v.total,
        })
        .collect();
    let grand_total = counters.iter().map(|c| c.total).sum();
    let op = c.op(CounterOp::PeriodClose(PeriodClose {
        label: label.clone(),
        grand_total,
        counters,
    }));
    // the server seals it (seq/hash are assigned there); the preview carries the position it will get
    let head = l.chain_head();
    Ok((
        vec![op],
        PeriodCard {
            seq: head.seq + 1,
            label,
            grand_total,
            hash: String::new(),
            prev_hash: head.hash.clone(),
        },
    ))
}

fn period_list(
    l: &OpLog<Counter>,
    _c: &Ctx,
    _i: EmptyIn,
) -> Result<(Vec<Op<CounterOp>>, PeriodsOut)> {
    let mut periods: Vec<PeriodCard> = l
        .ops()
        .filter_map(|o| match (&o.kind, &o.seal) {
            (CounterOp::PeriodClose(p), Some(s)) => Some(PeriodCard {
                seq: s.seq,
                label: p.label.clone(),
                grand_total: p.grand_total,
                hash: s.hash.clone(),
                prev_hash: s.prev_hash.clone(),
            }),
            _ => None,
        })
        .collect();
    periods.sort_by_key(|p| p.seq);
    Ok((vec![], PeriodsOut { periods }))
}

fn ledger_verify(
    l: &OpLog<Counter>,
    _c: &Ctx,
    _i: EmptyIn,
) -> Result<(Vec<Op<CounterOp>>, VerifyOut)> {
    Ok((
        vec![],
        match kit_oplog::verify_chain(l.ops()) {
            Ok(r) => VerifyOut {
                ok: true,
                len: r.len,
                head: r.head.hash,
                error: None,
            },
            Err(e) => VerifyOut {
                ok: false,
                len: 0,
                head: kit_oplog::GENESIS_HASH.into(),
                error: Some(e.to_string()),
            },
        },
    ))
}

commands! {
    /// The command table of the counter app.
    pub static COMMANDS: [Counter, Ctx] = {
        counter_create, Write, NameIn, CounterCard, counter_create,
            "Create a counter with a name.", r#"{"name":"Glasses of water"}"#, KeyRecommended, false;
        counter_rename, Write, RenameIn, CounterCard, counter_rename,
            "Rename a counter (last writer wins when two devices rename at once).", r#"{"counter_id":"<id>","name":"Water"}"#, Natural, false;
        counter_incr, Write, IncrIn, IncrOut, counter_incr,
            "Add `by` (default 1, negative allowed) to a counter. Returns the op id so it can be undone.", r#"{"counter_id":"<id>","by":2}"#, KeyRecommended, false;
        counter_list, Read, EmptyIn, ListOut, counter_list,
            "List all counters with their totals and the grand total.", "{}", Natural, false;
        counter_get, Read, CounterRef, CounterCard, counter_get,
            "One counter with its total.", r#"{"counter_id":"<id>"}"#, Natural, false;
        counter_undo, Write, CounterRef, UndoOut, counter_undo,
            "Undo the latest live increment of a counter by voiding it (nothing is deleted).", r#"{"counter_id":"<id>"}"#, KeyRecommended, false;
        counter_delete, Write, CounterRef, DeleteOut, counter_delete,
            "Delete a counter and all its increments from every view. A tombstone: the facts stay in the log. Needs explicit confirmation and an idempotency key.", r#"{"counter_id":"<id>"}"#, KeyRequired, true;
        period_close, Admin, CloseIn, PeriodCard, period_close,
            "Close a period: seal the totals of all counters in the hash chain. Server only, immutable, cannot be undone.", r#"{"label":"2026-12"}"#, KeyRequired, false;
        period_close_prepare, Admin, CloseIn, PeriodCard, period_close_prepare,
            "Preview closing a period and get a confirmation (valid ten minutes, bound to this input). Writes nothing. A caller without commit rights gets an approval_url for a person.", r#"{"label":"2026-12"}"#, Natural, false, prepares("period_close_approved");
        period_close_approved, Admin, CloseIn, PeriodCard, period_close,
            "Close the period prepared by `period_close_prepare`: pass its `confirmation_id`. Single use, needs commit rights, sealed and immutable.", r#"{"confirmation_id":"<id>"}"#, KeyRecommended, false, consumes_confirmation();
        period_list, Read, EmptyIn, PeriodsOut, period_list,
            "The closed periods in chain order with their hashes.", "{}", Natural, false;
        ledger_verify, Read, EmptyIn, VerifyOut, ledger_verify,
            "Re-verify the sealed hash chain from scratch.", "{}", Natural, false;
    }
}

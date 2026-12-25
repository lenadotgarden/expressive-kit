//! Folded state and the derived views.

use crate::Counter;
use crate::ops::CounterOp;
use kit_hlc::{CivilDate, Hlc, Id};
use kit_oplog::{LwwMap, Op, OpLog};
use std::collections::BTreeMap;

/// One recorded increment.
#[derive(Debug, Clone, PartialEq)]
pub struct IncrRec {
    /// The counter.
    pub counter_id: Id,
    /// Amount.
    pub by: i64,
    /// Local date of the fact.
    pub date: CivilDate,
    /// Clock of the op.
    pub hlc: Hlc,
}

/// The fold of all ops. Every table is a set keyed by op id or a last-writer-wins register, so folding
/// is idempotent and order-insensitive. Tombstones are resolved at read time with [`OpLog::is_voided`].
#[derive(Debug, Clone, Default)]
pub struct CounterState {
    /// Earliest creation clock per counter.
    pub created: BTreeMap<Id, Hlc>,
    /// Names (LWW).
    pub names: LwwMap<Id, String>,
    /// Increments by op id.
    pub incrs: BTreeMap<Id, IncrRec>,
    /// Delete tombstones by op id.
    pub deletes: BTreeMap<Id, Id>,
}

impl CounterState {
    pub(crate) fn apply(&mut self, op: &Op<CounterOp>) {
        match &op.kind {
            CounterOp::Create(c) => {
                let e = self.created.entry(c.id).or_insert(op.hlc);
                *e = (*e).min(op.hlc);
                self.names.set(c.id, op.hlc, c.name.clone());
            }
            CounterOp::Rename(r) => {
                self.names.set(r.id, op.hlc, r.name.clone());
            }
            CounterOp::Incr(i) => {
                self.incrs.insert(
                    op.id,
                    IncrRec {
                        counter_id: i.counter_id,
                        by: i.by,
                        date: op.local_date,
                        hlc: op.hlc,
                    },
                );
            }
            CounterOp::Delete(d) => {
                self.deletes.insert(op.id, d.id);
            }
            // voids are indexed by the OpLog; the closed period is read from the log itself
            CounterOp::Void(_) | CounterOp::PeriodClose(_) | CounterOp::Unknown { .. } => {}
        }
    }
}

/// A counter as the views show it.
#[derive(Debug, Clone, PartialEq)]
pub struct CounterView {
    /// Id.
    pub id: Id,
    /// Name.
    pub name: String,
    /// Sum of the live increments.
    pub total: i64,
    /// Number of live increments.
    pub increments: usize,
}

/// Whether a live delete tombstone targets `id`.
pub fn is_deleted(log: &OpLog<Counter>, id: &Id) -> bool {
    log.state()
        .deletes
        .iter()
        .any(|(op_id, target)| target == id && !log.is_voided(op_id))
}

/// All counters that exist (created, not deleted), by name then id.
pub fn view(log: &OpLog<Counter>) -> Vec<CounterView> {
    let s = log.state();
    let mut out: Vec<CounterView> = s
        .created
        .keys()
        .filter(|id| !is_deleted(log, id))
        .map(|id| {
            let live: Vec<&IncrRec> = s
                .incrs
                .iter()
                .filter(|(op_id, r)| r.counter_id == *id && !log.is_voided(op_id))
                .map(|(_, r)| r)
                .collect();
            CounterView {
                id: *id,
                name: s.names.get(id).cloned().unwrap_or_default(),
                total: live.iter().map(|r| r.by).sum(),
                increments: live.len(),
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    out
}

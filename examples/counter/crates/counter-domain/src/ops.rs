//! Op payloads of the counter domain.

use kit_hlc::Id;
use kit_oplog::op_kinds;

kit_registry::model! {
    /// A counter is born.
    pub struct CounterCreate {
        /// Counter id.
        pub id: Id,
        /// Display name.
        pub name: String,
    }
    /// Rename (last writer wins).
    pub struct CounterRename {
        /// Counter id.
        pub id: Id,
        /// New name.
        pub name: String,
    }
    /// One increment (or decrement) fact; summed.
    pub struct CounterIncr {
        /// Counter id.
        pub counter_id: Id,
        /// Amount, never zero.
        pub by: i64,
    }
    /// Hide a counter everywhere. A tombstone: voiding this op restores the counter.
    pub struct CounterDelete {
        /// Counter id.
        pub id: Id,
    }
    /// Undo of another op. Voiding a void restores the target.
    pub struct Void {
        /// The op that is undone.
        pub target: Id,
    }
    /// Totals of one counter inside a period close.
    pub struct ClosedCounter {
        /// Counter id.
        pub id: Id,
        /// Name at closing time.
        pub name: String,
        /// Total at closing time.
        pub total: i64,
    }
    /// SEALED: a closed period with the totals at that instant. Only the server appends it.
    pub struct PeriodClose {
        /// Free label, for example `2026-12`.
        pub label: String,
        /// Sum of all live counters.
        pub grand_total: i64,
        /// Per counter totals.
        pub counters: Vec<ClosedCounter>,
    }
}

op_kinds! {
    /// Every op kind of the counter domain.
    pub enum CounterOp {
        "counter.create" => Create(CounterCreate),
        "counter.rename" => Rename(CounterRename),
        "counter.incr" => Incr(CounterIncr),
        "counter.delete" => Delete(CounterDelete),
        "void" => Void(Void),
        "period.close" => PeriodClose(PeriodClose),
    }
}

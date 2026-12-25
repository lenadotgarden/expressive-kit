//! [`OpLog`]: the append-only set of ops plus the folded domain state.

use crate::domain::{Domain, Origin};
use crate::error::{CoreError, Result};
use crate::limits::check_op_err;
use crate::op::{Op, OpClass, OpPayload};
use crate::seal::ChainHead;
use crate::tombstone::Tombstones;
use crate::undo::Undo;
use kit_hlc::{Hlc, Id};
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Serialize, serde::Deserialize)]
struct SnapshotHeader {
    format: u32,
    chain_seq: u64,
    chain_hash: String,
    max_hlc: String,
    op_count: usize,
    tombstones: Vec<(Id, Id)>,
    sealed_ids: Vec<Id>,
}

/// Result of applying an op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The op was new and folded in.
    New,
    /// The op id was already known (identical content); nothing changed.
    Duplicate,
}

/// The op set of one replica (device or server) and the state folded from it.
///
/// Invariants:
///
/// * every op id appears once; re-applying identical content is a no-op, different content under
///   the same id is [`CoreError::OpConflict`];
/// * draft ops can be applied in any order (the result is identical, see the shuffle tests);
/// * sealed ops are applied in chain order and extend one verified hash chain;
/// * `state` is exactly the fold of the accepted ops by `D::apply`.
pub struct OpLog<D: Domain> {
    ops: BTreeMap<Id, Op<D::Payload>>,
    tombstones: Tombstones,
    sealed_ids: BTreeSet<Id>,
    chain: ChainHead,
    max_hlc: Hlc,
    state: D::State,
    /// Ops folded into a snapshot this log started from (not held in `ops`).
    base_ops: usize,
    /// Chain head of that snapshot (genesis when the log did not start from one).
    base_chain: ChainHead,
}

enum Step {
    RemoveOp(Id),
    ForgetVoid { void: Id, target: Id },
    RemoveSealed(Id),
}

/// What [`OpLog::apply_tracked`] changed, so that [`OpLog::rollback`] can take it back out. Create it with
/// [`OpLog::checkpoint`]. Dropping it keeps the changes (that is the "commit").
pub struct Checkpoint<D: Domain> {
    steps: Vec<Step>,
    state: Undo<D::State>,
    chain: ChainHead,
    max_hlc: Hlc,
    base_ops: usize,
}

impl<D: Domain> Checkpoint<D> {
    /// Number of ops applied under this checkpoint.
    pub fn len(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| matches!(s, Step::RemoveOp(_)))
            .count()
    }

    /// Whether nothing was applied.
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

impl<D: Domain> std::fmt::Debug for Checkpoint<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checkpoint")
            .field("ops", &self.len())
            .field("state_steps", &self.state.len())
            .field("chain_seq", &self.chain.seq)
            .field("max_hlc", &self.max_hlc)
            .field("base_ops", &self.base_ops)
            .finish_non_exhaustive()
    }
}

impl<D: Domain> Clone for OpLog<D> {
    fn clone(&self) -> Self {
        OpLog {
            ops: self.ops.clone(),
            tombstones: self.tombstones.clone(),
            sealed_ids: self.sealed_ids.clone(),
            chain: self.chain.clone(),
            max_hlc: self.max_hlc,
            state: self.state.clone(),
            base_ops: self.base_ops,
            base_chain: self.base_chain.clone(),
        }
    }
}

impl<D: Domain> std::fmt::Debug for OpLog<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpLog")
            .field("ops", &self.ops.len())
            .field("chain_seq", &self.chain.seq)
            .field("max_hlc", &self.max_hlc)
            .finish_non_exhaustive()
    }
}

impl<D: Domain> Default for OpLog<D> {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: Domain> OpLog<D> {
    /// An empty log.
    pub fn new() -> Self {
        OpLog {
            ops: BTreeMap::new(),
            tombstones: Tombstones::default(),
            sealed_ids: BTreeSet::new(),
            chain: ChainHead::genesis(),
            max_hlc: Hlc::default(),
            state: D::State::default(),
            base_ops: 0,
            base_chain: ChainHead::genesis(),
        }
    }

    /// Fold a set of ops of the given origin (order of drafts does not matter; sealed ops are
    /// applied in chain order regardless of their position in `ops`).
    pub fn from_ops<I: IntoIterator<Item = Op<D::Payload>>>(
        ops: I,
        origin: Origin,
    ) -> Result<Self> {
        let mut log = OpLog::new();
        let (mut sealed, drafts): (Vec<_>, Vec<_>) = ops
            .into_iter()
            .partition(|o| o.seal.is_some() || D::class(&o.kind) == OpClass::Sealed);
        for op in drafts {
            log.apply(op, origin)?;
        }
        sealed.sort_by_key(|o| o.seal.as_ref().map_or(0, |s| s.seq));
        for op in sealed {
            log.apply(op, origin)?;
        }
        Ok(log)
    }

    /// Entry point for ops coming from outside: runs the envelope guards (own-device HLC, plausible
    /// offset, HLC not in the future of `now_ms`), the class/origin rule (sealed ops need
    /// [`Origin::Server`] or [`Origin::Replica`]) and `D::validate`, then [`OpLog::apply`].
    pub fn ingest(&mut self, op: Op<D::Payload>, origin: Origin, now_ms: i64) -> Result<Applied> {
        if self.known(&op) == Some(true) {
            return Ok(Applied::Duplicate);
        }
        check_op_err(&op, now_ms)?;
        D::validate(self, &op, origin)?;
        D::validate_op(&self.state, &op, D::class(&op.kind))?;
        self.apply(op, origin)
    }

    /// Fold one op. Idempotent by op id; commutative with every other draft op.
    ///
    /// Sealed ops are checked here too: [`Origin::Client`] is refused, a draft kind must not carry a
    /// seal, and the seal must be exactly the next link of the chain.
    pub fn apply(&mut self, op: Op<D::Payload>, origin: Origin) -> Result<Applied> {
        self.apply_core(op, origin, None)
    }

    /// [`OpLog::apply`] that records what it changed in `cp`, so the whole batch can be taken back with
    /// [`OpLog::rollback`] (an undo log: no clone of the state, see [`crate::undo`]).
    pub fn apply_tracked(
        &mut self,
        op: Op<D::Payload>,
        origin: Origin,
        cp: &mut Checkpoint<D>,
    ) -> Result<Applied> {
        self.apply_core(op, origin, Some(cp))
    }

    /// Start tracking: remembers the chain head and clock to restore on rollback.
    pub fn checkpoint(&self) -> Checkpoint<D> {
        Checkpoint {
            steps: Vec::new(),
            state: Undo::new(),
            chain: self.chain.clone(),
            max_hlc: self.max_hlc,
            base_ops: self.base_ops,
        }
    }

    /// Take back everything applied under `cp`. Afterwards the log (ops, tombstones, chain head, clock and
    /// state) equals what it was at [`OpLog::checkpoint`].
    pub fn rollback(&mut self, mut cp: Checkpoint<D>) {
        while let Some(step) = cp.steps.pop() {
            match step {
                Step::RemoveOp(id) => {
                    self.ops.remove(&id);
                }
                Step::ForgetVoid { void, target } => self.tombstones.forget(&void, &target),
                Step::RemoveSealed(id) => {
                    self.sealed_ids.remove(&id);
                }
            }
        }
        cp.state.unwind(&mut self.state);
        self.chain = cp.chain;
        self.max_hlc = cp.max_hlc;
        self.base_ops = cp.base_ops;
    }

    /// Apply all `ops` or none: on the first error everything applied so far is rolled back. Returns what each
    /// op did.
    pub fn apply_all(
        &mut self,
        ops: impl IntoIterator<Item = Op<D::Payload>>,
        origin: Origin,
    ) -> Result<Vec<Applied>> {
        let mut cp = self.checkpoint();
        let mut out = Vec::new();
        for op in ops {
            match self.apply_tracked(op, origin, &mut cp) {
                Ok(a) => out.push(a),
                Err(e) => {
                    self.rollback(cp);
                    return Err(e);
                }
            }
        }
        Ok(out)
    }

    /// "What would the state look like if these ops were applied": apply `ops`, run `f` against the result,
    /// roll everything back. The replacement of "clone the state, apply to the clone, derive" (Lilac).
    pub fn speculate<T>(
        &mut self,
        ops: impl IntoIterator<Item = Op<D::Payload>>,
        origin: Origin,
        f: impl FnOnce(&OpLog<D>) -> T,
    ) -> Result<T> {
        let mut cp = self.checkpoint();
        for op in ops {
            if let Err(e) = self.apply_tracked(op, origin, &mut cp) {
                self.rollback(cp);
                return Err(e);
            }
        }
        let out = f(self);
        self.rollback(cp);
        Ok(out)
    }

    fn apply_core(
        &mut self,
        op: Op<D::Payload>,
        origin: Origin,
        mut cp: Option<&mut Checkpoint<D>>,
    ) -> Result<Applied> {
        match self.known(&op) {
            Some(true) => return Ok(Applied::Duplicate),
            Some(false) => return Err(CoreError::OpConflict(op.id)),
            None => {}
        }
        let class = D::class(&op.kind);
        match class {
            OpClass::Draft => {
                if op.seal.is_some() {
                    return Err(CoreError::InvalidOp(format!(
                        "op {} is a draft kind but carries a seal",
                        op.id
                    )));
                }
            }
            OpClass::Sealed => {
                if origin == Origin::Client {
                    return Err(CoreError::SealedForbidden(op.id));
                }
                self.chain.check_next(&op)?;
            }
        }
        if let Some(target) = D::tombstone_target(&op.kind)
            && self.sealed_ids.contains(&target)
        {
            return Err(CoreError::Conflict(format!(
                "op {target} is sealed and cannot be voided; append a reversing op instead"
            )));
        }
        match cp.as_deref_mut() {
            Some(cp) => D::apply_undoable(&mut self.state, &op, &mut cp.state)?,
            None => D::apply(&mut self.state, &op)?,
        }
        if op.hlc > self.max_hlc {
            self.max_hlc = op.hlc;
        }
        if let Some(target) = D::tombstone_target(&op.kind) {
            self.tombstones.record(op.id, target);
            if let Some(cp) = cp.as_deref_mut() {
                cp.steps.push(Step::ForgetVoid {
                    void: op.id,
                    target,
                });
            }
        }
        if class == OpClass::Sealed {
            self.chain.advance(&op);
            self.sealed_ids.insert(op.id);
            if let Some(cp) = cp.as_deref_mut() {
                cp.steps.push(Step::RemoveSealed(op.id));
            }
        }
        if let Some(cp) = cp {
            cp.steps.push(Step::RemoveOp(op.id));
        }
        self.ops.insert(op.id, op);
        Ok(Applied::New)
    }

    /// `Some(true)` identical op known, `Some(false)` same id different content, `None` unknown.
    pub fn known(&self, op: &Op<D::Payload>) -> Option<bool> {
        self.ops.get(&op.id).map(|e| e == op)
    }

    /// Mint the next sealed op from an unsealed one (server only): assigns the chain link. The
    /// caller persists it and then applies it with [`Origin::Server`].
    pub fn seal(&self, op: Op<D::Payload>) -> Op<D::Payload> {
        self.chain.seal(op)
    }

    /// Head of the sealed hash chain.
    pub fn chain_head(&self) -> &ChainHead {
        &self.chain
    }

    /// Verify the sealed chain of the ops this log holds. A log restored from a snapshot verifies the ops since
    /// the snapshot against the head it was taken at; the database holds (and `Store::verify_chain` verifies)
    /// the whole chain.
    pub fn verify_chain(&self) -> Result<crate::seal::ChainReport> {
        crate::seal::verify_chain_from(self.base_chain.clone(), self.ops.values())
    }

    /// The folded domain state.
    pub fn state(&self) -> &D::State {
        &self.state
    }

    /// An op by id.
    pub fn op(&self, id: &Id) -> Option<&Op<D::Payload>> {
        self.ops.get(id)
    }

    /// All ops ordered by id.
    pub fn ops(&self) -> impl Iterator<Item = &Op<D::Payload>> {
        self.ops.values()
    }

    /// All ops ordered by `(hlc, id)` (export order).
    pub fn ops_by_hlc(&self) -> Vec<&Op<D::Payload>> {
        let mut v: Vec<_> = self.ops.values().collect();
        v.sort_by_key(|o| (o.hlc, o.id));
        v
    }

    /// Number of ops (including the ones folded into the snapshot this log started from).
    pub fn op_count(&self) -> usize {
        self.base_ops + self.ops.len()
    }

    /// The class of an op as the domain defines it (never taken from the wire).
    pub fn class_of(op: &Op<D::Payload>) -> OpClass {
        D::class(&op.kind)
    }

    /// Serialise the log's bookkeeping and the folded state (see [`Domain::snapshot_encode`]) so that a restart
    /// can resume from them and replay only the ops after them (`OpLog::from_snapshot`). The op set itself is
    /// not part of the snapshot: after a restore, [`OpLog::op`], [`OpLog::ops`] and duplicate detection only
    /// cover ops folded since (the database remains the store of record).
    pub fn snapshot(&self) -> Result<Vec<u8>> {
        let state = D::snapshot_encode(&self.state)?;
        let head = SnapshotHeader {
            format: D::SNAPSHOT_FORMAT,
            chain_seq: self.chain.seq,
            chain_hash: self.chain.hash.clone(),
            max_hlc: self.max_hlc.to_string(),
            op_count: self.op_count(),
            tombstones: self.tombstones.pairs(),
            sealed_ids: self.sealed_ids.iter().copied().collect(),
        };
        let mut out = serde_json::to_vec(&head).map_err(|e| CoreError::Internal(e.to_string()))?;
        out.push(b'\n');
        out.extend_from_slice(&state);
        Ok(out)
    }

    /// Rebuild a log from [`OpLog::snapshot`] bytes. Fails when the snapshot is of another format.
    pub fn from_snapshot(bytes: &[u8]) -> Result<Self> {
        let nl = bytes
            .iter()
            .position(|b| *b == b'\n')
            .ok_or_else(|| CoreError::Internal("snapshot has no header".into()))?;
        let head: SnapshotHeader = serde_json::from_slice(&bytes[..nl])
            .map_err(|e| CoreError::Internal(format!("snapshot header: {e}")))?;
        if head.format != D::SNAPSHOT_FORMAT {
            return Err(CoreError::Internal(format!(
                "snapshot format {} is not {}",
                head.format,
                D::SNAPSHOT_FORMAT
            )));
        }
        let mut log = OpLog::new();
        log.state = D::snapshot_decode(&bytes[nl + 1..])?;
        log.chain = ChainHead {
            seq: head.chain_seq,
            hash: head.chain_hash,
        };
        log.max_hlc = head
            .max_hlc
            .parse()
            .map_err(|e| CoreError::Internal(format!("snapshot clock: {e}")))?;
        log.base_ops = head.op_count;
        log.base_chain = log.chain.clone();
        for (void, target) in head.tombstones {
            log.tombstones.record(void, target);
        }
        log.sealed_ids = head.sealed_ids.into_iter().collect();
        Ok(log)
    }

    /// Highest HLC seen (used to resume a device clock).
    pub fn max_hlc(&self) -> Hlc {
        self.max_hlc
    }

    /// Whether `target` is voided (void wins, void of void restores). Sealed ops are never voided.
    pub fn is_voided(&self, target: &Id) -> bool {
        !self.sealed_ids.contains(target) && self.tombstones.is_voided(target)
    }

    /// The tombstone index.
    pub fn tombstones(&self) -> &Tombstones {
        &self.tombstones
    }

    /// Whether `id` is a live (known and not voided) op.
    pub fn is_live(&self, id: &Id) -> bool {
        self.ops.contains_key(id) && !self.is_voided(id)
    }

    /// Typed payload of a live op, for handlers that look at what they are about to undo.
    pub fn live_payload(&self, id: &Id) -> Option<&D::Payload> {
        self.ops
            .get(id)
            .filter(|_| !self.is_voided(id))
            .map(|o| &o.kind)
    }

    /// Kind name of a payload (convenience).
    pub fn kind_of(p: &D::Payload) -> &str {
        p.kind()
    }
}

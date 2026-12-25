//! [`OpLog`]: the append-only set of ops plus the folded domain state.

use crate::domain::{Domain, Origin};
use crate::error::{CoreError, Result};
use crate::limits::check_op_err;
use crate::op::{Op, OpClass, OpPayload};
use crate::seal::ChainHead;
use crate::tombstone::Tombstones;
use kit_hlc::{Hlc, Id};
use std::collections::{BTreeMap, BTreeSet};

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
        self.apply(op, origin)
    }

    /// Fold one op. Idempotent by op id; commutative with every other draft op.
    ///
    /// Sealed ops are checked here too: [`Origin::Client`] is refused, a draft kind must not carry a
    /// seal, and the seal must be exactly the next link of the chain.
    pub fn apply(&mut self, op: Op<D::Payload>, origin: Origin) -> Result<Applied> {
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
        D::apply(&mut self.state, &op)?;
        if op.hlc > self.max_hlc {
            self.max_hlc = op.hlc;
        }
        if let Some(target) = D::tombstone_target(&op.kind) {
            self.tombstones.record(op.id, target);
        }
        if class == OpClass::Sealed {
            self.chain.advance(&op);
            self.sealed_ids.insert(op.id);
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

    /// Number of ops.
    pub fn op_count(&self) -> usize {
        self.ops.len()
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

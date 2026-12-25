//! The [`Domain`] trait: everything an app contributes to the sync engine.

use crate::error::Result;
use crate::log::OpLog;
use crate::op::{Op, OpClass, OpPayload};
use kit_hlc::Id;

/// Who is handing an op to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// An untrusted device (sync push, import by a token). Sealed ops are refused.
    Client,
    /// The server itself, minting a fact. Sealed ops are accepted and must extend the chain.
    Server,
    /// A trusted replica replaying data it already holds (server startup from SQLite, a client
    /// applying what it pulled). Sealed ops are accepted and the chain is re-verified.
    Replica,
}

/// An app's domain: its op payloads, its folded state and how one folds into the other.
///
/// Contract of [`Domain::apply`] for **draft** ops: idempotent and order-insensitive (every table is
/// a set keyed by op id or a last-writer-wins register, see [`crate::Lww`]), so any two devices that
/// hold the same set of ops hold the same state. Sealed ops are applied in chain order.
///
/// ```ignore
/// struct Counter;
/// impl Domain for Counter {
///     type Payload = CounterOp;
///     type State = CounterState;
///     fn apply(state: &mut CounterState, op: &Op<CounterOp>) -> Result<()> { /* fold */ Ok(()) }
/// }
/// ```
pub trait Domain: Sized + 'static {
    /// Typed op payloads (see [`op_kinds!`](crate::op_kinds)).
    type Payload: OpPayload;
    /// The folded state (entity tables, registers). `Default` is the empty state.
    type State: Default + Clone + Send + Sync;

    /// Fold one op into the state. Called once per new op id, after envelope checks. Reads of
    /// tombstones happen at query time through the [`OpLog`], never here.
    fn apply(state: &mut Self::State, op: &Op<Self::Payload>) -> Result<()>;

    /// Semantic checks run by [`OpLog::ingest`] before an op is accepted (not on replay). Must not
    /// require that referenced entities already exist: ops can arrive in any order.
    fn validate(
        _log: &OpLog<Self>,
        _op: &Op<Self::Payload>,
        _origin: Origin,
    ) -> Result<()> {
        Ok(())
    }

    /// Which class a payload belongs to. Default: everything is a draft.
    fn class(_payload: &Self::Payload) -> OpClass {
        OpClass::Draft
    }

    /// If the payload is a void (tombstone) op, the op it voids.
    fn tombstone_target(_payload: &Self::Payload) -> Option<Id> {
        None
    }
}

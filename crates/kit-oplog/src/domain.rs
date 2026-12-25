//! The [`Domain`] trait: everything an app contributes to the sync engine.

use crate::error::{CoreError, Result};
use crate::log::OpLog;
use crate::op::{Op, OpClass, OpPayload};
use crate::undo::Undo;
use kit_hlc::Id;

/// Which op kinds are sealed (server authored, hash chained, never voidable). The default
/// [`Domain::class`] reads it, so a domain with only a list of kinds writes one constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SealPolicy {
    /// Wire names of the sealed kinds. Empty: every op is a draft.
    pub sealed_kinds: &'static [&'static str],
}

impl SealPolicy {
    /// No sealed kinds.
    pub const NONE: SealPolicy = SealPolicy { sealed_kinds: &[] };
}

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
    /// Name of the domain (lower case). Informational for generic code (logs, metrics labels); the server
    /// takes its identity from `ServerApp::NAME`.
    const NAME: &'static str = "";

    /// Typed op payloads (see [`op_kinds!`](crate::op_kinds)).
    type Payload: OpPayload;
    /// The folded state (entity tables, registers). `Default` is the empty state.
    type State: Default + Clone + Send + Sync;

    /// Fold one op into the state. Called once per new op id, after envelope checks. Reads of
    /// tombstones happen at query time through the [`OpLog`], never here.
    fn apply(state: &mut Self::State, op: &Op<Self::Payload>) -> Result<()>;

    /// Semantic checks run by [`OpLog::ingest`] before an op is accepted (not on replay). Must not
    /// require that referenced entities already exist: ops can arrive in any order.
    fn validate(_log: &OpLog<Self>, _op: &Op<Self::Payload>, _origin: Origin) -> Result<()> {
        Ok(())
    }

    /// The kinds that are sealed. Default: none.
    fn seal_policy() -> SealPolicy {
        SealPolicy::NONE
    }

    /// Which class a payload belongs to. Default: sealed when its kind is listed in [`Domain::seal_policy`],
    /// draft otherwise. Override for a class that depends on the payload content.
    fn class(payload: &Self::Payload) -> OpClass {
        if Self::seal_policy().sealed_kinds.contains(&payload.kind()) {
            OpClass::Sealed
        } else {
            OpClass::Draft
        }
    }

    /// State based validation of an op coming from outside, called with the class the op belongs to, right
    /// after [`Domain::validate`]. Use it for rules that only need the folded state (a closed period refuses
    /// ops dated inside it). Must not require that referenced entities already exist.
    fn validate_op(_state: &Self::State, _op: &Op<Self::Payload>, _class: OpClass) -> Result<()> {
        Ok(())
    }

    /// HTTP status of an app defined error code (`CoreError::new(code, ..)`). `None`: let the kit decide (422).
    fn http_status(_code: &str) -> Option<u16> {
        None
    }

    /// [`Domain::apply`] that also records in `undo` how to take the op back out of `state`.
    ///
    /// The default is correct for every domain and clones the state once per op (the cost this API exists to
    /// avoid). Override it for large states: record only what the fold touched (see `LwwMap::register` and
    /// `LwwMap::restore`). Contract: after `undo.unwind(state)` the state equals the one before the call,
    /// also when `apply` failed half way (record before you mutate, or return the error before mutating).
    fn apply_undoable(
        state: &mut Self::State,
        op: &Op<Self::Payload>,
        undo: &mut Undo<Self::State>,
    ) -> Result<()> {
        let before = state.clone();
        undo.record(move |s| *s = before);
        Self::apply(state, op)
    }

    /// Format number of [`Domain::snapshot_encode`] output; 0 means the domain has no snapshots. A change of
    /// the byte layout must bump it: the server ignores snapshots of another format and replays the log.
    const SNAPSHOT_FORMAT: u32 = 0;

    /// Serialise the folded state (opaque to the kit). Only called when [`Domain::SNAPSHOT_FORMAT`] is not 0.
    fn snapshot_encode(_state: &Self::State) -> Result<Vec<u8>> {
        Err(CoreError::Internal("this domain has no snapshots".into()))
    }

    /// Inverse of [`Domain::snapshot_encode`].
    fn snapshot_decode(_bytes: &[u8]) -> Result<Self::State> {
        Err(CoreError::Internal("this domain has no snapshots".into()))
    }

    /// If the payload is a void (tombstone) op, the op it voids.
    fn tombstone_target(_payload: &Self::Payload) -> Option<Id> {
        None
    }
}

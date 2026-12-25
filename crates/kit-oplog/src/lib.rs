//! # kit-oplog
//!
//! The sync algorithm of Lilac, extracted and generic over a [`Domain`].
//!
//! * [`Op`]: the envelope (id, device, [`Hlc`](kit_hlc::Hlc), times, kind + payload, version).
//!   Apps declare their typed payload enum with [`op_kinds!`]; unknown kinds round-trip verbatim.
//! * [`OpLog`]: the append-only op set plus the state folded by the app's `Domain::apply`.
//!   Idempotent by op id, order-insensitive for draft ops, void (tombstone) ops resolved at read time
//!   ([`OpLog::is_voided`]).
//! * [`Lww`] / [`LwwMap`]: last-writer-wins registers by HLC (entity fields, settings).
//! * Sealed ops ([`OpClass::Sealed`], [`seal`]): server-only, hash-chained, never voidable, with
//!   [`verify_chain`]. Draft ops converge exactly as in Lilac.
//! * [`limits`]: the envelope guards (HLC not in the future, own-device HLC, bounded kind/payload).
//! * [`testkit`]: deterministic shuffles to prove convergence of a domain.
//!
//! No IO, no clock, no randomness: callers inject time, ids and device.
//! Features: `schemars`, `openapi` (schemas of the envelope types).
#![allow(clippy::cast_possible_truncation)]

pub mod domain;
pub mod error;
pub mod limits;
pub mod log;
pub mod lww;
pub mod op;
pub mod seal;
pub mod testkit;
pub mod tombstone;
pub mod undo;

pub use domain::{Domain, Origin, SealPolicy};
pub use error::{CoreError, Result, StatusMapper, set_status_mapper};
pub use log::{Applied, Checkpoint, OpLog};
pub use lww::{Lww, LwwMap};
pub use op::{OP_VERSION, Op, OpClass, OpPayload, OpWire, RawPayload, Seal, double_option};
pub use seal::{
    ChainHead, ChainReport, GENESIS_HASH, canonical_json, link_hash, verify_chain,
    verify_chain_from,
};
pub use tombstone::Tombstones;
pub use undo::Undo;

#[doc(hidden)]
pub use serde_json;

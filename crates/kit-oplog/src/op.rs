//! The op envelope. Facts are append-only; everything else is a pure fold of the op set.
//!
//! Wire format of an op (identical to Lilac's; `seal` only appears on sealed ops):
//!
//! ```json
//! {"id":"...","device":"...","hlc":"001766102400000-00000-...","recorded_at":1766102400000,
//!  "occurred_at":1766102400000,"tz_offset_min":60,"local_date":"2026-12-19",
//!  "kind":"counter.incr","payload":{},"v":1}
//! ```

use crate::error::{CoreError, Result};
use kit_hlc::{CivilDate, Hlc, Id, UtcMs};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::fmt::Debug;

/// Current op schema version written by this crate.
pub const OP_VERSION: u16 = 1;

/// Which convergence rules an op follows.
///
/// * [`OpClass::Draft`]: written by any device, converges by set union plus last-writer-wins.
/// * [`OpClass::Sealed`]: ledger facts that only the server may append. They carry a [`Seal`] and
///   form one hash chain (see [`crate::seal`]); devices only replicate them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpClass {
    /// Device-authored, convergent.
    #[default]
    Draft,
    /// Server-authored, hash chained, immutable.
    Sealed,
}

/// The hash-chain link carried by a sealed op.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Seal {
    /// 1-based position in the chain, contiguous.
    pub seq: u64,
    /// Lower-case hex SHA-256 of the previous link (64 zeros for the first one).
    pub prev_hash: String,
    /// Lower-case hex SHA-256 over the previous hash and the canonical form of this op.
    pub hash: String,
    /// Optional app defined number of the sealed fact inside its own sequence (an invoice number, a journal
    /// number). Opaque to the kit; it is covered by the hash. Allocated by the server inside the same transaction
    /// that stores the op (see `Store::write`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
}

/// A typed op payload. Apps usually generate it with [`op_kinds!`](crate::op_kinds).
///
/// Unknown kinds must round-trip verbatim (an old server never loses data written by a newer client).
pub trait OpPayload: Clone + PartialEq + Debug + Send + Sync + 'static {
    /// Wire name of the kind (`counter.incr`).
    fn kind(&self) -> &str;
    /// Payload as JSON.
    fn to_json(&self) -> Value;
    /// Decode a `(kind, payload)` pair. Unknown kinds become an `Unknown` variant; a known kind with a
    /// malformed payload is an error.
    fn from_parts(kind: &str, payload: Value) -> Result<Self>;
}

/// A payload that keeps `(kind, json)` as is. Useful for tooling and tests that do not need typed kinds.
#[derive(Debug, Clone, PartialEq)]
pub struct RawPayload {
    /// Wire kind.
    pub kind: String,
    /// Payload JSON.
    pub payload: Value,
}

impl OpPayload for RawPayload {
    fn kind(&self) -> &str {
        &self.kind
    }
    fn to_json(&self) -> Value {
        self.payload.clone()
    }
    fn from_parts(kind: &str, payload: Value) -> Result<Self> {
        Ok(RawPayload {
            kind: kind.to_owned(),
            payload,
        })
    }
}

/// The op envelope.
#[derive(Debug, Clone, PartialEq)]
pub struct Op<P> {
    /// Idempotency key.
    pub id: Id,
    /// Device that wrote the op.
    pub device: Id,
    /// Hybrid logical clock at write time. Its `device` must equal [`Op::device`].
    pub hlc: Hlc,
    /// System time of the write (ms).
    pub recorded_at: UtcMs,
    /// When the fact happened (ms); backfill makes this earlier than `recorded_at`.
    pub occurred_at: UtcMs,
    /// UTC offset in minutes at write time.
    pub tz_offset_min: i16,
    /// Civil date of `occurred_at` (honouring the app's day start at write time).
    pub local_date: CivilDate,
    /// Typed payload.
    pub kind: P,
    /// Schema version.
    pub v: u16,
    /// Hash-chain link; present exactly on sealed ops.
    pub seal: Option<Seal>,
    /// The entity (account, document, counter...) the op is about, when the app wants it indexed by the store
    /// (`ops.env_entity`, indexed with the kind). Part of the hash of sealed ops. `None` for ops written by apps
    /// that do not use it (Lilac), in which case the wire format is unchanged.
    pub entity_id: Option<Id>,
}

/// JSON shape of an [`Op`] (wire format, export/import, sync).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpWire {
    /// Op id.
    pub id: Id,
    /// Writing device.
    pub device: Id,
    /// Hybrid logical clock.
    pub hlc: Hlc,
    /// Write time (ms).
    pub recorded_at: UtcMs,
    /// Occurrence time (ms).
    pub occurred_at: UtcMs,
    /// UTC offset in minutes.
    pub tz_offset_min: i16,
    /// Local civil date.
    pub local_date: CivilDate,
    /// Kind name.
    pub kind: String,
    /// Kind payload.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub payload: Value,
    /// Schema version.
    #[serde(default = "default_v")]
    pub v: u16,
    /// Hash-chain link of a sealed op.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<Seal>,
    /// Entity the op is about (optional, omitted from the JSON when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<Id>,
}

fn default_v() -> u16 {
    OP_VERSION
}

impl<P: OpPayload> Op<P> {
    /// Convert to the wire shape.
    pub fn to_wire(&self) -> OpWire {
        OpWire {
            id: self.id,
            device: self.device,
            hlc: self.hlc,
            recorded_at: self.recorded_at,
            occurred_at: self.occurred_at,
            tz_offset_min: self.tz_offset_min,
            local_date: self.local_date,
            kind: self.kind.kind().to_owned(),
            payload: self.kind.to_json(),
            v: self.v,
            seal: self.seal.clone(),
            entity_id: self.entity_id,
        }
    }

    /// Decode from the wire shape.
    pub fn from_wire(w: OpWire) -> Result<Self> {
        Ok(Op {
            id: w.id,
            device: w.device,
            hlc: w.hlc,
            recorded_at: w.recorded_at,
            occurred_at: w.occurred_at,
            tz_offset_min: w.tz_offset_min,
            local_date: w.local_date,
            kind: P::from_parts(&w.kind, w.payload)?,
            v: w.v,
            seal: w.seal,
            entity_id: w.entity_id,
        })
    }
}

impl<P: OpPayload> Serialize for Op<P> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.to_wire().serialize(s)
    }
}

impl<'de, P: OpPayload> Deserialize<'de> for Op<P> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let w = OpWire::deserialize(d)?;
        Op::from_wire(w).map_err(serde::de::Error::custom)
    }
}

/// Deserialiser for "absent = leave alone, null = clear, value = set" fields. Use as
/// `#[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "kit_oplog::double_option")]`.
#[allow(clippy::option_option)] // absent / null / value is the point
pub fn double_option<'de, T, D>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Some(Option::<T>::deserialize(d)?))
}

/// Declares the typed payload enum of an app: one variant per wire kind plus `Unknown`, and the
/// [`OpPayload`] implementation. Unknown kinds are preserved verbatim.
///
/// ```ignore
/// kit_oplog::op_kinds! {
///     /// Typed payloads of the counter app.
///     pub enum CounterOp {
///         "counter.create" => Create(CounterCreate),
///         "counter.incr" => Incr(CounterIncr),
///     }
/// }
/// ```
#[macro_export]
macro_rules! op_kinds {
    ($(#[$m:meta])* $vis:vis enum $name:ident { $($kname:literal => $var:ident($ty:ty)),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq)]
        #[non_exhaustive]
        $vis enum $name {
            $(
                #[doc = concat!("Kind `", $kname, "`.")]
                $var($ty),
            )*
            /// A kind this version does not know; stored, exported and ignored by the fold.
            Unknown {
                /// Wire kind.
                kind: String,
                /// Payload as received.
                payload: $crate::serde_json::Value,
            },
        }

        impl $name {
            /// Every kind name known to this version.
            pub const KNOWN: &'static [&'static str] = &[$($kname),*];
        }

        impl $crate::OpPayload for $name {
            fn kind(&self) -> &str {
                match self {
                    $(Self::$var(_) => $kname,)*
                    Self::Unknown { kind, .. } => kind,
                }
            }

            fn to_json(&self) -> $crate::serde_json::Value {
                match self {
                    $(Self::$var(p) => $crate::serde_json::to_value(p).unwrap_or($crate::serde_json::Value::Null),)*
                    Self::Unknown { payload, .. } => payload.clone(),
                }
            }

            fn from_parts(kind: &str, payload: $crate::serde_json::Value) -> $crate::Result<Self> {
                match kind {
                    $($kname => $crate::serde_json::from_value::<$ty>(payload)
                        .map(Self::$var)
                        .map_err(|e| $crate::CoreError::InvalidOp(format!("{kind}: {e}"))),)*
                    other => Ok(Self::Unknown { kind: other.to_owned(), payload }),
                }
            }
        }
    };
}

/// Unused import guard for doc builds.
#[allow(dead_code)]
fn _assert_error_is_used(_: CoreError) {}

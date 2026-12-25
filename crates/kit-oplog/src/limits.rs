//! Structural limits applied to every op that enters from outside (sync push, import, REST).
//! They are the guards Lilac's security audit added; apps may only tighten them.

use crate::error::{CoreError, Result};
use crate::op::{Op, OpPayload};
use serde_json::Value;

/// Ops whose HLC is further than this in the future are rejected (a wrong device clock would
/// otherwise win every last-writer-wins race for ever). 24 hours.
pub const MAX_HLC_FUTURE_MS: i64 = 24 * 60 * 60 * 1000;
/// Largest accepted op payload (serialised JSON, bytes).
pub const MAX_PAYLOAD_BYTES: usize = 16 * 1024;
/// Longest op kind string.
pub const MAX_KIND_LEN: usize = 64;
/// Largest plausible UTC offset in minutes (UTC+14 is the real maximum; this leaves margin).
pub const MAX_TZ_OFFSET_MIN: i16 = 1_440;

/// Cheap structural check of a raw op before it is deserialised: bounded kind and payload.
pub fn check_raw_envelope(raw: &Value) -> std::result::Result<(), String> {
    if let Some(kind) = raw.get("kind").and_then(Value::as_str)
        && (kind.is_empty()
            || kind.len() > MAX_KIND_LEN
            || !kind.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            }))
    {
        return Err(format!(
            "kind must be 1-{MAX_KIND_LEN} characters of a-z, 0-9, '.', '_' or '-'"
        ));
    }
    if let Some(p) = raw.get("payload")
        && p.to_string().len() > MAX_PAYLOAD_BYTES
    {
        return Err(format!("payload is larger than {MAX_PAYLOAD_BYTES} bytes"));
    }
    Ok(())
}

/// Semantic envelope checks against the receiving clock `now_ms`:
/// the HLC carries the op's own device, the offset is plausible and the HLC is not in the future.
/// Returns the stable rejection code (`invalid_op`, `hlc_in_future`) with the reason.
pub fn check_op<P: OpPayload>(
    op: &Op<P>,
    now_ms: i64,
) -> std::result::Result<(), (&'static str, String)> {
    if op.hlc.device != op.device {
        return Err((
            "invalid_op",
            "the HLC must carry the op's own device id".into(),
        ));
    }
    if op.tz_offset_min.abs() > MAX_TZ_OFFSET_MIN {
        return Err((
            "invalid_op",
            format!("tz_offset_min must be within +-{MAX_TZ_OFFSET_MIN}"),
        ));
    }
    let physical = i64::try_from(op.hlc.physical).unwrap_or(i64::MAX);
    if physical > now_ms.saturating_add(MAX_HLC_FUTURE_MS) {
        return Err((
            "hlc_in_future",
            "HLC physical time is more than 24 hours ahead of the server clock".into(),
        ));
    }
    Ok(())
}

/// [`check_op`] as a [`CoreError`] (for [`crate::OpLog::ingest`]).
pub fn check_op_err<P: OpPayload>(op: &Op<P>, now_ms: i64) -> Result<()> {
    check_op(op, now_ms).map_err(|(code, reason)| CoreError::InvalidOp(format!("{code}: {reason}")))
}

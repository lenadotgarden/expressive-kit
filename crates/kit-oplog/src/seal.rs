//! Sealed ops: server-authored, hash-chained, immutable.
//!
//! Draft ops converge by set union and last-writer-wins, so two devices may disagree about arrival
//! order and still end up equal. Some facts must not behave like that (a validated ledger entry, an
//! issued invoice number, a closed period): they need a single total order and tamper evidence.
//! A sealed op therefore:
//!
//! * may only be appended by the server ([`crate::Origin::Server`]); devices replicate it read-only;
//! * carries a [`Seal`] `{seq, prev_hash, hash}`; `hash = sha256(prev_hash, seq, canonical(op))`;
//! * can never be voided: corrections are new ops that reverse the effect.
//!
//! [`ChainHead`] mints the next link ([`ChainHead::seal`]), [`verify_chain`] re-computes a whole
//! chain from scratch (used by `GET /verify`-style endpoints, backups and audits).

use crate::error::{CoreError, Result};
use crate::op::{Op, OpPayload, Seal};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

/// `prev_hash` of the first link: 64 zeros.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Domain separation tag mixed into every hash.
const TAG: &str = "kit-seal-v1";

/// Canonical JSON: object keys sorted, no whitespace. Independent of `serde_json`'s map ordering
/// feature so that hashes are stable across builds.
pub fn canonical_json(v: &Value) -> String {
    let mut out = String::new();
    canon(v, &mut out);
    out
}

fn canon(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                canon(&m[k], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon(x, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Hash of one link: covers the previous hash, the position and every envelope field and the payload
/// (but not the seal itself).
pub fn link_hash<P: OpPayload>(prev_hash: &str, seq: u64, op: &Op<P>) -> String {
    let mut h = Sha256::new();
    let mut body = format!(
        "{TAG}\n{prev_hash}\n{seq}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        op.id,
        op.device,
        op.hlc,
        op.recorded_at,
        op.occurred_at,
        op.tz_offset_min,
        op.local_date,
        op.kind.kind(),
        canonical_json(&op.kind.to_json()),
        op.v,
    );
    // Optional envelope fields join the preimage only when present, so ops without them keep the hashes
    // they always had (chains written before these fields existed still verify).
    if let Some(e) = &op.entity_id {
        let _ = write!(body, "\nentity:{e}");
    }
    if let Some(n) = op.seal.as_ref().and_then(|s| s.number.as_deref()) {
        let _ = write!(body, "\nnumber:{n}");
    }
    h.update(body.as_bytes());
    hex(&h.finalize())
}

/// The end of a hash chain: what the next link must extend.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChainHead {
    /// Position of the last link (0 = empty chain).
    pub seq: u64,
    /// Hash of the last link ([`GENESIS_HASH`] when empty).
    pub hash: String,
}

impl ChainHead {
    /// The head of an empty chain.
    pub fn genesis() -> Self {
        ChainHead {
            seq: 0,
            hash: GENESIS_HASH.to_owned(),
        }
    }

    /// Whether `seal` is exactly the next link after this head (position, previous hash, own hash).
    pub fn check_next<P: OpPayload>(&self, op: &Op<P>) -> Result<()> {
        let Some(seal) = &op.seal else {
            return Err(CoreError::ChainBroken(format!(
                "sealed op {} has no seal",
                op.id
            )));
        };
        let head_hash = if self.hash.is_empty() {
            GENESIS_HASH
        } else {
            &self.hash
        };
        if seal.seq != self.seq + 1 {
            return Err(CoreError::ChainBroken(format!(
                "op {} has seq {} but the chain expects {}",
                op.id,
                seal.seq,
                self.seq + 1
            )));
        }
        if seal.prev_hash != head_hash {
            return Err(CoreError::ChainBroken(format!(
                "op {} does not extend the chain head (prev_hash mismatch at seq {})",
                op.id, seal.seq
            )));
        }
        let expect = link_hash(head_hash, seal.seq, op);
        if seal.hash != expect {
            return Err(CoreError::ChainBroken(format!(
                "op {} has a wrong hash at seq {}",
                op.id, seal.seq
            )));
        }
        Ok(())
    }

    /// Move the head to `op` (call after [`ChainHead::check_next`]).
    pub fn advance<P: OpPayload>(&mut self, op: &Op<P>) {
        if let Some(s) = &op.seal {
            self.seq = s.seq;
            self.hash.clone_from(&s.hash);
        }
    }

    /// Mint the next link for an op that has no seal yet. Server only; the caller persists the
    /// returned op and advances the head with [`ChainHead::advance`].
    pub fn seal<P: OpPayload>(&self, op: Op<P>) -> Op<P> {
        self.seal_numbered(op, None)
    }

    /// [`ChainHead::seal`] with an app defined `number` carried in the seal and covered by the hash.
    pub fn seal_numbered<P: OpPayload>(&self, mut op: Op<P>, number: Option<String>) -> Op<P> {
        let prev = if self.hash.is_empty() {
            GENESIS_HASH.to_owned()
        } else {
            self.hash.clone()
        };
        let seq = self.seq + 1;
        op.seal = Some(Seal {
            seq,
            prev_hash: prev.clone(),
            hash: String::new(),
            number,
        });
        let hash = link_hash(&prev, seq, &op);
        if let Some(s) = op.seal.as_mut() {
            s.hash = hash;
        }
        op
    }
}

/// Result of a successful [`verify_chain`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainReport {
    /// Number of links verified.
    pub len: u64,
    /// Head after the last link.
    pub head: ChainHead,
}

/// Re-compute a whole chain. `ops` must contain the sealed ops in any order; drafts are ignored.
/// Fails with [`CoreError::ChainBroken`] naming the first bad link (gap, duplicate position, wrong
/// previous hash, altered content).
pub fn verify_chain<'a, P: OpPayload>(
    ops: impl IntoIterator<Item = &'a Op<P>>,
) -> Result<ChainReport> {
    verify_chain_from(ChainHead::genesis(), ops)
}

/// [`verify_chain`] for a chain that starts after `start` (the head a snapshot was taken at): the first link
/// must extend `start`.
pub fn verify_chain_from<'a, P: OpPayload>(
    start: ChainHead,
    ops: impl IntoIterator<Item = &'a Op<P>>,
) -> Result<ChainReport> {
    let mut sealed: Vec<&Op<P>> = ops.into_iter().filter(|o| o.seal.is_some()).collect();
    sealed.sort_by_key(|o| o.seal.as_ref().map_or(0, |s| s.seq));
    let mut head = start;
    for op in sealed {
        head.check_next(op)?;
        head.advance(op);
    }
    Ok(ChainReport {
        len: head.seq,
        head,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::RawPayload;
    use kit_hlc::{CivilDate, Hlc, Id};
    use serde_json::json;

    fn op(n: u128, payload: Value) -> Op<RawPayload> {
        let dev = Id::from_u128(0xd1);
        Op {
            id: Id::from_u128(n),
            device: dev,
            hlc: Hlc::new(1000 + n as u64, 0, dev),
            recorded_at: 1000,
            occurred_at: 1000,
            tz_offset_min: 60,
            local_date: CivilDate::from_epoch_days(20_000),
            kind: RawPayload {
                kind: "entry.post".into(),
                payload,
            },
            v: 1,
            seal: None,
            entity_id: None,
        }
    }

    fn chain(n: u128) -> Vec<Op<RawPayload>> {
        let mut head = ChainHead::genesis();
        let mut out = Vec::new();
        for i in 1..=n {
            let o = head.seal(op(
                i,
                json!({"amount": i, "b": 1, "a": [1, {"y": 2, "x": 3}]}),
            ));
            head.check_next(&o).unwrap();
            head.advance(&o);
            out.push(o);
        }
        out
    }

    #[test]
    fn canonical_json_sorts_keys_recursively() {
        assert_eq!(
            canonical_json(&json!({"b": [1, {"z": 1, "a": 2}], "a": null})),
            r#"{"a":null,"b":[1,{"a":2,"z":1}]}"#
        );
    }

    #[test]
    fn chain_verifies_in_any_order() {
        let mut c = chain(5);
        c.reverse();
        let r = verify_chain(c.iter()).unwrap();
        assert_eq!(r.len, 5);
        assert_eq!(r.head.seq, 5);
        assert_ne!(r.head.hash, GENESIS_HASH);
    }

    #[test]
    fn first_link_has_genesis_prev() {
        let c = chain(1);
        assert_eq!(c[0].seal.as_ref().unwrap().prev_hash, GENESIS_HASH);
    }

    #[test]
    fn tampering_with_any_field_is_detected() {
        for victim in 0..4 {
            let mut c = chain(4);
            c[victim].kind.payload = json!({"amount": 999});
            let e = verify_chain(c.iter()).unwrap_err();
            assert!(matches!(e, CoreError::ChainBroken(_)), "{e}");
        }
        let mut c = chain(3);
        c[1].recorded_at += 1;
        assert!(verify_chain(c.iter()).is_err());
        let mut c = chain(3);
        c[1].occurred_at += 1;
        assert!(verify_chain(c.iter()).is_err());
    }

    #[test]
    fn deletion_gap_and_reorder_of_links_are_detected() {
        let mut c = chain(4);
        c.remove(1);
        assert!(verify_chain(c.iter()).is_err(), "gap");
        let mut c = chain(3);
        let mut forged = c[2].clone();
        forged.seal.as_mut().unwrap().seq = 2;
        c[1] = forged;
        assert!(verify_chain(c.iter()).is_err(), "fork");
    }

    #[test]
    fn rewriting_history_with_recomputed_hashes_breaks_the_next_link() {
        let mut c = chain(3);
        // an attacker alters link 2 and recomputes its own hash, but link 3 still points at the old one
        c[1].kind.payload = json!({"amount": 5});
        let seal = c[1].seal.clone().unwrap();
        let new_hash = link_hash(&seal.prev_hash, seal.seq, &c[1]);
        c[1].seal.as_mut().unwrap().hash = new_hash;
        let e = verify_chain(c.iter()).unwrap_err().to_string();
        assert!(e.contains("seq 3"), "{e}");
    }

    #[test]
    fn hash_is_stable_across_payload_key_order() {
        let a = op(1, json!({"a": 1, "b": 2}));
        let b = op(1, serde_json::from_str(r#"{"b":2,"a":1}"#).unwrap());
        assert_eq!(
            link_hash(GENESIS_HASH, 1, &a),
            link_hash(GENESIS_HASH, 1, &b)
        );
    }

    #[test]
    fn unsealed_op_cannot_extend_the_chain() {
        let h = ChainHead::genesis();
        assert!(h.check_next(&op(1, json!({}))).is_err());
    }
}

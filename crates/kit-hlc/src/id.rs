//! 128-bit identifiers (UUID text form) without a UUID dependency.
//!
//! Ids are minted by callers (UUIDv7 recommended) and are opaque to the core.
//! Derivation of sub-ids from one injected base keeps the core free of randomness.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// A UUID-shaped identifier. Ordered, hashable, serialised as the canonical
/// lowercase hyphenated string.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Id(u128);

impl Id {
    /// The all-zero id.
    pub const NIL: Id = Id(0);

    /// Build from the raw 128 bits.
    pub const fn from_u128(v: u128) -> Self {
        Id(v)
    }

    /// Raw 128 bits.
    pub const fn as_u128(self) -> u128 {
        self.0
    }

    /// Deterministically derive the `n`-th id from `base` (keeps the UUID
    /// version/variant bits, which live in bytes 6 and 8, intact).
    pub const fn derive(base: Id, n: u32) -> Id {
        Id(base.0 ^ (n as u128))
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = self.0;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            (b >> 96) as u32,
            ((b >> 80) & 0xffff) as u16,
            ((b >> 64) & 0xffff) as u16,
            ((b >> 48) & 0xffff) as u16,
            (b & 0xffff_ffff_ffff) as u64
        )
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id({self})")
    }
}

/// Error for [`Id::from_str`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a valid id (expected 8-4-4-4-12 hex digits)")]
pub struct ParseIdError(pub String);

impl FromStr for Id {
    type Err = ParseIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bytes = s.as_bytes();
        if bytes.len() != 36 {
            return Err(ParseIdError(s.to_owned()));
        }
        let mut v: u128 = 0;
        for (i, &c) in bytes.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if c != b'-' {
                    return Err(ParseIdError(s.to_owned()));
                }
                continue;
            }
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => return Err(ParseIdError(s.to_owned())),
            };
            v = (v << 4) | u128::from(d);
        }
        Ok(Id(v))
    }
}

impl Serialize for Id {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "schemars")]
impl schemars::JsonSchema for Id {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Id".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "string", "format": "uuid", "description": "UUID (v7 recommended)"})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_text() {
        let id = Id::from_u128(0x0190_a1b2_c3d4_7e5f_8a9b_0c1d_2e3f_4a5b);
        let s = id.to_string();
        assert_eq!(s, "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b");
        assert_eq!(s.parse::<Id>().unwrap(), id);
        assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{s}\""));
        assert_eq!(serde_json::from_str::<Id>(&format!("\"{s}\"")).unwrap(), id);
    }

    #[test]
    fn rejects_garbage() {
        assert!("nope".parse::<Id>().is_err());
        assert!(
            "0190a1b2c3d47e5f8a9b0c1d2e3f4a5b0000"
                .parse::<Id>()
                .is_err()
        );
        assert!(
            "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5g"
                .parse::<Id>()
                .is_err()
        );
    }

    #[test]
    fn derive_is_injective_for_small_n() {
        let base = Id::from_u128(0x0190_a1b2_c3d4_7e5f_8a9b_0c1d_2e3f_4a5b);
        let a = Id::derive(base, 1);
        let b = Id::derive(base, 2);
        assert_ne!(a, b);
        assert_ne!(a, base);
        assert_eq!(a.to_string()[14..15], *"7", "version nibble preserved");
    }
}

#[cfg(feature = "openapi")]
string_schema!(
    Id,
    "Id",
    "UUID (v7 recommended)",
    Some(utoipa::openapi::schema::SchemaFormat::KnownFormat(
        utoipa::openapi::schema::KnownFormat::Uuid
    ))
);

//! A small deterministic hybrid logical clock. No clock access: callers pass
//! the wall time in milliseconds.
//!
//! Total order is `(physical, counter, device)`. The text form is zero padded
//! so lexicographic order equals logical order: `{physical:015}-{counter:05}-{device}`.

use crate::id::Id;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// A hybrid logical timestamp.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Hlc {
    /// Physical part, milliseconds since the Unix epoch.
    pub physical: u64,
    /// Logical counter, breaks ties inside one millisecond.
    pub counter: u16,
    /// Originating device, breaks remaining ties deterministically.
    pub device: Id,
}

impl Hlc {
    /// Build a timestamp.
    pub const fn new(physical: u64, counter: u16, device: Id) -> Self {
        Hlc {
            physical,
            counter,
            device,
        }
    }
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:015}-{:05}-{}",
            self.physical, self.counter, self.device
        )
    }
}

impl fmt::Debug for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hlc({self})")
    }
}

/// Error for [`Hlc::from_str`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a valid hlc")]
pub struct ParseHlcError(pub String);

impl FromStr for Hlc {
    type Err = ParseHlcError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseHlcError(s.to_owned());
        let mut it = s.splitn(3, '-');
        let physical = it.next().ok_or_else(err)?.parse().map_err(|_| err())?;
        let counter = it.next().ok_or_else(err)?.parse().map_err(|_| err())?;
        let device = it.next().ok_or_else(err)?.parse().map_err(|_| err())?;
        Ok(Hlc {
            physical,
            counter,
            device,
        })
    }
}

impl Serialize for Hlc {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Hlc {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(feature = "schemars")]
impl schemars::JsonSchema for Hlc {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Hlc".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "string", "description": "Hybrid logical clock `{physical:015}-{counter:05}-{device}`"})
    }
}

/// Mutable clock for one device. Pure: time is an argument.
#[derive(Clone, Copy, Debug)]
pub struct HlcClock {
    last: Hlc,
}

impl HlcClock {
    /// A clock for `device` that has seen nothing yet.
    pub const fn new(device: Id) -> Self {
        HlcClock {
            last: Hlc::new(0, 0, device),
        }
    }

    /// A clock for `device` that has already observed up to `seen`.
    pub fn resume(device: Id, seen: Hlc) -> Self {
        HlcClock {
            last: Hlc::new(seen.physical, seen.counter, device),
        }
    }

    /// Mint the next local timestamp; strictly greater than every previous
    /// local or observed timestamp.
    pub fn tick(&mut self, now_ms: u64) -> Hlc {
        if now_ms > self.last.physical {
            self.last.physical = now_ms;
            self.last.counter = 0;
        } else if self.last.counter == u16::MAX {
            self.last.physical += 1;
            self.last.counter = 0;
        } else {
            self.last.counter += 1;
        }
        self.last
    }

    /// Absorb a remote timestamp so later ticks sort after it.
    pub fn observe(&mut self, remote: Hlc) {
        if (remote.physical, remote.counter) > (self.last.physical, self.last.counter) {
            self.last.physical = remote.physical;
            self.last.counter = remote.counter;
        }
    }

    /// The last timestamp handed out or observed.
    pub fn last(&self) -> Hlc {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Id = Id::from_u128(1);
    const B: Id = Id::from_u128(2);

    #[test]
    fn tick_is_strictly_monotonic() {
        let mut c = HlcClock::new(A);
        let a = c.tick(1000);
        let b = c.tick(1000);
        let d = c.tick(900); // clock went backwards
        let e = c.tick(2000);
        assert!(a < b && b < d && d < e);
        assert_eq!((a.physical, a.counter), (1000, 0));
        assert_eq!((b.physical, b.counter), (1000, 1));
        assert_eq!((e.physical, e.counter), (2000, 0));
    }

    #[test]
    fn observe_pulls_ahead_of_remote() {
        let mut c = HlcClock::new(A);
        c.tick(1000);
        let remote = Hlc::new(5000, 7, B);
        c.observe(remote);
        let next = c.tick(1001);
        assert!(next > remote);
        assert_eq!(next.device, A);
    }

    #[test]
    fn counter_overflow_bumps_physical() {
        let mut c = HlcClock::resume(A, Hlc::new(10, u16::MAX, B));
        let t = c.tick(5);
        assert_eq!((t.physical, t.counter), (11, 0));
    }

    #[test]
    fn device_breaks_ties_and_text_order_matches() {
        let x = Hlc::new(5, 1, A);
        let y = Hlc::new(5, 1, B);
        assert!(x < y);
        assert!(x.to_string() < y.to_string());
        assert_eq!(x.to_string().parse::<Hlc>().unwrap(), x);
        let hi = Hlc::new(5, 10, A);
        let lo = Hlc::new(5, 9, B);
        assert!(lo < hi && lo.to_string() < hi.to_string());
    }
}

#[cfg(feature = "openapi")]
string_schema!(
    Hlc,
    "Hlc",
    "Hybrid logical clock `{physical:015}-{counter:05}-{device}`",
    None
);

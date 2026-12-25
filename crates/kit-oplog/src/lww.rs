//! Last-writer-wins registers keyed by HLC: the merge rule for entity fields and settings.

use kit_hlc::Hlc;
use std::collections::BTreeMap;

/// One register: the value written with the greatest [`Hlc`] wins (the HLC embeds the device id, so
/// ties are impossible between distinct ops). Applying the same writes in any order gives the same value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lww<T> {
    stamp: Hlc,
    value: T,
}

impl<T> Lww<T> {
    /// A register holding `value` written at `stamp`.
    pub fn new(stamp: Hlc, value: T) -> Self {
        Lww { stamp, value }
    }

    /// Offer a write. Returns whether it replaced the current value.
    pub fn set(&mut self, stamp: Hlc, value: T) -> bool {
        if stamp > self.stamp {
            self.stamp = stamp;
            self.value = value;
            true
        } else {
            false
        }
    }

    /// The current value.
    pub fn get(&self) -> &T {
        &self.value
    }

    /// The HLC of the winning write.
    pub fn stamp(&self) -> Hlc {
        self.stamp
    }
}

/// A map of [`Lww`] registers (settings, entity fields).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LwwMap<K: Ord, T> {
    map: BTreeMap<K, Lww<T>>,
}

impl<K: Ord, T> Default for LwwMap<K, T> {
    fn default() -> Self {
        LwwMap {
            map: BTreeMap::new(),
        }
    }
}

impl<K: Ord, T> LwwMap<K, T> {
    /// Offer a write for `key`. Returns whether it won.
    pub fn set(&mut self, key: K, stamp: Hlc, value: T) -> bool {
        if let Some(r) = self.map.get_mut(&key) {
            r.set(stamp, value)
        } else {
            self.map.insert(key, Lww::new(stamp, value));
            true
        }
    }

    /// A copy of the register of `key` (value and stamp), to hand to [`LwwMap::restore`] later: the building
    /// block of an undo step for a field write.
    pub fn register(&self, key: &K) -> Option<Lww<T>>
    where
        T: Clone,
    {
        self.map.get(key).cloned()
    }

    /// Put the register of `key` back to `prev` (`None` removes it). Inverse of a [`LwwMap::set`].
    pub fn restore(&mut self, key: K, prev: Option<Lww<T>>) {
        match prev {
            Some(r) => {
                self.map.insert(key, r);
            }
            None => {
                self.map.remove(&key);
            }
        }
    }

    /// Current value of `key`.
    pub fn get(&self, key: &K) -> Option<&T> {
        self.map.get(key).map(Lww::get)
    }

    /// Winning stamp of `key`.
    pub fn stamp(&self, key: &K) -> Option<Hlc> {
        self.map.get(key).map(Lww::stamp)
    }

    /// Iterate `(key, value)` in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&K, &T)> {
        self.map.iter().map(|(k, r)| (k, r.get()))
    }

    /// Number of keys.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether the map is empty.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit_hlc::Id;

    #[test]
    fn highest_hlc_wins_in_any_order() {
        let (a, b) = (Id::from_u128(1), Id::from_u128(2));
        let writes = [
            (Hlc::new(5, 0, a), "x"),
            (Hlc::new(5, 0, b), "y"),
            (Hlc::new(4, 9, b), "z"),
        ];
        let mut fwd = LwwMap::<&str, &str>::default();
        for (h, v) in &writes {
            fwd.set("k", *h, *v);
        }
        let mut rev = LwwMap::<&str, &str>::default();
        for (h, v) in writes.iter().rev() {
            rev.set("k", *h, *v);
        }
        assert_eq!(fwd, rev);
        assert_eq!(
            fwd.get(&"k"),
            Some(&"y"),
            "same millisecond: device breaks the tie"
        );
    }
}

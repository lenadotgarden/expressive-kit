//! Tombstones (void ops): undo is an op, never a delete.
//!
//! Rules (identical to Lilac, any arrival order):
//!
//! * a void wins over its target whenever both are present, even when it arrived first;
//! * a void of a void restores the target (voids nest, depth capped at 8);
//! * a void targeting itself is ignored.

use kit_hlc::Id;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum nesting followed when resolving void-of-void chains.
const MAX_DEPTH: u8 = 8;

/// Index of void ops by target.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tombstones {
    by_target: BTreeMap<Id, BTreeSet<Id>>,
}

impl Tombstones {
    /// Record that op `void_id` voids `target`. Idempotent.
    pub fn record(&mut self, void_id: Id, target: Id) {
        self.by_target.entry(target).or_default().insert(void_id);
    }

    /// Forget that `void_id` voids `target` (inverse of [`Tombstones::record`], used by rollbacks).
    pub fn forget(&mut self, void_id: &Id, target: &Id) {
        if let Some(set) = self.by_target.get_mut(target) {
            set.remove(void_id);
            if set.is_empty() {
                self.by_target.remove(target);
            }
        }
    }

    /// Every `(void op, target)` pair, for snapshots.
    pub fn pairs(&self) -> Vec<(Id, Id)> {
        self.by_target
            .iter()
            .flat_map(|(t, vs)| vs.iter().map(move |v| (*v, *t)))
            .collect()
    }

    /// Whether `target` is currently voided (an effective, not itself voided, void exists).
    pub fn is_voided(&self, target: &Id) -> bool {
        self.voided_depth(target, 0)
    }

    fn voided_depth(&self, target: &Id, depth: u8) -> bool {
        if depth > MAX_DEPTH {
            return false;
        }
        self.by_target.get(target).is_some_and(|vs| {
            vs.iter()
                .any(|v| *v != *target && !self.voided_depth(v, depth + 1))
        })
    }

    /// Ids of the void ops that point at `target`, effective or not.
    pub fn voids_of(&self, target: &Id) -> impl Iterator<Item = &Id> {
        self.by_target.get(target).into_iter().flatten()
    }

    /// Number of distinct targets with at least one void.
    pub fn len(&self) -> usize {
        self.by_target.len()
    }

    /// Whether no void was recorded.
    pub fn is_empty(&self) -> bool {
        self.by_target.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i(n: u128) -> Id {
        Id::from_u128(n)
    }

    #[test]
    fn void_and_void_of_void() {
        let mut t = Tombstones::default();
        assert!(!t.is_voided(&i(1)));
        t.record(i(2), i(1));
        assert!(t.is_voided(&i(1)));
        t.record(i(3), i(2));
        assert!(!t.is_voided(&i(1)), "void of the void restores the target");
        t.record(i(4), i(3));
        assert!(t.is_voided(&i(1)), "and a void of that void voids again");
    }

    #[test]
    fn self_void_is_ignored() {
        let mut t = Tombstones::default();
        t.record(i(1), i(1));
        assert!(!t.is_voided(&i(1)));
    }

    #[test]
    fn order_of_recording_does_not_matter() {
        let pairs = [(i(2), i(1)), (i(3), i(2)), (i(4), i(3))];
        let mut a = Tombstones::default();
        for (v, t) in &pairs {
            a.record(*v, *t);
        }
        let mut b = Tombstones::default();
        for (v, t) in pairs.iter().rev() {
            b.record(*v, *t);
        }
        assert_eq!(a, b);
        assert_eq!(a.is_voided(&i(1)), b.is_voided(&i(1)));
    }
}

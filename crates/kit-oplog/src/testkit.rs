//! Helpers for convergence tests of any [`Domain`]: deterministic shuffles and an equality oracle.
//! Apps use them to prove their `apply` is order-insensitive (Lilac's `order_insensitive.rs` suite).

use crate::domain::{Domain, Origin};
use crate::log::OpLog;
use crate::op::Op;

/// A tiny deterministic PRNG (xorshift64*) so tests need no `rand` dependency.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seeded generator (seed 0 is remapped).
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform-ish value below `n` (`n > 0`).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }

    /// In-place Fisher-Yates shuffle.
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

/// Fold `ops` in the given order as a replica.
pub fn fold<D: Domain>(ops: &[Op<D::Payload>]) -> OpLog<D> {
    let mut log = OpLog::<D>::new();
    for op in ops {
        log.apply(op.clone(), Origin::Replica)
            .expect("op must fold in a convergence test");
    }
    log
}

/// Assert that `observe(log)` is identical for the given order, the reverse order and `shuffles`
/// random orders, also when every op is delivered twice. `observe` should return a canonical form of
/// whatever the app derives (JSON string, debug string, ...).
pub fn assert_converges<D, T>(
    ops: &[Op<D::Payload>],
    shuffles: usize,
    seed: u64,
    observe: impl Fn(&OpLog<D>) -> T,
) where
    D: Domain,
    T: PartialEq + std::fmt::Debug,
{
    let base = observe(&fold::<D>(ops));
    let mut rev = ops.to_vec();
    rev.reverse();
    assert_eq!(base, observe(&fold::<D>(&rev)), "reverse order diverged");
    let mut rng = Rng::new(seed);
    for round in 0..shuffles {
        let mut v = ops.to_vec();
        rng.shuffle(&mut v);
        assert_eq!(
            base,
            observe(&fold::<D>(&v)),
            "shuffle {round} diverged (seed {seed})"
        );
        let mut twice = v.clone();
        twice.extend(v);
        assert_eq!(
            base,
            observe(&fold::<D>(&twice)),
            "duplicate delivery diverged in shuffle {round} (seed {seed})"
        );
    }
}

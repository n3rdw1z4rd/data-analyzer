//! A small seeded random generator: PCG32 (O'Neill's XSH-RR 64/32).
//!
//! Results must be repeatable, so all randomness comes from here. The `rand`
//! crate has changed its algorithms between versions, which would silently
//! change saved results.

use crate::hash::{key, mix64};

const MULTIPLIER: u64 = 6_364_136_223_846_793_005;

/// A stream of random numbers, decided entirely by how it was seeded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcg32 {
    state: u64,
    inc: u64,
}

impl Pcg32 {
    /// Seed exactly like the reference `pcg32_srandom_r(seed, stream)`.
    pub const fn new(seed: u64, stream: u64) -> Self {
        let mut rng = Self {
            state: 0,
            inc: (stream << 1) | 1,
        };
        rng.step();
        rng.state = rng.state.wrapping_add(seed);
        rng.step();
        rng
    }

    /// A stream for one job, seeded from (seed, purpose, values). Give every job
    /// its own purpose, so changing one never shifts the numbers another gets.
    pub fn keyed(seed: u64, purpose: u64, values: &[u64]) -> Self {
        let k = key(seed, purpose, values);
        Self::new(k, mix64(k))
    }

    /// Move to the next state.
    #[inline]
    const fn step(&mut self) {
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(self.inc);
    }

    /// Uniform over every `u32`.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.step();
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        xorshifted.rotate_right((old >> 59) as u32)
    }

    /// Uniform integer in `0..bound`, without modulo bias (Lemire's method).
    /// Panics if `bound` is 0.
    pub fn below(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "Pcg32::below(0)");
        let mut m = self.next_u32() as u64 * bound as u64;
        if (m as u32) < bound {
            // Rust: `wrapping_neg() % bound` is (2^32 - bound) % bound, the number
            // of low values to reject so every result is equally likely.
            let threshold = bound.wrapping_neg() % bound;
            while (m as u32) < threshold {
                m = self.next_u32() as u64 * bound as u64;
            }
        }
        (m >> 32) as u32
    }

    /// Uniform float in `[0, 1)`. The integer converts exactly, so the result is
    /// the same everywhere.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Bell-shaped, mean 0, standard deviation 0.5, never beyond ±1.5. A sum of
    /// three uniforms: no `ln` or `cos`, whose last bits differ by platform.
    pub fn bell(&mut self) -> f32 {
        self.next_f32() + self.next_f32() + self.next_f32() - 1.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::purpose;

    /// First outputs of the reference C demo, seeded `pcg32_srandom(42, 54)`.
    #[test]
    fn matches_reference_pcg32() {
        let mut rng = Pcg32::new(42, 54);
        let out: Vec<u32> = (0..6).map(|_| rng.next_u32()).collect();
        assert_eq!(
            out,
            [
                0xa15c02b7, 0x7b47f409, 0xba1d3330, 0x83d2f293, 0xbfa4784b, 0xcbed606e
            ]
        );
    }

    #[test]
    fn below_hits_every_value_evenly() {
        let mut rng = Pcg32::new(1, 2);
        let mut seen = [0u32; 7];
        for _ in 0..7000 {
            seen[rng.below(7) as usize] += 1;
        }
        assert!(seen.iter().all(|&n| (850..1150).contains(&n)), "{seen:?}");
    }

    #[test]
    fn bell_is_centered_and_bounded() {
        let mut rng = Pcg32::new(3, 4);
        let v: Vec<f32> = (0..20_000).map(|_| rng.bell()).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32;
        assert!(mean.abs() < 0.02, "{mean}");
        assert!((var.sqrt() - 0.5).abs() < 0.02, "{var}");
        assert!(v.iter().all(|x| x.abs() <= 1.5));
    }

    #[test]
    fn keyed_streams_repeat_and_differ() {
        let take = |mut r: Pcg32| (0..4).map(|_| r.next_u32()).collect::<Vec<_>>();
        let a = take(Pcg32::keyed(9, purpose("a"), &[1]));
        assert_eq!(a, take(Pcg32::keyed(9, purpose("a"), &[1])));
        assert_ne!(a, take(Pcg32::keyed(9, purpose("b"), &[1])));
    }
}

//! A small noise generator of our own: xoshiro128** (Blackman & Vigna 2018), seeded per note.
//!
//! Audio noise needs no cryptographic quality, and `bandtable-proptest`'s ChaCha8 is test support, so the
//! synth carries its own. A note's generator is seeded from `SynthConfig::seed` and the note's key
//! alone, never from the pool voice it lands in or the frame it is scheduled at (the page counts
//! frames from whenever it was started, the WAV from zero), so the same score sounds the same in
//! the page and in the download, and when a smaller pool steals voices differently.

use crate::cast::narrow;

/// The state of one note's generator.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Noise {
    state: [u32; 4],
}

/// One step of `SplitMix32`, to spread a seed over the generator's four words.
const fn splitmix32(state: &mut u32) -> u32 {
    *state = state.wrapping_add(0x9E37_79B9);
    let mut mixed = *state;
    mixed = (mixed ^ (mixed >> 16)).wrapping_mul(0x21F0_AAAD);
    mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x735A_2D97);
    mixed ^ (mixed >> 15)
}

impl Noise {
    /// A generator that has not been seeded: it is replaced when a note starts.
    pub(crate) const fn unseeded() -> Self {
        Self { state: [0; 4] }
    }

    /// A generator that depends only on the synth's `seed` and the note's `key`.
    pub(crate) const fn new(seed: u32, key: u32) -> Self {
        let mut mix = seed ^ key.wrapping_mul(0x85EB_CA6B).rotate_left(13);
        let state = [
            splitmix32(&mut mix),
            splitmix32(&mut mix),
            splitmix32(&mut mix),
            splitmix32(&mut mix),
        ];
        Self { state }
    }

    /// The next value, uniform in [−1, 1).
    pub(crate) fn next(&mut self) -> f32 {
        let [s0, s1, s2, s3] = self.state;
        let result = s1.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let shifted = s1 << 9;
        let s2 = s2 ^ s0;
        let s3 = s3 ^ s1;
        let s1 = s1 ^ s2;
        let s0 = s0 ^ s3;
        self.state = [s0, s1, s2 ^ shifted, s3.rotate_left(11)];
        narrow(f64::from(result >> 8) / 8_388_608.0 - 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_and_key_give_the_same_noise_and_others_differ() {
        let take = |seed: u32, key: u32| {
            let mut noise = Noise::new(seed, key);
            (0..64).map(|_| noise.next().to_bits()).collect::<alloc::vec::Vec<_>>()
        };
        assert_eq!(take(1, 7), take(1, 7));
        assert_ne!(take(1, 7), take(2, 7));
        assert_ne!(take(1, 7), take(1, 8));
    }

    #[test]
    fn the_values_stay_in_range_and_are_balanced() {
        bandtable_proptest::check!(
            "noise_range_and_mean",
            |source| (source.any_u64(), source.any_u64()),
            |&(seed, key)| {
                let mut noise = Noise::new(
                    u32::try_from(seed & 0xFFFF_FFFF).unwrap_or(0),
                    u32::try_from(key & 0xFFFF_FFFF).unwrap_or(0),
                );
                let (mut sum, mut peak) = (0.0_f64, 0.0_f32);
                for _ in 0..4096 {
                    let value = noise.next();
                    sum += f64::from(value);
                    peak = peak.max(value.abs());
                }
                (-1.0..1.0).contains(&noise.next()) && peak <= 1.0 && (sum / 4096.0).abs() < 0.08
            }
        );
    }
}

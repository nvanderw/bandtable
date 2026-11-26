//! A seeded ChaCha8 random number generator (Bernstein, "ChaCha, a variant of Salsa20", 2008).
//!
//! The keystream is the standard ChaCha8 keystream for the given key, so it is identical on every
//! platform and does not change under a dependency update (docs/probabilistic-models.md). Words
//! are read little-endian from each 64-byte block, blocks in counter order.
//!
//! Only the *seeding* is ours: [`ChaCha8Rng::from_seed`] expands a `u64` into a 256-bit key with
//! SplitMix64 (Steele, Lea & Flood, 2014). It is not compatible with any other library's seeding.

/// "expand 32-byte k" as four little-endian words.
const CONSTANTS: [u32; 4] = [0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574];
/// ChaCha8 is four double rounds.
const DOUBLE_ROUNDS_CHACHA8: u32 = 4;

/// A deterministic random number generator based on the ChaCha8 stream cipher.
#[derive(Clone, Debug)]
pub struct ChaCha8Rng {
    key: [u32; 8],
    counter: u64,
    block: [u32; 16],
    next_word: usize,
}

impl ChaCha8Rng {
    /// Creates a generator from a 64-bit seed, expanded to a key with SplitMix64.
    #[must_use]
    pub fn from_seed(seed: u64) -> Self {
        let mut mixer = seed;
        let (k0, k1) = split(splitmix64(&mut mixer));
        let (k2, k3) = split(splitmix64(&mut mixer));
        let (k4, k5) = split(splitmix64(&mut mixer));
        let (k6, k7) = split(splitmix64(&mut mixer));
        Self::from_key([k0, k1, k2, k3, k4, k5, k6, k7])
    }

    /// Creates a generator from a 256-bit key given as eight little-endian words, with the
    /// counter and nonce zero. This is what the published test vectors use.
    #[must_use]
    pub const fn from_key(key: [u32; 8]) -> Self {
        Self {
            key,
            counter: 0,
            block: [0; 16],
            // Past the end, so the first call computes block 0.
            next_word: 16,
        }
    }

    /// The next 32 bits of the keystream.
    pub fn next_u32(&mut self) -> u32 {
        if let Some(word) = self.block.get(self.next_word).copied() {
            self.next_word = self.next_word.saturating_add(1);
            return word;
        }
        self.block = block(&self.key, self.counter, DOUBLE_ROUNDS_CHACHA8);
        // A 64-bit counter of 64-byte blocks cannot wrap in any real run (2^70 bytes).
        self.counter = self.counter.wrapping_add(1);
        self.next_word = 1;
        self.block.first().copied().unwrap_or(0)
    }

    /// The next 64 bits: two words, the earlier one in the low half.
    pub fn next_u64(&mut self) -> u64 {
        let low = self.next_u32();
        let high = self.next_u32();
        u64::from(low) | (u64::from(high) << 32)
    }

    /// A uniformly distributed value in `0..bound`, without modulo bias. `bound == 0` gives 0.
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        // Reject the top sliver of the range that would make small residues more likely.
        let remainder = u64::MAX.checked_rem(bound).unwrap_or(0);
        let limit = u64::MAX.saturating_sub(remainder);
        loop {
            let candidate = self.next_u64();
            if candidate < limit {
                return candidate.checked_rem(bound).unwrap_or(0);
            }
        }
    }
}

/// Splits a word into its low and high 32 bits.
fn split(word: u64) -> (u32, u32) {
    // Both halves fit in 32 bits by construction, so the fallbacks are never taken.
    let low = u32::try_from(word & 0xffff_ffff).unwrap_or(0);
    let high = u32::try_from(word >> 32).unwrap_or(0);
    (low, high)
}

/// One step of SplitMix64.
const fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// One ChaCha quarter round on four state words, by index.
#[expect(
    clippy::indexing_slicing,
    reason = "the indices are literals from the fixed round schedule below, all below 16"
)]
const fn quarter_round(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(12);
    state[a] = state[a].wrapping_add(state[b]);
    state[d] = (state[d] ^ state[a]).rotate_left(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_left(7);
}

/// The ChaCha block function with a 64-bit counter and a zero nonce (the original layout).
pub(crate) fn block(key: &[u32; 8], counter: u64, double_rounds: u32) -> [u32; 16] {
    let (counter_low, counter_high) = split(counter);
    let [k0, k1, k2, k3, k4, k5, k6, k7] = *key;
    let [c0, c1, c2, c3] = CONSTANTS;
    let initial: [u32; 16] = [
        c0,
        c1,
        c2,
        c3,
        k0,
        k1,
        k2,
        k3,
        k4,
        k5,
        k6,
        k7,
        counter_low,
        counter_high,
        0,
        0,
    ];
    let mut state = initial;
    for _ in 0..double_rounds {
        quarter_round(&mut state, 0, 4, 8, 12);
        quarter_round(&mut state, 1, 5, 9, 13);
        quarter_round(&mut state, 2, 6, 10, 14);
        quarter_round(&mut state, 3, 7, 11, 15);
        quarter_round(&mut state, 0, 5, 10, 15);
        quarter_round(&mut state, 1, 6, 11, 12);
        quarter_round(&mut state, 2, 7, 8, 13);
        quarter_round(&mut state, 3, 4, 9, 14);
    }
    let mut output = [0_u32; 16];
    for ((out, mixed), original) in output.iter_mut().zip(state).zip(initial) {
        *out = mixed.wrapping_add(original);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words of a keystream block as the published little-endian byte string gives them.
    fn words_from_hex(hex: &str) -> Vec<u32> {
        // Eight hex digits are four keystream bytes, which make one little-endian word.
        hex.as_bytes()
            .chunks(8)
            .map(|digits| {
                let text = core::str::from_utf8(digits).unwrap();
                u32::from_str_radix(text, 16).unwrap().swap_bytes()
            })
            .collect()
    }

    /// draft-strombergson-chacha-test-vectors, test case 1 (all-zero key, nonce and counter): the
    /// first keystream block with 8 rounds.
    const CHACHA8_ZERO_KEY_BLOCK_0: &str = "3e00ef2f895f40d67f5bb8e81f09a5a12c840ec3ce9a7f3b181be188ef711a1e984ce172b9216f419f445367456d5619314a42a3da86b001387bfdb80e0cfe42";

    /// The same document, 20 rounds: checks the block function itself against the best-known vector.
    const CHACHA20_ZERO_KEY_BLOCK_0: &str = "76b8e0ada0f13d90405d6ae55386bd28bdd219b8a08ded1aa836efcc8b770dc7da41597c5157488d7724e03fb8d84a376a43b8f41518a11cc387b669b2ee6586";

    #[test]
    fn chacha8_matches_published_zero_key_vector() {
        let mut rng = ChaCha8Rng::from_key([0; 8]);
        let produced: Vec<u32> = (0..16).map(|_| rng.next_u32()).collect();
        assert_eq!(produced, words_from_hex(CHACHA8_ZERO_KEY_BLOCK_0));
    }

    #[test]
    fn block_function_matches_chacha20_zero_key_vector() {
        let produced = block(&[0; 8], 0, 10);
        assert_eq!(produced.to_vec(), words_from_hex(CHACHA20_ZERO_KEY_BLOCK_0));
    }

    #[test]
    fn second_block_uses_the_next_counter() {
        let mut rng = ChaCha8Rng::from_key([0; 8]);
        let produced: Vec<u32> = (0..32).map(|_| rng.next_u32()).collect();
        assert_eq!(produced[16..], block(&[0; 8], 1, 4));
    }

    #[test]
    fn same_seed_same_stream_different_seed_different_stream() {
        let mut a = ChaCha8Rng::from_seed(7);
        let mut b = ChaCha8Rng::from_seed(7);
        let mut c = ChaCha8Rng::from_seed(8);
        let from_a: Vec<u64> = (0..40).map(|_| a.next_u64()).collect();
        let from_b: Vec<u64> = (0..40).map(|_| b.next_u64()).collect();
        let from_c: Vec<u64> = (0..40).map(|_| c.next_u64()).collect();
        assert_eq!(from_a, from_b);
        assert_ne!(from_a, from_c);
    }

    #[test]
    fn splitmix64_matches_reference_values() {
        // Reference output of Vigna's splitmix64.c for state 0.
        let mut state = 0;
        assert_eq!(splitmix64(&mut state), 0xe220_a839_7b1d_cdaf);
        assert_eq!(splitmix64(&mut state), 0x6e78_9e6a_a1b9_65f4);
    }

    #[test]
    fn below_stays_in_range_and_covers_it() {
        let mut rng = ChaCha8Rng::from_seed(1);
        let mut seen = [false; 6];
        for _ in 0..500 {
            let value = rng.below(6);
            assert!(value < 6);
            seen[usize::try_from(value).unwrap()] = true;
        }
        assert!(seen.iter().all(|hit| *hit));
        assert_eq!(rng.below(0), 0);
        assert_eq!(rng.below(1), 0);
    }
}

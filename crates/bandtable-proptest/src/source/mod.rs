//! The stream of choices a generator draws from, recorded so that it can be replayed and shrunk.

use crate::chacha::ChaCha8Rng;

/// A hard cap on draws per generated value, so a generator with a runaway loop still terminates.
/// Past the cap every draw returns 0.
const MAX_DRAWS: usize = 1 << 16;

#[derive(Debug)]
enum Mode {
    /// Fresh random draws.
    Random(ChaCha8Rng),
    /// Replay of a recorded sequence; once it runs out, draws return 0 (the simplest choice).
    Replay { choices: Vec<u64>, cursor: usize },
}

/// Where a generator gets its randomness. Every draw is recorded in [`Source::trace`].
#[derive(Debug)]
pub struct Source {
    mode: Mode,
    trace: Vec<u64>,
}

impl Source {
    /// A source of fresh random draws.
    #[must_use]
    pub const fn random(rng: ChaCha8Rng) -> Self {
        Self {
            mode: Mode::Random(rng),
            trace: Vec::new(),
        }
    }

    /// A source that replays `choices`, then returns zeros.
    #[must_use]
    pub const fn replay(choices: Vec<u64>) -> Self {
        Self {
            mode: Mode::Replay { choices, cursor: 0 },
            trace: Vec::new(),
        }
    }

    /// The draws made so far. Replaying them through the same generator rebuilds the same value.
    #[must_use]
    pub fn trace(&self) -> &[u64] {
        &self.trace
    }

    /// Consumes the source and returns its trace.
    #[must_use]
    pub fn into_trace(self) -> Vec<u64> {
        self.trace
    }

    /// A value in `0..bound` (0 if `bound` is 0). Smaller values are "simpler" for shrinking.
    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 || self.trace.len() >= MAX_DRAWS {
            self.trace.push(0);
            return 0;
        }
        let value = match &mut self.mode {
            Mode::Random(rng) => rng.below(bound),
            Mode::Replay { choices, cursor } => {
                let recorded = choices.get(*cursor).copied().unwrap_or(0);
                *cursor = cursor.saturating_add(1);
                // Shrinking may lower an earlier draw so that a later bound shrinks too.
                recorded.min(bound.saturating_sub(1))
            }
        };
        self.trace.push(value);
        value
    }

    /// Any `u64`. Shrinks toward 0.
    pub fn any_u64(&mut self) -> u64 {
        if self.trace.len() >= MAX_DRAWS {
            self.trace.push(0);
            return 0;
        }
        let value = match &mut self.mode {
            Mode::Random(rng) => rng.next_u64(),
            Mode::Replay { choices, cursor } => {
                let recorded = choices.get(*cursor).copied().unwrap_or(0);
                *cursor = cursor.saturating_add(1);
                recorded
            }
        };
        self.trace.push(value);
        value
    }

    /// An `i64` in `low..=high`, shrinking toward `low`. Panics-free: if `high < low`, returns `low`.
    pub fn i64_in(&mut self, low: i64, high: i64) -> i64 {
        let span = i128::from(high)
            .saturating_sub(i128::from(low))
            .saturating_add(1);
        let Ok(count) = u64::try_from(span) else {
            // The span is empty (`high < low`) or covers all of `i64` plus one.
            return if span <= 0 {
                low
            } else {
                let offset = self.any_u64();
                low.wrapping_add_unsigned(offset)
            };
        };
        low.wrapping_add_unsigned(self.below(count))
    }

    /// An `i32` in `low..=high`, shrinking toward `low`.
    pub fn i32_in(&mut self, low: i32, high: i32) -> i32 {
        let value = self.i64_in(i64::from(low), i64::from(high));
        i32::try_from(value).unwrap_or(low)
    }

    /// A `usize` in `low..=high`, shrinking toward `low`.
    pub fn usize_in(&mut self, low: usize, high: usize) -> usize {
        let low64 = u64::try_from(low).unwrap_or(u64::MAX);
        let high64 = u64::try_from(high).unwrap_or(u64::MAX);
        let span = high64.saturating_sub(low64).saturating_add(1);
        let offset = if span == 0 {
            self.any_u64()
        } else {
            self.below(span)
        };
        usize::try_from(low64.saturating_add(offset)).unwrap_or(low)
    }

    /// A `u8`, shrinking toward 0.
    pub fn u8(&mut self) -> u8 {
        u8::try_from(self.below(256)).unwrap_or(0)
    }

    /// A boolean, shrinking toward `false`.
    pub fn bool(&mut self) -> bool {
        self.below(2) == 1
    }

    /// One element of `items`, shrinking toward the first. `None` if `items` is empty.
    pub fn choose<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        let count = u64::try_from(items.len()).unwrap_or(u64::MAX);
        let index = usize::try_from(self.below(count)).unwrap_or(0);
        items.get(index)
    }

    /// A vector of between `min_len` and `max_len` elements, shrinking toward shorter.
    pub fn vec_of<T>(
        &mut self,
        min_len: usize,
        max_len: usize,
        mut element: impl FnMut(&mut Self) -> T,
    ) -> Vec<T> {
        let length = self.usize_in(min_len, max_len.max(min_len));
        let mut items = Vec::with_capacity(length.min(1024));
        for _ in 0..length {
            items.push(element(self));
        }
        items
    }

    /// Arbitrary bytes, up to `max_len` of them.
    pub fn bytes(&mut self, max_len: usize) -> Vec<u8> {
        self.vec_of(0, max_len, Self::u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_reproduces_the_recorded_trace() {
        let mut first = Source::random(ChaCha8Rng::from_seed(3));
        let drawn: Vec<i64> = (0..20).map(|_| first.i64_in(-5, 5)).collect();
        let mut again = Source::replay(first.into_trace());
        let replayed: Vec<i64> = (0..20).map(|_| again.i64_in(-5, 5)).collect();
        assert_eq!(drawn, replayed);
    }

    #[test]
    fn exhausted_replay_returns_the_simplest_value() {
        let mut source = Source::replay(Vec::new());
        assert_eq!(source.i64_in(-5, 5), -5);
        assert!(!source.bool());
        assert_eq!(source.vec_of(0, 9, Source::u8), Vec::<u8>::new());
    }

    #[test]
    fn ranges_are_respected_including_extremes() {
        let mut source = Source::random(ChaCha8Rng::from_seed(9));
        for _ in 0..200 {
            let value = source.i64_in(i64::MIN, i64::MAX);
            let _ = value;
            assert!((-3..=3).contains(&source.i32_in(-3, 3)));
            assert!((2..=4).contains(&source.usize_in(2, 4)));
        }
        assert_eq!(source.i64_in(5, 4), 5);
        assert_eq!(source.i64_in(7, 7), 7);
    }

    #[test]
    fn replay_clamps_a_recorded_value_to_a_smaller_bound() {
        let mut source = Source::replay(vec![100]);
        assert_eq!(source.below(10), 9);
    }

    #[test]
    fn choose_handles_empty_and_nonempty() {
        let mut source = Source::replay(vec![1]);
        assert_eq!(source.choose(&['a', 'b', 'c']), Some(&'b'));
        assert_eq!(source.choose::<u8>(&[]), None);
    }
}

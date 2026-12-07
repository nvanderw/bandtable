//! The stream of choices a generator draws from, recorded so that it can be replayed and shrunk.

use crate::chacha::ChaCha8Rng;

/// A hard cap on draws per generated value, so a generator with a runaway loop still terminates.
/// Past the cap every draw returns 0.
const MAX_DRAWS: usize = 1 << 16;

/// A random draw is an edge of its range in one draw of this many (plans/property-search.md, G.2):
/// bugs gather at the ends of ranges, at empty and full lists, and at 0 and ±1, which a uniform draw
/// from a wide range almost never gives.
const EDGE_ONE_IN: u64 = 8;

#[derive(Debug)]
enum Mode {
    /// Fresh random draws.
    Random(ChaCha8Rng),
    /// Replay of a recorded sequence; once it runs out, draws return 0 (the simplest choice).
    Replay { choices: Vec<u64>, cursor: usize },
    /// One case of a walk over every case: a replay that also records each draw's bound, `None`
    /// for a draw without one ([`Source::any_u64`]), so that the next case can be found.
    Enumerate {
        prefix: Vec<u64>,
        cursor: usize,
        bounds: Vec<Option<u64>>,
    },
}

/// What a generator drew in one case of a walk over every case, with the bound of each draw.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Enumerated {
    /// Every draw, in order.
    pub(crate) trace: Vec<u64>,
    /// The bound of each draw: the draw was in `0..bound`, or had none.
    pub(crate) bounds: Vec<Option<u64>>,
}

/// The draws of one element of a list that [`Source::vec_of`] generated. Knowing them, the shrinker
/// can delete the element whole and shorten the list by one in the same candidate, as the reducer of
/// Hypothesis does (plans/property-search.md, finding 1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Span {
    /// The index of the draw that chose the list's length.
    pub(crate) length_draw: usize,
    /// The index of the element's first draw.
    pub(crate) start: usize,
    /// One past the index of the element's last draw.
    pub(crate) end: usize,
}

/// What a generator drew: the draws, and where the elements of its lists lie among them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Recording {
    /// Every draw, in order.
    pub(crate) trace: Vec<u64>,
    /// One span per list element, in the order the elements were finished.
    pub(crate) spans: Vec<Span>,
}

/// Where a generator gets its randomness. Every draw is recorded in [`Source::trace`].
#[derive(Debug)]
pub struct Source {
    mode: Mode,
    trace: Vec<u64>,
    spans: Vec<Span>,
}

impl Source {
    /// A source of fresh random draws.
    #[must_use]
    pub const fn random(rng: ChaCha8Rng) -> Self {
        Self {
            mode: Mode::Random(rng),
            trace: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// A source that replays `choices`, then returns zeros.
    #[must_use]
    pub const fn replay(choices: Vec<u64>) -> Self {
        Self {
            mode: Mode::Replay { choices, cursor: 0 },
            trace: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// A source for one case of a walk over every case: it draws `prefix`, then zeros, and records
    /// the bound of every draw.
    pub(crate) const fn enumerate(prefix: Vec<u64>) -> Self {
        Self {
            mode: Mode::Enumerate {
                prefix,
                cursor: 0,
                bounds: Vec::new(),
            },
            trace: Vec::new(),
            spans: Vec::new(),
        }
    }

    /// Consumes a source made by [`Source::enumerate`] and returns its draws with their bounds.
    pub(crate) fn into_enumerated(self) -> Enumerated {
        let bounds = match self.mode {
            Mode::Enumerate { bounds, .. } => bounds,
            Mode::Random(_) | Mode::Replay { .. } => Vec::new(),
        };
        Enumerated {
            trace: self.trace,
            bounds,
        }
    }

    /// Consumes the source and returns its draws with the spans of its list elements.
    pub(crate) fn into_recording(self) -> Recording {
        Recording {
            trace: self.trace,
            spans: self.spans,
        }
    }

    /// The draws made so far. Replaying them through the same generator rebuilds the same value.
    #[must_use]
    pub fn trace(&self) -> &[u64] {
        &self.trace
    }

    /// A value in `0..bound` (0 if `bound` is 0). Smaller values are "simpler" for shrinking. A random
    /// draw is 0 or `bound - 1` more often than its share.
    pub fn below(&mut self, bound: u64) -> u64 {
        self.draw(bound, None)
    }

    /// A draw in `0..bound`. In random mode one draw in [`EDGE_ONE_IN`] is an edge: 0, `bound - 1`,
    /// or one of `inner` if given. The trace records only the value, so replay is unchanged.
    fn draw(&mut self, bound: u64, inner: Option<[u64; 3]>) -> u64 {
        if bound == 0 || self.trace.len() >= MAX_DRAWS {
            return self.push(0, Some(1));
        }
        let value = match &mut self.mode {
            Mode::Random(rng) => random_draw(rng, bound, inner),
            // Shrinking may lower an earlier draw so that a later bound shrinks too.
            Mode::Replay {
                choices: recorded,
                cursor,
            }
            | Mode::Enumerate {
                prefix: recorded,
                cursor,
                ..
            } => take(recorded, cursor).min(bound.saturating_sub(1)),
        };
        self.push(value, Some(bound))
    }

    /// Records a draw and, in a walk over every case, its bound.
    fn push(&mut self, value: u64, bound: Option<u64>) -> u64 {
        if let Mode::Enumerate { bounds, .. } = &mut self.mode {
            bounds.push(bound);
        }
        self.trace.push(value);
        value
    }

    /// Any `u64`. Shrinks toward 0. A domain with such a draw is too large to walk whole.
    pub fn any_u64(&mut self) -> u64 {
        if self.trace.len() >= MAX_DRAWS {
            return self.push(0, Some(1));
        }
        let value = match &mut self.mode {
            Mode::Random(rng) => rng.next_u64(),
            Mode::Replay {
                choices: recorded,
                cursor,
            }
            | Mode::Enumerate {
                prefix: recorded,
                cursor,
                ..
            } => take(recorded, cursor),
        };
        self.push(value, None)
    }

    /// An `i64` in `low..=high`, shrinking toward `low`. Panics-free: if `high < low`, returns `low`.
    /// A random draw is an end of the range, or -1, 0 or 1 (each moved into the range), more often
    /// than its share; over all of `i64` it is [`Source::any_u64`], which is uniform.
    pub fn i64_in(&mut self, low: i64, high: i64) -> i64 {
        let span = i128::from(high).saturating_sub(i128::from(low)).saturating_add(1);
        let Ok(count) = u64::try_from(span) else {
            // The span is empty (`high < low`) or covers all of `i64` plus one.
            return if span <= 0 {
                low
            } else {
                let offset = self.any_u64();
                low.wrapping_add_unsigned(offset)
            };
        };
        // A count of 0 (`high` is `low - 1`) draws nothing, and `clamp` would panic on it.
        let near_zero = (low <= high).then(|| [-1, 0, 1].map(|value: i64| value.clamp(low, high).abs_diff(low)));
        low.wrapping_add_unsigned(self.draw(count, near_zero))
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
        let offset = if span == 0 { self.any_u64() } else { self.below(span) };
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
    pub fn vec_of<T>(&mut self, min_len: usize, max_len: usize, mut element: impl FnMut(&mut Self) -> T) -> Vec<T> {
        let length_draw = self.trace.len();
        let length = self.usize_in(min_len, max_len.max(min_len));
        let mut items = Vec::with_capacity(length.min(1024));
        for _ in 0..length {
            let start = self.trace.len();
            items.push(element(self));
            self.spans.push(Span {
                length_draw,
                start,
                end: self.trace.len(),
            });
        }
        items
    }

    /// Arbitrary bytes, up to `max_len` of them.
    pub fn bytes(&mut self, max_len: usize) -> Vec<u8> {
        self.vec_of(0, max_len, Self::u8)
    }

    /// Up to `max_len` elements of `items`, each chosen on its own: text over an alphabet, or a list
    /// over a few values. Empty if `items` is empty.
    pub fn picks<T: Copy>(&mut self, max_len: usize, items: &[T]) -> Vec<T> {
        let chosen = self.vec_of(0, max_len, |inner| inner.choose(items).copied());
        chosen.into_iter().flatten().collect()
    }
}

/// The recorded draw at `cursor`, or 0 (the simplest choice) once the record runs out.
fn take(recorded: &[u64], cursor: &mut usize) -> u64 {
    let value = recorded.get(*cursor).copied().unwrap_or(0);
    *cursor = cursor.saturating_add(1);
    value
}

/// A random value in `0..bound` (`bound > 0`): uniform, except that one draw in [`EDGE_ONE_IN`] is
/// 0, `bound - 1`, or one of `inner`, each as likely.
fn random_draw(rng: &mut ChaCha8Rng, bound: u64, inner: Option<[u64; 3]>) -> u64 {
    if rng.below(EDGE_ONE_IN) != 0 {
        return rng.below(bound);
    }
    let edges = if inner.is_some() { 5 } else { 2 };
    match (rng.below(edges), inner) {
        (0, _) => 0,
        (2, Some([first, _, _])) => first,
        (3, Some([_, second, _])) => second,
        (4, Some([_, _, third])) => third,
        _ => bound.saturating_sub(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_reproduces_the_recorded_trace() {
        let mut first = Source::random(ChaCha8Rng::from_seed(3));
        let drawn: Vec<i64> = (0..20).map(|_| first.i64_in(-5, 5)).collect();
        let mut again = Source::replay(first.trace().to_vec());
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
    fn a_random_draw_is_an_edge_far_more_often_than_its_share() {
        let mut source = Source::random(ChaCha8Rng::from_seed(5));
        let draws: Vec<u64> = (0..4000).map(|_| source.below(1_000_000)).collect();
        let count = |edge: u64| draws.iter().filter(|draw| **draw == edge).count();
        // One draw in 16 for each end: about 250 of 4000, where a uniform draw gives none.
        assert!((150..=350).contains(&count(0)), "{}", count(0));
        assert!((150..=350).contains(&count(999_999)), "{}", count(999_999));
    }

    #[test]
    fn a_random_signed_draw_favors_the_ends_and_zero_and_one_either_side_of_it() {
        let mut source = Source::random(ChaCha8Rng::from_seed(6));
        let draws: Vec<i64> = (0..4000).map(|_| source.i64_in(-1_000_000, 1_000_000)).collect();
        let count = |edge: i64| draws.iter().filter(|draw| **draw == edge).count();
        // One draw in 40 for each of the five: about 100 of 4000.
        for edge in [-1_000_000, -1, 0, 1, 1_000_000] {
            assert!((50..=150).contains(&count(edge)), "{edge}: {}", count(edge));
        }
        // Outside the range, 0 and ±1 are moved to its nearer end.
        let mut above = Source::random(ChaCha8Rng::from_seed(7));
        assert!((0..2000).all(|_| (5..=9).contains(&above.i64_in(5, 9))));
        assert_eq!(above.i64_in(5, 4), 5);
    }

    #[test]
    fn replay_clamps_a_recorded_value_to_a_smaller_bound() {
        let mut source = Source::replay(vec![100]);
        assert_eq!(source.below(10), 9);
    }

    #[test]
    fn a_list_records_the_span_of_each_element_and_its_length_draw() {
        let mut source = Source::replay(vec![7, 2, 10, 11, 20, 21, 1, 30]);
        let _first = source.u8();
        let _pairs = source.vec_of(0, 5, |inner| (inner.u8(), inner.u8()));
        let _single = source.vec_of(0, 5, Source::u8);
        let span = |length_draw, start, end| Span { length_draw, start, end };
        assert_eq!(
            source.into_recording().spans,
            vec![span(1, 2, 4), span(1, 4, 6), span(6, 7, 8)]
        );
    }

    #[test]
    fn every_span_follows_its_length_draw_and_lies_in_the_trace_and_a_list_has_one_span_per_element() {
        let result = crate::runner::run(
            &crate::config::Config::in_memory(200),
            "spans_are_well_formed",
            |source| (source.any_u64(), source.usize_in(0, 3), source.usize_in(0, 4)),
            |&(seed, min_len, extra)| {
                let mut lists = Source::random(ChaCha8Rng::from_seed(seed));
                let outer = lists.vec_of(min_len, min_len.saturating_add(extra), |list| {
                    list.vec_of(0, 3, |element| (element.u8(), element.bool()))
                });
                let recording = lists.into_recording();
                let well_formed = recording
                    .spans
                    .iter()
                    .all(|span| span.length_draw < span.start && span.start <= span.end && span.end <= recording.trace.len());
                let of_the_outer_list = recording.spans.iter().filter(|span| span.length_draw == 0).count();
                well_formed && of_the_outer_list == outer.len()
            },
        );
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn picks_draws_a_length_and_then_one_choice_for_each_element() {
        let mut source = Source::replay(vec![3, 2, 0, 1]);
        assert_eq!(source.picks(5, &['a', 'b', 'c']), vec!['c', 'a', 'b']);
        assert_eq!(source.trace(), [3, 2, 0, 1]);
        assert_eq!(source.into_recording().spans.len(), 3);
        assert_eq!(Source::replay(vec![3, 2, 0, 1]).picks::<u8>(5, &[]), Vec::new());
    }

    #[test]
    fn choose_handles_empty_and_nonempty() {
        let mut source = Source::replay(vec![1]);
        assert_eq!(source.choose(&['a', 'b', 'c']), Some(&'b'));
        assert_eq!(source.choose::<u8>(&[]), None);
    }
}

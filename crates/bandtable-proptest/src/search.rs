//! Climbing a score (plans/property-search.md, G.4): after its random cases, a property that gives
//! a score gets as many evaluations more, each a mutant of the case of highest score so far. It is
//! targeted property testing (Löscher & Sagonas, ISSTA 2017; `target()` in Hypothesis), kept
//! deterministic: the mutants of a batch are drawn on the calling thread from seeds that depend on
//! their numbers alone, evaluated together, and the batch is merged in an order that does not depend
//! on which thread finished first. A batch has a fixed size, never the thread count.
//!
//! The mutations keep the draws of [`Source`] as they are and change a choice sequence: move one
//! draw by a step of 1, 2, 4, … (the larger steps cross a long slope quickly; it is the likeliest
//! kind, because on a smooth score it is the one that climbs), set it to an end of its range, draw
//! it again, draw everything after it again, or delete or repeat one element of a list (the spans
//! of G.1). A replay clamps every draw into its bound, so a mutant is always a case of the generator.

use core::cmp::Ordering;
use core::num::NonZeroUsize;
use std::sync::{Mutex, PoisonError};

use crate::chacha::ChaCha8Rng;
use crate::runner::{Evaluation, lowest_failure};
use crate::shrink::without_element;
use crate::source::{Recording, Source};

/// Mutants of the best case evaluated together. Tuned on the bench of planted bugs
/// (plans/property-search.md, G.4): 256 evaluations of search in batches of 4 are 64 steps of the
/// climb, and fewer, larger batches, or batches shared among several of the best cases, found the
/// planted threshold at fewer seeds.
const BATCH: u64 = 4;
/// Six ways to mutate: a move twice, then each other kind once; the last, of a list element, only
/// for a case with a list.
const MUTATIONS: u64 = 6;

/// A case that passed, with its score and its number among the property's evaluations.
#[derive(Clone, Debug)]
pub(crate) struct Climber {
    number: u64,
    score: f64,
    recording: Recording,
}

impl Climber {
    pub(crate) const fn new(number: u64, score: f64, recording: Recording) -> Self {
        Self {
            number,
            score,
            recording,
        }
    }
}

/// The higher score first, and of equal scores the lower number: one order whatever the order of
/// arrival.
fn rank(first: &Climber, second: &Climber) -> Ordering {
    second.score.total_cmp(&first.score).then(first.number.cmp(&second.number))
}

/// The best case so far: the parent of the next batch.
#[derive(Debug, Default)]
pub(crate) struct Best {
    best: Option<Climber>,
}

impl Best {
    /// Keeps `candidate` if it ranks before the best so far.
    pub(crate) fn offer(&mut self, candidate: Climber) {
        if self.best.as_ref().is_none_or(|best| rank(&candidate, best) == Ordering::Less) {
            self.best = Some(candidate);
        }
    }
}

/// Runs `evaluations` mutants of the best case so far, numbered from `first`, in batches of
/// [`BATCH`]. Mutant number `n` is drawn with the seed `base_seed + n`, as random case `n` would
/// be. Returns the first failing mutant, by number, of the first batch that has one.
pub(crate) fn climb(
    mut best: Best,
    evaluations: u64,
    (first, base_seed): (u64, u64),
    threads: NonZeroUsize,
    evaluate: impl Fn(Source) -> Evaluation + Sync,
) -> Option<(u64, Evaluation)> {
    let mut done = 0_u64;
    while done < evaluations
        && let Some(parent) = &best.best
    {
        let count = BATCH.min(evaluations.saturating_sub(done));
        let start = first.saturating_add(done);
        let mutants: Vec<(Vec<u64>, ChaCha8Rng)> = (0..count)
            .map(|index| {
                let mut rng = ChaCha8Rng::from_seed(base_seed.wrapping_add(start).wrapping_add(index));
                (mutate(&parent.recording, &mut rng), rng)
            })
            .collect();
        let passed = Mutex::new(Vec::new());
        let found = lowest_failure(count, threads, |index| {
            let (draws, rng) = usize::try_from(index).ok().and_then(|index| mutants.get(index))?;
            let evaluation = evaluate(Source::continued(draws.clone(), rng.clone()));
            if evaluation.failure.is_some() {
                return Some(evaluation);
            }
            if let Some(score) = evaluation.score {
                let climber = Climber::new(start.saturating_add(index), score, evaluation.recording);
                passed.lock().unwrap_or_else(PoisonError::into_inner).push(climber);
            }
            None
        });
        if let Some((index, evaluation)) = found {
            return Some((start.saturating_add(index), evaluation));
        }
        for climber in passed.into_inner().unwrap_or_else(PoisonError::into_inner) {
            best.offer(climber);
        }
        done = done.saturating_add(count);
    }
    None
}

/// A mutant of `parent`'s draws. What the generator reads past them is drawn from `rng`.
fn mutate(parent: &Recording, rng: &mut ChaCha8Rng) -> Vec<u64> {
    let mut draws = parent.trace.clone();
    let Some(index) = u64::try_from(draws.len())
        .ok()
        .filter(|count| *count > 0)
        .and_then(|count| usize::try_from(rng.below(count)).ok())
    else {
        return draws;
    };
    let value = draws.get(index).copied().unwrap_or(0);
    // The largest value the draw may take: a replay clamps to its bound.
    let top = parent
        .bounds
        .get(index)
        .copied()
        .flatten()
        .map_or(u64::MAX, |bound| bound.saturating_sub(1));
    // Without a list element, the last kind would change nothing.
    let kinds = if parent.spans.is_empty() { MUTATIONS - 1 } else { MUTATIONS };
    let changed = match rng.below(kinds) {
        0 | 1 => moved(value, top, rng),
        2 => [0, top].get(usize::from(rng.below(2) == 1)).copied().unwrap_or(0),
        3 => match top.checked_add(1) {
            Some(count) => rng.below(count),
            None => rng.next_u64(),
        },
        4 => {
            draws.truncate(index);
            return draws;
        }
        _ => return resized(parent, rng).unwrap_or(draws),
    };
    if let Some(slot) = draws.get_mut(index) {
        *slot = changed;
    }
    draws
}

/// `value` moved up or down by 1, 2, 4, … up to half of `top`, and kept within `0..=top`.
fn moved(value: u64, top: u64, rng: &mut ChaCha8Rng) -> u64 {
    let sizes = u64::from(u64::BITS.saturating_sub(top.leading_zeros())).max(1);
    let step = u32::try_from(rng.below(sizes))
        .ok()
        .and_then(|shift| 1_u64.checked_shl(shift))
        .unwrap_or(1);
    if rng.below(2) == 0 {
        value.saturating_sub(step)
    } else {
        value.saturating_add(step).min(top)
    }
}

/// `recording`'s draws with one element of a list deleted or repeated, or `None` if it has no list
/// element.
fn resized(recording: &Recording, rng: &mut ChaCha8Rng) -> Option<Vec<u64>> {
    let count = u64::try_from(recording.spans.len()).ok().filter(|count| *count > 0)?;
    let index = usize::try_from(rng.below(count)).ok()?;
    if rng.below(2) == 0
        && let Some(shorter) = without_element(recording, index)
    {
        return Some(shorter);
    }
    with_element_repeated(recording, index)
}

/// `recording`'s draws with the element of span `index` repeated right after itself, and its list
/// one longer (a replay clamps the length to its bound).
fn with_element_repeated(recording: &Recording, index: usize) -> Option<Vec<u64>> {
    let span = recording.spans.get(index)?;
    let longer = recording.trace.get(span.length_draw)?.checked_add(1)?;
    let mut draws = recording.trace.get(..span.end)?.to_vec();
    draws.extend_from_slice(recording.trace.get(span.start..span.end)?);
    draws.extend_from_slice(recording.trace.get(span.end..)?);
    *draws.get_mut(span.length_draw)? = longer;
    Some(draws)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Span;

    fn climber(number: u64, score: f64, trace: &[u64]) -> Climber {
        Climber::new(
            number,
            score,
            Recording {
                trace: trace.to_vec(),
                ..Recording::default()
            },
        )
    }

    fn number(best: &Best) -> Option<u64> {
        best.best.as_ref().map(|climber| climber.number)
    }

    #[test]
    fn the_best_is_the_highest_score_and_of_equal_scores_the_lowest_number_whatever_the_order() {
        let offers = [
            climber(5, 1.0, &[5]),
            climber(7, 3.0, &[7]),
            climber(2, 3.0, &[2]),
            climber(1, -2.0, &[1]),
            climber(9, f64::INFINITY, &[9]),
            climber(3, f64::INFINITY, &[3]),
        ];
        let mut forward = Best::default();
        let mut backward = Best::default();
        assert_eq!(number(&forward), None);
        for offer in &offers {
            forward.offer(offer.clone());
        }
        for offer in offers.iter().rev() {
            backward.offer(offer.clone());
        }
        assert_eq!(number(&forward), Some(3));
        assert_eq!(number(&backward), Some(3));
        let mut finite = Best::default();
        for offer in offers.iter().take(4) {
            finite.offer(offer.clone());
        }
        assert_eq!(number(&finite), Some(2));
    }

    #[test]
    fn a_repeated_element_follows_itself_and_lengthens_its_list() {
        let recording = Recording {
            trace: vec![9, 2, 10, 11, 20, 21, 8],
            spans: vec![
                Span {
                    length_draw: 1,
                    start: 2,
                    end: 4,
                },
                Span {
                    length_draw: 1,
                    start: 4,
                    end: 6,
                },
            ],
            ..Recording::default()
        };
        assert_eq!(
            with_element_repeated(&recording, 0),
            Some(vec![9, 3, 10, 11, 10, 11, 20, 21, 8])
        );
        assert_eq!(
            with_element_repeated(&recording, 1),
            Some(vec![9, 3, 10, 11, 20, 21, 20, 21, 8])
        );
    }

    #[test]
    fn a_moved_draw_stays_in_its_range_and_takes_steps_of_every_size() {
        let mut rng = ChaCha8Rng::from_seed(4);
        let moves: Vec<u64> = (0..2000).map(|_| moved(100, 255, &mut rng)).collect();
        assert!(moves.iter().all(|value| *value <= 255));
        for value in [99, 101, 92, 0, 228] {
            assert!(moves.contains(&value), "{value}");
        }
        assert!((0..100).all(|_| moved(0, 0, &mut rng) == 0));
    }
}

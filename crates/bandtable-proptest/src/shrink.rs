//! Shrinking a failing choice sequence to a smaller one that still fails.
//!
//! A sequence is "smaller" if it is shorter, or equally long with a smaller first differing draw
//! (the shortlex order). Candidates are replayed through the generator by the caller's `fails`
//! function, which returns what the replay actually drew.
//!
//! Three passes take turns until none helps: delete one element of a list, delete a chunk of
//! draws, lower one draw. A pass that succeeds carries on from where it is and does not start
//! again, because a replay can be costly (a property of the synth renders seconds of audio).

use crate::source::Recording;

/// Shrinks `failing` by greedy passes until no pass helps or `budget` replays are spent.
///
/// `fails(candidate)` replays a candidate and returns `Some(recording)` if the property still
/// fails, where the recording is what the replay actually drew (it can be shorter than the
/// candidate).
pub(crate) fn shrink(failing: Recording, budget: u32, fails: impl FnMut(&[u64]) -> Option<Recording>) -> Vec<u64> {
    let mut search = Search {
        best: failing,
        remaining: budget,
        fails,
    };
    let mut improved = true;
    while improved && search.remaining > 0 {
        let elements = search.delete_elements();
        let chunks = search.delete_chunks();
        let draws = search.lower_draws();
        improved = elements || chunks || draws;
    }
    search.best.trace
}

/// The smallest failing sequence so far and the replays left.
struct Search<F> {
    best: Recording,
    remaining: u32,
    fails: F,
}

impl<F: FnMut(&[u64]) -> Option<Recording>> Search<F> {
    /// Replays `candidate` if a replay is left, and keeps it if it still fails and is smaller.
    fn keep_if_smaller(&mut self, candidate: &[u64]) -> bool {
        let Some(left) = self.remaining.checked_sub(1) else {
            return false;
        };
        self.remaining = left;
        let Some(replayed) = (self.fails)(candidate).filter(|replayed| is_smaller(&replayed.trace, &self.best.trace)) else {
            return false;
        };
        self.best = replayed;
        true
    }

    /// Deletes list elements one at a time, the last first: an element's draws go, and its list's
    /// length draw is lowered by one, in one candidate. Chunks cannot do this: they leave the
    /// length alone, so every later element is read from other draws.
    fn delete_elements(&mut self) -> bool {
        let mut improved = false;
        let mut next = self.best.spans.len();
        while let Some(index) = next.min(self.best.spans.len()).checked_sub(1).filter(|_| self.remaining > 0) {
            next = index;
            let Some(candidate) = without_element(&self.best, index) else {
                continue;
            };
            improved |= self.keep_if_smaller(&candidate);
        }
        improved
    }

    /// Deletes chunks of draws, big ones first.
    fn delete_chunks(&mut self) -> bool {
        let mut improved = false;
        for chunk in [8_usize, 4, 2, 1] {
            improved |= self.delete_chunks_of(chunk);
        }
        improved
    }

    /// Deletes chunks of `chunk` draws from the front to the back.
    fn delete_chunks_of(&mut self, chunk: usize) -> bool {
        let mut improved = false;
        let mut start = 0_usize;
        while self.remaining > 0 && start < self.best.trace.len() {
            let candidate = without_range(&self.best.trace, start, start.saturating_add(chunk));
            if self.keep_if_smaller(&candidate) {
                improved = true;
            } else {
                start = start.saturating_add(chunk);
            }
        }
        improved
    }

    /// Lowers single draws: to zero, halved, decremented.
    fn lower_draws(&mut self) -> bool {
        let mut improved = false;
        let mut index = 0_usize;
        while let Some(&value) = self.best.trace.get(index).filter(|_| self.remaining > 0) {
            let lowered = value > 0
                && lower_values(value).into_iter().any(|lower| {
                    let candidate = with_draw(&self.best.trace, index, lower);
                    self.keep_if_smaller(&candidate)
                });
            if lowered {
                improved = true;
            } else {
                index = index.saturating_add(1);
            }
        }
        improved
    }
}

/// Shortlex order: shorter first, then lexicographic.
fn is_smaller(candidate: &[u64], than: &[u64]) -> bool {
    (candidate.len(), candidate) < (than.len(), than)
}

/// `recording`'s draws without the element of span `index`, and with its list one shorter. `None`
/// if the list is already at its shortest.
pub(crate) fn without_element(recording: &Recording, index: usize) -> Option<Vec<u64>> {
    let span = recording.spans.get(index)?;
    let shorter = recording.trace.get(span.length_draw)?.checked_sub(1)?;
    let mut candidate = without_range(&recording.trace, span.start, span.end);
    *candidate.get_mut(span.length_draw)? = shorter;
    Some(candidate)
}

/// A copy of `sequence` without the draws from `start` up to `end`.
fn without_range(sequence: &[u64], start: usize, end: usize) -> Vec<u64> {
    let kept = sequence.iter().take(start).chain(sequence.iter().skip(end));
    kept.copied().collect()
}

/// Values below `value`, smallest first: 0, then `value − value/2^k` for growing k, which ends at
/// `value − 1`. Taken greedily, this finds a failure threshold in logarithmically many replays.
fn lower_values(value: u64) -> Vec<u64> {
    let mut lower = vec![0];
    let mut shift = 1_u32;
    while let Some(step) = value.checked_shr(shift).filter(|step| *step > 0) {
        lower.push(value.saturating_sub(step));
        shift = shift.saturating_add(1);
    }
    lower.push(value.saturating_sub(1));
    lower.dedup();
    lower
}

/// A copy of `sequence` with the draw at `index` replaced.
fn with_draw(sequence: &[u64], index: usize, value: u64) -> Vec<u64> {
    let mut changed = sequence.to_vec();
    if let Some(slot) = changed.get_mut(index) {
        *slot = value;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Span;

    fn draws(trace: &[u64]) -> Recording {
        Recording {
            trace: trace.to_vec(),
            ..Recording::default()
        }
    }

    #[test]
    fn shrinks_to_the_smallest_failing_sequence() {
        // "Fails" when some draw is at least 10: the minimum is the single draw [10].
        let fails = |candidate: &[u64]| candidate.iter().any(|draw| *draw >= 10).then(|| draws(candidate));
        let shrunk = shrink(draws(&[3, 77, 5, 1000, 2]), 10_000, fails);
        assert_eq!(shrunk, vec![10]);
    }

    #[test]
    fn respects_the_budget() {
        let mut calls = 0;
        let fails = |candidate: &[u64]| {
            calls += 1;
            Some(draws(candidate))
        };
        let _shrunk = shrink(draws(&[5; 50]), 7, fails);
        assert!(calls <= 7);
    }

    #[test]
    fn a_passing_sequence_is_left_alone() {
        let shrunk = shrink(draws(&[1, 2, 3]), 100, |_| None);
        assert_eq!(shrunk, vec![1, 2, 3]);
    }

    #[test]
    fn deleting_an_element_removes_its_draws_and_shortens_its_list() {
        let recording = Recording {
            trace: vec![2, 10, 11, 12, 20, 21, 22],
            spans: vec![
                Span {
                    length_draw: 0,
                    start: 1,
                    end: 4,
                },
                Span {
                    length_draw: 0,
                    start: 4,
                    end: 7,
                },
            ],
            ..Recording::default()
        };
        assert_eq!(without_element(&recording, 0), Some(vec![1, 20, 21, 22]));
        assert_eq!(without_element(&recording, 1), Some(vec![1, 10, 11, 12]));
    }

    #[test]
    fn an_element_of_a_list_at_its_shortest_is_not_deleted() {
        let recording = Recording {
            trace: vec![0, 10],
            spans: vec![Span {
                length_draw: 0,
                start: 1,
                end: 2,
            }],
            ..Recording::default()
        };
        assert_eq!(without_element(&recording, 0), None);
    }
}

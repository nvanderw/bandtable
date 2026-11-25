//! Shrinking a failing choice sequence to a smaller one that still fails.
//!
//! A sequence is "smaller" if it is shorter, or equally long with a smaller first differing draw
//! (the shortlex order). Candidates are replayed through the generator by the caller's `fails`
//! function, which returns the trace that the replay actually consumed.

/// Shrinks `failing` by greedy passes until no pass helps or `budget` replays are spent.
///
/// `fails(candidate)` replays a candidate and returns `Some(trace)` if the property still fails,
/// where `trace` is what the replay actually drew (it can be shorter than the candidate).
pub(crate) fn shrink(
    failing: Vec<u64>,
    budget: u32,
    mut fails: impl FnMut(&[u64]) -> Option<Vec<u64>>,
) -> Vec<u64> {
    let mut best = failing;
    let mut remaining = budget;
    let mut improved = true;
    while improved && remaining > 0 {
        improved = false;
        let candidates = candidates(&best);
        for candidate in candidates {
            if remaining == 0 {
                break;
            }
            remaining = remaining.saturating_sub(1);
            let smaller = fails(&candidate).filter(|trace| is_smaller(trace, &best));
            if let Some(trace) = smaller {
                best = trace;
                improved = true;
                break;
            }
        }
    }
    best
}

/// Shortlex order: shorter first, then lexicographic.
fn is_smaller(candidate: &[u64], than: &[u64]) -> bool {
    (candidate.len(), candidate) < (than.len(), than)
}

/// Candidate simplifications of `sequence`, most aggressive first.
fn candidates(sequence: &[u64]) -> Vec<Vec<u64>> {
    let mut out = Vec::new();
    // Delete chunks, big ones first.
    for chunk in [8_usize, 4, 2, 1] {
        let mut start = 0;
        while start < sequence.len() {
            let end = start.saturating_add(chunk).min(sequence.len());
            let mut shorter: Vec<u64> = sequence.iter().take(start).copied().collect();
            shorter.extend(sequence.iter().skip(end).copied());
            out.push(shorter);
            start = start.saturating_add(chunk);
        }
    }
    // Lower single draws: to zero, halved, decremented.
    for (index, &value) in sequence.iter().enumerate() {
        if value == 0 {
            continue;
        }
        for lower in lower_values(value) {
            out.push(with_draw(sequence, index, lower));
        }
    }
    out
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

    #[test]
    fn shrinks_to_the_smallest_failing_sequence() {
        // "Fails" when some draw is at least 10: the minimum is the single draw [10].
        let fails = |candidate: &[u64]| {
            candidate
                .iter()
                .any(|draw| *draw >= 10)
                .then(|| candidate.to_vec())
        };
        let shrunk = shrink(vec![3, 77, 5, 1000, 2], 10_000, fails);
        assert_eq!(shrunk, vec![10]);
    }

    #[test]
    fn respects_the_budget() {
        let mut calls = 0;
        let fails = |candidate: &[u64]| {
            calls += 1;
            Some(candidate.to_vec())
        };
        let _shrunk = shrink(vec![5; 50], 7, fails);
        assert!(calls <= 7);
    }

    #[test]
    fn a_passing_sequence_is_left_alone() {
        let shrunk = shrink(vec![1, 2, 3], 100, |_| None);
        assert_eq!(shrunk, vec![1, 2, 3]);
    }
}

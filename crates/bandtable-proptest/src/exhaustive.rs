//! Running a property on every case of a small domain (plans/property-search.md, G.3).
//!
//! The cases are the leaves of the tree of draws. The walk starts with every draw at 0, and the next
//! case raises the last draw that is still below its bound and draws 0 after it, so each case is
//! visited once, in the shrinker's order: a case with smaller early draws comes first. The first
//! failing case is therefore already the least, and is not shrunk.
//!
//! A domain is walked twice: once with the generator alone, to count its cases against
//! [`MAX_CASES`] and to find an unbounded draw before any property runs, then in batches whose
//! cases are evaluated on the [`Config`]'s threads. The failure reported is the first case that
//! fails, the same on any number of threads.

use core::fmt;
use core::num::NonZeroUsize;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

use crate::config::Config;
use crate::regression;
use crate::runner::{
    Evaluation, Failure, Property, evaluate, regression_path, replay_files, report_failure_beside_a_known_one,
};
use crate::source::{Enumerated, Source};

/// The most cases a check of every case accepts. A domain larger than this is sampled with
/// `check!`, which does not claim to have seen everything.
pub(crate) const MAX_CASES: u64 = 1 << 20;

/// Cases drawn by the walk before their properties are evaluated together.
const BATCH: usize = 4096;

/// Why a domain cannot be walked whole.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TooLarge {
    /// A draw has no bound ([`Source::any_u64`]).
    Unbounded,
    /// More cases than [`MAX_CASES`].
    MoreThanTheCap,
}

/// The case after the one that drew `enumerated`, or `None` after the last case.
fn following(enumerated: &Enumerated) -> Result<Option<Vec<u64>>, TooLarge> {
    if enumerated.bounds.iter().any(Option::is_none) {
        return Err(TooLarge::Unbounded);
    }
    let raised = enumerated
        .trace
        .iter()
        .zip(&enumerated.bounds)
        .rposition(|(value, bound)| bound.is_some_and(|bound| value.saturating_add(1) < bound));
    Ok(raised.map(|index| {
        let mut next: Vec<u64> = enumerated.trace.iter().take(index.saturating_add(1)).copied().collect();
        if let Some(last) = next.last_mut() {
            *last = last.saturating_add(1);
        }
        next
    }))
}

/// The walk over every case, one case at a time.
struct Walk {
    next: Option<Vec<u64>>,
}

impl Walk {
    const fn new() -> Self {
        Self { next: Some(Vec::new()) }
    }

    /// The draws of the next case, or `None` after the last one.
    fn step<T>(&mut self, generate: &impl Fn(&mut Source) -> T) -> Result<Option<Vec<u64>>, TooLarge> {
        let Some(prefix) = self.next.take() else {
            return Ok(None);
        };
        let mut source = Source::enumerate(prefix);
        let _value = generate(&mut source);
        let enumerated = source.into_enumerated();
        self.next = following(&enumerated)?;
        Ok(Some(enumerated.trace))
    }
}

/// The number of cases of a generator's domain, with the generator alone.
fn count_cases<T>(generate: &impl Fn(&mut Source) -> T) -> Result<u64, TooLarge> {
    let mut walk = Walk::new();
    let mut count = 0_u64;
    while walk.step(generate)?.is_some() {
        count = count.saturating_add(1);
        if count > MAX_CASES {
            return Err(TooLarge::MoreThanTheCap);
        }
    }
    Ok(count)
}

/// The first case of `batch` (case numbers with their draws) that fails, with its evaluation.
/// Workers take indices from a shared counter and stop past the first failure so far, as
/// `runner`'s random cases do.
fn first_failing<T: fmt::Debug, R: Property>(
    batch: &[(u64, Vec<u64>)],
    threads: NonZeroUsize,
    generate: &(impl Fn(&mut Source) -> T + Sync),
    property: &(impl Fn(&T) -> R + Sync),
) -> Option<(u64, Evaluation)> {
    let next = AtomicUsize::new(0);
    let first = Mutex::new(None::<(u64, Evaluation)>);
    let first_index = AtomicUsize::new(usize::MAX);
    let work = || {
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some((case, draws)) = batch.get(index) else { return };
            if index > first_index.load(Ordering::Relaxed) {
                return;
            }
            let evaluation = evaluate(Source::replay(draws.clone()), generate, property);
            if evaluation.failure.is_none() {
                continue;
            }
            first_index.fetch_min(index, Ordering::Relaxed);
            // A property's panic is caught in `evaluate`, so no worker panics holding the lock.
            let mut guard = first.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.as_ref().is_none_or(|(found, _)| case < found) {
                *guard = Some((*case, evaluation));
            }
        }
    };
    if threads == NonZeroUsize::MIN {
        work();
    } else {
        thread::scope(|scope| {
            for _ in 0..threads.get() {
                scope.spawn(work);
            }
        });
    }
    first.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// The failure of a domain that cannot be walked whole.
fn too_large(name: &str, reason: TooLarge) -> Failure {
    let message = match reason {
        TooLarge::Unbounded => "a draw has no bound (any_u64), so its cases cannot all be run: use check!".to_owned(),
        TooLarge::MoreThanTheCap => format!("the domain has more than {MAX_CASES} cases: use check!"),
    };
    Failure {
        name: name.to_owned(),
        counterexample: String::new(),
        message,
        choices: Vec::new(),
        origin: "the domain".to_owned(),
    }
}

/// Runs a property on every case of its generator's domain, after its regression lines and known
/// failures.
///
/// # Errors
///
/// Returns the first case that fails (in the walk's order, so the least), a regression line that
/// fails, a known failure that passes, or the reason the domain cannot be walked whole.
pub fn run_all<T: fmt::Debug, R: Property>(
    config: &Config,
    name: &str,
    generate: impl Fn(&mut Source) -> T + Sync,
    property: impl Fn(&T) -> R + Sync,
) -> Result<(), Failure> {
    let cases = count_cases(&generate).map_err(|reason| too_large(name, reason))?;
    let has_known_failure = replay_files(config, name, &generate, &property)?;
    let mut walk = Walk::new();
    let mut batch = Vec::with_capacity(BATCH);
    let mut next_case = 0_u64;
    loop {
        // The count above walked the same cases, so no step can find the domain too large now.
        while batch.len() < BATCH
            && let Ok(Some(draws)) = walk.step(&generate)
        {
            batch.push((next_case, draws));
            next_case = next_case.saturating_add(1);
        }
        if batch.is_empty() {
            return Ok(());
        }
        if let Some((case, evaluation)) = first_failing(&batch, config.threads, &generate, &property) {
            let origin = format!("case {case} of all {cases}");
            if has_known_failure {
                report_failure_beside_a_known_one(name, &origin, &evaluation.recording.trace);
                return Ok(());
            }
            return Err(failure(config, name, origin, evaluation));
        }
        batch.clear();
    }
}

/// The failure of a case, recorded in the property's regression file.
fn failure(config: &Config, name: &str, origin: String, evaluation: Evaluation) -> Failure {
    if let Some(path) = regression_path(config, name) {
        // A write failure must not hide the property failure it was recording.
        let _recorded = regression::record(&path, name, &evaluation.recording.trace, &evaluation.counterexample);
    }
    Failure {
        name: name.to_owned(),
        counterexample: evaluation.counterexample,
        message: evaluation.failure.unwrap_or_default(),
        choices: evaluation.recording.trace,
        origin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(source: &mut Source) -> (u64, u64) {
        (source.below(3), source.below(2))
    }

    #[test]
    fn every_case_is_visited_once_smallest_first() {
        let seen = Mutex::new(Vec::new());
        let config = Config {
            threads: NonZeroUsize::MIN,
            ..Config::in_memory(0)
        };
        let result = run_all(&config, "pairs", pair, |case| seen.lock().unwrap().push(*case));
        assert_eq!(result, Ok(()));
        assert_eq!(
            seen.into_inner().unwrap(),
            vec![(0, 0), (0, 1), (1, 0), (1, 1), (2, 0), (2, 1)]
        );
    }

    #[test]
    fn a_draw_whose_bound_depends_on_an_earlier_one_is_walked_over_its_own_bound() {
        // A list of up to two bits: 1 empty, 2 of one bit, 4 of two.
        let lists = |source: &mut Source| source.vec_of(0, 2, |inner| inner.below(2));
        assert_eq!(count_cases(&lists), Ok(7));
        let triangle = |source: &mut Source| {
            let first = source.below(4);
            (first, source.below(first.saturating_add(1)))
        };
        assert_eq!(count_cases(&triangle), Ok(10));
    }

    #[test]
    fn the_first_failing_case_is_reported_on_any_number_of_threads() {
        let grid = |source: &mut Source| (source.below(5), source.below(5));
        let attempt = |threads| {
            let config = Config {
                threads: NonZeroUsize::new(threads).unwrap(),
                ..Config::in_memory(0)
            };
            run_all(&config, "product_is_not_two", grid, |(a, b)| a * b != 2).unwrap_err()
        };
        let failure = attempt(1);
        assert_eq!(failure.counterexample, "(1, 2)");
        assert_eq!(failure.choices, vec![1, 2]);
        assert_eq!(failure.origin, "case 7 of all 25");
        assert_eq!(attempt(8), failure);
    }

    #[test]
    fn a_domain_that_cannot_be_walked_whole_is_refused_before_any_case_runs() {
        let ran = AtomicUsize::new(0);
        let count = |_: &u64| {
            ran.fetch_add(1, Ordering::Relaxed);
        };
        let unbounded = run_all(&Config::in_memory(0), "unbounded", Source::any_u64, count).unwrap_err();
        assert_eq!(unbounded.origin, "the domain");
        assert!(unbounded.message.contains("any_u64"));
        let large = run_all(&Config::in_memory(0), "large", |source| source.below(MAX_CASES + 1), count);
        assert!(large.unwrap_err().message.contains("more than"));
        assert_eq!(ran.into_inner(), 0);
        assert_eq!(count_cases(&|source: &mut Source| source.below(MAX_CASES)), Ok(MAX_CASES));
    }
}

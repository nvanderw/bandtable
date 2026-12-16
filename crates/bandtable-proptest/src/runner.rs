//! Running a property: replay the regression file and the known failures, then random cases, then
//! the search if the property gives a score (`search.rs`), then shrink a failure.
//!
//! Runs are deterministic. The seed of a property is a hash of its name, so a failure on one
//! machine is a failure on every machine.
//!
//! The random cases run on the threads of the [`Config`]. Case `i` is seeded with `base + i` alone,
//! so no case depends on another, and the failure reported is the lowest failing case, the same bit
//! for bit as on one thread. Regression replay and shrinking stay on the calling thread.

use core::fmt;
use core::num::NonZeroUsize;
use core::sync::atomic::{AtomicU64, Ordering};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, PoisonError};
use std::thread;

use crate::chacha::ChaCha8Rng;
use crate::config::Config;
use crate::regression::{recorded_failure, replay_files};
use crate::search::{Best, Climber, climb};
use crate::shrink::shrink;
use crate::source::{Recording, Source};

/// What a property may return: `bool`, `()`, `Result<(), E: Display>`, or one of these in
/// [`Scored`]. A panic inside the property is a failure too.
pub trait Property {
    /// `Ok(())` if the property held, otherwise a message.
    ///
    /// # Errors
    ///
    /// The `Err` message says why the property did not hold.
    fn into_result(self) -> Result<(), String>;

    /// A number the search raises toward a failure, if the property gives one ([`Scored`]).
    fn score(&self) -> Option<f64> {
        None
    }
}

/// A verdict with a score: the nearer a case comes to failing, the higher its score.
///
/// After its random cases, a property that returns one gets as many evaluations of search, which
/// mutate the cases of highest score (plans/property-search.md, G.4).
///
/// A score helps where it changes steadily from case to case toward the failure: a peak, a level
/// in decibels, a distance. A yes-or-no outcome gives it nothing to climb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scored<R> {
    /// The nearer to failing, the higher. A NaN counts as no score.
    pub score: f64,
    /// Whether the property held.
    pub verdict: R,
}

impl<R: Property> Property for Scored<R> {
    fn into_result(self) -> Result<(), String> {
        self.verdict.into_result()
    }

    fn score(&self) -> Option<f64> {
        Some(self.score).filter(|score| !score.is_nan())
    }
}

impl Property for bool {
    fn into_result(self) -> Result<(), String> {
        if self {
            Ok(())
        } else {
            Err("the property returned false".to_owned())
        }
    }
}

impl Property for () {
    fn into_result(self) -> Result<(), String> {
        Ok(())
    }
}

impl<E: fmt::Display> Property for Result<(), E> {
    fn into_result(self) -> Result<(), String> {
        self.map_err(|error| error.to_string())
    }
}

/// A property that did not hold, after shrinking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The property's name.
    pub name: String,
    /// `Debug` form of the shrunk counterexample.
    pub counterexample: String,
    /// Why the property failed on it.
    pub message: String,
    /// The shrunk choice sequence, as stored in the regression file.
    pub choices: Vec<u64>,
    /// Where the failure was found: a regression line or a random case.
    pub origin: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "property `{}` failed ({}): {}\ncounterexample: {}\nchoices: {:?}",
            self.name, self.origin, self.message, self.counterexample, self.choices
        )
    }
}

impl core::error::Error for Failure {}

/// FNV-1a over the name: a stable, platform-independent seed.
fn name_hash(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The outcome of one evaluation: the value's `Debug` form, the failure message, if any, the
/// score, if the property gave one, and what the generator drew.
pub(crate) struct Evaluation {
    pub(crate) counterexample: String,
    pub(crate) failure: Option<String>,
    pub(crate) score: Option<f64>,
    pub(crate) recording: Recording,
}

pub(crate) fn evaluate<T: fmt::Debug, R: Property>(
    mut source: Source,
    generate: &impl Fn(&mut Source) -> T,
    property: &impl Fn(&T) -> R,
) -> Evaluation {
    let value = generate(&mut source);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let report = property(&value);
        let score = report.score();
        report.into_result().map(|()| score)
    }));
    let (failure, score) = match outcome {
        Ok(Ok(score)) => (None, score),
        Ok(Err(message)) => (Some(message), None),
        Err(payload) => (Some(panic_message(payload.as_ref())), None),
    };
    Evaluation {
        counterexample: format!("{value:?}"),
        failure,
        score,
        recording: source.into_recording(),
    }
}

fn panic_message(payload: &(dyn core::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .map_or_else(|| "the property panicked".to_owned(), |text| format!("panicked: {text}"))
}

/// The lowest of the cases `0..count` for which `failure_of` gives a failure, with that failure.
///
/// Workers take case numbers from a shared counter and stop once their number is above the lowest
/// failure so far. Every case below the final lowest failure was taken (the counter only rises),
/// was run, and passed, so the answer is the one a serial loop finds first, on any number of
/// threads.
pub(crate) fn lowest_failure<F: Send>(
    count: u64,
    threads: NonZeroUsize,
    failure_of: impl Fn(u64) -> Option<F> + Sync,
) -> Option<(u64, F)> {
    let next = AtomicU64::new(0);
    let lowest = Mutex::new(None::<(u64, F)>);
    let lowest_case = AtomicU64::new(u64::MAX);
    let work = || {
        loop {
            let case = next.fetch_add(1, Ordering::Relaxed);
            if case >= count || case > lowest_case.load(Ordering::Relaxed) {
                return;
            }
            let Some(found) = failure_of(case) else { continue };
            lowest_case.fetch_min(case, Ordering::Relaxed);
            // A property's panic is caught in `evaluate`, so no worker panics holding the lock.
            let mut guard = lowest.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.as_ref().is_none_or(|(at, _)| case < *at) {
                *guard = Some((case, found));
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
    lowest.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Says that a random case of a property with a known failure failed. A sample cannot tell a second
/// bug from the known one, so the case is neither shrunk (a shrink costs thousands of replays in
/// every run) nor recorded (a recorded line would fail the next run). Its draws are printed in the
/// form of a file line, so that a person can keep the case.
#[expect(
    clippy::print_stderr,
    reason = "a passing test's only trace of the case; seen when the runner shows the output of passing tests"
)]
fn report_failure_beside_a_known_one(name: &str, origin: &str, drawn: &[u64]) {
    let words: Vec<String> = drawn.iter().map(u64::to_string).collect();
    eprintln!(
        "property `{name}` has a known failure, and its {origin} fails too (not shrunk, not recorded). choices: {}",
        words.join(" ")
    );
}

/// The lowest failing case of `cases` random ones, with the draws it made, or else the passing
/// case of highest score.
fn random_cases<T: fmt::Debug, R: Property>(
    (cases, base_seed): (u64, u64),
    threads: NonZeroUsize,
    generate: &(impl Fn(&mut Source) -> T + Sync),
    property: &(impl Fn(&T) -> R + Sync),
) -> Result<Best, (u64, Recording)> {
    let best = Mutex::new(Best::default());
    let found = lowest_failure(cases, threads, |case| {
        let rng = ChaCha8Rng::from_seed(base_seed.wrapping_add(case));
        let evaluation = evaluate(Source::random(rng), generate, property);
        if evaluation.failure.is_some() {
            return Some(evaluation.recording);
        }
        if let Some(score) = evaluation.score {
            let climber = Climber::new(case, score, evaluation.recording);
            best.lock().unwrap_or_else(PoisonError::into_inner).offer(climber);
        }
        None
    });
    found.map_or_else(|| Ok(best.into_inner().unwrap_or_else(PoisonError::into_inner)), Err)
}

/// Runs a property.
///
/// Regression cases come first, then its known failures, then `config.cases` random ones, on
/// `config.threads` threads. A property that gives a score ([`Scored`]) then gets `config.cases`
/// evaluations of search, numbered after the random cases.
///
/// # Errors
///
/// Returns the shrunk [`Failure`] for the first case that does not satisfy the property, or the
/// known failure that passes.
pub fn run<T: fmt::Debug, R: Property>(
    config: &Config,
    name: &str,
    generate: impl Fn(&mut Source) -> T + Sync,
    property: impl Fn(&T) -> R + Sync,
) -> Result<(), Failure> {
    let known = replay_files(config, name, &generate, &property)?;

    let base_seed = name_hash(name).wrapping_add(config.seed_offset);
    let cases = u64::from(config.cases);
    let (origin, drawn) = match random_cases((cases, base_seed), config.threads, &generate, &property) {
        Err((case, drawn)) => (format!("random case {case}"), drawn),
        Ok(best) => {
            let searched = climb(best, cases, (cases, base_seed), config.threads, |source| {
                evaluate(source, &generate, &property)
            });
            let Some((number, evaluation)) = searched else {
                return Ok(());
            };
            (format!("search evaluation {number}"), evaluation.recording)
        }
    };
    if !known.is_empty() {
        report_failure_beside_a_known_one(name, &origin, &drawn.trace);
        return Ok(());
    }
    let shrunk = shrink(drawn, config.shrink_budget, |candidate| {
        let replayed = evaluate(Source::replay(candidate.to_vec()), &generate, &property);
        replayed.failure.map(|_| replayed.recording)
    });
    let last = evaluate(Source::replay(shrunk), &generate, &property);
    Err(recorded_failure(config, name, origin, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_true_property_passes() {
        let result = run(
            &Config::in_memory(100),
            "addition_commutes",
            |source| (source.i64_in(-1000, 1000), source.i64_in(-1000, 1000)),
            |(a, b)| a + b == b + a,
        );
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn a_false_property_is_found_and_shrunk_to_the_minimum() {
        let failure = run(
            &Config::in_memory(500),
            "all_small",
            |source| source.vec_of(0, 30, |inner| inner.i64_in(0, 1000)),
            |items| items.iter().all(|item| *item < 100),
        )
        .unwrap_err();
        assert_eq!(failure.counterexample, "[100]");
        assert!(failure.message.contains("false"));
    }

    #[test]
    fn a_list_of_elements_of_several_draws_is_shrunk_to_the_one_element_that_fails() {
        // The second list keeps the first from ending the trace, and its elements are of another size.
        let failure = run(
            &Config::in_memory(500),
            "one_bad_triple",
            |source| {
                let triples = source.vec_of(0, 30, |inner| (inner.below(6), inner.below(16), inner.below(100)));
                let pairs = source.vec_of(0, 30, |inner| (inner.below(9), inner.below(9)));
                (triples, pairs)
            },
            |(triples, _)| triples.iter().all(|triple| triple.0 != 5 || triple.1 < 7),
        )
        .unwrap_err();
        assert_eq!(failure.counterexample, "([(5, 7, 0)], [])");
        assert_eq!(failure.choices, vec![1, 5, 7, 0, 0]);
    }

    #[test]
    fn lists_in_a_list_that_cannot_be_shorter_are_shrunk_to_the_one_element_that_fails() {
        let failure = run(
            &Config::in_memory(500),
            "one_bad_element_in_nested_lists",
            |source| source.vec_of(2, 6, |outer| outer.vec_of(0, 5, |inner| inner.below(50))),
            |lists| lists.iter().flatten().all(|element| *element != 37),
        )
        .unwrap_err();
        // The outer list keeps its two lists: its length draw, two inner length draws, and the 37.
        assert_eq!(failure.choices.len(), 4);
        assert!(failure.counterexample == "[[], [37]]" || failure.counterexample == "[[37], []]");
    }

    #[test]
    fn a_panic_is_a_failure_and_is_shrunk() {
        let failure = run(
            &Config::in_memory(300),
            "no_panic",
            |source| source.i32_in(0, 10_000),
            |value| {
                assert!(*value < 5000, "too large");
            },
        )
        .unwrap_err();
        assert_eq!(failure.counterexample, "5000");
        assert!(failure.message.contains("too large"));
    }

    #[test]
    fn result_properties_report_their_error() {
        let failure = run(&Config::in_memory(50), "result_property", Source::bool, |_| {
            Err::<(), _>("always wrong")
        })
        .unwrap_err();
        assert_eq!(failure.message, "always wrong");
    }

    #[test]
    fn runs_are_deterministic() {
        let attempt = || {
            run(
                &Config::in_memory(200),
                "deterministic",
                |source| source.i64_in(0, 1_000_000),
                |value| value.rem_euclid(7) != 3 || *value < 50_000,
            )
        };
        assert_eq!(attempt(), attempt());
    }

    #[test]
    fn many_threads_report_the_same_failure_as_one() {
        let outer = run(
            &Config::in_memory(64),
            "parallel_equals_serial",
            |source| {
                let cases = u32::try_from(source.below(301)).unwrap_or(0);
                let threads = NonZeroUsize::new(source.usize_in(2, 16)).unwrap();
                (source.i64_in(2, 600), cases, threads)
            },
            |&(modulus, cases, threads)| {
                let attempt = |workers| {
                    run(
                        &Config {
                            threads: workers,
                            ..Config::in_memory(cases)
                        },
                        "divisible",
                        |source| source.vec_of(0, 4, |inner| inner.i64_in(0, 1_000_000)),
                        |values| values.iter().all(|value| value.rem_euclid(modulus) != 0),
                    )
                };
                attempt(NonZeroUsize::MIN) == attempt(threads)
            },
        );
        assert_eq!(outer, Ok(()));
    }

    #[test]
    fn many_threads_run_exactly_the_case_count() {
        let evaluated = core::sync::atomic::AtomicU32::new(0);
        let result = run(
            &Config {
                threads: NonZeroUsize::new(8).unwrap(),
                ..Config::in_memory(257)
            },
            "counted",
            |source| source.i64_in(0, 10),
            |_| {
                evaluated.fetch_add(1, Ordering::Relaxed);
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(evaluated.into_inner(), 257);
    }

    /// A draw of 0 to 9999 that fails at 900 to 904, and a score that rises toward 900: the random
    /// cases of these tests miss the five failing values, and the search climbs to them.
    const NARROW: &str = "climb_to_900";

    fn narrow(source: &mut Source) -> u64 {
        source.below(10_000)
    }

    #[expect(clippy::trivially_copy_pass_by_ref, reason = "a property takes its case by reference")]
    fn climbing(value: &u64) -> Scored<bool> {
        Scored {
            score: -f64::from(u32::try_from(value.abs_diff(900)).unwrap()),
            verdict: !(900..=904).contains(value),
        }
    }

    /// A score that falls with the value, or none (a NaN).
    fn falling(value: u64, scored: bool) -> f64 {
        if scored {
            -f64::from(u32::try_from(value).unwrap())
        } else {
            f64::NAN
        }
    }

    #[test]
    fn a_property_with_a_score_gets_as_many_evaluations_of_search_and_one_without_gets_none() {
        let count = |scored: bool| {
            let evaluated = core::sync::atomic::AtomicU32::new(0);
            let result = run(
                &Config::in_memory(64),
                "counted_search",
                |source| source.below(10),
                |value| {
                    evaluated.fetch_add(1, Ordering::Relaxed);
                    Scored {
                        score: falling(*value, scored),
                        verdict: true,
                    }
                },
            );
            assert_eq!(result, Ok(()));
            evaluated.into_inner()
        };
        assert_eq!(count(true), 128);
        assert_eq!(count(false), 64, "a NaN is no score");
    }

    #[test]
    fn the_search_finds_what_the_random_cases_miss_and_its_failure_is_shrunk() {
        let random_only = run(&Config::in_memory(256), NARROW, narrow, |value| climbing(value).verdict);
        assert_eq!(random_only, Ok(()));
        let failure = run(&Config::in_memory(256), NARROW, narrow, climbing).unwrap_err();
        assert!(failure.origin.starts_with("search evaluation "), "{}", failure.origin);
        let number: u64 = failure.origin.rsplit(' ').next().unwrap().parse().unwrap();
        assert!((256..512).contains(&number));
        assert_eq!(failure.counterexample, "900");
    }

    #[test]
    fn the_search_finds_the_same_failure_on_any_number_of_threads() {
        let attempt = |threads| {
            let config = Config {
                threads: NonZeroUsize::new(threads).unwrap(),
                ..Config::in_memory(256)
            };
            run(&config, NARROW, narrow, climbing)
        };
        let one = attempt(1);
        assert!(one.as_ref().is_err_and(|failure| failure.origin.starts_with("search")));
        assert_eq!(attempt(5), one);
        assert_eq!(attempt(16), one);
    }

    #[test]
    fn a_failure_of_the_search_beside_a_known_failure_is_reported_and_not_recorded() {
        let directory = std::env::temp_dir().join(format!("bandtable-proptest-known-search-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(format!("{NARROW}.txt")), "901 # plans/some-plan.md X.1\n").unwrap();
        let config = Config {
            known_failure_dir: Some(directory.clone()),
            regression_dir: Some(directory.join("regressions")),
            ..Config::in_memory(256)
        };
        assert_eq!(run(&config, NARROW, narrow, climbing), Ok(()));
        assert!(!directory.join("regressions").exists());
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn regression_cases_are_replayed_first_and_failures_are_recorded() {
        let directory = std::env::temp_dir().join(format!("bandtable-proptest-run-{}", std::process::id()));
        let config = Config {
            regression_dir: Some(directory.clone()),
            ..Config::in_memory(300)
        };
        let generator = |source: &mut Source| source.i64_in(0, 100_000);
        let property = |value: &i64| *value < 777;
        let first = run(&config, "recorded", generator, property).unwrap_err();
        assert_eq!(first.counterexample, "777");
        // Now with no random cases: only the recorded line can fail it.
        let replay_only = Config { cases: 0, ..config };
        let again = run(&replay_only, "recorded", generator, property).unwrap_err();
        assert_eq!(again.counterexample, "777");
        assert!(again.origin.starts_with("regression"));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_known_failure_must_still_fail_and_lets_the_random_cases_fail_beside_it() {
        let directory = std::env::temp_dir().join(format!("bandtable-proptest-known-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("small.txt");
        std::fs::write(&path, "900 # plans/some-plan.md X.1: too large\n").unwrap();
        let config = Config {
            known_failure_dir: Some(directory.clone()),
            regression_dir: Some(directory.join("regressions")),
            ..Config::in_memory(300)
        };
        let number = |source: &mut Source| source.below(1000);
        // While the bug is there: the line fails, every random case fails too, and the run passes
        // without writing a regression line.
        assert_eq!(run(&config, "small", number, |_| false), Ok(()));
        assert!(!directory.join("regressions").exists());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "900 # plans/some-plan.md X.1: too large\n"
        );
        // Once it is fixed: the line passes, and the run fails until the line is moved.
        let fixed = run(&config, "small", number, |_| true).unwrap_err();
        assert_eq!(fixed.origin, "known failure 1");
        assert!(fixed.message.contains("tests/regressions/small.txt"));
        // A property without a file of known failures fails on its random cases as ever, and so
        // does one whose file holds no case.
        assert!(run(&config, "other", number, |_| false).is_err());
        std::fs::write(directory.join("empty.txt"), "# no case yet\n[900] # not a line of draws\n").unwrap();
        let unprotected = run(&config, "empty", number, |_| false).unwrap_err();
        assert!(unprotected.origin.starts_with("random case"));
        // Of several lines, the one that passes is named.
        std::fs::write(
            directory.join("two.txt"),
            "900 # plans/some-plan.md X.1\n100 # plans/some-plan.md X.2\n",
        )
        .unwrap();
        let second = run(&config, "two", number, |value| *value < 800).unwrap_err();
        assert_eq!(second.origin, "known failure 2");
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_passing_replay_writes_the_case_beside_its_line_and_rewrites_it_when_the_generator_changes() {
        let directory = std::env::temp_dir().join(format!("bandtable-proptest-rewrite-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("annotated.txt");
        std::fs::write(&path, "# header\n3 4\n").unwrap();
        let config = Config {
            regression_dir: Some(directory.clone()),
            ..Config::in_memory(0)
        };
        let pair = |source: &mut Source| (source.below(10), source.below(10));
        assert_eq!(run(&config, "annotated", pair, |_| true), Ok(()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# header\n3 4 # (3, 4)\n");
        let swapped = |source: &mut Source| {
            let (first, second) = pair(source);
            (second, first)
        };
        assert_eq!(run(&config, "annotated", swapped, |_| true), Ok(()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# header\n3 4 # (4, 3)\n");
        std::fs::remove_dir_all(&directory).unwrap();
    }
}

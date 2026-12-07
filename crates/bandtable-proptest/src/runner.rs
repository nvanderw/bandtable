//! Running a property: replay the regression file, then random cases, then shrink a failure.
//!
//! Runs are deterministic. The seed of a property is a hash of its name, so a failure on one
//! machine is a failure on every machine. `MT_PROP_SEED` and `MT_PROP_CASES` override the seed and
//! the case count, to explore further; they never make a green run depend on the environment.
//!
//! The random cases run on several threads: by default as many as the machine can run at once,
//! or `MT_PROP_THREADS` (`1` for a debugger). Case `i` is seeded with `base + i` alone, so no case
//! depends on another, and the failure reported is the lowest failing case, the same bit for bit as
//! on one thread. Regression replay and shrinking stay on the calling thread.

use core::fmt;
use core::num::NonZeroUsize;
use core::sync::atomic::{AtomicU64, Ordering};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;

use crate::chacha::ChaCha8Rng;
use crate::regression;
use crate::shrink::shrink;
use crate::source::{Recording, Source};

/// Default number of random cases per property.
const DEFAULT_CASES: u32 = 256;
/// Default number of replays the shrinker may spend.
const DEFAULT_SHRINK_BUDGET: u32 = 4096;

/// How a property is run.
#[derive(Clone, Debug)]
pub struct Config {
    /// Number of random cases after the regression cases.
    pub cases: u32,
    /// Added to the hash of the property's name to give the seed of its first case.
    pub seed_offset: u64,
    /// Most replays the shrinker may spend.
    pub shrink_budget: u32,
    /// Directory holding `<name>.txt` regression files. `None` disables reading and writing.
    pub regression_dir: Option<PathBuf>,
    /// Threads that run the random cases; one runs them on the calling thread.
    pub threads: NonZeroUsize,
}

/// The number of threads for the random cases: a positive `MT_PROP_THREADS` if given, otherwise
/// what the machine can run at once (it honors CPU affinity and cgroup quotas on Linux), otherwise one.
fn thread_count(from_env: Option<&str>, available: Option<NonZeroUsize>) -> NonZeroUsize {
    from_env
        .and_then(|text| text.parse::<NonZeroUsize>().ok())
        .or(available)
        .unwrap_or(NonZeroUsize::MIN)
}

impl Config {
    /// The default configuration for a crate: its `tests/regressions/` directory, with `cases`,
    /// the seed offset and the thread count overridable through `MT_PROP_CASES`, `MT_PROP_SEED` and
    /// `MT_PROP_THREADS`.
    #[must_use]
    pub fn for_crate(manifest_dir: &str) -> Self {
        let from_env = |key: &str| std::env::var(key).ok().and_then(|text| text.parse::<u64>().ok());
        Self {
            cases: from_env("MT_PROP_CASES")
                .and_then(|cases| u32::try_from(cases).ok())
                .unwrap_or(DEFAULT_CASES),
            seed_offset: from_env("MT_PROP_SEED").unwrap_or(0),
            shrink_budget: DEFAULT_SHRINK_BUDGET,
            regression_dir: Some(PathBuf::from(manifest_dir).join("tests").join("regressions")),
            threads: thread_count(
                std::env::var("MT_PROP_THREADS").ok().as_deref(),
                thread::available_parallelism().ok(),
            ),
        }
    }

    /// No regression files, a fixed case count, one thread: for the harness's own tests.
    #[must_use]
    pub const fn in_memory(cases: u32) -> Self {
        Self {
            cases,
            seed_offset: 0,
            shrink_budget: DEFAULT_SHRINK_BUDGET,
            regression_dir: None,
            threads: NonZeroUsize::MIN,
        }
    }
}

/// What a property may return. A panic inside the property is a failure too.
pub trait Property {
    /// `Ok(())` if the property held, otherwise a message.
    ///
    /// # Errors
    ///
    /// The `Err` message says why the property did not hold.
    fn into_result(self) -> Result<(), String>;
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

/// The outcome of one evaluation: the value's `Debug` form, the failure message, if any, and what
/// the generator drew.
struct Evaluation {
    counterexample: String,
    failure: Option<String>,
    recording: Recording,
}

fn evaluate<T: fmt::Debug, R: Property>(
    mut source: Source,
    generate: &impl Fn(&mut Source) -> T,
    property: &impl Fn(&T) -> R,
) -> Evaluation {
    let value = generate(&mut source);
    let outcome = catch_unwind(AssertUnwindSafe(|| property(&value).into_result()));
    let failure = match outcome {
        Ok(Ok(())) => None,
        Ok(Err(message)) => Some(message),
        Err(payload) => Some(panic_message(payload.as_ref())),
    };
    Evaluation {
        counterexample: format!("{value:?}"),
        failure,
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

/// The lowest-numbered random case that fails, with what it drew.
///
/// Workers take case numbers from a shared counter and stop once their number is above the lowest
/// failure so far. Every case below the final lowest failure was taken (the counter only rises),
/// was run, and passed, so the answer is the one a serial loop finds first.
fn lowest_failing_case<T: fmt::Debug, R: Property>(
    config: &Config,
    base_seed: u64,
    generate: &(impl Fn(&mut Source) -> T + Sync),
    property: &(impl Fn(&T) -> R + Sync),
) -> Option<(u32, Recording)> {
    let next = AtomicU64::new(0);
    let lowest = Mutex::new(None::<(u32, Recording)>);
    let lowest_case = AtomicU64::new(u64::MAX);
    let work = || {
        loop {
            let taken = next.fetch_add(1, Ordering::Relaxed);
            if taken > lowest_case.load(Ordering::Relaxed) {
                return;
            }
            let Ok(case) = u32::try_from(taken) else { return };
            if case >= config.cases {
                return;
            }
            let rng = ChaCha8Rng::from_seed(base_seed.wrapping_add(taken));
            let evaluation = evaluate(Source::random(rng), generate, property);
            if evaluation.failure.is_none() {
                continue;
            }
            lowest_case.fetch_min(taken, Ordering::Relaxed);
            // A property's panic is caught in `evaluate`, so no worker panics holding the lock.
            let mut guard = lowest.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.as_ref().is_none_or(|(found, _)| case < *found) {
                *guard = Some((case, evaluation.recording));
            }
        }
    };
    if config.threads == NonZeroUsize::MIN {
        work();
    } else {
        thread::scope(|scope| {
            for _ in 0..config.threads.get() {
                scope.spawn(work);
            }
        });
    }
    lowest.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Replays every line of the regression file at `path`, and fails on the first that fails.
///
/// A line's draws mean what today's generator makes of them. If the cases they give are no longer
/// the ones written beside them (the generator changed, or a type's `Debug` form did), the file is
/// rewritten with today's, so that the change shows in `git status` and is looked at.
fn replay_regressions<T: fmt::Debug, R: Property>(
    path: &Path,
    name: &str,
    generate: &impl Fn(&mut Source) -> T,
    property: &impl Fn(&T) -> R,
) -> Result<(), Failure> {
    let lines = regression::read(path);
    let mut cases = Vec::with_capacity(lines.len());
    for (number, line) in lines.iter().enumerate() {
        let evaluation = evaluate(Source::replay(line.choices.clone()), generate, property);
        if let Some(message) = evaluation.failure {
            return Err(Failure {
                name: name.to_owned(),
                counterexample: evaluation.counterexample,
                message,
                choices: evaluation.recording.trace,
                origin: format!("regression case {}", number.saturating_add(1)),
            });
        }
        cases.push(regression::one_line(&evaluation.counterexample));
    }
    if lines.iter().zip(&cases).any(|(line, case)| line.case.as_ref() != Some(case)) {
        // A file that cannot be written (a read-only checkout) must not fail a passing property.
        let _annotated = regression::annotate(path, &cases);
    }
    Ok(())
}

/// Runs a property. Regression cases come first, then `config.cases` random ones, on
/// `config.threads` threads.
///
/// # Errors
///
/// Returns the shrunk [`Failure`] for the first case that does not satisfy the property.
pub fn run<T: fmt::Debug, R: Property>(
    config: &Config,
    name: &str,
    generate: impl Fn(&mut Source) -> T + Sync,
    property: impl Fn(&T) -> R + Sync,
) -> Result<(), Failure> {
    let regression_path = config
        .regression_dir
        .as_ref()
        .map(|directory| directory.join(format!("{name}.txt")));

    if let Some(path) = &regression_path {
        replay_regressions(path, name, &generate, &property)?;
    }

    let base_seed = name_hash(name).wrapping_add(config.seed_offset);
    let Some((case, drawn)) = lowest_failing_case(config, base_seed, &generate, &property) else {
        return Ok(());
    };
    let shrunk = shrink(drawn, config.shrink_budget, |candidate| {
        let replayed = evaluate(Source::replay(candidate.to_vec()), &generate, &property);
        replayed.failure.map(|_| replayed.recording)
    });
    let last = evaluate(Source::replay(shrunk), &generate, &property);
    if let Some(path) = &regression_path {
        // A write failure must not hide the property failure it was recording.
        let _recorded = regression::record(path, name, &last.recording.trace, &last.counterexample);
    }
    Err(Failure {
        name: name.to_owned(),
        counterexample: last.counterexample,
        message: last.failure.unwrap_or_default(),
        choices: last.recording.trace,
        origin: format!("random case {case}"),
    })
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

    #[test]
    fn the_thread_count_is_the_override_else_the_machine_else_one() {
        let sixteen = NonZeroUsize::new(16);
        let count = |from_env, available| thread_count(from_env, available).get();
        assert_eq!(count(None, sixteen), 16);
        assert_eq!(count(Some("3"), sixteen), 3);
        assert_eq!(count(Some("1"), sixteen), 1);
        assert_eq!(count(Some("0"), sixteen), 16, "zero threads is no override");
        assert_eq!(count(Some("many"), sixteen), 16);
        assert_eq!(count(None, None), 1);
        assert_eq!(count(Some("4"), None), 4);
    }

    #[test]
    fn regression_cases_are_replayed_first_and_failures_are_recorded() {
        let directory = std::env::temp_dir().join(format!("mt-proptest-run-{}", std::process::id()));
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
    fn a_passing_replay_writes_the_case_beside_its_line_and_rewrites_it_when_the_generator_changes() {
        let directory = std::env::temp_dir().join(format!("mt-proptest-rewrite-{}", std::process::id()));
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

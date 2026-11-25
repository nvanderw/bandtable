//! Running a property: replay the regression file, then random cases, then shrink a failure.
//!
//! Runs are deterministic. The seed of a property is a hash of its name, so a failure on one
//! machine is a failure on every machine. `MT_PROP_SEED` and `MT_PROP_CASES` override the seed and
//! the case count, to explore further; they never make a green run depend on the environment.

use core::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use crate::chacha::ChaCha8Rng;
use crate::regression;
use crate::shrink::shrink;
use crate::source::Source;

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
}

impl Config {
    /// The default configuration for a crate: its `tests/regressions/` directory, with `cases`
    /// and the seed offset overridable through `MT_PROP_CASES` and `MT_PROP_SEED`.
    #[must_use]
    pub fn for_crate(manifest_dir: &str) -> Self {
        let from_env = |key: &str| {
            std::env::var(key)
                .ok()
                .and_then(|text| text.parse::<u64>().ok())
        };
        Self {
            cases: from_env("MT_PROP_CASES")
                .and_then(|cases| u32::try_from(cases).ok())
                .unwrap_or(DEFAULT_CASES),
            seed_offset: from_env("MT_PROP_SEED").unwrap_or(0),
            shrink_budget: DEFAULT_SHRINK_BUDGET,
            regression_dir: Some(
                PathBuf::from(manifest_dir)
                    .join("tests")
                    .join("regressions"),
            ),
        }
    }

    /// No regression files, a fixed case count: for the harness's own tests.
    #[must_use]
    pub const fn in_memory(cases: u32) -> Self {
        Self {
            cases,
            seed_offset: 0,
            shrink_budget: DEFAULT_SHRINK_BUDGET,
            regression_dir: None,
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

/// The outcome of one evaluation: the value's `Debug` form and the failure message, if any.
struct Evaluation {
    counterexample: String,
    failure: Option<String>,
    trace: Vec<u64>,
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
        trace: source.into_trace(),
    }
}

fn panic_message(payload: &(dyn core::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .map_or_else(
            || "the property panicked".to_owned(),
            |text| format!("panicked: {text}"),
        )
}

/// Runs a property. Regression cases come first, then `config.cases` random ones.
///
/// # Errors
///
/// Returns the shrunk [`Failure`] for the first case that does not satisfy the property.
pub fn run<T: fmt::Debug, R: Property>(
    config: &Config,
    name: &str,
    generate: impl Fn(&mut Source) -> T,
    property: impl Fn(&T) -> R,
) -> Result<(), Failure> {
    let regression_path = config
        .regression_dir
        .as_ref()
        .map(|directory| directory.join(format!("{name}.txt")));

    if let Some(path) = &regression_path {
        for (line, choices) in regression::read(path).into_iter().enumerate() {
            let evaluation = evaluate(Source::replay(choices), &generate, &property);
            if let Some(message) = evaluation.failure {
                return Err(Failure {
                    name: name.to_owned(),
                    counterexample: evaluation.counterexample,
                    message,
                    choices: evaluation.trace,
                    origin: format!("regression case {}", line.saturating_add(1)),
                });
            }
        }
    }

    let base_seed = name_hash(name).wrapping_add(config.seed_offset);
    for case in 0..config.cases {
        let rng = ChaCha8Rng::from_seed(base_seed.wrapping_add(u64::from(case)));
        let evaluation = evaluate(Source::random(rng), &generate, &property);
        if evaluation.failure.is_some() {
            let shrunk = shrink(evaluation.trace, config.shrink_budget, |candidate| {
                let replayed = evaluate(Source::replay(candidate.to_vec()), &generate, &property);
                replayed.failure.map(|_| replayed.trace)
            });
            let last = evaluate(Source::replay(shrunk), &generate, &property);
            if let Some(path) = &regression_path {
                // A write failure must not hide the property failure it was recording.
                let _recorded = regression::record(path, name, &last.trace);
            }
            return Err(Failure {
                name: name.to_owned(),
                counterexample: last.counterexample,
                message: last.failure.unwrap_or_default(),
                choices: last.trace,
                origin: format!("random case {case}"),
            });
        }
    }
    Ok(())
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
        let failure = run(
            &Config::in_memory(50),
            "result_property",
            Source::bool,
            |_| Err::<(), _>("always wrong"),
        )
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
    fn regression_cases_are_replayed_first_and_failures_are_recorded() {
        let directory =
            std::env::temp_dir().join(format!("mt-proptest-run-{}", std::process::id()));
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
}

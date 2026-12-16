//! How a property is run: how many cases, from which seed, on how many threads, and where its
//! files are.
//!
//! `BANDTABLE_PROP_SEED` and `BANDTABLE_PROP_CASES` override the seed and the case count, to explore further;
//! they never make a green run depend on the environment. `BANDTABLE_PROP_THREADS` sets the number of
//! threads (`1` for a debugger), which never changes a result.

use core::num::NonZeroUsize;
use std::path::PathBuf;
use std::thread;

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
    /// Directory holding `<name>.txt` files of known failures: cases that fail today and are owned
    /// by a step of a plan (docs/testing.md). `None` disables reading.
    pub known_failure_dir: Option<PathBuf>,
    /// Threads that run the random cases; one runs them on the calling thread.
    pub threads: NonZeroUsize,
}

/// The number of threads for the random cases: a positive `BANDTABLE_PROP_THREADS` if given, otherwise
/// what the machine can run at once (it honors CPU affinity and cgroup quotas on Linux), otherwise one.
fn thread_count(from_env: Option<&str>, available: Option<NonZeroUsize>) -> NonZeroUsize {
    from_env
        .and_then(|text| text.parse::<NonZeroUsize>().ok())
        .or(available)
        .unwrap_or(NonZeroUsize::MIN)
}

impl Config {
    /// The default configuration for a crate: its `tests/regressions/` and `tests/known_failures/`
    /// directories, with `cases`, the seed offset and the thread count overridable through
    /// `BANDTABLE_PROP_CASES`, `BANDTABLE_PROP_SEED` and `BANDTABLE_PROP_THREADS`.
    #[must_use]
    pub fn for_crate(manifest_dir: &str) -> Self {
        let from_env = |key: &str| std::env::var(key).ok().and_then(|text| text.parse::<u64>().ok());
        let tests = PathBuf::from(manifest_dir).join("tests");
        Self {
            cases: from_env("BANDTABLE_PROP_CASES")
                .and_then(|cases| u32::try_from(cases).ok())
                .unwrap_or(DEFAULT_CASES),
            seed_offset: from_env("BANDTABLE_PROP_SEED").unwrap_or(0),
            shrink_budget: DEFAULT_SHRINK_BUDGET,
            regression_dir: Some(tests.join("regressions")),
            known_failure_dir: Some(tests.join("known_failures")),
            threads: thread_count(
                std::env::var("BANDTABLE_PROP_THREADS").ok().as_deref(),
                thread::available_parallelism().ok(),
            ),
        }
    }

    /// A property's own number of random cases, in place of the default 256, scaled as the default
    /// is: under `BANDTABLE_PROP_CASES=4096` (a round of `cargo xtask soak`), 64 cases become 1024. A
    /// property that sets its own count names what covers the cases it no longer draws
    /// (docs/testing.md, "Test speed").
    #[must_use]
    pub fn with_cases(self, cases: u32) -> Self {
        let scaled = u64::from(cases)
            .saturating_mul(u64::from(self.cases))
            .div_euclid(u64::from(DEFAULT_CASES));
        Self {
            cases: u32::try_from(scaled).unwrap_or(u32::MAX),
            ..self
        }
    }

    /// No files, a fixed case count, one thread: for the harness's own tests.
    #[must_use]
    pub const fn in_memory(cases: u32) -> Self {
        Self {
            cases,
            seed_offset: 0,
            shrink_budget: DEFAULT_SHRINK_BUDGET,
            regression_dir: None,
            known_failure_dir: None,
            threads: NonZeroUsize::MIN,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_property_s_own_case_count_scales_with_the_default() {
        let cases = |default, own| Config::in_memory(default).with_cases(own).cases;
        assert_eq!(cases(256, 64), 64);
        assert_eq!(cases(4096, 64), 1024);
        assert_eq!(cases(0, 64), 0);
        assert_eq!(cases(256, 1000), 1000);
        assert_eq!(cases(u32::MAX, u32::MAX), u32::MAX);
    }
}

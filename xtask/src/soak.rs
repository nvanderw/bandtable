//! `cargo xtask soak`: runs the Rust tests round after round, each round on property cases that
//! no earlier round ran, until a test fails (docs/testing.md, "Test speed"). After each round that
//! passes it prints its high watermark, and `--from N` starts a later run there, so soaking can stop
//! and go on without running a round twice.
//!
//! `bandtable-proptest` seeds case `i` of a property with the hash of its name plus `BANDTABLE_PROP_SEED` plus
//! `i`. So round `r`, run with `BANDTABLE_PROP_SEED = r * STRIDE` and `BANDTABLE_PROP_CASES = CASES`, runs cases
//! from `r * STRIDE` on of every property: new cases each round, every property the same share, and
//! any round replays exactly from the two variables it prints. A failure is shrunk and saved to its
//! crate's `tests/regressions/` as in any test run. A property checked whole with `check_all!` reads
//! neither variable, so every round walks its same cases: there is nothing further to search.
//!
//! A property with a count of its own (`cases = N`) runs `N * CASES / 256` cases, and one that gives a
//! score climbs it after its random cases for as many evaluations more (plans/property-search.md,
//! G.4), mutant `n` drawn with the seed of case `n`. Both counts are below 2^32, so a round uses fewer
//! than `STRIDE` seeds and no two rounds share one, whatever a property's count. A failure's message
//! says which phase found it: `random case N` or `search evaluation N`.

use core::num::NonZeroU64;
use std::path::Path;

use crate::{check, workspace};

/// Random cases per property in one round: 16 times the default.
const CASES: u64 = 4096;

/// How far apart the seeds of two rounds start: more than a property's random cases and search
/// evaluations together, each a `u32` count.
const STRIDE: u64 = 1 << 33;

/// Added to the test step of `cargo xtask check`, so that a round carries on past a failing test: it
/// tries every property and reports every failure, not only the first.
const NO_FAIL_FAST: &str = "--no-fail-fast";

/// What `cargo xtask soak` is asked for.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Options {
    /// Stop after this many rounds pass; else run until one fails.
    pub(crate) rounds: Option<NonZeroU64>,
    /// Start at this round, as the rounds are printed (from 1); else at round 1.
    pub(crate) from: Option<NonZeroU64>,
}

impl Options {
    /// Reads `--rounds N` and `--from N`, each at most once, in either order.
    pub(crate) fn parse(arguments: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut rest = arguments;
        while let [flag, value, tail @ ..] = rest {
            let slot = match flag.as_str() {
                "--rounds" if options.rounds.is_none() => &mut options.rounds,
                "--from" if options.from.is_none() => &mut options.from,
                _ => return Err(format!("soak: unknown or repeated option `{flag}`; try --help")),
            };
            *slot = Some(
                value
                    .parse()
                    .map_err(|_| format!("soak: `{flag}` takes a whole number above 0, not `{value}`"))?,
            );
            rest = tail;
        }
        match rest {
            [] => Ok(options),
            [flag, ..] => Err(format!("soak: `{flag}` needs a number; try --help")),
        }
    }
}

/// Runs rounds from `options.from` until one fails, or until `options.rounds` have passed. After each
/// round that passes it prints the high watermark, the highest round passed, and how to go on from it.
pub(crate) fn run(options: &Options) -> Result<(), String> {
    let root = workspace::root()?;
    let test_args = check::test_step_args(&root)?;
    let mut round = options.from.map_or(0, |from| from.get().saturating_sub(1));
    let mut passed: u64 = 0;
    while options.rounds.is_none_or(|limit| passed < limit.get()) {
        run_round(&root, test_args, round)?;
        round = round.saturating_add(1);
        passed = passed.saturating_add(1);
        println!(
            "xtask: soak: high watermark round {round} ({passed} passed in this run); go on with `cargo xtask soak --from {}`",
            round.saturating_add(1)
        );
    }
    Ok(())
}

/// Runs round `round` (from 0) of every property, and fails with how to replay it.
fn run_round(root: &Path, test_args: &[&str], round: u64) -> Result<(), String> {
    let seed = round_seed(round).ok_or("soak: the seed offset overflowed")?;
    let number = round.saturating_add(1);
    println!("xtask: soak round {number}: BANDTABLE_PROP_SEED={seed} BANDTABLE_PROP_CASES={CASES}");
    let status = workspace::cargo(root)
        .args(test_args)
        .arg(NO_FAIL_FAST)
        .env("BANDTABLE_PROP_SEED", seed.to_string())
        .env("BANDTABLE_PROP_CASES", CASES.to_string())
        .status()
        .map_err(|error| format!("failed to start cargo: {error}"))?;
    if status.success() {
        return Ok(());
    }
    Err(format!(
        "soak round {number} failed. Replay it with BANDTABLE_PROP_SEED={seed} BANDTABLE_PROP_CASES={CASES} cargo {} {NO_FAIL_FAST}; a \
         failing property's shrunk case is saved in its crate's tests/regressions/. Once it is recorded, go on with \
         `cargo xtask soak --from {number}`.",
        test_args.join(" ")
    ))
}

/// The seed offset of round `round` (from 0): the first case number it runs.
const fn round_seed(round: u64) -> Option<u64> {
    round.checked_mul(STRIDE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_start_far_enough_apart_that_no_two_share_a_seed() {
        assert_eq!(round_seed(0), Some(0));
        assert_eq!(round_seed(1), Some(STRIDE));
        assert_eq!(round_seed(7), Some(7 * STRIDE));
        assert_eq!(round_seed(u64::MAX), None);
        assert!(2 * u64::from(u32::MAX) < STRIDE, "random cases and search together");
    }

    fn parse_strs(arguments: &[&str]) -> Result<Options, String> {
        let owned: Vec<String> = arguments.iter().map(|argument| (*argument).to_owned()).collect();
        Options::parse(&owned)
    }

    #[test]
    fn rounds_and_from_are_optional_whole_numbers_above_zero_in_either_order() {
        assert_eq!(parse_strs(&[]), Ok(Options::default()));
        let both = Options {
            rounds: NonZeroU64::new(3),
            from: NonZeroU64::new(17),
        };
        assert_eq!(parse_strs(&["--rounds", "3", "--from", "17"]), Ok(both));
        assert_eq!(
            parse_strs(&["--from", "17", "--rounds", "3"]),
            parse_strs(&["--rounds", "3", "--from", "17"])
        );
        for bad in [
            &["--rounds", "0"][..],
            &["--from", "many"],
            &["--rounds"],
            &["--rounds", "3", "--rounds", "4"],
            &["--fast", "1"],
        ] {
            assert!(parse_strs(bad).is_err(), "{bad:?}");
        }
    }
}

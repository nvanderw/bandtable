//! `cargo xtask soak`: runs the Rust tests round after round, each round on property cases that
//! no earlier round ran, until a test fails (docs/testing.md, "Test speed").
//!
//! `mt-proptest` seeds case `i` of a property with the hash of its name plus `MT_PROP_SEED` plus
//! `i`. So round `r`, run with `MT_PROP_SEED = r * STRIDE` and `MT_PROP_CASES = CASES`, runs cases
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

use crate::{check, workspace};

/// Random cases per property in one round: 16 times the default.
const CASES: u64 = 4096;

/// How far apart the seeds of two rounds start: more than a property's random cases and search
/// evaluations together, each a `u32` count.
const STRIDE: u64 = 1 << 33;

/// Added to the test step of `cargo xtask check`, so that a round carries on past a failing test: it
/// tries every property and reports every failure, not only the first.
const NO_FAIL_FAST: &str = "--no-fail-fast";

/// Runs rounds until one fails, or until `rounds` have passed when it is given.
pub(crate) fn run(rounds: Option<NonZeroU64>) -> Result<(), String> {
    let root = workspace::root()?;
    let test_args = check::test_step_args(&root)?;
    let mut round: u64 = 0;
    while rounds.is_none_or(|limit| round < limit.get()) {
        let seed = round_seed(round).ok_or("soak: the seed offset overflowed")?;
        let number = round.saturating_add(1);
        println!("xtask: soak round {number}: MT_PROP_SEED={seed} MT_PROP_CASES={CASES}");
        let status = workspace::cargo(&root)
            .args(test_args)
            .arg(NO_FAIL_FAST)
            .env("MT_PROP_SEED", seed.to_string())
            .env("MT_PROP_CASES", CASES.to_string())
            .status()
            .map_err(|error| format!("failed to start cargo: {error}"))?;
        if !status.success() {
            return Err(format!(
                "soak round {number} failed. Replay it with MT_PROP_SEED={seed} MT_PROP_CASES={CASES} cargo {} \
                 {NO_FAIL_FAST}; a failing property's shrunk case is saved in its crate's tests/regressions/",
                test_args.join(" ")
            ));
        }
        round = number;
    }
    println!("xtask: soak: {round} rounds passed");
    Ok(())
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
}

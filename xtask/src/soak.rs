//! `cargo xtask soak`: runs the Rust tests round after round, each round on property cases that
//! no earlier round ran, until a test fails (docs/testing.md, "Test speed").
//!
//! `mt-proptest` seeds case `i` of a property with the hash of its name plus `MT_PROP_SEED` plus
//! `i`. So round `r`, run with `MT_PROP_SEED = r * CASES` and `MT_PROP_CASES = CASES`, runs cases
//! `r * CASES` to `(r + 1) * CASES - 1` of every property: new cases each round, every property
//! the same share, and any round replays exactly from the two variables it prints. A failure is
//! shrunk and saved to its crate's `tests/regressions/` as in any test run.

use core::num::NonZeroU64;

use crate::workspace;

/// Random cases per property in one round: 16 times the default, about 80 s on 16 cores.
const CASES: u64 = 4096;

/// The test step of `cargo xtask check`, carrying on past a failing test binary: a round tries every
/// property and reports every failure, not only the first binary's.
const TEST_ARGS: [&str; 4] = ["test", "--workspace", "--all-features", "--no-fail-fast"];

/// Runs rounds until one fails, or until `rounds` have passed when it is given.
pub(crate) fn run(rounds: Option<NonZeroU64>) -> Result<(), String> {
    let root = workspace::root()?;
    let mut round: u64 = 0;
    while rounds.is_none_or(|limit| round < limit.get()) {
        let seed = round_seed(round).ok_or("soak: the seed offset overflowed")?;
        let number = round.saturating_add(1);
        println!("xtask: soak round {number}: MT_PROP_SEED={seed} MT_PROP_CASES={CASES}");
        let status = workspace::cargo(&root)
            .args(TEST_ARGS)
            .env("MT_PROP_SEED", seed.to_string())
            .env("MT_PROP_CASES", CASES.to_string())
            .status()
            .map_err(|error| format!("failed to start cargo: {error}"))?;
        if !status.success() {
            return Err(format!(
                "soak round {number} failed. Replay it with MT_PROP_SEED={seed} MT_PROP_CASES={CASES} cargo {}; a failing \
                 property's shrunk case is saved in its crate's tests/regressions/",
                TEST_ARGS.join(" ")
            ));
        }
        round = number;
    }
    println!("xtask: soak: {round} rounds passed");
    Ok(())
}

/// The seed offset of round `round` (from 0): the first case number it runs.
const fn round_seed(round: u64) -> Option<u64> {
    round.checked_mul(CASES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_cover_consecutive_ranges_of_cases_without_overlap() {
        assert_eq!(round_seed(0), Some(0));
        assert_eq!(round_seed(1), Some(CASES));
        assert_eq!(round_seed(7), Some(7 * CASES));
        assert_eq!(round_seed(u64::MAX), None);
    }
}

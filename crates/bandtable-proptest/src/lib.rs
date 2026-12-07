//! In-house test support: a seeded ChaCha8 generator and a property-test harness.
//!
//! Layering (docs/workspace.md): depends on no other crate, and has no third-party dependencies
//! (docs/dependencies.md). Any crate may use it, as a dev-dependency or behind its `testing` feature.
//!
//! # How a property test works
//!
//! A *generator* is a plain function `Fn(&mut Source) -> T`. It draws bounded integers from the
//! [`Source`] and builds a value. The harness records every draw. When a property fails, the
//! recorded draws (the *choice sequence*) are shrunk: shorter and smaller sequences are tried,
//! and each is replayed through the same generator. So every generator, however composite, shrinks
//! for free, and no per-type shrinker is written (the approach of Hypothesis and Minithesis).
//!
//! A shrunk failing sequence is saved to `tests/regressions/<name>.txt` in the crate under test.
//! Those files are committed, and every later run replays them first (docs/testing.md). A failure
//! that waits for its fix is kept in `tests/known_failures/<name>.txt`, where it must still fail.

mod chacha;
mod config;
mod regression;
mod runner;
mod shrink;
mod source;

pub use chacha::ChaCha8Rng;
pub use config::Config;
pub use runner::{Failure, Property, run};
pub use source::Source;

/// Runs a property over generated values and panics with a readable report if it fails.
///
/// `check!(name, generator, property)` uses the calling crate's `tests/regressions/` and
/// `tests/known_failures/` directories.
/// The generator is `Fn(&mut Source) -> T`. The property is `Fn(&T) -> R`, where `R` is `bool`,
/// `()` or `Result<(), E: Display>`. A panic inside the property counts as a failure. Both are
/// `Sync`, because the random cases run on several threads.
#[macro_export]
macro_rules! check {
    ($name:expr, $generator:expr, $property:expr $(,)?) => {
        $crate::check_with(
            &$crate::Config::for_crate(env!("CARGO_MANIFEST_DIR")),
            $name,
            $generator,
            $property,
        )
    };
}

/// Like [`check!`], with an explicit [`Config`]. Panics if the property fails.
///
/// # Panics
///
/// Panics with the [`Failure`] report when the property does not hold, which is how a test fails.
#[expect(clippy::panic, reason = "a failing property must fail the test that called it")]
pub fn check_with<T, R>(
    config: &Config,
    name: &str,
    generator: impl Fn(&mut Source) -> T + Sync,
    property: impl Fn(&T) -> R + Sync,
) where
    T: core::fmt::Debug,
    R: Property,
{
    if let Err(failure) = run(config, name, generator, property) {
        panic!("{failure}");
    }
}

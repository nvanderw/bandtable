//! `cargo xtask check arch`: the ratchet on known failures of properties (docs/testing.md).

mod known_failures;
mod run;

pub(crate) use run::run;

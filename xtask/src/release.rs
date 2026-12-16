//! `cargo xtask release`: one version, checked, built and tagged twice.

mod manifest;
mod run;

pub(crate) use run::run;

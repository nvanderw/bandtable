//! `cargo xtask check [TARGET]`: every check, in order, stopping at the first failure, or a single
//! named target for fast inner-loop iteration.

mod run;
mod steps;

pub(crate) use run::{Target, run, test_step_args};

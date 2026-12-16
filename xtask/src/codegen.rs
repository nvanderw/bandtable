//! `cargo xtask codegen`: writes `web/src/generated/synth_params.ts`, the synth's patch settings,
//! presets, kernels, effects, note and tempo types and ABI version (`synth_params::typescript`), so
//! TypeScript builds its controls and calls from the Rust tables (plans/archive/player.md, P.7).
//!
//! This module only decides where the file goes. `codegen --check` (part of `cargo xtask check`)
//! fails if the file on disk differs from a fresh generation, so a change in Rust cannot reach the
//! package stale.

mod run;
mod synth_params;

pub(crate) use run::{Mode, run};

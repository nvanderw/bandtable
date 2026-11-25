//! Standalone wavetable synthesizer for real-time audio.
//!
//! Layering (AGENTS.md §1): depends on no other workspace crate, and is `no_std` + `alloc`.
//! The render path does no allocation, locking, I/O or panicking (AGENTS.md §7).
#![no_std]
// `clippy::std_instead_of_core` and friends would flag every `std` crate, so they are denied
// here only, where `no_std` makes them meaningful (see the workspace lint table).
#![deny(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

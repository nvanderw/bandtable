//! The synth as a C ABI for the browser's `AudioWorklet` (plans/archive/phase-0.md, 0.10).
//!
//! Layering (docs/workspace.md): depends only on `bandtable`. The logic (seconds to frames, status
//! codes, the fixed render buffer) is in the safe [`engine`] module and is tested natively; the
//! [`ffi`] module is only pointer plumbing around it. This is the one crate allowed `unsafe`.
//!
//! There is no `wasm-bindgen`: `AudioWorkletGlobalScope` has no `fetch` and, in some browsers, no
//! `TextDecoder`, which its generated JavaScript assumes.
#![expect(unsafe_code, reason = "C ABI for the AudioWorklet")]

pub mod engine;
pub mod ffi;

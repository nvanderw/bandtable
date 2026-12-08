//! Patches: the per-sound settings a note is played with (plans/archive/player.md, P.6 and P.7).
//!
//! The synth holds a fixed table of [`PATCH_COUNT`] patches, allocated in `Synth::new`, and each
//! note names one ([`PatchId`]). A host gives each musical voice its own patch, so voices can be
//! balanced, panned and (P.7) voiced independently while the voice pool stays shared.
//!
//! **Pan law.** Constant power: a pan `p` in [−1, 1] maps to the angle θ = (p + 1)·π/4, and the
//! gains are cos θ (left) and sin θ (right), so `left² + right² = 1` everywhere and a centred
//! voice is −3 dB in each channel. The gains are computed when a pan is set, never per sample.
//!
//! **No zipper noise.** A change to a patch's gain or pan does not jump: each patch keeps the
//! gains it is currently playing at and moves them toward the new target over about
//! [`SMOOTHING_SECONDS`], ramping linearly within each rendered block (docs/synth.md).

mod access;
mod model;
mod pads;
mod params;
mod preset_parts;
mod presets;
mod table;

pub(crate) use model::{BusRamps, PatchTable};
pub use model::{InvalidPatch, MAX_PATCH_GAIN, PATCH_COUNT, Patch, PatchId, SMOOTHING_SECONDS, pan_gains};
pub use params::{Group, ParamSpec, Scale, param};
pub use presets::{PRESETS, Preset, PresetGroup};
pub use table::PATCH_PARAMS;

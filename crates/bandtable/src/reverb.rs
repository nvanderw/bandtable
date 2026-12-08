//! A stereo reverberator: a feedback delay network after Jot and Chaigne (1991), with pre-delay
//! and early reflections (plans/archive/player.md, P.8).
//!
//! **The late tail.** Eight delay lines of mutually prime lengths feed back into each other
//! through a Householder matrix `A = I − (2/N)·11ᵀ`, which is orthogonal (so the loop alone
//! neither gains nor loses energy) and costs O(N) per sample. Each line ends in a one-pole
//! low-pass that makes the line decay by 60 dB in `decay_low` seconds at DC and `decay_high` at
//! Nyquist (after Jot's absorbent filters, with the pole placed for the filter's own delay at DC):
//! the tail darkens as it decays, as a stone room's does. Two orthogonal sign patterns tap the lines for the left and the
//! right outputs, so the two sides are decorrelated.
//!
//! **The start.** The input (the dry mix, summed to mono) first passes a pre-delay, then feeds
//! both the network and a short tapped delay of early reflections, panned alternately left and
//! right.
//!
//! **Real time.** Every buffer is allocated in [`Reverb::new`], for the largest size and pre-delay
//! at the sample rate. Switching on and off ramps the wet level over about 50 ms, so it never
//! clicks; once fully off the network stops running (and is cleared before it starts again, so no
//! stale tail returns), and with the reverb off the output is the input exactly. Changing the
//! size changes the line lengths, which a running tail cannot follow smoothly, so it clears the
//! network: the tail starts again.

mod engine;
mod settings;

pub(crate) use engine::Reverb;
pub use settings::{InvalidReverb, REVERB_PARAMS, REVERB_PRESETS, ReverbPreset, ReverbSettings};

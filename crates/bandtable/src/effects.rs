//! The effects the patches send to: a chorus and a tempo-synced delay, between the dry mix and the
//! master gain (docs/synth.md). Each has a send level on every patch (default 0), a bus the sends
//! fill, and a return into the dry mix. An effect that nothing is sent to is skipped, so its
//! absence changes nothing, bit for bit.

mod chorus;
mod delay;
mod line;
mod rack;
mod settings;

pub(crate) use rack::{Rack, mix_into};
pub use settings::{DELAY_NOTES, DelayNote, EFFECT_PARAMS, EffectSettings, InvalidEffect};

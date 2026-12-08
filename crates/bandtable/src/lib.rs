//! Standalone wavetable synthesizer for real-time audio.
//!
//! Layering (docs/workspace.md): depends on no other workspace crate, and is `no_std` + `alloc`.
//! The render path does no allocation, locking, I/O or panicking (docs/synth.md): everything is
//! allocated in [`Synth::new`], and [`Synth::schedule`] and [`Synth::render`] only use that.
//!
//! The synth has its own minimal note-event type ([`SynthEvent`]), keyed by a caller-chosen
//! [`NoteKey`], not by MIDI number: two voices playing the same pitch are two notes.
#![no_std]
// `clippy::std_instead_of_core` and friends would flag every `std` crate, so they are denied
// here only, where `no_std` makes them meaningful (see the workspace lint table).
#![deny(clippy::std_instead_of_core, clippy::std_instead_of_alloc, clippy::alloc_instead_of_core)]

extern crate alloc;
#[cfg(test)]
#[macro_use]
extern crate std;

mod band;
mod cast;
mod drift;
mod effects;
mod envelope;
mod event_queue;
mod fades;
mod filter;
mod finish;
mod fm;
mod glide;
mod lfo;
mod limiter;
mod live;
mod modulation;
mod mono;
mod movers;
mod noise;
mod note;
mod oscillator;
mod patch;
mod reverb;
mod router;
mod synth;
mod unison;
mod voice;
mod voice_config;
mod voice_pool;
mod wavetable;

pub use effects::{DELAY_NOTES, DelayNote, EFFECT_PARAMS, EffectSettings, InvalidEffect};
pub use envelope::{Adsr, AdsrConfig, Curve};
pub use event_queue::{EventKind, EventQueue, NoteKey, QueueFull, SynthEvent};
pub use filter::{FilterConfig, FilterMode, response_curve as filter_response_curve};
pub use fm::FmConfig;
pub use lfo::{LfoConfig, LfoShape};
pub use modulation::{
    EG_COUNT, LFO_COUNT, SLOT_COUNT, SOURCE_COUNT, SOURCES, SlotConfig, Source, SourceInfo, TARGETS, Target, TargetInfo,
};
pub use mono::{STACK_CAPACITY, VoiceMode};
pub use oscillator::Oscillator;
pub use patch::{
    Group, InvalidPatch, MAX_PATCH_GAIN, PATCH_COUNT, PATCH_PARAMS, PRESETS, ParamSpec, Patch, PatchId, Preset, PresetGroup,
    SMOOTHING_SECONDS, Scale, pan_gains, param,
};
pub use reverb::{InvalidReverb, REVERB_PARAMS, REVERB_PRESETS, ReverbPreset, ReverbSettings};
pub use synth::{
    BUILD_ROWS_PER_RENDER, InvalidSynthConfig, MAX_SAMPLE_RATE, MIN_SAMPLE_RATE, NoteSpec, Synth, SynthConfig, note_events,
};
pub use unison::{MAX_COPIES, MAX_DETUNE_CENTS, UnisonConfig};
pub use voice_config::{DEFAULT_VOICE, EgConfig, LfoSetting, VoiceConfig};
pub use voice_pool::{Allocation, Slot, VoicePool};
pub use wavetable::{Kernel, MAX_HARMONIC, Shape, TABLE_COUNT, TABLE_SIZE, WaveFamily, Wavetables};

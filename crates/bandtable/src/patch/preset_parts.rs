//! The parts the presets are built from, as `const` constructors: envelopes, filters, LFOs, unison,
//! and the two voices every preset starts from.

use crate::envelope::{AdsrConfig, Curve};
use crate::filter::{FilterConfig, FilterMode};
use crate::lfo::{LfoConfig, LfoShape};
use crate::modulation::{SLOT_COUNT, SlotConfig, Source, Target};
use crate::unison::UnisonConfig;
use crate::voice_config::{DEFAULT_VOICE, EgConfig, LfoSetting, VoiceConfig};

/// An envelope, on, with linear stages.
pub(super) const fn adsr(attack_seconds: f32, decay_seconds: f32, sustain: f32, release_seconds: f32) -> EgConfig {
    EgConfig {
        on: true,
        adsr: AdsrConfig {
            curve: Curve::Linear,
            attack_seconds,
            decay_seconds,
            sustain,
            release_seconds,
        },
    }
}

/// `envelope` with its decay and release falling by equal decibels, as a struck or plucked sound does.
pub(super) const fn exponential(mut envelope: EgConfig) -> EgConfig {
    envelope.adsr.curve = Curve::Exponential;
    envelope
}

/// A low-pass filter at `cutoff_hz` with this `resonance` and key tracking.
pub(super) const fn low_pass(cutoff_hz: f32, resonance: f32, key_track: f32) -> FilterConfig {
    FilterConfig {
        mode: FilterMode::LowPass,
        cutoff_hz,
        resonance,
        key_track,
        velocity_octaves: 0.0,
    }
}

/// An LFO of `shape`, on, at `rate_hz`, at full depth from the note's start.
pub(super) const fn lfo(rate_hz: f32, shape: LfoShape) -> LfoSetting {
    LfoSetting {
        on: true,
        lfo: LfoConfig {
            rate_hz,
            shape,
            fade_seconds: 0.0,
        },
    }
}

/// `copies` copies of the oscillator, the outer ones `detune_cents` apart, spread `spread` wide.
pub(super) const fn unison(copies: u8, detune_cents: f32, spread: f32) -> UnisonConfig {
    UnisonConfig {
        copies,
        detune_cents,
        spread,
    }
}

/// The synth's default voice with envelope 1 as `envelope`, raising the level to `level` and moving the
/// wavetable position by `wave`; LFO 1 at `vibrato` (a rate in hertz and an amount) on the wavetable
/// position, if it has one. The acoustic presets start here.
pub(super) const fn voice(
    morph: f32,
    (envelope, level): (EgConfig, f32),
    wave: f32,
    vibrato: Option<(f32, f32)>,
) -> VoiceConfig {
    let mut slots = [SlotConfig::EMPTY; SLOT_COUNT];
    slots[0] = SlotConfig::new(Source::Eg1, level, Target::Level);
    slots[1] = SlotConfig::new(Source::Eg1, wave, Target::Wavetable);
    let mut voice = DEFAULT_VOICE;
    voice.morph = morph;
    voice.envelopes[0] = envelope;
    if let Some((rate_hz, amount)) = vibrato {
        voice.lfos[0] = lfo(rate_hz, LfoShape::Sine);
        slots[2] = SlotConfig::new(Source::Lfo1, amount, Target::Wavetable);
    }
    voice.slots = slots;
    voice
}

/// The synth's default voice with no routes: the synthesizer presets start here.
pub(super) const BLANK: VoiceConfig = {
    let mut voice = DEFAULT_VOICE;
    voice.slots = [SlotConfig::EMPTY; SLOT_COUNT];
    voice
};
